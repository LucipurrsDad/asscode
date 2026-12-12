//! Gameplay verification is six independent receipts for one workspace revision.

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::File,
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::{Component, Path},
};

#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Contract {
    pub feature: String,
    pub workspace_revision: String,
    pub production_map: String,
    pub actors: Vec<String>,
    pub runtime_checks: Vec<String>,
    pub regression_checks: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    feature: String,
    workspace_revision: String,
    implementation: Implementation,
    compilation: Compilation,
    integration: Integration,
    activation: Activation,
    runtime: Observation,
    regression: Observation,
}

#[derive(Deserialize)]
struct Artifact {
    reference: String,
    sha256: String,
}

#[derive(Deserialize)]
struct Implementation {
    id: String,
    code: Vec<Artifact>,
    assets: Vec<Artifact>,
}

#[derive(Deserialize)]
struct Compilation {
    id: String,
    build_id: String,
    exit_status: i32,
    log: Artifact,
}

#[derive(Deserialize)]
struct Integration {
    id: String,
    build_id: String,
    production_map: String,
    references: Vec<ActorReference>,
}

#[derive(Deserialize)]
struct ActorReference {
    actor: String,
    implementation: String,
}

#[derive(Deserialize)]
struct LiveRun {
    build_id: String,
    production_map: String,
    run_id: String,
    mode: String,
}

#[derive(Deserialize)]
struct Activation {
    id: String,
    run: LiveRun,
    observed_enabled: bool,
    observation: Artifact,
}

#[derive(Deserialize)]
struct Observation {
    id: String,
    run: LiveRun,
    checks: Vec<Check>,
}

#[derive(Deserialize)]
struct Check {
    name: String,
    passed: bool,
    evidence: Artifact,
}

pub fn verify(contract: &Contract, bytes: &[u8], directory: &Path) -> Result<Value> {
    let report: Report =
        serde_json::from_slice(bytes).context("gameplay evidence must contain all six receipts")?;
    ensure!(
        present(&contract.feature)
            && report.feature == contract.feature
            && report.workspace_revision == contract.workspace_revision
            && hash(&report.workspace_revision)
            && present(&contract.production_map),
        "gameplay evidence does not match the feature or workspace revision"
    );
    let gates = [
        &report.implementation.id,
        &report.compilation.id,
        &report.integration.id,
        &report.activation.id,
        &report.runtime.id,
        &report.regression.id,
    ];
    ensure!(
        gates.iter().all(|id| present(id)) && gates.into_iter().collect::<HashSet<_>>().len() == 6,
        "gameplay requires six separate receipt IDs"
    );

    let implementation = &report.implementation;
    ensure!(
        !implementation.code.is_empty()
            && !implementation.assets.is_empty()
            && implementation
                .code
                .iter()
                .chain(&implementation.assets)
                .all(Artifact::valid),
        "implementation requires code and asset evidence"
    );
    let compilation = &report.compilation;
    ensure!(
        compilation.exit_status == 0 && present(&compilation.build_id) && compilation.log.valid(),
        "compilation requires a successful build with a log"
    );
    let integration = &report.integration;
    ensure!(
        integration.build_id == compilation.build_id
            && integration.production_map == contract.production_map,
        "integration is not from the verified build and production map"
    );
    ensure!(
        !contract.actors.is_empty() && contract.actors.iter().all(|name| present(name)),
        "integration requires named production actors"
    );
    for actor in &contract.actors {
        ensure!(
            integration
                .references
                .iter()
                .any(|link| link.actor == *actor
                    && implementation
                        .code
                        .iter()
                        .chain(&implementation.assets)
                        .any(|item| item.reference == link.implementation)),
            "production actor `{actor}` has no reference to the implementation"
        );
    }
    let activation = &report.activation;
    ensure!(
        activation.run.matches(contract, compilation)
            && activation.observed_enabled
            && activation.observation.valid(),
        "activation must be observed in the production gameplay run"
    );
    ensure!(
        activation.run.run_id == report.runtime.run.run_id,
        "runtime verification must use the run where activation was observed"
    );
    report.runtime.verify(
        contract,
        compilation,
        &contract.runtime_checks,
        "runtime verification",
    )?;
    report.regression.verify(
        contract,
        compilation,
        &contract.regression_checks,
        "regression",
    )?;
    for artifact in implementation
        .code
        .iter()
        .chain(&implementation.assets)
        .chain([&compilation.log, &activation.observation])
        .chain(
            report
                .runtime
                .checks
                .iter()
                .chain(&report.regression.checks)
                .map(|check| &check.evidence),
        )
    {
        artifact.verify_file(directory)?;
    }
    Ok(
        json!({"feature": report.feature, "workspace_revision": report.workspace_revision,
        "production_map": contract.production_map, "build_id": compilation.build_id,
        "implementation": report.implementation.id, "compilation": report.compilation.id,
        "integration": report.integration.id, "activation": report.activation.id,
        "runtime": report.runtime.id, "regression": report.regression.id,
        "runtime_passed": report.runtime.checks.len(), "regression_passed": report.regression.checks.len()}),
    )
}

