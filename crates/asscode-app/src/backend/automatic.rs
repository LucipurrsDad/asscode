//! Session-only desktop handoff assignment. The ledger remains owned by the handoff tool.
use super::*;
use asscode_providers::{Provider, admission};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

pub(super) struct Assignment {
    folder: PathBuf,
    root: PathBuf,
    provider: Provider,
    model: String,
    policy: PathBuf,
    digest: String,
    last: Option<String>,
    imported: Option<SystemTime>,
}

impl Backend {
    pub(super) fn displayed_folder(&self) -> Option<PathBuf> {
        self.settings.handoff_folder.as_ref().or_else(|| self.settings.handoff_roots.first()).map(PathBuf::from)
    }

    pub(super) fn toggle_auto(&mut self, choice: Option<(String, String, PathBuf)>) -> Result<String> {
        let Some((id, model, shown)) = choice else {
            self.automatic = None;
            self.auto_status.clear();
            return Ok("Automatic assignment off. Existing jobs keep their queue state.".into());
        };
        ensure!(self.page == 1 && self.displayed_folder().as_ref() == Some(&shown), "Choose the handoff folder again");
        let folder = shown.canonicalize()?;
        ensure!(folder == shown && folder.is_dir(), "Select the actual folder, not a link");
        let root = ledger_root(&folder).context("Choose a folder with registered handoffs")?;
        let provider = Provider::parse(&id)?;
        ensure!(
            provider != Provider::Ollama
                && self.providers.iter().any(|s| s.available && s.provider == id && s.models.contains(&model)),
            "Choose an available plan provider and model"
        );
        ensure!(!self.settings.tools_off, "Enable AssCode tools in New job first");
        let policy = PathBuf::from(self.settings.policy.as_ref().context("Add the job workspace in Folders first")?);
        let (_, digest) = asscode_policy::profile::Profile::load(&policy)?;
        self.auto_status = format!("{} · {model} · {} · Checking allowance…", provider.label(), folder.display());
        self.automatic = Some(Assignment { folder, root, provider, model, policy, digest, last: None, imported: None });
        Ok("Auto-assign enabled for this folder while the window is open.".into())
    }

    /// Runs on the existing desktop worker, independently of which page is visible.
    pub(crate) fn poll_auto(&mut self) -> bool {
        self.automatic.is_some()
            && self.poll_auto_with(!self.owner_stopped && self.supervisor_online(), admission::auto_handoff)
    }

    fn poll_auto_with(&mut self, online: bool, allowance: impl FnOnce(Provider, Option<&str>) -> Result<f64>) -> bool {
        let Some(mut assignment) = self.automatic.take() else { return false };
        let note = if !online {
            "Waiting for the supervisor".into()
        } else {
            match allowance(assignment.provider, Some(&assignment.model)) {
                Ok(left) if left > 50.0 => match self.assign_next(&mut assignment) {
                    Ok(note) => format!("{left:.1}% weekly left · {note}"),
                    Err(error) => format!("Waiting · {error}"),
                },
                Ok(_) => "Waiting for more than 50% weekly remaining".into(),
                Err(error) => format!("Waiting · {error}"),
            }
        };
        let status = format!(
            "{} · {} · {} · {note}",
            assignment.provider.label(),
            assignment.model,
            assignment.folder.display()
        );
        self.automatic = Some(assignment);
        let changed = status != self.auto_status;
        self.auto_status = status;
        changed
    }

