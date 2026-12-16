//! Interpret the tool server's private audit. Model text and command stdout are never receipts.
use anyhow::Result;
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader},
    path::Path,
};

pub struct Check {
    pub passed: bool,
    pub detail: String,
}

impl Check {
    pub fn missing(detail: impl Into<String>) -> Self {
        Self { passed: false, detail: detail.into() }
    }

    fn outcome(label: Option<&str>, success: bool) -> Self {
        match (label, success) {
            (Some(name), true) => Self { passed: true, detail: format!("{name} exited successfully (0).") },
            (Some(name), false) => {
                Self::missing(format!("{name} did not succeed. Inspect its tool result before approval."))
            }
            (None, false) => {
                Self::missing("The last command failed or was refused. Inspect its tool result before approval.")
            }
            (None, true) => Self::missing(
                "The command succeeded, but AssCode could not identify a check. Inspect the command and its output.",
            ),
        }
    }
}

// Deliberately small grammar. Never accept a prefix, a shell pipeline or a help / dry-run option.
fn recognized(args: &Value) -> Option<&'static str> {
    let raw = args["command"].as_str()?;
    if raw.chars().count() >= 500 || args["command_truncated"] == true || raw.contains(['\r', '\n']) {
        return None;
    }
    let mut cmd = raw.trim_matches(' ');
    if let Some((dir, rest)) = cmd.strip_prefix("cd ").and_then(|s| s.split_once(" && ")) {
        if dir.starts_with(['/', '-']) || !dir.split('/').all(|part| part != ".." && simple(part)) {
            return None;
        }
        cmd = rest;
    }
    let words: Vec<_> = cmd.split(' ').filter(|w| !w.is_empty()).collect();
    match words.as_slice() {
        ["cargo", kind @ ("test" | "check" | "clippy"), options @ ..] => {
            let mut flags = options.iter().copied();
            while let Some(flag) = flags.next() {
                match flag {
                    "--workspace" | "--locked" | "--frozen" | "--offline" | "--release" | "--lib" | "--tests"
                    | "--all-features" | "--all-targets" | "-q" | "--quiet" => (),
                    "-p" | "--package" | "--test" | "--bin" if flags.next().is_some_and(simple) => (),
                    _ => return None,
                }
            }
            Some(match *kind {
                "test" => "cargo test",
                "check" => "cargo check (compilation only)",
                _ => "cargo clippy (lint only)",
            })
        }
        ["pytest"] | ["pytest", "-q"] | ["python3", "-m", "pytest"] | ["python3", "-m", "pytest", "-q"] => {
            Some("pytest")
        }
        ["npm", "test"] => Some("npm test"),
        ["make", "test"] => Some("make test"),
        ["ctest"] | ["ctest", "--output-on-failure"] => Some("ctest"),
        ["go", "test", "./..."] => Some("go test ./..."),
        _ => None,
    }
}

