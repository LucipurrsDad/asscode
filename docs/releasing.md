# Releasing AssCode

The AUR recipe pins a reviewed GitHub commit and the SHA-256 of its downloaded tarball. GitHub binary releases use separate SHA-256 files and GitHub Actions keyless provenance. Neither workflow requires a personal OpenPGP signing key. Publishing to AUR still requires the maintainer's AUR account and SSH authentication. Source verification works without that login.

A checksum detects an unexpected change to the downloaded bytes. It does not identify the author or protect against someone replacing both the recipe and the checksum. Review changes to the repository, recipe and release workflow. Protect the release branch, tags and publishing accounts.

## AUR source preflight

From the repository root run `scripts/aur-publish.sh --check`. It checks `.SRCINFO`, the full commit and download URL, the SHA-256 pin, makepkg verification and the version inside the archive. It exits before the AUR authentication or upload steps.

To select a new source revision, start with an already pushed, reviewed commit. Keep the subsequent packaging change separate. A commit cannot contain the hash of its own archive.

The Mineral Glass build uses `vulkan-icd-loader` and `libstdc++` at runtime and `vulkan-headers`,
`shaderc` and `gcc` at build time. Check that `/usr/share/licenses/asscode/mineral` matches the
pinned source's `crates/asscode-app/assets/mineral` and that the recipe lists the individual
GPL-3.0-only, AGPL-3.0-or-later and MIT terms alongside the workspace license. The hardware Vulkan
driver is optional: the application should also start on the palette fallback.

```bash
revision=$(git rev-parse --verify 'HEAD^{commit}')
archive="asscode-$revision.tar.gz"
curl --fail --location --output "$archive" "https://codeload.github.com/TheAssFoundation/asscode/tar.gz/$revision"
sha256sum "$archive"
```

Compare the extracted contents with `git archive` of the reviewed commit in separate temporary directories. GitHub can regenerate compressed archives. Investigate mismatches before changing a pin. Update `_commit`, `sha256sums`, `pkgver` and `pkgrel` in `packaging/aur/PKGBUILD`. Increase `pkgrel` for another published build of the same version. Regenerate metadata and test the package in a clean Arch environment.

```bash
(cd packaging/aur && makepkg --printsrcinfo > .SRCINFO)
scripts/aur-publish.sh --check
(cd packaging/aur && makepkg --cleanbuild --check)
```

Keep package tests enabled. The mock Ollama test needs permission to bind an ephemeral loopback port. Test installation, upgrade, qualification, desktop launch, the user service, widget and removal on a disposable system. Check that the running window shows `AssCode <pkgver>-<pkgrel>`: the recipe sets `ASSCODE_PACKAGE_VERSION` at build time. Direct Cargo builds and release tarballs use the workspace version.

After owner acceptance only, `scripts/aur-publish.sh` with **no arguments** publishes to AUR. It repeats source verification. It does not run the package or install tests for you.

## Optional Vulkan cross-check

Run `scripts/aur-publish.sh --check-gpu` on a Linux x86_64 machine with a hardware Vulkan compute device, Python 3.10+, `g++`, Vulkan headers and loader, `glslc` and `spirv-val`. It performs the standard source checks first. It compiles the local helper and shader in a temporary directory, then compares the Vulkan SHA-256 result for each regular file, the complete compressed archive and boundary vectors with Python's `hashlib.sha256`. A missing GPU, unsupported input, short result or mismatch fails the optional command. It never publishes.

One invocation processes one message. SHA-256 chains blocks within each message, so large individual files limit parallelism. The optional verifier caps messages at 2 MiB minus 9 bytes, total uncompressed file data at 48 MiB and the batch at 8192 entries including test vectors and the archive. It reads regular files directly from the verified archive in memory. The checksum helper and `spirv-val` are independent of the desktop renderer.

## GitHub releases

Pushing `vX.Y.Z` triggers publication. Use an ordinary version tag on the reviewed release commit containing the updated workflow. The workflow checks the Cargo version, builds the binary tarball, verifies the generated SHA-256 file and requests a keyless GitHub Actions attestation before publishing. Ensure the release notes exist first. No tag is required for AUR source verification.

After downloading the binary tarball and matching checksum, run `sha256sum --check --strict asscode-*.tar.gz.sha256` and `gh attestation verify asscode-*.tar.gz --repo TheAssFoundation/asscode` before installation. The README covers older releases from before the account rename.
