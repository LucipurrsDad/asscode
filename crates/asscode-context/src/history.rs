//! Searching other apps' past sessions. History is only ever searched, never loaded: a result is the session, its
//! date and project and a short excerpt of what the owner or the model said. Tool output, hidden reasoning and system
//! text are left out; they are long, and tool output is where secrets turn up.
use crate::{Format, Source, read};
use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use regex::Regex;
use rusqlite::{
    Connection, OpenFlags,
    hooks::{AuthAction, AuthContext, Authorization},
};
use serde::Serialize;
use serde_json::Value;
use std::{
    fs::{self, File},
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub const RESULTS: usize = 20;
/// Matches shown from one session, so a long session does not push out the others.
const PER_SESSION: usize = 3;
const EXCERPT: usize = 240;
const TIME_LIMIT: Duration = Duration::from_secs(20);
/// Longer lines are skipped and counted (a pasted image, for example).
const LINE_LIMIT: usize = 16 * 1024 * 1024;

/// The only columns AssCode reads in opencode's database. The same file holds the owner's sign-in tokens, API keys and
/// secrets (`account`, `control_account`, `credential`, `env_secret`, ...): SQLite itself refuses every statement that
/// names anything but these.
const OPENCODE_COLUMNS: [(&str, &[&str]); 3] = [
    ("session_v2", &["id", "title", "directory"]),
    ("session_message", &["session_id", "type", "time_created", "data"]),
    ("session_part", &["session_id", "type", "time_created", "data"]),
];

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Hit {
    pub source: String,
    pub session: String,
    /// Seconds since 1970 (0 when the app did not note it).
    pub time: u64,
    pub project: String,
    pub who: String,
    pub excerpt: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Found {
    /// Newest first.
    pub hits: Vec<Hit>,
    /// What was not searched, and why.
    pub notes: Vec<String>,
}

struct Query {
    words: Regex,
    /// A quick test on a raw JSON line, when the phrase looks the same there.
    raw: Option<regex::bytes::Regex>,
    plain: String,
    started: Instant,
}

impl Query {
    fn late(&self) -> bool {
        self.started.elapsed() > TIME_LIMIT
    }

    fn excerpt(&self, text: &str) -> Option<String> {
        let found = self.words.find(text)?;
        let before: String = {
            let start: Vec<char> = text[..found.start()].chars().rev().take(EXCERPT / 3).collect();
            start.into_iter().rev().collect()
        };
        let rest: String = text[found.start()..].chars().take(EXCERPT - before.chars().count()).collect();
        Some(format!("{before}{rest}").split_whitespace().collect::<Vec<_>>().join(" "))
    }
}

/// Search the history of every source that is on for `phrase` (any case). `project` limits it to sessions whose
/// folder contains that text.
pub fn search(sources: &[Source], phrase: &str, project: Option<&str>) -> Result<Found> {
    let phrase = phrase.trim();
    ensure!(phrase.chars().count() >= 3, "search for at least 3 characters");
    ensure!(phrase.chars().count() <= 200, "search for a shorter phrase");
    let pattern = format!("(?i){}", regex::escape(phrase));
    let simple = phrase.is_ascii() && !phrase.contains(['"', '\\', '\t']);
    let query = Query {
        words: Regex::new(&pattern)?,
        raw: if simple { Some(regex::bytes::Regex::new(&pattern)?) } else { None },
        plain: phrase.to_ascii_lowercase(),
        started: Instant::now(),
    };
    let mut result = Found::default();
    for source in sources.iter().filter(|source| source.enabled) {
        let globs = source.globs().history;
        if globs.is_empty() {
            continue;
        }
        let root = source.history_root();
        let found = match read::find(root, &globs, source.deny()) {
            Ok(found) => found,
            Err(error) => {
                result.notes.push(format!("{}: {error:#}; its history was not searched", source.name));
                continue;
            }
        };
        for (path, reason) in found.skipped {
            result.notes.push(format!("{}: {} was not searched ({reason})", source.name, path.display()));
        }
        let files: Vec<PathBuf> = found.files.iter().map(|file| root.join(file)).collect();
        let searched: Vec<Found> = files
            .par_iter()
            .map(|path| {
                let outcome = match source.format() {
                    Format::OpenCode => opencode(source, path, &query),
                    format => lines(source, format, path, &query),
                };
                outcome.unwrap_or_else(|error| Found {
                    hits: vec![],
                    notes: vec![format!("{}: {} was not searched ({error:#})", source.name, path.display())],
                })
            })
            .collect();
        for one in searched {
            result.hits.extend(one.hits);
            result.notes.extend(one.notes);
        }
    }
    if query.late() {
        result.notes.push(format!("stopped after {} seconds; not everything was searched", TIME_LIMIT.as_secs()));
    }
    if let Some(project) = project.map(str::to_lowercase).filter(|project| !project.is_empty()) {
        result.hits.retain(|hit| hit.project.to_lowercase().contains(&project));
    }
    result.hits.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| a.session.cmp(&b.session)));
    let mut shown: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let total = result.hits.len();
    result.hits.retain(|hit| {
        let count = shown.entry(format!("{}:{}", hit.source, hit.session)).or_default();
        *count += 1;
        *count <= PER_SESSION
    });
    result.hits.truncate(RESULTS);
    if result.hits.len() < total {
        result.notes.push(format!(
            "showing {} of {total} matches (newest first, at most {PER_SESSION} per session); a longer phrase or a project narrows it",
            result.hits.len()
        ));
    }
    Ok(result)
}

