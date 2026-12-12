use crate::storage;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::Serialize;
use std::path::Path;

pub struct Approvals(Connection);

#[derive(Serialize)]
pub struct Pending {
    pub id: i64,
    pub name: String,
    pub exact_command: String,
    pub state: String,
}

impl Approvals {
    pub fn open(path: &Path, write: bool) -> Result<Self> {
        let mut connection = storage::database(path, "approvals.sqlite3", write)?;
        if write {
            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let version: i64 =
                transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
            ensure!(version <= 1, "unsupported approvals store schema");
            if version == 0 {
                transaction.execute_batch(
                    "CREATE TABLE approval (
                       id INTEGER PRIMARY KEY, profile TEXT NOT NULL, name TEXT NOT NULL,
                       exact TEXT NOT NULL, state TEXT NOT NULL DEFAULT 'pending',
                       issued INTEGER NOT NULL DEFAULT (unixepoch()),
                       reason TEXT
                     ) STRICT;
                     PRAGMA user_version = 1;",
                )?;
            }
            transaction.commit()?;
        } else {
            let version: i64 =
                connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
            ensure!(version == 1, "unsupported approvals store schema");
        }
        Ok(Self(connection))
    }

    pub fn add(&mut self, profile: &str, name: &str, exact: &str) -> Result<i64> {
        self.0.execute(
            "INSERT INTO approval (profile, name, exact) VALUES (?1, ?2, ?3)",
            params![profile, name, exact],
        )?;
        Ok(self.0.last_insert_rowid())
    }

    pub fn list(&self) -> Result<Vec<Pending>> {
        let mut query = self
            .0
            .prepare("SELECT id, name, exact, state FROM approval ORDER BY id DESC LIMIT 200")?;
        let rows = query.query_map([], |row| {
            Ok(Pending {
                id: row.get(0)?,
                name: row.get(1)?,
                exact_command: row.get(2)?,
                state: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn decide(&mut self, id: i64, allow: bool, reason: &str) -> Result<()> {
        ensure!(
            !reason.trim().is_empty() && reason.len() <= 2048,
            "approval requires an operator reason"
        );
        let state = if allow { "allowed" } else { "denied" };
        let changed = self.0.execute(
            "UPDATE approval SET state = ?2, reason = ?3
             WHERE id = ?1 AND state = 'pending' AND issued > unixepoch() - 3600",
            params![id, state, reason],
        )?;
        ensure!(
            changed == 1,
            "approval does not exist, has expired, or was already decided"
        );
        Ok(())
    }

    pub fn consume(&mut self, id: i64, profile: &str, name: &str) -> Result<()> {
        let changed = self
            .0
            .execute(
                "UPDATE approval SET state = 'consumed'
             WHERE id = ?1 AND profile = ?2 AND name = ?3 AND state = 'allowed'
               AND issued > unixepoch() - 3600",
                params![id, profile, name],
            )
            .context("could not record command admission")?;
        ensure!(
            changed == 1,
            "no live unused approval for this exact policy and command"
        );
        Ok(())
    }
}
