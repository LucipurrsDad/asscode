#!/usr/bin/env bash
set -euo pipefail

if (( $# > 1 )); then
    printf 'Usage: %s [install-root]\n' "${0##*/}" >&2
    exit 2
fi

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
install_root="${1:-"$HOME/.local"}"

cargo install --locked --path "$repo_root/crates/asscode-cli" --root "$install_root"

# Web search for models: SearXNG (free and open source, AGPL-3.0, https://github.com/searxng/searxng) is pulled in as
# a dependency for this user, or updated when already there. It is optional: without it AssCode just does not offer
# web_search/web_fetch. Skip with ASSCODE_NO_WEB_SEARCH=1.
if [[ "${ASSCODE_NO_WEB_SEARCH:-}" == 1 ]]; then
    printf 'Web search (SearXNG) skipped (ASSCODE_NO_WEB_SEARCH=1).\n'
elif ! command -v git >/dev/null || ! command -v python3 >/dev/null; then
    printf 'Web search (SearXNG) not installed: it needs git and python3. Install them and run this again.\n' >&2
elif bash "$repo_root/scripts/install-web-search.sh" >/dev/null; then
    printf 'Web search (SearXNG, AGPL-3.0) installed or updated for AssCode.\n'
else
    printf 'Web search (SearXNG) could not be installed (no internet?); AssCode works without it. Retry: %s\n' \
        "$repo_root/scripts/install-web-search.sh" >&2
fi

# A new binary has no qualified tools: run the MCP tool conformance suite against exactly this build (no model
# calls). Provider CLIs are checked separately with `asscode qualify` (one small request per CLI on your plan).
if "$install_root/bin/asscode" qualify --tools-only >/dev/null; then
    printf 'AssCode tools qualified for this build.\n'
else
    printf 'AssCode tool qualification FAILED; tools stay off. Details: %s qualify --tools-only\n' "$install_root/bin/asscode" >&2
fi
printf 'Check your claude/codex CLI versions before first use (and after every CLI update): asscode qualify\n'
