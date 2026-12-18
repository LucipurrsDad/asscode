# SPDX-License-Identifier: GPL-3.0-or-later
"""Tests for unreal-run. Run: python3 -m unittest discover -s unreal-guard/tests -v

The first class works on a made-up process table. The second starts real processes, but under a made-up program name
that no real editor has, so a test can never refuse, close or even see an Unreal Editor running on this machine.
"""
import fcntl
import importlib.util
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "..", "unreal_run.py")
spec = importlib.util.spec_from_file_location("unreal_run", SCRIPT)
unreal_run = importlib.util.module_from_spec(spec)
spec.loader.exec_module(unreal_run)

EDITOR = "/opt/UE-5.6.1/Engine/Binaries/Linux/UnrealEditor"


class Table:
    """A process table laid out like /proc."""

    def __init__(self):
        self.root = tempfile.mkdtemp()
        with open(os.path.join(self.root, "uptime"), "w") as f:
            f.write("1000.00 4000.00\n")

    def add(self, pid, ppid, exe, argv, start=100, comm=None, state="S"):
        base = os.path.join(self.root, str(pid))
        os.makedirs(base)
        comm = comm or os.path.basename(exe or argv[0])[:15]
        fields = [state, str(ppid)] + ["0"] * 17 + [str(start)] + ["0"] * 10
        with open(os.path.join(base, "stat"), "w") as f:
            f.write("%d (%s) %s\n" % (pid, comm, " ".join(fields)))
        with open(os.path.join(base, "cmdline"), "wb") as f:
            f.write(b"".join(a.encode() + b"\0" for a in argv))
        if exe:
            os.symlink(exe, os.path.join(base, "exe"))

    def sessions(self):
        return unreal_run.sessions(unreal_run.snapshot(self.root))

    def close(self):
        shutil.rmtree(self.root, ignore_errors=True)


