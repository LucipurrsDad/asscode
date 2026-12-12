use anyhow::{Context, Result, bail, ensure};
use asscode_core::{
    queue::{Priority, Queue, Step, Task, TaskKind, TaskSpec},
    supervisor,
};
use asscode_store::{approvals::Approvals, handoffs::Handoffs, sessions};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

pub enum Action {
    Service(bool),
    Local {
        title: String,
        prompt: String,
        provider: String,
        model: String,
        priority: i32,
    },
    TaskJson(String),
    TaskDecision {
        key: String,
        decision: String,
        reason: String,
    },
    Attach {
        key: String,
        path: String,
    },
    Approval {
        key: String,
        allow: bool,
        reason: String,
    },
    /// Add a handoff root chosen in a folder dialog (remembered) and import it.
    Import(String),
    Capture {
        key: String,
        path: String,
    },
    Session(String),
    Policy(String),
    /// Stop the supervisor this window started, unless it still has work.
    Shutdown,
}

/// Desktop settings kept in the store: handoff roots and the last policy, so nothing has to be entered twice.
#[derive(Default, serde::Deserialize, serde::Serialize)]
#[serde(default)]
struct Settings {
    handoff_roots: Vec<String>,
    policy: Option<String>,
}

#[derive(Clone, Default, PartialEq)]
pub struct Row {
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub state: String,
}

#[derive(Clone, Default, PartialEq)]
pub struct View {
    pub rows: Vec<Row>,
    pub selection: String,
    pub title: String,
    pub subtitle: String,
    pub detail: String,
    pub online: bool,
    pub running: i32,
    pub queued: i32,
    pub review: i32,
    pub can_review: bool,
    pub can_archive: bool,
    pub can_resume: bool,
    pub can_cancel: bool,
    pub can_attach: bool,
    pub can_decide: bool,
    /// Saved conversation checkpoints of the selected handoff: (id, label).
    pub checkpoints: Vec<(String, String)>,
}

pub struct Backend {
    pub page: i32,
    pub selection: String,
    pub starting: bool,
    store: PathBuf,
    service: Option<Child>,
    transcript: Option<(String, String)>,
    policy: Option<(String, String)>,
    settings: Settings,
    pub providers: Vec<asscode_providers::Status>,
}

