use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, io::Read, path::Path};

const MAX_EXPORT_BYTES: u64 = 32 * 1024 * 1024;
const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS session_checkpoint (
        id INTEGER PRIMARY KEY,
        handoff_key TEXT NOT NULL,
        source_session_id TEXT NOT NULL,
        message_count INTEGER NOT NULL,
        digest BLOB NOT NULL,
        export_json BLOB NOT NULL,
        UNIQUE(handoff_key, source_session_id, digest)
    ) STRICT;
    PRAGMA user_version = 1;
";

pub struct Store(Connection);

#[derive(Serialize)]
pub struct Receipt<'a> {
    #[serde(flatten)]
    checkpoint: Checkpoint<'a>,
    created: bool,
}

#[derive(Serialize)]
pub struct Checkpoint<'a> {
    checkpoint_id: i64,
    handoff_key: &'a str,
    source: &'static str,
    source_session_id: String,
    message_count: i64,
}

pub fn read_export(reader: impl Read) -> Result<Value> {
    let mut bytes = Vec::new();
    reader.take(MAX_EXPORT_BYTES + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_EXPORT_BYTES,
        "session export exceeds 32 MiB"
    );
    serde_json::from_slice(&bytes).context("invalid session export JSON")
}

impl Store {
    pub fn open(directory: &Path, create: bool) -> Result<Self> {
        let mut connection = crate::storage::database(directory, "sessions.sqlite3", create)?;
        if create {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            match version(&transaction)? {
                0 => transaction.execute_batch(SCHEMA)?,
                1 => {}
                _ => bail!("unsupported checkpoint database schema"),
            }
            transaction.commit()?;
        } else {
            ensure!(
                version(&connection)? == 1,
                "unsupported checkpoint database schema"
            );
        }
        Ok(Self(connection))
    }

    pub fn capture<'a>(&mut self, handoff_key: &'a str, export: Value) -> Result<Receipt<'a>> {
        ensure!(
            !handoff_key.trim().is_empty()
                && handoff_key.len() <= 4096
                && !handoff_key.chars().any(char::is_control),
            "invalid handoff key"
        );
        let info = export
            .get("info")
            .and_then(Value::as_object)
            .context("missing session info")?;
        let source_id = info
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| id.starts_with("ses_") && id.len() > 4)
            .context("invalid OpenCode session ID")?;
        let messages = export
            .get("messages")
            .and_then(Value::as_array)
            .context("missing message array")?;
        let message_count = i64::try_from(messages.len())?;
        let mut ids = HashSet::new();
        for message in messages {
            let id = message
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .context("missing message ID")?;
            ensure!(ids.insert(id), "duplicate message ID in export");
            ensure!(
                message
                    .get("type")
                    .and_then(Value::as_str)
                    .is_some_and(|kind| !kind.is_empty()),
                "missing message type"
            );
        }

        // Imported content is opaque. It never grants AgentForge tools, access or execution.
        let bytes = serde_json::to_vec(&export)?;
        let digest = Sha256::digest(&bytes);
        let transaction = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let created = transaction.execute(
            "INSERT INTO session_checkpoint (handoff_key, source_session_id, message_count, digest, export_json)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(handoff_key, source_session_id, digest) DO NOTHING",
            params![handoff_key, source_id, message_count, digest.as_slice(), bytes],
        )? == 1;
        let id = transaction.query_row(
            "SELECT id FROM session_checkpoint
             WHERE handoff_key = ?1 AND source_session_id = ?2 AND digest = ?3",
            params![handoff_key, source_id, digest.as_slice()],
            |row| row.get(0),
        )?;
        transaction.commit()?;
        Ok(Receipt {
            checkpoint: Checkpoint {
                checkpoint_id: id,
                handoff_key,
                source: "opencode",
                source_session_id: source_id.to_owned(),
                message_count,
            },
            created,
        })
    }

    pub fn list<'a>(&self, handoff_key: &'a str) -> Result<Vec<Checkpoint<'a>>> {
        let mut query = self.0.prepare(
            "SELECT id, source_session_id, message_count FROM session_checkpoint
             WHERE handoff_key = ?1 ORDER BY id DESC",
        )?;
        let rows = query.query_map([handoff_key], |row| {
            Ok(Checkpoint {
                checkpoint_id: row.get(0)?,
                handoff_key,
                source: "opencode",
                source_session_id: row.get(1)?,
                message_count: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn restore(&self, id: i64) -> Result<Value> {
        let (bytes, digest): (Vec<u8>, Vec<u8>) = self
            .0
            .query_row(
                "SELECT export_json, digest FROM session_checkpoint WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .context("cannot read checkpoint")?;
        ensure!(
            Sha256::digest(&bytes).as_slice() == digest,
            "checkpoint digest mismatch"
        );
        serde_json::from_slice(&bytes).context("invalid stored session export")
    }
}

fn version(connection: &Connection) -> rusqlite::Result<i64> {
    connection.pragma_query_value(None, "user_version", |row| row.get(0))
}
