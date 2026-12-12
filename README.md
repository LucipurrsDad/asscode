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

The desktop can queue bounded local jobs, start and stop the supervisor, review
task results and gameplay bundles, approve exact sandbox commands, and browse
imported handoffs and saved sessions. Its Appearance page applies material
palettes to the whole GTK interface and can request the real compositor
background effect. On KDE, the optical material follows the active **Mineral
Glass** setting. The native backdrop uses GTK 4.24 or newer and a compositor
that advertises the Wayland background-effect blur capability. The selected
solid palette works without it. Hosted provider execution and live chat are
not yet enabled.

Run the GTK operator-action test on a display with
`cargo test --locked -p asscode-app -- --ignored`. On headless Linux use
`xvfb-run -a` in front of that command.

## What runs today

- Run operator-registered commands in a Linux namespace with read-only snapshots of selected files, private bounded scratch, and socket syscalls denied. A command requiring approval consumes one decision bound to the exact policy revision and command. Sandbox commands do not mutate the host, even after approval.
- Run Python behavior cases. Each candidate returns a value from its own sandbox; the Rust controller independently compares it with the expected result and writes the pass/fail report. The candidate never mounts the report directory.
- Verify six distinct gates for gameplay features: implementation, compilation, production actor integration, activation, runtime verification, and regression. A successful build cannot close any other gate.
- Use the SQLite queue, local worker supervisor, and handoff/session checkpoint commands carried forward from AgentForge. Import does not create live claims or grant authority.

Run `target/debug/asscode --help` for the machine-facing entry points. See [policy](docs/policy.md), [architecture](docs/architecture.md), [provider setup](docs/providers.md), and [milestone evidence](PROGRESS.md).
