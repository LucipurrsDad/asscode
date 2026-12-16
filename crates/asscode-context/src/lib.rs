//! Shared context: the instructions, memory, agents and history that the owner's other agent apps already keep.
//!
//! A context source is a folder the owner shares plus a small rule saying what in it is instructions, what is memory
//! and what is history. Files are read where they live, every time: nothing is copied, indexed or cached, and nothing
//! in this crate writes into a source's folder. Every source is off until the owner switches it on (Settings).
//!
//! What another app wrote is context, never authority: callers label it with its origin and say so.
pub mod guard;
pub mod history;
pub mod read;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

/// Instructions one source may add to a session, unless the owner sets another cap.
pub const DEFAULT_CAP_KIB: u64 = 32;
/// Instructions in a whole session (AssCode's, the project's and every source's). The Claude CLI takes them as one
/// command-line argument, which Linux limits to 128 KiB.
pub const SESSION_LIMIT: usize = 96 * 1024;

/// How a source's history is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Claude Code: one JSON object per line, messages under `message`.
    Claude,
    /// Codex CLI: one JSON object per line, messages under `payload`.
    Codex,
    /// opencode 2.x: one SQLite database, which also holds sign-in tokens (see `history`).
    OpenCode,
    /// Anything else: plain text lines.
    Text,
}

/// What in an app's folder is what. Globs are relative to the folder; anything no glob names is never read.
pub struct Rule {
    pub id: &'static str,
    pub name: &'static str,
    /// The app's folder under the home folder.
    pub folder: &'static str,
    /// A second folder, for an app that keeps its history apart from its settings.
    pub history_folder: Option<&'static str>,
    pub instructions: &'static [&'static str],
    pub memory: &'static [&'static str],
    pub history: &'static [&'static str],
    pub format: Format,
    /// Instruction files in the owner's projects that belong to this app. (AGENTS.md and CLAUDE.md are not listed:
    /// AssCode reads a project's own ones in every session, with or without sources.)
    pub project: &'static [&'static str],
    /// Files in the folder that are never read, on top of the deny list for every source.
    pub deny: &'static [&'static str],
    /// A JSON file whose `mcpServers` names may be listed (names only; the entries can hold tokens).
    pub mcp_servers: Option<&'static str>,
}

/// The built-in rules. Codex CLI and opencode paths were checked on disk on 2026-12-15 (opencode 2.5.1).
pub const RULES: [Rule; 6] = [
    Rule {
        id: "claude-code",
        name: "Claude Code",
        folder: ".claude",
        history_folder: None,
        instructions: &["CLAUDE.md", "rules/**/*.md"],
        memory: &["agents/**/*.md", "commands/**/*.md", "skills/*/SKILL.md", "projects/*/memory/**/*.md"],
        history: &["projects/**/*.jsonl"],
        format: Format::Claude,
        project: &[".claude/rules/**/*.md"],
        deny: &[".credentials.json"],
        mcp_servers: None,
    },
    Rule {
        id: "claude-desktop",
        name: "Claude desktop",
        folder: ".config/Claude",
        history_folder: None,
        instructions: &[],
        memory: &[],
        history: &[],
        format: Format::Text,
        project: &[],
        deny: &[],
        mcp_servers: Some("claude_desktop_config.json"),
    },
    Rule {
        id: "codex",
        name: "Codex CLI",
        folder: ".codex",
        history_folder: None,
        instructions: &["AGENTS.md"],
        memory: &["prompts/**/*.md", "skills/**/SKILL.md"],
        history: &["sessions/**/*.jsonl", "archived_sessions/**/*.jsonl"],
        format: Format::Codex,
        project: &[],
        deny: &["auth.json"],
        mcp_servers: None,
    },
    Rule {
        id: "gemini",
        name: "Gemini CLI",
        folder: ".gemini",
        history_folder: None,
        instructions: &["GEMINI.md"],
        memory: &[],
        history: &[],
        format: Format::Text,
        project: &["GEMINI.md"],
        deny: &["oauth_creds.json", "google_accounts.json"],
        mcp_servers: None,
    },
    Rule {
        id: "cursor",
        name: "Cursor",
        folder: ".cursor",
        history_folder: None,
        instructions: &[],
        memory: &["rules/**/*.md", "rules/**/*.mdc"],
        history: &[],
        format: Format::Text,
        project: &[".cursorrules", ".cursor/rules/**/*.md", ".cursor/rules/**/*.mdc"],
        deny: &[],
        mcp_servers: None,
    },
    Rule {
        id: "opencode",
        name: "opencode",
        folder: ".config/opencode",
        history_folder: Some(".local/share/opencode"),
        instructions: &["AGENTS.md"],
        memory: &["agent/**/*.md", "agents/**/*.md", "command/**/*.md", "commands/**/*.md", "skills/*/SKILL.md"],
        history: &["opencode.db"],
        format: Format::OpenCode,
        project: &[],
        deny: &["auth.json", "mcp-auth.json"],
        mcp_servers: None,
    },
];

/// The owner's own source: which files in the folder are what.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Globs {
    pub instructions: Vec<String>,
    pub memory: Vec<String>,
    pub history: Vec<String>,
}

/// One source as the owner set it up.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub folder: PathBuf,
    #[serde(default)]
    pub history_folder: Option<PathBuf>,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_cap")]
    pub cap_kib: u64,
    /// Set for a custom source, None for a built-in rule.
    #[serde(default)]
    pub custom: Option<Globs>,
}

