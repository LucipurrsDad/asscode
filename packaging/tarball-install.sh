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

command -v bwrap >/dev/null || printf 'Note: bwrap (bubblewrap) is missing; AssCode needs it for its sandbox.\n' >&2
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
if "$prefix/bin/asscode" qualify --tools-only >/dev/null; then
    printf 'AssCode tools qualified for this build.\n'
else
    printf 'Tool qualification failed; tools stay off. Details: %s/bin/asscode qualify --tools-only\n' "$prefix" >&2
fi
printf 'Next: sign in to the claude / codex CLIs you use, then run: asscode qualify\n'
printf 'Optional web search for models: %s/share/asscode/install-web-search.sh\n' "$prefix"
