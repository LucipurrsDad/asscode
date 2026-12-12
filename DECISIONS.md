# Decisions

- **License:** GPL-3.0-or-later. The full GPL v3 text is in `LICENSE`.
- **Policy:** TOML for versioned operator-owned profiles. JSON receipts are the machine interface.
- **Sandbox:** Bubblewrap namespaces, read-only sealed snapshots, and a native-architecture seccomp filter. A separate harness tool mediates intentional workspace edits.
- **Evidence:** the trusted controller, not code under test, compares actual results against expected values and records test counts. Gameplay gates have distinct receipts bound to the same workspace and build.
- **Desktop:** GTK 4 with Rust bindings, as requested. The window requests `ext-background-effect-v1` on its GTK-owned Wayland surface. KDE Mineral Glass supplies the optical material, and AssCode supplies matching palettes, text contrast, and opacity controls. No shader code or compositor settings are changed by the app.
- **Packaging:** AUR plus a tarball first. Flatpak is deferred until its sandbox interaction has been validated.
- **Repository visibility:** private during initial development because public visibility was not specified.
- **Providers:** no API keys. Claude and OpenAI through the user's `claude` and `codex` CLIs and their plan logins (included usage), declared as optional dependencies and found at runtime, never bundled (the Claude CLI is proprietary). API-key logins are refused. Ollama through the operator guard when installed, otherwise its loopback HTTP API, with a small built-in HTTP/1.1 client (no extra dependency). Cloud jobs pass fail-closed admission from the Usage Meter's plan readings.
- **Supervisor lifecycle:** the desktop starts the supervisor when it opens and stops it when it closes, unless queued or running work remains.
- **No typed paths in the desktop:** handoff folders are found or chosen once in a folder dialog and remembered (`desktop-settings.json` in the store); files come from GTK `FileDialog`; checkpoints from a list.
- **Task pages:** Work queue = active (queued/starting/running); Review = needs the owner (waiting review, needs revision, blocked, paused, failed); History = approved/archived/cancelled. One queue, three views (owner choice, 2026-12-12).
- **Queue from a handoff:** a brief becomes a provider job linked to its ledger entry, prompted as a planning request until the sandboxed agent loop exists (owner choice "plan now, real work next", 2026-12-12).
- **Tool layer:** standard MCP over stdio only (no listener), official `rmcp` SDK. Tools are qualified per binary hash by a conformance suite and per CLI version by a built-in-tools probe before they reach production; every run re-checks for built-in tools (owner requirement, 2026-12-12).
- **Full bash (owner requirement, 2026-12-12):** the model may run any command line, inside the sandbox on a copy of the workspace; only file changes come back, through the same checks and checkpoints as write_file. No network inside. Files with more than one hard link are never read or copied.
- **Settings, all off by default (owner, 2026-12-12):** network for bash and the owner's own MCP servers are toggles; a command that needs network while it is off asks the owner. Network on still blocks listen(): connect out, never serve.
- **bash over an overlay, not a copy:** large projects (Unreal) cost nothing up front; build output stays in the job's overlay.
- **Chat (owner, 2026-12-12):** Chat page in the sidebar; tabs plus an Open chat list; real CLI sessions with AssCode tools. Each turn is its own process in its own process group (Stop ends exactly that turn).
- **.git is never writable by models:** hooks and config there run on the owner's machine outside the sandbox.
