# Session

**2026-12-15 — 1.0.5 candidate.** Review explains check evidence. Handoffs run serially with optional assignment above 50% weekly remaining. Release tooling verifies pinned archives with optional Vulkan checking. Update the AUR pin separately after source publication.

**2026-12-15 — Review check evidence, source only.** The old exact-match rule missed common commands such as `cargo test --locked` and reset evidence on every successful `bash_job` call. The tool server now records background IDs, completion status, repeats, command truncation and workspace change information. Review and the evidence page explain what ran or why verification is missing. Jobs with tools are asked to check the final edits and report limitations. Existing outcomes and manual approval remain intact. See `docs/tools.md` and `crates/asscode-core/src/checks.rs`.

Two original baseline tests passed. On a clean archive of `6d01095` with only the relevant source edits, 27 core tests, 7 MCP tests and the desktop Review/Undo/evidence test passed, with two MCP tests ignored. Formatting and Clippy with warnings denied passed. Background completion was tested with synthetic runner records and real temporary file copy-back. The owner's original private attempt was unavailable. Next verify a real background test and Undo in a separately qualified desktop build. No install, publication or approval performed.

**2026-12-15 — Job inactivity and manual Resume, development checkout only.** The reported 15-minute wording identifies the supervisor idle path. The original attempt is unavailable, so the reason it went quiet is unknown. The allowance guard has separate wording. The old sampler could miss Claude deltas below 4096 bytes of process I/O per five seconds with low CPU and no transcript or tool log growth. It also skipped review transcripts and could expire just before a scheduled sample.

The candidate records a single dot at most once per second in a private `model.progress` file on nonempty Claude text, thinking or tool input deltas. No delta content is copied into that file. The supervisor checks main and advisory review output and takes a final sample at the idle deadline. Per owner choice a silent worker is terminated and reaped, its task pauses in Review with the last observed signal, and only Resume retries the unfinished step. Inspect existing changes before retrying. No automatic replay. The desktop default remains 15 minutes. Plan admission, usage checks, cancellation and the six-hour limit are unchanged. No database migration or retroactive change to old failures.

Baseline `cargo test --locked -p asscode-core --lib activity_tests` passed 5/5. With the candidate, all 23 core library tests and 10 provider launch tests passed. The simulated 900-second deadline covers a final small event, genuine inactivity and the hard ceiling. The real sleep worker with a one-second test limit passed in the suite and three more times (2.10, 2.11, 2.10 seconds). Core and provider Clippy with warnings denied passed. First desktop fixture failed at backend.rs:1346 because it selected Work queue for a paused job. Corrected the fixture to use Review and exercise the actual Resume action. Both `idle_task_view_offers_resume` and `task_view_shows_diffs_and_undo_restores_files` passed, as did desktop Clippy with warnings denied, `cargo fmt --all -- --check` and `git diff --check`. Existing unrelated checkout edits retained.

Next, owner review and qualification of a separate build, then verify a live Claude job with sparse output and compare against the prior build using the same prompt. Check a genuinely silent job pauses once, stays paused through restart and retries only on Resume. Live Claude behavior, desktop rendering and performance remain unverified. No installed files or live jobs changed.

**Owner's release rule:** during rapid iteration, do not push to GitHub or publish to the AUR. Push and release only a build that passed fmt, clippy, tests and a full `asscode qualify` on the owner's machine with no further changes after that run.

**Owner's review format:** reports, review pages and evidence for the owner are Markdown (`.md`); the owner opens them in a browser Markdown viewer with a dark theme. No HTML review pages for new work.

**Stage:** MCP tool layer live: qualified tools for Claude and Codex through the supervisor; providers, desktop queue/review/history.

**Evidence:** see `PROGRESS.md`. The old evidence-forgery regression now rejects the false report after a forced restart. The original AgentForge repository remains intact.

**Resume:** work from the native supervisor and typed evidence contracts. Add the durable standalone coding run and its provider boundary. For gameplay phase testing, the trusted Unreal collector must assemble the six independent receipts from the real production build and gameplay.

The native queue now wires the six gameplay gates into review and approval. The official repository is private at `LucipurrsDad/asscode`. Hosted GitHub Actions are disabled while included-only execution is unverified; the workflow and reproduction commands are committed.

The locked release CLI `0.1.0` is installed at `~/.local/bin/asscode`. The full local integration suite passed against the identical staged install. No service was started.

**Desktop milestone:** The GTK 4 desktop is installed separately at `~/.local/bin/asscode-desktop` with launcher `org.asscode.Desktop`. Local queue, approvals, saved sessions and theme persistence passed the real GTK widget test. KWin received the app's blur region through GTK's Wayland background-effect protocol. The installed desktop is open for the owner; its supervisor was not started. Continue standalone proposal and cloud provider work next.

