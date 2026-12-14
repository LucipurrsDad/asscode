//! Supervisor-side Git operations. The tool policy masks the worktree's .git file.
use anyhow::{Context, Result, ensure};
use asscode_policy::{profile::Profile, secrets};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Serialize, Deserialize)]
pub struct Review {
    repo: PathBuf,
    policy: PathBuf,
    fingerprint: String,
    base: String,
    target: String,
    branch: String,
    head: String,
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("/usr/bin/git")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .current_dir(root)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "user.name=AssCode",
            "-c",
            "user.email=job@localhost",
            "--literal-pathspecs",
        ])
        .args(args)
        .output()?;
    ensure!(
        out.status.success(),
        "Git {} failed: {}",
        args[0],
        String::from_utf8_lossy(&out.stderr).chars().take(500).collect::<String>()
    );
    Ok(String::from_utf8_lossy(&out.stdout).trim_end().into())
}

fn clean(repo: &Path) -> Result<()> {
    ensure!(
        git(repo, &["status", "--porcelain", "--untracked-files=all"])?.is_empty(),
        "Conflict: checkout has local changes"
    );
    Ok(())
}

impl Review {
    pub fn start(attempt: &Path, policy: &Path, repo: &Path) -> Result<PathBuf> {
        let (profile, fingerprint) = Profile::load(policy)?;
        let repo = repo.canonicalize()?;
        ensure!(
            profile.contains(&repo)
                && repo.join(".git").symlink_metadata()?.is_dir()
                && !repo.starts_with(attempt)
                && !attempt.starts_with(&repo),
            "select a Git root within a writable folder outside the store"
        );
        let relative = repo.strip_prefix(&profile.workspace)?;
        ensure!(
            !secrets::looks_secret(relative) && !relative.components().any(|c| c.as_os_str() == ".git"),
            "restricted repository"
        );
        let mut hidden = vec![PathBuf::from(".git")];
        for path in profile.hidden.iter().chain(&profile.protected) {
            let path = profile.workspace.join(path);
            ensure!(!repo.starts_with(&path), "repository is hidden or read-only");
            if let Ok(child) = path.strip_prefix(&repo) {
                hidden.push(child.into());
            }
        }
        ensure!(
            profile.sandbox_only.is_empty() || relative.as_os_str().is_empty(),
            "nested isolation cannot safely rebase custom sandbox_only globs"
        );
        let tree = attempt.join("tree");
        let text = |path: &Path| -> Result<String> { Ok(serde_json::to_string(path)?) };
        let scoped = attempt.join("isolated.toml");
        fs::write(
            &scoped,
            format!(
                "version = 1\nworkspace = {}\nhidden = {}\nprotected = {}\nsandbox_only = {}\n",
                text(&tree)?,
                serde_json::to_string(&hidden)?,
                serde_json::to_string(&hidden)?,
                serde_json::to_string(&profile.sandbox_only)?
            ),
        )?;
        clean(&repo)?;
        let target = git(&repo, &["symbolic-ref", "HEAD"])?;
        let base = git(&repo, &["rev-parse", "HEAD"])?;
        let branch = format!("asscode/{}", &asscode_mcp::changes::sha(attempt.as_os_str().as_encoded_bytes())[..20]);
        git(&repo, &["worktree", "add", "-b", &branch, tree.to_str().context("invalid tree path")?, &base])?;
        let review = Self { repo, policy: policy.into(), fingerprint, base, target, branch, head: String::new() };
        fs::write(attempt.join("isolation.json"), serde_json::to_vec(&review)?)?;
        Profile::load(&scoped)?;
        Ok(scoped)
    }

    pub fn load(dir: &Path) -> Result<Self> {
        Ok(serde_json::from_slice(&fs::read(dir.join("isolation.json"))?)?)
    }

    pub fn seal(dir: &Path) -> Result<()> {
        let mut review = Self::load(dir)?;
        let tree = dir.join("tree");
        let changes = asscode_mcp::changes::list(&dir.join("undo"))?;
        let paths = changes.iter().map(|c| c.path.as_str()).collect::<std::collections::BTreeSet<_>>();
        for path in paths {
            let rel = Path::new(path);
            ensure!(
                rel.components().all(|c| matches!(c,std::path::Component::Normal(s) if s!=".git"))
                    && !secrets::is_rules_file(rel)
                    && !secrets::looks_secret(rel),
                "restricted checkpoint"
            );
            if tree.join(path).exists() || !git(&tree, &["ls-files", "--", path])?.is_empty() {
                git(&tree, &["add", "--", path])?;
            }
        }
        if !git(&tree, &["diff", "--cached", "--name-only"])?.is_empty() {
            git(&tree, &["commit", "-m", "AssCode job for owner review"])?;
        }
        clean(&tree)?;
        review.head = git(&tree, &["rev-parse", "HEAD"])?;
        let diff = git(&tree, &["diff", "--no-ext-diff", "--no-textconv", &review.base, &review.head, "--"])?;
        fs::write(dir.join("branch.diff"), diff)?;
        fs::write(dir.join("isolation.json"), serde_json::to_vec(&review)?)?;
        Ok(())
    }

