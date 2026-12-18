#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""unreal-run: one Unreal Editor at a time, for everything that runs as this user.

    unreal-run -- /path/to/UnrealEditor Project.uproject [args...]   start the editor, or refuse
    unreal-run status [--json]                                       is an editor running?
    unreal-run guard [--mode block|notify] [--grace SECONDS]         the service that enforces the rule

The rule is decided from the process table, never from a lock file that can go stale: an editor is running exactly
when a process of this user has an Unreal Editor binary as its executable. A launch through `unreal-run --` is
refused at once (it never waits) with a desktop notification and exit status 75. A launch that goes around it, such
as the binary started by hand or by a tool, is caught by `unreal-run guard`, which closes the newer editor while it
is still starting and says so in a notification. An editor that has been open longer than the grace period is never
closed: then the guard only tells you that two are running.

What counts as an editor: an executable named UnrealEditor (or UE4Editor, or a -Linux-Debug style variant) that was
not started with -game, -server or -run=. What does not: UnrealEditor-Cmd, commandlets, standalone or server
processes, ShaderCompileWorker and every process an editor started itself.
"""
import errno
import fcntl
import json
import os
import re
import select
import shlex
import signal
import stat
import subprocess
import sys
import time
from typing import NamedTuple, Optional

VERSION = "1.0"
BLOCKED = 75  # EX_TEMPFAIL: try again when the running editor is closed
REPEAT_AFTER = 30.0  # seconds before the guard shows the same notification again
EDITOR_NAME = re.compile(r"^(UnrealEditor|UE4Editor)(-Linux-[A-Za-z]+)?$")
# Started from the editor binary but not an editor session: a game, a dedicated server, a commandlet.
NOT_AN_EDITOR = re.compile(r"^-(game|server|run=.*)$", re.IGNORECASE)
# Launchers and shells that say nothing about who started an editor.
PLUMBING = {"sh", "bash", "zsh", "fish", "dash", "env", "sudo", "python", "python3", "systemd", "unreal-run", "nohup"}


class Process(NamedTuple):
    pid: int
    ppid: int
    start: int  # clock ticks since boot
    state: str
    comm: str
    exe: Optional[str]
    argv: tuple


def read_process(proc, pid):
    """One process of the table, or None when it is gone or not readable."""
    base = os.path.join(proc, str(pid))
    try:
        with open(os.path.join(base, "stat"), "rb") as f:
            stat = f.read().decode("utf-8", "replace")
        # The command name is in parentheses and may itself contain spaces and parentheses.
        left, right = stat.index("("), stat.rindex(")")
        fields = stat[right + 2:].split()
        state, ppid, start = fields[0], int(fields[1]), int(fields[19])
        with open(os.path.join(base, "cmdline"), "rb") as f:
            raw = f.read()
    except (OSError, ValueError, IndexError):
        return None
    try:
        exe = os.readlink(os.path.join(base, "exe"))
        if exe.endswith(" (deleted)"):  # the binary was rebuilt while the editor runs
            exe = exe[: -len(" (deleted)")]
    except OSError:
        exe = None
    argv = tuple(part.decode("utf-8", "replace") for part in raw.split(b"\0") if part)
    return Process(pid, ppid, start, state, stat[left + 1:right], exe, argv)


def snapshot(proc="/proc", uid=None):
    """Every process of this user, by pid."""
    uid = os.getuid() if uid is None else uid
    found = {}
    try:
        names = os.listdir(proc)
    except OSError:
        return found
    for name in names:
        if not name.isdigit():
            continue
        try:
            if os.stat(os.path.join(proc, name)).st_uid != uid:
                continue
        except OSError:
            continue
        process = read_process(proc, int(name))
        if process:
            found[process.pid] = process
    return found


def is_editor_command(program, args):
    """Whether this program name and these arguments start an editor session."""
    if not EDITOR_NAME.match(os.path.basename(program or "")):
        return False
    return not any(NOT_AN_EDITOR.match(arg) for arg in args)


def is_editor(process):
    if process.state == "Z":
        return False
    program = process.exe or (process.argv[0] if process.argv else "")
    return is_editor_command(program, process.argv[1:])


def sessions(processes):
    """The editors that were started on their own, oldest first. An editor started by another editor (a restart, or
    the moment between fork and exec of a helper) belongs to that editor."""
    roots = []
    for process in processes.values():
        if not is_editor(process):
            continue
        parent, seen = processes.get(process.ppid), set()
        while parent and parent.pid not in seen and not is_editor(parent):
            seen.add(parent.pid)
            parent = processes.get(parent.ppid)
        if not parent or parent.pid in seen:
            roots.append(process)
    return sorted(roots, key=lambda p: (p.start, p.pid))


def age_seconds(process, proc="/proc"):
    """How long the process has run, or None when the table does not say."""
    try:
        with open(os.path.join(proc, "uptime")) as f:
            uptime = float(f.read().split()[0])
        return max(0.0, uptime - process.start / os.sysconf("SC_CLK_TCK"))
    except (OSError, ValueError, IndexError):
        return None


def describe(process, processes, proc="/proc"):
    """What a person needs to recognise an editor: project, engine, pid, when and from where it was started."""
    project = next((os.path.splitext(os.path.basename(a))[0] for a in process.argv[1:]
                    if a.lower().endswith(".uproject")), None)
    engine = None
    parts = (process.exe or "").split("/")
    if "Engine" in parts[:-1] and parts.index("Engine") > 0:
        engine = parts[parts.index("Engine") - 1] or None
    origin, parent, hops = None, processes.get(process.ppid), 0
    while parent and hops < 8:
        if parent.comm not in PLUMBING:
            origin = parent.comm
            break
        parent, hops = processes.get(parent.ppid), hops + 1
    age = age_seconds(process, proc)
    return {"pid": process.pid, "project": project, "engine": engine, "launched_from": origin,
            "started": None if age is None else int(time.time() - age), "exe": process.exe}


def label(info):
    """One line for a message: 'ASSMAN (engine UE-5.6.1), PID 4321, started 14:02, launched from konsole'."""
    text = info["project"] or "an editor with no project"
    if info["engine"]:
        text += " (engine %s)" % info["engine"]
    text += ", PID %d" % info["pid"]
    if info["started"]:
        text += ", started %s" % time.strftime("%H:%M", time.localtime(info["started"]))
    if info["launched_from"]:
        text += ", launched from %s" % info["launched_from"]
    return text


def notify(title, body):
    """A desktop notification. Without a notification service the message still goes to stderr or the journal."""
    command = shlex.split(os.environ.get("UNREAL_RUN_NOTIFY") or "notify-send")
    try:
        subprocess.run([*command, "--app-name=Unreal one-editor rule", "--urgency=critical",
                        "--icon=dialog-warning", title, body],
                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
        return True
    except (OSError, subprocess.SubprocessError):
        return False


def say(text):
    print("unreal-run: " + text, file=sys.stderr, flush=True)


def launch_lock():
    """An open file to lock for the moment of a launch, or None when no private place for it exists."""
    base = os.environ.get("XDG_RUNTIME_DIR") or "/run/user/%d" % os.getuid()
    if not os.path.isdir(base):
        base = "/tmp"
    path = os.path.join(base, "unreal-run-%d" % os.getuid() if base == "/tmp" else "unreal-run")
    try:
        os.makedirs(path, mode=0o700, exist_ok=True)
        found = os.lstat(path)
        # Someone else's folder (or a link) under a shared /tmp is not a place to coordinate our launches.
        if not stat.S_ISDIR(found.st_mode) or found.st_uid != os.getuid() or found.st_mode & 0o022:
            return None
        return os.open(os.path.join(path, "launch.lock"),
                       os.O_RDWR | os.O_CREAT | os.O_CLOEXEC | os.O_NOFOLLOW, 0o600)
    except OSError:
        return None


def launch(command, proc="/proc"):
    """Start the command, unless it would be a second editor."""
    if is_editor_command(command[0], command[1:]):
        # Two launches at the same moment: only one may look and start. The lock is held for that moment only and
        # goes away with exec, so nothing is left behind that could go stale. A busy lock is never waited for.
        lock = launch_lock()
        try:
            if lock is not None:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            say("blocked. Another editor launch is starting at this moment. Nothing was started.")
            notify("Unreal Editor launch blocked", "Another editor launch is starting at this moment.")
            return BLOCKED
        except OSError:
            pass  # no lock on this filesystem: the guard still catches a double start
        processes = snapshot(proc)
        running = sessions(processes)
        if running:
            first = label(describe(running[0], processes, proc))
            say("blocked. An Unreal Editor is already running:\n  %s\n"
                "Only one editor may run at a time. Close it, then launch again. Nothing was started." % first)
            notify("Unreal Editor launch blocked",
                   "Already open: %s.\nClose it before starting another editor." % first)
            return BLOCKED
    try:
        os.execvp(command[0], command)
    except OSError as error:
        say("could not start %s: %s" % (command[0], error.strerror))
        return 127 if error.errno == errno.ENOENT else 126


def status(as_json, proc="/proc"):
    processes = snapshot(proc)
    running = [describe(p, processes, proc) for p in sessions(processes)]
    if as_json:
        print(json.dumps({"running": running, "version": VERSION}))
    elif not running:
        print("No Unreal Editor is running. A launch is allowed.")
    else:
        print("An Unreal Editor is running; another launch is refused:" if len(running) == 1
              else "%d Unreal Editors are running:" % len(running))
        for info in running:
            print("  " + label(info))
    return 1 if running else 0


def close(process, proc="/proc", wait=5.0):
    """Ask one process to end, then end it. The signal goes to exactly the process that was seen, never to a later
    process that got the same pid."""
    try:
        handle = os.pidfd_open(process.pid)
    except (AttributeError, OSError):
        handle = None
    try:
        now = read_process(proc, process.pid)
        if not now or now.start != process.start or not is_editor(now):
            return False

        def send(sig):
            if handle is not None:
                signal.pidfd_send_signal(handle, sig)
            else:
                os.kill(process.pid, sig)

        def gone(seconds):
            if handle is not None:
                return bool(select.select([handle], [], [], seconds)[0])
            deadline = time.monotonic() + seconds
            while time.monotonic() < deadline:
                current = read_process(proc, process.pid)
                if not current or current.start != process.start or current.state == "Z":
                    return True
                time.sleep(0.1)
            return False

        send(signal.SIGTERM)
        if not gone(wait):
            send(signal.SIGKILL)
            gone(wait)
        return True
    except OSError:
        return False
    finally:
        if handle is not None:
            os.close(handle)


def guard(mode="block", grace=60.0, interval=1.0, passes=None, proc="/proc"):
    """Enforce the rule on launches that did not come through `unreal-run --`."""
    stop = []
    for sig in (signal.SIGTERM, signal.SIGINT):
        signal.signal(sig, lambda *_: stop.append(True))
    print("unreal-run guard %s: one Unreal Editor at a time (%s, grace %g s)" % (VERSION, mode, grace), flush=True)
    sighted, handled, told = set(), set(), {}

    def tell(title, body, about):
        """A pop-up, unless the same thing was said in the last 30 seconds (something retrying a blocked launch)."""
        now = time.monotonic()
        if now - told.get((title, about), -1e9) < REPEAT_AFTER:
            print("same notification as a moment ago, not shown again: " + title, flush=True)
            return
        for old in [key for key, at in told.items() if now - at >= REPEAT_AFTER]:
            del told[old]
        told[(title, about)] = now
        notify(title, body)

    while not stop:
        processes = snapshot(proc)
        roots = sessions(processes)
        extras = {(p.pid, p.start): p for p in roots[1:]}
        for key, extra in extras.items():
            # Act on the second sighting. A helper between fork and exec looks like an editor for an instant.
            if key not in sighted or key in handled:
                continue
            handled.add(key)
            kept, other = describe(roots[0], processes, proc), describe(extra, processes, proc)
            first, second, about = label(kept), label(other), (kept["pid"], other["project"], other["exe"])
            age = age_seconds(extra, proc)
            if mode != "block":
                why = "the guard is set to notify only"
            elif age is None:
                why = "its start time could not be read"
            elif age > grace:
                why = "it has been open too long to close safely"
            elif close(extra, proc):
                print("second editor closed: %s; the first is %s" % (second, first), flush=True)
                tell("Second Unreal Editor closed",
                     "Closed: %s.\nStill open: %s.\nOnly one editor may run at a time." % (second, first), about)
                continue
            else:
                why = "it could not be closed"
            print("two editors are running: %s; and %s. Not closed: %s" % (first, second, why), flush=True)
            tell("Two Unreal Editors are running",
                 "Open: %s.\nAlso open: %s.\nThe second was not closed: %s. Close one of them."
                 % (first, second, why), about)
        sighted = set(extras)
        handled &= sighted
        if passes is not None:
            passes -= 1
            if passes <= 0:
                break
        time.sleep(interval)
    return 0


def main(argv):
    args = argv[1:]
    if not args or args[0] in ("-h", "--help", "help"):
        print(__doc__.strip())
        return 0 if args else 2
    if args[0] == "--version":
        print("unreal-run " + VERSION)
        return 0
    if args[0] == "status":
        extra = [a for a in args[1:] if a != "--json"]
        if extra:
            say("status takes only --json")
            return 2
        return status("--json" in args[1:])
    if args[0] == "guard":
        options = {"mode": os.environ.get("UNREAL_RUN_MODE") or "block",
                   "grace": os.environ.get("UNREAL_RUN_GRACE") or "60", "interval": "1", "passes": None}
        rest = args[1:]
        while rest:
            flag = rest.pop(0)
            if flag == "--once":  # two looks, one interval apart, then stop
                options["passes"] = 2
            elif flag in ("--mode", "--grace", "--interval") and rest:
                options[flag[2:]] = rest.pop(0)
            else:
                say("guard: unknown option %s" % flag)
                return 2
        try:
            grace, interval = float(options["grace"]), float(options["interval"])
        except ValueError:
            say("guard: --grace and --interval take seconds")
            return 2
        if options["mode"] not in ("block", "notify") or grace < 0 or interval <= 0:
            say("guard: --mode is block or notify; --grace is 0 or more; --interval is more than 0")
            return 2
        return guard(options["mode"], grace, interval, options["passes"])
    if args[0] == "--":
        args = args[1:]
    elif "/" not in args[0]:
        say("unknown command %s. To start a program: unreal-run -- PROGRAM [ARGS...]" % args[0])
        return 2
    if not args:
        say("nothing to start. Usage: unreal-run -- PROGRAM [ARGS...]")
        return 2
    return launch(args)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
