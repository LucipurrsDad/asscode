use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    version: u32,
    pub workspace: PathBuf,
    #[serde(default)]
    pub protected: Vec<PathBuf>,
    pub commands: BTreeMap<String, ApprovedCommand>,
    /// Host paths the bash sandbox may read (toolchains, an engine install), mounted read-only at the same place.
    #[serde(default)]
    pub read_only: Vec<PathBuf>,
    /// Globs of workspace paths whose changes stay in the bash sandbox (build output) instead of coming back.
    /// Default: git-ignored paths; for an Unreal project without git, Binaries/, Intermediate/, Saved/ and
    /// DerivedDataCache/ (also inside plugins).
    #[serde(default)]
    pub sandbox_only: Vec<String>,
    /// The owner's own MCP servers (for example an Unreal editor server), passed to the model only when the
    /// "my own MCP servers" setting is on, and only with the tools listed.
    #[serde(default)]
    pub mcp_servers: BTreeMap<String, ExternalServer>,
    /// Workspace paths models may never see: not read, listed, searched or visible in bash (protected paths may be
    /// read but never changed).
    #[serde(default)]
    pub hidden: Vec<PathBuf>,
    /// Files the built-in secret guard would hide that this workspace's models may use anyway (exact paths).
    #[serde(default)]
    pub secrets_allowed: Vec<PathBuf>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalServer {
    /// Streamable HTTP endpoint (loopback, or https).
    pub url: Option<String>,
    /// Or a stdio server: absolute program path and its arguments.
    pub command: Option<PathBuf>,
    #[serde(default)]
    pub args: Vec<String>,
    /// HTTP headers whose values are read from files at job start (tokens stay out of the policy and logs).
    #[serde(default)]
    pub headers_from_files: BTreeMap<String, PathBuf>,
    /// The only tools of this server the model may use.
    pub tools: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovedCommand {
    pub program: PathBuf,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub inputs: Vec<PathBuf>,
    pub timeout_ms: u64,
    pub approval: Approval,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Approval {
    Routine,
    Required,
}

impl ApprovedCommand {
    pub fn requires_approval(&self) -> bool {
        self.approval == Approval::Required
            || self
                .program
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    matches!(
                        name,
                        "sudo"
                            | "doas"
                            | "pkexec"
                            | "pacman"
                            | "apt"
                            | "apt-get"
                            | "dnf"
                            | "zypper"
                            | "rpm"
                            | "modprobe"
                            | "insmod"
                            | "rmmod"
                            | "dkms"
                            | "mkinitcpio"
                            | "dracut"
                            | "sysctl"
                    )
                })
    }
}

impl Profile {
    pub fn load(path: &Path) -> Result<(Self, String)> {
        let path = path
            .canonicalize()
            .context("could not resolve operator policy")?;
        let bytes = fs::read(&path).context("could not read operator policy")?;
        ensure!(
            bytes.len() <= 128 * 1024,
            "operator policy is larger than 128 KiB"
        );
        let mut policy: Self =
            toml::from_str(std::str::from_utf8(&bytes)?).context("invalid TOML policy")?;
        ensure!(policy.version == 1, "unsupported policy format version");
        ensure!(
            policy.workspace.is_absolute(),
            "workspace path must be absolute"
        );
        policy.workspace = policy
            .workspace
            .canonicalize()
            .context("could not resolve workspace")?;
        ensure!(
            !path.starts_with(&policy.workspace),
            "operator policy must be outside the governed workspace"
        );
        for (name, server) in &policy.mcp_servers {
            ensure!(
                !name.is_empty() && name.len() <= 40 && name != "asscode"
                    && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'),
                "MCP server names must be short lower-case words (and not \"asscode\")"
            );
            ensure!(server.url.is_some() != server.command.is_some(), "MCP server {name}: give either url or command");
            if let Some(url) = &server.url {
                let loopback = ["http://127.0.0.1:", "http://localhost:", "http://[::1]:"].iter().any(|prefix| url.starts_with(prefix));
                ensure!(loopback || url.starts_with("https://"), "MCP server {name}: url must be https:// or a loopback http:// address");
            }
            if let Some(command) = &server.command {
                ensure!(command.is_absolute(), "MCP server {name}: command must be an absolute path");
            }
            ensure!(server.command.is_some() || server.args.is_empty(), "MCP server {name}: args need a command");
            ensure!(!server.tools.is_empty() && server.tools.len() <= 64, "MCP server {name}: list the tools the model may use");
            for tool in &server.tools {
                ensure!(
                    !tool.is_empty() && tool.len() <= 64 && tool.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'),
                    "MCP server {name}: invalid tool name {tool:?}"
                );
            }
            for (header, file) in &server.headers_from_files {
                ensure!(server.url.is_some(), "MCP server {name}: headers only apply to url servers");
                ensure!(header.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'), "MCP server {name}: invalid header name");
                ensure!(file.is_absolute(), "MCP server {name}: header files must be absolute paths");
            }
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        for path in &policy.read_only {
            ensure!(path.is_absolute(), "read_only paths must be absolute");
            ensure!(
                path != Path::new("/") && Some(path) != home.as_ref() && !path.starts_with(&policy.workspace),
                "read_only must name specific folders (not /, your home folder or the workspace)"
            );
            for secret in [".ssh", ".gnupg", ".password-store", ".local/share/keyrings", ".config/asscode", ".claude", ".codex"] {
                if let Some(home) = &home {
                    ensure!(!home.join(secret).starts_with(path) && !path.starts_with(home.join(secret)), "read_only must not expose {secret}");
                }
            }
        }
        let mut digest = Sha256::new();
        digest.update(&bytes);
        digest.update([0]);
        digest.update(policy.workspace.as_os_str().as_encoded_bytes());
        Ok((policy, format!("{:x}", digest.finalize())))
    }

    pub fn command(&self, name: &str) -> Result<&ApprovedCommand> {
        let command = self
            .commands
            .get(name)
            .context("command is not registered in the operator policy")?;
        ensure!(
            command.args.len() <= 64
                && command
                    .args
                    .iter()
                    .all(|item| item.len() <= 8192 && !item.contains('\0')),
            "invalid registered command arguments"
        );
        for input in &command.inputs {
            ensure!(
                !self.protected.iter().any(|path| input.starts_with(path)),
                "command cannot read a protected input"
            );
        }
        Ok(command)
    }
}
