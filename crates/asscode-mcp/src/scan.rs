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

/// The links of one hard-linked file found in the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkGroup {
    /// Workspace-relative paths of the links found inside the workspace (sorted).
    pub paths: Vec<PathBuf>,
    /// The file's total link count: more than `paths.len()` means a link lives outside the workspace.
    pub nlink: u64,
}

impl LinkGroup {
    /// Every link of this file is inside the workspace.
    pub fn all_inside(&self) -> bool {
        self.paths.len() as u64 >= self.nlink
    }
}

/// Workspace-relative paths (before the policy's own lists are applied).
#[derive(Debug, Default)]
pub struct Scan {
    pub secret_dirs: Vec<PathBuf>,
    pub secret_files: Vec<PathBuf>,
    /// Hard-linked files, grouped by file (inode).
    pub linked: Vec<LinkGroup>,
    /// Every regular file outside secret folders (only when asked for).
    pub files: Vec<PathBuf>,
    pub folders: usize,
}

/// One link found by the walk: (device, inode), the file's link count, its workspace-relative path.
type Link = ((u64, u64), u64, PathBuf);

#[derive(Default)]
struct Local {
    scan: Scan,
    links: Vec<Link>,
}

struct Walk {
    root: PathBuf,
    with_files: bool,
    check_links: bool,
    /// Leave build output and caches out (find_files and search_files without a glob naming them).
    skip_build: bool,
    entries: AtomicUsize,
    folders: AtomicUsize,
    too_big: AtomicBool,
    found: Mutex<Scan>,
    links: Mutex<Vec<Link>>,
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
        let entries: Vec<fs::DirEntry> = entries.flatten().collect();
        // Build output is recognised from the folder's own listing (no extra reads): a cache folder carries
        // CACHEDIR.TAG (Cargo's target, many tools' caches); an Unreal project or plugin has a .uproject/.uplugin
        // next to its Binaries, Intermediate, Saved and DerivedDataCache; the engine's own folder is called Engine.
        let (cache, unreal) = if self.skip_build {
            let names = || entries.iter().map(|entry| entry.file_name());
            (
                !relative.as_os_str().is_empty() && names().any(|name| name == "CACHEDIR.TAG"),
                relative.file_name().is_some_and(|name| name == "Engine")
                    || names().any(|name| {
                        name.to_str().is_some_and(|name| name.ends_with(".uproject") || name.ends_with(".uplugin"))
                    }),
            )
        } else {
            (false, false)
        };
        if cache {
            return;
        }
        // Collected per folder and added under the lock once, so threads rarely wait on each other.
        let mut local = Local::default();
        let mut count = 0usize;
        for entry in entries {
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
                    local.scan.secret_dirs.push(path);
                } else if self.skip_build && is_build_folder(&name, unreal) {
                    continue;
                } else {
                    scope.spawn(move |scope| self.visit(path, scope));
                }
            } else if kind.is_file() {
                if self.check_links
                    && let Ok(meta) = entry.metadata()
                    && meta.nlink() > 1
                {
                    local.links.push(((meta.dev(), meta.ino()), meta.nlink(), relative.join(&name)));
                }
                if secret {
                    local.scan.secret_files.push(relative.join(&name));
                }
                if self.with_files {
                    local.scan.files.push(relative.join(&name));
                }
            }
        }
        if self.entries.fetch_add(count, Ordering::Relaxed) + count > ENTRY_LIMIT {
            self.too_big.store(true, Ordering::Relaxed);
        }
        {
            let mut found = self.found.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            found.secret_dirs.append(&mut local.scan.secret_dirs);
            found.secret_files.append(&mut local.scan.secret_files);
            found.files.append(&mut local.scan.files);
        }
        if !local.links.is_empty() {
            self.links.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).append(&mut local.links);
        }
    }
}

/// Folders that hold build output, dependencies or caches rather than the project's own files.
fn is_build_folder(name: &std::ffi::OsStr, unreal: bool) -> bool {
    let Some(name) = name.to_str() else { return false };
    matches!(
        name,
        "node_modules"
            | "__pycache__"
            | ".venv"
            | "venv"
            | ".tox"
            | ".mypy_cache"
            | ".pytest_cache"
            | ".gradle"
            | ".cache"
    ) || (unreal && matches!(name, "Binaries" | "Intermediate" | "Saved" | "DerivedDataCache"))
}

/// Names of the folders left out by default (a glob that names one searches it after all).
pub const BUILD_FOLDER_NAMES: [&str; 13] = [
    "node_modules",
    "__pycache__",
    ".venv",
    "venv",
    ".tox",
    ".mypy_cache",
    ".pytest_cache",
    ".gradle",
    ".cache",
    "Binaries",
    "Intermediate",
    "Saved",
    "DerivedDataCache",
];

