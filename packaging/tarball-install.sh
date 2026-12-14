#!/usr/bin/env bash
# Install AssCode from this release folder.
# Usage: ./install.sh [PREFIX]   (default ~/.local; binaries in PREFIX/bin, launcher and icon for this user)
set -euo pipefail
here="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
prefix="${1:-"$HOME/.local"}"
mkdir -p -- "$prefix/bin"
prefix="$(cd -- "$prefix" && pwd -P)"
if [[ "$prefix" == *[!a-zA-Z0-9_./\ -]* ]]; then
    printf 'The install folder contains characters the desktop launcher cannot hold.\n' >&2
    exit 2
fi
if (( $# )); then data="$prefix/share"; else data="${XDG_DATA_HOME:-"$HOME/.local/share"}"; fi

if ! command -v bwrap >/dev/null; then
    printf 'Note: bwrap (bubblewrap) is missing; AssCode needs it for its sandbox.\n' >&2
else
    bwrap_version="$(bwrap --version | awk '{print $2}')"
    if [ "$(printf '%s\n0.11\n' "$bwrap_version" | sort -V | head -1)" != 0.11 ]; then
        printf 'Note: bubblewrap %s is older than 0.11; the bash tools (bash, bash_job) need 0.11 and stay off.\n' "$bwrap_version" >&2
    fi
fi
[ -x /usr/bin/git ] || printf 'Note: git (/usr/bin/git) is missing; AssCode needs it, and its tools stay off until it is installed.\n' >&2
install -m755 "$here/bin/asscode" "$here/bin/asscode-desktop" "$prefix/bin/"
install -Dm644 "$here/share/icons/hicolor/scalable/apps/org.asscode.Desktop.svg" \
    "$data/icons/hicolor/scalable/apps/org.asscode.Desktop.svg"
install -Dm755 "$here/share/asscode/install-web-search.sh" "$prefix/share/asscode/install-web-search.sh"
mkdir -p -- "$data/applications"
cat > "$data/applications/org.asscode.Desktop.desktop" <<EOF
[Desktop Entry]
Version=1.0
Type=Application
Name=AssCode
Comment=Local coding-agent workspace
Exec="$prefix/bin/asscode-desktop"
Icon=org.asscode.Desktop
Terminal=false
Categories=Development;
StartupNotify=true
EOF
printf 'AssCode installed in %s/bin.\n' "$prefix"
report="$("$prefix/bin/asscode" qualify --tools-only 2>/dev/null || true)"
off="$(printf '%s' "$report" | grep -o '"[a-z_]*":false' | cut -d'"' -f2 | grep -v -x -e protocol | paste -sd, - || true)"
if [ -z "$report" ]; then
    printf 'Tool qualification could not run; tools stay off. Details: %s/bin/asscode qualify --tools-only\n' "$prefix" >&2
elif [ -n "$off" ]; then
    printf 'AssCode tools qualified, except (off, they failed their checks here): %s. Details: %s/bin/asscode qualify --tools-only\n' "$off" "$prefix" >&2
else
    printf 'AssCode tools qualified for this build.\n'
fi
printf ':: Checking your claude / codex CLIs (asscode qualify; one small request on each plan you are signed in to)\n'
if ! "$prefix/bin/asscode" qualify; then
    printf 'Some checks failed or a CLI is not signed in yet; what failed stays off. Sign in, then run: asscode qualify\n' >&2
fi
printf 'Optional web search for models: %s/share/asscode/install-web-search.sh\n' "$prefix"
