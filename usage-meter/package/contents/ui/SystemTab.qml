// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: tab
    property var ctx
    property color ink: "white"
    property bool shadow: false
    readonly property bool lightInk: ink.hslLightness > .5
    readonly property var sys: ctx ? ctx.sys : null
    readonly property color cpuAccent: ctx ? ctx.accent("cpu", lightInk) : "white"
    readonly property color ramAccent: ctx ? ctx.accent("ram", lightInk) : "white"
    function pct(used, total) {
        const u = ctx.val(used), t = ctx.val(total)
        return u !== null && t ? 100 * u / t : null
    }

    spacing: 10

    MeterRow {
        ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow
        label: qsTr("CPU")
        valueText: tab.ctx.fmtPct(tab.ctx.cpuPct)
        percent: tab.ctx.cpuPct
        available: tab.ctx.cpuPct !== null
        accent: tab.cpuAccent
        tipText: tab.sys ? tab.ctx.tip(tab.sys.cpu.total) : ""
    }
    Sparkline {
        Layout.fillWidth: true
        values: tab.ctx.cpuHist
        slots: tab.ctx.historyLength
        accent: tab.cpuAccent
    }
    // Per-core load
    Row {
        id: cores
        Layout.fillWidth: true
        Layout.preferredHeight: 22
        spacing: 3
        readonly property var list: tab.sys && tab.ctx.has(tab.sys.cpu.cores) ? tab.sys.cpu.cores.v : []
        visible: list.length > 0
        Repeater {
            model: cores.list
            Rectangle {
                required property var modelData
                width: Math.max(2, (cores.width - (cores.list.length - 1) * cores.spacing) / cores.list.length)
                height: cores.height
                radius: 2
                color: "#96101a2b"
                Rectangle {
                    anchors.bottom: parent.bottom
                    width: parent.width
                    height: Math.max(1, parent.height * parent.modelData / 100)
                    radius: 2
                    color: tab.cpuAccent
                }
            }
        }
    }
    GridLayout {
        Layout.fillWidth: true
        columns: 3
        columnSpacing: 10
        Stat {
            ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow
            label: tab.sys && tab.sys.cpu_temp.label ? qsTr("CPU temp (%1)").arg(tab.sys.cpu_temp.label) : qsTr("CPU temp")
            metric: tab.sys ? tab.sys.cpu_temp : undefined
            valueText: tab.sys ? tab.ctx.fmtTemp(tab.ctx.val(tab.sys.cpu_temp)) : ""
            warn: tab.ctx.cpuTempWarn
        }
        Stat {
            ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow
            label: qsTr("Load 1 / 5 / 15 min")
            metric: tab.sys ? tab.sys.load : undefined
            valueText: available ? metric.v.map(x => x.toFixed(2)).join("  ") : ""
        }
        Stat {
            ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow
            label: qsTr("Cores")
            metric: tab.sys ? tab.sys.cpu.cores : undefined
            valueText: available ? String(metric.v.length) : ""
        }
    }

    MeterRow {
        ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow
        label: qsTr("RAM")
        readonly property var p: tab.sys ? tab.pct(tab.sys.ram_used, tab.sys.ram_total) : null
        valueText: tab.sys ? qsTr("%1 / %2").arg(tab.ctx.fmtBytes(tab.ctx.val(tab.sys.ram_used))).arg(tab.ctx.fmtBytes(tab.ctx.val(tab.sys.ram_total))) : ""
        percent: p
        available: p !== null
        accent: tab.ramAccent
        tipText: tab.sys ? tab.ctx.tip(tab.sys.ram_used) : ""
    }
    MeterRow {
        ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow
        label: qsTr("Swap")
        readonly property bool none: tab.sys !== null && tab.ctx.val(tab.sys.swap_total) === 0
        readonly property var p: tab.sys && !none ? tab.pct(tab.sys.swap_used, tab.sys.swap_total) : null
        valueText: none ? qsTr("none configured")
            : tab.sys ? qsTr("%1 / %2").arg(tab.ctx.fmtBytes(tab.ctx.val(tab.sys.swap_used))).arg(tab.ctx.fmtBytes(tab.ctx.val(tab.sys.swap_total))) : ""
        percent: p
        available: none || p !== null
        accent: tab.ramAccent
        tipText: tab.sys ? tab.ctx.tip(tab.sys.swap_used) : ""
    }

    Repeater {
        model: tab.sys ? tab.sys.disks.filter(d => !d.ok || !d.same_as) : []
        MeterRow {
            required property var modelData
            readonly property var twins: !tab.sys ? [] : tab.sys.disks.filter(d => d.ok && d.same_as === modelData.mount).map(d => d.mount)
            ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow
            label: twins.length > 0 ? qsTr("Disk %1 (also %2)").arg(modelData.mount).arg(twins.join(", ")) : qsTr("Disk %1").arg(modelData.mount)
            available: modelData.ok
            valueText: modelData.ok ? qsTr("%1 used · %2 free").arg(tab.ctx.fmtBytes(modelData.used)).arg(tab.ctx.fmtBytes(modelData.avail)) : ""
            percent: modelData.ok && modelData.total > 0 ? 100 * modelData.used / modelData.total : null
            accent: tab.cpuAccent
            tipText: modelData.ok
                ? qsTr("Source: %1").arg(modelData.src) + (twins.length > 0 ? qsTr("\n%1 is on the same filesystem.").arg(twins.join(", ")) : "")
                : qsTr("Unavailable: %1").arg(modelData.why)
        }
    }

    GridLayout {
        Layout.fillWidth: true
        columns: 3
        columnSpacing: 10
        Stat {
            ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow
            label: qsTr("Network ↓")
            metric: tab.sys ? tab.sys.net.rx_rate : undefined
            valueText: available ? tab.ctx.fmtRate(metric.v) : ""
        }
        Stat {
            ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow
            label: qsTr("Network ↑")
            metric: tab.sys ? tab.sys.net.tx_rate : undefined
            valueText: available ? tab.ctx.fmtRate(metric.v) : ""
        }
        Stat {
            ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow
            label: qsTr("Interfaces")
            metric: tab.sys ? tab.sys.net.ifaces : undefined
            valueText: available ? (metric.v.length > 0 ? metric.v.join(", ") : qsTr("none up")) : ""
        }
    }
}
