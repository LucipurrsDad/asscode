//! Background bash jobs: long commands (bakes, renders, builds) that outlive the tool server that started them. In a
//! chat every turn starts a new CLI, and with it a new tool server, so the job runs in its own detached process
//! (`asscode _bash-job DIR`, a new session) with everything it needs in `STORE/bash-jobs/<id>/`:
//!   spec.json   the command, time limit and the sandbox plan worked out when it was started
//!   runner.pid  the runner (its process group is the job: stopping it stops the sandbox)
//!   log/output.log  everything the command prints, readable while it runs
//!   done.json   the exit status, written when the command ends
//!   applied.txt the report once its file changes were brought back (by the first bash_job check after it ended)
use crate::SandboxPlan;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// At most this many background jobs run at once.
pub const MAX_RUNNING: usize = 3;
/// A background job's time limit: at most 6 hours.
pub const MAX_SECONDS: u64 = 6 * 3600;

#[derive(Serialize, Deserialize)]
pub struct Spec {
    pub id: String,
    pub command: String,
    pub timeout_secs: u64,
    /// Unix seconds.
    pub started: u64,
    pub plan: SandboxPlan,
}

#[derive(Serialize, Deserialize)]
pub struct Done {
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub timed_out: bool,
    /// The sandbox could not run it at all.
    #[serde(default)]
    pub error: String,
    pub ended: u64,
}

pub fn jobs_dir(store: &Path) -> PathBuf {
    store.join("bash-jobs")
}

pub fn new_id() -> String {
    format!("b{}", SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_nanos()))
}

/// A job id as given by a model: `b` and digits only (it names a folder).
pub fn valid_id(id: &str) -> bool {
    id.len() <= 40 && id.starts_with('b') && id.len() > 1 && id[1..].bytes().all(|byte| byte.is_ascii_digit())
}

/// The runner's pid, if that process is still our runner for this job.
pub fn runner(dir: &Path) -> Option<i32> {
    let pid: i32 = fs::read_to_string(dir.join("runner.pid")).ok()?.trim().parse().ok()?;
    let cmdline = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let wanted = dir.as_os_str().as_encoded_bytes();
    (cmdline.windows(9).any(|part| part == b"_bash-job") && cmdline.windows(wanted.len()).any(|part| part == wanted))
        .then_some(pid)
}

/// Jobs still running (by id).
pub fn running(store: &Path) -> Vec<String> {
    fs::read_dir(jobs_dir(store))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| !entry.path().join("done.json").exists() && runner(&entry.path()).is_some())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

/// Start the detached runner for a job folder (its own session and process group; nothing tied to this process).
pub fn launch(dir: &Path) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let mut command = Command::new(exe);
    command.arg("_bash-job").arg(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command.spawn()?;
    fs::write(dir.join("runner.pid"), child.id().to_string())?;
    // The runner is not waited for here (it outlives this process); its exit is reaped by init.
    std::mem::forget(child);
    Ok(())
}

/// Stop a running job: the sandbox under the runner is ended (everything in it goes with it), the runner itself
/// stays to record how the job ended.
pub fn stop(dir: &Path) -> bool {
    let Some(pid) = runner(dir) else { return false };
    let children = fs::read_to_string(format!("/proc/{pid}/task/{pid}/children")).unwrap_or_default();
    let mut stopped = false;
    for child in children.split_whitespace().filter_map(|child| child.parse::<i32>().ok()) {
        stopped |= unsafe { libc::kill(child, libc::SIGTERM) == 0 };
    }
    stopped
}

/// The end of a job's output (at most `limit` bytes, cut at a line start).
pub fn output_tail(dir: &Path, limit: usize) -> String {
    let Ok(bytes) = fs::read(dir.join("log/output.log")) else { return String::new() };
    let start = bytes.len().saturating_sub(limit);
    let text = String::from_utf8_lossy(&bytes[start..]).into_owned();
    if start > 0 {
        let cut = text.find('\n').map_or(0, |at| at + 1);
        format!("[... {} earlier bytes not shown]\n{}", start + cut, &text[cut..])
    } else {
        text
    }
}

/// The runner (`asscode _bash-job DIR`): runs the job's command in its planned sandbox with the output going to the
/// log, then records how it ended. File changes stay in the job's overlay until a bash_job check applies them.
pub fn run_job(dir: &Path) -> anyhow::Result<()> {
    let spec: Spec = serde_json::from_slice(&fs::read(dir.join("spec.json"))?)?;
    // Everything the command prints goes to the log, so it can be read while it runs.
    let script = format!("exec > /asscode-log/output.log 2>&1\n{}", spec.command);
    let outcome =
        spec.plan.run(&script, Duration::from_secs(spec.timeout_secs.clamp(1, MAX_SECONDS)), Some(&dir.join("log")));
    let ended = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
    let done = match outcome {
        Ok(output) => {
            Done { code: output.code, signal: output.signal, timed_out: output.timed_out, error: String::new(), ended }
        }
        Err(error) => Done { code: None, signal: None, timed_out: false, error: format!("{error:#}"), ended },
    };
    let temporary = dir.join("done.json.new");
    fs::write(&temporary, serde_json::to_vec(&done)?)?;
    fs::rename(temporary, dir.join("done.json"))?;
    Ok(())
}
