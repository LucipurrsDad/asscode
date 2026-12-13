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
    termination: Option<(Instant, Outcome)>,
    reaped: bool,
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
            termination: None,
            reaped: false,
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
        let reason = if stopping || queue.cancel_requested(&self.key)? {
            Some(Outcome::Stopped)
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
        let Step::Provider { provider, model, prompt, policy, .. } = step else {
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
        asscode_providers::run(&job, attempt).map(|_| ())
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
