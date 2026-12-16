//! Checkpoints, diffs and undo for files written by the model.
//!
//! Before `write_file` touches anything it records a checkpoint in the job's `undo/` folder: the old bytes (or
//! that the file did not exist) and the new bytes. If the checkpoint cannot be written, the write is refused, so
//! every change can be shown and undone. Undo works newest first and only restores a file that still holds exactly
//! what the model wrote: if anything changed it since, the whole undo stops before touching any file.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const DIFF_LIMIT: usize = 200 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Checkpoint {
    pub seq: u32,
    /// Workspace-relative path.
    pub path: String,
    pub existed: bool,
    pub before_sha: String,
    pub after_sha: String,
    pub time: u64,
    /// Permission bits of the file before the write (restored by undo).
    #[serde(default = "default_mode")]
    pub mode: u32,
    /// The change deleted the file (undo puts it back).
    #[serde(default)]
    pub deleted: bool,
    /// Folders AssCode created for this file (outermost first); undo removes them again when they are empty.
    #[serde(default)]
    pub created_dirs: Vec<String>,
}

fn default_mode() -> u32 {
    0o644
}

#[derive(Clone, Debug, Serialize)]
pub struct Change {
    pub checkpoint: Checkpoint,
    pub undone: bool,
    /// Unified diff (old -> new) as the model wrote it.
    pub diff: String,
}

pub fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file =
        OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

/// Record a checkpoint before a write. `before` is None when the file does not exist yet.
pub fn record(undo: &Path, relative: &Path, before: Option<(&[u8], u32)>, after: &[u8]) -> Result<u32> {
    record_change(undo, relative, before, Some(after), &[])
}

/// Like `record`, for a new file whose folders AssCode created (outermost first).
pub fn record_in_new_folders(undo: &Path, relative: &Path, after: &[u8], created_dirs: &[String]) -> Result<u32> {
    record_change(undo, relative, None, Some(after), created_dirs)
}

/// Record a checkpoint before deleting a file.
pub fn record_delete(undo: &Path, relative: &Path, before: (&[u8], u32)) -> Result<u32> {
    record_change(undo, relative, Some(before), None, &[])
}

fn record_change(
    undo: &Path,
    relative: &Path,
    before: Option<(&[u8], u32)>,
    after: Option<&[u8]>,
    created_dirs: &[String],
) -> Result<u32> {
    let deleted = after.is_none();
    let after = after.unwrap_or_default();
    let (before, mode) = match before {
        Some((bytes, mode)) => (Some(bytes), mode),
        None => (None, default_mode()),
    };
    fs::create_dir_all(undo)?;
    fs::set_permissions(undo, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    let seq = list(undo)?.iter().map(|c| c.seq + 1).max().unwrap_or(1);
    let checkpoint = Checkpoint {
        seq,
        path: relative.to_str().context("path is not UTF-8")?.to_owned(),
        existed: before.is_some(),
        before_sha: sha(before.unwrap_or_default()),
        after_sha: sha(after),
        time: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs()),
        mode,
        deleted,
        created_dirs: created_dirs.to_vec(),
    };
    if let Some(before) = before {
        write_new(&undo.join(format!("{seq}.before")), before)?;
    }
    if !deleted {
        write_new(&undo.join(format!("{seq}.after")), after)?;
    }
    // The metadata is written last: a checkpoint only counts once all its parts are on disk.
    write_new(&undo.join(format!("{seq}.json")), &serde_json::to_vec(&checkpoint)?)?;
    Ok(seq)
}

pub fn list(undo: &Path) -> Result<Vec<Checkpoint>> {
    let mut checkpoints = Vec::new();
    let Ok(entries) = fs::read_dir(undo) else { return Ok(checkpoints) };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("json") {
            checkpoints.push(serde_json::from_slice(&fs::read(&path)?).context("damaged checkpoint")?);
        }
    }
    checkpoints.sort_by_key(|checkpoint: &Checkpoint| checkpoint.seq);
    Ok(checkpoints)
}

/// A unified diff of two texts (for showing a proposed change).
pub fn unified_text(path: &str, before: &str, after: &str) -> String {
    unified(path, before, after)
}

