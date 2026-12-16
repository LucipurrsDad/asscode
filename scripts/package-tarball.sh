#!/usr/bin/env bash
# Build the release tarball: asscode-VERSION-x86_64-linux.tar.gz (+ .sha256) in OUTDIR.
# Usage: scripts/package-tarball.sh [OUTDIR]   (default: dist/; the version comes from Cargo.toml)
set -euo pipefail
repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
out="${1:-"$repo_root/dist"}"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$repo_root/Cargo.toml" | head -1)"
[[ -n "$version" ]] || { echo "no version in Cargo.toml" >&2; exit 1; }
name="asscode-$version-x86_64-linux"

cd "$repo_root"
cargo build --locked --release -p asscode-cli -p asscode-app
stage="$(mktemp -d)"
trap 'rm -rf -- "$stage"' EXIT
root="$stage/$name"
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/asscode" "$root/bin/asscode"
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/asscode-desktop" "$root/bin/asscode-desktop"
install -Dm644 crates/asscode-app/assets/asscode.svg "$root/share/icons/hicolor/scalable/apps/org.asscode.Desktop.svg"
install -Dm755 scripts/install-web-search.sh "$root/share/asscode/install-web-search.sh"
install -Dm755 packaging/tarball-install.sh "$root/install.sh"
install -Dm644 LICENSE "$root/LICENSE"
mkdir -p "$root/share/licenses/asscode"
cp -r crates/asscode-app/assets/mineral "$root/share/licenses/asscode/"
install -Dm644 README.md "$root/README.md"
cp -r docs "$root/docs"

mkdir -p "$out"
# Reproducible archive: fixed owner, order and times (the commit's time).
mtime="$(git log -1 --format=%cI 2>/dev/null || date -u +%FT%TZ)"
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="$mtime" -C "$stage" -czf "$out/$name.tar.gz" "$name"
(cd "$out" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
printf '%s\n' "$out/$name.tar.gz"
