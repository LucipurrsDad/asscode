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

const DESKTOP_UNSEEN: &str = "A command ran on the owner's desktop, outside the sandbox, where AssCode cannot see what \
                              changed. Run a relevant check on the final files.";

/// A successful launch or status request is not a passing result for the command.
pub fn display_verdict(row: &Value) -> &str {
    let verdict = row["verdict"].as_str().unwrap_or("?");
    if verdict != "ok" {
        return verdict;
    }
    let args = &row["args"];
    match row["tool"].as_str() {
        Some("bash") if args["job_id"].is_string() => "started",
        Some("bash_job") if args["stop_requested"] == false => "no stop sent",
        Some("bash_job") if args["action"] == "stop" => "stop requested",
        Some("bash_job") if args["action"] != "list" && args["succeeded"].is_null() && args["exit_code"].is_null() => {
            "running"
        }
        _ => verdict,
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
                if args["desktop"] == true && row["verdict"] != "refused" {
                    // It ran on the owner's desktop, where AssCode does not see what changes: earlier results no longer
                    // stand. A recognised check is still a check of the real files, made after its own changes.
                    generation += 1;
                    last_edit = format!("desktop command: {command}");
                    last_command = format!("{command}: {}", row["detail"].as_str().unwrap_or_default());
                    check = match recognized(args) {
                        Some(label) => Check::outcome(Some(label), ok && row["detail"] == "exit status 0"),
                        None => Check::missing(DESKTOP_UNSEEN),
                    };
                    continue;
                }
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
                if args["desktop"] == true && ok && args["succeeded"].is_null() && args["exit_code"].is_null() {
                    // A live desktop job can still change files, including a job discovered after a reconnect.
                    // A stop request is not evidence of exit. Only a matching start can prove a successful check.
                    let job = jobs.entry(id.to_owned()).or_insert((generation, None, String::new()));
                    if args["action"] == "stop" {
                        job.1 = None;
                    }
                    continue;
                }
                if args["action"] == "stop" {
                    jobs.remove(id);
                    check =
                        Check::missing("Stop requested for a background job. Check its status and the final files.");
                    continue;
                }
                if args["exit_code"].is_null() && ok && jobs.contains_key(id) {
                    continue;
                }
                let started = jobs.remove(id);
                if args["desktop"] == true {
                    // As above, for a background command on the desktop: only a recognised check that started after
                    // the last change counts, and whatever else it was, earlier results no longer stand.
                    let fresh = started.as_ref().is_some_and(|(before, _, _)| *before == generation);
                    generation += 1;
                    last_edit = format!("background job {id} on the desktop");
                    check = match started {
                        Some((_, Some(label), command)) if fresh => {
                            last_command = format!("{command} (job {id}): exit {}", args["exit_code"]);
                            Check::outcome(Some(label), ok && args["succeeded"] == true && args["exit_code"] == 0)
                        }
                        Some((_, Some(_), _)) => Check::missing(
                            "Files changed after the background command started. Run the check again on the final files.",
                        ),
                        _ => Check::missing(DESKTOP_UNSEEN),
                    };
                    continue;
                }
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

    /// A command on the owner's desktop is not something AssCode watched: it unsettles earlier results, and counts
    /// itself only when it is a recognised check that succeeded.
    #[test]
    fn desktop_commands_unsettle_earlier_checks_and_count_only_as_real_checks() {
        let desktop = |cmd: &str, detail: &str| {
            json!({"tool":"bash", "verdict": if detail == "exit status 0" { "ok" } else { "failed" }, "detail": detail,
                   "args":{"command":cmd, "desktop":true}})
        };
        let launch = "~/.config/agent-rules/bin/unreal-run -- Editor Game.uproject";
        let after_launch = replay(&[bash("cargo test"), desktop(launch, "exit status 0")]);
        assert!(!after_launch.passed && after_launch.detail.contains("outside the sandbox"), "{}", after_launch.detail);
        assert!(replay(&[bash("cargo test"), desktop(launch, "exit status 0"), bash("cargo test")]).passed);
        assert!(replay(&[desktop("cargo test --locked", "exit status 0")]).passed);
        assert!(!replay(&[desktop("cargo test --locked", "exit status 101")]).passed);
        // Refused (the owner has desktop commands off): nothing ran, and nothing is claimed.
        let refused = json!({"tool":"bash", "verdict":"refused", "detail":"DESKTOP COMMANDS ARE OFF",
                            "args":{"command":launch,"desktop":true}});
        let denied = replay(&[refused]);
        assert!(!denied.passed && !denied.detail.contains("A command ran"));
        // In the background: a recognised check counts when nothing changed since it started; anything else does not.
        let started =
            |cmd: &str| json!({"tool":"bash", "verdict":"ok", "args":{"command":cmd, "job_id":"b12", "desktop":true}});
        let ended = |code: i64| {
            json!({"tool":"bash_job", "verdict": if code == 0 { "ok" } else { "failed" },
                   "args":{"id":"b12", "desktop":true, "exit_code":code, "succeeded": code == 0}})
        };
        assert!(replay(&[started("cargo test"), ended(0)]).passed);
        assert!(!replay(&[started("cargo test"), ended(1)]).passed);
        let stopping = json!({"tool":"bash_job","verdict":"ok","args":{"id":"b12","action":"stop","desktop":true}});
        assert!(!replay(&[started("cargo test"), stopping.clone(), bash("cargo test")]).passed);
        assert!(!replay(&[started("cargo test"), stopping, ended(0)]).passed);
        let running = json!({"tool":"bash_job","verdict":"ok","args":{"id":"b12","desktop":true}});
        assert!(!replay(&[running, bash("cargo test")]).passed);
        assert!(!replay(&[bash("cargo test"), started(launch), ended(0)]).passed);
        let edit = json!({"tool":"write_file", "verdict":"ok", "args":{"path":"a.rs"}});
        assert!(!replay(&[started("cargo test"), edit, ended(0)]).passed);
        let mut again = ended(0);
        again["args"]["repeat"] = json!(true);
        assert!(replay(&[started("cargo test"), ended(0), again]).passed, "a repeated poll changes nothing");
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
