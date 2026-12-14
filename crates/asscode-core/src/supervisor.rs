use crate::queue::{Claim, FixtureOutcome, Outcome, Queue, Step};
use anyhow::{Context, Result, ensure};
use std::{
    env,
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Read, Write},
    os::unix::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const TICK: Duration = Duration::from_millis(100);
const TERM_GRACE: Duration = Duration::from_secs(20);
/// A model job's limit is time without any sign of work (its step's timeout); this ceiling ends even a busy one.
const JOB_CEILING: Duration = Duration::from_secs(6 * 3600);
/// How often a model job's activity is sampled.
const ACTIVITY_EVERY: Duration = Duration::from_secs(5);
const MAX_RESULT_BYTES: u64 = 1024 * 1024;

fn lock_file(path: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path.join("supervisor.lock"))?)
}

pub fn online(path: &Path) -> Result<bool> {
    let file = match File::open(path.join("supervisor.lock")) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    match file.try_lock_shared() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

/// Request a graceful shutdown without signaling a PID that might be stale.
pub fn request_stop(directory: &Path) -> Result<()> {
    asscode_store::storage::private_dir(directory, false)?;
    ensure!(online(directory)?, "the supervisor is not running");
    // A supervisor holds its lock a moment before it writes its generation; a stop asked in between (the owner's Stop
    // right after the app started, on a busy machine) waits for it instead of failing.
    let valid = |text: &str| {
        !text.is_empty() && text.len() <= 64 && text.bytes().all(|byte| byte.is_ascii_digit() || byte == b'-')
    };
    let mut generation = String::new();
    for _ in 0..100 {
        generation = fs::read_to_string(directory.join("supervisor.lock"))?.trim().to_owned();
        if valid(&generation) || !online(directory)? {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    ensure!(online(directory)?, "the supervisor is not running");
    ensure!(valid(&generation), "the supervisor is still starting; try again");
    let request = directory.join(format!("stop-{generation}"));
    match OpenOptions::new().write(true).create_new(true).mode(0o600).open(&request) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub fn serve(directory: &Path, slots: usize, fixtures: bool) -> Result<()> {
    ensure!((1..=16).contains(&slots), "worker slots must be between 1 and 16");
    asscode_store::storage::private_dir(directory, true)?;
    let directory = directory.canonicalize()?;
    let mut lock = lock_file(&directory)?;
    lock.try_lock().context("an AssCode supervisor already owns this store")?;
    let attempts = directory.join("attempts");
    asscode_store::storage::private_dir(&attempts, true)?;
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [libc::SIGINT, libc::SIGTERM] {
        signal_hook::flag::register(signal, Arc::clone(&stop))?;
    }
    let mut queue = Queue::open(&directory, true)?;
    queue.recover()?;
    let generation = format!("{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos());
    lock.set_len(0)?;
    lock.write_all(generation.as_bytes())?;
    lock.sync_data()?;
    let stop_request = directory.join(format!("stop-{generation}"));
    let mut workers = Vec::<Worker>::new();

    loop {
        if stop_request.is_file() {
            stop.store(true, Ordering::Relaxed);
        }
        let stopping = stop.load(Ordering::Relaxed);
        let mut index = 0;
        while index < workers.len() {
            let worker = &mut workers[index];
            if let Some(outcome) = worker.poll(stopping, &queue)? {
                let artifact = if matches!(outcome, Outcome::Complete) {
                    worker.artifact.as_deref().and_then(Path::to_str)
                } else {
                    None
                };
                if worker.budget.is_some()
                    && let Some(dir) = worker.artifact.as_deref().and_then(Path::parent)
                {
                    // A signal can stop a worker before it publishes the worktree for review.
                    if dir.join("isolation.json").is_file()
                        && !dir.join("branch.diff").exists()
                        && let Err(err) = crate::isolation::Review::seal(dir)
                    {
                        fs::write(
                            dir.join("branch-error.txt"),
                            format!("Worktree retained for manual recovery: {err:#}"),
                        )?;
                    }
                    let (status, default) = match outcome {
                        Outcome::Complete => ("done", "provider returned a structured result"),
                        Outcome::Blocked => ("blocked", "admission denied"),
                        Outcome::TimedOut => ("failed", "worker exceeded timeout"),
                        Outcome::Stopped => ("blocked", "supervisor stopped or cancelled"),
                        Outcome::Failed => ("failed", "worker exited without valid success"),
                    };
                    let detail = if matches!(outcome, Outcome::Complete) {
                        fs::read(dir.join("contract.json"))
                            .ok()
                            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                            .and_then(|v| v["detail"].as_str().map(str::to_owned))
                    } else {
                        fs::read_to_string(dir.join("reason.txt")).ok()
                    }
                    .unwrap_or_else(|| default.into());
                    fs::write(
                        dir.join("exit.json"),
                        serde_json::to_vec(&serde_json::json!({"status":status,"detail":detail}))?,
                    )?;
                }
                queue.finish(&worker.key, outcome, artifact)?;
                workers.swap_remove(index);
            } else {
                index += 1;
            }
        }
        if stopping {
            if workers.is_empty() {
                match fs::remove_file(&stop_request) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
                return Ok(());
            }
        } else {
            while workers.len() < slots && !stop.load(Ordering::Relaxed) {
                let Some(claim) = queue.claim(fixtures)? else {
                    break;
                };
                if queue.cancel_requested(&claim.key)? {
                    queue.finish(&claim.key, Outcome::Stopped, None)?;
                    continue;
                }
                let key = claim.key.clone();
                match Worker::spawn(&attempts, claim) {
                    Ok(worker) => {
                        queue.started(&key, worker.child.id())?;
                        workers.push(worker);
                    }
                    Err(error) => {
                        eprintln!("{}", serde_json::json!({"task": key, "error": error.to_string()}));
                        queue.finish(&key, Outcome::Failed, None)?;
                    }
                }
            }
        }
        thread::sleep(TICK);
    }
}

struct Worker {
    key: String,
    child: Child,
    artifact: Option<PathBuf>,
    deadline: Instant,
    /// Model jobs: the step's timeout counts from the last sign of work, not from the start.
    activity: Option<Activity>,
    termination: Option<(Instant, Outcome)>,
    reaped: bool,
    budget: Option<(asscode_providers::Provider, Option<String>, Instant)>,
}

/// A model job's activity clock.
struct Activity {
    idle_limit: Duration,
    ceiling: Instant,
    last_seen: Instant,
    last_probe: Instant,
    sample: Sample,
}

/// What a job's processes and logs had done by one moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sample {
    /// CPU time of every process in the worker's tree, in clock ticks.
    cpu_ticks: u64,
    /// Bytes read and written by those processes.
    io_bytes: u64,
    /// Size of the live transcript and the tool log.
    log_bytes: u64,
}

/// Between two samples ACTIVITY_EVERY apart: real work, or only the background noise an idle CLI makes (measured with
/// Claude's CLI waiting on a tool call: at most 8 ticks and about 1.2 KB per 5 s). Work is a growing transcript or tool
/// log, at least a tenth of a core, or at least 4 KiB of I/O (a model streaming its answer, a build).
fn worked(before: Sample, after: Sample) -> bool {
    let ticks_per_second = u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).unwrap_or(100).max(1);
    let cpu_floor = ticks_per_second * ACTIVITY_EVERY.as_secs() / 10;
    after.log_bytes != before.log_bytes
        || after.cpu_ticks.saturating_sub(before.cpu_ticks) >= cpu_floor
        || after.io_bytes.saturating_sub(before.io_bytes) >= 4096
}

/// What the job has done so far: CPU time and bytes read or written by every process in the worker's tree (the model
/// CLI receiving a long answer, a build in bash, the tool server), plus the size of its live transcript and tool log.
fn activity_sample(root: u32, dir: Option<&Path>) -> Sample {
    let mut parents: Vec<(u32, u32)> = Vec::new();
    if let Ok(entries) = fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let Some(pid) = entry.file_name().to_str().and_then(|name| name.parse::<u32>().ok()) else { continue };
            let Ok(stat) = fs::read_to_string(entry.path().join("stat")) else { continue };
            let Some(after) = stat.rfind(')').map(|at| &stat[at + 2..]) else { continue };
            if let Some(ppid) = after.split_whitespace().nth(1).and_then(|value| value.parse().ok()) {
                parents.push((pid, ppid));
            }
        }
    }
    let mut tree = vec![root];
    let mut index = 0;
    while index < tree.len() {
        let parent = tree[index];
        tree.extend(parents.iter().filter(|(_, ppid)| *ppid == parent).map(|(pid, _)| *pid));
        index += 1;
    }
    let mut sample = Sample::default();
    for pid in tree {
        if let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat"))
            && let Some(after) = stat.rfind(')').map(|at| &stat[at + 2..])
        {
            // Fields 14 and 15 (utime, stime) are the 12th and 13th after the command name.
            let fields: Vec<&str> = after.split_whitespace().collect();
            for index in [11, 12] {
                sample.cpu_ticks += fields.get(index).and_then(|value| value.parse::<u64>().ok()).unwrap_or(0);
            }
        }
        if let Ok(io) = fs::read_to_string(format!("/proc/{pid}/io")) {
            for line in io.lines().filter(|line| line.starts_with("rchar:") || line.starts_with("wchar:")) {
                sample.io_bytes += line[6..].trim().parse::<u64>().unwrap_or(0);
            }
        }
    }
    if let Some(dir) = dir {
        for name in ["stream.txt", "tools.jsonl"] {
            sample.log_bytes += fs::metadata(dir.join(name)).map(|meta| meta.len()).unwrap_or(0);
        }
    }
    sample
}

impl Worker {
    fn spawn(attempts: &Path, claim: Claim) -> Result<Self> {
        let mut artifact = None;
        let timeout;
        let mut command;
        match claim.step.clone() {
            Step::Fixture { millis, outcome } => {
                command = Command::new(env::current_exe()?);
                command.args([
                    "_fixture",
                    &millis.to_string(),
                    match outcome {
                        FixtureOutcome::Pass => "0",
                        FixtureOutcome::Fail => "4",
                        FixtureOutcome::Busy => "3",
                    },
                ]);
                timeout = Duration::from_millis(millis) + Duration::from_secs(5);
            }
            Step::Intern { model, category, prompt, schema, input, timeout_secs } => {
                let home = PathBuf::from(env::var_os("HOME").context("HOME is required for the shared intern guard")?);
                ensure!(home.is_absolute(), "HOME must be absolute");
                let attempt = attempts.join(claim.attempt.to_string());
                fs::create_dir(&attempt).context("cannot create unique worker attempt directory")?;
                let output = attempt.join("result.json");
                command = Command::new(home.join(".config/agent-rules/bin/intern"));
                command
                    .env_clear()
                    .env("HOME", &home)
                    .args(["run", "--model"])
                    .arg(&model)
                    .args(["--category"])
                    .arg(&category)
                    .args(["--agent", "asscode", "--wait", "0", "--prompt-file"])
                    .arg(prompt)
                    .arg("--schema")
                    .arg(schema)
                    .arg("--out")
                    .arg(&output);
                if let Some(runtime) = env::var_os("XDG_RUNTIME_DIR") {
                    command.env("XDG_RUNTIME_DIR", runtime);
                }
                if let Some(input) = input {
                    command.arg("--input").arg(input);
                }
                artifact = Some(output);
                timeout = Duration::from_secs(timeout_secs);
            }
            Step::Provider { timeout_secs, .. } => {
                let attempt = attempts.join(claim.attempt.to_string());
                fs::create_dir(&attempt).context("cannot create unique worker attempt directory")?;
                write_new(&attempt.join("task"), claim.key.as_bytes())?;
                command = Command::new(env::current_exe()?);
                command.arg("_provider").arg(&attempt).arg(serde_json::to_string(&claim.step)?);
                artifact = Some(attempt.join("result.json"));
                timeout = Duration::from_secs(timeout_secs);
            }
        }
        command
            .env("PATH", "/usr/bin:/bin")
            .current_dir(attempts)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // pre_exec runs in the forked child. Only async-signal-safe operations here.
        // Parent ID must match both before and after installing the death signal.
        let parent = std::process::id();
        unsafe {
            command.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::getppid() as u32 != parent {
                    libc::_exit(125);
                }
                Ok(())
            });
        }
        let child = command.spawn().with_context(|| format!("could not start worker for step {}", claim.step_index))?;
        Ok(Self {
            key: claim.key,
            child,
            artifact,
            deadline: Instant::now() + timeout,
            activity: matches!(claim.step, Step::Provider { .. }).then(|| Activity {
                idle_limit: timeout,
                ceiling: Instant::now() + JOB_CEILING.max(timeout),
                last_seen: Instant::now(),
                last_probe: Instant::now(),
                sample: Sample::default(),
            }),
            termination: None,
            reaped: false,
            budget: match claim.step {
                Step::Provider { provider, model, .. } => Some((provider, model, Instant::now())),
                _ => None,
            },
        })
    }

    fn poll(&mut self, stopping: bool, queue: &Queue) -> Result<Option<Outcome>> {
        if let Some(status) = self.child.try_wait()? {
            self.reaped = true;
            let outcome = match self.termination.take() {
                Some((_, outcome)) => outcome,
                None => self.check_result(status),
            };
            return Ok(Some(outcome));
        }
        if let Some((sent_at, _)) = self.termination {
            if sent_at.elapsed() >= TERM_GRACE {
                self.child.kill()?;
            }
            return Ok(None);
        }
        let mut exhausted = false;
        if let Some((provider, model, last)) = &mut self.budget
            && last.elapsed() >= Duration::from_secs(3)
            && let Some(dir) = self.artifact.as_deref().and_then(Path::parent)
        {
            *last = Instant::now();
            let result = if let Ok(id) = fs::read_to_string(dir.join("reviewing")) {
                asscode_providers::Provider::parse(&id).and_then(|p| crate::job::usage(&dir.join("review"), p, None))
            } else {
                crate::job::usage(dir, *provider, model.as_deref())
            };
            if let Err(e) = result {
                exhausted = true;
                fs::write(
                    dir.join("reason.txt"),
                    format!("Usage guard stopped job: {}", e.to_string().replace("; nothing was sent", "")),
                )?;
            }
        }
        let reason = if exhausted {
            Some(Outcome::Blocked)
        } else if stopping || queue.cancel_requested(&self.key)? {
            Some(Outcome::Stopped)
        } else if let Some(activity) = &mut self.activity {
            let dir = self.artifact.as_deref().and_then(Path::parent);
            if activity.last_probe.elapsed() >= ACTIVITY_EVERY {
                activity.last_probe = Instant::now();
                let sample = activity_sample(self.child.id(), dir);
                if worked(activity.sample, sample) {
                    activity.last_seen = Instant::now();
                }
                activity.sample = sample;
            }
            let why = if Instant::now() >= activity.ceiling {
                Some(format!(
                    "Stopped at the {} h ceiling for one job, although it was still working.",
                    JOB_CEILING.as_secs() / 3600
                ))
            } else if activity.last_seen.elapsed() >= activity.idle_limit {
                Some(format!(
                    "Stopped: no sign of work for {} min (no model output, no tool call, no command using the CPU, \
                     nothing received from the model).",
                    activity.idle_limit.as_secs() / 60
                ))
            } else {
                None
            };
            why.map(|why| {
                if let Some(dir) = dir {
                    let _ = fs::write(dir.join("reason.txt"), why);
                }
                Outcome::TimedOut
            })
        } else if Instant::now() >= self.deadline {
            Some(Outcome::TimedOut)
        } else {
            None
        };
        if let Some(reason) = reason {
            self.terminate()?;
            self.termination = Some((Instant::now(), reason));
        }
        Ok(None)
    }

    fn terminate(&mut self) -> io::Result<()> {
        // `Child` still owns an unreaped PID. A terminated child remains a zombie
        // until we reap it, so its PID cannot be reassigned between check and signal.
        let pid = self.child.id() as libc::pid_t;
        if unsafe { libc::kill(pid, libc::SIGTERM) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::ESRCH) => Ok(()),
            _ => Err(error),
        }
    }

    fn check_result(&self, status: ExitStatus) -> Outcome {
        match status.code() {
            Some(0) if self.artifact.as_ref().is_none_or(|path| valid_result(path)) => Outcome::Complete,
            Some(3) => Outcome::Blocked,
            _ => Outcome::Failed,
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if self.reaped {
            return;
        }
        let _ = self.terminate();
        let start = Instant::now();
        while start.elapsed() < TERM_GRACE {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(TICK);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
    file.write_all(bytes)?;
    Ok(())
}

/// Entry point of a provider worker process: `<exe> _provider ATTEMPT_DIR STEP_JSON`. Exit 0 with
/// `result.json` written, 3 when blocked (admission refused, provider unusable; reason in `reason.txt`),
/// 4 when the call failed (reason in `reason.txt`).
pub fn provider_worker(attempt: &Path, step: &str) -> i32 {
    let outcome = (|| -> std::result::Result<(), asscode_providers::Stop> {
        let step: Step = serde_json::from_str(step)?;
        let Step::Provider { provider, model, prompt, policy, repository, reviewer, .. } = step else {
            return Err(asscode_providers::Stop::Failed(anyhow::anyhow!("not a provider step")));
        };
        let mut text = String::new();
        File::open(&prompt)?.take(256 * 1024).read_to_string(&mut text)?;
        // The store is the attempt's grandparent (STORE/attempts/N), never something the model chose.
        let store = attempt.parent().and_then(Path::parent).map(Path::to_path_buf);
        let tools = match (policy, store) {
            (Some(policy), Some(store)) => Some(asscode_providers::ToolAccess { policy, store }),
            _ => None,
        };
        let job = asscode_providers::Job { provider, model, prompt: text, tools };
        crate::job::execute(job, attempt, repository.as_deref(), reviewer)
    })();
    let (code, reason) = match outcome {
        Ok(()) => return 0,
        Err(asscode_providers::Stop::Blocked(reason)) => (3, reason),
        Err(asscode_providers::Stop::Failed(error)) => (4, format!("{error:#}")),
    };
    let _ = write_new(&attempt.join("reason.txt"), reason.as_bytes());
    code
}

fn valid_result(path: &Path) -> bool {
    let Ok(file) = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path) else {
        return false;
    };
    if !file.metadata().is_ok_and(|data| data.is_file() && data.len() <= MAX_RESULT_BYTES) {
        return false;
    }
    let mut bytes = Vec::new();
    file.take(MAX_RESULT_BYTES + 1).read_to_end(&mut bytes).is_ok()
        && bytes.len() as u64 <= MAX_RESULT_BYTES
        && serde_json::from_slice::<serde_json::Value>(&bytes).is_ok()
}

#[cfg(test)]
mod stop_tests {
    use super::*;

    /// The lock is held before the generation is written: a stop asked in that gap waits for it.
    #[test]
    fn a_stop_right_after_start_waits_for_the_generation() {
        let sandbox = tempfile::tempdir().unwrap();
        let store = sandbox.path().join("store");
        asscode_store::storage::private_dir(&store, true).unwrap();
        let lock =
            OpenOptions::new().create(true).truncate(true).write(true).open(store.join("supervisor.lock")).unwrap();
        lock.lock().unwrap();
        assert!(online(&store).unwrap());
        let writer = {
            let path = store.join("supervisor.lock");
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(300));
                fs::write(path, "1234-5").unwrap();
            })
        };
        request_stop(&store).unwrap();
        writer.join().unwrap();
        assert!(store.join("stop-1234-5").is_file());
    }
}

