// SPDX-License-Identifier: GPL-3.0-or-later
pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasma5support as P5Support
import org.kde.kirigami as Kirigami

PlasmoidItem {
    id: root

    readonly property var cfg: Plasmoid.configuration

    // ---- Data -----------------------------------------------------------
    // Latest helper snapshot, or null while the helper is not delivering.
    property var snap: null
    property int lastSeq: -1
    property int misses: 0
    property double lastRestart: 0
    property double clock: Date.now() / 1000

    readonly property var sys: snap ? snap.system : null
    readonly property var gpu: snap && snap.gpu && snap.gpu.present && snap.gpu.present.ok ? snap.gpu : null
    readonly property var ai: snap && snap.ai && snap.ai.ok ? snap.ai : null
    // Plan limits are on when this widget asks for them or the writing helper
    // (for example AssCode's login service) already queries them.
    readonly property bool limitsOn: cfg.liveLimits || (snap !== null && snap.live_limits === true)

    // In-memory history for the sparklines (never written anywhere).
    readonly property int historyLength: 180
    property var cpuHist: []
    property var gpuHist: []
    property var vramHist: []

    readonly property string helperPath: Qt.resolvedUrl("../helper/usage_meter_helper.py").toString().replace(/^file:\/\//, "")
    readonly property string statePath: "\"$XDG_RUNTIME_DIR/usage-meter/state.json\""
    readonly property real fastSeconds: Math.max(0.5, cfg.fastIntervalMs / 1000)
    readonly property string helperCommand: {
        const tools = []
        if (cfg.toolClaude) tools.push("claude")
        if (cfg.toolOpencode) tools.push("opencode")
        if (cfg.toolCodex) tools.push("codex")
        let cmd = "exec python3 " + shellQuote(helperPath) + " --daemon"
            + " --fast " + fastSeconds
            + " --slow " + Math.max(1, cfg.slowIntervalS)
            + " --ai " + Math.max(10, cfg.aiIntervalS)
            + " --active-minutes " + Math.max(1, cfg.activeMinutes)
            + " --tools " + shellQuote(tools.join(","))
        if (!cfg.showAi || tools.length === 0) cmd += " --no-ai"
        else if (cfg.liveLimits) cmd += " --live-limits"
        if (!cfg.showGpu) cmd += " --no-gpu"
        return cmd
    }

    function shellQuote(text) {
        return "'" + String(text).replace(/'/g, "'\\''") + "'"
    }

    // The helper runs as one long-lived process and writes its snapshot to a
    // private file under $XDG_RUNTIME_DIR; nothing listens on a socket.
    P5Support.DataSource {
        id: helper
        engine: "executable"
        connectedSources: [root.helperCommand]
        interval: 0
    }

    P5Support.DataSource {
        id: reader
        engine: "executable"
        connectedSources: ["cat " + root.statePath + " 2>/dev/null"]
        interval: Math.round(root.fastSeconds * 1000)
        onNewData: (source, data) => root.consume(data["stdout"])
    }

    // One-shot commands: currently only the request for a limits refresh.
    P5Support.DataSource {
        id: runner
        engine: "executable"
        onNewData: (source, data) => disconnectSource(source)
    }
    function refreshLimits() {
        runner.connectSource("touch \"$XDG_RUNTIME_DIR/usage-meter/refresh\" # " + Date.now())
    }
    Plasmoid.contextualActions: [
        PlasmaCore.Action {
            text: qsTr("Refresh plan limits now")
            icon.name: "view-refresh"
            visible: root.limitsOn && root.cfg.showAi
            onTriggered: root.refreshLimits()
        }
    ]

    function consume(text) {
        clock = Date.now() / 1000
        let next = null
        if (text && text.length > 2) {
            try { next = JSON.parse(text) } catch (e) { next = null }
        }
        const stale = !next || next.seq === lastSeq || clock - next.ts > Math.max(6, fastSeconds * 5)
        if (stale) {
            misses += 1
            if (misses * fastSeconds >= 6) {
                snap = null
                restartHelper()
            }
            return
        }
        misses = 0
        lastSeq = next.seq
        snap = next
        cpuHist = pushSample(cpuHist, val(next.system.cpu.total))
        gpuHist = pushSample(gpuHist, val(next.gpu.effective_load))
        const used = next.gpu.vram_used ? val(next.gpu.vram_used) : null
        const total = next.gpu.vram_total ? val(next.gpu.vram_total) : null
        vramHist = pushSample(vramHist, used !== null && total ? 100 * used / total : null)
    }

    function pushSample(list, value) {
        const out = list.length >= historyLength ? list.slice(list.length - historyLength + 1) : list.slice()
        out.push(value)
        return out
    }

    function restartHelper() {
        if (clock - lastRestart < 15) return
        lastRestart = clock
        helper.connectedSources = []
        Qt.callLater(() => { helper.connectedSources = [root.helperCommand] })
    }

    // ---- Metric access and formatting ------------------------------------
    function val(metric) { return metric && metric.ok ? metric.v : null }
    function has(metric) { return !!(metric && metric.ok) }
    function tip(metric) {
        if (!snap) return qsTr("The helper is not running or has not reported yet.")
        if (!metric) return qsTr("Not reported by the helper.")
        return metric.ok ? qsTr("Source: %1").arg(metric.src)
                         : qsTr("Unavailable: %1\nSource: %2").arg(metric.why || "?").arg(metric.src)
    }

    function fmtTokens(n) {
        if (n === null || n === undefined) return "—"
        const a = Math.abs(n)
        if (a >= 1e9) return (n / 1e9).toFixed(2) + "B"
        if (a >= 1e6) return (n / 1e6).toFixed(a >= 1e8 ? 0 : 1) + "M"
        if (a >= 1e3) return (n / 1e3).toFixed(a >= 1e5 ? 0 : 1) + "k"
        return String(n)
    }
    function fmtBytes(n, digits) {
        if (n === null || n === undefined) return "—"
        const base = cfg.binaryUnits ? 1024 : 1000
        const units = cfg.binaryUnits ? ["B", "KiB", "MiB", "GiB", "TiB"] : ["B", "kB", "MB", "GB", "TB"]
        let i = 0
        let v = n
        while (v >= base && i < units.length - 1) { v /= base; i += 1 }
        return v.toFixed(digits !== undefined ? digits : (v >= 100 || i === 0 ? 0 : 1)) + " " + units[i]
    }
    function fmtRate(bytesPerSecond) {
        if (bytesPerSecond === null || bytesPerSecond === undefined) return "—"
        if (cfg.netBits) {
            let v = bytesPerSecond * 8
            const units = ["bit/s", "kbit/s", "Mbit/s", "Gbit/s"]
            let i = 0
            while (v >= 1000 && i < units.length - 1) { v /= 1000; i += 1 }
            return v.toFixed(v >= 100 || i === 0 ? 0 : 1) + " " + units[i]
        }
        return fmtBytes(bytesPerSecond) + "/s"
    }
    function fmtTemp(celsius) {
        if (celsius === null || celsius === undefined) return "—"
        return cfg.fahrenheit ? Math.round(celsius * 9 / 5 + 32) + " °F" : Math.round(celsius) + " °C"
    }
    function fmtPct(v) { return v === null || v === undefined ? "—" : Math.round(v) + "%" }
    function fmtAgo(ts) {
        if (!ts) return qsTr("never")
        const s = Math.max(0, clock - ts)
        if (s < 60) return qsTr("just now")
        if (s < 3600) return qsTr("%1 min ago").arg(Math.floor(s / 60))
        if (s < 86400) return qsTr("%1 h ago").arg(Math.floor(s / 3600))
        return qsTr("%1 d ago").arg(Math.floor(s / 86400))
    }
    function fmtUntil(ts) {
        if (!ts) return qsTr("reset time not reported")
        const s = Math.max(0, ts - clock)
        if (s < 3600) return qsTr("resets in %1 min").arg(Math.max(1, Math.round(s / 60)))
        if (s < 172800) return qsTr("resets in %1 h %2 min").arg(Math.floor(s / 3600)).arg(Math.floor(s % 3600 / 60))
        return qsTr("resets in %1 d %2 h").arg(Math.floor(s / 86400)).arg(Math.floor(s % 86400 / 3600))
    }
    function fmtClock(ts) {
        return ts ? Qt.formatDateTime(new Date(ts * 1000), "ddd d MMM, hh:mm") : qsTr("not reported")
    }
    function inOut(bucket) { return bucket ? bucket.input + bucket.output : null }

    // ---- Derived values used by more than one view -----------------------
    readonly property var cpuPct: sys ? val(sys.cpu.total) : null
    readonly property var gpuPct: gpu ? val(gpu.effective_load) : null
    readonly property var vramUsed: gpu ? val(gpu.vram_used) : null
    readonly property var vramTotal: gpu ? val(gpu.vram_total) : null
    readonly property var vramPct: vramUsed !== null && vramTotal ? 100 * vramUsed / vramTotal : null
    readonly property var ai5h: ai ? inOut(ai.combined.h5) : null
    readonly property bool vramWarn: vramPct !== null && vramPct >= cfg.vramWarnPct
    readonly property bool gpuTempWarn: gpu !== null && val(gpu.temp_junction) !== null && val(gpu.temp_junction) >= cfg.gpuTempWarn
    readonly property bool cpuTempWarn: sys !== null && val(sys.cpu_temp) !== null && val(sys.cpu_temp) >= cfg.cpuTempWarn

    // ---- Look: follow mineralGL when its QML module is installed -----------
    readonly property bool onDesktop: Plasmoid.formFactor === PlasmaCore.Types.Planar
    Loader { id: mineral; source: "MineralColors.qml" }
    readonly property bool mineralAvailable: mineral.status === Loader.Ready
    readonly property bool glass: cfg.useGlass && mineralAvailable && onDesktop
    readonly property var mineralColors: mineral.item

    // Ink for content drawn on the desktop glass pane; the same rule the
    // other mineralGL widgets use, so Adaptive Contrast is respected.
    readonly property color glassInk: mineralColors && mineralColors.useMaterialPalette
        ? mineralColors.foreground : Kirigami.Theme.textColor
    readonly property bool adaptiveContrast: !!(mineralColors && mineralColors.useMaterialPalette)
    readonly property color warnColor: cfg.warnColor

    function accent(section, lightInk) {
        if (section === "ai") return lightInk ? "#ffd27d" : "#8a5a0a"
        if (section === "gpu") return lightInk ? "#bf9dff" : "#653d94"
        if (section === "ram") return lightInk ? "#91ebca" : "#1f6c58"
        return lightInk ? "#75d2ff" : "#125d82"
    }

    Plasmoid.backgroundHints: glass ? PlasmaCore.Types.NoBackground : PlasmaCore.Types.DefaultBackground
    Plasmoid.icon: "utilities-system-monitor"
    toolTipMainText: qsTr("Usage Meter")
    toolTipSubText: snap
        ? qsTr("AI 5 h: %1 tokens · CPU %2 · GPU eff. %3 · VRAM %4")
            .arg(ai5h !== null ? fmtTokens(ai5h) : qsTr("unavailable")).arg(fmtPct(cpuPct))
            .arg(gpuPct !== null ? fmtPct(gpuPct) : qsTr("unavailable"))
            .arg(vramUsed !== null ? fmtBytes(vramUsed) : qsTr("unavailable"))
        : qsTr("Helper not running")

    switchWidth: Kirigami.Units.gridUnit * 17
    switchHeight: Kirigami.Units.gridUnit * 17

    compactRepresentation: CompactView { ctx: root }
    fullRepresentation: FullView { ctx: root }
}
