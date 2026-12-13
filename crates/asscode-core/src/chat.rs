//! Chats: conversations with one provider that keep the CLI's own session, so the model remembers. Each message is
//! a turn run in its own process through the same gates as jobs (qualification, plan limits, tools, undo).
//!
//! Layout: `STORE/chats/<id>/chat.json`, `messages.jsonl`, `workdir/` (the CLI's working folder, where it files the
//! session), `turns/<n>/` (prompt, stream, tool log, checkpoints) and `running` (the turn worker's pid while busy).
use anyhow::{Context, Result, bail, ensure};
use asscode_providers::{Job, Provider, Session, Stop, ToolAccess};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub provider: Provider,
    pub model: Option<String>,
    /// The policy whose workspace the tools work in; None = no tools.
    pub policy: Option<PathBuf>,
    #[serde(default)]
    pub session: Session,
    /// What this chat continues (an earlier job's request and answer), given with the first message.
    #[serde(default)]
    pub context: Option<String>,
    pub created: u64,
    pub updated: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Message {
    /// "you", "model" or "error".
    pub role: String,
    pub text: String,
    pub time: u64,
    #[serde(default)]
    pub turn: Option<u32>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn root(store: &Path) -> PathBuf {
    store.join("chats")
}

fn dir(store: &Path, id: &str) -> Result<PathBuf> {
    ensure!(
        !id.is_empty() && id.len() <= 64 && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'),
        "bad chat id"
    );
    Ok(root(store).join(id))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let temporary = path.with_extension("new");
    let _ = fs::remove_file(&temporary);
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(temporary, path)?;
    Ok(())
}

pub fn create(store: &Path, provider: Provider, model: Option<String>, policy: Option<PathBuf>) -> Result<Chat> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let chat = Chat {
        id: format!("chat-{time}"),
        title: "New chat".into(),
        provider,
        model: model.filter(|model| !model.is_empty() && model != "default"),
        policy,
        session: Session::default(),
        context: None,
        created: now(),
        updated: now(),
    };
    let dir = dir(store, &chat.id)?;
    fs::create_dir_all(root(store))?;
    fs::create_dir(&dir)?;
    fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    save(store, &chat)?;
    Ok(chat)
}

pub fn save(store: &Path, chat: &Chat) -> Result<()> {
    write_atomic(&dir(store, &chat.id)?.join("chat.json"), &serde_json::to_vec_pretty(chat)?)
}

pub fn load(store: &Path, id: &str) -> Result<Chat> {
    serde_json::from_slice(&fs::read(dir(store, id)?.join("chat.json")).context("no such chat")?)
        .context("damaged chat")
}

/// Every chat, most recently used first.
pub fn list(store: &Path) -> Vec<Chat> {
    let mut chats: Vec<Chat> = fs::read_dir(root(store))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| serde_json::from_slice(&fs::read(entry.path().join("chat.json")).ok()?).ok())
        .collect();
    chats.sort_by(|a, b| b.updated.cmp(&a.updated).then(b.id.cmp(&a.id)));
    chats
}

pub fn messages(store: &Path, id: &str) -> Vec<Message> {
    let Ok(dir) = dir(store, id) else { return vec![] };
    let Ok(file) = File::open(dir.join("messages.jsonl")) else { return vec![] };
    BufReader::new(file)
        .lines()
        .map_while(|line| line.ok())
        .filter_map(|line| serde_json::from_str(&line).ok())
        .collect()
}

/// A note from AssCode itself in the conversation (for example "stopped by you").
pub fn note(store: &Path, id: &str, text: &str) -> Result<()> {
    append(store, id, &Message { role: "error".into(), text: text.into(), time: now(), turn: None })
}

