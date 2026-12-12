//! Desktop notifications (what notify-send does: org.freedesktop.Notifications over D-Bus): a 10-second popup that
//! stays in the desktop's notification history, for the moments AssCode needs the owner or has finished something.
//! Runs as a thread of the supervisor (one per store, and it keeps running while jobs do, also with the window
//! closed). Only changes are announced: whatever was already pending when it started stays quiet.
use gtk::glib::prelude::ToVariant;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

/// How long the popup stays on screen (the notification itself stays in the history).
const POPUP_MS: i32 = 10_000;

/// What the notifier looks at, at one moment.
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Snapshot {
    /// Job key -> (state, title, reason).
    pub jobs: BTreeMap<String, (String, String, String)>,
    /// Chat id -> (answering now, title).
    pub chats: BTreeMap<String, (bool, String)>,
    /// Pending question id -> question.
    pub questions: BTreeMap<String, String>,
    /// Pending command approval id -> command name.
    pub approvals: BTreeMap<String, String>,
    /// Pending setting request id -> setting.
    pub requests: BTreeMap<String, String>,
    /// Finished background jobs (id -> command, exit status).
    pub finished_jobs: BTreeMap<String, (String, String)>,
}

fn short(text: &str, length: usize) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    if line.chars().count() > length { format!("{}…", line.chars().take(length).collect::<String>()) } else { line.to_owned() }
}

/// The notifications for what changed between two snapshots: (title, body).
pub fn changes(before: &Snapshot, now: &Snapshot) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (key, (state, title, reason)) in &now.jobs {
        let was = before.jobs.get(key).map(|(state, ..)| state.as_str());
        if was == Some(state.as_str()) {
            continue;
        }
        match state.as_str() {
            "waiting_review" => out.push(("Job ready for review".to_owned(), short(title, 120))),
            "failed" => out.push(("Job failed".to_owned(), format!("{} — {}", short(title, 80), short(reason, 120)))),
            "blocked" => out.push(("Job blocked".to_owned(), format!("{} — {}", short(title, 80), short(reason, 120)))),
            _ => {}
        }
    }
    for (id, (answering, title)) in &now.chats {
        if !answering && before.chats.get(id).is_some_and(|(was, _)| *was) {
            out.push(("Answer ready".to_owned(), format!("Chat: {}", short(title, 120))));
        }
    }
    for (id, question) in &now.questions {
        if !before.questions.contains_key(id) {
            out.push(("A model asks you".to_owned(), short(question, 200)));
        }
    }
    for (id, name) in &now.approvals {
        if !before.approvals.contains_key(id) {
            out.push(("Command waiting for your approval".to_owned(), short(name, 120)));
        }
    }
    for (id, setting) in &now.requests {
        if !before.requests.contains_key(id) {
            out.push((format!("A model asks to switch on {setting}"), "Answer in AssCode's Settings question.".to_owned()));
        }
    }
    for (id, (command, status)) in &now.finished_jobs {
        if !before.finished_jobs.contains_key(id) {
            out.push((format!("Background job finished ({status})"), short(command, 120)));
        }
    }
    out
}

/// The store as it is now (anything unreadable is simply left out).
pub fn snapshot(store: &Path) -> Snapshot {
    let mut now = Snapshot::default();
    let online = asscode_core::supervisor::online(store).unwrap_or(false);
    if let Ok(queue) = asscode_core::queue::Queue::open(store, false)
        && let Ok(tasks) = queue.list(online)
    {
        for task in tasks {
            now.jobs.insert(task.key, (task.state, task.title, task.reason));
        }
    }
    for chat in asscode_core::chat::list(store) {
        let answering = asscode_core::chat::running(store, &chat.id).is_some();
        now.chats.insert(chat.id, (answering, chat.title));
    }
    for question in asscode_store::questions::pending(store) {
        now.questions.insert(question.id, question.question);
    }
    if let Ok(approvals) = asscode_store::approvals::Approvals::open(store, false)
        && let Ok(pending) = approvals.list()
    {
        for request in pending.into_iter().filter(|request| request.state == "pending") {
            now.approvals.insert(request.id.to_string(), request.name);
        }
    }
    for request in asscode_store::settings::pending(store) {
        now.requests.insert(request.id, request.setting);
    }
    for entry in fs::read_dir(asscode_mcp::background::jobs_dir(store)).into_iter().flatten().flatten() {
        let dir = entry.path();
        let Ok(done) = fs::read(dir.join("done.json")) else { continue };
        let done: serde_json::Value = serde_json::from_slice(&done).unwrap_or_default();
        let spec: serde_json::Value = fs::read(dir.join("spec.json")).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        let status = if done["timed_out"] == true {
            "timed out".to_owned()
        } else {
            match done["code"].as_i64() {
                Some(0) => "exit 0".to_owned(),
                Some(code) => format!("exit {code}"),
                None => "stopped".to_owned(),
            }
        };
        now.finished_jobs.insert(entry.file_name().to_string_lossy().into_owned(), (spec["command"].as_str().unwrap_or_default().to_owned(), status));
    }
    now
}

