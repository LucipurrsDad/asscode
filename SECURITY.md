# Security

Trust is split between the operator, the harness, and model-authored code. Model content is untrusted even when it is valid JSON or exits zero. The operator owns policy, command approvals, expected case outputs, and trusted evidence collection.

Candidate executions and registered commands use the Linux sandbox. Selected input files are opened by name without following links, copied into sealed descriptors, and mounted read-only. No project `.git`, home, keyring, or evidence directory is passed into candidate sandboxes. Scratch is private and capacity-bounded.

Ordinary Bash uses workspace overlays. The owner can enable network and GPU access. Copy-back and file tools enforce path rules and checkpoint accepted file changes. These rules are name-based: a differently named hard link in a shared folder is visible even if another name is hidden. A write replaces just the selected name. File tools resolve symbolic links and check the destination.

Secret-looking names and configured MCP header files are hidden by default. With **Let sandbox programs use secret-looking files**, file tools may list their names but still withhold their contents. The explicit `hidden` list remains in force. Programs can read and print anything they can access. Command output, including background logs, is not a secret filter.

**Commands on my desktop** is a separate, persistent opt-in for all chats and jobs. With it enabled, `bash` calls specifying `desktop: true` run as the owner without filesystem, network, process or session isolation. Desktop commands can change protected files, settings, audit data and other host state. AssCode cannot enforce folder rules, guarantee the integrity of evidence, or undo those changes. Process-group cancellation is best effort; programs that leave the group can outlive the command. Switching the setting off affects new commands. The owner's own MCP servers also act outside the sandbox and Undo.

The compatibility adapter is a test surface and should not be installed into a live OpenCode project. Gameplay receipt validation does not collect real Unreal evidence by itself. Multi-user remote access and remote model execution are outside the current tested surface.

Report suspected bypasses privately to the maintainer. Include the commit, the policy boundary affected, and a small disposable reproducer. Avoid including credentials or production conversation contents.