class ProcessTable(unittest.TestCase):
    def setUp(self):
        self.table = Table()
        self.addCleanup(self.table.close)

    def test_what_counts_as_an_editor(self):
        cases = [
            (EDITOR, ["Game.uproject"], True),
            (EDITOR, [], True),
            (EDITOR, ["Game.uproject", "-RenderOffscreen", "-unattended"], True),
            (EDITOR + "-Linux-DebugGame", ["Game.uproject"], True),
            ("/opt/UE4/Engine/Binaries/Linux/UE4Editor", ["Game.uproject"], True),
            (EDITOR, ["Game.uproject", "-game"], False),
            (EDITOR, ["Game.uproject", "-Game", "-windowed"], False),
            (EDITOR, ["Game.uproject", "-server", "-log"], False),
            (EDITOR, ["Game.uproject", "-run=Cook", "-targetplatform=Linux"], False),
            (EDITOR, ["Game.uproject", "-RUN=DerivedDataCache"], False),
            (EDITOR + "-Cmd", ["Game.uproject"], False),
            ("/opt/UE-5.6.1/Engine/Binaries/Linux/ShaderCompileWorker", [], False),
            ("/usr/bin/python3", ["/home/me/UnrealEditor"], False),
            ("/usr/bin/bash", ["UnrealEditor"], False),
        ]
        for exe, args, expected in cases:
            self.assertEqual(unreal_run.is_editor_command(exe, args), expected, "%s %s" % (exe, args))

    def test_two_editors_started_separately_are_two_sessions_oldest_first(self):
        self.table.add(10, 1, "/usr/bin/konsole", ["konsole"])
        self.table.add(300, 10, EDITOR, [EDITOR, "/p/New.uproject"], start=900)
        self.table.add(200, 10, EDITOR, [EDITOR, "/p/Old.uproject"], start=500)
        self.assertEqual([p.pid for p in self.table.sessions()], [200, 300])

    def test_an_editor_started_by_an_editor_is_the_same_session(self):
        self.table.add(200, 1, EDITOR, [EDITOR, "/p/Old.uproject"], start=500)
        self.table.add(250, 200, "/usr/bin/bash", ["bash", "-c", "relaunch"], start=600)
        self.table.add(260, 250, EDITOR, [EDITOR, "/p/Old.uproject"], start=610)  # restart, or fork before exec
        self.table.add(270, 200, EDITOR, [EDITOR, "/p/Old.uproject", "-game"], start=620)  # standalone play
        self.table.add(280, 200, EDITOR[:-12] + "ShaderCompileWorker", ["ShaderCompileWorker"], start=630)
        self.assertEqual([p.pid for p in self.table.sessions()], [200])

    def test_games_servers_commandlets_and_zombies_are_not_sessions(self):
        self.table.add(200, 1, EDITOR, [EDITOR, "/p/G.uproject", "-game"])
        self.table.add(201, 1, EDITOR, [EDITOR, "/p/G.uproject", "-server"])
        self.table.add(202, 1, EDITOR, [EDITOR, "/p/G.uproject", "-run=Cook"])
        self.table.add(203, 1, EDITOR + "-Cmd", [EDITOR + "-Cmd", "/p/G.uproject"])
        self.table.add(204, 1, EDITOR, [EDITOR, "/p/G.uproject"], state="Z")
        self.assertEqual(self.table.sessions(), [])

    def test_only_this_users_processes_are_looked_at(self):
        self.table.add(200, 1, EDITOR, [EDITOR, "/p/G.uproject"])
        self.assertEqual(unreal_run.snapshot(self.table.root, uid=os.getuid() + 1), {})
        self.assertEqual(len(unreal_run.snapshot(self.table.root)), 1)

    def test_names_with_spaces_and_parentheses_parse(self):
        self.table.add(200, 7, EDITOR, [EDITOR, "/p/G.uproject"], start=321, comm="Game) (Thread")
        process = unreal_run.read_process(self.table.root, 200)
        self.assertEqual((process.ppid, process.start, process.comm), (7, 321, "Game) (Thread"))

    def test_a_rebuilt_binary_and_an_unreadable_one_are_still_editors(self):
        self.table.add(200, 1, EDITOR + " (deleted)", [EDITOR, "/p/A.uproject"], start=1)
        self.table.add(300, 1, None, [EDITOR, "/p/B.uproject"], start=2, comm="UnrealEditor")
        self.assertEqual([p.pid for p in self.table.sessions()], [200, 300])
        self.assertEqual(unreal_run.read_process(self.table.root, 200).exe, EDITOR)

    def test_a_vanished_process_is_skipped(self):
        os.makedirs(os.path.join(self.table.root, "999"))  # no stat: the process ended while we looked
        self.assertEqual(unreal_run.snapshot(self.table.root), {})

    def test_description_names_project_engine_and_who_started_it(self):
        self.table.add(10, 1, "/usr/bin/asscode-desktop", ["asscode-desktop"], comm="asscode-desktop")
        self.table.add(20, 10, "/usr/bin/bash", ["bash", "-c", "exec unreal-run"], comm="bash")
        ticks = os.sysconf("SC_CLK_TCK")
        self.table.add(200, 20, EDITOR, [EDITOR, "/p/ASSMAN/ASSMAN.uproject", "-RenderOffscreen"], start=400 * ticks)
        processes = unreal_run.snapshot(self.table.root)
        info = unreal_run.describe(processes[200], processes, self.table.root)
        self.assertEqual((info["project"], info["engine"], info["launched_from"], info["pid"]),
                         ("ASSMAN", "UE-5.6.1", "asscode-desktop", 200))
        self.assertAlmostEqual(info["started"], time.time() - 600, delta=5)  # uptime 1000 s, started at 400 s
        text = unreal_run.label(info)
        self.assertIn("ASSMAN (engine UE-5.6.1), PID 200, started ", text)
        self.assertTrue(text.endswith("launched from asscode-desktop"))
        self.assertAlmostEqual(unreal_run.age_seconds(processes[200], self.table.root), 600.0)

    def test_description_without_project_or_uptime(self):
        os.remove(os.path.join(self.table.root, "uptime"))
        self.table.add(200, 1, "/x/UnrealEditor", ["/x/UnrealEditor"])
        processes = unreal_run.snapshot(self.table.root)
        info = unreal_run.describe(processes[200], processes, self.table.root)
        self.assertEqual((info["project"], info["engine"], info["started"]), (None, None, None))
        self.assertIsNone(unreal_run.age_seconds(processes[200], self.table.root))
        self.assertEqual(unreal_run.label(info), "an editor with no project, PID 200")


