//! Model providers for AssCode: Claude (through the user's `claude` CLI and its Claude plan login), OpenAI (through
//! the user's `codex` CLI and its ChatGPT plan login) and Ollama (local; through the operator's guard when one is
//! installed, otherwise its HTTP API on loopback).
//!
//! No API keys and no per-token billing: a CLI signed in with an API key is refused, and every cloud job passes a
//! fail-closed admission check first. The CLIs run with their own tools switched off, in an empty private directory,
//! with a cleared environment, so they act as model transports and AssCode's policy stays in charge of the machine.

pub mod admission;
pub mod config;
mod http;
mod process;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::Duration,
};

pub use config::Config;

/// Standing instructions for every job. The model gets no tools here, and must not pretend otherwise: a model
/// that is not told this writes imitation tool calls and then invents what they "found".
pub const JOB_RULES: &str = "You are answering through AssCode with NO tools: you cannot read files, list folders, run \
commands or browse. Do not write tool calls or describe results of commands you did not run, and do not state facts \
about any repository, file or system that are not in the text you were given; mark anything you would need to check \
as \"to verify\". Start your answer with a section headed \"Summary\" of at most five short bullet points: what you \
concluded, what the reader must decide, and the most important risk. Then give the full answer.";

const PRETEND_MARKERS: [&str; 5] = ["<invoke", "<function_calls>", "<parameter name=", "<tool_use>", "\"tool_use\""];

/// Signs that an answer imitates tool use (and its "findings" are therefore made up).
pub fn pretend_tool_calls(answer: &str) -> bool {
    pretend_count(answer) > 0
}

fn pretend_count(answer: &str) -> usize {
    PRETEND_MARKERS.iter().map(|marker| answer.matches(marker).count()).sum()
}

/// A model that keeps imitating tool calls is talking to itself and will not produce an answer: stop it early.
const PRETEND_LIMIT: usize = 3;

fn runaway(answer: &str) -> Option<Stop> {
    (pretend_count(answer) >= PRETEND_LIMIT).then(|| {
        Stop::Failed(anyhow::anyhow!(
            "stopped: the model kept writing imitation tool calls instead of answering (it has no tools in this job, \
and anything it says it \"found\" is made up). Try a larger model, or rephrase the job so it does not ask the model to \
look at files"
        ))
    })
}

/// Largest answer or live transcript a job may write (the supervisor rejects larger results).
pub const MAX_OUTPUT: usize = 900 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Claude,
    #[serde(rename = "openai")]
    OpenAi,
    Ollama,
}

impl Provider {
    pub const ALL: [Provider; 3] = [Provider::Claude, Provider::OpenAi, Provider::Ollama];

    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::OpenAi => "openai",
            Self::Ollama => "ollama",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::OpenAi => "OpenAI",
            Self::Ollama => "Ollama (local)",
        }
    }

    pub fn parse(id: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|provider| provider.id() == id)
            .with_context(|| format!("unknown provider {id:?}"))
    }
}

/// What the desktop shows for one provider.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Status {
    pub provider: String,
    pub label: String,
    pub available: bool,
    /// How AssCode reaches it, e.g. "Claude plan (claude.ai login) via claude 2.1.337".
    pub account: String,
    /// Why it is unavailable, or a caveat.
    pub note: String,
    /// Model choices. "default" lets the CLI use its own configured model.
    pub models: Vec<String>,
}

pub fn detect(config: &Config) -> Vec<Status> {
    Provider::ALL
        .into_iter()
        .map(|provider| {
            let mut status = Status {
                provider: provider.id().into(),
                label: provider.label().into(),
                ..Status::default()
            };
            if let Err(error) = probe(provider, config, &mut status) {
                status.available = false;
                status.note = format!("{error:#}");
            }
            status
        })
        .collect()
}