impl Backend {
    pub fn open(store: PathBuf) -> Result<Self> {
        if let Some(parent) = store.parent().filter(|path| !path.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        Queue::open(&store, true)?;
        let store = store.canonicalize()?;
        let settings = fs::read(store.join("desktop-settings.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let mut backend = Self {
            page: 0,
            selection: String::new(),
            starting: false,
            store,
            service: None,
            transcript: None,
            policy: None,
            settings,
            providers: Vec::new(),
        };
        if backend.settings.handoff_roots.is_empty()
            && let Some(root) = default_handoff_root()
        {
            backend.settings.handoff_roots.push(root);
            let _ = backend.save_settings();
        }
        if let Some(path) = backend.settings.policy.clone() {
            let _ = backend.open_policy(path);
        }
        Ok(backend)
    }

    fn save_settings(&self) -> Result<()> {
        let path = self.store.join("desktop-settings.json");
        let temporary = self.store.join("desktop-settings.json.new");
        let _ = fs::remove_file(&temporary);
        private_file(&temporary, &serde_json::to_vec_pretty(&self.settings)?)?;
        fs::rename(temporary, path)?;
        Ok(())
    }

    /// Re-import every remembered handoff root (read-only). Missing roots are skipped.
    pub fn import_roots(&self) -> Result<usize> {
        let mut total = 0;
        for root in &self.settings.handoff_roots {
            if Path::new(root).join(".handoffs/ledger.json").is_file() {
                total += Handoffs::open(&self.store, true)?.import(Path::new(root))?;
            }
        }
        Ok(total)
    }

    pub fn detect_providers(&mut self) -> Result<()> {
        let config = asscode_providers::Config::load()?;
        self.providers = asscode_providers::detect(&config);
        Ok(())
    }

    /// Start the supervisor if no supervisor owns this store yet.
    pub fn autostart(&mut self) -> Result<Option<String>> {
        // Tests that queue real jobs switch this off so nothing is sent to a provider.
        if std::env::var_os("ASSCODE_DESKTOP_NO_AUTOSTART").is_some() {
            return Ok(Some("Supervisor autostart is off (ASSCODE_DESKTOP_NO_AUTOSTART).".into()));
        }
        if self.starting || supervisor::online(&self.store)? {
            return Ok(None);
        }
        self.apply(Action::Service(true)).map(Some)
    }

    fn open_policy(&mut self, path: String) -> Result<()> {
        let (profile, digest) = asscode_policy::profile::Profile::load(Path::new(&path))?;
        let content = pretty(
            &json!({"workspace": profile.workspace, "protected": profile.protected,
                                     "exact_commands": profile.commands, "revision": digest}),
        )?;
        self.policy = Some((path, content));
        Ok(())
    }

    pub fn navigate(&mut self, page: i32) {
        self.page = page;
        self.selection.clear();
        self.transcript = None;
    }

    pub fn select(&mut self, key: String) {
        self.selection = key;
        self.transcript = None;
    }

    pub fn lifecycle_notice(&mut self) -> Result<Option<String>> {
        let Some(service) = &mut self.service else {
            return Ok(None);
        };
        if let Some(status) = service.try_wait()? {
            self.service = None;
            self.starting = false;
            ensure!(status.success(), "supervisor exited with {status}");
            return Ok(Some("Supervisor stopped.".into()));
        }
        if self.starting && supervisor::online(&self.store)? {
            self.starting = false;
            return Ok(Some("Supervisor online.".into()));
        }
        Ok(None)
    }

    pub fn apply(&mut self, action: Action) -> Result<String> {
        match action {
            Action::Service(true) => {
                ensure!(
                    !self.starting && !supervisor::online(&self.store)?,
                    "supervisor is already online or starting"
                );
                self.service = Some(
                    Command::new(std::env::current_exe()?)
                        .arg("--supervise")
                        .arg(&self.store)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()?,
                );
                self.starting = true;
                Ok("Starting supervisor…".into())
            }
            Action::Service(false) => {
                supervisor::request_stop(&self.store)?;
                Ok("Graceful shutdown requested.".into())
            }
            Action::Local {
                title,
                prompt,
                provider,
                model,
                priority,
            } => self.local(title, prompt, provider, model, priority),
            Action::Shutdown => {
                let owned = self.service.is_some();
                if !owned || !supervisor::online(&self.store)? {
                    return Ok("Nothing to stop.".into());
                }
                let busy = Queue::open(&self.store, false)?
                    .list(true)?
                    .iter()
                    .any(|task| matches!(task.state.as_str(), "queued" | "starting" | "running"));
                if busy {
                    return Ok("Supervisor keeps running for queued work.".into());
                }
                supervisor::request_stop(&self.store)?;
                Ok("Supervisor stopping.".into())
            }
            Action::TaskJson(text) => {
                ensure!(text.len() <= 128 * 1024, "task JSON exceeds 128 KiB");
                let spec: TaskSpec =
                    serde_json::from_str(&text).context("invalid AssCode task JSON")?;
                ensure!(
                    spec.steps
                        .iter()
                        .all(|step| matches!(step, Step::Intern { .. } | Step::Provider { .. })),
                    "the desktop queues model jobs only"
                );
                self.enqueue(spec)
            }
            Action::TaskDecision {
                key,
                decision,
                reason,
            } => {
                ensure!(
                    self.page == 0 && self.selection == key,
                    "task selection changed; choose the task again"
                );
                Queue::open(&self.store, true)?.change(&key, &decision, &reason)?;
                Ok(format!("Decision recorded: {decision}."))
            }
            Action::Attach { key, path } => {
                ensure!(
                    self.page == 0 && self.selection == key,
                    "task selection changed; choose the task again"
                );
                Queue::open(&self.store, true)?.gameplay_evidence(&key, Path::new(&path))?;
                Ok("All six gameplay gates verified. Ready for review.".into())
            }
            Action::Approval { key, allow, reason } => {
                ensure!(
                    self.page == 2 && self.selection == key,
                    "command selection changed; choose it again"
                );
                Approvals::open(&self.store, true)?.decide(key.parse()?, allow, &reason)?;
                Ok(if allow {
                    "One-use approval recorded."
                } else {
                    "Request denied."
                }
                .into())
            }
            Action::Import(root) => {
                ensure!(
                    Path::new(&root).join(".handoffs/ledger.json").is_file(),
                    "that folder has no handoff ledger (.handoffs/ledger.json)"
                );
                let count = Handoffs::open(&self.store, true)?.import(Path::new(&root))?;
                if !self.settings.handoff_roots.contains(&root) {
                    self.settings.handoff_roots.push(root);
                    self.save_settings()?;
                }
                Ok(format!("Imported {count} handoff records read-only; this folder is now imported automatically."))
            }
            Action::Capture { key, path } => {
                ensure!(!key.trim().is_empty(), "select the handoff this conversation belongs to");
                let export = sessions::read_export(
                    File::open(&path).context("cannot open session export")?,
                )?;
                let receipt =
                    sessions::Store::open(&self.store, true)?.capture(key.trim(), export)?;
                let receipt = serde_json::to_value(receipt)?;
                let id = receipt["checkpoint_id"]
                    .as_i64()
                    .context("missing checkpoint ID")?;
                self.open_session(id)?;
                Ok(format!("Saved checkpoint {id}."))
            }
            Action::Session(id) => {
                let id = id.trim().parse().context("choose a saved checkpoint")?;
                self.open_session(id)?;
                Ok(format!("Opened checkpoint {id}."))
            }
            Action::Policy(path) => {
                self.open_policy(path.clone())?;
                self.settings.policy = Some(path);
                self.save_settings()?;
                Ok("Validated policy opened read-only; it opens again next time.".into())
            }
        }
    }

    fn local(
        &mut self,
        title: String,
        prompt: String,
        provider: String,
        model: String,
        priority: i32,
    ) -> Result<String> {
        ensure!(
            !title.trim().is_empty() && title.len() <= 512,
            "enter a job title (up to 512 bytes)"
        );
        ensure!(
            !prompt.trim().is_empty() && prompt.len() <= 64 * 1024,
            "enter a job prompt (up to 64 KiB)"
        );
        let provider = asscode_providers::Provider::parse(&provider)?;
        let status = self
            .providers
            .iter()
            .find(|status| status.provider == provider.id())
            .context("providers are still being detected; try again in a moment")?;
        ensure!(status.available, "{} is unavailable: {}", status.label, status.note);
        ensure!(status.models.contains(&model), "choose one of {}'s models", status.label);
        let priority = match priority {
            0 => Priority::High,
            1 => Priority::Normal,
            2 => Priority::Low,
            _ => bail!("select a priority"),
        };
        let folder = self.store.join("desktop-inputs");
        asscode_store::storage::private_dir(&folder, true)?;
        let key = format!(
            "desktop-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        );
        let prompt_file = folder.join(format!("{key}.txt"));
        let result = (|| {
            private_file(&prompt_file, prompt.as_bytes())?;
            self.enqueue(TaskSpec {
                key,
                title: title.trim().to_owned(),
                priority,
                handoff_key: None,
                resources: vec![],
                after: vec![],
                steps: vec![Step::Provider {
                    provider,
                    model: (model != "default").then_some(model),
                    prompt: prompt_file.clone(),
                    timeout_secs: 900,
                }],
                kind: TaskKind::General,
                gameplay: None,
            })
        })();
        if result.is_err() {
            // These names were generated for this submission, outside model workspaces.
            if let Err(error) = fs::remove_file(prompt_file)
                && error.kind() != ErrorKind::NotFound
            {
                return Err(error).context("could not clean up failed job submission");
            }
        }
        result
    }

    fn enqueue(&mut self, spec: TaskSpec) -> Result<String> {
        let key = spec.key.clone();
        let created = Queue::open(&self.store, true)?.add(spec)?;
        self.selection = key;
        Ok(if created {
            "Task queued."
        } else {
            "Task already exists."
        }
        .into())
    }

    fn open_session(&mut self, id: i64) -> Result<()> {
        let export = sessions::Store::open(&self.store, false)?.restore(id)?;
        let label = export["info"]["title"]
            .as_str()
            .or_else(|| export["info"]["id"].as_str())
            .unwrap_or("Saved session");
        self.transcript = Some((format!("Checkpoint {id} · {label}"), transcript(&export)?));
        Ok(())
    }

    pub fn view(&self) -> Result<View> {
        let online = supervisor::online(&self.store)?;
        let mut view = View {
            online,
            selection: self.selection.clone(),
            ..View::default()
        };
        match self.page {
            0 => self.queue_view(&mut view)?,
            1 => self.handoff_view(&mut view)?,
            2 => self.approval_view(&mut view)?,
            3 => {
                view.title = "Operator policy".into();
                if let Some((path, detail)) = &self.policy {
                    view.subtitle = path.clone();
                    view.detail = detail.clone();
                } else {
                    view.detail = "Choose a versioned TOML policy profile to view its protected paths and registered commands. It opens again automatically next time.".into();
                }
            }
            4 => view.title = "Appearance".into(),
            _ => bail!("unrecognized desktop view"),
        }
        Ok(view)
    }

    fn queue_view(&self, view: &mut View) -> Result<()> {
        let queue = Queue::open(&self.store, false)?;
        let tasks = queue.list(view.online)?;
        for task in &tasks {
            view.running += i32::from(matches!(task.state.as_str(), "running" | "starting"));
            view.queued += i32::from(task.state == "queued");
            view.review += i32::from(task.state == "waiting_review");
            view.rows.push(Row {
                key: task.key.clone(),
                title: task.title.clone(),
                subtitle: format!("{}/{} steps", task.next_step, task.step_count),
                state: display_state(&task.state),
            });
        }
        let Some(task) = tasks.iter().find(|task| task.key == self.selection) else {
            view.title = "Task details".into();
            view.detail = if tasks.is_empty() {
                "Queue a local job to begin. Start the supervisor when you want queued work to run."
                    .into()
            } else {
                "Select a task to see its live state, evidence, and recent decisions.".into()
            };
            return Ok(());
        };
        view.title = task.title.clone();
        view.subtitle = task_status(task);
        let state = task.state.as_str();
        view.can_review = state == "waiting_review";
        view.can_archive = state == "approved";
        view.can_resume =
            matches!(state, "paused" | "blocked" | "failed") && task.next_step < task.step_count;
        view.can_cancel = !task.cancel_requested
            && matches!(
                state,
                "queued"
                    | "starting"
                    | "running"
                    | "paused"
                    | "blocked"
                    | "failed"
                    | "waiting_review"
                    | "needs_revision"
            );
        view.can_attach = task.gameplay
            && matches!(state, "blocked" | "waiting_review")
            && task.next_step == task.step_count;
        view.detail = format!("{}\n\n", task.reason);
        // Provider jobs: the live transcript of the newest attempt, or why it stopped.
        if let Some(attempt) = asscode_providers::attempt_dirs(&self.store.join("attempts"))
            .into_iter()
            .rev()
            .find(|dir| fs::read_to_string(dir.join("task")).is_ok_and(|key| key == task.key))
        {
            if let Ok(reason) = fs::read_to_string(attempt.join("reason.txt")) {
                view.detail.push_str(&format!("Stopped: {}\n\n", reason.trim()));
            }
            if let Some(text) = asscode_providers::live_text(&attempt)
                && !text.is_empty()
            {
                view.detail.push_str(&text);
                view.detail.push_str("\n\n");
                return self.task_activity(&queue, task, view);
            }
        }
        for receipt in queue.receipts(&task.key)? {
            view.detail.push_str(&format!(
                "Step {}: {}\n",
                receipt["step"].as_u64().unwrap_or(0) + 1,
                receipt["outcome"].as_str().unwrap_or("unknown")
            ));
            if let Some(path) = receipt["artifact"].as_str()
                && let Ok(text) = self.worker_artifact(path)
            {
                view.detail.push_str(&format!("{text}\n"));
            }
        }
        self.task_activity(&queue, task, view)
    }

    fn task_activity(&self, queue: &Queue, task: &Task, view: &mut View) -> Result<()> {
        let events = queue.recent_task_events(&task.key)?;
        if !events.is_empty() {
            view.detail.push_str("\nRecent activity\n");
            for event in events {
                view.detail.push_str(&format!(
                    "• {} — {}\n",
                    display_state(&event.state),
                    event.reason
                ));
            }
        }
        Ok(())
    }

    fn worker_artifact(&self, path: &str) -> Result<String> {
        let path = Path::new(path).canonicalize()?;
        ensure!(
            path.starts_with(self.store.join("attempts")),
            "invalid result path"
        );
        let mut value = String::new();
        File::open(path)?
            .take(64 * 1024)
            .read_to_string(&mut value)?;
        Ok(value)
    }

    fn handoff_view(&self, view: &mut View) -> Result<()> {
        let handoffs = optional_store(|| Handoffs::open(&self.store, false))?;
        if let Some(store) = &handoffs {
            for entry in store.list()? {
                let entry = serde_json::to_value(entry)?;
                view.rows.push(Row {
                    key: string(&entry, "key"),
                    title: string(&entry, "title"),
                    subtitle: string(&entry, "file"),
                    state: display_state(&string(&entry, "status")),
                });
            }
        }
        if let Some((title, detail)) = &self.transcript {
            view.title = title.clone();
            view.detail = detail.clone();
        } else if !self.selection.is_empty()
            && let Some(store) = handoffs
        {
            view.title = "Imported handoff".into();
            view.subtitle = self.selection.clone();
            let checkpoints = match optional_store(|| sessions::Store::open(&self.store, false))? {
                Some(sessions) => serde_json::to_value(sessions.list(&self.selection)?)?,
                None => json!([]),
            };
            for checkpoint in checkpoints.as_array().into_iter().flatten() {
                let id = checkpoint["checkpoint_id"].as_i64().unwrap_or_default().to_string();
                let label = format!(
                    "Checkpoint {id} · {} messages",
                    checkpoint["message_count"].as_i64().unwrap_or_default()
                );
                view.checkpoints.push((id, label));
            }
            view.detail = pretty(
                &json!({"handoff":store.show(&self.selection)?, "checkpoints":checkpoints}),
            )?;
        } else {
            view.title = "Handoff and conversation history".into();
            view.detail = if self.settings.handoff_roots.is_empty() {
                "Choose your handoff folder once (the folder that contains .handoffs/ledger.json); it is imported automatically from then on.".into()
            } else {
                format!(
                    "Imported automatically from:\n{}\n\nSelect a handoff to see it, save a conversation export for it, or open one of its saved checkpoints.",
                    self.settings.handoff_roots.join("\n")
                )
            };
        }
        Ok(())
    }

    fn approval_view(&self, view: &mut View) -> Result<()> {
        view.title = "Exact command".into();
        view.detail = "Select a request to see the executable and its arguments.".into();
        let Some(store) = optional_store(|| Approvals::open(&self.store, false))? else {
            return Ok(());
        };
        for approval in store.list()? {
            let key = approval.id.to_string();
            if key == self.selection {
                view.can_decide = approval.state == "pending";
                view.subtitle = format!("Request #{} · {}", key, display_state(&approval.state));
                view.detail = pretty(&serde_json::from_str::<Value>(&approval.exact_command)?)?;
            }
            view.rows.push(Row {
                key,
                title: approval.name,
                subtitle: format!("Request #{}", approval.id),
                state: display_state(&approval.state),
            });
        }
        Ok(())
    }
}

/// The owner's handoff folder when it exists: `~/Documents/to-do tasks` with a ledger.
fn default_handoff_root() -> Option<String> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let documents = glib_documents().unwrap_or_else(|| home.join("Documents"));
    let root = documents.join("to-do tasks");
    root.join(".handoffs/ledger.json")
        .is_file()
        .then(|| root.to_string_lossy().into_owned())
}

fn glib_documents() -> Option<PathBuf> {
    gtk::glib::user_special_dir(gtk::glib::UserDirectory::Documents)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supervisor_starts_with_the_app_and_stops_when_idle() {
        let sandbox = tempfile::tempdir_in("/tmp/opencode").unwrap();
        let store = sandbox.path().join("store");
        let mut backend = Backend::open(store.clone()).unwrap();
        // The test binary has no --supervise mode; use the CLI's supervisor through the same lock protocol.
        let cli = env!("CARGO_MANIFEST_DIR").replace("asscode-app", "../target/debug/asscode");
        let cli = Path::new(&cli).canonicalize().expect("build the CLI first: cargo build");
        backend.service = Some(Command::new(cli).arg("serve").arg(&backend.store).spawn().unwrap());
        backend.starting = true;
        let start = std::time::Instant::now();
        while !supervisor::online(&store).unwrap() {
            assert!(start.elapsed().as_secs() < 10, "supervisor did not come online");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // Already online: autostart does nothing.
        assert!(backend.autostart().unwrap().is_none());
        assert_eq!(backend.apply(Action::Shutdown).unwrap(), "Supervisor stopping.");
        let status = backend.service.take().unwrap().wait().unwrap();
        assert!(status.success());
        assert!(!supervisor::online(&store).unwrap());
    }

    #[test]
    fn handoff_folder_is_remembered_and_checkpoints_listed() {
        let sandbox = tempfile::tempdir_in("/tmp/opencode").unwrap();
        let root = sandbox.path().join("briefs");
        fs::create_dir_all(root.join(".handoffs")).unwrap();
        fs::write(root.join(".handoffs/ledger.json"),
            r#"{"version":1,"entries":[{"file":"normal/Brief.md","title":"Brief","status":"open","archived":null}]}"#).unwrap();
        let store = sandbox.path().join("store");
        let mut backend = Backend::open(store.clone()).unwrap();
        backend.settings.handoff_roots.clear();
        assert!(backend.apply(Action::Import(sandbox.path().display().to_string())).is_err());
        backend.apply(Action::Import(root.display().to_string())).unwrap();
        // A new window remembers the folder and imports it without asking.
        let again = Backend::open(store.clone()).unwrap();
        assert_eq!(again.settings.handoff_roots, [root.display().to_string()]);
        assert_eq!(again.import_roots().unwrap(), 1);
        let export = sandbox.path().join("export.json");
        fs::write(&export, r#"{"info":{"id":"ses_x","title":"T"},"messages":[{"id":"m1","type":"user","text":"hi"}]}"#).unwrap();
        backend.page = 1;
        let key = Handoffs::open(&store, false).unwrap().list().unwrap();
        let key = serde_json::to_value(&key).unwrap()[0]["key"].as_str().unwrap().to_owned();
        assert!(backend.apply(Action::Capture { key: String::new(), path: export.display().to_string() }).is_err());
        backend.apply(Action::Capture { key: key.clone(), path: export.display().to_string() }).unwrap();
        backend.select(key);
        let view = backend.view().unwrap();
        assert_eq!(view.checkpoints.len(), 1);
        assert!(view.checkpoints[0].1.contains("1 messages"));
    }
}

fn task_status(task: &Task) -> String {
    let status = format!(
        "{} · {}/{} steps",
        display_state(&task.state),
        task.next_step,
        task.step_count
    );
    match task.worker_pid {
        Some(pid) => {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |time| time.as_secs() as i64);
            format!(
                "{status} · PID {pid} · {}s elapsed",
                (now - task.updated_at).max(0)
            )
        }
        None => status,
    }
}

fn private_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

fn optional_store<T>(open: impl FnOnce() -> Result<T>) -> Result<Option<T>> {
    match open() {
        Ok(store) => Ok(Some(store)),
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == ErrorKind::NotFound) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

fn display_state(value: &str) -> String {
    value.replace('_', " ")
}

fn string(value: &Value, field: &str) -> String {
    value[field].as_str().unwrap_or_default().to_owned()
}

fn pretty(value: &Value) -> Result<String> {
    Ok(serde_json::to_string_pretty(value)?)
}

fn transcript(export: &Value) -> Result<String> {
    let mut conversation = String::new();
    let messages = export["messages"]
        .as_array()
        .context("checkpoint has no conversation messages")?;
    for message in messages {
        let kind = message["type"].as_str().unwrap_or("message");
        conversation.push_str(&format!("{}\n", kind.to_uppercase()));
        if let Some(text) = message["text"].as_str() {
            conversation.push_str(text);
        } else if let Some(parts) = message["content"].as_array() {
            for part in parts {
                if part["type"] == "reasoning" {
                    continue;
                }
                match part["text"].as_str() {
                    Some(text) => conversation.push_str(text),
                    None => conversation.push_str(&pretty(part)?),
                }
                conversation.push('\n');
            }
        } else {
            conversation.push_str(&pretty(message)?);
        }
        conversation.push_str("\n\n");
    }
    if conversation.is_empty() {
        conversation.push_str("This checkpoint contains no messages.");
    }
    Ok(conversation)
}