**2026-12-11 night:** providers crate and provider queue step, Usage Meter admission (`~/.config/asscode/providers.toml` = usage-meter on this machine), desktop provider/model pickers with live streaming, supervisor autostart and stop-on-close-when-idle, folder/file dialogs and remembered handoff root. Verified: real Claude and Codex answers through the supervisor, Fable refused, Ollama blocked by the guard while Unreal ran, GTK test, all suites. Resume: AUR optdepends/release, Diff and Usage views, real gameplay receipts.

**2026-12-12:** MCP tool layer (stdio, rmcp) with qualification gate per binary and per CLI version; Codex profile hardened after the probe found built-ins left on; real tool jobs verified for Claude and Codex. Resume: Diff view and checkpoint rollback for tool writes, Ollama tool loop (guard needs multi-turn), AUR packaging.

**2026-12-12 (later):** diff view and undo for model writes (checkpoint-or-refuse, conflict-safe undo), and the CLI gate now proves every tool through every CLI version. Resume: Ollama tool loop, AUR packaging.

**2026-12-12 (evening):** full bash (sandboxed copy, changes applied back with checkpoints), search_files, find_files, edit_file; hard-link leak fixed; 69 cases, all nine tools through both CLIs. Resume: Ollama tool loop.

**2026-12-12 (night):** Settings page (network, own MCP servers; all off), network question dialog, overlay bash, read_only/sandbox_only, [mcp_servers] passthrough verified with a stand-in server via both CLIs. Resume: try EngineWire live when an editor is up; Ollama tool loop.

**2026-12-12 (late):** provider dropdown offers only providers found working (others named with the reason); fallback icons so dropdown arrows and the app logo show under icon themes that lack them; README "What you need".

**2026-12-12 (late night):** Chat page with tabs and real CLI sessions; New policy for a folder; .git write guard. Resume: Ollama tool loop; live EngineWire test.

**2026-12-12 (night, later):** instructions for all providers, remember tool + Memory page, Continue in chat, own Codex home. Owner must press Log in to Codex in Settings (Codex unavailable until then). Resume: Ollama tool loop.

**2026-12-12 (night, last):** ask_owner tool + question window. Resume: Codex sign-in by owner, then qualify; Ollama tool loop.

**2026-12-12 (night, review):** fixed new-folder writes, workspace path in instructions, remembered tools checkbox; Codex signed in and qualified (11/11).