impl LiveRun {
    fn matches(&self, contract: &Contract, build: &Compilation) -> bool {
        self.build_id == build.build_id
            && self.production_map == contract.production_map
            && self.mode == "production_gameplay"
            && present(&self.run_id)
    }
}

impl Observation {
    fn verify(
        &self,
        contract: &Contract,
        build: &Compilation,
        names: &[String],
        label: &str,
    ) -> Result<()> {
        ensure!(
            self.run.matches(contract, build),
            "{label} requires production gameplay on the verified build"
        );
        let required: HashSet<_> = names.iter().collect();
        let observed: HashSet<_> = self.checks.iter().map(|check| &check.name).collect();
        ensure!(
            !required.is_empty()
                && required.len() == names.len()
                && observed.len() == self.checks.len()
                && required.is_subset(&observed)
                && self
                    .checks
                    .iter()
                    .all(|check| present(&check.name) && check.passed && check.evidence.valid()),
            "{label} contains a failed, missing, duplicate, or unverified check"
        );
        Ok(())
    }
}

impl Artifact {
    fn valid(&self) -> bool {
        present(&self.reference) && hash(&self.sha256)
    }

    fn verify_file(&self, bundle: &Path) -> Result<()> {
        use rustix::fs::{self, Mode, OFlags};
        const MAX_FILE: u64 = 256 * 1024 * 1024;
        let path = Path::new(&self.reference);
        ensure!(
            path.components()
                .all(|part| matches!(part, Component::Normal(_))),
            "gameplay evidence reference is outside the trusted bundle"
        );
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut parent = fs::open(bundle, flags, Mode::empty())?;
        for part in path.parent().context("missing evidence parent")? {
            parent = fs::openat(&parent, part, flags, Mode::empty())?;
        }
        let descriptor = fs::openat(
            &parent,
            path.file_name().context("missing evidence name")?,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .with_context(|| format!("gameplay evidence file is unavailable: {}", self.reference))?;
        let file = File::from(descriptor);
        let metadata = file.metadata()?;
        ensure!(
            metadata.is_file() && metadata.nlink() == 1 && (1..=MAX_FILE).contains(&metadata.len()),
            "gameplay evidence must be a non-empty regular file within the size limit"
        );
        let mut digest = Sha256::new();
        let size = std::io::copy(&mut file.take(MAX_FILE + 1), &mut DigestWriter(&mut digest))?;
        ensure!(
            (1..=MAX_FILE).contains(&size) && format!("{:x}", digest.finalize()) == self.sha256,
            "gameplay evidence digest does not match: {}",
            self.reference
        );
        Ok(())
    }
}

struct DigestWriter<'a>(&'a mut Sha256);

impl Write for DigestWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn present(value: &str) -> bool {
    !value.trim().is_empty() && !value.chars().any(char::is_control)
}

fn hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}