    fn assign_next(&mut self, a: &mut Assignment) -> Result<String> {
        let tasks = Queue::open(&self.store, false)?.list(true)?;
        if let Some(current) = tasks
            .iter()
            .find(|t| t.handoff_key.is_some() && matches!(t.state.as_str(), "queued" | "starting" | "running"))
        {
            return Ok(format!("{} · {}", current.title, current.state));
        }
        if let Some(last) = tasks.iter().find(|t| {
            Some(&t.key) == a.last.as_ref()
                && matches!(t.state.as_str(), "failed" | "blocked" | "paused" | "needs_revision")
        }) {
            return Ok(format!("Check {} in Review before continuing", last.title));
        }
        ensure!(
            !self.settings.tools_off
                && self.settings.policy.as_deref().map(Path::new) == Some(a.policy.as_path())
                && asscode_policy::profile::Profile::load(&a.policy)?.1 == a.digest,
            "Workspace changed. Review Folders and re-enable auto-assign."
        );
        ensure!(
            a.folder.canonicalize()? == a.folder && ledger_root(&a.folder).as_ref() == Some(&a.root),
            "The selected folder or ledger moved"
        );
        let ledger = a.root.join(".handoffs/ledger.json");
        ensure!(ledger.canonicalize()? == ledger, "Ledger must not be a link");
        let modified = ledger.metadata()?.modified()?;
        let mut store = Handoffs::open(&self.store, true)?;
        if a.imported != Some(modified) {
            store.import(&a.root)?;
            a.imported = Some(modified);
        }
        let entries = serde_json::to_value(store.list()?)?;
        let seen: std::collections::HashSet<_> = tasks.iter().filter_map(|t| t.handoff_key.as_deref()).collect();
        let mut skipped = 0;
        for entry in entries.as_array().context("Invalid handoff list")? {
            if entry["source_root"].as_str() != a.root.to_str()
                || entry["status"] != "open"
                || entry["present"] != true
                || !entry["archived"].is_null()
            {
                continue;
            }
            let key = string(entry, "key");
            let relative = PathBuf::from(string(entry, "file"));
            let file = a.root.join(&relative);
            if relative.is_absolute()
                || file.parent() != Some(a.folder.as_path())
                || relative.extension().and_then(|x| x.to_str()) != Some("md")
                || seen.contains(key.as_str())
            {
                continue;
            }
            let Some(text) = read_brief(&file) else {
                skipped += 1;
                continue;
            };
            let title = string(entry, "title");
            let prompt = brief_prompt(&text, false);
            if title.trim().is_empty()
                || title.len() > 512
                || title.chars().any(char::is_control)
                || prompt.len() > 64 * 1024
            {
                skipped += 1;
                continue;
            }
            let job = self.local(
                title.clone(),
                prompt,
                a.provider.id().into(),
                a.model.clone(),
                1,
                None,
                None,
                Some(key),
                Some(a.policy.clone()),
                true,
            )?;
            a.last = Some(job);
            return Ok(format!("Queued {title}"));
        }
        Ok(if skipped == 0 {
            "No new open briefs".into()
        } else {
            format!("Skipped {skipped} unreadable, invalid or restricted briefs")
        })
    }
}

