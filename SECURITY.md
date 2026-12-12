# Security

Trust is split between the operator, the harness, and model-authored code. Model content is untrusted even when it is valid JSON or exits zero. The operator owns policy, command approvals, expected case outputs, and trusted evidence collection.

Linux jobs run without host writes or sockets. Selected input files are opened without following links, checked for hard links, copied into sealed descriptors, and mounted read-only. No project `.git`, home, keyring, or evidence directory is passed into candidate sandboxes. Scratch is private and capacity-bounded.

The compatibility adapter is a test surface and should not be installed into a live OpenCode project. Gameplay receipt validation does not collect real Unreal evidence by itself. Host command escalation, multi-user remote access, and remote model execution are outside the current tested surface.

Report suspected bypasses privately to the maintainer. Include the commit, the policy boundary affected, and a small disposable reproducer. Avoid including credentials or production conversation contents.
