```text
asscode/
├── .github/workflows/ci.yml   # Local-equivalent build and regression workflow
├── .gitignore                 # Build/state exclusions
├── Cargo.{toml,lock}           # Rust workspace and locked dependencies
├── {README,SECURITY,DECISIONS,PROGRESS,SESSION,FILETREE}.md
├── LICENSE                    # GPL v3 text; workspace selects GPL-3.0-or-later
├── crates/
│   ├── asscode-cli/           # JSON CLI for policy, sandbox, approval, queue and sessions
│   ├── asscode-core/          # Lifecycle, task scheduling, worker supervision and case outcomes
│   ├── asscode-policy/        # Protected edits, TOML profiles and evidence gates
│   ├── asscode-sandbox/       # Read-only snapshots and Linux process isolation
│   └── asscode-store/         # SQLite handoffs, sessions and command approvals
├── docs/                      # Purpose, architecture, policy, providers
├── prototype/                 # Isolated OpenCode compatibility regression adapter
├── scripts/install.sh         # Locked per-user CLI installer
└── tests/                     # Kernel, gameplay contracts, red team, recovery, sessions
```