fn unified(path: &str, before: &str, after: &str) -> String {
    let diff = similar::TextDiff::from_lines(before, after);
    let mut text = diff.unified_diff().context_radius(3).header(&format!("a/{path}"), &format!("b/{path}")).to_string();
    if text.len() > DIFF_LIMIT {
        let cut = (0..=DIFF_LIMIT).rev().find(|index| text.is_char_boundary(*index)).unwrap_or(0);
        text.truncate(cut);
        text.push_str("\n[diff truncated]\n");
    }
    text
}

/// Every checkpoint of a job with its diff.
pub fn changes(undo: &Path) -> Result<Vec<Change>> {
    list(undo)?
        .into_iter()
        .map(|checkpoint| {
            let seq = checkpoint.seq;
            let before = fs::read(undo.join(format!("{seq}.before"))).unwrap_or_default();
            let after = fs::read(undo.join(format!("{seq}.after"))).unwrap_or_default();
            let diff = match (std::str::from_utf8(&before), std::str::from_utf8(&after)) {
                (Ok(before), Ok(after)) => unified(&checkpoint.path, before, after),
                _ => format!("binary change to {}\n", checkpoint.path),
            };
            let undone = undo.join(format!("{seq}.undone")).exists();
            Ok(Change { checkpoint, undone, diff })
        })
        .collect()
}

#[derive(Debug, Default, Serialize)]
pub struct UndoReport {
    pub restored: Vec<String>,
    pub removed: Vec<String>,
}