fn default_cap() -> u64 {
    DEFAULT_CAP_KIB
}

impl Source {
    pub fn rule(&self) -> Option<&'static Rule> {
        if self.custom.is_some() { None } else { RULES.iter().find(|rule| rule.id == self.id) }
    }

    /// Instruction, memory and history globs.
    pub fn globs(&self) -> Globs {
        if let Some(globs) = &self.custom {
            return globs.clone();
        }
        let owned = |globs: &[&str]| globs.iter().map(|glob| glob.to_string()).collect();
        self.rule().map_or_else(Globs::default, |rule| Globs {
            instructions: owned(rule.instructions),
            memory: owned(rule.memory),
            history: owned(rule.history),
        })
    }

    pub fn deny(&self) -> &'static [&'static str] {
        self.rule().map_or(&[], |rule| rule.deny)
    }

    pub fn format(&self) -> Format {
        self.rule().map_or(Format::Text, |rule| rule.format)
    }

    pub fn history_root(&self) -> &Path {
        self.history_folder.as_deref().unwrap_or(&self.folder)
    }
}

fn file(store: &Path) -> PathBuf {
    store.join("context-sources.json")
}

/// Every source: the six built-in ones (off, at their usual folders, until the owner changes them), then the owner's.
pub fn sources(store: &Path) -> Vec<Source> {
    sources_in(store, &std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default())
}

pub fn sources_in(store: &Path, home: &Path) -> Vec<Source> {
    let saved: Vec<Source> =
        fs::read(file(store)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    let mut all: Vec<Source> = RULES
        .iter()
        .map(|rule| {
            saved.iter().find(|source| source.custom.is_none() && source.id == rule.id).cloned().unwrap_or_else(|| {
                Source {
                    id: rule.id.into(),
                    name: rule.name.into(),
                    folder: home.join(rule.folder),
                    history_folder: rule.history_folder.map(|folder| home.join(folder)),
                    enabled: false,
                    cap_kib: DEFAULT_CAP_KIB,
                    custom: None,
                }
            })
        })
        .collect();
    all.extend(saved.into_iter().filter(|source| source.custom.is_some()));
    all
}

pub fn enabled(store: &Path) -> Vec<Source> {
    sources(store).into_iter().filter(|source| source.enabled).collect()
}

/// Save one source (added when its id is new).
pub fn save(store: &Path, source: &Source) -> Result<()> {
    check(source)?;
    let mut all = sources(store);
    match all.iter_mut().find(|known| known.id == source.id) {
        Some(known) => *known = source.clone(),
        None => all.push(source.clone()),
    }
    write(store, &all)
}

/// Forget a custom source (nothing in its folder is touched).
pub fn remove(store: &Path, id: &str) -> Result<()> {
    let mut all = sources(store);
    let before = all.len();
    all.retain(|source| source.custom.is_none() || source.id != id);
    ensure!(all.len() < before, "only a source you added can be removed");
    write(store, &all)
}

/// A custom source for `folder`, switched on. Its id is made from the folder's name.
pub fn custom(store: &Path, folder: &Path, globs: Globs) -> Source {
    let name = folder.file_name().map_or_else(|| "folder".into(), |name| name.to_string_lossy().into_owned());
    let slug: String =
        name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let base = format!("custom-{}", slug.trim_matches('-'));
    let taken = sources(store);
    let id = (1..)
        .map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") })
        .find(|id| taken.iter().all(|source| source.id != *id))
        .expect("a free id");
    Source {
        id,
        name,
        folder: folder.to_path_buf(),
        history_folder: None,
        enabled: true,
        cap_kib: DEFAULT_CAP_KIB,
        custom: Some(globs),
    }
}

fn check(source: &Source) -> Result<()> {
    ensure!(source.folder.is_absolute(), "choose a folder");
    ensure!(source.cap_kib > 0, "the size cap must be at least 1 KiB");
    let home = std::env::var_os("HOME").map(PathBuf::from);
    for folder in [Some(&source.folder), source.history_folder.as_ref()].into_iter().flatten() {
        let real = folder.canonicalize().unwrap_or_else(|_| folder.clone());
        ensure!(
            real != Path::new("/") && home.as_ref().is_none_or(|home| !home.starts_with(&real)),
            "choose the app's own folder, not / or your whole home folder"
        );
        ensure!(!guard::secret_folder(&real), "that folder holds keys; it cannot be shared");
    }
    if let Some(globs) = &source.custom {
        let all = || globs.instructions.iter().chain(&globs.memory).chain(&globs.history);
        ensure!(all().next().is_some(), "name at least one kind of file, for example *.md as instructions");
        for glob in all() {
            ensure!(!glob.starts_with('/') && !glob.contains(".."), "{glob}: patterns are relative to the folder");
        }
        read::matcher(all().map(String::as_str))?;
    }
    Ok(())
}

fn write(store: &Path, all: &[Source]) -> Result<()> {
    let temporary = store.join("context-sources.json.new");
    let _ = fs::remove_file(&temporary);
    let mut out = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temporary)?;
    out.write_all(&serde_json::to_vec_pretty(all)?)?;
    out.sync_all()?;
    fs::rename(temporary, file(store)).context("could not save the context sources")
}

#[cfg(test)]
mod tests;
