# Providers

AssCode reaches models through three providers. None uses an API key; no request is billed per token.

| Provider | Transport | Account check | Streaming |
| --- | --- | --- | --- |
| Claude | `claude -p --output-format stream-json --include-partial-messages`, `--tools ""`, `--strict-mcp-config`, `--setting-sources ""`, `--no-session-persistence` | `claude auth status`: `authMethod` must be `claude.ai` (plan login) | token deltas |
| OpenAI | `codex exec --json --ephemeral --skip-git-repo-check --sandbox read-only -` | `codex login status`: must be the ChatGPT login | finished messages |
| Ollama | the operator's local-model guard when installed (`~/.config/agent-rules/bin/intern`), otherwise `POST /api/chat` on the configured loopback address | `GET /api/tags` lists the installed models | guard: final answer; direct: token deltas |

The CLIs are optional dependencies, found on `PATH` or in `~/.local/bin`. They run with a cleared environment
(only `HOME`, `XDG_*`, `LANG` and `PATH` pass through, so an `ANTHROPIC_API_KEY` or `OPENAI_API_KEY` in the
user's shell is never inherited), in an empty private working directory, with a parent-death signal.

## Honest answers

Jobs have no tools (the CLIs' own tools are off so AssCode's policy stays in charge). Every job gets standing rules
(`JOB_RULES`, passed to Claude with `--append-system-prompt`, prepended for Codex and Ollama): no tools, no imitation
tool calls, no facts about files or systems that are not in the given text ("to verify" instead), and a short
**Summary** first. A model that still writes imitation tool calls is stopped after three; an answer containing any is
flagged in the task view, because its "findings" are invented. Found 2026-12-12: an untold Claude invented a whole
repository layout behind fake Bash calls, and haiku looped on fake calls until stopped.

## Jobs

A provider job is a queue step (`{"kind":"provider","provider":"claude|openai|ollama","model":null|"…","prompt":"/abs/file","timeout_secs":900}`).
The supervisor runs it in its own process (`<exe> _provider ATTEMPT STEP`). The live text goes to
`attempts/<n>/stream.txt`, which the desktop shows while the job runs; the answer goes to `result.json`. Exit 3 marks
the task blocked (admission refused, provider unusable), 4 failed; the reason is in `reason.txt`. Ollama steps are local
model work and run one at a time, like guarded intern steps.

## Admission (included usage only)

Before every Claude or OpenAI job the plan's limits are checked, fail closed, from the Usage Meter's readings
(`$XDG_RUNTIME_DIR/usage-meter/state.json`) when available:

- the reading is at most 15 minutes old and not stale;
- Claude: usage credits / extra usage are off; every window (5 h, week) has at least `min_remaining_percent` left;
  a model with a limit of its own (for example Claude Fable's weekly limit) must have room in that window too;
- OpenAI: the ChatGPT plan limit is not reached and every window has room.

While a Claude job runs, the CLI's own rate-limit events are watched: a request reported as using overage, or a limit
reached, stops the job (blocked).

`~/.config/asscode/providers.toml`:

```toml
admission = "auto"            # "usage-meter": require the readings (fail closed); "none": no quota check
min_remaining_percent = 5
ollama_url = "http://127.0.0.1:11434"
ollama_guard = "auto"         # "off": talk to Ollama directly even when the guard is installed
```

The owner's machine uses `admission = "usage-meter"`.

## Verified (2026-12-11)

Through the real supervisor in a scratch store: Claude haiku (plan login) answered `pong`; OpenAI via codex (ChatGPT
login) answered `pong`; a Claude Fable request was refused before sending (its weekly window at 0%); the Ollama job was
blocked by the guard because Unreal held the GPU, as intended. The direct Ollama stream is tested against a loopback
fixture (no model). Packaging (AUR `optdepends`) is not written yet.
