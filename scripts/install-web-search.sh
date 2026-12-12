#!/usr/bin/env bash
# Installs (or updates) SearXNG for AssCode's web_search tool, for this user only, in
# ${XDG_DATA_HOME:-~/.local/share}/asscode/searxng. SearXNG (https://github.com/searxng/searxng) is AGPL-3.0 and is
# not part of AssCode; AssCode runs it as a library for one search at a time (no server, no open port).
# Needs git and python3 (uv is used when present). Run `asscode qualify` afterwards; the desktop does that for you.
set -euo pipefail
base="${XDG_DATA_HOME:-$HOME/.local/share}/asscode/searxng"
mkdir -p -- "$base"
cd -- "$base"
echo "Getting SearXNG…"
if [ -d src/.git ]; then
    git -C src pull --ff-only --quiet
else
    git clone --quiet --depth 1 https://github.com/searxng/searxng.git src
fi
echo "Preparing its Python environment…"
if command -v uv >/dev/null 2>&1; then
    [ -x venv/bin/python ] || uv venv --quiet venv
    install() { uv pip install --quiet --python venv/bin/python "$@"; }
else
    [ -x venv/bin/python ] || python3 -m venv venv
    venv/bin/python -m pip install --quiet --upgrade pip
    install() { venv/bin/python -m pip install --quiet "$@"; }
fi
install setuptools wheel
install -r src/requirements.txt
install --no-build-isolation -e src
if [ ! -f settings.yml ]; then
    umask 077
    key="$(head -c 32 /dev/urandom | base64 | tr -d '/+=')"
    printf 'use_default_settings: true\nserver:\n  secret_key: "%s"\n  limiter: false\n  public_instance: false\nsearch:\n  formats: [json]\n' "$key" > settings.yml
fi
venv/bin/python -c "import searx.search" >/dev/null
echo "SearXNG is ready in $base"
