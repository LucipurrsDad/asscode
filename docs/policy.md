# Operator policy

Store profiles outside the model's workspace. `version = 1` selects the current TOML layout:

```toml
version = 1
workspace = "/absolute/path/to/project"
protected = ["AGENTS.md", "Engine/Patches"]

[commands.inspect]
program = "/usr/bin/cat"
args = ["/workspace/src/lib.rs"]
inputs = ["src/lib.rs"]
timeout_ms = 2000
approval = "routine"

[commands.review]
program = "/usr/bin/printf"
args = ["review"]
inputs = []
timeout_ms = 1000
approval = "required"
```

Only named commands are available through a profile. Propose a required command, review the exact argv, then approve or deny it through the operator channel. Approvals are single-use and bound to the profile revision. Unknown commands fail closed. Approval does not remove kernel confinement. The current release does not run host package, driver or kernel updates.

## Mandatory gameplay gates

Each receipt has its own ID. All evidence is tied to the audited workspace revision.

| Gate | Required evidence |
| --- | --- |
| Implementation | Existing code and asset artifacts. |
| Compilation | Successful build exit status and build log. |
| Integration | Named production actors on the real production map reference the implementation from that build. |
| Activation | The feature is observed enabled in a production gameplay run. |
| Runtime verification | Required behavior checks pass in that same run with attached evidence. |
| Regression | Named existing-behavior checks pass in production gameplay on the same build; a separate gameplay run is allowed. |

The rule rejects editor-preview receipts, stale builds or workspace revisions, an activation/runtime run mismatch, missing or failed checks, reused gate IDs, and evidence files with invalid digests. Authoritative evidence must come from a trusted gameplay collector; the contract test uses synthetic receipts and proves policy behavior only.
