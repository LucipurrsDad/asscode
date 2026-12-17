# Architecture

`asscode-cli` exposes machine-readable commands. `asscode-core` owns native queue state transitions, worker supervision, continuation decisions and external observations of sandboxed candidate executions. `asscode-policy` owns protected writes, TOML command profiles, and evidence-content rules. `asscode-sandbox` launches sandboxed processes under Linux namespaces and seccomp. Its separate desktop runner supervises a process group without isolation when the owner enables desktop commands and a Bash call explicitly requests one. `asscode-store` provides private SQLite handoff, session, and approval persistence.

The compatibility adapter supplies OpenCode lifecycle and tool events to these primitives during regression testing. It is not a dependency of the native Rust CLI. The native supervisor and the full phase-oriented coding loop are currently separate paths; an end-to-end standalone coding workflow remains a milestone.

`asscode-app` is a native GTK 4 desktop client for the existing Rust queue, approvals, and local store. Its background Rust thread keeps database and evidence work off the GTK event loop. The supervisor is an explicitly started child and remains independent of the window. A store-scoped, generation-specific stop request lets it perform graceful shutdown without targeting another process.

Planned boundaries: authenticated streaming provider transports with fail-closed budget admission; the standalone phase-oriented proposal loop; and a richer structured tool gateway. The current desktop does not simulate live chat or cloud token usage.
