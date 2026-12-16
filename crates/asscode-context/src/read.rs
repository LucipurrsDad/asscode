//! Finding and reading a source's files: instructions for a session, and memory and agents on demand.
use crate::{Source, guard};
use anyhow::{Context, Result, bail};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

/// Files and folders looked at per source, at most (a wrong folder must not hang a session).
const WALK_LIMIT: usize = 200_000;
/// One memory or agent file as given to a model, at most.
pub const ITEM_LIMIT: usize = 32 * 1024;

/// One instruction file a session was given.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct LoadedFile {
    pub source: String,
    pub path: PathBuf,
    pub bytes: usize,
}

/// Something a source had that was not loaded, and why.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Skipped {
    pub source: String,
    pub path: PathBuf,
    pub reason: String,
}

/// What a session was given, strongest first: on conflict an earlier file wins.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Report {
    pub loaded: Vec<LoadedFile>,
    pub skipped: Vec<Skipped>,
}

impl Report {
    pub fn skip(&mut self, source: &str, path: &Path, reason: impl Into<String>) {
        self.skipped.push(Skipped { source: source.into(), path: path.to_path_buf(), reason: reason.into() });
    }

    /// For people: one line per file, in order of precedence.
    pub fn describe(&self) -> String {
        let mut text = String::from("Order of precedence (on conflict the earlier one wins):\n");
        for (index, file) in self.loaded.iter().enumerate() {
            text.push_str(&format!("{}. {}: {} ({} bytes)\n", index + 1, file.source, file.path.display(), file.bytes));
        }
        if !self.skipped.is_empty() {
            text.push_str("\nNot loaded:\n");
            for skipped in &self.skipped {
                text.push_str(&format!("- {}: {} ({})\n", skipped.source, skipped.path.display(), skipped.reason));
            }
        }
        text
    }
}

pub(crate) fn matcher<'a>(globs: impl Iterator<Item = &'a str>) -> Result<GlobSet> {
    let mut set = GlobSetBuilder::new();
    for glob in globs {
        set.add(
            GlobBuilder::new(glob)
                .literal_separator(true)
                .build()
                .with_context(|| format!("invalid pattern {glob}"))?,
        );
    }
    Ok(set.build()?)
}

fn is_pattern(glob: &str) -> bool {
    glob.contains(['*', '?', '[', '{'])
}

/// Files matched in a folder, as paths relative to it.
#[derive(Debug, Default)]
pub(crate) struct Found {
    pub files: Vec<PathBuf>,
    pub skipped: Vec<(PathBuf, String)>,
}

/// The part of a glob before its first wildcard, so only the folders a rule names are walked.
fn fixed_prefix(glob: &str) -> PathBuf {
    glob.split('/').take_while(|part| !is_pattern(part)).collect()
}

/// The files in `root` that `globs` name, sorted. Denied files are left out without being opened.
pub(crate) fn find(root: &Path, globs: &[String], deny: &[&str]) -> Result<Found> {
    let mut found = Found::default();
    let real_root = root.canonicalize().with_context(|| format!("{} does not exist", root.display()))?;
    let set = matcher(globs.iter().map(String::as_str))?;
    let mut starts: Vec<PathBuf> = Vec::new();
    for glob in globs {
        if is_pattern(glob) {
            starts.push(fixed_prefix(glob));
            continue;
        }
        // A file named outright may be a link to wherever the owner keeps it (~/.codex/AGENTS.md often is).
        let relative = PathBuf::from(glob);
        let Ok(real) = root.join(&relative).canonicalize() else {
            if root.join(&relative).is_symlink() {
                found.skipped.push((relative, "a link to a file that is missing or cannot be read".into()));
            }
            continue;
        };
        if !real.is_file() {
            continue;
        }
        if guard::denied(&relative, deny) || guard::denied(real.strip_prefix(&real_root).unwrap_or(&real), deny) {
            found.skipped.push((relative, "credential file, never read".into()));
        } else {
            found.files.push(relative);
        }
    }
    starts.sort();
    starts.dedup();
    let mut seen = 0;
    while let Some(dir) = starts.pop() {
        let Ok(entries) = fs::read_dir(root.join(&dir)) else {
            if root.join(&dir).exists() {
                found.skipped.push((dir, "could not be read".into()));
            }
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > WALK_LIMIT {
                found.skipped.push((dir, format!("more than {WALK_LIMIT} files; the rest was not looked at")));
                starts.clear();
                break;
            }
            let relative = dir.join(entry.file_name());
            let Ok(mut kind) = entry.file_type() else { continue };
            let matched = set.is_match(&relative);
            if guard::denied(&relative, deny) {
                if matched {
                    found.skipped.push((relative, "credential file, never read".into()));
                }
                continue;
            }
            if kind.is_symlink() {
                let Ok(real) = entry.path().canonicalize() else {
                    if matched {
                        found.skipped.push((relative, "a link to a file that is missing or cannot be read".into()));
                    }
                    continue;
                };
                // Links that stay inside the shared folder are fine; the folder is what the owner shared.
                let inside = real.strip_prefix(&real_root).is_ok_and(|inner| !guard::denied(inner, deny));
                if !inside || real.is_dir() {
                    if matched || real.is_dir() {
                        found.skipped.push((relative, "a link out of the shared folder".into()));
                    }
                    continue;
                }
                let Ok(meta) = fs::metadata(&real) else { continue };
                kind = meta.file_type();
            }
            if kind.is_dir() {
                starts.push(relative);
            } else if kind.is_file() && matched {
                found.files.push(relative);
            }
        }
    }
    found.files.sort();
    found.files.dedup();
    Ok(found)
}

