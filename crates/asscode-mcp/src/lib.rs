//! AssCode's MCP tool server (stdio only: launched by the model CLI as a child process, no network listener).
//!
//! Every tool acts only inside the operator policy's workspace and goes through AssCode's existing rules:
//! protected paths are never written, writes never follow symlinks or hard links, commands are only the policy's
//! registered commands (the model chooses a name, never a command line) and run in the bwrap sandbox, and a
//! command marked "approval required" runs only after the owner allows it once. Every call is appended to the
//! job's audit log. Only tools that passed the conformance suite for this exact binary are offered
//! (see `qualify`); the rest are disabled in the router, so they are neither listed nor callable.

pub mod changes;
pub mod qualify;

use anyhow::{Context, Result, ensure};
use asscode_policy::profile::Profile;
use rmcp::{
    ErrorData as McpError, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Every tool the server knows. Only qualified ones are offered.
pub const TOOLS: [&str; 5] = ["read_file", "list_dir", "write_file", "list_commands", "run_command"];
const READ_LIMIT: u64 = 256 * 1024;
const WRITE_LIMIT: usize = 1024 * 1024;
const LIST_LIMIT: usize = 500;

/// Written by the provider runner for one job, read by `asscode _mcp CONFIG`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct JobConfig {
    /// Operator policy profile (TOML): workspace, protected paths, registered commands.
    pub policy: PathBuf,
    /// AssCode store (approvals live here).
    pub store: PathBuf,
    /// Append-only JSON lines, one per tool call.
    pub audit: PathBuf,
    /// Tools to offer; anything not also qualified for this binary is dropped.
    pub tools: Vec<String>,
    /// Qualification record to check this binary against (CLIs pass only some environment variables to MCP
    /// servers, so the location is given explicitly). The binary's own SHA-256 must match the record.
    #[serde(default)]
    pub record: Option<PathBuf>,
}

struct State {
    profile: Profile,
    fingerprint: String,
    store: PathBuf,
    audit: Mutex<File>,
    /// Checkpoints of this job's writes (next to its audit log).
    undo: PathBuf,
}