fn probe(provider: Provider, config: &Config, status: &mut Status) -> Result<()> {
    match provider {
        Provider::Claude => {
            let exe = process::find("claude").context(
                "the claude CLI (Claude Code) is not installed; install it and run `claude` once to sign in",
            )?;
            let auth = claude_auth(&exe)?;
            status.account = format!("{} via {}", auth, exe.display());
            status.models = ["default", "opus", "sonnet", "haiku"].map(String::from).into();
            status.available = true;
        }
        Provider::OpenAi => {
            let exe = process::find("codex")
                .context("the codex CLI is not installed; install it and run `codex login` with ChatGPT")?;
            let auth = codex_auth(&exe)?;
            status.account = format!("{} via {}", auth, exe.display());
            status.models = vec!["default".into()];
            status.available = true;
        }
        Provider::Ollama => {
            let models = http::ollama_models(&config.ollama_url)
                .with_context(|| format!("Ollama is not reachable at {}", config.ollama_url))?;
            ensure!(!models.is_empty(), "Ollama has no models installed (`ollama pull <model>`)");
            status.models = models;
            status.account = match config::ollama_guard(config) {
                Some(guard) => format!("{} through the guard {}", config.ollama_url, guard.display()),
                None => config.ollama_url.clone(),
            };
            status.available = true;
        }
    }
    Ok(())
}

/// The Claude CLI must be signed in with a Claude plan (claude.ai). An API key login bills per token.
fn claude_auth(exe: &Path) -> Result<String> {
    let output = process::run_captured(exe, &["auth", "status"], Duration::from_secs(15))?;
    let status: Value = serde_json::from_str(output.trim()).context("unexpected `claude auth status` output")?;
    ensure!(status["loggedIn"] == true, "the claude CLI is not signed in; run `claude` and sign in with your Claude plan");
    match status["authMethod"].as_str() {
        Some("claude.ai") => Ok("Claude plan (claude.ai login)".into()),
        Some(other) => bail!(
            "the claude CLI is signed in with {other:?}, which bills per token; AssCode only uses a Claude plan login (run `claude auth login`)"
        ),
        None => bail!("`claude auth status` did not report how it is signed in"),
    }
}

fn codex_auth(exe: &Path) -> Result<String> {
    let output = process::run_captured(exe, &["login", "status"], Duration::from_secs(15))?;
    let text = output.trim();
    if text.contains("ChatGPT") {
        Ok("ChatGPT plan login".into())
    } else if text.to_ascii_lowercase().contains("api key") {
        bail!("the codex CLI is signed in with an API key, which bills per token; run `codex login` with ChatGPT")
    } else {
        bail!("the codex CLI is not signed in; run `codex login` with ChatGPT ({text})")
    }
}

/// One provider job as stored in a queue step.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Job {
    pub provider: Provider,
    /// None or "default": the CLI's or server's own default model.
    pub model: Option<String>,
    pub prompt: String,
}

/// Why a job did not produce an answer.
#[derive(Debug)]
pub enum Stop {
    /// Admission refused or the provider is unusable right now: the task is blocked, not failed.
    Blocked(String),
    Failed(anyhow::Error),
}

impl<E: Into<anyhow::Error>> From<E> for Stop {
    fn from(error: E) -> Self {
        Stop::Failed(error.into())
    }
}

/// Run a job in `dir` (a fresh private attempt directory). Text appears in `dir/stream.txt` as it arrives; the
/// answer is written to `dir/result.json` as `{"answer", "provider", "model"}`.
pub fn run(job: &Job, dir: &Path) -> std::result::Result<String, Stop> {
    let config = Config::load().map_err(Stop::Failed)?;
    let model = job.model.as_deref().filter(|model| !model.is_empty() && *model != "default");
    if let Err(reason) = admission::admit(&config, job.provider, model) {
        return Err(Stop::Blocked(format!("{reason:#}")));
    }
    let mut stream = Stream::create(&dir.join("stream.txt"))?;
    let workdir = dir.join("workdir");
    fs::create_dir(&workdir)?;
    let framed = format!("{JOB_RULES}\n\n---\n\n{}", job.prompt);
    let answer = match job.provider {
        Provider::Claude => claude(&job.prompt, model, &workdir, &mut stream)?,
        Provider::OpenAi => codex(&framed, model, &workdir, &mut stream)?,
        Provider::Ollama => {
            let model = model.ok_or_else(|| Stop::Blocked("choose an Ollama model".into()))?;
            match config::ollama_guard(&config) {
                Some(guard) => ollama_guarded(&guard, &framed, model, dir, &mut stream)?,
                None => {
                    let mut seen = String::new();
                    let mut stopped = false;
                    let result = http::ollama_chat(&config.ollama_url, model, &framed, &mut |text| {
                        stream.push(text)?;
                        seen.push_str(text);
                        if runaway(&seen).is_some() {
                            stopped = true;
                            anyhow::bail!("runaway");
                        }
                        Ok(())
                    });
                    match result {
                        Err(_) if stopped => return Err(runaway(&seen).expect("runaway")),
                        other => other?,
                    }
                }
            }
        }
    };
    if answer.trim().is_empty() {
        return Err(Stop::Failed(anyhow::anyhow!("the provider returned an empty answer")));
    }
    let answer: String = answer.chars().take(MAX_OUTPUT / 4).collect();
    let result = json!({"answer": answer, "provider": job.provider.id(), "model": model.unwrap_or("default"),
                        "pretend_tool_calls": pretend_tool_calls(&answer)});
    write_private(&dir.join("result.json"), &serde_json::to_vec(&result)?)?;
    Ok(answer)
}