/// The text of one found file. `limit` is checked before anything is read.
fn text_of(path: &Path, limit: usize) -> std::result::Result<String, String> {
    let size = fs::metadata(path).map_err(|_| "could not be read".to_owned())?.len();
    if size > limit as u64 {
        return Err(format!("{size} bytes, over the {limit} bytes left"));
    }
    let bytes = fs::read(path).map_err(|_| "could not be read".to_owned())?;
    Ok(String::from_utf8(bytes).map_err(|_| "not a text file".to_owned())?.trim().to_owned())
}

/// Adds instruction files to a session within its limits and keeps the list of what was loaded and what was not.
pub struct Instructions {
    pub text: String,
    pub report: Report,
    /// Where each loaded file's text ends in `text` (bytes), in the order of `report.loaded`.
    pub ends: Vec<usize>,
    left: usize,
    seen: HashMap<String, PathBuf>,
}

impl Instructions {
    /// `used` is what the session's instructions hold already; `given` the files in them (so none is given twice).
    pub fn after(used: usize, given: &[(PathBuf, String)]) -> Self {
        Self {
            text: String::new(),
            report: Report::default(),
            ends: vec![],
            left: crate::SESSION_LIMIT.saturating_sub(used),
            seen: given.iter().map(|(path, text)| (text.trim().to_owned(), path.clone())).collect(),
        }
    }

    /// The session's instructions now hold `used` bytes in all.
    pub fn used(&mut self, used: usize) {
        self.left = crate::SESSION_LIMIT.saturating_sub(used);
    }

    fn add(&mut self, source: &Source, root: &Path, globs: &[String], title: &str, cap: &mut usize) {
        let found = match find(root, globs, source.deny()) {
            Ok(found) => found,
            Err(error) => return self.report.skip(&source.name, root, format!("{error:#}")),
        };
        for (path, reason) in found.skipped {
            self.report.skip(&source.name, &root.join(path), reason);
        }
        for relative in found.files {
            let path = root.join(&relative);
            let text = match text_of(&path, (*cap).min(self.left)) {
                Ok(text) if text.is_empty() => continue,
                Ok(text) => text,
                Err(reason) => {
                    self.report.skip(&source.name, &path, reason);
                    continue;
                }
            };
            if let Some(same) = self.seen.get(&text) {
                let reason = format!("same text as {}, already loaded", same.display());
                self.report.skip(&source.name, &path, reason);
                continue;
            }
            let block = format!("\n\n## {title} ({}, from {})\n{text}", path.display(), source.name);
            *cap = cap.saturating_sub(text.len());
            self.left = self.left.saturating_sub(block.len());
            self.report.loaded.push(LoadedFile { source: source.name.clone(), path: path.clone(), bytes: text.len() });
            self.seen.insert(text, path);
            self.text.push_str(&block);
            self.ends.push(self.text.len());
        }
    }

    /// The sources' own instruction files in the owner's projects (GEMINI.md, .cursor/rules, ...), except those
    /// `hidden` says the policy keeps from models.
    pub fn projects(&mut self, sources: &[Source], roots: &[PathBuf], hidden: &dyn Fn(&Path) -> bool) {
        for source in sources.iter().filter(|source| source.enabled) {
            let Some(rule) = source.rule().filter(|rule| !rule.project.is_empty()) else { continue };
            let mut cap = source.cap_kib as usize * 1024;
            for root in roots.iter().filter(|root| !hidden(root)) {
                let globs: Vec<String> = rule
                    .project
                    .iter()
                    .filter(|glob| !hidden(&root.join(fixed_prefix(glob))))
                    .map(|glob| glob.to_string())
                    .collect();
                self.add(source, root, &globs, "Project instructions", &mut cap);
            }
        }
    }

    /// Every source's own instructions. A folder that is gone switches its source off for this session, with a note.
    pub fn apps(&mut self, sources: &[Source]) {
        for source in sources.iter().filter(|source| source.enabled) {
            if fs::read_dir(&source.folder).is_err() {
                self.report.skip(
                    &source.name,
                    &source.folder,
                    "the folder is missing or cannot be read; this source is off for this session",
                );
                continue;
            }
            let mut cap = source.cap_kib as usize * 1024;
            self.add(source, &source.folder, &source.globs().instructions, "Instructions", &mut cap);
        }
    }
}

/// A memory file, agent, skill or command of another app.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Item {
    /// `<source id>:<path in the source's folder>`.
    pub id: String,
    pub origin: String,
    pub about: String,
}

