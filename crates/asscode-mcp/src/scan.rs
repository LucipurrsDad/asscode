//! What the bash sandbox must hide, found incrementally: files and folders that look like secrets, and files with
//! more than one hard link. Like git's index, the cache keeps each folder's modification time; a folder whose time
//! has not changed has the same entries as last time (adding, removing or renaming an entry, a hard link included,
//! always changes its folder's time), so only changed folders are read again. The cache holds raw facts, never
//! policy decisions, and is rebuilt from scratch when it is older than an hour.
//! `STORE/scan-cache/<sha256 of the workspace>.json`.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const VERSION: u32 = 2;
const MAX_AGE_SECS: u64 = 3600;
const DIR_LIMIT: usize = 1_000_000;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
struct Folder {
    /// Modification time (ns) and inode seen before the folder was read.
    #[serde(rename = "m")]
    mtime: i128,
    #[serde(rename = "i")]
    inode: u64,
    /// Subfolders by name (a tree, so paths are never repeated).
    #[serde(rename = "d", default, skip_serializing_if = "Vec::is_empty")]
    subdirs: Vec<(String, Folder)>,
    /// Entries whose names look like secrets (files, or folders not walked into).
    #[serde(rename = "s", default, skip_serializing_if = "Vec::is_empty")]
    secret_files: Vec<String>,
    #[serde(rename = "S", default, skip_serializing_if = "Vec::is_empty")]
    secret_dirs: Vec<String>,
    /// Files with more than one hard link.
    #[serde(rename = "l", default, skip_serializing_if = "Vec::is_empty")]
    linked: Vec<String>,
    /// Every regular file (not symlinks), for find_files and search_files.
    #[serde(rename = "f", default, skip_serializing_if = "Vec::is_empty")]
    files: Vec<String>,
}

#[derive(Default, Deserialize, Serialize)]
struct Cache {
    version: u32,
    workspace: PathBuf,
    built: u64,
    root: Option<Folder>,
}

/// Workspace-relative paths the sandbox must hide (before the policy's own lists are applied).
#[derive(Debug, Default)]
pub struct Scan {
    pub secret_dirs: Vec<PathBuf>,
    pub secret_files: Vec<PathBuf>,
    pub linked: Vec<PathBuf>,
    /// Every regular file outside secret folders (only when asked for).
    pub files: Vec<PathBuf>,
    /// Folders read this time, and folders in the workspace.
    pub reread: usize,
    pub folders: usize,
}

fn cache_path(store: &Path, workspace: &Path) -> PathBuf {
    let digest = format!("{:x}", Sha256::digest(workspace.as_os_str().as_encoded_bytes()));
    store.join("scan-cache").join(format!("{}.json", &digest[..32]))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn stamp(meta: &fs::Metadata) -> i128 {
    i128::from(meta.mtime()) * 1_000_000_000 + i128::from(meta.mtime_nsec())
}

/// The entries of one folder (its subfolders still empty; the walk fills them).
fn read_folder(full: &Path, relative: &Path, mtime: i128, inode: u64) -> Folder {
    let mut folder = Folder { mtime, inode, ..Folder::default() };
    let Ok(entries) = fs::read_dir(full) else { return folder };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() || name == ".git" {
            continue;
        }
        let secret = asscode_policy::secrets::looks_secret(&relative.join(&name));
        if kind.is_dir() {
            if secret { folder.secret_dirs.push(name) } else { folder.subdirs.push((name, Folder::default())) }
        } else if kind.is_file() {
            folder.files.push(name.clone());
            if secret {
                folder.secret_files.push(name.clone());
            }
            if entry.metadata().is_ok_and(|meta| meta.nlink() > 1) {
                folder.linked.push(name);
            }
        }
    }
    folder.subdirs.sort_by(|a, b| a.0.cmp(&b.0));
    folder
}

struct Walk<'a> {
    root: &'a Path,
    with_files: bool,
    result: Scan,
}

impl Walk<'_> {
    /// The folder at `relative`, reusing `old` where the folder has not changed. None if it is gone.
    fn folder(&mut self, relative: &Path, old: Option<&Folder>) -> Result<Option<Folder>, String> {
        if self.result.folders >= DIR_LIMIT {
            return Err(format!("the workspace has more than {DIR_LIMIT} folders"));
        }
        if relative.components().count() > 256 {
            return Err("the workspace has folders nested more than 256 deep".into());
        }
        let full = self.root.join(relative);
        // Stat before reading: a change while reading shows up as a different time next scan.
        let Ok(meta) = fs::symlink_metadata(&full) else { return Ok(None) };
        if !meta.is_dir() {
            return Ok(None);
        }
        self.result.folders += 1;
        let (mtime, inode) = (stamp(&meta), meta.ino());
        let mut folder = match old {
            Some(cached) if cached.mtime == mtime && cached.inode == inode => Folder {
                subdirs: Vec::new(),
                ..cached.clone_shallow()
            },
            _ => {
                self.result.reread += 1;
                read_folder(&full, relative, mtime, inode)
            }
        };
        let names: Vec<String> = match old {
            Some(cached) if cached.mtime == mtime && cached.inode == inode => cached.subdirs.iter().map(|(name, _)| name.clone()).collect(),
            _ => folder.subdirs.iter().map(|(name, _)| name.clone()).collect(),
        };
        folder.subdirs.clear();
        for name in names {
            let previous = old.and_then(|cached| cached.subdirs.binary_search_by(|(other, _)| other.as_str().cmp(&name)).ok().map(|index| &cached.subdirs[index].1));
            if let Some(child) = self.folder(&relative.join(&name), previous)? {
                folder.subdirs.push((name, child));
            }
        }
        self.result.secret_dirs.extend(folder.secret_dirs.iter().map(|name| relative.join(name)));
        self.result.secret_files.extend(folder.secret_files.iter().map(|name| relative.join(name)));
        self.result.linked.extend(folder.linked.iter().map(|name| relative.join(name)));
        if self.with_files {
            self.result.files.extend(folder.files.iter().map(|name| relative.join(name)));
        }
        Ok(Some(folder))
    }
}