fn run(workspace: &Path, with_files: bool, check_links: bool, skip_build: bool) -> Result<Scan, String> {
    let walk = Walk {
        root: workspace.to_path_buf(),
        with_files,
        check_links,
        skip_build,
        entries: AtomicUsize::new(0),
        folders: AtomicUsize::new(0),
        too_big: AtomicBool::new(false),
        found: Mutex::new(Scan::default()),
        links: Mutex::new(Vec::new()),
    };
    rayon::scope(|scope| walk.visit(PathBuf::new(), scope));
    if walk.too_big.load(Ordering::Relaxed) {
        return Err(format!(
            "the workspace is too big to scan (more than {ENTRY_LIMIT} entries or folders nested more than {DEPTH_LIMIT} deep)"
        ));
    }
    let mut scan = walk.found.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner());
    scan.folders = walk.folders.load(Ordering::Relaxed);
    // Group the links of each file (same device and inode).
    let mut links = walk.links.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner());
    links.par_sort_unstable();
    let mut last_inode = None;
    for (inode, nlink, path) in links {
        match scan.linked.last_mut() {
            Some(group) if last_inode == Some(inode) => group.paths.push(path),
            _ => scan.linked.push(LinkGroup { paths: vec![path], nlink }),
        }
        last_inode = Some(inode);
    }
    // Small lists are sorted for stable output; the file list is sorted by its user (as strings, cheaper).
    for list in [&mut scan.secret_dirs, &mut scan.secret_files] {
        list.par_sort_unstable();
    }
    Ok(scan)
}

/// Secrets and hard-linked files, for the bash sandbox.
pub fn scan(workspace: &Path) -> Result<Scan, String> {
    run(workspace, false, true, false)
}

/// Every regular file plus secrets (no hard-link checks), for find_files and search_files.
pub fn scan_with_files(workspace: &Path) -> Result<Scan, String> {
    run(workspace, true, false, false)
}

/// Like scan_with_files, without build output, dependencies and caches (see is_build_folder).
pub fn scan_project_files(workspace: &Path) -> Result<Scan, String> {
    run(workspace, true, false, true)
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
        assert!(
            asscode_policy::secrets::name_looks_secret(std::ffi::OsStr::new(".SSH"))
                && !asscode_policy::secrets::name_looks_secret(std::ffi::OsStr::new("src"))
        );
        // Added between two calls: found at once, there is no cache to go stale.
        fs::write(ws.join("a/b/.env"), "SECRET").unwrap();
        fs::hard_link(ws.join("a/b/plain.txt"), ws.join("c/link.txt")).unwrap();
        let second = scan(&ws).unwrap();
        assert_eq!(second.secret_files, vec![PathBuf::from("a/b/.env")]);
        assert_eq!(second.linked.len(), 1, "one file, two links");
        assert_eq!(second.linked[0].paths, vec![PathBuf::from("a/b/plain.txt"), PathBuf::from("c/link.txt")]);
        assert!(second.linked[0].all_inside());
        // A link to a file outside the workspace: only one of its links is found.
        fs::write(dir.path().join("outside.txt"), "x").unwrap();
        fs::hard_link(dir.path().join("outside.txt"), ws.join("c/outside-link.txt")).unwrap();
        let third = scan(&ws).unwrap();
        let outside =
            third.linked.iter().find(|group| group.paths == vec![PathBuf::from("c/outside-link.txt")]).unwrap();
        assert!(!outside.all_inside());
        assert!(second.files.is_empty(), "files are only listed when asked for");
        // Build output, dependencies and caches are left out of the project file list only.
        for folder in ["node_modules/pkg", "rust/target/debug", "game/Intermediate", "game/Source", "notes/Saved"] {
            fs::create_dir_all(ws.join(folder)).unwrap();
        }
        fs::write(ws.join("rust/target/CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55").unwrap();
        fs::write(ws.join("game/Game.uproject"), "{}").unwrap();
        for file in [
            "node_modules/pkg/i.js",
            "rust/target/debug/x",
            "game/Intermediate/y",
            "game/Source/a.cpp",
            "notes/Saved/keep.md",
        ] {
            fs::write(ws.join(file), "x").unwrap();
        }
        let project = super::scan_project_files(&ws).unwrap();
        let listed: Vec<String> = project.files.iter().map(|path| path.display().to_string()).collect();
        assert!(
            listed.contains(&"game/Source/a.cpp".to_string()) && listed.contains(&"notes/Saved/keep.md".to_string()),
            "{listed:?}"
        );
        assert!(
            !listed.iter().any(|path| path.starts_with("node_modules")
                || path.starts_with("rust/target")
                || path.contains("Intermediate")),
            "{listed:?}"
        );
        assert!(
            scan_with_files(&ws).unwrap().files.iter().any(|path| path.starts_with("node_modules")),
            "the full list keeps them"
        );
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
                scan.linked.iter().map(|group| group.paths.len()).sum::<usize>(),
                started.elapsed(),
                listed.files.len()
            );
        }
    }
}
