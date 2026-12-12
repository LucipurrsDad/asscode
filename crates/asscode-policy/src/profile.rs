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
