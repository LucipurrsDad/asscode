use super::*;
use history::search;
use read::{Instructions, item, items, overview};

struct Home {
    _dir: tempfile::TempDir,
    home: PathBuf,
    store: PathBuf,
}

fn put(path: PathBuf, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A home folder with all six apps, each with credentials next to what may be read.
fn home() -> Home {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().canonicalize().unwrap().join("home");
    let store = home.join("store");
    fs::create_dir_all(&store).unwrap();
    put(home.join(".claude/CLAUDE.md"), "Claude rule: tabs.");
    put(home.join(".claude/rules/style.md"), "Claude rule: short names.");
    put(home.join(".claude/agents/reviewer.md"), "---\nname: reviewer\ndescription: Reviews shaders\n---\nBe strict.");
    put(home.join(".claude/skills/bake/SKILL.md"), "# Bake lightmaps\n");
    put(home.join(".claude/projects/-p/memory/MEMORY.md"), "- uses Vulkan\n");
    put(home.join(".claude/.credentials.json"), "CLAUDE-SECRET");
    put(
        home.join(".claude/projects/-p/s1.jsonl"),
        concat!(
            r#"{"type":"user","sessionId":"s1","cwd":"/p/game","timestamp":"2026-12-01T10:00:00Z","message":{"role":"user","content":"Fix the Purple Walrus shader"}}"#,
            "\n",
            r#"{"type":"assistant","sessionId":"s1","cwd":"/p/game","timestamp":"2026-12-01T10:01:00Z","message":{"role":"assistant","content":[{"type":"thinking","thinking":"walrus hidden"},{"type":"tool_use","input":{"command":"grep walrus-tool"}}]}}"#,
            "\n{half a li"
        ),
    );
    put(
        home.join(".config/Claude/claude_desktop_config.json"),
        r#"{"mcpServers":{"figma":{"command":"x","env":{"KEY":"DESKTOP-SECRET"}}}}"#,
    );
    put(home.join("rules/CORE.md"), "Codex rule: run tests.");
    fs::create_dir_all(home.join(".codex")).unwrap();
    std::os::unix::fs::symlink(home.join("rules/CORE.md"), home.join(".codex/AGENTS.md")).unwrap();
    put(home.join(".codex/auth.json"), "CODEX-SECRET");
    put(
        home.join(".codex/sessions/2026/12/02/rollout-1.jsonl"),
        concat!(
            r#"{"timestamp":"2026-12-02T09:00:00Z","type":"session_meta","payload":{"id":"c1","cwd":"/p/tool"}}"#,
            "\n",
            r##"{"timestamp":"2026-12-02T09:00:01Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"# AGENTS.md instructions\nwalrus rule"}]}}"##,
            "\n",
            r#"{"timestamp":"2026-12-02T09:00:02Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"The purple walrus is fixed"}]}}"#,
            "\n"
        ),
    );
    put(home.join(".gemini/GEMINI.md"), "Gemini rule: metric units.");
    put(home.join(".gemini/oauth_creds.json"), "GEMINI-SECRET");
    put(home.join(".cursor/rules/ui.mdc"), "Cursor rule: dark mode.");
    put(home.join(".cursor/mcp.json"), "CURSOR-SECRET");
    put(home.join(".config/opencode/AGENTS.md"), "opencode rule: plan first.");
    put(home.join(".config/opencode/skills/scratch/SKILL.md"), "---\ndescription: Scratch disk\n---\n");
    put(home.join(".local/share/opencode/auth.json"), "OPENCODE-SECRET");
    database(&home.join(".local/share/opencode/opencode.db"));
    Home { _dir: dir, home, store }
}

fn database(path: &Path) -> Connection {
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        r#"PRAGMA journal_mode = WAL;
        CREATE TABLE credential (id TEXT, value TEXT); INSERT INTO credential VALUES ('1', 'purple walrus TOKEN');
        CREATE TABLE account (id TEXT, access_token TEXT);
        CREATE TABLE env_secret (id TEXT, value TEXT);
        CREATE TABLE session_v2 (id TEXT PRIMARY KEY, title TEXT, directory TEXT, share_url TEXT);
        CREATE TABLE session_message (id TEXT, session_id TEXT, type TEXT, time_created INTEGER, data TEXT);
        CREATE TABLE session_part (message_id TEXT, session_id TEXT, type TEXT, time_created INTEGER, data TEXT);
        INSERT INTO session_v2 VALUES ('ses_1', 'Walrus work', '/p/game', 'x');
        INSERT INTO session_message VALUES ('m1', 'ses_1', 'user', 1796300000000, '{"text":"PURPLE walrus again"}');
        INSERT INTO session_message VALUES ('m2', 'ses_1', 'synthetic', 1796300000000, '{"text":"purple walrus noise"}');
        INSERT INTO session_part VALUES ('m3', 'ses_1', 'tool', 1796300001000, '{"text":"purple walrus output"}');"#,
    )
    .unwrap();
    db
}
use rusqlite::Connection;