struct Stream {
    file: File,
    written: usize,
}

impl Stream {
    fn create(path: &Path) -> Result<Self> {
        let file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
        Ok(Self { file, written: 0 })
    }

    fn push(&mut self, text: &str) -> Result<()> {
        if self.written >= MAX_OUTPUT {
            return Ok(());
        }
        let text = &text[..floor_char_boundary(text, MAX_OUTPUT - self.written)];
        self.file.write_all(text.as_bytes())?;
        self.file.flush()?;
        self.written += text.len();
        Ok(())
    }
}

fn floor_char_boundary(text: &str, limit: usize) -> usize {
    let mut index = limit.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

/// Claude through the user's claude CLI: no built-in tools, no MCP servers, no user/project settings, no saved
/// session. The stream's rate-limit events say whether a request draws on overage; the job stops if one does.
fn claude(prompt: &str, model: Option<&str>, workdir: &Path, stream: &mut Stream) -> std::result::Result<String, Stop> {
    let exe = process::find("claude").ok_or_else(|| Stop::Blocked("the claude CLI is not installed".into()))?;
    claude_auth(&exe).map_err(|error| Stop::Blocked(format!("{error:#}")))?;
    let mut args = vec![
        "-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--tools", "",
        "--strict-mcp-config", "--setting-sources", "", "--no-session-persistence",
        "--append-system-prompt", JOB_RULES,
    ];
    if let Some(model) = model {
        args.extend(["--model", model]);
    }
    let mut child = process::spawn_streaming(&exe, &args, workdir, prompt)?;
    let reader = BufReader::new(child.stdout.take().context("no claude output")?);
    let mut answer = String::new();
    let mut result = None;
    for line in reader.lines() {
        let line = line?;
        let Ok(event) = serde_json::from_str::<Value>(&line) else { continue };
        match event["type"].as_str() {
            Some("stream_event") => {
                let delta = &event["event"]["delta"];
                if delta["type"] == "text_delta"
                    && let Some(text) = delta["text"].as_str()
                {
                    answer.push_str(text);
                    stream.push(text)?;
                    if let Some(stop) = runaway(&answer) {
                        process::stop(&mut child);
                        return Err(stop);
                    }
                }
            }
            Some("rate_limit_event") => {
                let info = &event["rate_limit_info"];
                if info["isUsingOverage"] == true {
                    process::stop(&mut child);
                    return Err(Stop::Blocked(
                        "Claude reported that this request would use overage (extra usage), so AssCode stopped it".into(),
                    ));
                }
                if info["status"].as_str().is_some_and(|status| status != "allowed" && status != "allowed_warning") {
                    process::stop(&mut child);
                    return Err(Stop::Blocked(format!("Claude plan limit reached ({})", info["rateLimitType"])));
                }
            }
            Some("result") => {
                if event["is_error"] == true {
                    process::stop(&mut child);
                    return Err(Stop::Failed(anyhow::anyhow!(
                        "Claude reported an error: {}",
                        event["result"].as_str().unwrap_or("unknown")
                    )));
                }
                result = event["result"].as_str().map(String::from);
            }
            _ => {}
        }
    }
    process::finish(child, "claude")?;
    Ok(result.unwrap_or(answer))
}

/// OpenAI through the user's codex CLI with its ChatGPT login: read-only sandbox, no saved session, run in an
/// empty directory. Codex reports finished items, not token deltas; each one appears as it completes.
fn codex(prompt: &str, model: Option<&str>, workdir: &Path, stream: &mut Stream) -> std::result::Result<String, Stop> {
    let exe = process::find("codex").ok_or_else(|| Stop::Blocked("the codex CLI is not installed".into()))?;
    codex_auth(&exe).map_err(|error| Stop::Blocked(format!("{error:#}")))?;
    let mut args = vec!["exec", "--json", "--ephemeral", "--skip-git-repo-check", "--sandbox", "read-only"];
    if let Some(model) = model {
        args.extend(["--model", model]);
    }
    args.push("-");
    let mut child = process::spawn_streaming(&exe, &args, workdir, prompt)?;
    let reader = BufReader::new(child.stdout.take().context("no codex output")?);
    let mut answer = String::new();
    for line in reader.lines() {
        let line = line?;
        let Ok(event) = serde_json::from_str::<Value>(&line) else { continue };
        match event["type"].as_str() {
            Some("item.completed") if event["item"]["type"] == "agent_message" => {
                if let Some(text) = event["item"]["text"].as_str() {
                    if !answer.is_empty() {
                        answer.push_str("\n\n");
                        stream.push("\n\n")?;
                    }
                    answer.push_str(text);
                    stream.push(text)?;
                    if let Some(stop) = runaway(&answer) {
                        process::stop(&mut child);
                        return Err(stop);
                    }
                }
            }
            Some("turn.failed") | Some("error") => {
                process::stop(&mut child);
                let message = event["error"]["message"].as_str().or(event["message"].as_str()).unwrap_or("unknown");
                if message.to_ascii_lowercase().contains("limit") {
                    return Err(Stop::Blocked(format!("ChatGPT plan limit: {message}")));
                }
                return Err(Stop::Failed(anyhow::anyhow!("Codex reported an error: {message}")));
            }
            _ => {}
        }
    }
    process::finish(child, "codex")?;
    Ok(answer)
}

/// Ollama through the operator's guard (one resident model, GPU admission, unload afterwards). The guard answers
/// with a schema-checked JSON object; it does not stream.
fn ollama_guarded(guard: &Path, prompt: &str, model: &str, dir: &Path, stream: &mut Stream) -> std::result::Result<String, Stop> {
    let prompt_file = dir.join("prompt.txt");
    let schema_file = dir.join("schema.json");
    let out = dir.join("guard-result.json");
    write_private(&prompt_file, prompt.as_bytes())?;
    let schema = json!({"type":"object","properties":{"answer":{"type":"string"}},"required":["answer"],"additionalProperties":false});
    write_private(&schema_file, &serde_json::to_vec(&schema)?)?;
    stream.push("Waiting for the local model guard…\n")?;
    let code = process::run_guard(guard, model, &prompt_file, &schema_file, &out)?;
    match code {
        0 => {}
        3 => return Err(Stop::Blocked("the local model guard is busy or the GPU is in use; retry later".into())),
        code => return Err(Stop::Failed(anyhow::anyhow!("the local model guard exited with status {code}"))),
    }
    let value: Value = serde_json::from_slice(&fs::read(&out)?).context("the guard returned invalid JSON")?;
    let answer = value["answer"].as_str().context("the guard's answer has no text")?.to_owned();
    stream.push(&answer)?;
    Ok(answer)
}

/// Path of the live transcript and the task it belongs to, for the desktop.
pub fn live_text(dir: &Path) -> Option<String> {
    let mut text = String::new();
    use std::io::Read;
    File::open(dir.join("stream.txt")).ok()?.take(MAX_OUTPUT as u64).read_to_string(&mut text).ok()?;
    Some(text)
}

pub fn attempt_dirs(attempts: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<_> = fs::read_dir(attempts)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort_by_key(|path| path.file_name().and_then(|name| name.to_str()?.parse::<u64>().ok()).unwrap_or(0));
    dirs
}
