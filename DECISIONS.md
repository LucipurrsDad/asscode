# Decisions

- **License:** GPL-3.0-or-later. The full GPL v3 text is in `LICENSE`.
- **Policy:** TOML for versioned operator-owned profiles. JSON receipts are the machine interface.
- **Sandbox:** Bubblewrap namespaces, read-only sealed snapshots, and a native-architecture seccomp filter. A separate harness tool mediates intentional workspace edits.
- **Evidence:** the trusted controller, not code under test, compares actual results against expected values and records test counts. Gameplay gates have distinct receipts bound to the same workspace and build.
- **Desktop:** Slint is the initial choice for the native Rust desktop. Its Linux backend can target Wayland and has a compositor-managed window path. Mineral Glass/translucency, memory, and terminal/diff performance must be measured before committing the app to that choice.
- **Packaging:** AUR plus a tarball first. Flatpak is deferred until its sandbox interaction has been validated.
- **Repository visibility:** private during initial development because public visibility was not specified.
