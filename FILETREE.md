```text
asscode/
├── .github/workflows/ci.yml   # Local-equivalent build and regression workflow
├── .gitignore                 # Build/state exclusions
├── Cargo.{toml,lock}           # Rust workspace and locked dependencies
├── {README,SECURITY,DECISIONS,PROGRESS,SESSION,FILETREE}.md
├── LICENSE                    # GPL v3 text; workspace selects GPL-3.0-or-later
├── crates/
│   ├── asscode-app/           # GTK desktop: Chat (chat_ui.rs), Memory (memory_ui.rs), Folders (folders_ui.rs + folders.rs, the managed policy), notifications (notify.rs), questions (questions_ui.rs), supervisor autostart, jobs, dialogs, Mineral Glass
│   ├── asscode-cli/           # JSON CLI for policy, sandbox, approval, queue and sessions
│   ├── asscode-core/          # Lifecycle, scheduling, worker supervision; chats that keep CLI sessions (chat.rs), evidence pages (evidence.rs)
│   ├── asscode-mcp/           # stdio MCP tool server, checkpoints/diff/undo, parallel workspace scan (scan.rs), web helper (web/asscode_web.py), qualification suite, client of its own server for local models (client.rs)
│   ├── asscode-policy/        # Protected edits, TOML profiles and evidence gates
│   ├── asscode-providers/     # Claude/OpenAI CLIs (plan logins), Ollama with its tool loop (local_tools.rs), admission, live transcripts
│   ├── asscode-sandbox/       # Read-only snapshots and Linux process isolation
│   └── asscode-store/         # SQLite handoffs, sessions, command approvals, owner settings (settings.rs), memory notes (memory.rs), owner questions (questions.rs), folders to open for open_path (opens.rs)
├── docs/                      # Purpose, architecture, policy, providers, tools (MCP)
├── prototype/                 # Isolated OpenCode compatibility regression adapter
├── scripts/                   # Per-user CLI, GTK launcher and web search (SearXNG) installers; e2e-job.sh (a real job end to end, claude|openai|ollama)
└── tests/                     # Kernel, gameplay contracts, red team, recovery, sessions, web helper
```
