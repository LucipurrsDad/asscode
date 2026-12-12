#!/usr/bin/env bash
set -euo pipefail

if (( $# > 1 )); then
    printf 'Usage: %s [install-root]\n' "${0##*/}" >&2
    exit 2
fi

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
install_root="${1:-"$HOME/.local"}"

cargo install --locked --path "$repo_root/crates/asscode-cli" --root "$install_root"

# A new binary has no qualified tools: run the MCP tool conformance suite against exactly this build (no model
# calls). Provider CLIs are checked separately with `asscode qualify` (one small request per CLI on your plan).
if "$install_root/bin/asscode" qualify --tools-only >/dev/null; then
    printf 'AssCode tools qualified for this build.\n'
else
    printf 'AssCode tool qualification FAILED; tools stay off. Details: %s qualify --tools-only\n' "$install_root/bin/asscode" >&2
fi
printf 'Check your claude/codex CLI versions before first use (and after every CLI update): asscode qualify\n'
