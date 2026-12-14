// SPDX-License-Identifier: GPL-3.0-or-later
// Panel: one tight row. Desktop: a small glass card like the System load widget.
import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.kirigami as Kirigami

Item {
    id: compact
    required property var ctx

    readonly property bool card: ctx.onDesktop
    readonly property bool vertical: Plasmoid.formFactor === PlasmaCore.Types.Vertical
    readonly property color ink: card && ctx.glass ? ctx.glassInk : Kirigami.Theme.textColor
    readonly property bool lightInk: ink.hslLightness > .5
    readonly property bool shadow: card && ctx.glass && ctx.cfg.textShadow && !ctx.adaptiveContrast

    readonly property var readings: {
        const c = ctx
        const list = []
        if (c.cfg.showAi) {
            const budget = c.cfg.tokenBudget5h
            list.push({ key: "ai", label: card ? qsTr("AI tokens · 5 h") : qsTr("AI"),
                value: c.fmtTokens(c.ai5h), available: c.ai5h !== null,
                percent: budget > 0 && c.ai5h !== null ? 100 * c.ai5h / budget : null, bar: budget > 0,
                warn: false, accent: c.accent("ai", lightInk),
                tip: c.ai5h !== null
                    ? qsTr("Input + output tokens in the last 5 hours, measured from local logs.")
                      + (budget > 0 ? qsTr("\nBar: share of your own budget of %1 tokens (not a plan limit).").arg(c.fmtTokens(budget)) : "")
                    : qsTr("Unavailable: %1").arg(c.snap && c.snap.ai ? (c.snap.ai.why || "") : qsTr("helper not running")) })
        }
        // The most urgent Claude plan limit: the lower of the general windows and the model-scoped ones (Fable).
        if (c.cfg.showAi && c.ai && c.ai.limits && c.ai.limits.ok) {
            let low = null
            for (const tool of c.ai.limits.tools)
                if (tool.key === "claude" || tool.key.startsWith("claude_"))
                    for (const w of tool.windows)
                        if (low === null || w.remaining < low.window.remaining) low = { tool: tool, window: w }
            if (low !== null)
                list.push({ key: "claude", label: card ? qsTr("Claude left") : qsTr("Claude"),
                    value: card ? qsTr("%1% · %2").arg(Math.round(low.window.remaining)).arg(c.fmtUntil(low.window.resets_at))
                                : qsTr("%1%").arg(Math.round(low.window.remaining)),
                    available: true, percent: low.window.remaining, bar: true, warn: low.window.remaining < 15,
                    accent: c.accent("ai", lightInk),
                    tip: qsTr("Lowest Claude plan limit: %1 · %2, %3% left, resets %4.").arg(low.tool.name).arg(low.window.label)
                         .arg(low.window.remaining).arg(c.fmtClock(low.window.resets_at))
                         + (low.tool.stale ? qsTr("\nStale: the last refresh failed.") : "") })
        }
        if (c.cfg.showSystem)
            list.push({ key: "cpu", label: qsTr("CPU"), value: c.fmtPct(c.cpuPct), available: c.cpuPct !== null,
                percent: c.cpuPct, bar: true, warn: c.cpuTempWarn, accent: c.accent("cpu", lightInk),
                tip: c.tip(c.sys ? c.sys.cpu.total : null) })
        if (c.cfg.showGpu) {
            list.push({ key: "gpu", label: qsTr("GPU eff."), value: c.fmtPct(c.gpuPct), available: c.gpuPct !== null,
                percent: c.gpuPct, bar: true, warn: c.gpuTempWarn, accent: c.accent("gpu", lightInk),
                tip: c.tip(c.snap ? c.snap.gpu.effective_load || c.snap.gpu.present : null) })
            list.push({ key: "vram", label: qsTr("VRAM"),
                value: card ? qsTr("%1 / %2").arg(c.fmtBytes(c.vramUsed)).arg(c.fmtBytes(c.vramTotal)) : c.fmtBytes(c.vramUsed, 1),
                available: c.vramUsed !== null, percent: c.vramPct, bar: true, warn: c.vramWarn,
                accent: c.accent("gpu", lightInk),
                tip: c.tip(c.snap ? c.snap.gpu.vram_used || c.snap.gpu.present : null) })
        }
        return list
    }

    Layout.minimumWidth: card ? 180 : (vertical ? 0 : strip.implicitWidth)
    Layout.minimumHeight: card ? 150 : (vertical ? stack.implicitHeight : 0)
    Layout.preferredWidth: card ? 208 : (vertical ? -1 : strip.implicitWidth)
    Layout.preferredHeight: card ? 192 : (vertical ? stack.implicitHeight : -1)

    Pane { ctx: compact.ctx; lightInk: compact.lightInk; active: compact.card && compact.ctx.glass }

    // Desktop card
    ColumnLayout {
        visible: compact.card
        anchors.fill: parent
        anchors.margins: 16
        spacing: 6
        T {
            Layout.fillWidth: true
            ink: compact.ink; shadow: compact.shadow
            text: qsTr("Usage")
            font.pixelSize: 15
            font.weight: Font.DemiBold
        }
        Repeater {
            model: compact.card ? compact.readings : []
            MeterRow {
                required property var modelData
                Layout.fillHeight: true
                ctx: compact.ctx
                ink: compact.ink; shadow: compact.shadow
                label: modelData.label
                valueText: modelData.value
                percent: modelData.percent
                showBar: modelData.bar
                available: modelData.available
                warn: modelData.warn
                accent: modelData.accent
                tipText: modelData.tip
            }
        }
    }

    // Horizontal panel
    RowLayout {
        id: strip
        visible: !compact.card && !compact.vertical
        anchors.fill: parent
        spacing: Kirigami.Units.smallSpacing * 2
        Repeater {
            model: !compact.card && !compact.vertical ? compact.readings : []
            ColumnLayout {
                id: cell
                required property var modelData
                spacing: 1
                Layout.alignment: Qt.AlignVCenter
                RowLayout {
                    spacing: 4
                    T {
                        ink: compact.ink
                        opacity: 0.75
                        text: cell.modelData.label
                        font.pixelSize: Math.max(9, Math.min(11, compact.height * 0.3))
                        font.weight: Font.DemiBold
                    }
                    T {
                        id: valueLabel
                        ink: cell.modelData.warn ? compact.ctx.warnColor : compact.ink
                        opacity: cell.modelData.available ? 1 : 0.6
                        text: cell.modelData.available ? cell.modelData.value : "n/a"
                        font.pixelSize: Math.max(9, Math.min(12, compact.height * 0.34))
                        font.weight: Font.DemiBold
                        font.features: { "tnum": 1 }
                        Layout.minimumWidth: metrics.advanceWidth
                        horizontalAlignment: Text.AlignRight
                        TextMetrics {
                            id: metrics
                            font: valueLabel.font
                            text: cell.modelData.key === "vram" ? "00.0 GiB" : (cell.modelData.key === "ai" ? "000.0k" : "100%")
                        }
                    }
                }
                Meter {
                    Layout.fillWidth: true
                    animate: false
                    implicitHeight: 4
                    visible: cell.modelData.bar
                    available: cell.modelData.available && cell.modelData.percent !== null
                    value: cell.modelData.percent !== null ? cell.modelData.percent : 0
                    accent: cell.modelData.warn ? compact.ctx.warnColor : cell.modelData.accent
                }
            }
        }
    }

    // Vertical panel
    ColumnLayout {
        id: stack
        visible: !compact.card && compact.vertical
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        spacing: 3
        Repeater {
            model: !compact.card && compact.vertical ? compact.readings : []
            ColumnLayout {
                id: vcell
                required property var modelData
                spacing: 1
                Layout.fillWidth: true
                T {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    ink: vcell.modelData.warn ? compact.ctx.warnColor : compact.ink
                    text: vcell.modelData.available ? vcell.modelData.value : "n/a"
                    font.pixelSize: 9
                    font.weight: Font.DemiBold
                    elide: Text.ElideNone
                    fontSizeMode: Text.HorizontalFit
                    minimumPixelSize: 6
                }
                Meter {
                    Layout.fillWidth: true
                    animate: false
                    implicitHeight: 4
                    visible: vcell.modelData.bar
                    available: vcell.modelData.available && vcell.modelData.percent !== null
                    value: vcell.modelData.percent !== null ? vcell.modelData.percent : 0
                    accent: vcell.modelData.warn ? compact.ctx.warnColor : vcell.modelData.accent
                }
            }
        }
    }

    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.LeftButton
        onClicked: compact.ctx.expanded = !compact.ctx.expanded
    }
}
