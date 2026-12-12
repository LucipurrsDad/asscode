//! What the tools must know about the whole workspace, found by a fresh parallel walk on every call: files and
//! folders that look like secrets, files with more than one hard link (for the bash sandbox), and every regular file
//! (for find_files and search_files). Nothing is cached, so nothing can be stale: a security decision is always made
//! on the folder as it is now. Folders are read on a work-stealing thread pool (one task per folder); on the owner's
//! 522k-file workspace the walk with hard-link checks takes about 0.22 s (measured against `ignore`'s parallel
//! walker, 0.27 s, and raw getdents64, 0.25 s; the earlier on-disk cache took 0.68 s warm).
use rayon::prelude::*;
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

const ENTRY_LIMIT: usize = 5_000_000;
const DEPTH_LIMIT: usize = 256;

/// Workspace-relative paths (before the policy's own lists are applied).
#[derive(Debug, Default)]
pub struct Scan {
    pub secret_dirs: Vec<PathBuf>,
    pub secret_files: Vec<PathBuf>,
    pub linked: Vec<PathBuf>,
    /// Every regular file outside secret folders (only when asked for).
    pub files: Vec<PathBuf>,
    pub folders: usize,
}

struct Walk {
    root: PathBuf,
    with_files: bool,
    check_links: bool,
    entries: AtomicUsize,
    folders: AtomicUsize,
    too_big: AtomicBool,
    found: Mutex<Scan>,
}

impl Walk {
    fn visit<'s>(&'s self, relative: PathBuf, scope: &rayon::Scope<'s>) {
        if self.too_big.load(Ordering::Relaxed) {
            return;
        }
        if relative.components().count() > DEPTH_LIMIT {
            self.too_big.store(true, Ordering::Relaxed);
            return;
        }
        let Ok(entries) = fs::read_dir(self.root.join(&relative)) else { return };
        self.folders.fetch_add(1, Ordering::Relaxed);
        // Collected per folder and added under the lock once, so threads rarely wait on each other.
        let mut local = Scan::default();
        let mut count = 0usize;
        for entry in entries.flatten() {
            count += 1;
            let Ok(kind) = entry.file_type() else { continue };
            let name = entry.file_name();
            if kind.is_symlink() || name == ".git" {
                continue;
            }
            // Secret folders are never entered, so the name alone decides. Paths are only built when kept.
            let secret = asscode_policy::secrets::name_looks_secret(&name);
            if kind.is_dir() {
                let path = relative.join(&name);
                if secret {
                    local.secret_dirs.push(path);
                } else {
                    scope.spawn(move |scope| self.visit(path, scope));
                }
            } else if kind.is_file() {
                if self.check_links && entry.metadata().is_ok_and(|meta| meta.nlink() > 1) {
                    local.linked.push(relative.join(&name));
                }
                if secret {
                    local.secret_files.push(relative.join(&name));
                }
                if self.with_files {
                    local.files.push(relative.join(&name));
                }
            }
        }
        if self.entries.fetch_add(count, Ordering::Relaxed) + count > ENTRY_LIMIT {
            self.too_big.store(true, Ordering::Relaxed);
        }
        let mut found = self.found.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        found.secret_dirs.append(&mut local.secret_dirs);
        found.secret_files.append(&mut local.secret_files);
        found.linked.append(&mut local.linked);
        found.files.append(&mut local.files);
    }
}

fn run(workspace: &Path, with_files: bool, check_links: bool) -> Result<Scan, String> {
    let walk = Walk {
        root: workspace.to_path_buf(),
        with_files,
        check_links,
        entries: AtomicUsize::new(0),
        folders: AtomicUsize::new(0),
        too_big: AtomicBool::new(false),
        found: Mutex::new(Scan::default()),
    };
    rayon::scope(|scope| walk.visit(PathBuf::new(), scope));
    if walk.too_big.load(Ordering::Relaxed) {
        return Err(format!(
            "the workspace is too big to scan (more than {ENTRY_LIMIT} entries or folders nested more than {DEPTH_LIMIT} deep)"
        ));
    }
    let mut scan = walk.found.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner());
    scan.folders = walk.folders.load(Ordering::Relaxed);
    // Small lists are sorted for stable output; the file list is sorted by its user (as strings, cheaper).
    for list in [&mut scan.secret_dirs, &mut scan.secret_files, &mut scan.linked] {
        list.par_sort_unstable();
    }
    Ok(scan)
}

/// Secrets and hard-linked files, for the bash sandbox.
pub fn scan(workspace: &Path) -> Result<Scan, String> {
    run(workspace, false, true)
}

/// Every regular file plus secrets (no hard-link checks), for find_files and search_files.
pub fn scan_with_files(workspace: &Path) -> Result<Scan, String> {
    run(workspace, true, false)
}

/// The on-disk scan cache of earlier builds is no longer used.
pub fn remove_old_cache(store: &Path) {
    let _ = fs::remove_dir_all(store.join("scan-cache"));
}

#[cfg(test)]
mod tests {
    use super::{scan, scan_with_files};
    use std::{fs, path::PathBuf};

    #[test]
    fn finds_secrets_links_and_files_as_they_are_now() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().join("ws");
        for folder in ["a/b", "c", ".ssh", ".git/hooks"] {
            fs::create_dir_all(ws.join(folder)).unwrap();
        }
        fs::write(ws.join("a/b/plain.txt"), "x").unwrap();
        fs::write(ws.join(".ssh/id"), "x").unwrap();
        fs::write(ws.join(".git/hooks/pre-commit"), "x").unwrap();
        let first = scan_with_files(&ws).unwrap();
        assert_eq!(first.secret_dirs, vec![PathBuf::from(".ssh")]);
        assert_eq!(first.files, vec![PathBuf::from("a/b/plain.txt")], ".git and secret folders are not listed");
        assert!(asscode_policy::secrets::name_looks_secret(std::ffi::OsStr::new(".SSH")) && !asscode_policy::secrets::name_looks_secret(std::ffi::OsStr::new("src")));
        // Added between two calls: found at once, there is no cache to go stale.
        fs::write(ws.join("a/b/.env"), "SECRET").unwrap();
        fs::hard_link(ws.join("a/b/plain.txt"), ws.join("c/link.txt")).unwrap();
        let second = scan(&ws).unwrap();
        assert_eq!(second.secret_files, vec![PathBuf::from("a/b/.env")]);
        assert_eq!(second.linked, vec![PathBuf::from("a/b/plain.txt"), PathBuf::from("c/link.txt")]);
        assert!(second.files.is_empty(), "files are only listed when asked for");
    }
}

#[cfg(test)]
mod timing {
    /// Times the walk of $ASSCODE_SCAN (manual check of a real folder).
    #[test]
    #[ignore = "manual: scans the folder named in ASSCODE_SCAN"]
    fn time_real_folder() {
        let Some(root) = std::env::var_os("ASSCODE_SCAN").map(std::path::PathBuf::from) else { return };
        for round in 1..=3 {
            let started = std::time::Instant::now();
            let scan = super::scan(&root).unwrap();
            let for_bash = started.elapsed();
            let started = std::time::Instant::now();
            let listed = super::scan_with_files(&root).unwrap();
            println!(
                "SCAN round {round}: bash scan {for_bash:?} ({} folders, {} secret files, {} linked); file list {:?} ({} files)",
                scan.folders,
                scan.secret_files.len(),
                scan.linked.len(),
                started.elapsed(),
                listed.files.len()
            );
        }
    }
}