fn read_brief(file: &Path) -> Option<String> {
    if file.file_name()?.to_str()?.starts_with('.')
        || asscode_policy::secrets::looks_secret(file)
        || asscode_policy::secrets::is_rules_file(file)
    {
        return None;
    }
    let f = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(file).ok()?;
    let info = f.metadata().ok()?;
    if !info.is_file() || info.nlink() != 1 || info.len() > 65536 {
        return None;
    }
    let mut text = String::new();
    f.take(65537).read_to_string(&mut text).ok()?;
    (!text.trim().is_empty() && !text.contains('\0')).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use asscode_core::queue::Outcome;

    #[test]
    fn handoff_toggle_pins_folder_and_only_assigns_fresh_open_briefs() -> Result<()> {
        let sandbox = tempfile::tempdir_in("/tmp/opencode")?;
        let root = sandbox.path().join("briefs");
        let selected = root.join("normal");
        let nested = selected.join("nested");
        fs::create_dir_all(&nested)?;
        fs::create_dir_all(root.join(".handoffs"))?;
        let ledger = root.join(".handoffs/ledger.json");
        let mut entries = Vec::new();
        for (name, status) in [
            ("normal/A.md", "done"),
            ("normal/B.md", "in_progress"),
            ("normal/C.md", "open"),
            ("normal/D.md", "open"),
            ("normal/nested/Other.md", "open"),
            ("normal/E.md", "open"),
            ("normal/Link.md", "open"),
            ("normal/Missing.md", "open"),
        ] {
            entries.push(json!({"file":name,"status":status,"title":name,"archived":if name=="normal/C.md" {Some("yesterday")} else {None}}));
            if !name.ends_with("Link.md") && !name.ends_with("Missing.md") {
                fs::write(root.join(name), format!("work on {name}"))?;
            }
        }
        std::os::unix::fs::symlink(nested.join("Other.md"), selected.join("Link.md"))?;
        fs::write(selected.join("Unregistered.md"), "no")?;
        let original = serde_json::to_vec(&json!({"version":1,"entries":entries}))?;
        fs::write(&ledger, &original)?;
        let policy = sandbox.path().join("policy.toml");
        fs::write(&policy, format!("version = 1\nworkspace = {root:?}\nprotected = []\n[commands]\n"))?;
        let store = sandbox.path().join("store");
        let mut desktop = Backend::open(store.clone())?;
        desktop.navigate(1);
        desktop.apply(Action::Import(selected.display().to_string()))?;
        desktop.apply(Action::Folders(Some(policy.display().to_string())))?;
        desktop.providers = vec![asscode_providers::Status {
            provider: "claude".into(),
            label: "Claude".into(),
            available: true,
            models: vec!["default".into()],
            ..Default::default()
        }];
        let enable = || Action::AutoHandoffs(Some(("claude".into(), "default".into(), selected.clone())));
        let mut queue = Queue::open(&store, true)?;
        assert!(!desktop.poll_auto_with(true, |_, _| panic!()));
        desktop.apply(enable())?;
        assert!(desktop.view()?.auto_on);
        desktop.apply(Action::Import(nested.display().to_string()))?;
        assert!(desktop.apply(enable()).is_err());
        desktop.poll_auto_with(false, |_, _| panic!());
        desktop.poll_auto_with(true, |_, _| Ok(50.0));
        desktop.poll_auto_with(true, |_, _| bail!("stale"));
        assert!(queue.list(true)?.is_empty());
        let poll = |b: &mut Backend| {
            b.poll_auto_with(true, |p, m| {
                assert_eq!((p, m), (Provider::Claude, Some("default")));
                Ok(60.0)
            })
        };
        poll(&mut desktop);
        poll(&mut desktop);
        assert_eq!(desktop.view()?.shown_folder, nested);
        let rows = queue.list(true)?;
        assert_eq!(rows.len(), 1, "{}", desktop.auto_status);
        assert_eq!(rows[0].title, "normal/D.md");
        assert!(rows[0].key.starts_with(asscode_core::queue::AUTO_HANDOFF));
        let first = queue.claim(false)?.unwrap();
        let Step::Provider { prompt, policy: active, .. } = first.step else { panic!() };
        assert!(fs::read_to_string(prompt)?.contains("work on normal/D.md"));
        assert_eq!(active, Some(policy));
        poll(&mut desktop);
        assert_eq!(queue.list(true)?.len(), 1);
        queue.finish(&first.key, Outcome::Complete, None)?;
        poll(&mut desktop);
        let second = queue.claim(false)?.unwrap();
        assert_eq!(queue.spec(&second.key)?.title, "normal/E.md");
        queue.finish(&second.key, Outcome::Failed, None)?;
        poll(&mut desktop);
        assert!(desktop.auto_status.contains("Review"));
        desktop.apply(Action::AutoHandoffs(None))?;
        assert!(!desktop.view()?.auto_on);
        assert!(!desktop.poll_auto_with(true, |_, _| panic!()));
        desktop.apply(Action::Import(selected.display().to_string()))?;
        desktop.apply(enable())?;
        poll(&mut desktop);
        assert_eq!(queue.list(true)?.len(), 2);
        assert_eq!(fs::read(ledger)?, original);
        assert!(Backend::open(store)?.automatic.is_none());
        Ok(())
    }
}
