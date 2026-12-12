//! Linux execution boundary. Candidate processes never receive writable host mounts.

use anyhow::{Context, Result, ensure};
use rustix::fs::{self, MemfdFlags, Mode, OFlags};
use serde::Serialize;
use std::{
    collections::HashSet,
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    os::{
        fd::AsRawFd,
        unix::{fs::MetadataExt, process::CommandExt, process::ExitStatusExt},
    },
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const OUTPUT_LIMIT: usize = 256 * 1024;
const INPUT_LIMIT: u64 = 8 * 1024 * 1024;

#[derive(Debug)]
pub struct Request<'a> {
    pub workspace: &'a Path,
    pub inputs: &'a [PathBuf],
    pub program: &'a Path,
    pub args: &'a [String],
    pub timeout: Duration,
}

#[derive(Debug, Serialize)]
pub struct Output {
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub timed_out: bool,
    pub stdout: String,
    pub stderr: String,
    pub output_truncated: bool,
}

impl Output {
    pub fn success(&self) -> bool {
        !self.timed_out && self.code == Some(0)
    }
}

pub fn run(request: &Request<'_>) -> Result<Output> {
    ensure!(
        request.program.is_absolute()
            && request.program.starts_with("/usr")
            && request
                .program
                .components()
                .all(|part| !matches!(part, Component::ParentDir)),
        "candidate executable must be an absolute path under /usr"
    );
    ensure!(
        (Duration::from_millis(50)..=Duration::from_secs(600)).contains(&request.timeout),
        "sandbox timeout out of range"
    );
    ensure!(request.inputs.len() <= 64, "too many sandbox inputs");
    let filter = filter()?;
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    let mut remaining = INPUT_LIMIT;
    let mut command = Command::new("/usr/bin/bwrap");
    command
        .env_clear()
        .args([
            "--unshare-all",
            "--unshare-user",
            "--disable-userns",
            "--die-with-parent",
            "--new-session",
            "--cap-drop",
            "ALL",
            "--clearenv",
            "--ro-bind",
            "/usr",
            "/usr",
            "--symlink",
            "usr/bin",
            "/bin",
            "--symlink",
            "usr/lib",
            "/lib",
            "--symlink",
            "usr/lib64",
            "/lib64",
            "--proc",
            "/proc",
            "--dev",
            "/dev",
            "--size",
            "33554432",
            "--tmpfs",
            "/tmp",
            "--dir",
            "/workspace",
            "--chdir",
            "/workspace",
            "--setenv",
            "HOME",
            "/tmp",
            "--setenv",
            "PATH",
            "/usr/bin:/bin",
            "--setenv",
            "LC_ALL",
            "C",
            "--seccomp",
        ])
        .arg(filter.as_raw_fd().to_string());
    for name in request.inputs {
        ensure!(seen.insert(name), "duplicate sandbox input");
        let (file, bytes) = snapshot(request.workspace, name, remaining)?;
        remaining -= bytes;
        command
            .arg("--ro-bind-data")
            .arg(file.as_raw_fd().to_string())
            .arg(Path::new("/workspace").join(name));
        files.push(file);
    }
    command
        .args(["--remount-ro", "/", "--"])
        .arg(request.program)
        .args(request.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let fds: Vec<_> = std::iter::once(&filter)
        .chain(&files)
        .map(AsRawFd::as_raw_fd)
        .collect();
    // Forked child: only call async-signal-safe functions here. The parent keeps
    // descriptors CLOEXEC so other concurrently launched jobs never inherit them.
    unsafe {
        command.pre_exec(move || {
            for &fd in &fds {
                if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let started = Instant::now();
    let mut child = command.spawn().context("could not start kernel sandbox")?;
    let stdout = child.stdout.take().context("missing candidate stdout")?;
    let stderr = child.stderr.take().context("missing candidate stderr")?;
    let out = thread::spawn(move || collect(stdout));
    let err = thread::spawn(move || collect(stderr));
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= request.timeout {
            timed_out = true;
            // Bubblewrap holds the outer process and a private PID namespace.
            // Its death signal tears down the namespace, including descendants.
            child.kill()?;
            break child.wait()?;
        }
        thread::sleep(Duration::from_millis(5));
    };
    let (stdout, out_truncated) = out
        .join()
        .map_err(|_| anyhow::anyhow!("stdout reader panicked"))??;
    let (stderr, err_truncated) = err
        .join()
        .map_err(|_| anyhow::anyhow!("stderr reader panicked"))??;
    Ok(Output {
        code: status.code(),
        signal: status.signal(),
        timed_out,
        stdout,
        stderr,
        output_truncated: out_truncated || err_truncated,
    })
}

fn collect(mut reader: impl Read) -> std::io::Result<(String, bool)> {
    let mut captured = Vec::new();
    let mut bytes = [0u8; 8192];
    let mut truncated = false;
    loop {
        let read = reader.read(&mut bytes)?;
        if read == 0 {
            return Ok((String::from_utf8_lossy(&captured).into_owned(), truncated));
        }
        let take = read.min(OUTPUT_LIMIT - captured.len());
        captured.extend_from_slice(&bytes[..take]);
        truncated |= take != read;
    }
}

fn snapshot(root: &Path, name: &Path, remaining: u64) -> Result<(File, u64)> {
    ensure!(
        !name.as_os_str().is_empty()
            && name.components().all(|piece| matches!(piece,
            Component::Normal(part) if part != ".git" && part != ".asscode")),
        "sandbox input must be a workspace-relative path outside control directories"
    );
    let directory_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut directory = fs::open(root, directory_flags, Mode::empty())?;
    let parent = name.parent().context("missing sandbox input parent")?;
    for component in parent {
        directory = fs::openat(&directory, component, directory_flags, Mode::empty())?;
    }
    let source = fs::openat(
        &directory,
        name.file_name().context("missing sandbox input basename")?,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .context("sandbox input cannot be opened without following links")?;
    let source = File::from(source);
    let info = source.metadata()?;
    ensure!(
        info.is_file() && info.nlink() == 1 && info.len() <= remaining,
        "sandbox input is not a bounded regular file with a single link"
    );
    let mut contents = Vec::new();
    source.take(remaining + 1).read_to_end(&mut contents)?;
    ensure!(
        contents.len() as u64 <= remaining,
        "sandbox inputs exceed snapshot limit"
    );
    Ok((memfd("asscode-input", &contents)?, contents.len() as u64))
}

fn memfd(name: &str, bytes: &[u8]) -> Result<File> {
    let descriptor = fs::memfd_create(name, MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING)?;
    let mut file = File::from(descriptor);
    file.write_all(bytes)?;
    fs::fcntl_add_seals(
        &file,
        fs::SealFlags::WRITE | fs::SealFlags::GROW | fs::SealFlags::SHRINK | fs::SealFlags::SEAL,
    )?;
    file.seek(SeekFrom::Start(0))?;
    Ok(file)
}

fn filter() -> Result<File> {
    // seccomp_data starts with syscall number at byte 0 and audit arch at byte 4.
    #[cfg(target_arch = "x86_64")]
    const AUDIT_ARCH: u32 = 0xc000_003e;
    #[cfg(target_arch = "aarch64")]
    const AUDIT_ARCH: u32 = 0xc000_00b7;
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    compile_error!("AssCode seccomp supports native x86_64 and aarch64 Linux");

    let mut instructions = Vec::new();
    let mut instruction = |code: u16, jt: u8, jf: u8, value: u32| {
        instructions.extend(code.to_ne_bytes());
        instructions.extend([jt, jf]);
        instructions.extend(value.to_ne_bytes());
    };
    const LD_WORD_ABSOLUTE: u16 = 0x20;
    const JUMP_EQUAL: u16 = 0x15;
    const JUMP_BITS_SET: u16 = 0x45;
    const RETURN: u16 = 0x06;
    const KILL: u32 = 0x8000_0000;
    const ALLOW: u32 = 0x7fff_0000;
    const DENY: u32 = 0x0005_0000 | libc::EPERM as u32;
    instruction(LD_WORD_ABSOLUTE, 0, 0, 4);
    instruction(JUMP_EQUAL, 1, 0, AUDIT_ARCH);
    instruction(RETURN, 0, 0, KILL);
    instruction(LD_WORD_ABSOLUTE, 0, 0, 0);
    #[cfg(target_arch = "x86_64")]
    {
        // The x32 ABI shares AUDIT_ARCH_X86_64 but has a different syscall index.
        instruction(JUMP_BITS_SET, 0, 1, 0x4000_0000);
        instruction(RETURN, 0, 0, KILL);
    }
    for number in [
        libc::SYS_socket,
        libc::SYS_bind,
        libc::SYS_listen,
        libc::SYS_connect,
        libc::SYS_io_uring_setup,
        libc::SYS_io_uring_enter,
        libc::SYS_io_uring_register,
        libc::SYS_ptrace,
        libc::SYS_process_vm_readv,
        libc::SYS_process_vm_writev,
        libc::SYS_open_by_handle_at,
        libc::SYS_bpf,
    ] {
        instruction(JUMP_EQUAL, 0, 1, number as u32);
        instruction(RETURN, 0, 0, DENY);
    }
    instruction(RETURN, 0, 0, ALLOW);
    memfd("asscode-seccomp", &instructions)
}
