//! Shared visibility rules for the Bash plan, the file tools and the owner's access report.
//!
//! The rule: a folder the owner shares is shared whole. A path is kept from models only for what it is called or
//! where it is: the policy's hidden and protected lists, names that look like secrets, and anything outside the
//! folders. How a file is linked is never a reason. Hard-link counts are not consulted anywhere, and a symbolic link
//! works like the path it points to as long as that path is inside the folders; when it is not, the refusal names the
//! link and where it points, so nobody has to guess why something is missing.
//!
//! Names that look like secrets come in two strengths, the owner's choice (Settings). Strict, the default: they are
//! not there at all, in bash or any tool. Soft ("don't hide, just don't read"): they stay on disk where the programs a
//! model runs can use them, are listed like any file, and only their contents are kept back by the file tools. The
//! owner's own hidden list is not there at all either way.
use crate::scan;
use asscode_policy::profile::Profile;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
};

/// Rows of one kind shown in the access report before the rest is only counted.
const REPORT_ROWS: usize = 200;

pub(crate) struct Visibility<'a> {
    pub profile: &'a Profile,
    /// The owner keeps secret-looking files on disk for programs: they are not hidden, their contents are just never
    /// shown (see `secret`).
    pub soft_secrets: bool,
}
impl Visibility<'_> {
    /// Every folder scanned on its own (never the rest of their common parent), as one workspace-relative scan.
    fn scan_each(
        &self,
        one: impl Fn(&Path) -> std::result::Result<scan::Scan, String>,
    ) -> std::result::Result<scan::Scan, String> {
        let ws = self.profile.workspace.as_path();
        let mut all = scan::Scan::default();
        for root in self.profile.folder_roots() {
            let found = one(&ws.join(&root))?;
            let prefix = |paths: Vec<PathBuf>| paths.into_iter().map(|path| root.join(path)).collect::<Vec<_>>();
            all.secret_dirs.extend(prefix(found.secret_dirs));
            all.secret_files.extend(prefix(found.secret_files));
            all.symlinks.extend(prefix(found.symlinks));
            all.files.extend(prefix(found.files));
            all.folders += found.folders;
        }
        // The header helper may use an ordinary-looking file in a shared project.
        for relative in &self.profile.header_paths {
            if self.profile.in_folders(relative) && ws.join(relative).is_file() && !all.secret_files.contains(relative)
            {
                all.secret_files.push(relative.to_owned());
            }
        }
        Ok(all)
    }

    pub(crate) fn scan_folders_with(
        &self,
        with_files: bool,
        skip_build: bool,
    ) -> std::result::Result<scan::Scan, String> {
        self.scan_each(|folder| match (with_files, skip_build) {
            (true, true) => scan::scan_project_files(folder, self.soft_secrets),
            (true, false) => scan::scan_with_files(folder, self.soft_secrets),
            _ => scan::scan(folder),
        })
    }

    /// Not there for models at all: outside the owner's folders, on the policy's hidden list, or (unless the owner
    /// keeps such files on disk) a name that looks like a secret.
    pub(crate) fn hidden(&self, relative: &Path) -> bool {
        let profile = self.profile;
        // Outside the owner's folders (siblings of them under their common parent): never seen.
        if relative.components().any(|part| !matches!(part, Component::Normal(_)))
            || (!profile.in_folders(relative) && !profile.leads_to_folder(relative))
        {
            return true;
        }
        let under = |listed: &PathBuf| {
            relative.starts_with(listed.strip_prefix(self.profile.workspace.as_path()).unwrap_or(listed))
        };
        if profile.hidden.iter().any(under) {
            return true;
        }
        !self.soft_secrets && self.secret(relative)
    }

    /// A name that looks like a secret (a key, a token, `.env`, anything in `.ssh`) and that the policy does not
    /// allow by its exact path. Its contents are never shown by a file tool, whether or not the file is hidden.
    pub(crate) fn secret(&self, relative: &Path) -> bool {
        let matches = |path: &PathBuf| relative == path.strip_prefix(&self.profile.workspace).unwrap_or(path);
        self.profile.header_paths.iter().any(|p| p == relative)
            || (asscode_policy::secrets::looks_secret(relative) && !self.profile.secrets_allowed.iter().any(matches))
    }

    pub(crate) fn protected(&self, relative: &Path) -> bool {
        self.profile.protected.iter().any(|protected| {
            let protected = protected.strip_prefix(self.profile.workspace.as_path()).unwrap_or(protected);
            relative.starts_with(protected)
        })
    }

    /// A real path models may reach: inside one of the folders, or a folder on the way down to one.
    fn reachable(&self, real: &Path) -> bool {
        self.profile.contains(real)
            || real
                .strip_prefix(self.profile.workspace.as_path())
                .is_ok_and(|inner| self.profile.leads_to_folder(inner))
    }

    /// Where a workspace path really is: symbolic links in the part that exists are followed, the rest is kept as
    /// given (a file about to be created). A link may lead anywhere inside the owner's folders. One that leaves them,
    /// or points at nothing, is refused by name. The caller still applies the hidden and protected rules to the
    /// result, so a link never opens what its target's own path would not.
    pub(crate) fn resolve(&self, relative: &Path) -> std::result::Result<PathBuf, String> {
        let ws = self.profile.workspace.as_path();
        let mut real = ws.to_path_buf();
        let mut shown = PathBuf::new();
        let mut parts = relative.components();
        while let Some(part) = parts.next() {
            let Component::Normal(name) = part else { return Err("invalid path".into()) };
            shown.push(name);
            let candidate = real.join(name);
            match fs::symlink_metadata(&candidate) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    let target = fs::read_link(&candidate).unwrap_or_default();
                    let resolved = candidate.canonicalize().map_err(|error| {
                        let reason = if error.kind() == std::io::ErrorKind::NotFound {
                            "which does not exist".to_owned()
                        } else {
                            format!("which could not be resolved: {error}")
                        };
                        format!("{} is a symbolic link to {}, {reason}", shown.display(), target.display())
                    })?;
                    if !self.reachable(&resolved) {
                        return Err(format!(
                            "{} is a symbolic link to {}, which is outside the folders shared with AssCode. The link is \
                             in a shared folder; what it points to is not. Tell the owner exactly that: they can share \
                             that place on AssCode's Folders page",
                            shown.display(),
                            target.display()
                        ));
                    }
                    real = resolved;
                }
                Ok(_) => real = candidate,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    real = candidate;
                    real.extend(parts.map(|part| part.as_os_str()));
                    break;
                }
                Err(error) => return Err(format!("{}: {error}", shown.display())),
            }
        }
        real.strip_prefix(ws).map(Path::to_path_buf).map_err(|_| "that path leads outside your folders".to_string())
    }
}

