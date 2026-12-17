//! What the tools must know about the whole workspace, found by a fresh parallel walk on every call: files and
//! folders that look like secrets (for the bash sandbox), every regular file (for find_files and search_files) and,
//! for the owner's access report, the symbolic links. Nothing is cached, so nothing can be stale: a security decision
//! is always made on the folder as it is now. Folders are read on a work-stealing thread pool (one task per folder).
//!
//! How a file is linked never decides whether a model sees it: a folder the owner shares is shared whole, so link
//! counts are not looked at here (files with several hard links were once hidden from bash, which took the Unreal
//! editor's own binaries away because a profiler kept a second link to them in its cache).
use rayon::prelude::*;
use std::{
    fs,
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
    /// Every symbolic link outside secret folders (only when asked for; never followed by the walk).
    pub symlinks: Vec<PathBuf>,
    /// Every regular file outside secret folders (only when asked for).
    pub files: Vec<PathBuf>,
    pub folders: usize,
}

struct Walk {
    root: PathBuf,
    with_files: bool,
    with_symlinks: bool,
    /// The owner keeps secret-looking files on disk for programs (their contents are still never shown): folders
    /// with secret-looking names are entered like any other, and every file whose contents must not be shown is
    /// listed in `secret_files` (by its own name, or for being inside a folder such as `.ssh`).
    enter_secrets: bool,
    /// Leave build output and caches out (find_files and search_files without a glob naming them).
    skip_build: bool,
    entries: AtomicUsize,
    folders: AtomicUsize,
    too_big: AtomicBool,
    found: Mutex<Scan>,
}