fn all_on(home: &Home) -> Vec<Source> {
    let mut all = sources_in(&home.store, &home.home);
    all.iter_mut().for_each(|source| source.enabled = true);
    all
}

#[test]
fn everything_is_off_until_the_owner_switches_it_on() {
    let home = home();
    let all = sources_in(&home.store, &home.home);
    assert_eq!(all.len(), 6);
    assert!(all.iter().all(|source| !source.enabled));
    let mut session = Instructions::after(0, &[]);
    session.projects(&all, std::slice::from_ref(&home.home), &|_| false);
    session.apps(&all);
    assert!(session.text.is_empty() && session.report == Default::default());
    assert!(items(&all).0.is_empty() && search(&all, "walrus", None).unwrap().hits.is_empty());
    assert!(item(&all, "claude-code:agents/reviewer.md").is_err());
}

#[test]
fn instructions_come_from_every_app_and_projects_come_first() {
    let home = home();
    let repo = home.home.join("repo");
    put(repo.join("GEMINI.md"), "Repo Gemini rule.");
    put(repo.join(".cursor/rules/a.mdc"), "Repo Cursor rule.");
    put(repo.join(".claude/rules/b.md"), "Repo Claude rule.");
    put(repo.join(".cursor/secret/c.mdc"), "not a rule");
    let all = all_on(&home);
    let mut session = Instructions::after(0, &[]);
    session.projects(&all, std::slice::from_ref(&repo), &|path| path.ends_with(".claude/rules"));
    session.apps(&all);
    for part in ["tabs", "short names", "run tests", "metric units", "plan first", "Repo Gemini", "Repo Cursor"] {
        assert!(session.text.contains(part), "{part}: {}", session.text);
    }
    assert!(session.text.find("Repo Cursor") < session.text.find("tabs"), "the project's come first");
    assert!(!session.text.contains("Repo Claude"), "the policy hides that folder");
    assert!(!session.text.contains("dark mode") && !session.text.contains("not a rule"));
    assert!(!session.text.contains("SECRET"));
    assert!(session.text.contains("from Codex CLI"), "labelled by source");
}

#[test]
fn caps_skip_whole_files_and_say_so_and_nothing_is_given_twice() {
    let home = home();
    put(home.home.join(".claude/rules/huge.md"), &"x".repeat(40 * 1024));
    put(home.home.join(".gemini/GEMINI.md"), "Claude rule: tabs.\n");
    let all = all_on(&home);
    let mut session = Instructions::after(0, &[(PathBuf::from("/own/AGENTS.md"), "opencode rule: plan first.".into())]);
    session.apps(&all);
    let why = |end: &str| {
        session.report.skipped.iter().find(|skip| skip.path.ends_with(end)).map(|skip| skip.reason.clone()).unwrap()
    };
    assert!(why("huge.md").contains("over the"));
    assert!(session.text.contains("short names"), "a smaller file still fits");
    assert!(why("GEMINI.md").contains("same text as"));
    assert!(why(".config/opencode/AGENTS.md").contains("/own/AGENTS.md"));
    let mut full = Instructions::after(SESSION_LIMIT, &[]);
    full.apps(&all);
    assert!(full.text.is_empty() && full.report.skipped.len() >= 4, "nothing is dropped silently");
}

