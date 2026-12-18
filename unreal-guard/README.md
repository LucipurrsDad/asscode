# unreal-run: one Unreal Editor at a time

Two Unreal Editors on one machine fight over the GPU, the shader workers and the shared caches, and the loser
tends to freeze without a word. `unreal-run` makes "one editor at a time" a rule for everything that runs as you:
your own launches, a terminal, a desktop icon and any agent.

- A launch through `unreal-run --` is refused **at once** when an editor is already running. It never waits. You
  get a desktop notification and exit status 75, and nothing is started.
- A launch that goes around it (the binary started by hand or by a tool) is closed by the guard service within
  about two seconds, while it is still starting, with a notification that names both editors.
- An editor that has been open longer than a minute is **never** closed, because it may hold unsaved work. The
  guard then only tells you that two are running.

The rule is read from the process table, not from a lock file, so there is nothing that can go stale and block a
launch when no editor is running.

## Install

```sh
unreal-guard/install.sh             # for this user, no root; run again to update
unreal-guard/install.sh --uninstall
```

This puts `unreal-run` in `~/.local/bin` and starts `unreal-run-guard.service` now and at every login. It needs
`python3`; notifications need `notify-send` (libnotify).

## Use

```sh
unreal-run status          # exit 0: no editor, a launch is allowed; exit 1: one is running (it is named)
unreal-run status --json
unreal-run -- /opt/unreal-engine/Engine/Binaries/Linux/UnrealEditor "$HOME/Projects/MyGame/MyGame.uproject"
```

Put `unreal-run --` in front of whatever starts the editor: a `.desktop` entry, a shell alias, an agent's rule.
Any other program is passed straight through, so builds and cooks can use the same prefix.

A refusal looks like this, in the terminal and as a notification:

```text
unreal-run: blocked. An Unreal Editor is already running:
  MyGame (engine unreal-engine), PID 4321, started 14:02, launched from konsole
Only one editor may run at a time. Close it, then launch again. Nothing was started.
```

## What counts as an editor

A process of yours whose executable is named `UnrealEditor` (or `UE4Editor`, or a `-Linux-DebugGame` style
variant) and that was not started with `-game`, `-server` or `-run=`. A headless editor (`-RenderOffscreen`,
`-unattended`, `-nullrhi`, an automation run) counts: it is an editor and uses the same caches.

These never count and are never closed: `UnrealEditor-Cmd`, commandlets such as a cook, standalone and server
processes, `ShaderCompileWorker`, and every process an editor started itself (a restart, play in a new process).

## The guard service

```sh
systemctl --user status unreal-run-guard
journalctl --user -u unreal-run-guard        # what it closed or reported, and why
systemctl --user edit unreal-run-guard       # change the two settings below
```

| Setting | Default | Meaning |
| --- | --- | --- |
| `UNREAL_RUN_MODE` | `block` | `notify` reports a second editor and closes nothing |
| `UNREAL_RUN_GRACE` | `60` | Seconds after its start during which a second editor may be closed |

When two editors start around the launcher, the one that started first stays. The other gets a request to end
and, if it is still there five seconds later, is ended. If something keeps retrying a blocked launch, every try
is closed and logged, but the same notification is shown at most once in 30 seconds.

To run two editors on purpose, stop the guard (`systemctl --user stop unreal-run-guard`) and start the second
binary directly. That is deliberate and visible; there is no flag that waives the rule.

## Limits

- It covers the processes of one user. Another user's editor is not seen.
- A project that builds its own editor binary under another name is not recognised.
- A launch around `unreal-run` does start; it runs for up to about two seconds before the guard closes it.
  Only a launch through `unreal-run --` is stopped before anything starts.
- Inside a sandbox with its own process table, `unreal-run` cannot see an editor on the host. Run it on the host
  (in AssCode: **Commands on my desktop**). The guard service runs on the host and sees both.
- If you already use another guard, for example `~/.config/agent-rules/bin/unreal-run`, the two do not conflict:
  this one holds nothing another tool could wait for. To have a single rule, make that path a link to this
  `unreal-run`, after checking that nothing else reads the old guard's lock.

## Tests

```sh
python3 -m unittest discover -s unreal-guard/tests -v
```

The tests use a made-up process table, and real processes under a program name no editor has, so they can never
refuse or close an Unreal Editor that is running on the machine.