/// Seconds since 1970 from `2026-12-15T09:33:00.123Z`.
fn seconds(time: &str) -> u64 {
    let number = |range: std::ops::Range<usize>| time.get(range).and_then(|part| part.parse::<i64>().ok());
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) =
        (number(0..4), number(5..7), number(8..10), number(11..13), number(14..16), number(17..19))
    else {
        return 0;
    };
    // Days from civil date (Howard Hinnant's algorithm).
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    u64::try_from(days * 86_400 + hour * 3600 + minute * 60 + second).unwrap_or(0)
}

/// The text parts of a message's content (a string, or blocks of which only the text ones count).
fn spoken(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|block| matches!(block["type"].as_str(), Some("text" | "input_text" | "output_text")))
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn lines(source: &Source, format: Format, path: &Path, query: &Query) -> Result<Found> {
    let mut found = Found::default();
    let mut reader = BufReader::with_capacity(256 * 1024, File::open(path)?);
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut session = name.clone();
    let mut project = String::new();
    let modified =
        fs::metadata(path)?.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).unwrap_or_default();
    let (mut long, mut damaged) = (0, 0);
    let mut line = Vec::new();
    let mut first = true;
    loop {
        line.clear();
        if query.late() || reader.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        let start = std::mem::take(&mut first);
        // Codex names the session and its folder once, in the first line.
        let head = start && format == Format::Codex;
        if !head && query.raw.as_ref().is_some_and(|raw| !raw.is_match(&line)) {
            continue;
        }
        if line.len() > LINE_LIMIT {
            long += 1;
            continue;
        }
        if format == Format::Text {
            if let Some(excerpt) = query.excerpt(&String::from_utf8_lossy(&line)) {
                found.hits.push(Hit {
                    source: source.name.clone(),
                    session: name.clone(),
                    time: modified.as_secs(),
                    project: path.parent().unwrap_or(path).display().to_string(),
                    who: "text".into(),
                    excerpt,
                });
            }
            continue;
        }
        let Ok(entry) = serde_json::from_slice::<Value>(&line) else {
            damaged += 1;
            continue;
        };
        let (who, text) = if format == Format::Codex {
            let payload = &entry["payload"];
            if entry["type"] == "session_meta" {
                session = payload["id"].as_str().map_or(session, String::from);
                project = payload["cwd"].as_str().unwrap_or_default().to_owned();
                continue;
            }
            if entry["type"] != "response_item" || payload["type"] != "message" {
                continue;
            }
            (payload["role"].as_str().unwrap_or_default(), spoken(&payload["content"]))
        } else {
            session = entry["sessionId"].as_str().map_or(session, String::from);
            if let Some(cwd) = entry["cwd"].as_str() {
                project = cwd.to_owned();
            }
            (entry["type"].as_str().unwrap_or_default(), spoken(&entry["message"]["content"]))
        };
        let who = match who {
            "user" => "you",
            "assistant" => "model",
            _ => continue,
        };
        // What Codex puts in front of the owner's words (rule files, the environment) is not something they said.
        if text.starts_with("# AGENTS.md instructions") || text.starts_with("<environment_context>") {
            continue;
        }
        if let Some(excerpt) = query.excerpt(&text) {
            found.hits.push(Hit {
                source: source.name.clone(),
                session: session.clone(),
                time: entry["timestamp"].as_str().map_or(0, seconds),
                project: project.clone(),
                who: who.into(),
                excerpt,
            });
        }
    }
    if long > 0 {
        found.notes.push(format!("{}: {long} very long line(s) in {} were not searched", source.name, path.display()));
    }
    // The last line of a session that is being written right now may be half there.
    if damaged > 1 {
        found.notes.push(format!("{}: {damaged} damaged line(s) in {} were not searched", source.name, path.display()));
    }
    Ok(found)
}