**2026-12-12 (night, models):** named model lists (Fable/Opus/... and Codex's account list), Claude sign-in in Settings, model_used shown.

**2026-12-12 (night, secrets):** hidden paths + secret guard across all tools; Documents policy hides the recovery codes.

**2026-12-12 (night, scan cache):** incremental secret/hard-link scan for bash (warm 0.57 s on ~/Documents).

**2026-12-12 (night, scan cache 2):** find_files/search_files list files from the scan cache (0.7 s warm for 521k files).

**2026-12-12 (night, multithreaded):** parallel scan + multithreaded search replace the cache (bash scan 0.25 s, find 0.23 s, search 0.73 s warm on ~/Documents). Open: web search source for models (free, e.g. self-hosted SearXNG) if the owner wants it.

**2026-12-12 (night, web):** web_search/web_fetch via SearXNG; both CLIs 13/13; live chat verified.

**2026-12-12 (morning):** evidence pages in the browser; GPU hang investigation for ShrinkBallwood running separately (Saved/GPUHang-20261212).
**2026-12-12 08:15:** fixed 'Starting supervisor…' stuck after launch (newer supervisor message now replaces the older one); desktop installed and checked by close/reopen.
**2026-12-12 (late morning):** bash on bun workspaces fixed (hard links by inode); Folders page replaces policy files, several folders per policy (owner's: Documents + projects).
**2026-12-12 (afternoon):** agent wishlist done: search paging/skip build output, real paths in bash, named hidden files, view_image, GPU switch (Vulkan + Cycles HIP verified), background bash jobs (bash_job); 16/16 tools qualified on both CLIs. Desktop install + supervisor restart pending (window open).
**2026-12-12 (evening):** qualify retries a skipped tool list; e2e for Codex too (both 9/9); EngineWire test brief in high priority; Open review page button; AssCode 1.0 submitted for owner verification (Reports/AssCode 1.0 - 2026-12-12/index.html); GPU: ping-pong never hangs, random jumps with FastGeo off running.
**2026-12-12 (late):** Fable admission tested (refused only while its own week is used up). Gate 5 brief in normal priority. Ollama gets AssCode tools (own tool loop over the same MCP server; schema-bounded replies; e2e 9/9 with qwen2.5-coder:7b and qwen3.5:4b on CPU). Next: owner's verdict on AssCode 1.0; EngineWire brief when Unreal is free.
**2026-12-12 (night):** Gate 6 done: CI green on GitHub (fmt, clippy -D warnings, tests incl. GTK under Xvfb, red-team suites); v1.0.0 released (tarball, SHA256, Sigstore provenance verified); AUR package asscode published (owner's account CommanderBeef, key ~/.ssh/aur) and installed from the AUR in clean Arch 142/142; README screenshots. Fixed on the way: git missing killed qualification; a failed case ended the suite; Stop right after start; CI runner quirks. Next release: bump Cargo.toml + PKGBUILD, release notes, tag, scripts/aur-publish.sh. Review: Reports/AssCode Gate 6 Release - 2026-12-12/index.html.

**2026-12-13 (bash copy-back fixes, from an AssCode chat):** `git_ignored` now asks the closest repository holding each path (repos nested in a folder, e.g. `projects/<name>/target/`, were never consulted, so their build output was copied back). Folders a bash command deletes are removed on the host once empty, deepest first (never a folder root, `.git`, a protected or hidden path, or a symlink); undo of a deleted file recreates its folder. Unit tests in `asscode-mcp` (`bash_apply`). Verified in the chat sandbox: `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -D warnings` clean; `cargo test --workspace` all pass except `asscode-providers http::tests::streams_a_chat_from_a_fake_ollama` (loopback bind refused in the sandbox, untouched code); `asscode-app` backend tests need `/tmp/opencode` to exist. Not yet done: an `asscode qualify` case for a nested repository, install of a new build. Resume: rebuild/install, re-run the chat probes (nested-repo `target/` must stay in the sandbox; `rm -r` of a folder must remove it on the host).

**2026-12-14:** `asscode qualify` now covers the 12-13 bash fixes: a nested project's own `.gitignore` keeps its `target/` in the sandbox, and `rm -r` of a folder removes it on the host (undo brings it back). Written and clippy-clean, not yet run (needs bubblewrap). README no longer says briefs only get a plan (fixed in 1.0.2). Resume: run `asscode qualify --tools-only` on the owner's machine.

**2026-12-13 — Gate 5, source verification only.** The starting checkout had uncommitted changes for all seven features, including the worker activity timer. Preserved those changes. Extended worktree review for disjoint paths, conflict refusal and interrupted workers. Added a live worker stop test using synthetic readings, checked future timestamps, tightened shell check recognition and kept completion detail. Moved plan restoration before admission, added retry coverage, marked checks and notes stale after Undo, reset per-job options, added a GTK Usage capture assertion, required actual error diagnostics in LSP qualification and added tests/gate5_providers.py for the installed two-provider workflow. See docs/gate5-review.html for evidence and limitations.

AssCode Bash reports show formatting, locked build, Clippy, gate5_budget and gameplay gates passed. Workspace totals were 52 passed, 19 ignored, 1 failed (fake Ollama loopback bind denied). Intermediate E0382 in the expanded test fixed by borrowing the audit path. GTK could not initialize. Kernel, policy hooks in both modes, portable supervisor and transfer checks failed at Bubblewrap. Tools-only qualification returned 1 twice, most recently 11/15 tools passing with 24 failed cases. No rust-analyzer was present. No installed changes, real jobs, screenshots, commit or handoff submission. Next use an owner-operated isolated host with a display, working namespace and loopback fixtures, rust-analyzer and plan logins. Repeat all gates before deployment, verify the desktop is closed, qualify the installed build, collect real evidence and submit for owner review.

**2026-12-14 — 1.0.4.** Cause of "the Usage Meter has no Claude plan-limit reading": two widget instances share one helper; after a reboot the instance with live plan limits off held the lock. Fix: the helper's state carries `live_limits`; a standby with `--live-limits` asks a writer without them to step aside (`takeover` file). The Usage Meter now ships in `usage-meter/` with the login service `packaging/asscode-usage-meter.service`; `admission::ensure_meter` starts it when no helper publishes limits (also at desktop start). Sidebar + Usage page show plan bars (`admission::meters`). `asscode qualify` draws rows with progress bars on a terminal (`--json` / non-terminal keep JSON, `--rows` for logs); the AUR install script runs qualify as SUDO_USER and restarts the meter. Gate 5 work rebased on 1.0.3 (one duplicated activity block removed). Verified on the owner's desktop: fmt, tests, release build, live limits within 4 s of the service starting, qualify with both CLIs (17 tools), JSON and rows modes. Clippy's last finding (is_multiple_of) fixed after that run. Not verified live: Gate 5 features in real jobs, the AUR install script under paru.
Later the same day: PR #1's qualify cases (nested project, deleted folder) found that undo refused files whose folder bash had deleted (`target()` needs the folder); `changes::undo_all` now treats them as absent and recreates the folder. qualify prints each failed case's detail. Jobs run `asscode qualify` themselves when the CLI version is unchecked (`qualify_now`, locked next to the record). Note: qualifying a dev build (`./target/release/asscode qualify`) replaces the shared record, so the installed build then reports its CLIs as unchecked until it is qualified again.