    pub fn decide(&self, dir: &Path, merge: bool) -> Result<String> {
        ensure!(!dir.join("decision").exists(), "already decided");
        ensure!(Profile::load(&self.policy)?.1 == self.fingerprint, "policy changed; review the checkout manually");
        let tree = dir.join("tree");
        clean(&tree)?;
        ensure!(
            !self.head.is_empty()
                && git(&tree, &["rev-parse", "HEAD"])? == self.head
                && git(&tree, &["symbolic-ref", "HEAD"])? == format!("refs/heads/{}", self.branch),
            "Conflict: reviewed branch changed"
        );
        if merge {
            clean(&self.repo)?;
            ensure!(git(&self.repo, &["symbolic-ref", "HEAD"])? == self.target, "Conflict: destination branch changed");
            let current = git(&self.repo, &["rev-parse", "HEAD"])?;
            let next = if current == self.base {
                self.head.clone()
            } else {
                ensure!(
                    git(&self.repo, &["merge-base", &current, &self.base])? == self.base,
                    "Conflict: destination history changed"
                );
                // Only combine disjoint paths. Never ask a merge driver to resolve competing edits.
                let changed =
                    |rev: &str| git(&self.repo, &["diff", "--no-renames", "--name-only", "-z", &self.base, rev, "--"]);
                let other = changed(&current)?;
                let paths = other.split_terminator('\0').collect::<std::collections::BTreeSet<_>>();
                for path in changed(&self.head)?.split_terminator('\0') {
                    ensure!(!paths.contains(path), "Conflict: both branches changed {path}");
                }
                let tree = git(&self.repo, &["merge-tree", "--write-tree", &current, &self.head])
                    .context("Conflict: could not combine branches safely")?;
                git(
                    &self.repo,
                    &["commit-tree", &tree, "-p", &current, "-p", &self.head, "-m", "Merge reviewed AssCode job"],
                )?
            };
            git(&self.repo, &["merge", "--ff-only", "--no-overwrite-ignore", &next])?;
        }
        let result =
            format!("{} {}. Branch retained for recovery.", if merge { "Merged" } else { "Discarded" }, self.branch);
        fs::write(dir.join("decision"), &result)?;
        git(&self.repo, &["worktree", "remove", tree.to_str().context("invalid tree")?])?;
        Ok(result)
    }
}

#[test]
fn independent_branches_conflict_and_discard() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let repo = root.join("projects/app");
    fs::create_dir_all(&repo)?;
    git(&repo, &["init"])?;
    git(&repo, &["commit", "--allow-empty", "-m", "base"])?;
    let policy = root.join("policy");
    fs::write(&policy, format!("version=1\nworkspace={:?}", root.join("projects")))?;
    let jobs = [root.join("1"), root.join("2"), root.join("3")];
    for (i, dir) in jobs.iter().enumerate() {
        fs::create_dir(dir)?;
        let scoped = Review::start(dir, &policy, &repo)?;
        let (p, _) = Profile::load(&scoped)?;
        assert!(p.hidden.contains(&PathBuf::from(".git")));
        assert!(!p.contains(&repo));
        let bytes = i.to_string();
        let file = if i == 2 { "other" } else { "file" };
        asscode_mcp::changes::record(&dir.join("undo"), Path::new(file), None, bytes.as_bytes())?;
        fs::write(dir.join("tree").join(file), bytes)?;
        Review::seal(dir)?;
        assert!(!repo.join("file").exists());
    }
    Review::load(&jobs[0])?.decide(&jobs[0], true)?;
    Review::load(&jobs[2])?.decide(&jobs[2], true)?;
    assert_eq!(fs::read_to_string(repo.join("other"))?, "2");
    let other = Review::load(&jobs[1])?;
    assert!(other.decide(&jobs[1], true).unwrap_err().to_string().contains("Conflict"));
    other.decide(&jobs[1], false)?;
    assert_eq!(fs::read_to_string(repo.join("file"))?, "0");
    Ok(())
}
