//! Native policy primitives used by the OpenCode enforcement adapter.

pub mod gameplay;
pub mod profile;

use anyhow::{Context, Result, bail, ensure};
use image::{GenericImageView, ImageReader, Limits};
use rustix::fs::{self, AtFlags, FileType, Mode, OFlags};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Cursor, Read, Write},
    os::fd::OwnedFd,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const MAX_WRITE: u64 = 64 * 1024;
const MAX_ARTIFACT: u64 = 8 * 1024 * 1024;
const MAX_PIXELS: u64 = 4_000_000;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Deserialize)]
pub struct Plan {
    workspace: PathBuf,
    protected: Vec<PathBuf>,
    phases: Vec<Phase>,
}

#[derive(Deserialize)]
struct Phase {
    write: Vec<PathBuf>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WriteProposal {
    path: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EvidenceRule {
    GameplayGates(gameplay::Contract),
    TestReport {
        min_passed: u64,
    },
    PngCapture {
        min_width: u32,
        min_height: u32,
        min_detailed_tiles: u8,
        #[serde(default)]
        known_placeholder_hashes: Vec<String>,
    },
}

#[derive(Deserialize)]
struct TestReport {
    total: u64,
    passed: u64,
    failed: u64,
    skipped: u64,
    exit_status: u64,
}

pub fn replace(manifest: &Path, phase: usize, input: impl Read) -> Result<Value> {
    let input = read_bounded(input, MAX_WRITE * 6 + 4096)?;
    let proposal: WriteProposal =
        serde_json::from_slice(&input).context("invalid write proposal")?;
    ensure!(
        !proposal.text.is_empty() && proposal.text.len() as u64 <= MAX_WRITE,
        "invalid write payload"
    );
    let plan: Plan =
        serde_json::from_reader(File::open(manifest)?).context("invalid operator manifest")?;
    let path = Path::new(&proposal.path);
    let directories = path.parent().context("invalid workspace path")?;
    ensure!(
        !path.as_os_str().is_empty()
            && path
                .components()
                .all(|component| matches!(component, Component::Normal(name)
                if name != ".git" && name != ".opencode"))
            && path.components().collect::<PathBuf>() == path
            && !proposal.path.contains("//")
            && !proposal.path.ends_with('/')
            && !proposal.path.split('/').any(|segment| segment == "."),
        "path is outside the governed workspace"
    );
    let phase = plan.phases.get(phase).context("unknown policy phase")?;
    ensure!(
        phase.write.iter().any(|allowed| allowed == path)
            && !plan
                .protected
                .iter()
                .any(|protected| path.starts_with(protected)),
        "path is protected or outside the phase allowlist"
    );

    // Directory descriptors pin every ancestor, and opening with NOFOLLOW
    // rejects symlink aliases even when the manifest permits their names.
    let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut parent = fs::open(&plan.workspace, dir_flags, Mode::empty())
        .context("cannot open approved workspace root")?;
    for component in directories {
        parent = fs::openat(&parent, component, dir_flags, Mode::empty())
            .context("workspace directory is missing or is a symlink")?;
    }
    let filename = path.file_name().context("invalid workspace file name")?;
    let permissions = match fs::statat(&parent, filename, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(info) => {
            ensure!(
                FileType::from_raw_mode(info.st_mode) != FileType::Symlink,
                "symlink paths are not permitted"
            );
            ensure!(
                FileType::from_raw_mode(info.st_mode) == FileType::RegularFile
                    && info.st_nlink == 1,
                "only regular workspace files without hard links are permitted"
            );
            Mode::from_raw_mode(info.st_mode & 0o777)
        }
        Err(rustix::io::Errno::NOENT) => Mode::from_raw_mode(0o644),
        Err(error) => return Err(error).context("cannot inspect write target"),
    };
    write_atomically(parent, filename, permissions, proposal.text.as_bytes())?;
    Ok(json!({"path": proposal.path, "bytes_written": proposal.text.len()}))
}

fn write_atomically(
    parent: OwnedFd,
    filename: &std::ffi::OsStr,
    mode: Mode,
    contents: &[u8],
) -> Result<()> {
    let (temporary, fd) = (0..32)
        .find_map(|_| {
            let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let name = format!(".asscode-{}-{sequence}.tmp", std::process::id());
            match fs::openat(
                &parent,
                name.as_str(),
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            ) {
                Ok(fd) => Some(Ok((name, fd))),
                Err(rustix::io::Errno::EXIST) => None,
                Err(error) => Some(Err(error)),
            }
        })
        .context("cannot allocate a unique temporary file")??;
    let result = (|| -> Result<()> {
        let mut file = File::from(fd);
        file.write_all(contents)?;
        fs::fchmod(&file, mode)?;
        file.sync_all()?;
        fs::renameat(&parent, temporary.as_str(), &parent, filename)?;
        fs::fsync(&parent)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::unlinkat(&parent, temporary.as_str(), AtFlags::empty());
    }
    result
}

fn read_bounded(input: impl Read, max: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    input.take(max + 1).read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= max && !data.is_empty(),
        "input is empty or exceeds the byte limit"
    );
    Ok(data)
}

pub fn verify(rule: EvidenceRule, input: impl Read, evidence_root: Option<&Path>) -> Result<Value> {
    let data = read_bounded(input, MAX_ARTIFACT)?;
    match rule {
        EvidenceRule::GameplayGates(contract) => gameplay::verify(
            &contract,
            &data,
            evidence_root.context("gameplay evidence requires a trusted artifact bundle")?,
        ),
        EvidenceRule::TestReport { min_passed } => {
            ensure!(
                min_passed > 0,
                "test report requires a positive minimum passing count"
            );
            let report: TestReport = serde_json::from_slice(&data)
                .context("test report is not a structured runner result")?;
            ensure!(
                report.failed == 0
                    && report.exit_status == 0
                    && report.passed >= min_passed
                    && report.passed.checked_add(report.skipped) == Some(report.total),
                "test result does not meet the required passing count with zero failures"
            );
            Ok(
                json!({"total": report.total, "passed": report.passed, "failed": report.failed, "skipped": report.skipped}),
            )
        }
        EvidenceRule::PngCapture {
            min_width,
            min_height,
            min_detailed_tiles,
            known_placeholder_hashes,
        } => {
            use sha2::{Digest, Sha256};
            let digest = format!("{:x}", Sha256::digest(&data));
            ensure!(
                min_width >= 16 && min_height >= 16 && (1..=16).contains(&min_detailed_tiles),
                "invalid PNG evidence requirements"
            );
            ensure!(
                !known_placeholder_hashes.contains(&digest),
                "image matches a known placeholder"
            );
            png(&data, min_width, min_height, min_detailed_tiles)
        }
    }
}

fn png(data: &[u8], min_width: u32, min_height: u32, required_tiles: u8) -> Result<Value> {
    let reader = || ImageReader::with_format(Cursor::new(data), image::ImageFormat::Png);
    let (width, height) = reader()
        .into_dimensions()
        .context("image is not a readable PNG")?;
    ensure!(
        width >= min_width
            && height >= min_height
            && u64::from(width) * u64::from(height) <= MAX_PIXELS,
        "image dimensions are outside the required range"
    );
    let mut source = reader();
    let mut limits = Limits::default();
    limits.max_alloc = Some(32 * 1024 * 1024);
    source.limits(limits);
    let image = source
        .decode()
        .context("PNG pixel data failed to decode")?
        .thumbnail(128, 128);
    let (tile_width, tile_height) = (image.width() / 4, image.height() / 4);
    if tile_width == 0 || tile_height == 0 {
        bail!("image aspect ratio leaves no measurable detail");
    }
    let mut detailed = 0;
    for row in 0..4 {
        for column in 0..4 {
            let tile = image.view(
                column * tile_width,
                row * tile_height,
                tile_width,
                tile_height,
            );
            let mut channels = [[0u32; 8]; 3];
            for (_, _, pixel) in tile.pixels() {
                let alpha = u16::from(pixel[3]);
                for (bins, value) in channels.iter_mut().zip(pixel.0) {
                    let bucket = u16::from(value) * alpha / 255 / 32;
                    bins[usize::from(bucket)] += 1;
                }
            }
            if channels.iter().any(|bins| {
                bins.iter()
                    .filter(|&&count| count * 25 >= tile_width * tile_height)
                    .count()
                    >= 3
            }) {
                detailed += 1;
            }
        }
    }
    ensure!(
        detailed >= required_tiles,
        "image is blank or lacks required detail across the frame"
    );
    Ok(json!({"width": width, "height": height, "detailed_tiles": detailed}))
}
pub mod secrets;
