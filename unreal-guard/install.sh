#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Install unreal-run and its guard service for this user. No root. Run it again to update.
#   install.sh              install, then start the guard now and at every login
#   install.sh --no-start   install the files only
#   install.sh --uninstall  stop the guard and remove the files
set -euo pipefail

here="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
bin="${XDG_BIN_HOME:-$HOME/.local/bin}"
units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
unit=unreal-run-guard.service
mode="${1:-}"

case "$mode" in
    ""|--no-start|--uninstall) ;;
    *) printf 'Usage: %s [--no-start|--uninstall]\n' "${0##*/}" >&2; exit 2 ;;
esac
if (( $# > 1 )); then
    printf 'Usage: %s [--no-start|--uninstall]\n' "${0##*/}" >&2
    exit 2
fi

# The user's service manager, when this session has one.
have_manager() { command -v systemctl >/dev/null && systemctl --user show-environment >/dev/null 2>&1; }

if [[ "$mode" == --uninstall ]]; then
    if have_manager; then
        systemctl --user disable --now "$unit" >/dev/null 2>&1 || true
    fi
    rm -f -- "$bin/unreal-run" "$units/$unit"
    if have_manager; then
        systemctl --user daemon-reload
    fi
    printf 'unreal-run and its guard are removed. The one-editor rule is no longer enforced.\n'
    exit 0
fi

command -v python3 >/dev/null || { printf 'unreal-run needs python3.\n' >&2; exit 1; }
install -Dm755 "$here/unreal_run.py" "$bin/unreal-run"
install -Dm644 "$here/$unit" "$units/$unit"
printf 'Installed %s and %s\n' "$bin/unreal-run" "$units/$unit"

command -v notify-send >/dev/null \
    || printf 'Note: notify-send (libnotify) is not installed. Refusals are printed and logged, with no pop-up.\n' >&2
case ":$PATH:" in
    *":$bin:"*) ;;
    *) printf 'Note: %s is not on your PATH. Call the launcher as %s\n' "$bin" "$bin/unreal-run" >&2 ;;
esac

if [[ "$mode" == --no-start ]]; then
    printf 'The guard was not started. Start it with: systemctl --user enable --now %s\n' "$unit"
elif have_manager; then
    systemctl --user daemon-reload
    systemctl --user enable "$unit" >/dev/null
    systemctl --user restart "$unit"
    if systemctl --user is-active --quiet "$unit"; then
        printf 'The guard is running and starts at every login.\n'
    else
        printf 'The guard did not start. See: systemctl --user status %s\n' "$unit" >&2
        exit 1
    fi
else
    printf 'No user service manager in this session, so the guard was not started.\n' >&2
    printf 'Launches through unreal-run are still refused; a launch around it is not caught until the guard runs.\n' >&2
fi
