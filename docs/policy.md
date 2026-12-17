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

`run_command` takes only names registered in the profile. Propose a required command, review the exact argv, then approve or deny it through the operator channel. Approvals are single-use and bound to the profile revision. Unknown names fail closed. The separate `bash` tool defaults to a sandboxed workspace overlay. A Bash call with `desktop: true` requires **Commands on my desktop** and runs with the owner's host access, outside the policy's folder restrictions and Undo. Saved recipes grant no permissions. See [tool settings](tools.md#settings-desktop-settings-page-all-off-by-default).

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

Declare `kind: "gameplay"` in a native queue task, with a `gameplay` contract containing `workspace`, `feature`, `production_map`, `actors`, `runtime_checks`, and `regression_checks`. The task stays blocked for evidence after its implementation steps finish. A trusted operator or collector attaches its bundle with `asscode queue gameplay-evidence STORE TASK REPORT`; the report must be outside the workspace. Compute `workspace_revision` as SHA-256 of the full `git rev-parse --verify HEAD` object ID, with its trailing newline removed. The queue verifies the clean committed workspace and all six receipts before review, and repeats verification at approval.