impl Walk {
    fn visit<'s>(&'s self, relative: PathBuf, inside_secret: bool, scope: &rayon::Scope<'s>) {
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
        let mut local = Scan::default();
        let mut count = 0usize;
        for entry in entries {
            count += 1;
            let Ok(kind) = entry.file_type() else { continue };
            let name = entry.file_name();
            if kind.is_symlink() {
                // Never followed here: what a link points to is listed where it really is.
                if self.with_symlinks {
                    local.symlinks.push(relative.join(&name));
                }
                continue;
            }
            if name == ".git" {
                continue;
            }
            // Secret folders are never entered, so the name alone decides (unless the owner keeps secret-looking
            // files on disk: then they are entered too). Paths are only built when kept.
            let secret = asscode_policy::secrets::name_looks_secret(&name);
            if kind.is_dir() {
                let path = relative.join(&name);
                if secret && !self.enter_secrets {
                    local.secret_dirs.push(path);
                } else if self.skip_build && is_build_folder(&name, unreal) {
                    continue;
                } else {
                    let inside = inside_secret || asscode_policy::secrets::secret_folder(&name);
                    if secret {
                        local.secret_dirs.push(path.clone());
                    }
                    scope.spawn(move |scope| self.visit(path, inside, scope));
                }
            } else if kind.is_file() {
                if secret || inside_secret {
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
        found.symlinks.append(&mut local.symlinks);
        found.files.append(&mut local.files);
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

fn run(
    workspace: &Path,
    with_files: bool,
    with_symlinks: bool,
    skip_build: bool,
    enter_secrets: bool,
) -> Result<Scan, String> {
    let walk = Walk {
        root: workspace.to_path_buf(),
        with_files,
        with_symlinks,
        enter_secrets,
        skip_build,
        entries: AtomicUsize::new(0),
        folders: AtomicUsize::new(0),
        too_big: AtomicBool::new(false),
        found: Mutex::new(Scan::default()),
    };
    rayon::scope(|scope| walk.visit(PathBuf::new(), false, scope));
    if walk.too_big.load(Ordering::Relaxed) {
        return Err(format!(
            "the workspace is too big to scan (more than {ENTRY_LIMIT} entries or folders nested more than {DEPTH_LIMIT} deep)"
        ));
    }
    let mut scan = walk.found.into_inner().unwrap_or_else(|poisoned| poisoned.into_inner());
    scan.folders = walk.folders.load(Ordering::Relaxed);
    // Small lists are sorted for stable output; the file list is sorted by its user (as strings, cheaper).
    for list in [&mut scan.secret_dirs, &mut scan.secret_files, &mut scan.symlinks] {
        list.par_sort_unstable();
    }
    Ok(scan)
}

/// Secrets, for the bash sandbox (the only paths it hides besides the policy's own lists).
pub fn scan(workspace: &Path) -> Result<Scan, String> {
    run(workspace, false, false, false, false)
}

/// Secrets and every symbolic link, for the owner's access report.
pub fn scan_symlinks(workspace: &Path, enter_secrets: bool) -> Result<Scan, String> {
    run(workspace, false, true, false, enter_secrets)
}

/// Every regular file plus secrets, for find_files and search_files. With `enter_secrets` (the owner keeps
/// secret-looking files on disk) folders with secret-looking names are listed too, and `secret_files` names every
/// file whose contents must not be shown.
pub fn scan_with_files(workspace: &Path, enter_secrets: bool) -> Result<Scan, String> {
    run(workspace, true, false, false, enter_secrets)
}

/// Like scan_with_files, without build output, dependencies and caches (see is_build_folder).
pub fn scan_project_files(workspace: &Path, enter_secrets: bool) -> Result<Scan, String> {
    run(workspace, true, false, true, enter_secrets)
}

/// The on-disk scan cache of earlier builds is no longer used.
pub fn remove_old_cache(store: &Path) {
    let _ = fs::remove_dir_all(store.join("scan-cache"));
}

#[cfg(test)]
mod tests {
    use super::{scan, scan_symlinks, scan_with_files};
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
        let first = scan_with_files(&ws, false).unwrap();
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
        assert!(second.files.is_empty(), "files are only listed when asked for");
        // Hard links are ordinary files of the folder, whether their other names are inside it or outside.
        fs::write(dir.path().join("outside.txt"), "x").unwrap();
        fs::hard_link(dir.path().join("outside.txt"), ws.join("c/outside-link.txt")).unwrap();
        let third = scan_with_files(&ws, false).unwrap();
        assert_eq!(
            third.files.iter().filter(|path| path.starts_with("c")).count(),
            2,
            "both hard links are listed: {:?}",
            third.files
        );
        // Symbolic links are never followed by the walk, and are listed only for the access report.
        std::os::unix::fs::symlink(dir.path().join("outside.txt"), ws.join("c/out")).unwrap();
        std::os::unix::fs::symlink("../a", ws.join("c/in")).unwrap();
        assert_eq!(scan_symlinks(&ws, false).unwrap().symlinks, vec![PathBuf::from("c/in"), PathBuf::from("c/out")]);
        let listed = scan_with_files(&ws, false).unwrap();
        assert!(listed.symlinks.is_empty() && !listed.files.iter().any(|path| path.starts_with("c/in")));
        // When the owner keeps secret-looking files on disk, nothing is left out of the list: folders with
        // secret-looking names are entered, and the files whose contents must not be shown are named. A folder that
        // is merely called like a secret (style sheets in `token/`) holds ordinary files.
        fs::create_dir_all(ws.join("style/token")).unwrap();
        fs::write(ws.join("style/token/colors.css"), "x").unwrap();
        let strict = scan_with_files(&ws, false).unwrap();
        assert!(!strict.files.iter().any(|path| path.starts_with(".ssh") || path.starts_with("style/token")));
        let soft = scan_with_files(&ws, true).unwrap();
        for file in [".ssh/id", "style/token/colors.css", "a/b/.env"] {
            assert!(soft.files.contains(&PathBuf::from(file)), "{file} is not listed: {:?}", soft.files);
        }
        let mut unshown = soft.secret_files.clone();
        unshown.sort();
        assert_eq!(unshown, vec![PathBuf::from(".ssh/id"), PathBuf::from("a/b/.env")]);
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
        let project = super::scan_project_files(&ws, false).unwrap();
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
            scan_with_files(&ws, false).unwrap().files.iter().any(|path| path.starts_with("node_modules")),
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
            let listed = super::scan_with_files(&root, false).unwrap();
            println!(
                "SCAN round {round}: bash scan {for_bash:?} ({} folders, {} secret files); file list {:?} ({} files)",
                scan.folders,
                scan.secret_files.len(),
                started.elapsed(),
                listed.files.len()
            );
        }
    }
}
