# Usage Meter

A Plasma 6 widget that shows AI coding-tool token usage, system load and AMD GPU
detail in one pane. On the desktop it draws the mineralGL glass pane and follows
the active mineralGL material; in a panel it is a compact strip with a popup.


Built and tested on CachyOS with Plasma 6.8.4, Qt 6.12.1, Python 3.14 and a
Radeon RX 9070 XT (amdgpu).

## What it reads

Everything comes from local files. A value that cannot be read is shown as
"unavailable" with the reason in its tooltip; nothing is estimated.

| Section | Source |
| --- | --- |
| Claude Code tokens | `~/.claude/projects/**/*.jsonl`: `message.usage`, `message.model`, `timestamp`, `sessionId` of assistant lines |
| OpenCode tokens | `~/.local/share/opencode/opencode.db`, table `session_message`: token counts, provider/model id, timestamps |
| CPU, load | `/proc/stat`, `/proc/loadavg` |
| RAM, swap | `/proc/meminfo` |
| CPU temperature | hwmon sensor named `k10temp` (label `Tctl`), found by name |
| Disk | `statvfs` of `/` and `/home` |
| Network | `/sys/class/net/*/statistics/{rx,tx}_bytes` of interfaces that are up |
| GPU | `/sys/class/drm/cardN/device/`: `gpu_busy_percent`, `mem_info_vram_*`, `mem_info_gtt_*`, and its hwmon directory (power, clocks, temperatures, fan, voltage, matched by label) |
| Per-app VRAM | `drm-memory-vram` and `drm-engine-gfx` in `/proc/<pid>/fdinfo/*` of your own processes, one count per `drm-client-id` |

The discrete GPU is the amdgpu device with the most dedicated VRAM; `card0` is
never assumed.

The headline GPU meter and graph show nvtop-style **effective load**: GPU
busy percentage multiplied by power draw divided by the current power cap
(or the default cap if the current cap is unavailable). **GPU busy** is
still listed separately on the GPU tab. Effective load is unavailable
when a required sensor is missing.

### Token counts

- Windows: rolling 5 hours, today (since local midnight) and rolling 7 days.
- Columns: uncached input, output (including reasoning), cache read, cache write.
- OpenCode stores reasoning tokens apart from output; they are added to output
  here so both tools mean the same thing.
- When OpenCode runs Claude models through the Claude Code SDK, the same request
  is logged by both tools. Each tool's row shows its own log; the "All tools"
  row counts such requests once.

### Remaining plan limits

Off by default. With **Query remaining plan limits** on, the
helper asks Anthropic how much of each Claude plan window is used and shows
"5 h left" and "Week left" with reset countdowns. To do that it reads your
Claude login token from `~/.claude/.credentials.json` every 5 minutes and sends
it to `api.anthropic.com` over HTTPS, the way Claude Code's own usage screen
does. The token goes nowhere else and is never stored, shown or logged, and it
is never refreshed or rewritten. The endpoint is undocumented, so it can stop
working; then the rows read "unavailable" with the reason.

The same answer also lists limits scoped to one model. Claude Fable has its own
weekly limit there, shown as "Claude Fable · Week left" under the Claude rows.
When the answer has no Fable scope, the row reads "Claude Fable · limit
unavailable"; it is never estimated from token counts. The compact view shows
the lowest of the Claude limits.

For ChatGPT the same setting uses the documented route: the helper runs
`codex app-server` (the Codex CLI, signed in once with `codex login`) and calls
`account/rateLimits/read`. Codex does the signing-in and the network request,
so the helper never sees that token. Windows are named by the length the
service reports (a plan may have only a weekly window), never assumed. Only
read methods are called. If the Codex CLI is missing or signed out, the widget
falls back to what OpenCode's records show: whether the last ChatGPT request
hit the usage limit.

Right-click the widget and choose **Refresh plan limits now** to refresh
without waiting. A failed refresh keeps the last answer, marked stale.

Without the setting you can still get Claude's numbers the documented way:
point Claude Code's `statusLine` at `contents/helper/claude_statusline.py`. It
only updates while Claude Code runs in a terminal.

You can also set your own 5-hour token budget to get a bar on the compact
view; it is labeled as your budget, not a plan limit.

## Privacy

The guarantees below hold with the default settings. One setting, off by
default, changes them; see [Remaining plan limits](#remaining-plan-limits).

- **No network.** The helper opens no socket and no port. It writes one JSON
  snapshot to `$XDG_RUNTIME_DIR/usage-meter/state.json` (directory `0700`, file
  `0600`), which the widget reads with `cat`.
- **No secrets.** Only token counts, model ids, session ids and timestamps are
  taken from AI tool logs. Message text, credentials and process command lines
  are never stored, shown or logged. The OpenCode query selects the token
  fields by name; the tables that hold credentials are never queried.
- **Read-only.** Claude Code logs are opened for reading. The OpenCode database
  is opened with SQLite `mode=ro` and `query_only`, and the connection is closed
  after each query. As for any SQLite reader of a WAL database, read locks are
  taken in the `-shm` file; the database and its WAL are never written.

## Install

```sh
kpackagetool6 --type Plasma/Applet --install package
# later:
kpackagetool6 --type Plasma/Applet --upgrade package
systemctl --user restart plasma-plasmashell.service   # load the new QML
```

Then add "Usage Meter" to the desktop or a panel. It needs `python3` (standard
library only). The glass pane needs the mineralGL QML module (`org.mineralgl`);
without it the widget uses the standard Plasma background.

Uninstall:

```sh
kpackagetool6 --type Plasma/Applet --remove local.usagemeter
```

## Settings

- **General:** sections to show, tools to include, minutes a session counts as
  active, your own 5-hour token budget, polling intervals, units.
- **Appearance:** glass pane on or off, corner radius, live wallpaper
  refraction, text shadow, warning thresholds for VRAM and temperatures, warning
  color.

## How it runs

The widget starts `contents/helper/usage_meter_helper.py --daemon` through the
Plasma `executable` data engine. The helper samples CPU, memory, network and GPU
every second, per-app VRAM and disk every 5 seconds and AI usage every 45
seconds, and only re-reads AI logs that changed. It exits when the widget is
removed or plasmashell stops. Two widgets share one helper.

Run it by hand to see the data:

```sh
python3 package/contents/helper/usage_meter_helper.py --once | python3 -m json.tool
```

## License

GPL-3.0-or-later.
