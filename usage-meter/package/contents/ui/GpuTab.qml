// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: tab
    property var ctx
    property color ink: "white"
    property bool shadow: false
    readonly property bool lightInk: ink.hslLightness > .5
    readonly property var gpu: ctx ? ctx.gpu : null
    readonly property color accent: ctx ? ctx.accent("gpu", lightInk) : "white"
    function m(key) { return gpu ? gpu[key] : undefined }

    spacing: 10

    T {
        Layout.fillWidth: true
        visible: !tab.gpu
        ink: tab.ink; shadow: tab.shadow
        wrapMode: Text.WordWrap
        elide: Text.ElideNone
        text: tab.ctx && tab.ctx.snap && tab.ctx.snap.gpu.present
            ? qsTr("GPU unavailable: %1").arg(tab.ctx.snap.gpu.present.why || "") : qsTr("GPU unavailable")
    }

    T {
        Layout.fillWidth: true
        visible: tab.gpu !== null
        ink: tab.ink; shadow: tab.shadow
        opacity: 0.75
        font.pixelSize: 11
        text: tab.gpu ? (tab.gpu.info.name || qsTr("AMD GPU")) + "  ·  " + tab.gpu.info.pci_id + "  ·  " + tab.gpu.info.card : ""
        tipText: tab.gpu ? qsTr("PCI slot %1, driver %2.\nSelected by: %3.").arg(tab.gpu.info.slot).arg(tab.gpu.info.driver).arg(tab.gpu.info.selected_by) : ""
    }

    MeterRow {
        visible: tab.gpu !== null
        ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow
        label: qsTr("Effective GPU load")
        valueText: tab.ctx.fmtPct(tab.ctx.gpuPct)
        percent: tab.ctx.gpuPct
        available: tab.ctx.gpuPct !== null
        accent: tab.accent
        tipText: tab.ctx.tip(tab.m("effective_load"))
    }
    Sparkline {
        visible: tab.gpu !== null
        Layout.fillWidth: true
        values: tab.ctx.gpuHist
        slots: tab.ctx.historyLength
        accent: tab.accent
    }
    MeterRow {
        visible: tab.gpu !== null
        ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow
        label: qsTr("VRAM")
        valueText: qsTr("%1 / %2").arg(tab.ctx.fmtBytes(tab.ctx.vramUsed, 2)).arg(tab.ctx.fmtBytes(tab.ctx.vramTotal))
        percent: tab.ctx.vramPct
        available: tab.ctx.vramPct !== null
        warn: tab.ctx.vramWarn
        accent: tab.accent
        tipText: tab.ctx.tip(tab.m("vram_used"))
    }
    Sparkline {
        visible: tab.gpu !== null
        Layout.fillWidth: true
        values: tab.ctx.vramHist
        slots: tab.ctx.historyLength
        accent: tab.ctx.vramWarn ? tab.ctx.warnColor : tab.accent
    }
    MeterRow {
        visible: tab.gpu !== null
        ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow
        label: qsTr("GTT (shared system memory)")
        readonly property var used: tab.ctx.val(tab.m("gtt_used"))
        readonly property var total: tab.ctx.val(tab.m("gtt_total"))
        valueText: qsTr("%1 / %2").arg(tab.ctx.fmtBytes(used)).arg(tab.ctx.fmtBytes(total))
        percent: used !== null && total ? 100 * used / total : null
        available: used !== null
        accent: tab.accent
        tipText: tab.ctx.tip(tab.m("gtt_used"))
    }

    GridLayout {
        visible: tab.gpu !== null
        Layout.fillWidth: true
        columns: 4
        columnSpacing: 10
        rowSpacing: 8
        Stat { ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow; label: qsTr("Power"); metric: tab.m("power")
               valueText: available ? metric.v.toFixed(0) + " W" : "" }
        Stat { ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow; label: qsTr("GPU busy"); metric: tab.m("busy")
               valueText: available ? tab.ctx.fmtPct(metric.v) : "" }
        Stat { ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow; label: qsTr("Shader clock"); metric: tab.m("sclk")
               valueText: available ? metric.v.toFixed(0) + " MHz" : "" }
        Stat { ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow; label: qsTr("Memory clock"); metric: tab.m("mclk")
               valueText: available ? metric.v.toFixed(0) + " MHz" : "" }
        Stat { ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow; label: qsTr("Fan"); metric: tab.m("fan_rpm")
               valueText: available ? (metric.v === 0 ? qsTr("0 rpm (stopped)") : metric.v + " rpm") : "" }
        Stat { ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow; label: qsTr("Edge"); metric: tab.m("temp_edge")
               valueText: available ? tab.ctx.fmtTemp(metric.v) : "" }
        Stat { ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow; label: qsTr("Junction"); metric: tab.m("temp_junction")
               valueText: available ? tab.ctx.fmtTemp(metric.v) : ""; warn: tab.ctx.gpuTempWarn }
        Stat { ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow; label: qsTr("Memory temp"); metric: tab.m("temp_mem")
               valueText: available ? tab.ctx.fmtTemp(metric.v) : ""
               warn: available && metric.v >= tab.ctx.cfg.gpuTempWarn }
        Stat { ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow; label: qsTr("Core voltage"); metric: tab.m("vddgfx")
               valueText: available ? metric.v.toFixed(3) + " V" : "" }
    }

    T {
        visible: tab.gpu !== null
        Layout.fillWidth: true
        Layout.topMargin: 2
        ink: tab.ink; shadow: tab.shadow
        font.weight: Font.DemiBold
        readonly property var apps: tab.m("apps")
        text: apps && apps.ok
            ? qsTr("Top VRAM apps · %1 of %2 shown").arg(Math.min(5, apps.apps_total)).arg(apps.apps_total)
            : qsTr("Top VRAM apps: unavailable")
        tipText: tab.ctx.tip(apps) + (apps && apps.ok
            ? qsTr("\nYour own processes only; each DRM client is counted once.\nGPU % is the share of render-engine time since the previous sample.") : "")
    }
    // Rows are kept in a ListModel keyed by app name and updated in place. Handing the Repeater a new array
    // every tick rebuilt every row, so each bar restarted from zero width and grew back (rubber-banding).
    ListModel { id: appRows }
    readonly property var appList: tab.gpu && tab.gpu.apps && tab.gpu.apps.ok ? tab.gpu.apps.v : []
    onAppListChanged: syncApps(appList)
    Component.onCompleted: syncApps(appList)
    function syncApps(list) {
        const names = list.map((a) => a.name)
        for (let i = appRows.count - 1; i >= 0; --i)
            if (names.indexOf(appRows.get(i).name) < 0) appRows.remove(i)
        for (let i = 0; i < list.length; ++i) {
            const a = list[i]
            const row = { name: a.name, procs: a.procs, vram: a.vram, gfx: a.gfx === null ? -1 : a.gfx }
            let at = -1
            for (let j = i; j < appRows.count; ++j) if (appRows.get(j).name === a.name) { at = j; break }
            if (at < 0) appRows.insert(i, row)
            else {
                if (at !== i) appRows.move(at, i, 1)
                appRows.set(i, row)
            }
        }
    }
    Repeater {
        model: appRows
        ColumnLayout {
            id: app
            required property var model
            readonly property var modelData: ({ name: model.name, procs: model.procs, vram: model.vram,
                                                 gfx: model.gfx < 0 ? null : model.gfx })
            Layout.fillWidth: true
            spacing: 3
            RowLayout {
                Layout.fillWidth: true
                T {
                    Layout.fillWidth: true
                    ink: tab.ink; shadow: tab.shadow
                    text: app.modelData.name + (app.modelData.procs > 1 ? "  ×" + app.modelData.procs : "")
                }
                T {
                    ink: tab.ink; shadow: tab.shadow
                    opacity: 0.75
                    font.pixelSize: 11
                    visible: app.modelData.gfx !== null
                    text: qsTr("GPU %1%").arg(app.modelData.gfx !== null ? app.modelData.gfx.toFixed(0) : "")
                }
                T {
                    ink: tab.accent; shadow: tab.shadow
                    font.weight: Font.DemiBold
                    horizontalAlignment: Text.AlignRight
                    Layout.minimumWidth: 68
                    text: tab.ctx.fmtBytes(app.modelData.vram)
                }
            }
            Meter {
                Layout.fillWidth: true
                implicitHeight: 5
                value: tab.ctx.vramTotal ? 100 * app.modelData.vram / tab.ctx.vramTotal : 0
                accent: tab.accent
            }
        }
    }
}
