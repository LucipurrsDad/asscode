# Milestone progress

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
