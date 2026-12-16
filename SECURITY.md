# Security

Trust is split between the operator, the harness, and model-authored code. Model content is untrusted even when it is valid JSON or exits zero. The operator owns policy, command approvals, expected case outputs, and trusted evidence collection.

Linux jobs run without host writes or sockets. Selected input files are opened by name without following links, copied into sealed descriptors, and mounted read-only. A file's link count is not a reason to refuse it: the command gets the sealed copy, and writes replace one name, so a file's other hard-linked names keep their contents. No project `.git`, home, keyring, or evidence directory is passed into candidate sandboxes. Scratch is private and capacity-bounded.

The compatibility adapter is a test surface and should not be installed into a live OpenCode project. Gameplay receipt validation does not collect real Unreal evidence by itself. Host command escalation, multi-user remote access, and remote model execution are outside the current tested surface.

Report suspected bypasses privately to the maintainer. Include the commit, the policy boundary affected, and a small disposable reproducer. Avoid including credentials or production conversation contents.