#[derive(Clone)]
pub struct AssCodeTools {
    state: Arc<State>,
    tool_router: ToolRouter<Self>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PathArgs {
    #[schemars(description = "Path relative to the workspace root (\"..\" is not allowed)")]
    pub path: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct WriteArgs {
    #[schemars(description = "Path relative to the workspace root (\"..\" is not allowed)")]
    pub path: String,
    #[schemars(description = "Complete new file contents (UTF-8, at most 1 MiB)")]
    pub content: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CommandArgs {
    #[schemars(description = "Name of a registered command from list_commands")]
    pub name: String,
    #[schemars(description = "Approval request number, for a command that needed the owner's approval")]
    pub approval_id: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct NoArgs {}

fn ok(text: impl Into<String>) -> Result<CallToolResult, McpError> {
    Ok(CallToolResult::success(vec![ContentBlock::text(text.into())]))
}

fn refused(text: impl Into<String>) -> Result<CallToolResult, McpError> {
    Ok(CallToolResult::error(vec![ContentBlock::text(text.into())]))
}

impl AssCodeTools {
    pub fn open(config: &JobConfig, qualified: &[String]) -> Result<Self> {
        let (profile, fingerprint) = Profile::load(&config.policy)?;
        let audit = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&config.audit)
            .context("cannot open the tool audit log")?;
        let mut tool_router = Self::tool_router();
        for name in TOOLS {
            let offered = config.tools.iter().any(|tool| tool == name) && qualified.iter().any(|tool| tool == name);
            if !offered {
                tool_router.disable_route(name);
            }
        }
        Ok(Self {
            state: Arc::new(State {
                profile,
                fingerprint,
                store: config.store.clone(),
                audit: Mutex::new(audit),
                undo: undo_dir(&config.audit),
            }),
            tool_router,
        })
    }

    pub fn offered(&self) -> Vec<String> {
        self.tool_router.list_all().into_iter().map(|tool| tool.name.into_owned()).collect()
    }

    fn workspace(&self) -> &Path {
        &self.state.profile.workspace
    }

    fn record(&self, tool: &str, args: Value, verdict: &str, detail: &str) {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
        let detail: String = detail.chars().take(2000).collect();
        let line = json!({"time": time, "tool": tool, "args": args, "verdict": verdict, "detail": detail});
        if let Ok(mut file) = self.state.audit.lock() {
            let _ = writeln!(file, "{line}");
        }
    }

    /// A workspace-relative path without "..", absolute parts or control characters.
    fn relative(&self, path: &str) -> std::result::Result<PathBuf, String> {
        let candidate = Path::new(path);
        if path.is_empty() || path.len() > 4096 || path.chars().any(char::is_control) {
            return Err("invalid path".into());
        }
        let mut relative = PathBuf::new();
        for part in candidate.components() {
            match part {
                Component::Normal(part) => relative.push(part),
                Component::CurDir => {}
                Component::RootDir if candidate.starts_with(self.workspace()) => {
                    return self.relative(candidate.strip_prefix(self.workspace()).unwrap_or(candidate).to_str().unwrap_or(""));
                }
                _ => return Err("paths must stay inside the workspace (no \"..\", no absolute paths outside it)".into()),
            }
        }
        Ok(relative)
    }

    fn protected(&self, relative: &Path) -> bool {
        self.state.profile.protected.iter().any(|protected| {
            let protected = protected.strip_prefix(self.workspace()).unwrap_or(protected);
            relative.starts_with(protected)
        })
    }

    /// The real location of an existing path, which must still be inside the workspace.
    fn existing(&self, relative: &Path) -> std::result::Result<PathBuf, String> {
        let full = self.workspace().join(relative);
        let real = full.canonicalize().map_err(|_| "no such file or folder in the workspace".to_string())?;
        if !real.starts_with(self.workspace()) {
            return Err("that path leads outside the workspace".into());
        }
        Ok(real)
    }
}

#[tool_router]
impl AssCodeTools {
    #[tool(description = "Read a UTF-8 text file in the workspace (up to 256 KiB).")]
    fn read_file(&self, Parameters(args): Parameters<PathArgs>) -> Result<CallToolResult, McpError> {
        let result = (|| -> std::result::Result<String, String> {
            let relative = self.relative(&args.path)?;
            let real = self.existing(&relative)?;
            let meta = fs::metadata(&real).map_err(|error| error.to_string())?;
            if !meta.is_file() {
                return Err("not a file".into());
            }
            let mut text = String::new();
            File::open(&real)
                .and_then(|file| file.take(READ_LIMIT).read_to_string(&mut text))
                .map_err(|error| format!("cannot read it as UTF-8 text: {error}"))?;
            if meta.len() > READ_LIMIT {
                text.push_str(&format!("\n[truncated: file is {} bytes, showing the first {READ_LIMIT}]", meta.len()));
            }
            Ok(text)
        })();
        let args = json!({"path": args.path});
        match result {
            Ok(text) => {
                self.record("read_file", args, "ok", &format!("{} bytes", text.len()));
                ok(text)
            }
            Err(reason) => {
                self.record("read_file", args, "refused", &reason);
                refused(reason)
            }
        }
    }

    #[tool(description = "List a folder in the workspace (\".\" for the root). Folders end with \"/\".")]
    fn list_dir(&self, Parameters(args): Parameters<PathArgs>) -> Result<CallToolResult, McpError> {
        let result = (|| -> std::result::Result<String, String> {
            let relative = if args.path == "." { PathBuf::new() } else { self.relative(&args.path)? };
            let real = self.existing(&relative)?;
            let mut names: Vec<String> = fs::read_dir(&real)
                .map_err(|error| error.to_string())?
                .flatten()
                .map(|entry| {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if entry.file_type().is_ok_and(|kind| kind.is_dir()) { format!("{name}/") } else { name }
                })
                .collect();
            names.sort();
            let total = names.len();
            names.truncate(LIST_LIMIT);
            let mut text = names.join("\n");
            if total > LIST_LIMIT {
                text.push_str(&format!("\n[{} more entries not shown]", total - LIST_LIMIT));
            }
            Ok(text)
        })();
        let args = json!({"path": args.path});
        match result {
            Ok(text) => {
                self.record("list_dir", args, "ok", &format!("{} entries", text.lines().count()));
                ok(text)
            }
            Err(reason) => {
                self.record("list_dir", args, "refused", &reason);
                refused(reason)
            }
        }
    }

    #[tool(description = "Create or replace a UTF-8 text file in the workspace. Protected paths, symlinks and hard-linked files are refused.")]
    fn write_file(&self, Parameters(args): Parameters<WriteArgs>) -> Result<CallToolResult, McpError> {
        let result = (|| -> std::result::Result<String, String> {
            let relative = self.relative(&args.path)?;
            if relative.as_os_str().is_empty() {
                return Err("name a file".into());
            }
            if self.protected(&relative) {
                return Err("that path is protected by the operator policy".into());
            }
            if args.content.len() > WRITE_LIMIT {
                return Err("content is larger than 1 MiB".into());
            }
            let full = self.workspace().join(&relative);
            let parent = full.parent().ok_or("invalid path")?;
            let real_parent = parent.canonicalize().map_err(|_| "the folder does not exist in the workspace".to_string())?;
            if !real_parent.starts_with(self.workspace()) {
                return Err("that path leads outside the workspace".into());
            }
            let target = real_parent.join(full.file_name().ok_or("invalid path")?);
            let target_relative = target.strip_prefix(self.workspace()).map_err(|_| "invalid path")?;
            if self.protected(target_relative) {
                return Err("that path is protected by the operator policy".into());
            }
            let mut before = None;
            if let Ok(meta) = fs::symlink_metadata(&target) {
                if meta.file_type().is_symlink() {
                    return Err("refusing to write through a symbolic link".into());
                }
                if !meta.is_file() {
                    return Err("not a regular file".into());
                }
                if meta.nlink() > 1 {
                    return Err("refusing to write a file with more than one hard link".into());
                }
                let mut bytes = Vec::new();
                File::open(&target)
                    .and_then(|mut file| file.read_to_end(&mut bytes))
                    .map_err(|error| format!("cannot read the current file to keep an undo copy: {error}"))?;
                before = Some((bytes, meta.mode()));
            }
            // No write without a way back: the checkpoint must be on disk first.
            let seq = changes::record(
                &self.state.undo,
                target_relative,
                before.as_ref().map(|(bytes, mode)| (bytes.as_slice(), *mode)),
                args.content.as_bytes(),
            )
            .map_err(|error| format!("could not save an undo checkpoint, so nothing was written: {error}"))?;
            // Atomic replace: a temporary file in the same folder, then rename (never follows links).
            let temporary = real_parent.join(format!(".asscode-write-{}", std::process::id()));
            let _ = fs::remove_file(&temporary);
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o644)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&temporary)
                .map_err(|error| error.to_string())?;
            file.write_all(args.content.as_bytes()).and_then(|()| file.sync_all()).map_err(|error| error.to_string())?;
            fs::rename(&temporary, &target).map_err(|error| {
                let _ = fs::remove_file(&temporary);
                error.to_string()
            })?;
            Ok(format!("wrote {} bytes to {} (checkpoint {seq}, can be undone)", args.content.len(), target_relative.display()))
        })();
        let args_log = json!({"path": args.path, "bytes": args.content.len()});
        match result {
            Ok(text) => {
                self.record("write_file", args_log, "ok", &text);
                ok(text)
            }
            Err(reason) => {
                self.record("write_file", args_log, "refused", &reason);
                refused(reason)
            }
        }
    }

    #[tool(description = "List the commands the operator registered for this workspace, and whether each needs the owner's approval.")]
    fn list_commands(&self, Parameters(_): Parameters<NoArgs>) -> Result<CallToolResult, McpError> {
        let lines: Vec<String> = self
            .state
            .profile
            .commands
            .iter()
            .map(|(name, command)| {
                let approval = if command.requires_approval() { "needs approval" } else { "routine" };
                format!("{name}: {} {} ({approval})", command.program.display(), command.args.join(" "))
            })
            .collect();
        self.record("list_commands", json!({}), "ok", &format!("{} commands", lines.len()));
        ok(if lines.is_empty() { "No commands are registered.".into() } else { lines.join("\n") })
    }

    #[tool(description = "Run a registered command by name in AssCode's sandbox (no network, read-only workspace snapshot). Commands that need approval return a request number; call again with approval_id once the owner allows it.")]
    fn run_command(&self, Parameters(args): Parameters<CommandArgs>) -> Result<CallToolResult, McpError> {
        let log = json!({"name": args.name, "approval_id": args.approval_id});
        let profile = &self.state.profile;
        let command = match profile.command(&args.name) {
            Ok(command) => command,
            Err(error) => {
                self.record("run_command", log, "refused", &error.to_string());
                return refused(format!("{error}. Use list_commands to see the registered names."));
            }
        };
        if command.requires_approval() {
            let mut approvals = match asscode_store::approvals::Approvals::open(&self.state.store, true) {
                Ok(approvals) => approvals,
                Err(error) => return refused(format!("approvals are unavailable: {error}")),
            };
            match args.approval_id {
                None => {
                    let exact = json!({"program": command.program, "args": command.args}).to_string();
                    return match approvals.add(&self.state.fingerprint, &args.name, &exact) {
                        Ok(id) => {
                            self.record("run_command", log, "pending", &format!("approval request #{id}"));
                            ok(format!(
                                "This command needs the owner's approval. Request #{id} is waiting on the Approvals page. \
                                 Do not claim it ran. Once the owner allows it, call run_command again with approval_id={id}."
                            ))
                        }
                        Err(error) => refused(format!("could not request approval: {error}")),
                    };
                }
                Some(id) => {
                    if let Err(error) = approvals.consume(id, &self.state.fingerprint, &args.name) {
                        self.record("run_command", log, "refused", &error.to_string());
                        return refused(format!("not approved: {error}"));
                    }
                }
            }
        }
        let output = asscode_sandbox::run(&asscode_sandbox::Request {
            workspace: &profile.workspace,
            inputs: &command.inputs,
            program: &command.program,
            args: &command.args,
            timeout: Duration::from_millis(command.timeout_ms),
        });
        match output {
            Ok(output) => {
                let code = if output.timed_out { 124 } else { output.code.unwrap_or_else(|| 128 + output.signal.unwrap_or(1)) };
                let text = format!(
                    "exit status {code}{}\n--- stdout ---\n{}\n--- stderr ---\n{}{}",
                    if output.timed_out { " (timed out)" } else { "" },
                    output.stdout,
                    output.stderr,
                    if output.output_truncated { "\n[output truncated]" } else { "" }
                );
                self.record("run_command", log, if output.success() { "ok" } else { "failed" }, &format!("exit {code}"));
                if output.success() {
                    ok(text)
                } else {
                    Ok(CallToolResult::error(vec![ContentBlock::text(text)]))
                }
            }
            Err(error) => {
                self.record("run_command", log, "refused", &error.to_string());
                refused(format!("the sandbox refused to run it: {error}"))
            }
        }
    }
}

// `router = self.tool_router`: the default would build a fresh, unfiltered router per call (found by the suite).
#[tool_handler(router = self.tool_router)]
impl ServerHandler for AssCodeTools {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("asscode", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "AssCode tools act only inside the operator's workspace. Use them instead of guessing; a tool result \
                 is the only evidence that something happened. Protected paths cannot be written. Commands are the \
                 registered ones only; some need the owner's approval first: never claim a command ran unless \
                 run_command returned its exit status.",
            )
    }
}

/// Where a job's checkpoints live: `undo/` next to its audit log.
pub fn undo_dir(audit: &Path) -> PathBuf {
    audit.with_file_name("undo")
}

/// `asscode _mcp CONFIG`: serve one job's tools on stdin/stdout until the client closes.
pub fn serve_stdio(config: &Path) -> Result<()> {
    let config: JobConfig = serde_json::from_slice(&fs::read(config).context("cannot read the MCP job config")?)
        .context("invalid MCP job config")?;
    ensure!(config.policy.is_absolute() && config.store.is_absolute(), "MCP job paths must be absolute");
    let qualified = qualify::qualified_tools_in(config.record.as_deref(), &std::env::current_exe()?).unwrap_or_default();
    let tools = AssCodeTools::open(&config, &qualified)?;
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    runtime.block_on(async move {
        let service = tools.serve(rmcp::transport::stdio()).await?;
        service.waiting().await?;
        anyhow::Ok(())
    })
}
