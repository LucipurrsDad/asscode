# Milestone progress

## 2026-12-16 — a shared folder is shared whole (owner rule)

- Found on the owner's machine: bash hid 34 Unreal Engine files, `UnrealEditor` included, because the `perf` profiler keeps a second hard link to every binary it has profiled in `~/.debug`. A job that had to start the editor reported "blocked" five times; the files were in a folder the owner shares. The hard-link rule was an agent's addition (2026-12-12, after its own suite showed a hard link to a protected file being read); it had already stopped bash once on bun's package store and was patched with an exception then.
- Removed everywhere: the bash mask for hard-linked files and its report line, the link-count refusals in read_file, view_image, search_files, write_file, edit_file, patch_files, delete, undo, rule-change approval, registered-command inputs, gameplay evidence and the policy adapter (`asscode policy write`, `prototype/broker.py`). A write replaces the name it was given (temp file + rename), so other names keep their contents; undo restores the same way.
- Symbolic links inside the folders are followed by every file tool (`access::Visibility::resolve`); the rules are applied to the path as given and to where it really is, so a link to `.git`, a protected or hidden path, or a rule file gets that path's rules (delete through a linked folder skipped the `.git` and protected checks on the real path before; closed). A link that leaves the folders is refused by name with its target. `list_dir` shows `name -> target`.
- bash dropped every symbolic link a command made, without a word ("workspace changes: none"), and the link was gone for the next command. Links in build output that stays in the sandbox now stay with it (virtualenv, `node_modules/.bin`); any other is named in the report as not kept.
- Folders → Check access now reports what is true: hidden-by-name counts, links that lead outside (with targets), the Unreal guard. Verified in the GTK test on a virtual display.
- Measured on the owner's folders through the real MCP server: installed 1.0.7-2 shows 0 of the 34 engine files, this build 34 of 34, `UnrealEditor` readable and executable; the 25 secret-named paths stay hidden. Conformance suite 191/191 (link cases rewritten to the rule), workspace tests, Clippy, the four policy/supervisor scripts and five GTK tests pass.
- Still true, and now said plainly by the tools: an Unreal editor cannot be started through the `unreal-run` guard from inside bash. The guard lives outside the shared folders, bash has its own process space (the guard could not count the desktop's editors) and a six-hour ceiling. That needs a host-side launch path, which is the owner's decision.

## 2026-12-12 — rule changes need the owner's approval (owner's choice)

- A model's write to a rule file (write_file, edit_file, bash copy-back) becomes a proposal (rule_changes.rs: exact new text, diff, the file's sha at the time) instead of a write; the model is told it waits for the owner and why. Approvals page lists it with the diff; Allow applies it as an undoable change of the proposing job or chat (refused if the file changed since), Deny drops it; notification 'Rule change waiting for your approval' opens it. Deleting a rule file is refused; AssCode's own rules stay unreachable. Background bash jobs now clean up their overlays (work/work).

## 2026-12-12 — models cannot change the rules

