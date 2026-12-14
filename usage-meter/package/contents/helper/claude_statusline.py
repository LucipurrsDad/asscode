#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Claude Code status-line command that shares plan limits with Usage Meter.

Claude Code passes session data to its status-line command on stdin. For
Pro, Max and Ultra subscriptions that includes `rate_limits`: the share of the
5-hour and 7-day windows already used and when each resets. This script copies
only those numbers to $XDG_RUNTIME_DIR/usage-meter/limits-claude.json (0600)
and prints a one-line summary for the status line. It reads nothing else,
sends nothing anywhere and never sees a token.

Enable it yourself in ~/.claude/settings.json:

  "statusLine": {"type": "command", "command": "python3 /path/to/claude_statusline.py"}
"""
import json
import os
import sys
import time


def main():
    try:
        data = json.load(sys.stdin)
    except ValueError:
        return 0
    limits = data.get("rate_limits")
    windows = {}
    if isinstance(limits, dict):
        for key in ("five_hour", "seven_day"):
            window = limits.get(key)
            if isinstance(window, dict) and isinstance(window.get("used_percentage"), (int, float)):
                windows[key] = {"used_percentage": float(window["used_percentage"]),
                                "resets_at": window.get("resets_at")}
    base = os.environ.get("XDG_RUNTIME_DIR")
    if base and os.path.isdir(base) and windows:
        directory = os.path.join(base, "usage-meter")
        os.makedirs(directory, mode=0o700, exist_ok=True)
        path = os.path.join(directory, "limits-claude.json")
        fd = os.open(path + ".tmp", os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(fd, "w") as f:
            json.dump({"tool": "claude", "source": "Claude Code status line (rate_limits)",
                       "updated": time.time(), "windows": windows}, f)
        os.replace(path + ".tmp", path)
    parts = []
    if "five_hour" in windows:
        parts.append("5h %d%% left" % round(100 - windows["five_hour"]["used_percentage"]))
    if "seven_day" in windows:
        parts.append("week %d%% left" % round(100 - windows["seven_day"]["used_percentage"]))
    model = (data.get("model") or {}).get("display_name") or ""
    print(" · ".join([p for p in [model] + parts if p]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
