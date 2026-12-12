# AssCode

AssCode is a Linux coding-agent harness. Models propose actions; the harness controls execution, workspace writes, phase completion, and approvals. The first milestone is a native Rust policy, sandbox, and state layer. A pinned OpenCode adapter is used for compatibility and regression tests only. OpenCode inspired the workflow; this repository contains no translated or copied OpenCode source.

## Build and verify

```sh
cargo build --locked --workspace
mkdir -p /tmp/opencode
python3 tests/kernel_policy.py
python3 tests/gameplay_gates.py
python3 tests/policy_hooks.py
python3 tests/policy_hooks.py --complex
python3 tests/supervisor.py --portable
python3 tests/opencode_transfer.py
```

Native build requirements: Rust, system SQLite, Git, Python 3 and Bubblewrap with unprivileged user namespaces enabled. The compatibility tests also use OpenCode **2.5.0** and Python Pillow. On the owner's machine `tests/supervisor.py` also tests the installed handoff and intern guards in isolation. No test reaches an external model provider.

## Install the CLI

From this checkout, run `./scripts/install.sh` and then `asscode --version`.
The installer uses the locked Rust dependencies and defaults to `~/.local/bin`;
keep that directory on your `PATH`. Pass another install root as the first
argument to stage a separate installation. Use `ASSCODE_TEST_BINARY` with the
integration tests above to test a staged or installed executable.

## Install the GTK desktop

Run `./scripts/install-desktop.sh` and open **AssCode** from the desktop launcher
or run `asscode-desktop`. The desktop builds against GTK 4 and GDK Wayland.
An optional install root stages both the binary and the desktop entry.

**Pages.** *Work queue* lists active work only (queued, starting, running).
*Review* holds what needs you: answers waiting for approval, and blocked,
paused or failed tasks. *History* keeps approved, archived and cancelled tasks.
*Handoffs* browses a folder of brief files; **Queue this brief** (or **Open a
handoff…** in New job) turns a brief into a job linked to its handoff. For now
a job is one model answer: the brief becomes a planning request and the plan
lands in Review. Agents doing the brief themselves in the sandbox is the next
milestone.

The supervisor starts with the desktop. When you close the window it stops,
unless queued or running work is left; then it keeps working and the next
window reconnects to it. **New job** sends a prompt to Claude, OpenAI or Ollama
and streams the answer into the task view. Review task results and gameplay
bundles, approve exact sandbox commands, and browse handoffs and saved
sessions. Nothing asks for a typed path. The Handoffs page browses a real
folder (your `to-do tasks` folder by default, or one picked with **Choose
folder…**, remembered): its brief files and subfolders, **↑ Up** to go back.
A brief shows its ledger status, or "not registered" when it is not in a
handoff ledger; click it to read it. Checkpoints are picked from a list, and
policy, evidence and conversation exports come from the standard file chooser. Its Appearance page applies material
palettes to the whole GTK interface and can request the real compositor
background effect. On KDE, the optical material follows the active **Mineral
Glass** setting. The native backdrop uses GTK 4.24 or newer and a compositor
that advertises the Wayland background-effect blur capability. The selected
solid palette works without it.

## Model providers

AssCode does not use API keys. It drives the official CLIs with the plan login
you already have, so jobs count against your subscription's included usage:

| Provider | Needs | Signed in with |
| --- | --- | --- |
| Claude | `claude` (Claude Code) | `claude` → your Claude plan (claude.ai) |
| OpenAI | `codex` (OpenAI Codex CLI; Arch: `openai-codex`) | `codex login` → ChatGPT |
| Ollama | a running Ollama with a pulled model | (local) |

They are optional dependencies, not bundled: install the ones you want and
press **Refresh**. A CLI signed in with an API key is refused, because that
bills per token. The CLIs run with their own tools off, in an empty private
directory and a cleared environment; AssCode's policy stays in charge.
`asscode providers` shows what was found and whether a job would be admitted.
See [provider setup](docs/providers.md) for admission (quota checks) and
`~/.config/asscode/providers.toml`.

## Tools (MCP, stdio)

With **Let it use AssCode tools** ticked, the model works in the workspace of the policy you opened: read, find,
search, write and edit files (never protected paths), run any bash command line in a sandboxed copy of the
workspace (its file changes come back for review), and run the policy's registered commands; commands
marked approval-required wait for you on the Approvals page. Every file change is shown as a diff and can be undone.
The **Settings** page (everything off by default) lets bash use the network, and lets the model use your own MCP
servers from the policy, for example an Unreal editor's EngineWire; when a command needs network while it is off,
AssCode asks you. The CLIs' own tools stay off. Nothing is offered until it
has passed `asscode qualify` for this exact build and this exact CLI version; after updating `claude` or `codex`,
run `asscode qualify` again. Details: [docs/tools.md](docs/tools.md).

Run the GTK operator-action test on a display with
`cargo test --locked -p asscode-app -- --ignored`. On headless Linux use
`xvfb-run -a` in front of that command.

## What runs today

- Run operator-registered commands in a Linux namespace with read-only snapshots of selected files, private bounded scratch, and socket syscalls denied. A command requiring approval consumes one decision bound to the exact policy revision and command. Sandbox commands do not mutate the host, even after approval.
- Run Python behavior cases. Each candidate returns a value from its own sandbox; the Rust controller independently compares it with the expected result and writes the pass/fail report. The candidate never mounts the report directory.
- Verify six distinct gates for gameplay features: implementation, compilation, production actor integration, activation, runtime verification, and regression. A successful build cannot close any other gate.
- Use the SQLite queue, local worker supervisor, and handoff/session checkpoint commands carried forward from AgentForge. Import does not create live claims or grant authority.

Run `target/debug/asscode --help` for the machine-facing entry points. See [policy](docs/policy.md), [architecture](docs/architecture.md), [provider setup](docs/providers.md), and [milestone evidence](PROGRESS.md).