/// One desktop notification: a 10-second popup that stays in the history (not transient), under AssCode's name.
pub fn send(title: &str, body: &str) -> anyhow::Result<()> {
    use gtk::{gio, glib};
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?;
    let hints = glib::VariantDict::new(None);
    hints.insert("desktop-entry", "org.asscode.Desktop");
    let parameters = glib::Variant::tuple_from_iter([
        "AssCode".to_variant(),
        0u32.to_variant(),
        "org.asscode.Desktop".to_variant(),
        title.to_variant(),
        body.to_variant(),
        Vec::<String>::new().to_variant(),
        hints.end(),
        POPUP_MS.to_variant(),
    ]);
    bus.call_sync(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Notify",
        Some(&parameters),
        None,
        gio::DBusCallFlags::NONE,
        5000,
        gio::Cancellable::NONE,
    )?;
    Ok(())
}

/// The owner's own store (notifications are for it; test stores stay quiet unless ASSCODE_NOTIFY=1).
fn is_owners_store(store: &Path) -> bool {
    if std::env::var_os("ASSCODE_NOTIFY").is_some() {
        return true;
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    match (data.map(|data| data.join("asscode")).and_then(|path| path.canonicalize().ok()), store.canonicalize()) {
        (Some(owners), Ok(store)) => owners == store,
        _ => false,
    }
}

/// Watch the store every 2 seconds and announce what changed.
pub fn watch(store: PathBuf) {
    if !is_owners_store(&store) {
        return;
    }
    let mut before = snapshot(&store);
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let now = snapshot(&store);
        for (title, body) in changes(&before, &now).into_iter().take(5) {
            let _ = send(&title, &body);
        }
        before = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changes_are_announced() {
        let mut before = Snapshot::default();
        before.jobs.insert("j1".into(), ("running".into(), "Bake the barrels".into(), String::new()));
        before.jobs.insert("j2".into(), ("waiting_review".into(), "Old job".into(), String::new()));
        before.chats.insert("c1".into(), (true, "Fix the menu".into()));
        before.questions.insert("q1".into(), "Old question?".into());
        let mut now = before.clone();
        assert!(changes(&before, &now).is_empty(), "nothing changed, nothing said");
        now.jobs.insert("j1".into(), ("waiting_review".into(), "Bake the barrels".into(), String::new()));
        now.jobs.insert("j3".into(), ("failed".into(), "Render".into(), "worker exceeded its time budget".into()));
        now.chats.insert("c1".into(), (false, "Fix the menu".into()));
        now.questions.insert("q2".into(), "Which colour?".into());
        now.approvals.insert("7".into(), "deploy".into());
        now.requests.insert("r1".into(), "network".into());
        now.finished_jobs.insert("b1".into(), ("blender -b scene.blend".into(), "exit 0".into()));
        let said = changes(&before, &now);
        let titles: Vec<&str> = said.iter().map(|(title, _)| title.as_str()).collect();
        assert_eq!(titles, vec![
            "Job ready for review", "Job failed", "Answer ready", "A model asks you", "Command waiting for your approval",
            "A model asks to switch on network", "Background job finished (exit 0)",
        ]);
        assert!(said[1].1.contains("time budget") && said[3].1 == "Which colour?");
        assert!(!titles.iter().any(|title| title.contains("Old")), "what was already there stays quiet");
    }
}

#[cfg(test)]
mod live {
    /// Sends one real notification to the desktop (manual check: cargo test -- --ignored sends_a_real_notification).
    #[test]
    #[ignore = "shows a notification on the desktop"]
    fn sends_a_real_notification() {
        super::send("AssCode notifications work", "This is a test: a 10-second popup that stays in your notification history.").unwrap();
    }
}