/// The `description:` of a file's front matter, else its first line of text.
fn about(text: &str) -> String {
    let front = text.strip_prefix("---").and_then(|rest| rest.split_once("\n---"));
    let described = front.and_then(|(front, _)| {
        front.lines().find_map(|line| line.strip_prefix("description:")).map(|line| line.trim().trim_matches('"'))
    });
    let body = front.map_or(text, |(_, body)| body);
    let line = described
        .filter(|line| !line.is_empty() && !line.starts_with(['|', '>']))
        .or_else(|| body.lines().map(|line| line.trim_start_matches(['#', '-', ' '])).find(|line| !line.is_empty()))
        .unwrap_or_default();
    line.chars().take(160).collect()
}

/// Every memory file and agent of the sources that are on, with a line about each, and notes on what is missing.
pub fn items(sources: &[Source]) -> (Vec<Item>, Vec<Skipped>) {
    let (mut items, mut report) = (Vec::new(), Report::default());
    for source in sources.iter().filter(|source| source.enabled) {
        let found = match find(&source.folder, &source.globs().memory, source.deny()) {
            Ok(found) => found,
            Err(error) => {
                report.skip(&source.name, &source.folder, format!("{error:#}"));
                continue;
            }
        };
        for (path, reason) in found.skipped {
            report.skip(&source.name, &source.folder.join(path), reason);
        }
        for relative in found.files {
            let mut start = Vec::new();
            let _ = fs::File::open(source.folder.join(&relative))
                .and_then(|file| std::io::Read::read_to_end(&mut std::io::Read::take(file, 4096), &mut start));
            items.push(Item {
                id: format!("{}:{}", source.id, relative.display()),
                origin: source.name.clone(),
                about: about(&String::from_utf8_lossy(&start)),
            });
        }
        for name in mcp_servers(source) {
            items.push(Item {
                id: format!("{}:mcp server {name}", source.id),
                origin: source.name.clone(),
                about: "an MCP server set up in this app (its name only)".into(),
            });
        }
    }
    (items, report.skipped)
}

/// The names of the MCP servers an app has set up. Their entries can hold tokens and are dropped here.
pub fn mcp_servers(source: &Source) -> Vec<String> {
    let Some(name) = source.rule().and_then(|rule| rule.mcp_servers) else { return vec![] };
    let Ok(bytes) = fs::read(source.folder.join(name)) else { return vec![] };
    let Ok(config) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return vec![] };
    config["mcpServers"].as_object().map(|servers| servers.keys().cloned().collect()).unwrap_or_default()
}

/// One item by its id. Only what `items` lists can be read; history and instructions cannot.
pub fn item(sources: &[Source], id: &str) -> Result<(String, String)> {
    let (source_id, path) = id.split_once(':').context("give an id from the list")?;
    let source = sources
        .iter()
        .find(|source| source.enabled && source.id == source_id)
        .context("that source is not switched on")?;
    let found = find(&source.folder, &source.globs().memory, source.deny())?;
    let Some(relative) = found.files.into_iter().find(|file| file.to_str() == Some(path)) else {
        bail!("that is not one of the listed items");
    };
    let bytes = fs::read(source.folder.join(relative)).context("could not be read")?;
    let mut text = String::from_utf8_lossy(&bytes[..bytes.len().min(ITEM_LIMIT)]).into_owned();
    if bytes.len() > ITEM_LIMIT {
        text.push_str(&format!("\n[cut: the file has {} bytes, the first {ITEM_LIMIT} are shown]", bytes.len()));
    }
    Ok((source.name.clone(), text))
}

/// What a source holds, for Settings and `asscode context`: counts per kind and notes. Opens no history.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Overview {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub folder: PathBuf,
    pub history_folder: Option<PathBuf>,
    pub found: bool,
    pub instructions: Vec<PathBuf>,
    pub memory: usize,
    pub history: usize,
    pub mcp_servers: usize,
    pub notes: Vec<String>,
}

pub fn overview(source: &Source) -> Overview {
    let globs = source.globs();
    let mut view = Overview {
        id: source.id.clone(),
        name: source.name.clone(),
        enabled: source.enabled,
        folder: source.folder.clone(),
        history_folder: source.history_folder.clone(),
        found: source.folder.is_dir(),
        mcp_servers: mcp_servers(source).len(),
        ..Default::default()
    };
    let mut look = |root: &Path, globs: &[String]| match find(root, globs, source.deny()) {
        Ok(found) => {
            view.notes.extend(found.skipped.iter().map(|(path, reason)| format!("{}: {reason}", path.display())));
            found.files
        }
        Err(error) => {
            if !globs.is_empty() {
                view.notes.push(format!("{error:#}"));
            }
            vec![]
        }
    };
    let instructions = look(&source.folder, &globs.instructions);
    let memory = look(&source.folder, &globs.memory).len();
    let history = look(source.history_root(), &globs.history).len();
    (view.instructions, view.memory, view.history) = (instructions, memory, history);
    view.notes.dedup();
    view
}
