use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fs::File, io::Read, path::Path};

const SCHEMA: &str = "
    CREATE TABLE imported_handoff (
        key TEXT PRIMARY KEY,
        source_root TEXT NOT NULL,
        file TEXT NOT NULL,
        title TEXT NOT NULL,
        status TEXT NOT NULL,
        archived TEXT,
        metadata TEXT NOT NULL,
        present INTEGER NOT NULL,
        UNIQUE(source_root, file)
    ) STRICT;
    PRAGMA user_version = 1;
";

#[derive(Deserialize)]
struct Ledger {
    version: u32,
    entries: Vec<Value>,
}

#[derive(Deserialize, Serialize)]
struct Handoff {
    file: String,
    title: String,
    status: String,
    archived: Option<String>,
}

#[derive(Serialize)]
pub struct Summary {
    key: String,
    source_root: String,
    #[serde(flatten)]
    handoff: Handoff,
    present: bool,
}

pub struct Handoffs(Connection);

impl Handoffs {
    pub fn open(directory: &Path, write: bool) -> Result<Self> {
        let mut db = crate::storage::database(directory, "handoffs.sqlite3", write)?;
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version == 0 && write {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
            if version == 0 {
                tx.execute_batch(SCHEMA)?;
            } else {
                ensure!(version == 1, "unsupported handoff database schema");
            }
            tx.commit()?;
        } else {
            ensure!(version == 1, "unsupported handoff database schema");
        }
        Ok(Self(db))
    }

    pub fn import(&mut self, root: &Path) -> Result<usize> {
        let root = root.canonicalize().context("cannot resolve handoff root")?;
        let source = root.to_str().context("handoff root must be UTF-8")?;
        // The ledger tool atomically replaces the source file, so an open read
        // sees a consistent snapshot even while an independent writer runs.
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let file =
            File::open(root.join(".handoffs/ledger.json")).context("cannot open handoff ledger")?;
        let mut bytes = Vec::new();
        const LIMIT: u64 = 32 * 1024 * 1024;
        file.take(LIMIT + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= LIMIT, "handoff ledger exceeds 32 MiB");
        let ledger: Ledger = serde_json::from_slice(&bytes).context("invalid handoff ledger")?;
        ensure!(
            ledger.version == 1,
            "unsupported source handoff ledger version"
        );

        tx.execute(
            "UPDATE imported_handoff SET present = 0 WHERE source_root = ?1",
            [source],
        )?;
        let mut paths = HashSet::new();
        for entry in ledger.entries {
            let handoff: Handoff =
                serde_json::from_value(entry.clone()).context("invalid handoff entry")?;
            ensure!(
                !handoff.file.is_empty() && paths.insert(handoff.file.clone()),
                "invalid or duplicate handoff path"
            );
            ensure!(
                matches!(
                    handoff.status.as_str(),
                    "open" | "in_progress" | "partly_done" | "awaiting_verification" | "done"
                ),
                "unsupported source handoff status"
            );
            let mut digest = Sha256::new();
            digest.update(source.as_bytes());
            digest.update([0]);
            digest.update(handoff.file.as_bytes());
            let key = format!("handoff_{:x}", digest.finalize());
            tx.execute(
                "INSERT INTO imported_handoff (key, source_root, file, title, status, archived, metadata, present)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1)
                 ON CONFLICT(key) DO UPDATE SET title = excluded.title, status = excluded.status,
                   archived = excluded.archived, metadata = excluded.metadata, present = 1",
                params![key, source, handoff.file, handoff.title, handoff.status, handoff.archived,
                        serde_json::to_string(&entry)?],
            )?;
        }
        tx.commit()?;
        Ok(paths.len())
    }

    pub fn list(&self) -> Result<Vec<Summary>> {
        let mut query = self.0.prepare(
            "SELECT key, source_root, file, title, status, archived, present
             FROM imported_handoff ORDER BY source_root, file",
        )?;
        let rows = query.query_map([], |row| {
            Ok(Summary {
                key: row.get(0)?,
                source_root: row.get(1)?,
                handoff: Handoff {
                    file: row.get(2)?,
                    title: row.get(3)?,
                    status: row.get(4)?,
                    archived: row.get(5)?,
                },
                present: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn show(&self, key: &str) -> Result<Value> {
        let (source_root, metadata, present): (String, String, bool) = self
            .0
            .query_row(
                "SELECT source_root, metadata, present FROM imported_handoff WHERE key = ?1",
                [key],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .context("unknown imported handoff")?;
        let metadata: Value = serde_json::from_str(&metadata)?;
        Ok(
            serde_json::json!({"key": key, "source_root": source_root, "entry": metadata, "present": present}),
        )
    }
}