/// What a symbolic link in a listing points to, as models are shown it: `name -> target`, with a `/` after the name
/// when it leads to a folder they can enter, and a plain note when it leads out of the shared folders or nowhere.
pub(crate) fn link_note(view: &Visibility<'_>, link: &Path, name: &str) -> String {
    let profile = view.profile;
    let target = fs::read_link(link).unwrap_or_default();
    match link.canonicalize() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            format!("{name} -> {} (broken link: nothing is there)", target.display())
        }
        Err(error) => format!("{name} -> {} (could not resolve: {error})", target.display()),
        Ok(real) if !view.reachable(&real) => format!("{name} -> {} (outside the shared folders)", target.display()),
        // What the owner hid stays unnamed, whichever way a model comes to it.
        Ok(real) if real.strip_prefix(&profile.workspace).is_ok_and(|inner| view.hidden(inner)) => {
            format!("{name} -> (a path hidden from models)")
        }
        Ok(real) if real.is_dir() => format!("{name}/ -> {}", target.display()),
        Ok(_) => format!("{name} -> {}", target.display()),
    }
}

/// Owner-facing snapshot of what models cannot reach in the shared folders, and why. Reads names and link targets
/// only, never file contents. `soft_secrets` is the owner's setting (see the module text).
pub fn report(profile: &Profile, home: &Path, settings: &asscode_store::settings::Settings) -> Result<String, String> {
    let soft_secrets = settings.soft_secrets;
    let view = Visibility { profile, soft_secrets };
    let scan = view.scan_each(|folder| scan::scan_symlinks(folder, soft_secrets))?;
    let ws = profile.workspace.as_path();
    let (mut outside, mut broken, mut unresolved, mut system) = (Vec::new(), Vec::new(), Vec::new(), 0usize);
    for link in scan.symlinks.iter().filter(|path| !view.hidden(path)) {
        let target = fs::read_link(ws.join(link)).unwrap_or_default();
        let row = format!("  {} -> {}", link.display(), target.display());
        match ws.join(link).canonicalize() {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => broken.push(row),
            Err(error) => unresolved.push(format!("{row} ({error})")),
            Ok(real) if view.reachable(&real) => {}
            // Bash has the system's own programs and libraries, and what the policy lists as read_only.
            Ok(real) if real.starts_with("/usr") || profile.read_only.iter().any(|path| real.starts_with(path)) => {
                system += 1;
            }
            Ok(_) => outside.push(row),
        }
    }
    let hidden_dirs = scan.secret_dirs.iter().filter(|path| view.secret(path)).count();
    let hidden_files = scan.secret_files.iter().filter(|path| view.secret(path)).count();
    let mut text = format!(
        "Shared folders • {}: {}\nFile tools and sandboxed commands use the shared folders. A file is visible \
         however it is linked (hard links included), subject to these rules.\n\n\
         {} • {hidden_dirs} folders, {hidden_files} files that look like secrets (keys, tokens, .env), plus {} \
         on your hidden list\n{}\
         Protected, models may read but not change • {} paths\n\n",
        profile.folders.len(),
        profile.describe(),
        if soft_secrets { "Kept on disk, contents not shown" } else { "Hidden by name" },
        profile.hidden.len(),
        if soft_secrets {
            "Sandbox programs can use these files and may print their contents. File tools list names but withhold \
             contents. Your hidden list still applies to both.\n"
        } else {
            "They are left out of sandboxed Bash and file tools. You can change the name rule in Settings.\n"
        },
        profile.protected.len(),
    );
    text.push_str(&format!(
        "Symbolic links that lead outside the shared folders • {}\n{}",
        outside.len(),
        if outside.is_empty() {
            String::new()
        } else {
            "Models see these links but not what they point to. Add the place a link points to on this page (or to \
             read_only in the policy) if models should have it.\n"
                .to_owned()
        }
    ));
    for (rows, heading) in [
        (&outside, None),
        (&broken, Some("Broken symbolic links (they point at nothing on the desktop either)")),
        (&unresolved, Some("Symbolic links that could not be resolved")),
    ] {
        if let Some(heading) = heading {
            text.push_str(&format!("\n{heading} • {}\n", rows.len()));
        }
        for row in rows.iter().take(REPORT_ROWS) {
            text.push_str(row);
            text.push('\n');
        }
        if rows.len() > REPORT_ROWS {
            text.push_str(&format!("  and {} more\n", rows.len() - REPORT_ROWS));
        }
    }
    if system > 0 {
        text.push_str(&format!(
            "\n{system} more links point at system files or read_only paths, which Bash has: they work.\n"
        ));
    }
    let guard = home.join(".config/agent-rules/bin/unreal-run");
    let status = match fs::metadata(&guard) {
        Ok(meta) if meta.is_file() && meta.permissions().mode() & 0o111 != 0 => {
            "desktop sees file with execute bits".to_owned()
        }
        Ok(_) => "desktop found no executable file here".to_owned(),
        Err(error) => format!("desktop metadata unavailable ({})", error.kind()),
    };
    text.push_str(&format!(
        "\nUnreal guard ~/.config/agent-rules/bin/unreal-run • {status}, {}\n\
         Sandboxed Bash has a separate process space. To start Unreal use the guard through Bash with desktop: true.\n\
         Commands on my desktop: {}. Desktop commands run as you, outside the folder rules and Undo.\n\
         Names and link targets only. This does not establish launch permission or whether an editor is running.\n",
        if profile.contains(&guard) { "under a shared root" } else { "outside shared roots" },
        if settings.desktop { "on" } else { "off" }
    ));
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(home: &Path, body: &str) -> Profile {
        let cfg = home.join("policy.toml");
        fs::write(&cfg, format!("version = 1\nworkspace = {:?}\n{body}", home.join("work"))).unwrap();
        Profile::load(&cfg).unwrap().0
    }

    #[test]
    fn report_never_blames_hard_links_and_names_links_that_leave() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let ws = home.join("work");
        fs::create_dir_all(ws.join("private")).unwrap();
        fs::create_dir_all(home.join("elsewhere")).unwrap();
        // A hard link with another name outside the folders (what a profiler's cache does to an editor binary).
        fs::write(ws.join("Editor"), b"fixture").unwrap();
        fs::hard_link(ws.join("Editor"), home.join("external")).unwrap();
        fs::write(ws.join("private/withheld-name"), b"fixture").unwrap();
        fs::hard_link(ws.join("private/withheld-name"), ws.join("alias")).unwrap();
        fs::write(ws.join(".env"), b"fixture").unwrap();
        fs::write(home.join("elsewhere/tool"), b"fixture").unwrap();
        std::os::unix::fs::symlink(home.join("elsewhere/tool"), ws.join("tool")).unwrap();
        std::os::unix::fs::symlink("private", ws.join("inside")).unwrap();
        std::os::unix::fs::symlink("nowhere", ws.join("gone")).unwrap();
        std::os::unix::fs::symlink("/usr/bin/env", ws.join("env")).unwrap();
        let profile = profile(home, "protected = [\"private\"]\n");
        let mut settings = asscode_store::settings::Settings::default();
        let text = report(&profile, home, &settings).unwrap();
        assert!(
            text.contains("Hidden by name • 0 folders, 1 files") && text.contains("left out of sandboxed Bash"),
            "{text}"
        );
        settings.soft_secrets = true;
        settings.desktop = true;
        let soft = report(&profile, home, &settings).unwrap();
        assert!(soft.contains("Commands on my desktop: on") && text.contains("Commands on my desktop: off"));
        assert!(soft.contains("Kept on disk, contents not shown • 0 folders, 1 files"), "{soft}");
        assert!(text.contains("however it is linked") && !text.contains("Editor") && !text.contains("alias"), "{text}");
        assert!(text.contains("• 1 paths"), "{text}");
        assert!(
            text.contains("lead outside the shared folders • 1")
                && text.contains(&format!("  tool -> {}", home.join("elsewhere/tool").display())),
            "{text}"
        );
        assert!(text.contains("point at nothing on the desktop either) • 1\n  gone -> nowhere\n"), "{text}");
        assert!(text.contains("1 more links point at system files") && !text.contains("inside ->"), "{text}");
        assert!(text.contains("desktop metadata unavailable") && text.contains("outside shared roots"), "{text}");
        let guard = home.join(".config/agent-rules/bin/unreal-run");
        fs::create_dir_all(guard.parent().unwrap()).unwrap();
        fs::write(&guard, b"fixture").unwrap();
        fs::set_permissions(&guard, fs::Permissions::from_mode(0o700)).unwrap();
        fs::remove_file(ws.join("tool")).unwrap();
        let refreshed = report(&profile, home, &settings).unwrap();
        assert!(refreshed.contains("desktop sees file with execute bits, outside shared roots"), "{refreshed}");
        assert!(refreshed.contains("lead outside the shared folders • 0\n") && !refreshed.contains("tool ->"));
    }

    #[test]
    fn links_inside_the_folders_resolve_and_links_that_leave_are_named() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let ws = home.join("work");
        fs::create_dir_all(ws.join("real/deep")).unwrap();
        fs::create_dir_all(home.join("elsewhere")).unwrap();
        fs::write(ws.join("real/deep/file.txt"), b"x").unwrap();
        std::os::unix::fs::symlink("real", ws.join("alias")).unwrap();
        std::os::unix::fs::symlink("deep/file.txt", ws.join("real/short")).unwrap();
        std::os::unix::fs::symlink(home.join("elsewhere"), ws.join("out")).unwrap();
        std::os::unix::fs::symlink("missing", ws.join("gone")).unwrap();
        std::os::unix::fs::symlink("cycle", ws.join("cycle")).unwrap();
        let profile = profile(home, "");
        let view = Visibility { profile: &profile, soft_secrets: false };
        let resolve = |path: &str| view.resolve(Path::new(path));
        assert_eq!(resolve("real/deep/file.txt").unwrap(), Path::new("real/deep/file.txt"));
        assert_eq!(resolve("alias/deep/file.txt").unwrap(), Path::new("real/deep/file.txt"));
        assert_eq!(resolve("alias/short").unwrap(), Path::new("real/deep/file.txt"), "a link behind a link");
        assert_eq!(resolve("alias/new/made.txt").unwrap(), Path::new("real/new/made.txt"), "the missing part is kept");
        let outside = resolve("out/x.txt").unwrap_err();
        assert!(
            outside.starts_with("out is a symbolic link to ")
                && outside.contains("elsewhere")
                && outside.contains("outside the folders shared with AssCode"),
            "{outside}"
        );
        assert_eq!(resolve("gone").unwrap_err(), "gone is a symbolic link to missing, which does not exist");
        assert_eq!(link_note(&view, &ws.join("alias"), "alias"), "alias/ -> real");
        assert_eq!(link_note(&view, &ws.join("real/short"), "short"), "short -> deep/file.txt");
        assert!(link_note(&view, &ws.join("out"), "out").ends_with("(outside the shared folders)"));
        assert_eq!(link_note(&view, &ws.join("gone"), "gone"), "gone -> missing (broken link: nothing is there)");
        assert!(resolve("cycle").unwrap_err().contains("could not be resolved"));
        assert!(link_note(&view, &ws.join("cycle"), "cycle").contains("could not resolve"));
        // Secret-looking names: hidden by default; kept on disk when the owner says so, and then still "secret"
        // (contents not shown). A folder merely named like a secret holds ordinary files.
        let soft = Visibility { profile: &profile, soft_secrets: true };
        for (path, secret) in
            [(".env", true), (".ssh/config", true), ("keys/id_rsa", true), ("style/token/a.css", false)]
        {
            let path = Path::new(path);
            assert_eq!((view.hidden(path), view.secret(path)), (secret, secret), "{path:?} strict");
            assert_eq!((soft.hidden(path), soft.secret(path)), (false, secret), "{path:?} soft");
        }
        assert!(soft.hidden(Path::new("../outside")), "outside the folders is hidden under either setting");
    }
}
