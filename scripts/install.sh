#!/usr/bin/env bash
set -euo pipefail

if (( $# > 1 )); then
    printf 'Usage: %s [install-root]\n' "${0##*/}" >&2
    exit 2
fi

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
install_root="${1:-"$HOME/.local"}"

exec cargo install --locked --path "$repo_root/crates/asscode-cli" --root "$install_root"