/// A task's attempt folders (STORE/attempts/N with a `task` file naming it), oldest first.
pub fn task_attempts(store: &Path, key: &str) -> Vec<PathBuf> {
    let mut dirs: Vec<(u64, PathBuf)> = fs::read_dir(store.join("attempts"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|dir| fs::read_to_string(dir.join("task")).is_ok_and(|task| task == key))
        .filter_map(|dir| Some((dir.file_name()?.to_str()?.parse().ok()?, dir)))
        .collect();
    dirs.sort();
    dirs.into_iter().map(|(_, dir)| dir).collect()
}

/// Undo every remaining file change of a task, newest attempt first. The workspace comes from the policy the
/// task's tools used (its mcp-job.json), never from the caller.
pub fn undo_task(store: &Path, key: &str) -> Result<UndoReport> {
    undo_attempts(&task_attempts(store, key)).map_err(|error| {
        if error.to_string() == NOTHING_LEFT {
            anyhow::anyhow!("this task has no file changes left to undo")
        } else {
            error
        }
    })
}

const NOTHING_LEFT: &str = "no file changes left to undo";

/// Undo the remaining file changes of these run folders (oldest first in the list), newest first.
pub fn undo_attempts(attempts: &[PathBuf]) -> Result<UndoReport> {
    let mut total = UndoReport::default();
    for attempt in attempts.iter().rev() {
        let undo = crate::undo_dir(&attempt.join("tools.jsonl"));
        if changes(&undo)?.iter().all(|change| change.undone) {
            continue;
        }
        let job: crate::JobConfig = serde_json::from_slice(&fs::read(attempt.join("mcp-job.json"))?)
            .context("this task's tool settings are missing")?;
        let (profile, _) = asscode_policy::profile::Profile::load(&job.policy)?;
        let report = undo_all(&undo, &profile.workspace)?;
        total.restored.extend(report.restored);
        total.removed.extend(report.removed);
    }
    ensure!(!total.restored.is_empty() || !total.removed.is_empty(), NOTHING_LEFT);
    Ok(total)
}

/// The file a checkpoint refers to, checked the same way write_file checks it: inside the workspace, no symlink,
/// a regular file with a single link.
fn target(workspace: &Path, relative: &str) -> Result<PathBuf> {
    let relative = Path::new(relative);
    ensure!(
        relative.components().all(|part| matches!(part, std::path::Component::Normal(_))),
        "checkpoint path is not a plain workspace path"
    );
    let full = workspace.join(relative);
    let parent = full.parent().context("bad path")?.canonicalize().context("its folder is gone")?;
    ensure!(parent.starts_with(workspace), "checkpoint path leads outside the workspace");
    Ok(parent.join(full.file_name().context("bad path")?))
}

/// The file's folder no longer exists, and the nearest folder above it that does is inside the workspace.
fn folder_gone_inside(workspace: &Path, relative: &str) -> bool {
    let relative = Path::new(relative);
    if !relative.components().all(|part| matches!(part, std::path::Component::Normal(_))) {
        return false;
    }
    let mut folder = workspace.join(relative);
    while folder.pop() {
        match fs::symlink_metadata(&folder) {
            Ok(meta) if meta.is_dir() => return folder.canonicalize().is_ok_and(|real| real.starts_with(workspace)),
            Ok(_) => return false,
            Err(_) => continue,
        }
    }
    false
}

fn current_sha(path: &Path) -> Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            ensure!(
                !meta.file_type().is_symlink() && meta.is_file() && meta.nlink() == 1,
                "it is no longer a plain file"
            );
            Ok(Some(sha(&fs::read(path)?)))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Undo every change not yet undone, newest first. Checks all files first and changes nothing if any of them
/// was modified after the model wrote it.
pub fn undo_all(undo: &Path, workspace: &Path) -> Result<UndoReport> {
    undo_matching(undo, workspace, |_| true)
}

/// Roll back only the checkpoints belonging to one patch, never adjacent tool calls.
pub(crate) fn undo_matching(undo: &Path, workspace: &Path, select: impl Fn(u32) -> bool) -> Result<UndoReport> {
    let workspace = workspace.canonicalize()?;
    let pending: Vec<_> = list(undo)?
        .into_iter()
        .filter(|c| select(c.seq) && !undo.join(format!("{}.undone", c.seq)).exists())
        .rev()
        .collect();
    ensure!(!pending.is_empty(), "there is nothing to undo");
    // Simulate newest-first: each file must hold what the latest pending checkpoint wrote, and after undoing that
    // one it holds its "before", which the next older checkpoint for the same file must have written.
    let mut expected: std::collections::HashMap<String, Option<String>> = Default::default();
    for checkpoint in &pending {
        // A file whose folder was deleted with it (bash `rm -r`) is simply absent; its folder is recreated below.
        let path = match target(&workspace, &checkpoint.path) {
            Ok(path) => Some(path),
            Err(_) if folder_gone_inside(&workspace, &checkpoint.path) => None,
            Err(error) => return Err(error.context(format!("cannot undo {}", checkpoint.path))),
        };
        let now = match (expected.get(&checkpoint.path), &path) {
            (Some(state), _) => state.clone(),
            (None, Some(path)) => current_sha(path).with_context(|| format!("cannot undo {}", checkpoint.path))?,
            (None, None) => None,
        };
        let wanted = (!checkpoint.deleted).then(|| checkpoint.after_sha.clone());
        if now != wanted {
            bail!(
                "{} was changed after the model wrote it; nothing was undone (undo would overwrite those changes)",
                checkpoint.path
            );
        }
        expected.insert(checkpoint.path.clone(), checkpoint.existed.then(|| checkpoint.before_sha.clone()));
    }
    let mut report = UndoReport::default();
    for checkpoint in &pending {
        if checkpoint.deleted
            && let Some(parent) = Path::new(&checkpoint.path).parent()
        {
            // The deleted file's folder may be gone too; recreate it inside the workspace.
            fs::create_dir_all(workspace.join(parent))?;
        }
        let path = target(&workspace, &checkpoint.path)?;
        if checkpoint.existed {
            let before = fs::read(undo.join(format!("{}.before", checkpoint.seq)))?;
            ensure!(sha(&before) == checkpoint.before_sha, "the saved copy of {} is damaged", checkpoint.path);
            let temporary = path.with_file_name(format!(".asscode-undo-{}", std::process::id()));
            let _ = fs::remove_file(&temporary);
            write_new(&temporary, &before)?;
            fs::set_permissions(&temporary, std::os::unix::fs::PermissionsExt::from_mode(checkpoint.mode & 0o777))?;
            fs::rename(&temporary, &path)?;
            if !report.restored.contains(&checkpoint.path) {
                report.restored.push(checkpoint.path.clone());
            }
        } else {
            fs::remove_file(&path)?;
            report.removed.push(checkpoint.path.clone());
            // Folders made for this file go too, innermost first, but only while empty and still real folders.
            for dir in checkpoint.created_dirs.iter().rev() {
                let relative = Path::new(dir);
                if relative.components().all(|part| matches!(part, std::path::Component::Normal(_)))
                    && fs::symlink_metadata(workspace.join(relative)).is_ok_and(|meta| meta.is_dir())
                {
                    let _ = fs::remove_dir(workspace.join(relative));
                }
            }
        }
        write_new(&undo.join(format!("{}.undone", checkpoint.seq)), b"")?;
    }
    Ok(report)
}
