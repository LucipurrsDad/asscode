#!/usr/bin/env bash
# Build this checkout on the side and prove shared context on this machine (docs/context.md):
#   1. what each app's rule finds here, and whether a phrase from a real session of each app is found again;
#   2. `asscode qualify` with the Claude and Codex CLIs (one small request on each plan; --no-plans skips them).
# With --open it runs `asscode qualify` on this build and, only when that passes, opens its window with a throwaway
# store to try a live chat; otherwise it lists what failed and opens nothing. When the window closes,
# live.json lists which files each turn was given and which tools ran (no text), and the store is deleted.
# The installed AssCode is left alone: the qualification record and the store used here are private copies, and the
# build goes to its own folder. The report holds paths, counts and yes/no answers, never text from a session.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/.."
qualify=()
open=
case "${1:-}" in
    "") ;;
    --no-plans) qualify=(--tools-only) ;;
    --open) open=1 ;;
    *) echo "usage: $0 [--no-plans | --open]" >&2; exit 2 ;;
esac
out="$PWD/target/shared-context"
mkdir -p "$out"
CARGO_TARGET_DIR="$out/build" cargo build --locked --release -p asscode-cli ${open:+-p asscode-app}
exe="$out/build/release/asscode"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -m 700 "$work/store" "$work/data" "$work/data/asscode"

# AssCode's own Codex sign-in and the web search helper are shared with the installed app; the record is not.
real="${XDG_DATA_HOME:-"$HOME/.local/share"}/asscode"
for part in codex searxng; do
    if [ -d "$real/$part" ]; then ln -s "$real/$part" "$work/data/asscode/$part"; fi
done

if [ -n "$open" ]; then
    # The same record the window will read, made by the same binary it will run.
    XDG_DATA_HOME="$work/data" "$exe" qualify || true
    record="$work/data/asscode/qualification.json"
    if [ -f "$record" ]; then cp "$record" "$out/qualification.json"; fi
    if ! python3 - "$record" "$exe" <<'PY'
import hashlib, json, sys
from pathlib import Path

record, exe = map(Path, sys.argv[1:])
faults = []
try:
    proven = json.loads(record.read_text())
except (OSError, ValueError) as error:
    proven, faults = {}, [f"no usable result from asscode qualify: {error}"]
if proven:
    if proven["binary"] != hashlib.sha256(exe.read_bytes()).hexdigest():
        faults.append("the result is for another build")
    clis = proven.get("clis", {})
    reports = {"protocol": proven["protocol"]["cases"]}
    reports.update((tool, report["cases"]) for tool, report in proven["tools"].items())
    for name, cli in clis.items():
        if not cli["passed"] or not cli["tools_through_mcp"]:
            reports[f"{name} CLI {cli['version']}"] = cli["checks"]
    for name, cases in reports.items():
        for case in cases:
            if not case["passed"]:
                faults.append(f"{name}: {case['name']}\n    {' '.join(case['detail'].split())[:400]}")
    if not proven["protocol"]["passed"] or not proven["tools"]:
        faults.append("AssCode's tool server did not pass")
    if not clis:
        faults.append("neither the Claude nor the Codex CLI could be checked (the reason is in the list above)")
if faults:
    print("\nNOT opened. What failed:")
    for fault in faults:
        print(f"  - {fault}")
    sys.exit(1)
print(f"\nPassed with: {', '.join(f'{name} {cli["version"]}' for name, cli in clis.items())}")
PY
    then exit 1; fi
    echo "Opening the test window (a separate one; its chats and settings are deleted when you close it)."
    XDG_DATA_HOME="$work/data" "$out/build/release/asscode-desktop" --store "$work/store" || true
    "$exe" stop "$work/store" >/dev/null 2>&1 || true
    python3 - "$work/store" "$out/live.json" <<'PY'
import json, sys
from pathlib import Path

store, report = map(Path, sys.argv[1:])
turns = []
for turn in sorted(store.glob("chats/*/turns/*"), key=lambda path: path.stat().st_mtime):
    chat = turn.parent.parent
    entry = {"provider": json.loads((chat / "chat.json").read_text())["provider"], "turn": turn.name}
    messages = [json.loads(line) for line in (chat / "messages.jsonl").read_text().splitlines()]
    entry["outcome"] = [m["role"] for m in messages if str(m.get("turn")) == turn.name][1:]
    if (turn / "context.json").is_file():
        entry["given"] = json.loads((turn / "context.json").read_text())
    if (turn / "tools.jsonl").is_file():
        calls = [json.loads(line) for line in (turn / "tools.jsonl").read_text().splitlines()]
        entry["tools"] = [[c["tool"], (c.get("args") or {}).get("action"), c["verdict"]] for c in calls]
    turns.append(entry)
report.write_text(json.dumps(turns, indent=1))
print(f"{len(turns)} chat turn(s) summarised in {report}")
PY
    exit 0
fi

python3 - "$exe" "$work/store" "$out/sources.json" <<'PY'
import json, re, subprocess, sys
from pathlib import Path

exe, store, report = sys.argv[1:]


def run(*args):
    return json.loads(subprocess.run([exe, "context", store, *args], check=True, capture_output=True, text=True).stdout)


def said(entry, kind):
    """What the owner or the model said in one line of a session file."""
    if kind == "claude-code":
        if entry.get("type") not in ("user", "assistant"):
            return ""
        content = (entry.get("message") or {}).get("content")
    else:
        payload = entry.get("payload") or {}
        if payload.get("type") != "message" or payload.get("role") != "assistant":
            return ""
        content = payload.get("content")
    if isinstance(content, str):
        return content
    return " ".join(b.get("text", "") for b in content or [] if b.get("type") in ("text", "output_text"))


def phrase(folder, kind):
    files = sorted(Path(folder).rglob("*.jsonl"), key=lambda p: p.stat().st_mtime, reverse=True)
    for path in files[:200]:
        with open(path, errors="replace") as lines:
            for line in lines:
                try:
                    found = re.search(r"[A-Za-z]{4,}(?: [A-Za-z]{3,}){5}", said(json.loads(line), kind))
                except (ValueError, AttributeError):
                    continue
                if found:
                    return found[0]
    return None


views = run()
for view in views:
    run("on", view["id"])
for view in views:
    view.pop("enabled")
    folder = {"claude-code": "projects", "codex": "sessions"}.get(view["id"])
    if folder and view["found"]:
        words = phrase(Path(view["folder"]) / folder, view["id"])
        if words:
            result = run("search", words)
            view["known_phrase_found"] = any(hit["source"] == view["name"] for hit in result["hits"])
            view["search_notes"] = len(result["notes"])
    print(f"{view['name']}: " + (
        f"{len(view['instructions'])} instruction, {view['memory']} memory or agent, {view['history']} history file(s)"
        + (f"; known phrase found again: {'yes' if view['known_phrase_found'] else 'NO'}" if "known_phrase_found" in view else "")
        if view["found"] else "not on this machine"))
    for note in view["notes"][:5]:
        print(f"  not read: {note}")
Path(report).write_text(json.dumps(views, indent=1))
PY

XDG_DATA_HOME="$work/data" "$exe" qualify "${qualify[@]}" || echo "qualify did not finish cleanly; see above" >&2
if [ -f "$work/data/asscode/qualification.json" ]; then
    cp "$work/data/asscode/qualification.json" "$out/qualification.json"
fi
echo
echo "Report: $out/sources.json and qualification.json"
