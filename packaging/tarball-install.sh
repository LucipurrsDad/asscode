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
install -Dm644 "$here/LICENSE" "$data/licenses/asscode/LICENSE"
cp -r "$here/share/licenses/asscode/mineral" "$data/licenses/asscode/"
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
printf 'Open it, sign in to Claude or Codex under Settings, and send a message: the first one for each provider runs a\nshort safety check inside the app.\n'
printf 'Optional web search for models: %s/share/asscode/install-web-search.sh\n' "$prefix"
