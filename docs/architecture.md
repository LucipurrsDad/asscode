# Architecture

`asscode-cli` exposes machine-readable commands. `asscode-core` owns native queue state transitions, worker supervision, continuation decisions and external observations of sandboxed candidate executions. `asscode-policy` owns protected writes, TOML command profiles, and evidence-content rules. `asscode-sandbox` launches processes under Linux namespaces and seccomp. `asscode-store` provides private SQLite handoff, session, and approval persistence.

The compatibility adapter supplies OpenCode lifecycle and tool events to these primitives during regression testing. It is not a dependency of the native Rust CLI. The native supervisor and the full phase-oriented coding loop are currently separate paths; an end-to-end standalone coding workflow remains a milestone.

Planned boundaries, to be implemented before the desktop: authenticated provider transports with fail-closed budget admission; structured tool gateways; a durable phase/run supervisor and owner approval stream over user-only Unix IPC. The desktop should be a client of that service.