#[test]
fn credentials_are_never_read_even_when_a_glob_names_them() {
    let home = home();
    let shared = home.home.join("shared");
    for name in ["auth.json", ".env", ".env.local", ".credentials.json", "a.key", "b.pem", "oauth_token.json"] {
        put(shared.join(name), "TOP-SECRET walrus");
        put(shared.join("deep").join(name), "TOP-SECRET walrus");
    }
    put(shared.join("notes.md"), "harmless");
    // Links to a credential file under a harmless name, inside and outside the folder.
    std::os::unix::fs::symlink(shared.join("auth.json"), shared.join("inner.md")).unwrap();
    std::os::unix::fs::symlink(home.home.join(".codex/auth.json"), shared.join("named.md")).unwrap();
    for pattern in ["**/*", "auth.json", ".env", "*.md", "named.md", "inner.md", "deep/auth.json"] {
        let globs = |on: bool| if on { vec![pattern.to_owned()] } else { vec![] };
        let source = custom(
            &home.store,
            &shared,
            Globs { instructions: globs(true), memory: globs(true), history: globs(true) },
        );
        let on = std::slice::from_ref(&source);
        let mut session = Instructions::after(0, &[]);
        session.apps(on);
        assert!(!session.text.contains("SECRET"), "{pattern}");
        for entry in items(on).0 {
            assert!(entry.id.ends_with("notes.md"), "{pattern}: {}", entry.id);
        }
        assert!(search(on, "walrus", None).unwrap().hits.is_empty(), "{pattern}");
        for name in ["auth.json", ".env", "inner.md", "named.md", "../.codex/auth.json"] {
            assert!(item(on, &format!("{}:{name}", source.id)).is_err(), "{pattern} {name}");
        }
    }
}

#[test]
fn memory_and_agents_are_listed_with_their_origin_and_read_one_at_a_time() {
    let home = home();
    let all = all_on(&home);
    let (list, _) = items(&all);
    let reviewer = list.iter().find(|entry| entry.id == "claude-code:agents/reviewer.md").unwrap();
    assert_eq!((reviewer.origin.as_str(), reviewer.about.as_str()), ("Claude Code", "Reviews shaders"));
    for id in ["claude-code:skills/bake/SKILL.md", "claude-code:projects/-p/memory/MEMORY.md", "cursor:rules/ui.mdc"] {
        assert!(list.iter().any(|entry| entry.id == id), "{id}");
    }
    assert!(list.iter().any(|entry| entry.id == "claude-desktop:mcp server figma"));
    assert!(!format!("{list:?}").contains("SECRET"));
    assert!(item(&all, "claude-code:agents/reviewer.md").unwrap().1.contains("Be strict."));
    for no in ["claude-code:projects/-p/s1.jsonl", "claude-code:CLAUDE.md", "cursor:mcp.json", "codex:auth.json"] {
        assert!(item(&all, no).is_err(), "{no}");
    }
}

#[test]
fn history_search_finds_what_was_said_in_every_app() {
    let home = home();
    let all = all_on(&home);
    let found = search(&all, "purple walrus", None).unwrap();
    let from: Vec<&str> = found.hits.iter().map(|hit| hit.source.as_str()).collect();
    assert_eq!(from.len(), 3, "{found:?}");
    for app in ["Claude Code", "Codex CLI", "opencode"] {
        assert!(from.contains(&app), "{app}");
    }
    let claude = found.hits.iter().find(|hit| hit.source == "Claude Code").unwrap();
    assert_eq!((claude.session.as_str(), claude.project.as_str(), claude.who.as_str()), ("s1", "/p/game", "you"));
    assert_eq!(history::date(claude.time), "2026-12-01 10:00 UTC");
    assert!(claude.excerpt.contains("Purple Walrus shader"));
    assert!(!format!("{found:?}").contains("TOKEN"));
    assert_eq!(search(&all, "purple walrus", Some("tool")).unwrap().hits.len(), 1, "one project");
    assert!(search(&all, "walrus-tool", None).unwrap().hits.is_empty(), "tool calls are left out");
    assert!(search(&all, "wa", None).is_err());
}