fn allow(context: AuthContext<'_>) -> Authorization {
    match context.action {
        AuthAction::Select | AuthAction::Function { .. } => Authorization::Allow,
        AuthAction::Read { table_name, column_name } => {
            let known = OPENCODE_COLUMNS.iter().any(|(table, columns)| {
                // An empty column name: the table is used without reading a column (count, join).
                table_name == *table && (column_name.is_empty() || columns.contains(&column_name))
            });
            if known { Authorization::Allow } else { Authorization::Deny }
        }
        _ => Authorization::Deny,
    }
}

/// Open opencode's database without changing a byte in its folder. opencode may be running: with a journal
/// (`-wal`) present its existing shared-memory file is used read-only; without one, the file is taken as it is.
fn open_database(path: &Path) -> Result<Connection> {
    let beside = |end: &str| PathBuf::from(format!("{}{end}", path.display()));
    let journal = fs::metadata(beside("-wal")).is_ok_and(|meta| meta.len() > 0);
    let uri: String = path
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'-' | b'_' => char::from(*byte).to_string(),
            other => format!("%{other:02X}"),
        })
        .collect();
    let how = if journal { "readonly_shm=1" } else { "immutable=1" };
    let mut connection = Connection::open_with_flags(
        format!("file:{uri}?mode=ro&{how}"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(Duration::from_secs(2))?;
    connection.authorizer(Some(allow))?;
    Ok(connection)
}

fn opencode(source: &Source, path: &Path, query: &Query) -> Result<Found> {
    let mut connection = open_database(path)?;
    let deadline = query.started + TIME_LIMIT;
    connection.progress_handler(10_000, Some(move || Instant::now() > deadline))?;
    let mut found = Found::default();
    for (table, kind, who) in [("session_message", "user", "you"), ("session_part", "text", "model")] {
        // SQLite folds ASCII case only, so a phrase with other letters is matched here instead.
        let filter =
            if query.plain.is_ascii() { "instr(lower(json_extract(m.data, '$.text')), ?1) > 0" } else { "?1 <> ''" };
        let mut statement = connection
            .prepare(&format!(
                "SELECT m.session_id, s.title, s.directory, m.time_created, json_extract(m.data, '$.text')
                 FROM {table} m JOIN session_v2 s ON s.id = m.session_id
                 WHERE m.type = '{kind}' AND {filter} ORDER BY m.time_created DESC"
            ))
            .context("its database has a layout this AssCode does not know")?;
        let mut rows = statement.query([&query.plain])?;
        while let Some(row) = rows.next()? {
            let Some(excerpt) = row.get::<_, Option<String>>(4)?.and_then(|text| query.excerpt(&text)) else {
                continue;
            };
            let title: Option<String> = row.get(1)?;
            let id: String = row.get(0)?;
            found.hits.push(Hit {
                source: source.name.clone(),
                session: title.filter(|title| !title.is_empty()).map_or(id.clone(), |title| format!("{title} ({id})")),
                time: row.get::<_, i64>(3)? as u64 / 1000,
                project: row.get(2)?,
                who: who.into(),
                excerpt,
            });
        }
    }
    Ok(found)
}

/// `2026-12-15 14:33 UTC`, or "unknown date".
pub fn date(time: u64) -> String {
    if time == 0 || time > SystemTime::now().duration_since(UNIX_EPOCH).map_or(u64::MAX, |now| now.as_secs() + 86_400) {
        return "unknown date".into();
    }
    let days = (time / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days - era * 146_097;
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02} UTC", time / 3600 % 24, time / 60 % 60)
}

/// Opens the database the way a search does and tries to read `table`: proof that the guard holds.
#[cfg(test)]
pub(crate) fn can_read(path: &Path, sql: &str) -> bool {
    open_database(path).unwrap().prepare(sql).is_ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates_round_trip() {
        for (text, shown) in [
            ("2026-12-15T14:33:09.541Z", "2026-12-15 14:33 UTC"),
            ("2024-02-29T00:00:00Z", "2024-02-29 00:00 UTC"),
            ("1999-12-31T23:59:59Z", "1999-12-31 23:59 UTC"),
        ] {
            assert_eq!(super::date(super::seconds(text)), shown);
        }
        assert_eq!(super::seconds("yesterday"), 0);
    }
}
