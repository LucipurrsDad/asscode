//! Real chats through the installed CLIs (plan usage: a few tiny requests). Run with `--ignored`.
use asscode_core::chat;
use asscode_providers::Provider;
use std::fs;

fn store() -> tempfile::TempDir {
    let dir = tempfile::tempdir_in("/tmp/opencode").unwrap();
    fs::set_permissions(dir.path(), std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    dir
}

fn last(store: &std::path::Path, id: &str) -> chat::Message {
    chat::messages(store, id).pop().unwrap()
}

fn remembers(provider: Provider, model: Option<&str>) {
    let dir = store();
    let store = dir.path();
    let made = chat::create(store, provider, model.map(String::from), None).unwrap();
    let turn = chat::send(store, &made.id, "Remember the code word OSPREY-58. Reply only OK.").unwrap();
    assert_eq!(chat::turn_worker(store, &made.id, turn), 0, "{:?}", last(store, &made.id));
    let turn = chat::send(store, &made.id, "What was the code word? Reply with it only.").unwrap();
    assert_eq!(chat::turn_worker(store, &made.id, turn), 0, "{:?}", last(store, &made.id));
    let answer = last(store, &made.id);
    assert_eq!(answer.role, "model");
    assert!(answer.text.contains("OSPREY-58"), "the chat forgot: {answer:?}");
    let saved = chat::load(store, &made.id).unwrap();
    assert!(saved.session.started && saved.session.id.is_some());
    assert_eq!(saved.title, "Remember the code word OSPREY-58. Reply only OK.");
    assert_eq!(chat::messages(store, &made.id).len(), 4);
}

#[test]
#[ignore = "uses the Claude plan"]
fn claude_chat_remembers() {
    remembers(Provider::Claude, Some("haiku"));
}

#[test]
#[ignore = "uses the ChatGPT plan"]
fn codex_chat_remembers() {
    remembers(Provider::OpenAi, None);
}

#[test]
#[ignore = "uses the Claude plan"]
fn claude_chat_uses_tools_and_undo() {
    let dir = store();
    let store = dir.path();
    let workspace = store.join("ws");
    fs::create_dir(&workspace).unwrap();
    fs::write(workspace.join("notes.txt"), "alpha\n").unwrap();
    let policy = store.join("policy.toml");
    fs::write(&policy, format!("version = 1\nworkspace = {:?}\nprotected = []\n[commands]\n", workspace)).unwrap();
    let made = chat::create(store, Provider::Claude, Some("haiku".into()), Some(policy)).unwrap();
    let turn = chat::send(store, &made.id, "Use edit_file to change alpha to beta in notes.txt, then tell me the file's contents.").unwrap();
    assert_eq!(chat::turn_worker(store, &made.id, turn), 0, "{:?}", last(store, &made.id));
    assert_eq!(fs::read_to_string(workspace.join("notes.txt")).unwrap(), "beta\n");
    let turn = chat::send(store, &made.id, "Now use bash to append the line gamma to notes.txt (echo gamma >> notes.txt).").unwrap();
    assert_eq!(chat::turn_worker(store, &made.id, turn), 0, "{:?}", last(store, &made.id));
    assert_eq!(fs::read_to_string(workspace.join("notes.txt")).unwrap(), "beta\ngamma\n");
    assert_eq!(chat::undoable(store, &made.id), 2);
    assert!(chat::diffs(store, &made.id).contains("+beta"));
    chat::undo(store, &made.id).unwrap();
    assert_eq!(fs::read_to_string(workspace.join("notes.txt")).unwrap(), "alpha\n");
    assert_eq!(chat::undoable(store, &made.id), 0);
}