impl Folder {
    /// The folder's own facts without its subtree.
    fn clone_shallow(&self) -> Folder {
        Folder {
            mtime: self.mtime,
            inode: self.inode,
            subdirs: Vec::new(),
            secret_files: self.secret_files.clone(),
            secret_dirs: self.secret_dirs.clone(),
            linked: self.linked.clone(),
            files: self.files.clone(),
        }
    }
}

/// Scan `workspace`, reading only the folders that changed since the cached scan.
pub fn scan(store: &Path, workspace: &Path) -> Result<Scan, String> {
    run(store, workspace, false)
}

/// Like `scan`, also listing every regular file (find_files, search_files).
pub fn scan_with_files(store: &Path, workspace: &Path) -> Result<Scan, String> {
    run(store, workspace, true)
}

fn run(store: &Path, workspace: &Path, with_files: bool) -> Result<Scan, String> {
    let path = cache_path(store, workspace);
    let old: Cache = fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Cache>(&bytes).ok())
        .filter(|cache| cache.version == VERSION && cache.workspace == workspace && now().saturating_sub(cache.built) < MAX_AGE_SECS)
        .unwrap_or_default();
    let mut walk = Walk { root: workspace, with_files, result: Scan::default() };
    let root = walk.folder(Path::new(""), old.root.as_ref())?;
    let result = walk.result;
    // Saved only when something changed; a failed save only means more reading next time.
    if result.reread > 0 || old.root.is_none() {
        let new = Cache { version: VERSION, workspace: workspace.to_path_buf(), built: if old.root.is_none() { now() } else { old.built }, root };
        if let Some(dir) = path.parent()
            && fs::create_dir_all(dir).is_ok()
            && let Ok(bytes) = serde_json::to_vec(&new)
        {
            let temporary = path.with_extension(format!("tmp{}", std::process::id()));
            let saved = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&temporary)
                .and_then(|mut file| file.write_all(&bytes))
                .and_then(|()| fs::rename(&temporary, &path));
            if saved.is_err() {
                let _ = fs::remove_file(&temporary);
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::scan;
    use std::{fs, path::PathBuf};

    #[test]
    fn only_changed_folders_are_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let (store, ws) = (dir.path().join("store"), dir.path().join("ws"));
        for folder in ["a/b", "c", ".ssh"] {
            fs::create_dir_all(ws.join(folder)).unwrap();
        }
        fs::write(ws.join("a/b/plain.txt"), "x").unwrap();
        fs::write(ws.join(".ssh/id"), "x").unwrap();
        let first = scan(&store, &ws).unwrap();
        assert_eq!((first.reread, first.folders), (4, 4), "root, a, a/b, c (.ssh is not walked into)");
        assert_eq!(first.secret_dirs, vec![PathBuf::from(".ssh")]);
        let second = scan(&store, &ws).unwrap();
        assert_eq!(second.reread, 0, "nothing changed, nothing read");
        // A new secret and a new hard link deep down: only that folder is read, and both are found.
        fs::write(ws.join("a/b/.env"), "SECRET").unwrap();
        fs::hard_link(ws.join("a/b/plain.txt"), ws.join("c/link.txt")).unwrap();
        let third = scan(&store, &ws).unwrap();
        assert_eq!(third.reread, 2, "a/b and c changed");
        assert_eq!(third.secret_files, vec![PathBuf::from("a/b/.env")]);
        let mut files = super::scan_with_files(&store, &ws).unwrap().files;
        files.sort();
        assert_eq!(files, vec![PathBuf::from("a/b/.env"), PathBuf::from("a/b/plain.txt"), PathBuf::from("c/link.txt")], "files outside secret folders");
        let mut linked = third.linked.clone();
        linked.sort();
        assert_eq!(linked, vec![PathBuf::from("a/b/plain.txt"), PathBuf::from("c/link.txt")]);
        // A removed folder drops out; a renamed one is read under its new name.
        fs::rename(ws.join("c"), ws.join("d")).unwrap();
        let fourth = scan(&store, &ws).unwrap();
        assert!(fourth.linked.contains(&PathBuf::from("d/link.txt")) && !fourth.linked.iter().any(|path| path.starts_with("c")));
    }
}

#[cfg(test)]
mod timing {
    /// Times a cold and a warm scan of $ASSCODE_SCAN (manual check of a real folder).
    #[test]
    #[ignore = "manual: scans the folder named in ASSCODE_SCAN"]
    fn time_real_folder() {
        let Some(root) = std::env::var_os("ASSCODE_SCAN").map(std::path::PathBuf::from) else { return };
        let store = tempfile::tempdir().unwrap();
        for round in ["cold", "warm", "warm again"] {
            let started = std::time::Instant::now();
            let scan = super::scan(store.path(), &root).unwrap();
            println!("SCAN {round}: {:?}, {} of {} folders read, {} secret files, {} linked",
                started.elapsed(), scan.reread, scan.folders, scan.secret_files.len(), scan.linked.len());
            let started = std::time::Instant::now();
            let listed = super::scan_with_files(store.path(), &root).unwrap();
            println!("SCAN {round} with file list: {:?}, {} files", started.elapsed(), listed.files.len());
        }
        let size = std::fs::read_dir(store.path().join("scan-cache")).unwrap().flatten().map(|entry| entry.metadata().unwrap().len()).sum::<u64>();
        println!("SCAN cache size: {} KB", size / 1024);
    }
}