fn simple(word: &str) -> bool {
    !word.is_empty() && !word.starts_with('-') && word.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

pub fn audit(dir: &Path) -> Result<Check> {
    audit_file(&dir.join("tools.jsonl"))
}

pub(crate) fn audit_file(path: &Path) -> Result<Check> {
    if !path.try_exists()? {
        return Ok(Check::missing("No tool log was recorded for this attempt."));
    }
    let mut check = Check::missing("No test or check command was recorded for this attempt.");
    let mut generation = 0_u64;
    let mut last_edit = String::new();
    let mut last_command = String::new();
    let mut jobs = HashMap::new();
    for line in BufReader::new(fs::File::open(path)?).lines() {
        let row: Value = serde_json::from_str(&line?)?;
        let ok = row["verdict"] == "ok";
        let args = &row["args"];
        match row["tool"].as_str() {
            Some("write_file" | "edit_file" | "patch_files")
                if (ok || row["detail"].as_str().is_some_and(|s| s.contains("rollback incomplete")))
                    && args["action"] != "preview" =>
            {
                generation += 1;
                last_edit = if let Some(path) = args["path"].as_str() {
                    path.to_owned()
                } else if let Some(paths) = args["paths"].as_array().filter(|paths| !paths.is_empty()) {
                    paths.iter().filter_map(Value::as_str).take(8).collect::<Vec<_>>().join(", ")
                } else if let Some(group) = args["group"].as_u64() {
                    format!("undo of patch {group}")
                } else {
                    "file edit".into()
                };
                check = Check::missing(format!(
                    "No passing check after the last edit ({last_edit}). Run a relevant check on the final files."
                ));
            }
            Some("run_command") => {
                last_command = format!(
                    "run_command {}: {}",
                    args["name"].as_str().unwrap_or("?"),
                    row["detail"].as_str().unwrap_or_default()
                );
                check = if row["verdict"] == "pending" {
                    Check::missing("Waiting for the owner's approval. The command has not run.")
                } else {
                    Check::outcome(Some("Registered command"), ok && row["detail"] == "exit 0")
                };
            }
            Some("bash") => {
                if let Some(id) = args["job_id"].as_str().filter(|id| ok && crate::background::valid_id(id)) {
                    jobs.insert(
                        id.to_owned(),
                        (generation, recognized(args), args["command"].as_str().unwrap_or_default().to_owned()),
                    );
                    continue;
                }
                let command = args["command"].as_str().unwrap_or_default();
                if args["workspace_unchanged"] == false {
                    generation += 1;
                    last_edit = format!("bash: {command}");
                    last_command.clear();
                    check = Check::missing(format!(
                        "The command changed files or some changes could not be applied ({last_edit}). Check the final files again."
                    ));
                    continue;
                }
                let success = ok && row["detail"] == "exit status 0";
                if success
                    && args["workspace_unchanged"] == true
                    && matches!(
                        args["command"].as_str(),
                        Some("git status" | "git status --short" | "git diff" | "git diff --stat" | "git diff --check")
                    )
                {
                    continue;
                }
                last_command = format!("{command}: {}", row["detail"].as_str().unwrap_or_default());
                check = Check::outcome(recognized(args), success);
            }
            Some("bash_job") => {
                if args["action"] == "list" {
                    continue;
                }
                let id = args["id"].as_str().unwrap_or_default();
                if args["repeat"] == true {
                    continue;
                }
                if args["action"] == "stop" {
                    jobs.remove(id);
                    check = Check::missing("A background job was stopped. Check the final files again.");
                    continue;
                }
                if args["exit_code"].is_null() && ok && jobs.contains_key(id) {
                    continue;
                }
                let started = jobs.remove(id);
                if args["workspace_unchanged"] != true {
                    generation += 1;
                    last_edit = format!("background job {id}");
                    check = Check::missing(
                        "The background job changed files or its result could not be verified. Check the final files again.",
                    );
                } else if let Some((before, label, command)) = started {
                    last_command = format!("{command} (job {id}): exit {}", args["exit_code"]);
                    check = if before != generation {
                        Check::missing(format!(
                            "Files changed after the background command started ({last_edit}). Run the check again."
                        ))
                    } else {
                        Check::outcome(label, ok && args["succeeded"] == true && args["exit_code"] == 0)
                    };
                } else {
                    check = Check::missing("The background result has no matching start in this attempt.");
                }
            }
            _ => {}
        }
    }
    if !jobs.is_empty() {
        let mut ids: Vec<_> = jobs.into_keys().collect();
        ids.sort();
        check = Check::missing(format!(
            "A background command has no final result. Check with bash_job: {}.",
            ids.join(", ")
        ));
    }
    if !last_command.is_empty() {
        check.detail.push_str(&format!(" Last command: {}", last_command.chars().take(600).collect::<String>()));
    }
    Ok(check)
}

/// Keep old contracts readable without promoting historical failures or accepting a model's claims.
pub fn review_message(dir: &Path) -> String {
    let warn = |why: &str| format!("⚠ Done without a verified passing check. {why}");
    if dir.join("undo-after-review").exists() {
        return warn("Undo changed the files after the job. Verify the current files before approval.");
    }
    let Some(result) =
        fs::read(dir.join("contract.json")).ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
    else {
        return warn("The job result is missing or unreadable. Inspect the evidence before approval.");
    };
    let detail = result["check_detail"].as_str();
    if result["passing_check"] == true && result["status"] == "done" {
        return format!(
            "✓ {} Inspect the scope before approval.",
            detail.unwrap_or("A recognized check exited successfully.")
        );
    }
    if let Some(reason) = detail.filter(|_| result["passing_check"] == false) {
        return warn(reason);
    }
    if let Ok(check) = audit(dir)
        && !check.passed
    {
        return warn(&check.detail);
    }
    warn("No confirmed pass in this job result. Inspect the tool calls before approval.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn replay(rows: &[Value]) -> Check {
        let tmp = tempfile::tempdir().unwrap();
        let lines = rows.iter().map(Value::to_string).collect::<Vec<_>>().join("\n");
        fs::write(tmp.path().join("tools.jsonl"), lines).unwrap();
        audit(tmp.path()).unwrap()
    }

    fn bash(cmd: &str) -> Value {
        json!({"tool":"bash", "verdict":"ok", "detail":"exit status 0", "args":{"command":cmd, "workspace_unchanged":true}})
    }

    fn start() -> Value {
        json!({"tool":"bash", "verdict":"ok", "args":{"command":"cd projects/asscode && cargo test --locked -p asscode-core --lib", "job_id":"b12"}})
    }

    fn finish() -> Value {
        json!({"tool":"bash_job", "verdict":"ok", "args":{"id":"b12", "workspace_unchanged":true, "exit_code":0, "succeeded":true}})
    }

    #[test]
    fn checks_accept_only_complete_commands() {
        for cmd in [
            "cargo test --locked",
            "cd projects/my-app && cargo test -q -p my-app --lib",
            "cargo test --workspace --locked",
            "ctest --output-on-failure",
            "python3 -m pytest -q",
        ] {
            assert!(replay(&[bash(cmd)]).passed, "{cmd}");
        }
        for cmd in [
            "cd ../bad && cargo test",
            "cargo test && true",
            "cargo test; true",
            "cargo test --no-run",
            "cargo test -- --list",
            "cargo test --help",
            "cargo test -p --help",
            "cargo test -p $(echo x)",
            "pytest --collect-only",
            "cargo test\ntrue",
            "cargo test | cat",
            "echo cargo test",
            "git diff --check",
        ] {
            assert!(!replay(&[bash(cmd)]).passed, "{cmd}");
        }
        let mut shortened = bash("cargo test");
        shortened["args"]["command_truncated"] = json!(true);
        assert!(!replay(&[shortened]).passed);
        assert!(!replay(&[bash(&format!("cargo test{}", " ".repeat(490)))]).passed);
        assert!(replay(&[bash("cargo check")]).detail.contains("compilation only"));
    }

    #[test]
    fn only_matched_successful_completion_counts() {
        let poll = json!({"tool":"bash_job", "verdict":"ok", "args":{"id":"b12"}});
        assert!(!replay(&[start(), poll.clone()]).passed);
        assert!(replay(&[start(), poll, finish()]).passed);
        assert!(!replay(&[finish()]).passed);
        for (key, value) in [
            ("id", json!("b13")),
            ("succeeded", json!(false)),
            ("exit_code", json!(124)),
            ("workspace_unchanged", json!(false)),
            ("repeat", json!(true)),
        ] {
            let mut end = finish();
            end["args"][key] = value;
            assert!(!replay(&[start(), end]).passed, "{key}");
        }
        let mut stop = finish();
        stop["args"]["action"] = json!("stop");
        assert!(!replay(&[start(), stop, finish()]).passed);
    }

    #[test]
    fn edits_invalidate_results_and_repeated_polls_cannot_restore_them() {
        let edit = json!({"tool":"edit_file", "verdict":"ok"});
        assert!(!replay(&[start(), edit.clone(), finish()]).passed);
        let mut repeat = finish();
        repeat["args"]["repeat"] = json!(true);
        assert!(!replay(&[start(), finish(), edit.clone(), repeat]).passed);
        let mut copyback = bash("git status");
        copyback["args"]["workspace_unchanged"] = json!(false);
        assert!(!replay(&[start(), copyback, finish()]).passed);
        assert!(replay(&[edit, bash("cargo test"), bash("git status --short")]).passed);
        assert!(
            !replay(&[bash("cargo test"), json!({"tool":"run_command", "verdict":"failed", "detail":"exit 1"})]).passed
        );
        assert!(replay(&[json!({"tool":"run_command", "verdict":"ok", "detail":"exit 0"})]).passed);
    }

    #[test]
    fn old_contracts_do_not_upgrade_and_undo_wins() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        fs::write(dir.join("tools.jsonl"), bash("cargo test --locked").to_string())?;
        assert!(review_message(dir).contains("missing"));
        fs::write(dir.join("contract.json"), r#"{"status":"done","passing_check":false}"#)?;
        assert!(review_message(dir).starts_with('⚠'));
        fs::write(dir.join("contract.json"), r#"{"status":"done","passing_check":true}"#)?;
        assert!(review_message(dir).starts_with('✓'));
        fs::write(dir.join("undo-after-review"), [])?;
        assert!(review_message(dir).contains("Undo"));
        fs::write(dir.join("tools.jsonl"), "{broken")?;
        assert!(audit(dir).is_err());
        Ok(())
    }
}
