# Decisions

- **License:** GPL-3.0-or-later. The full GPL v3 text is in `LICENSE`.
- **Policy:** TOML for versioned operator-owned profiles. JSON receipts are the machine interface.
- **Sandbox:** Bubblewrap namespaces, read-only sealed snapshots, and a native-architecture seccomp filter. A separate harness tool mediates intentional workspace edits.
- **Evidence:** the trusted controller, not code under test, compares actual results against expected values and records test counts. Gameplay gates have distinct receipts bound to the same workspace and build.
- **Desktop:** GTK 4 with Rust bindings, as requested. The window requests `ext-background-effect-v1` on its GTK-owned Wayland surface. KDE Mineral Glass supplies the optical material, and AssCode supplies matching palettes, text contrast, and opacity controls. No shader code or compositor settings are changed by the app.
- **Packaging:** AUR plus a tarball first. Flatpak is deferred until its sandbox interaction has been validated.
- **Repository visibility:** private during initial development because public visibility was not specified.
