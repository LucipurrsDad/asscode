# Session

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