#[cfg(test)]
mod activity_tests {
    use super::*;
    use std::os::unix::process::CommandExt;

    /// Run `script` in its own process group; the guard kills exactly that group.
    struct Group(Child);
    impl Drop for Group {
        fn drop(&mut self) {
            unsafe { libc::kill(-(self.0.id() as libc::pid_t), libc::SIGKILL) };
            let _ = self.0.wait();
        }
    }
    fn group(script: &str) -> Group {
        Group(Command::new("/bin/sh").arg("-c").arg(script).process_group(0).spawn().unwrap())
    }
    /// Two samples ACTIVITY_EVERY apart, as the supervisor takes them.
    fn works(root: u32) -> bool {
        let first = activity_sample(root, None);
        std::thread::sleep(ACTIVITY_EVERY);
        worked(first, activity_sample(root, None))
    }

    #[test]
    fn a_waiting_job_reads_as_idle() {
        let job = group("sleep 30 & wait");
        std::thread::sleep(Duration::from_millis(300));
        assert!(!works(job.0.id()), "sleeping processes do no work");
    }

    /// An idle model CLI is never perfectly still (timers, small log writes): that noise is not work.
    #[test]
    fn background_noise_is_not_work() {
        // One long-lived process, like the CLI (a new process per read would count its own start-up).
        let job = group(
            r#"exec python3 -c 'import time
f = open("/dev/zero", "rb")
while True:
    f.read(300); time.sleep(1)'"#,
        );
        std::thread::sleep(Duration::from_millis(1500));
        assert!(!works(job.0.id()), "a few hundred bytes a second is noise");
    }

    /// A build deep in the tree (model CLI > tool server > bash > compiler) keeps the job alive.
    #[test]
    fn work_in_a_grandchild_counts() {
        let job = group("sh -c 'while :; do :; done' & wait");
        std::thread::sleep(Duration::from_millis(300));
        assert!(works(job.0.id()), "a busy grandchild is activity");
    }

    /// A model streaming its answer (many KB) counts.
    #[test]
    fn streaming_data_counts() {
        let job = group(
            r#"exec python3 -c 'import time
f = open("/dev/zero", "rb")
while True:
    f.read(65536); time.sleep(0.5)'"#,
        );
        std::thread::sleep(Duration::from_millis(1500));
        assert!(works(job.0.id()), "tens of KB per second is work");
    }

    #[test]
    fn a_growing_transcript_counts() {
        let dir = tempfile::tempdir().unwrap();
        let job = group("sleep 30 & wait");
        let before = activity_sample(job.0.id(), Some(dir.path()));
        fs::write(dir.path().join("stream.txt"), "the model said something").unwrap();
        assert!(worked(before, activity_sample(job.0.id(), Some(dir.path()))));
    }
}
