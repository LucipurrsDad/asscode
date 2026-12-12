use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::OpenOptions,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
};

const SCHEMA: &str = include_str!("queue.sql");

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TaskSpec {
    pub key: String,
    pub title: String,
    pub priority: Priority,
    pub handoff_key: Option<String>,
    #[serde(default)]
    pub resources: Vec<String>,
    #[serde(default)]
    pub after: Vec<String>,
    pub steps: Vec<Step>,
    #[serde(default, skip_serializing_if = "TaskKind::is_general")]
    pub kind: TaskKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gameplay: Option<GameplayReview>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskKind {
    #[default]
    General,
    Gameplay,
}

impl TaskKind {
    fn is_general(&self) -> bool {
        matches!(self, Self::General)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GameplayReview {
    workspace: PathBuf,
    feature: String,
    production_map: String,
    actors: Vec<String>,
    runtime_checks: Vec<String>,
    regression_checks: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    High,
    Normal,
    Low,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Intern {
        model: String,
        category: String,
        prompt: PathBuf,
        schema: PathBuf,
        input: Option<PathBuf>,
        #[serde(default = "intern_timeout")]
        timeout_secs: u64,
    },
    Fixture {
        millis: u64,
        outcome: FixtureOutcome,
    },
    /// A model call through Claude (claude CLI, plan login), OpenAI (codex CLI, ChatGPT login) or Ollama.
    Provider {
        provider: asscode_providers::Provider,
        model: Option<String>,
        prompt: PathBuf,
        #[serde(default = "provider_timeout")]
        timeout_secs: u64,
        /// Operator policy whose workspace the model may work in through AssCode's MCP tools; None = no tools.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        policy: Option<PathBuf>,
    },
}

fn provider_timeout() -> u64 {
    900
}

impl Step {
    /// Stored step kind. Local model work ("intern", "local") runs one at a time.
    fn kind(&self) -> &'static str {
        match self {
            Step::Intern { .. } => "intern",
            Step::Fixture { .. } => "fixture",
            Step::Provider { provider: asscode_providers::Provider::Ollama, .. } => "local",
            Step::Provider { .. } => "provider",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FixtureOutcome {
    Pass,
    Fail,
    Busy,
}

fn intern_timeout() -> u64 {
    300
}

#[derive(Debug, Serialize)]
pub struct Task {
    pub key: String,
    pub title: String,
    pub priority: i64,
    pub handoff_key: Option<String>,
    pub state: String,
    pub reason: String,
    pub next_step: usize,
    pub step_count: usize,
    pub worker_pid: Option<u32>,
    pub updated_at: i64,
    pub cancel_requested: bool,
    pub gameplay: bool,
}

#[derive(Debug, Serialize)]
pub struct Event {
    pub sequence: i64,
    pub key: String,
    pub state: String,
    pub reason: String,
    pub step: usize,
    pub time: i64,
}

pub struct Claim {
    pub key: String,
    pub step_index: usize,
    pub step: Step,
    pub attempt: i64,
}

pub struct Queue(Connection);

impl Queue {
    pub fn open(directory: &Path, write: bool) -> Result<Self> {
        let mut sql = asscode_store::storage::database(directory, "queue.sqlite3", write)?;
        let version: i64 = sql.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version < 2 && write {
            let tx = sql.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let version: i64 = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
            if version == 0 {
                tx.execute_batch(SCHEMA)?;
            } else if version == 1 {
                tx.execute_batch(
                    "ALTER TABLE task ADD COLUMN gameplay_report TEXT; PRAGMA user_version = 2;",
                )?;
            } else {
                ensure!(version == 2, "unsupported queue database schema");
            }
            tx.commit()?;
        } else {
            ensure!(
                matches!(version, 1 | 2),
                "unsupported queue database schema"
            );
        }
        Ok(Self(sql))
    }

    pub fn add(&mut self, spec: TaskSpec) -> Result<bool> {
        validate_label(&spec.key, 160)?;
        validate_label(&spec.title, 512)?;
        if let Some(handoff) = &spec.handoff_key {
            validate_label(handoff, 4096)?;
        }
        ensure!(
            matches!(spec.kind, TaskKind::Gameplay) == spec.gameplay.is_some(),
            "gameplay tasks require a gameplay contract; general tasks cannot declare one"
        );
        if let Some(gameplay) = &spec.gameplay {
            ensure!(
                gameplay.workspace.is_absolute(),
                "gameplay workspace must be absolute"
            );
            validate_label(&gameplay.feature, 512)?;
            validate_label(&gameplay.production_map, 512)?;
            for names in [
                &gameplay.actors,
                &gameplay.runtime_checks,
                &gameplay.regression_checks,
            ] {
                ensure!(
                    !names.is_empty() && names.len() <= 64,
                    "gameplay contract requires named actors and checks"
                );
                for name in names {
                    validate_label(name, 512)?;
                }
            }
        }
        ensure!(
            (1..=32).contains(&spec.steps.len()),
            "a task requires 1 to 32 steps"
        );
        for step in &spec.steps {
            match step {
                Step::Intern {
                    model,
                    category,
                    prompt,
                    schema,
                    input,
                    timeout_secs,
                } => {
                    validate_label(model, 160)?;
                    validate_label(category, 160)?;
                    ensure!((1..=1800).contains(timeout_secs), "invalid intern timeout");
                    for path in [prompt, schema].into_iter().chain(input) {
                        ensure!(path.is_absolute(), "intern files require absolute paths");
                    }
                }
                Step::Fixture { millis, .. } => {
                    ensure!(*millis <= 120_000, "invalid fixture runtime");
                }
                Step::Provider { model, prompt, timeout_secs, policy, .. } => {
                    if let Some(policy) = policy {
                        ensure!(policy.is_absolute(), "a tool policy requires an absolute path");
                    }
                    if let Some(model) = model {
                        validate_label(model, 160)?;
                    }
                    ensure!((1..=3600).contains(timeout_secs), "invalid provider timeout");
                    ensure!(prompt.is_absolute(), "provider prompts require absolute paths");
                }
            }
        }
        ensure!(
            spec.resources.len() <= 16 && spec.after.len() <= 64,
            "too many task constraints"
        );
        for names in [&spec.resources, &spec.after] {
            let mut seen = HashSet::new();
            for name in names {
                validate_label(name, 160)?;
                ensure!(seen.insert(name), "duplicate task constraint");
            }
        }

        let definition = serde_json::to_string(&spec)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<String> = tx
            .query_row(
                "SELECT definition FROM task WHERE key = ?1",
                [&spec.key],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(existing) = existing {
            ensure!(
                existing == definition,
                "task key already exists with a different definition"
            );
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO task (key, title, priority, handoff_key, step_count, definition)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                spec.key,
                spec.title,
                spec.priority as i64,
                spec.handoff_key,
                spec.steps.len() as i64,
                definition
            ],
        )?;
        for dependency in &spec.after {
            ensure!(dependency != &spec.key, "a task cannot depend on itself");
            tx.execute(
                "INSERT INTO dependency (task_key, prerequisite) VALUES (?1, ?2)",
                params![spec.key, dependency],
            )
            .context("an earlier task is required for every dependency")?;
        }
        for resource in &spec.resources {
            tx.execute(
                "INSERT INTO task_resource VALUES (?1, ?2)",
                params![spec.key, resource],
            )?;
        }
        for (index, step) in spec.steps.iter().enumerate() {
            let kind = step.kind();
            tx.execute(
                "INSERT INTO step VALUES (?1, ?2, ?3, ?4)",
                params![spec.key, index as i64, kind, serde_json::to_string(step)?],
            )?;
        }
        record(&tx, &spec.key)?;
        tx.commit()?;
        Ok(true)
    }

    pub fn list(&self, supervisor_online: bool) -> Result<Vec<Task>> {
        let mut query = self.0.prepare(
            "SELECT key, title, priority, handoff_key, state, reason, next_step, step_count,
                    worker_pid, updated_at, cancel_requested,
                    COALESCE(json_type(definition, '$.gameplay') = 'object', 0)
             FROM task ORDER BY priority, id",
        )?;
        let tasks = query.query_map([], |row| {
            let state: String = row.get(4)?;
            let interrupted =
                !supervisor_online && matches!(state.as_str(), "starting" | "running");
            Ok(Task {
                key: row.get(0)?,
                title: row.get(1)?,
                priority: row.get(2)?,
                handoff_key: row.get(3)?,
                state: if interrupted {
                    "interrupted".into()
                } else {
                    state
                },
                reason: if interrupted {
                    "supervisor unavailable; outcome unknown".into()
                } else {
                    row.get(5)?
                },
                next_step: row.get::<_, u32>(6)? as usize,
                step_count: row.get::<_, u32>(7)? as usize,
                worker_pid: if interrupted { None } else { row.get(8)? },
                updated_at: row.get(9)?,
                cancel_requested: row.get(10)?,
                gameplay: row.get(11)?,
            })
        })?;
        Ok(tasks.collect::<rusqlite::Result<_>>()?)
    }

    /// A task's definition as it was queued.
    pub fn spec(&self, key: &str) -> Result<TaskSpec> {
        let definition: String = self
            .0
            .query_row("SELECT definition FROM task WHERE key = ?1", [key], |row| row.get(0))
            .optional()?
            .context("no such task")?;
        Ok(serde_json::from_str(&definition)?)
    }

    pub fn events(&self, after: i64) -> Result<Vec<Event>> {
        let mut query = self.0.prepare(
            "SELECT sequence, task_key, state, reason, step_index, event_time
             FROM queue_event WHERE sequence > ?1 ORDER BY sequence LIMIT 200",
        )?;
        let rows = query.query_map([after], |row| {
            Ok(Event {
                sequence: row.get(0)?,
                key: row.get(1)?,
                state: row.get(2)?,
                reason: row.get(3)?,
                step: row.get::<_, u32>(4)? as usize,
                time: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn recent_task_events(&self, key: &str) -> Result<Vec<Event>> {
        let mut query = self.0.prepare(
            "SELECT sequence, task_key, state, reason, step_index, event_time
             FROM queue_event WHERE task_key = ?1 ORDER BY sequence DESC LIMIT 16",
        )?;
        let rows = query.query_map([key], |row| {
            Ok(Event {
                sequence: row.get(0)?,
                key: row.get(1)?,
                state: row.get(2)?,
                reason: row.get(3)?,
                step: row.get::<_, u32>(4)? as usize,
                time: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn claim(&mut self, fixtures: bool) -> Result<Option<Claim>> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let selected: Option<(String, u32, String)> = tx
            .query_row(
                "SELECT t.key, t.next_step, s.definition
             FROM task t JOIN step s ON s.task_key = t.key AND s.step_index = t.next_step
             WHERE t.state = 'queued'
               AND (s.kind != 'fixture' OR ?1)
               AND (s.kind NOT IN ('intern', 'local') OR NOT EXISTS (
                   SELECT 1 FROM task live JOIN step work
                     ON work.task_key = live.key AND work.step_index = live.next_step
                   WHERE live.state IN ('starting', 'running') AND work.kind IN ('intern', 'local')))
               AND NOT EXISTS (
                   SELECT 1 FROM dependency d JOIN task p ON p.key = d.prerequisite
                   WHERE d.task_key = t.key AND p.state NOT IN ('approved', 'archived'))
               AND NOT EXISTS (
                   SELECT 1 FROM task_resource wanted JOIN task_resource held USING (resource)
                     JOIN task live ON live.key = held.task_key
                   WHERE wanted.task_key = t.key AND live.state IN ('starting', 'running'))
             ORDER BY t.priority, t.id LIMIT 1",
                [fixtures],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let Some((key, step_index, definition)) = selected else {
            return Ok(None);
        };
        let step = serde_json::from_str(&definition).context("invalid stored step")?;
        tx.execute(
            "UPDATE task SET state = 'starting', reason = 'step admitted', updated_at = unixepoch()
             WHERE key = ?1",
            [&key],
        )?;
        record(&tx, &key)?;
        let attempt = tx.last_insert_rowid();
        tx.commit()?;
        Ok(Some(Claim {
            key,
            step_index: step_index as usize,
            step,
            attempt,
        }))
    }

    pub fn started(&mut self, key: &str, pid: u32) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        ensure!(
            tx.execute(
                "UPDATE task SET state = 'running', reason = 'worker started', worker_pid = ?2,
                        updated_at = unixepoch() WHERE key = ?1 AND state = 'starting'",
                params![key, pid],
            )? == 1,
            "task was not in starting state"
        );
        record(&tx, key)?;
        tx.commit()?;
        Ok(())
    }

    pub fn finish(&mut self, key: &str, result: Outcome, artifact: Option<&str>) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (index, total, cancelled, gameplay): (i64, i64, bool, bool) = tx
            .query_row(
                "SELECT next_step, step_count, cancel_requested,
                        COALESCE(json_type(definition, '$.gameplay') = 'object', 0) FROM task
             WHERE key = ?1 AND state IN ('starting', 'running')",
                [key],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .context("no active claim for task")?;
        let (state, reason, advanced) = match (cancelled, result) {
            (true, _) => (
                "cancelled",
                "worker stopped or finished after cancellation request",
                false,
            ),
            (_, Outcome::Complete) if index + 1 == total && gameplay => (
                "blocked",
                "waiting for six independent gameplay receipts",
                true,
            ),
            (_, Outcome::Complete) if index + 1 == total => {
                ("waiting_review", "all steps reported success", true)
            }
            (_, Outcome::Complete) => ("queued", "step succeeded; next step ready", true),
            (_, Outcome::Blocked) => ("blocked", "shared worker guard refused admission", false),
            (_, Outcome::Failed) => (
                "failed",
                "worker did not produce a valid successful result",
                false,
            ),
            (_, Outcome::TimedOut) => ("failed", "worker exceeded its time budget", false),
            (_, Outcome::Stopped) => (
                "paused",
                "supervisor stopped; confirm before retrying",
                false,
            ),
        };
        tx.execute(
            "INSERT INTO step_receipt (task_key, step_index, outcome, artifact)
             VALUES (?1, ?2, ?3, ?4)",
            params![key, index, state, if advanced { artifact } else { None }],
        )?;
        tx.execute(
            "UPDATE task SET state = ?2, reason = ?3, worker_pid = NULL, cancel_requested = 0,
                   next_step = next_step + ?4, updated_at = unixepoch() WHERE key = ?1",
            params![key, state, reason, advanced],
        )?;
        record(&tx, key)?;
        tx.commit()?;
        Ok(())
    }

    pub fn receipts(&self, key: &str) -> Result<Vec<Value>> {
        let mut query = self.0.prepare(
            "SELECT step_index, outcome, artifact, event_time FROM step_receipt WHERE task_key = ?1 ORDER BY id",
        )?;
        let rows = query.query_map([key], |row| {
            Ok(serde_json::json!({
                "step": row.get::<_, u32>(0)?,
                "outcome": row.get::<_, String>(1)?,
                "artifact": row.get::<_, Option<String>>(2)?,
                "time": row.get::<_, i64>(3)?,
            }))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn cancel_requested(&self, key: &str) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT cancel_requested FROM task WHERE key = ?1",
            [key],
            |row| row.get(0),
        )?)
    }

    pub fn gameplay_evidence(&mut self, key: &str, file: &Path) -> Result<Value> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let definition: String = tx.query_row(
            "SELECT definition FROM task WHERE key = ?1 AND state IN ('blocked', 'waiting_review')
             AND next_step = step_count",
            [key], |row| row.get(0),
        ).context("gameplay task must have finished its implementation steps")?;
        let task: TaskSpec = serde_json::from_str(&definition)?;
        let gameplay = task.gameplay.context("task has no gameplay contract")?;
        let file = file
            .canonicalize()
            .context("cannot resolve gameplay report")?;
        let metrics = gameplay.verify(&file)?;
        let file = file
            .to_str()
            .context("gameplay report path must be UTF-8")?;
        tx.execute(
            "UPDATE task SET state = 'waiting_review', reason = 'six gameplay gates verified',
                    gameplay_report = ?2, updated_at = unixepoch() WHERE key = ?1",
            params![key, file],
        )?;
        record(&tx, key)?;
        tx.commit()?;
        Ok(metrics)
    }

    pub fn change(&mut self, key: &str, action: &str, reason: &str) -> Result<()> {
        validate_label(reason, 2048)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (state, finished, definition, report): (String, bool, String, Option<String>) = tx
            .query_row(
                "SELECT state, next_step = step_count, definition, gameplay_report
                        FROM task WHERE key = ?1",
                [key],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .context("unknown task")?;
        let (next, cancel_requested) = match (action, state.as_str()) {
            ("approve", "waiting_review") => {
                let task: TaskSpec = serde_json::from_str(&definition)?;
                if let Some(gameplay) = task.gameplay {
                    gameplay.verify(Path::new(
                        report.as_deref().context("gameplay report missing")?,
                    ))?;
                }
                ("approved", false)
            }
            ("revise", "waiting_review") => ("needs_revision", false),
            ("archive", "approved") => ("archived", false),
            ("resume", "blocked" | "paused" | "failed") if !finished => ("queued", false),
            ("cancel", "starting" | "running") => (state.as_str(), true),
            (
                "cancel",
                "queued" | "blocked" | "paused" | "failed" | "waiting_review" | "needs_revision",
            ) => ("cancelled", false),
            _ => anyhow::bail!("invalid transition from {state} via {action}"),
        };
        tx.execute(
            "UPDATE task SET state = ?2, reason = ?3, cancel_requested = ?4, updated_at = unixepoch()
             WHERE key = ?1",
            params![key, next, reason, cancel_requested],
        )?;
        record(&tx, key)?;
        tx.commit()?;
        Ok(())
    }

    pub fn recover(&mut self) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let keys = {
            let mut query =
                tx.prepare("SELECT key FROM task WHERE state IN ('starting', 'running')")?;
            query
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        for key in keys {
            tx.execute(
                "UPDATE task SET state = 'paused', worker_pid = NULL, cancel_requested = 0,
                        reason = 'previous supervisor lost; outcome unknown; confirm before retrying',
                        updated_at = unixepoch() WHERE key = ?1",
                [&key],
            )?;
            record(&tx, &key)?;
        }
        tx.commit()?;
        Ok(())
    }
}

impl GameplayReview {
    fn verify(self, report: &Path) -> Result<Value> {
        let workspace = self
            .workspace
            .canonicalize()
            .context("cannot resolve gameplay workspace")?;
        let bundle = report.parent().context("no gameplay evidence directory")?;
        ensure!(
            !bundle.starts_with(&workspace),
            "gameplay receipts must live outside the model workspace"
        );
        let git = |args: &[&str]| -> Result<Vec<u8>> {
            let output = Command::new("/usr/bin/git")
                .args(["-c", "core.fsmonitor=false"])
                .args(args)
                .current_dir(&workspace)
                .env_clear()
                .env("PATH", "/usr/bin")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .output()?;
            ensure!(
                output.status.success(),
                "cannot verify the gameplay Git revision"
            );
            Ok(output.stdout)
        };
        let top_level = git(&["rev-parse", "--show-toplevel"])?;
        ensure!(
            top_level.trim_ascii_end() == workspace.as_os_str().as_encoded_bytes(),
            "gameplay workspace must be the Git root"
        );
        ensure!(
            git(&["status", "--porcelain", "--untracked-files=all"])?.is_empty(),
            "gameplay evidence requires a clean committed workspace"
        );
        let commit = git(&["rev-parse", "--verify", "HEAD"])?;
        let contract = asscode_policy::gameplay::Contract {
            feature: self.feature,
            workspace_revision: format!("{:x}", Sha256::digest(commit.trim_ascii_end())),
            production_map: self.production_map,
            actors: self.actors,
            runtime_checks: self.runtime_checks,
            regression_checks: self.regression_checks,
        };
        asscode_policy::verify(
            asscode_policy::EvidenceRule::GameplayGates(contract),
            OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(report)?,
            Some(bundle),
        )
    }
}

pub enum Outcome {
    Complete,
    Blocked,
    Failed,
    TimedOut,
    Stopped,
}

fn validate_label(value: &str, limit: usize) -> Result<()> {
    ensure!(
        !value.trim().is_empty() && value.len() <= limit && !value.chars().any(char::is_control),
        "invalid task label or reason"
    );
    Ok(())
}

fn record(tx: &Connection, key: &str) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO queue_event (task_key, state, reason, step_index)
         SELECT key, state, reason, next_step FROM task WHERE key = ?1",
        [key],
    )?;
    Ok(())
}