/// Which chats are open as tabs, in order (`chats/open.json`).
pub fn open_tabs(store: &Path) -> Vec<String> {
    fs::read(root(store).join("open.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|id| load(store, id).is_ok())
        .collect()
}

pub fn save_tabs(store: &Path, ids: &[String]) -> Result<()> {
    fs::create_dir_all(root(store))?;
    write_atomic(&root(store).join("open.json"), &serde_json::to_vec(ids)?)
}

fn append(store: &Path, id: &str, message: &Message) -> Result<()> {
    let mut file =
        OpenOptions::new().append(true).create(true).mode(0o600).open(dir(store, id)?.join("messages.jsonl"))?;
    writeln!(file, "{}", serde_json::to_string(message)?)?;
    Ok(())
}

/// The pid of the turn worker while a turn runs (stale files from a crashed worker are ignored).
pub fn running(store: &Path, id: &str) -> Option<i32> {
    let pid: i32 = fs::read_to_string(dir(store, id).ok()?.join("running")).ok()?.trim().parse().ok()?;
    let alive = unsafe { libc::kill(pid, 0) } == 0;
    alive.then_some(pid)
}

/// A chat's turns (number, folder), oldest first.
pub fn turns(store: &Path, id: &str) -> Vec<(u32, PathBuf)> {
    let Ok(dir) = dir(store, id) else { return vec![] };
    let mut turns: Vec<(u32, PathBuf)> = fs::read_dir(dir.join("turns"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Some((entry.file_name().to_str()?.parse().ok()?, entry.path())))
        .collect();
    turns.sort();
    turns
}

/// Record the owner's message and prepare its turn; the caller then starts `turn_worker` for the returned number.
pub fn send(store: &Path, id: &str, text: &str) -> Result<u32> {
    let text = text.trim();
    ensure!(!text.is_empty(), "type a message first");
    ensure!(text.len() <= 200 * 1024, "the message is too long");
    ensure!(running(store, id).is_none(), "the model is still answering the last message");
    let mut chat = load(store, id)?;
    let number = turns(store, id).last().map_or(1, |(number, _)| number + 1);
    let turn = dir(store, id)?.join("turns").join(number.to_string());
    fs::create_dir_all(&turn)?;
    // Ollama has no session of its own: it gets the conversation so far with every message.
    let prompt = if chat.provider == Provider::Ollama {
        let mut history = String::new();
        for message in messages(store, id).iter().filter(|message| message.role != "error") {
            let who = if message.role == "you" { "Owner" } else { "You (assistant)" };
            history.push_str(&format!("{who}: {}\n\n", message.text));
        }
        if history.is_empty() { text.to_owned() } else { format!("Conversation so far:\n\n{history}Owner: {text}") }
    } else {
        match (&chat.context, chat.session.started) {
            (Some(context), false) => format!("{context}\n\n---\n\nThe owner now says:\n\n{text}"),
            _ => text.to_owned(),
        }
    };
    write_atomic(&turn.join("prompt.txt"), prompt.as_bytes())?;
    append(store, id, &Message { role: "you".into(), text: text.into(), time: now(), turn: Some(number) })?;
    if chat.title == "New chat" {
        let line = text.lines().next().unwrap_or(text);
        chat.title = if line.chars().count() > 60 {
            format!("{}…", line.chars().take(59).collect::<String>())
        } else {
            line.to_owned()
        };
    }
    chat.updated = now();
    save(store, &chat)?;
    Ok(number)
}

/// A chat that continues a finished job: same provider, model and tools; the job's request and answer are shown
/// and given to the model with the first message.
pub fn from_task(store: &Path, key: &str) -> Result<Chat> {
    let spec = crate::queue::Queue::open(store, false)?.spec(key)?;
    let Some(crate::queue::Step::Provider { provider, model, prompt, policy, .. }) =
        spec.steps.iter().find(|step| matches!(step, crate::queue::Step::Provider { .. })).cloned()
    else {
        bail!("only a model job can be continued as a chat");
    };
    let request = fs::read_to_string(&prompt).unwrap_or_else(|_| "(the job's request file is no longer there)".into());
    let answer = asscode_mcp::changes::task_attempts(store, key)
        .iter()
        .rev()
        .find_map(|attempt| {
            let result: serde_json::Value =
                serde_json::from_slice(&fs::read(attempt.join("result.json")).ok()?).ok()?;
            result["answer"].as_str().map(String::from)
        })
        .context("this job has no answer to continue from")?;
    let cap = |text: &str| -> String { text.chars().take(60_000).collect() };
    let mut chat = create(store, provider, model, policy)?;
    chat.title = format!("Continued: {}", spec.title.chars().take(50).collect::<String>());
    chat.context = Some(format!(
        "This chat continues an earlier AssCode job titled \"{}\".\n\nThe job's request was:\n\n{}\n\nYour answer then was:\n\n{}",
        spec.title,
        cap(&request),
        cap(&answer)
    ));
    save(store, &chat)?;
    append(store, &chat.id, &Message { role: "you".into(), text: cap(&request), time: now(), turn: None })?;
    append(store, &chat.id, &Message { role: "model".into(), text: cap(&answer), time: now(), turn: None })?;
    Ok(chat)
}

/// The model's answer so far while a turn runs (with tool calls as the stream shows them).
pub fn live(store: &Path, id: &str) -> Option<String> {
    running(store, id)?;
    let (_, turn) = turns(store, id).pop()?;
    fs::read_to_string(turn.join("stream.txt")).ok()
}

/// Entry point of a turn worker process: `<exe> --chat-turn STORE ID TURN`. Writes the answer (or why there is
/// none) as the next message. Exit 0 on an answer, 3 when blocked, 4 when it failed.
pub fn turn_worker(store: &Path, id: &str, number: u32) -> i32 {
    let outcome = (|| -> Result<std::result::Result<String, Stop>> {
        let chat_dir = dir(store, id)?;
        let turn = chat_dir.join("turns").join(number.to_string());
        let lock =
            OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(chat_dir.join("lock"))?;
        if unsafe { libc::flock(std::os::fd::AsRawFd::as_raw_fd(&lock), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            bail!("another turn of this chat is running");
        }
        write_atomic(&chat_dir.join("running"), std::process::id().to_string().as_bytes())?;
        struct Done(PathBuf);
        impl Drop for Done {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }
        let _done = Done(chat_dir.join("running"));
        let mut chat = load(store, id)?;
        let prompt = fs::read_to_string(turn.join("prompt.txt")).context("the message is missing")?;
        let tools = chat.policy.clone().map(|policy| ToolAccess { policy, store: store.to_path_buf() });
        let job = Job { provider: chat.provider, model: chat.model.clone(), prompt, tools };
        let mut session = chat.session.clone();
        let result = asscode_providers::run_chat(&job, &turn, &chat_dir.join("workdir"), &mut session);
        if result.is_ok() {
            chat.session = session;
        }
        chat.updated = now();
        save(store, &chat)?;
        Ok(result)
    })();
    let (code, message) = match outcome {
        Ok(Ok(answer)) => (0, Message { role: "model".into(), text: answer, time: now(), turn: Some(number) }),
        Ok(Err(Stop::Blocked(reason))) => {
            (3, Message { role: "error".into(), text: format!("Not sent: {reason}"), time: now(), turn: Some(number) })
        }
        Ok(Err(Stop::Failed(error))) => {
            (4, Message { role: "error".into(), text: format!("Failed: {error:#}"), time: now(), turn: Some(number) })
        }
        Err(error) => {
            (4, Message { role: "error".into(), text: format!("Failed: {error:#}"), time: now(), turn: Some(number) })
        }
    };
    let _ = append(store, id, &message);
    code
}

/// File changes this chat's tools made that can still be undone.
pub fn undoable(store: &Path, id: &str) -> usize {
    turns(store, id)
        .iter()
        .map(|(_, turn)| {
            asscode_mcp::changes::changes(&turn.join("undo"))
                .map_or(0, |changes| changes.iter().filter(|change| !change.undone).count())
        })
        .sum()
}

pub fn undo(store: &Path, id: &str) -> Result<asscode_mcp::changes::UndoReport> {
    let dirs: Vec<PathBuf> = turns(store, id).into_iter().map(|(_, turn)| turn).collect();
    asscode_mcp::changes::undo_attempts(&dirs)
}

/// Diffs of this chat's file changes, oldest first.
pub fn diffs(store: &Path, id: &str) -> String {
    let mut text = String::new();
    for (_, turn) in turns(store, id) {
        for change in asscode_mcp::changes::changes(&turn.join("undo")).unwrap_or_default() {
            if !change.undone {
                text.push_str(&change.diff);
                text.push('\n');
            }
        }
    }
    text
}

/// Close nothing on disk: chats stay until deleted. Deleting removes the chat's folder (its CLI session files stay
/// in the CLI's own store).
pub fn delete(store: &Path, id: &str) -> Result<()> {
    ensure!(running(store, id).is_none(), "the model is still answering");
    fs::remove_dir_all(dir(store, id)?)?;
    Ok(())
}
