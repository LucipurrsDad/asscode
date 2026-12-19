```text
asscode/
├── AGENTS.md                  # Proposed architecture and troubleshooting map, pending owner approval
├── .github/workflows/ci.yml   # CI: fmt, clippy -D warnings, build, tests (GTK under Xvfb), red-team suites
├── .github/workflows/release.yml # On a v* tag: tarball, SHA256, Sigstore build provenance, GitHub release
├── rustfmt.toml               # max_width 120
├── .gitignore                 # Build/state exclusions
├── Cargo.{toml,lock}           # Rust workspace and locked dependencies
├── {README,SECURITY,DECISIONS,PROGRESS,SESSION,FILETREE}.md
├── LICENSE                    # GPL v3 text; workspace selects GPL-3.0-or-later
├── crates/
│   ├── asscode-app/           # GTK desktop: Chat (chat_ui.rs), Memory (memory_ui.rs), Folders (folders_ui.rs + folders.rs, the managed policy), shared context settings (context_ui.rs), the GitHub page and sign-in (github_ui.rs), messages models show or speak (announce.rs), notifications (notify.rs), questions (questions_ui.rs), supervisor autostart, jobs, dialogs, Mineral Glass; assets/ (logo SVG + built-in 128 px PNG for the title-bar button)
│   │   ├── src/ui.rs           # Main window, running build in the title bar, navigation and settings
│   │   ├── src/backend/automatic.rs # The high, normal and low priority folders, and Automatic self assign
│   │   ├── build.rs            # Compile three Vulkan shaders and the native material renderer
│   │   ├── src/theme.rs        # App-only panel tint, manual text contrast, appearance preferences and icon fallback
│   │   ├── src/ui_test.rs      # Desktop interaction and Vulkan material checks, including older appearance settings
│   │   ├── src/mineral.rs      # GTK background, worker lifetime, pause and frame scheduling
│   │   ├── src/mineral/
│   │   │   ├── renderer.rs     # Logical sizes, Vulkan bindings and embedded QuickJS animation host
│   │   │   └── vulkan.cpp      # Offscreen device, backdrop and specialized material pipelines
│   │   └── assets/mineral/
│   │       ├── README.md       # Upstream revision, credit, build and hardware test
│   │       ├── pane.vert       # Full-screen triangle for both passes
│   │       ├── showcase.frag   # Animated Chapter I demo artwork
│   │       ├── pane.frag       # Presets, uniforms, lens and material dispatch
│   │       └── upstream/
│   │           ├── {distort,highlight}.glsl # Classic lens and edge lighting
│   │           ├── optical-{backdrop,material}.glsl # Colour transfer, sampling and optical models
│   │           ├── {liquid,opal,mineral,geological}-material.glsl # Surface shaders
│   │           ├── {fleck-optics,gemstone-optics,crystal-plates,gem-cut}.glsl # Inclusions, facets and plates
│   │           ├── {animated-material,slime,riptide,retro}.glsl # Living materials and their shared host
│   │           ├── slime-eyes.js  # Eye poses and gaze
│   │           ├── retro-games.js # Fixed-step arcade simulations
│   │           ├── NOTICE.md      # Mineral Glass attribution
│   │           ├── {GPL-2.0,AGPL-3.0}.txt # Upstream license texts
│   │           └── {QuickJS,rquickjs}-LICENSE # Embedded ECMAScript engine and bindings notices
│   ├── asscode-cli/           # JSON CLI for policy, sandbox, approval, queue and sessions; progress.rs (qualify rows)
│   ├── asscode-context/       # Shared context from other apps: built-in rules (lib.rs), deny list (guard.rs), finding and reading files (read.rs), history search (history.rs)
│   ├── asscode-core/          # Lifecycle, scheduling, worker supervision, chats (chat.rs), evidence pages (evidence.rs)
│   │   ├── src/resume.rs      # Build retry context from earlier attempts, plan, decisions and corrections
│   │   ├── src/supervisor.rs  # Worker lifecycle, activity sampling, idle pause and hard deadlines
│   │   ├── src/queue.rs       # Durable states, receipts, owner feedback, resume and revision requeue
│   │   ├── src/isolation.rs   # Supervisor-managed Git worktrees, checkpoint diffs and owner decisions
│   │   ├── src/github.rs      # GitHub for the owner through gh: read, clone, reviewed push, pull requests
│   │   └── src/job.rs         # Plan restoration, usage readings, result contracts and advisory review
│   ├── asscode-mcp/           # stdio MCP tool server, checkpoints/diff/undo, parallel workspace scan (scan.rs), shared visibility rules, symbolic-link resolution and the owner's access report (access.rs), web helper (web/asscode_web.py), qualification suite, client of its own server for local models (client.rs)
│   │   ├── src/background.rs  # Detached sandbox and desktop jobs, cancellation requests, log tails and exit receipts
│   │   ├── src/checks.rs      # Shared live and final check interpretation and display of command outcomes
│   │   ├── src/patch.rs       # Preflight, preview, grouped write and undo for multi-file edits
│   │   ├── src/recipes.rs     # Project-specific commands saved by request against successful audit receipts
│   │   ├── src/updates.rs     # Owner correction delivery, scoped background discovery and completion notices
│   │   └── src/lsp.py         # Embedded JSON-RPC client for sandboxed rust-analyzer and clangd queries
│   ├── asscode-policy/        # Protected edits, TOML profiles and evidence gates
│   ├── asscode-providers/     # Claude/OpenAI CLIs (plan logins), Ollama with its tool loop (local_tools.rs), admission, live transcripts
│   │   └── src/lib.rs         # Provider calls and content-free model.progress markers for Claude job attempts
│   ├── asscode-sandbox/       # Read-only snapshots, Linux process isolation and explicit desktop execution
│   │   ├── src/ram.rs         # Resource limits and verified user scope for sandboxed RAM builds and guest boots
│   │   └── src/desktop.rs     # Opt-in host Bash, session environment, process-group supervision and output capture
│   └── asscode-store/         # SQLite handoffs, sessions, command approvals, owner settings (settings.rs), memory notes (memory.rs), owner questions (questions.rs), folders to open for open_path (opens.rs), messages for tell_owner (announcements.rs)
├── docs/                      # Purpose, architecture, policy, providers, tools (MCP); screenshots/ for the README
│   ├── aur-preflight-1.0.4.md # AssCode 6d01095 release build, staged payload and outstanding AUR checks
│   ├── github-review-push.md  # Proposed one-time owner approval for a reviewed GitHub push
│   ├── enginewire-review.html # Live test blockers, token handling evidence and provider checklist
│   └── gate5-review.html      # Self-contained Gate 5 development evidence and remaining host checks
├── packaging/                 # aur/ (PKGBUILD, meter setup), launcher .desktop, asscode-usage-meter.service, tarball install.sh
│   ├── release-notes/v1.0.8-1.md # GitHub release notes for the unified version number
│   ├── release-notes/v1.0.9-1.md # Settings-only desktop access, RAM builds and opt-in KVM
│   ├── release-notes/v1.0.10-1.md # Claude usage reporting and job restrictions
│   └── release-notes/v1.0.11-1.md # Structured Claude Code plan readings
├── usage-meter/               # Plasma widget and plan, system and GPU helper
│   ├── tests/test_read_limits.py # Status-line fallback checks
│   └── tests/test_claude_usage.py # Structured /usage and billing checks
├── unreal-guard/              # unreal-run: one Unreal Editor at a time for the whole user session
│   ├── unreal_run.py          # Launch gate (refuses a second editor, exit 75), status, and the guard loop
│   ├── unreal-run-guard.service # User service that closes a second editor started around the gate
│   ├── install.sh             # Per-user install, update and uninstall
│   └── tests/test_unreal_run.py # Made-up process table plus real processes under a test-only program name
├── prototype/                 # Isolated OpenCode compatibility regression adapter
├── scripts/                   # Per-user CLI, GTK launcher and web search (SearXNG) installers; e2e-job.sh (a real job end to end, claude|openai|ollama); package-tarball.sh (release tarball); aur-publish.sh (push packaging/aur to the AUR)
│   ├── verify-gpu/            # Optional independent SHA-256 cross-check, outside the app and package dependencies
│   │   ├── check.py           # Verify the archive, batch files and test vectors, compare Vulkan against hashlib
│   │   ├── batch.cpp          # Dispatch the compute shader on a hardware Vulkan device and return digest words
│   │   └── sha256.comp        # SHA-256 compression, one padded message per invocation
│   ├── finish-release.sh      # Verify the reviewed release, tag it, check GitHub provenance and publish the AUR recipe
│   ├── check-shared-context.sh # Owner-side check of the shared context rules and CLIs, apart from the installed AssCode
│   └── enginewire-check.sh    # Owner-side release pair preflight and isolated desktop test stages
└── tests/                     # Kernel, gameplay contracts, red team, recovery, sessions, web helper, fake_ollama.py (CI only)
    ├── gate5_budget.py        # Synthetic depleted meter and two queued provider steps, no model requests
    └── gate5_providers.py     # Opt-in installed desktop test with both plan providers and reciprocal reviews
```