- Rule files (AGENTS.md, CLAUDE.md, CLAUDE.local.md, AGENTS.override.md) are read-only for models through every write path; ~/.config/asscode (AssCode's rules, policies) stays out of reach. The refusal and the instructions tell the model to give the rule text, point to Settings and say why. 3 conformance cases; live: asked to add a rule to AGENTS.md, Claude haiku and Codex both left it unchanged, gave the rule word for word, pointed to Settings and explained (Codex gave the reason once the instruction required it).

## 2026-12-12 — hidden means not there

- bash hid paths with an empty stand-in (/dev/null, an empty tmpfs) that still showed the name. Now every hidden path (secrets, the owner's hidden list, protected paths, hard links that must stay hidden) is an overlay whiteout in a per-folder mask layer (read-only folders get a read-only overlay with it): not listed, not openable. Verified unprivileged whiteouts and bwrap layer order on this kernel; conformance case; on the owner's folders `ls -a Documents` no longer shows the recovery codes. Cap raised from 4,000 to 50,000 (whiteouts are files, not mounts).

## 2026-12-12 — first end-to-end job run (owner asked), two bugs found

- A real Claude haiku job on a scratch store and project: queued -> running -> waiting_review in 10 s; list_dir, read_file x2, edit_file (the fix), bash ran the test (exit 0); diff, evidence page, approve (History) and undo all correct. Now repeatable: scripts/e2e-job.sh (one small model request; not in the automatic gate).
- Bug: notifications had been dead since the click rewrite (the timer sat in GLib's global context while the loop ran a new one). Fixed; new test runs the real supervisor loop (fails on the broken version).
- Bug: __pycache__ from running a test was copied into a project without git. Caches and dependencies (__pycache__, *.pyc, node_modules, venvs, tool caches) now always stay in the sandbox; conformance case.

## 2026-12-12 — chat tool calls collapsed; sandbox user, CPU topology, runtime dir

- Chat view: each tool call is a collapsed row with an arrow (GtkExpander anchored in the transcript) showing tool, target and ✓/✗/…; it opens to the full arguments and outcome. Turns render from their stream (narration and calls in order, the same while answering and after), so nothing jumps back to plain text; opened rows stay open across refreshes.
- Sandbox: invented /etc/passwd and /etc/group with one sandbox user (Blender segfaulted on getpwuid, found by the owner's agent), /sys/devices/system/cpu always (hwloc), XDG_RUNTIME_DIR=/tmp/runtime. Verified: Blender runs Python with the GPU switch on and off; Vulkan sees the card with it on.
- search skips .cache; files_only no longer suggests files_only; the hidden hard-link note says plainly when none can be named.

## 2026-12-12 — desktop notifications

- org.freedesktop.Notifications (what notify-send uses), 10 s popup, not transient (stays in the history), desktop-entry hint for grouping. A thread of the supervisor (one per store, also running with the window closed while jobs run) compares the store every 2 s: job ready for review / failed / blocked, chat answer ready, ask_owner question, command approval, network/web request, background job finished. Only changes; only the owner's store (tests quiet unless ASSCODE_NOTIFY=1). Verified end to end with dbus-monitor on a scratch store.

## 2026-12-12 — what an agent in the owner's AssCode asked for

- search_files: max_results/offset paging (path-ordered chunks, so pages are stable), files_only, 24,000-character cap; find_files offset. find/search skip node_modules, Cargo target (CACHEDIR.TAG), venvs, Unreal Binaries/Intermediate/Saved/DerivedDataCache unless the glob names them (recognised from each folder's own listing).
- bash mounts the folders at their real paths, starts in their common parent, /workspace links there; hidden hard-linked files are named (secret-looking ones only counted).
- view_image (15th tool): the picture itself, scaled to 1568 px when large; type from the bytes.
- Settings "GPU for bash commands" (off by default): /dev/dri, /dev/kfd, read-only /sys and /opt/rocm. Verified in the sandbox: vulkaninfo sees the RX 9070 XT (Mesa 26.3.2); Blender Cycles renders a frame through HIP. Off: no GPU.
- Instructions: read each project's AGENTS.md/CLAUDE.md/README and use its tooling; rg over grep -r; view_image; GPU and network state.
- Background jobs: `bash` with `background: true` and `bash_job` (16th tool). Detached runner (`asscode _bash-job DIR`, own session) with the same sandbox plan, own overlay, output log readable while it runs; first check after it ends applies the changes; stop ends the sandbox and the runner records it; up to 6 h, 3 at once. Conformance shows a job outliving the tool server that started it.
- Test gate fixed: it now also fails on compile errors (it had reported a pass over a test that did not compile).

## 2026-12-12 — open_path (asked for by an agent in the owner's AssCode)

- 14th tool: `open_path(path)` shows the owner a folder in the file manager. Checked like read_file (hidden, symlinks resolved, real path inside the folders); a file opens its folder; 3 per minute. The CLI passes only some environment variables to MCP servers, so the request goes through the store and the AssCode window opens it from the owner's session (GIO default handler for the folder URI), checking it again against the owner's folders, and reports back; without the window the tool says so. 4 conformance cases, a per-CLI probe step, unit tests for both sides.

## 2026-12-12 — Folders instead of policy files

- Owner: the TOML policy was "convoluted", and one folder per policy blocked working in Documents and projects together. Policies now take `folders = [...]` (workspace = their common parent, computed); every tool treats paths outside the folders as hidden, real paths must land inside a folder (symlink escape tested to fail with the old check), scans walk each folder only, bash gets one overlay per folder (read-only folders mounted read-only), git-ignore per folder. Desktop: a *Folders* page (Add folder…, Read only, Remove) edits one managed policy (`folders.toml`, validated by the real loader, rolled back if refused); the open policy migrates once. Instructions list the folders, read each folder's AGENTS.md/CLAUDE.md and memory notes. 8 new conformance cases (multi-folder), folders unit tests, desktop test with screenshot.

## 2026-12-12 — bash on workspaces with package managers

- First finding from the owner's own AssCode use: with `~/projects` as the workspace, bash refused ("more than 4000 hard-linked files"): 125,045 hard links, almost all bun's `node_modules/.bun` linked from `~/.bun/install/cache`. Hard links are now grouped by inode: hidden only when a link is protected/hidden or lives outside the workspace and the file is not in `node_modules`; Cargo-style links within the workspace stay visible. On `~/projects`: 0 package/build links hidden (20 secret-named ones still are), scan 0.22-0.40 s, a real bash call through `_mcp-candidate` on the projects policy took 1.05 s. New conformance case; the over-limit error now names the folders.

## 2026-12-12 (morning) — Evidence pages

- Open evidence page (jobs and chats): one self-contained HTML in the owner's review-page style, opened in the default browser (xdg/gio); answer, every tool call, diffs and embedded images, timeline, "Not proven by this page". Model text escaped, CSP forbids scripts; pretend check re-run with the current detector. `asscode evidence STORE JOB|CHAT`. Checked in a real browser on the owner's OPERATION PAIN job and web-search chat.

## 2026-12-12 (night) — Web search for models

- web_search and web_fetch (13 tools) on a self-hosted SearXNG used as a library (no server, no port; installed separately, AGPL-3.0). Fetch connects to the checked address, re-checks redirects, refuses non-public addresses; content marked untrusted. Settings toggle (off), owner asked when needed, Set up web search button (installs, then qualifies).
- Checks: tests/web_helper.py (9 offline checks), 10 conformance cases (123 total with SearXNG; without it the tools are just not offered), both CLIs 13/13, live Claude chat searched and fetched the ripgrep repo (5 s).

## 2026-12-12 (night) — Multithreaded scan and search

- Measured against OpenCode/ripgrep: the scan cache (0.68 s warm) lost to a fresh parallel walk (0.22 s). Benchmarked rayon + read_dir, `ignore` WalkParallel and raw getdents64 on the owner's 522k-file ~/Documents; took rayon + read_dir. jwalk is deprecated, parawalk too new to trust. Cache removed (no stale data possible).
- search_files multithreaded with a whole-file regex prefilter; find/search filter in parallel before sorting. Warm: bash scan 0.25 s, find 0.23 s, search everything 0.73 s (ripgrep 9.7 s). 113 conformance cases.
- Web search in OpenCode needs a paid add-on (HTTP 402); not used. Research notes from the owner's Claude chat adopted (parallel walk, no stale cache, detection before speed).

## 2026-12-12 (night) — Incremental workspace scan

- Owner keeps ~/Documents as the workspace. bash's two full walks (hard links, secrets) replaced by one incremental scan with a folder-mtime cache (git-index style): 744k entries, cold 3.7 s, warm 0.57 s (was ~4-5 s every call); cache 10.8 MB as a name tree. New conformance case: a secret and a hard link added between calls are still hidden. 113 cases.

## 2026-12-12 (night) — Secret guard

- The owner's first real tool run (Opus, 8 tool calls, honest plan) pointed out that ~/Documents holds github-recovery-codes.txt, readable by models. Also found: read_file never checked policy paths at all.
- New `hidden` policy list and a built-in secret guard (recovery codes, .env, private keys, credentials, .ssh and similar) applied to every tool and bash; `secrets_allowed` for exceptions. Documents policy hides the codes file. 112 conformance cases. Scan of the real ~/Documents: 744k entries in 2.3 s, 12 hidden (codes file, Python test keys).

## 2026-12-12 (night) — Models and sign-in

- Claude models offered by name: Default, Fable, Opus, Sonnet, Haiku (Claude Code aliases for the newest of each). Codex models from the account's own list in Codex's home (models_cache.json; default named). The exact model Claude reports is recorded (model_used) and shown in chats and the task view, with whether tools were on.
- Settings: Log in to Claude (claude auth login --claudeai; sign-in link and a box for the page's code) next to Log in to Codex.
- Live: opus ran claude-opus-5-5; gpt-6.2-astra answered.

## 2026-12-12 (night) — Owner's first tool runs, fixes

- Reviewed the owner's runs: the queued brief ran without tools (checkbox was unticked); a Codex chat's bash file in a new folder was dropped ("the folder does not exist"); another reply linked AssCode's private chat folder.
- Fixed: write_file and bash create missing folders safely (no symlinks, protected paths or .git; undo removes them when empty); models are told the real workspace path; the tools checkbox remembers the owner's choice and names the workspace folder. 96 conformance cases; Claude and Codex pass all 11 tools; the wiggly request replayed with Codex succeeds and undoes cleanly.

## 2026-12-12 (night, last) — ask_owner

- `ask_owner` MCP tool (11 tools): models ask the owner to decide with 2-6 options; the desktop shows a question window (options, own answer, Skip); the call waits up to 10 minutes, then withdraws the question. 8 conformance cases, per-CLI probe step, rules on when to ask.
- Live (Claude haiku): asked, waited 90 s for the answer, reported it correctly. Codex pending the owner's sign-in.

## 2026-12-12 (night, later) — Instructions and memory

- Same instructions for every provider: AssCode-wide `~/.config/asscode/AGENTS.md` (Settings editor), workspace AGENTS.md/CLAUDE.md (protected files never shown), memory notes, optional SESSION.md/FILETREE.md rule. Found: Codex silently loaded the owner's ~/.codex/AGENTS.md (CORE_RULES) in AssCode runs; Claude did not. Codex now runs with AssCode's own CODEX_HOME (owner signs in once from Settings; the app then qualifies Codex).
- `remember` MCP tool (10 tools, conformance + per-CLI probe), Memory page, Continue in chat for finished jobs.
- Qualification gap fixed: a CLI result now counts only for the asscode build it was proven with; a check that cannot run removes the old result.
- Live (Claude haiku): global and project instructions followed; note saved with remember; a new chat recalled it.

## 2026-12-12 (late night) — Chat page, New policy, .git guard

- Chat page (first in the sidebar): tabs, + New chat, Open chat… list, streaming answers, Stop, file changes and undo per chat. Real CLI sessions (Claude --session-id/--resume, Codex exec resume; both verified to remember across turns). Each message runs as its own `--chat-turn` process through the job gates.
- Verified live: Claude and Codex chats remember a code word across turns; a Claude chat with tools edits with edit_file and bash, and undo restores; the desktop test sends two real messages through the window.
- New policy for a folder… (no hand-written TOML). write_file/edit_file/bash deletions refuse anything in .git (hooks would run on the owner's machine). 78 conformance cases.
- Owner's first handoff jobs ran blind: no policy was open, so tools were off. New policy fixes the path to tools.

## 2026-12-12 (night) — Settings, network on request, developer/Unreal support

- Settings page (all off by default): network for bash (outgoing only, listen() always blocked), owner's own MCP servers. A bash command that fails for lack of network asks the owner in the desktop and waits up to 90 s; the model is told to retry or to report it.
- bash now runs over an overlay of the workspace (no up-front copy; build output kept per job, removed at job end). Policy `read_only` (toolchains/engine, secrets refused) and `sandbox_only`; Unreal build folders kept out automatically; search skips build folders and binary assets.
- Policy `[mcp_servers]` passthrough (e.g. EngineWire): only listed tools, tokens from files into 0600 per-run config removed after, calls logged as external. Verified with a stand-in server through Claude haiku and Codex: allowed tool works, setting off hides it, an unlisted tool stops the job and never reaches the server. Not yet run against a live EngineWire editor.
- 75 conformance cases; all nine tools pass through Claude Code 2.1.337 and Codex 0.176.0.

## 2026-12-12 (evening) — Full bash, search, find, edit

- New tools: `bash` (any command line in a reflinked sandbox copy; created/changed/deleted files applied back through the write checks, each checkpointed and undoable; git-ignored output stays out; protected and hard-linked files hidden), `search_files`, `find_files`, `edit_file`. Deletion checkpoints in undo.
- Found by the suite: a hard link to a protected file leaked its contents into the bash copy; read_file and search_files had the same hole for hard links to outside files. All three now refuse multi-link files.
- 69 conformance cases; all nine tools proven through Claude Code 2.1.337 and Codex 0.176.0.
- Real bug-fix jobs (Claude haiku and Codex): ran failing tests with bash, fixed with edit_file, re-ran green, checked git; diff exact; undo restored.

## 2026-12-12 (later) — Diff view and undo; every tool qualified through every CLI

- Checkpoint before every `write_file` (no checkpoint, no write); coloured diffs in the task view; Undo (desktop button with confirmation, `asscode undo`) newest first, refuses and changes nothing after an outside edit. Five new conformance cases (35 total).
- CLI probe now exercises all five tools through each CLI version and records them per tool; jobs get only tools that worked through their CLI. Claude 2.1.337 and Codex 0.176.0: all five.
- Real Claude job: edited a file and created one; diffs exact; undo refused after an owner edit, then restored and removed.

## 2026-12-12 — MCP tool layer, qualification gate

- `asscode-mcp`: stdio MCP server (rmcp 3.13, spec 2026-07-28) with read_file, list_dir, write_file, list_commands, run_command over the existing policy, sandbox and one-time approvals; per-job audit log.
- `asscode qualify`: 30 conformance cases over real MCP stdio, record bound to the binary SHA-256; per-version CLI probe (Claude 2.1.337, Codex 0.176.0 both pass). Every run stops on any built-in tool.
- Found and fixed through the gate: rmcp default handler ignored the filtered router; Codex left exec/apply_patch/connectors/image tools with shell_tool off; Codex hid MCP tools behind code mode; env not passed to MCP servers.
- Real Claude and Codex jobs through the supervisor: file read/write, protected write refused, routine command ran, gated command pending; answers matched the audit.
- Desktop: "Let it use AssCode tools" (open policy's workspace), Tool calls in the task view. All suites green.

## 2026-12-11 (night) — Providers, supervisor autostart, no typed paths

- New crate `asscode-providers`: Claude (claude CLI, plan login), OpenAI (codex CLI, ChatGPT login), Ollama (guard here, loopback HTTP elsewhere). Queue step `provider`; supervisor worker `_provider`; live transcript in the task view. Fail-closed admission from the Usage Meter (fresh reading, extra usage off, ≥5% left, per-model limits) plus Claude's live overage events.
- Real supervisor run: Claude haiku and Codex each answered; a Fable request was refused before sending (0% weekly); Ollama blocked by the guard while Unreal ran. Direct Ollama streaming tested against a loopback fixture.
- Desktop: supervisor autostarts and stops on close when idle (unit-tested against the real lock protocol); provider and model pickers from detection; handoff folder remembered and imported automatically; folder/file dialogs; checkpoint list. Real GTK test passes.
- Workspace tests, five Python integration suites and clippy clean. CLI and desktop reinstalled.
- **Open:** AUR `optdepends` and release; Diff/Usage views; real gameplay receipts; the Usage Meter handoff run.

## 2026-12-11 — Clean-room workspace, native kernel sandbox, evidence trust

- Moved the team's own Rust primitives and regression suite from AgentForge `2750f76` into a new GPL-3.0-or-later workspace. The original project remains the known-good compatibility baseline.
- Native Linux tests verified that shell redirects, scripts, link aliases and Git writes cannot change protected or external host files. Local scratch works; socket creation failed. One-time approvals were tested against replay and policy revision changes. Real exit `23` and timeout `124` survived the CLI boundary.
- Re-ran the complex crash/restore regression through the new crates: eight real pagination cases passed, six messages and the first commit survived a killed supervisor, and the forged pricing evidence was rejected. Exactly one phase was committed.
- Added separate gameplay gates. The positive synthetic bundle passed; 18 invalid variants failed, including each missing gate, test-map actors, preview activation, a different runtime run, stale build/revision, a regression omission and a modified artifact. This is contract verification; no actual Unreal run is claimed.
- Local workspace build, lint, queue/helper tests, OpenCode transfer, and compatibility red-team suite are exercised. Hosted execution needs an included-only runner budget before it can be enabled for the private repository.
- **Next:** wire the standalone proposal loop into the native supervisor and checkpoint store. Add authorized streaming providers and prove verified workspace resume. Collect real gameplay receipts through the existing Unreal guard; only then evaluate the Usage Meter handoff and desktop milestones.

### Native gameplay completion path

- A native queue task declared as `gameplay` cannot be admitted without an explicit contract. Finishing its implementation steps leaves it blocked until a trusted bundle passes all six gates. Approval rechecks the bundle against the current clean Git revision.
- The supervisor integration test verified that implementation success, a forced resume, a bundle missing runtime verification, and an approval after the workspace changed all fail to advance the task. A complete synthetic bundle on the correct revision reaches review, where an explicit operator approval is still required.

### User-level CLI installation

- `scripts/install.sh` built and staged the locked `0.1.0` release CLI. All six integration invocations passed against that installed executable: kernel policy, gameplay gates, OpenCode policy hooks, forced recovery and evidence forgery, supervisor, and conversation transfer.
- Installed to `/home/gamer/.local/bin/asscode` and verified command lookup, version, and byte-for-byte equality with the staged executable. This installs the CLI only; it is not an AUR or desktop release.

## 2026-12-11 — GTK desktop and Mineral Glass

- Installed the release desktop to `/home/gamer/.local/bin/asscode-desktop`, registered the AssCode launcher, and confirmed that launching it registers the live GTK application on the session bus. No supervisor starts automatically.
- The real GTK widget test queued a local job for later execution, recorded an exact one-use command approval, opened an imported session checkpoint, switched to JadeGL, and verified persistence. The separate supervisor test confirmed a graceful stop pauses the active task and exits.
- Verified GTK 4.24 on the owner's Wayland session sends a non-empty `ext_background_effect_surface_v1.set_blur_region` request. KDE owns the actual optical material. Sixteen app palette choices, opacity, light/dark/automatic contrast and an opaque fallback style all GTK views without writing compositor settings.
- The review snapshots are GTK client captures; they do not contain KWin's composited wallpaper. Gallery: `~/Documents/to-do tasks/Reports/AssCode Desktop - 2026-12-11/index.html`.
- Remaining after this usable desktop milestone: live cloud chat, standalone autonomous coding, native diff/rollback and usage views, signed release/AUR packaging, and real Unreal gameplay evidence collection.