#[test]
fn the_opencode_database_gives_up_nothing_but_sessions_and_is_not_changed() {
    let home = home();
    let folder = home.home.join(".local/share/opencode");
    let path = folder.join("opencode.db");
    for sql in [
        "SELECT value FROM credential",
        "SELECT access_token FROM account",
        "SELECT value FROM env_secret",
        "SELECT count(*) FROM credential",
        "SELECT share_url FROM session_v2",
        "SELECT data FROM session_message UNION SELECT value FROM credential",
        "SELECT sql FROM sqlite_master",
        "ATTACH 'x' AS y",
        "DELETE FROM session_v2",
    ] {
        assert!(!history::can_read(&path, sql), "{sql}");
    }
    assert!(history::can_read(&path, "SELECT title FROM session_v2"));
    let listing = || {
        let mut names: Vec<(String, u64, std::time::SystemTime)> = fs::read_dir(&folder)
            .unwrap()
            .flatten()
            .map(|e| {
                let meta = e.metadata().unwrap();
                (e.file_name().into_string().unwrap(), meta.len(), meta.modified().unwrap())
            })
            .collect();
        names.sort();
        names
    };
    let all = all_on(&home);
    let before = listing();
    assert_eq!(search(&all, "walrus again", None).unwrap().hits.len(), 1);
    assert_eq!(listing(), before, "no journal, no shared memory, no changed time");
    // opencode running: its newest messages are still in the journal.
    let live = Connection::open(&path).unwrap();
    live.execute_batch(
        r#"PRAGMA wal_autocheckpoint = 0;
        INSERT INTO session_message VALUES ('m9', 'ses_1', 'user', 1796300009000, '{"text":"fresh ocelot"}');"#,
    )
    .unwrap();
    let before = listing();
    assert_eq!(search(&all, "fresh ocelot", None).unwrap().hits.len(), 1, "read from the journal");
    assert_eq!(listing(), before);
    live.execute_batch("INSERT INTO session_v2 VALUES ('ses_2', 'still writable', '/', '')").unwrap();
}

#[test]
fn a_missing_folder_is_reported_and_stops_nothing() {
    let home = home();
    fs::remove_dir_all(home.home.join(".codex")).unwrap();
    fs::remove_dir_all(home.home.join(".local/share/opencode")).unwrap();
    let all = all_on(&home);
    let mut session = Instructions::after(0, &[]);
    session.apps(&all);
    assert!(session.text.contains("tabs"));
    let note = session.report.skipped.iter().find(|skip| skip.source == "Codex CLI").unwrap();
    assert!(note.reason.contains("off for this session"));
    let found = search(&all, "purple walrus", None).unwrap();
    assert_eq!(found.hits.len(), 1);
    assert_eq!(found.notes.len(), 2, "{:?}", found.notes);
    assert!(!overview(all.iter().find(|source| source.id == "codex").unwrap()).found);
}

/// Found on the owner's machine: ~/.codex/AGENTS.md is a link, and its target was out of reach.
#[test]
fn a_link_to_a_missing_file_is_reported() {
    let home = home();
    fs::remove_file(home.home.join("rules/CORE.md")).unwrap();
    std::os::unix::fs::symlink("/nowhere/x.md", home.home.join(".claude/rules/gone.md")).unwrap();
    let mut session = Instructions::after(0, &[]);
    session.apps(&all_on(&home));
    for end in [".codex/AGENTS.md", "rules/gone.md"] {
        let note = session.report.skipped.iter().find(|skip| skip.path.ends_with(end)).expect(end);
        assert!(note.reason.contains("missing"), "{}", note.reason);
    }
}

#[test]
fn an_unknown_database_layout_is_a_note_not_a_failure() {
    let home = home();
    let path = home.home.join(".local/share/opencode/opencode.db");
    Connection::open(&path).unwrap().execute_batch("ALTER TABLE session_v2 RENAME TO session_v3").unwrap();
    let found = search(&all_on(&home), "purple walrus", None).unwrap();
    assert_eq!(found.hits.len(), 2);
    assert!(found.notes.iter().any(|note| note.contains("layout")), "{:?}", found.notes);
}

#[test]
fn sources_are_saved_changed_and_removed() {
    let home = home();
    let globs = Globs { instructions: vec!["*.md".into()], ..Default::default() };
    let source = custom(&home.store, &home.home.join("rules"), globs.clone());
    save(&home.store, &source).unwrap();
    assert_eq!(enabled(&home.store), vec![source.clone()]);
    assert_eq!(custom(&home.store, &home.home.join("rules"), globs.clone()).id, "custom-rules-2");
    let mut codex = sources(&home.store).into_iter().find(|source| source.id == "codex").unwrap();
    codex.enabled = true;
    save(&home.store, &codex).unwrap();
    assert_eq!(enabled(&home.store).len(), 2);
    assert!(remove(&home.store, "codex").is_err(), "built-in sources are switched off, not removed");
    remove(&home.store, &source.id).unwrap();
    assert_eq!(enabled(&home.store), vec![codex]);
    let bad = |folder: &str, globs: Globs| save(&home.store, &custom(&home.store, Path::new(folder), globs)).is_err();
    assert!(bad("/", globs.clone()) && bad("/home/x/.ssh", globs.clone()) && bad("/tmp", Globs::default()));
    assert!(bad("/tmp", Globs { history: vec!["../x".into()], ..Default::default() }));
}