# Runs the script with a program name only this test uses in place of the real editor names.
RUNNER = """
import importlib.util, re, sys
spec = importlib.util.spec_from_file_location("unreal_run", sys.argv[1])
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
module.EDITOR_NAME = re.compile(sys.argv[2])
sys.exit(module.main(["unreal-run"] + sys.argv[3:]))
"""


class RealProcesses(unittest.TestCase):
    def setUp(self):
        shell = shutil.which("sh")
        if not shell or not os.path.isdir("/proc/self"):
            self.skipTest("needs /proc and a shell")
        self.tmp = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.name = "Pretend%dEditor" % os.getpid()
        self.pattern = "^%s$" % re.escape(self.name)
        self.editor = os.path.join(self.tmp, "UE-9.9", "Engine", "Binaries", "Linux", self.name)
        os.makedirs(os.path.dirname(self.editor))
        shutil.copy(os.path.realpath(shell), self.editor)
        probe = subprocess.run([self.editor, "-c", "exit 7"], capture_output=True)
        if probe.returncode != 7:
            self.skipTest("this system's shell cannot run under another name")
        self.notes = os.path.join(self.tmp, "notes")
        notifier = os.path.join(self.tmp, "notify")
        with open(notifier, "w") as f:
            f.write('#!/bin/sh\nprintf "%s\\n" "$@" >> "$NOTES"\n')
        os.chmod(notifier, 0o755)
        runtime = os.path.join(self.tmp, "run")
        os.mkdir(runtime, 0o700)
        self.env = dict(os.environ, UNREAL_RUN_NOTIFY=notifier, NOTES=self.notes, XDG_RUNTIME_DIR=runtime)
        self.env.pop("UNREAL_RUN_MODE", None)
        self.env.pop("UNREAL_RUN_GRACE", None)
        self.started = []
        self.addCleanup(self.stop_all)

    def stop_all(self):
        for process in self.started:
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except OSError:
                pass
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                pass
            if process.stderr:
                process.stderr.close()

    def tool(self, *args):
        return [sys.executable, "-c", RUNNER, SCRIPT, self.pattern, *args]

    def run_tool(self, *args, timeout=60):
        return subprocess.run(self.tool(*args), env=self.env, capture_output=True, text=True, timeout=timeout)

    def editor_args(self, project="ASSMAN", extra=(), script="sleep 120; :"):
        return [self.editor, "-c", script, "editor", "/projects/%s/%s.uproject" % (project, project), *extra]

    def start(self, command):
        process = subprocess.Popen(command, env=self.env, start_new_session=True,
                                   stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
        self.started.append(process)
        return process

    def running(self):
        return json.loads(self.run_tool("status", "--json").stdout)["running"]

    def wait_for(self, check, seconds=20, what="condition"):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            if check():
                return
            time.sleep(0.1)
        self.fail("timed out waiting for " + what)

    def notes_text(self):
        try:
            with open(self.notes) as f:
                return f.read()
        except OSError:
            return ""

    def test_first_launch_runs_and_a_second_is_refused_at_once(self):
        first = self.start(self.tool("--", *self.editor_args("ASSMAN")))
        self.wait_for(lambda: len(self.running()) == 1, what="the first editor")
        began = time.monotonic()
        second = self.run_tool("--", *self.editor_args("Other"))
        self.assertLess(time.monotonic() - began, 15, "a refusal never waits for the running editor")
        self.assertEqual(second.returncode, 75)
        self.assertIn("blocked. An Unreal Editor is already running", second.stderr)
        self.assertIn("ASSMAN (engine UE-9.9), PID %d" % first.pid, second.stderr)
        self.assertIn("Nothing was started", second.stderr)
        notes = self.notes_text()
        self.assertIn("Unreal Editor launch blocked", notes)
        self.assertIn("--urgency=critical", notes)
        self.assertIn("Already open: ASSMAN", notes)
        self.assertIsNone(first.poll(), "the running editor is left alone")
        self.assertEqual([e["project"] for e in self.running()], ["ASSMAN"])

        status = self.run_tool("status")
        self.assertEqual(status.returncode, 1)
        self.assertIn("another launch is refused", status.stdout)

        os.killpg(first.pid, signal.SIGKILL)
        first.wait(timeout=10)
        self.wait_for(lambda: not self.running(), what="the editor to be gone")
        status = self.run_tool("status")
        self.assertEqual((status.returncode, status.stdout.strip()),
                         (0, "No Unreal Editor is running. A launch is allowed."))
        third = self.start(self.tool("--", *self.editor_args("Other")))
        self.wait_for(lambda: [e["project"] for e in self.running()] == ["Other"], what="the next editor")
        self.assertIsNone(third.poll())

    def test_launches_at_the_same_moment_start_exactly_one(self):
        racers = [self.start(self.tool("--", *self.editor_args("Race%d" % i))) for i in range(6)]
        self.wait_for(lambda: sum(p.poll() is not None for p in racers) == 5, what="five launches to be refused")
        time.sleep(1.0)
        codes = sorted(str(p.poll()) for p in racers)
        self.assertEqual(codes, ["75"] * 5 + ["None"], "five were refused, one is running")
        self.assertEqual(len(self.running()), 1)

    def test_a_launch_that_is_starting_blocks_another_and_leaves_nothing_stale(self):
        folder = os.path.join(self.env["XDG_RUNTIME_DIR"], "unreal-run")
        os.makedirs(folder, mode=0o700)
        with open(os.path.join(folder, "launch.lock"), "w") as starting:
            fcntl.flock(starting, fcntl.LOCK_EX)  # another launch is between its look and its start
            refused = self.run_tool("--", *self.editor_args("ASSMAN"))
        self.assertEqual(refused.returncode, 75)
        self.assertIn("Another editor launch is starting at this moment", refused.stderr)
        self.assertIn("Unreal Editor launch blocked", self.notes_text())
        self.assertEqual(self.running(), [])
        # The lock file is still there, held by nobody: the next launch goes ahead.
        editor = self.start(self.tool("--", *self.editor_args("ASSMAN")))
        self.wait_for(lambda: len(self.running()) == 1, what="the editor")
        self.assertIsNone(editor.poll())

    def test_guard_closes_an_editor_started_around_the_launcher(self):
        first = self.start(self.editor_args("ASSMAN"))
        self.wait_for(lambda: len(self.running()) == 1, what="the first editor")
        second = self.start(self.editor_args("Sneaky"))
        self.wait_for(lambda: len(self.running()) == 2, what="the second editor")
        guard = self.run_tool("guard", "--once", "--interval", "0.3")
        self.assertEqual(guard.returncode, 0, guard.stderr)
        second.wait(timeout=20)
        self.assertEqual(second.returncode, -signal.SIGTERM, "the newer editor was asked to end")
        self.assertIsNone(first.poll(), "the older editor is left alone")
        self.assertEqual([e["project"] for e in self.running()], ["ASSMAN"])
        self.assertIn("second editor closed: Sneaky", guard.stdout)
        notes = self.notes_text()
        self.assertIn("Second Unreal Editor closed", notes)
        self.assertIn("Closed: Sneaky (engine UE-9.9), PID %d" % second.pid, notes)
        self.assertIn("Still open: ASSMAN (engine UE-9.9), PID %d" % first.pid, notes)

    def test_running_guard_closes_each_new_second_editor_and_does_not_repeat_itself(self):
        first = self.start(self.editor_args("ASSMAN"))
        self.wait_for(lambda: len(self.running()) == 1, what="the first editor")
        guard = self.start(self.tool("guard", "--interval", "0.2"))
        time.sleep(1.0)
        self.assertIsNone(guard.poll(), "one editor: the guard keeps watching and does nothing")
        self.assertEqual(self.notes_text(), "")
        # Something keeps retrying the same blocked launch: each try is closed, the pop-up is shown once.
        for _ in range(3):
            again = self.start(self.editor_args("Retry"))
            again.wait(timeout=20)
            self.assertEqual(again.returncode, -signal.SIGTERM)
        self.assertEqual(self.notes_text().count("Second Unreal Editor closed"), 1)
        # A different project is news.
        other = self.start(self.editor_args("Different"))
        other.wait(timeout=20)
        self.wait_for(lambda: self.notes_text().count("Second Unreal Editor closed") == 2, what="the second pop-up")
        self.assertIn("Closed: Different", self.notes_text())
        self.assertIsNone(first.poll(), "the first editor was never touched")
        guard.send_signal(signal.SIGTERM)
        self.assertEqual(guard.wait(timeout=10), 0, "the guard stops cleanly when asked")

    def in_process(self):
        """Call the module directly, with the test-only program name, the test notifier and signals put back."""
        from unittest import mock
        for patcher in (mock.patch.object(unreal_run, "EDITOR_NAME", re.compile(self.pattern)),
                        mock.patch.dict(os.environ, self.env)):
            patcher.start()
            self.addCleanup(patcher.stop)
        for sig in (signal.SIGTERM, signal.SIGINT):
            self.addCleanup(signal.signal, sig, signal.getsignal(sig))

    def test_guard_acts_on_the_second_sighting_not_the_first(self):
        # A helper between fork and exec looks like a second editor for an instant. One look must never close it.
        first = self.start(self.editor_args("ASSMAN"))
        self.wait_for(lambda: len(self.running()) == 1, what="the first editor")
        second = self.start(self.editor_args("Second"))
        self.wait_for(lambda: len(self.running()) == 2, what="the second editor")
        self.in_process()
        unreal_run.guard("block", 60.0, 0.05, passes=1)
        time.sleep(0.5)
        self.assertIsNone(second.poll(), "seen once: left alone")
        self.assertEqual(self.notes_text(), "")
        unreal_run.guard("block", 60.0, 0.05, passes=2)
        second.wait(timeout=20)
        self.assertEqual(second.returncode, -signal.SIGTERM, "seen twice: closed")
        self.assertIsNone(first.poll())

    def test_close_signals_only_the_process_that_was_seen(self):
        editor = self.start(self.editor_args("ASSMAN"))
        bystander = self.start(["sh", "-c", "sleep 120; :"])
        self.wait_for(lambda: len(self.running()) == 1, what="the editor")
        self.in_process()
        seen = unreal_run.read_process("/proc", editor.pid)
        # The pid was reused by a later process: same number, different start time.
        self.assertFalse(unreal_run.close(seen._replace(start=seen.start + 1), wait=0.5))
        # The pid now belongs to something that is not an editor.
        other = unreal_run.read_process("/proc", bystander.pid)
        self.assertFalse(unreal_run.close(other, wait=0.5))
        # The process is gone.
        self.assertFalse(unreal_run.close(seen._replace(pid=2 ** 22 - 3), wait=0.5))
        time.sleep(0.3)
        self.assertIsNone(editor.poll(), "the editor was not signalled")
        self.assertIsNone(bystander.poll(), "the bystander was not signalled")
        self.assertTrue(unreal_run.close(seen, wait=5))
        self.assertEqual(editor.wait(timeout=10), -signal.SIGTERM)

    def test_guard_kills_an_editor_that_ignores_the_request(self):
        first = self.start(self.editor_args("ASSMAN"))
        self.wait_for(lambda: len(self.running()) == 1, what="the first editor")
        stubborn = self.start(self.editor_args("Stubborn", script='trap "" TERM; while :; do sleep 1; done'))
        self.wait_for(lambda: len(self.running()) == 2, what="the second editor")
        time.sleep(0.5)  # let the trap be set
        guard = self.run_tool("guard", "--once", "--interval", "0.3")
        self.assertEqual(guard.returncode, 0, guard.stderr)
        stubborn.wait(timeout=20)
        self.assertEqual(stubborn.returncode, -signal.SIGKILL)
        self.assertIsNone(first.poll())

    def test_guard_never_closes_an_editor_past_the_grace_period(self):
        first = self.start(self.editor_args("ASSMAN"))
        self.wait_for(lambda: len(self.running()) == 1, what="the first editor")
        second = self.start(self.editor_args("LongRunning"))
        self.wait_for(lambda: len(self.running()) == 2, what="the second editor")
        guard = self.run_tool("guard", "--once", "--interval", "0.3", "--grace", "0")
        self.assertEqual(guard.returncode, 0, guard.stderr)
        self.assertIsNone(first.poll())
        self.assertIsNone(second.poll(), "an editor that may hold unsaved work is not closed")
        notes = self.notes_text()
        self.assertIn("Two Unreal Editors are running", notes)
        self.assertIn("Open: ASSMAN", notes)
        self.assertIn("Also open: LongRunning", notes)
        self.assertIn("The second was not closed: it has been open too long to close safely", notes)
        self.assertNotIn("Second Unreal Editor closed", notes)

    def test_guard_in_notify_mode_only_tells(self):
        first = self.start(self.editor_args("ASSMAN"))
        self.wait_for(lambda: len(self.running()) == 1, what="the first editor")
        second = self.start(self.editor_args("Second"))
        self.wait_for(lambda: len(self.running()) == 2, what="the second editor")
        env = dict(self.env, UNREAL_RUN_MODE="notify")
        guard = subprocess.run(self.tool("guard", "--once", "--interval", "0.3"), env=env,
                               capture_output=True, text=True, timeout=60)
        self.assertEqual(guard.returncode, 0, guard.stderr)
        self.assertIsNone(first.poll())
        self.assertIsNone(second.poll())
        self.assertIn("the guard is set to notify only", self.notes_text())

    def test_guard_is_silent_with_one_editor_and_its_own_children(self):
        # The editor starts a second process from its own binary (a restart, a helper before exec) and a game.
        inner = '"$0" -c "sleep 120; :" child /projects/ASSMAN/ASSMAN.uproject & ' \
                '"$0" -c "sleep 120; :" game /projects/ASSMAN/ASSMAN.uproject -game & wait'
        parent = self.start([self.editor, "-c", inner, self.editor, "/projects/ASSMAN/ASSMAN.uproject"])

        def children():
            return [p for p in unreal_run.snapshot().values()
                    if p.ppid == parent.pid and os.path.basename(p.exe or "") == self.name]

        self.wait_for(lambda: len(children()) == 2, what="the editor's own processes")
        self.assertEqual([e["pid"] for e in self.running()], [parent.pid])
        guard = self.run_tool("guard", "--once", "--interval", "0.3")
        self.assertEqual(guard.returncode, 0, guard.stderr)
        self.assertEqual(len(children()), 2, "nothing the editor started was closed")
        self.assertIsNone(parent.poll())
        self.assertEqual(self.notes_text(), "")

    def test_games_and_commandlets_do_not_block_an_editor(self):
        game = self.start(self.editor_args("ASSMAN", extra=["-game"]))
        cook = self.start(self.editor_args("ASSMAN", extra=["-run=Cook"]))
        time.sleep(0.5)
        self.assertEqual(self.running(), [])
        editor = self.start(self.tool("--", *self.editor_args("ASSMAN")))
        self.wait_for(lambda: len(self.running()) == 1, what="the editor")
        guard = self.run_tool("guard", "--once", "--interval", "0.3")
        self.assertEqual(guard.returncode, 0, guard.stderr)
        self.assertTrue(all(p.poll() is None for p in (game, cook, editor)))
        self.assertEqual(self.notes_text(), "")

    def test_other_programs_pass_straight_through(self):
        self.start(self.editor_args("ASSMAN"))
        self.wait_for(lambda: len(self.running()) == 1, what="the editor")
        echo = self.run_tool("--", "sh", "-c", "echo built; exit 3")
        self.assertEqual((echo.returncode, echo.stdout), (3, "built\n"))
        cook = self.run_tool("--", self.editor, "-c", "echo cooked", "editor", "/p/G.uproject", "-run=Cook")
        self.assertEqual((cook.returncode, cook.stdout), (0, "cooked\n"))
        missing = self.run_tool("--", os.path.join(self.tmp, "no-such-program"))
        self.assertEqual(missing.returncode, 127)
        self.assertIn("could not start", missing.stderr)

    def test_usage_errors(self):
        for args in (["frobnicate"], ["--"], ["status", "--loud"], ["guard", "--mode", "kill"],
                     ["guard", "--grace", "soon"], ["guard", "--interval", "0"], ["guard", "--what"], []):
            self.assertEqual(self.run_tool(*args).returncode, 2, args)
        self.assertEqual(self.run_tool("--version").stdout, "unreal-run %s\n" % unreal_run.VERSION)
        self.assertIn("one Unreal Editor at a time", self.run_tool("--help").stdout)


if __name__ == "__main__":
    unittest.main()
