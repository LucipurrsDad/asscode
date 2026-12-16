#!/usr/bin/env bash
set -euo pipefail

if (( $# > 1 )); then
    printf 'Usage: %s [install-root]\n' "${0##*/}" >&2
    exit 2
fi

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
install_root="${1:-"$HOME/.local"}"
if (( $# )); then
    data_root="$install_root/share"
else
    data_root="${XDG_DATA_HOME:-"$HOME/.local/share"}"
fi
mkdir -p -- "$install_root"
install_root="$(cd -- "$install_root" && pwd -P)"
if [[ "$install_root" == *[!a-zA-Z0-9_./\ -]* ]]; then
    printf 'Install root contains characters unsupported by this desktop launcher.\n' >&2
    exit 2
fi

cargo install --locked --path "$repo_root/crates/asscode-app" --root "$install_root"
install -Dm644 "$repo_root/LICENSE" "$data_root/licenses/asscode/LICENSE"
cp -r "$repo_root/crates/asscode-app/assets/mineral" "$data_root/licenses/asscode/"
icon=org.asscode.Desktop
install -Dm644 -- "$repo_root/crates/asscode-app/assets/asscode.svg" \
    "$data_root/icons/hicolor/scalable/apps/$icon.svg"
mkdir -p -- "$data_root/applications"
launcher="$(mktemp --suffix=.desktop "$data_root/applications/.asscode.XXXXXX")"
trap 'rm -f -- "$launcher"' EXIT
cat > "$launcher" <<EOF
[Desktop Entry]
Version=1.0
Type=Application
Name=AssCode
Comment=Local coding-agent workspace
Exec="$install_root/bin/asscode-desktop"
Icon=$icon
Terminal=false
Categories=Development;
StartupNotify=true
EOF
chmod 644 "$launcher"
if command -v desktop-file-validate >/dev/null; then
    desktop-file-validate "$launcher"
fi
mv -f -- "$launcher" "$data_root/applications/$icon.desktop"
printf 'AssCode desktop installed: %s\n' "$data_root/applications/$icon.desktop"
