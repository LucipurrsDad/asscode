// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: tab
    property var ctx
    property color ink: "white"
    property bool shadow: false
    readonly property bool lightInk: ink.hslLightness > .5
    readonly property color accent: ctx ? ctx.accent("ai", lightInk) : "white"
    readonly property var ai: ctx ? ctx.ai : null
    readonly property var windows: [
        { key: "h5", title: qsTr("5 h") }, { key: "today", title: qsTr("Today") }, { key: "d7", title: qsTr("7 d") }]
    readonly property int windowIndex: ctx ? Math.max(0, Math.min(2, ctx.cfg.aiWindow)) : 0
    readonly property string windowKey: windows[windowIndex].key
    readonly property int columnWidth: 56

    // Rows of the table for the selected window.
    readonly property var rows: {
        const out = []
        if (!ai) return out
        out.push({ title: qsTr("All tools"), sub: ai.overlap ? qsTr("deduplicated") : "",
                   bucket: ai.combined[windowKey], level: 0, ok: true, tip: ai.overlap || "" })
        for (const tool of ai.tools) {
            if (!tool.ok) {
                out.push({ title: tool.name, sub: "", bucket: null, level: 0, ok: false,
                           tip: qsTr("Unavailable: %1\nSource: %2").arg(tool.why).arg(tool.src) })
                continue
            }
            out.push({ title: tool.name,
                       sub: qsTr("last %1 · %2 active").arg(ctx.fmtAgo(tool.last)).arg(tool.active_sessions),
                       bucket: tool.win[windowKey], level: 0, ok: true,
                       tip: qsTr("Source: %1\nFields: %2\nActive: sessions with a request in the last %3 min.")
                            .arg(tool.src).arg(tool.fields).arg(ai.active_minutes)
                            + (tool.duplicates > 0 ? qsTr("\n%1 of these requests were sent by OpenCode and also appear there.").arg(tool.duplicates) : "") })
            for (const model of tool.models) {
                if (model.win[windowKey].requests === 0 && windowKey !== "d7") continue
                out.push({ title: model.model, sub: "", bucket: model.win[windowKey], level: 1, ok: true,
                           tip: qsTr("%1 requests · last %2 · of the output, %3 were reasoning tokens")
                                .arg(model.win[windowKey].requests).arg(ctx.fmtAgo(model.last))
                                .arg(ctx.fmtTokens(model.win[windowKey].reasoning)) })
            }
        }
        return out
    }

    spacing: 10

    T {
        Layout.fillWidth: true
        visible: !tab.ai
        ink: tab.ink; shadow: tab.shadow
        wrapMode: Text.WordWrap
        elide: Text.ElideNone
        text: qsTr("AI usage unavailable: %1").arg(tab.ctx && tab.ctx.snap && tab.ctx.snap.ai ? (tab.ctx.snap.ai.why || "") : "")
    }

    // Measured input + output for the three windows at once.
    GridLayout {
        visible: tab.ai !== null
        Layout.fillWidth: true
        columns: 3
        columnSpacing: 10
        Repeater {
            model: tab.ai ? tab.windows : []
            Rectangle {
                id: card
                required property var modelData
                required property int index
                readonly property var bucket: tab.ai ? tab.ai.combined[modelData.key] : null
                readonly property bool selected: index === tab.windowIndex
                Layout.fillWidth: true
                implicitHeight: 50
                radius: 10
                color: Qt.rgba(tab.ink.r, tab.ink.g, tab.ink.b, selected ? 0.14 : 0.05)
                border.width: selected ? 1 : 0
                border.color: Qt.rgba(tab.accent.r, tab.accent.g, tab.accent.b, 0.7)
                Column {
                    anchors.centerIn: parent
                    spacing: 1
                    T {
                        anchors.horizontalCenter: parent.horizontalCenter
                        ink: tab.ink; shadow: tab.shadow
                        opacity: 0.7
                        font.pixelSize: 10
                        font.weight: Font.DemiBold
                        text: card.modelData.title
                    }
                    T {
                        anchors.horizontalCenter: parent.horizontalCenter
                        ink: tab.accent; shadow: tab.shadow
                        font.pixelSize: 16
                        font.weight: Font.DemiBold
                        text: tab.ctx.fmtTokens(tab.ctx.inOut(card.bucket))
                    }
                }
                MouseArea {
                    anchors.fill: parent
                    onClicked: tab.ctx.cfg.aiWindow = card.index
                }
            }
        }
    }
    T {
        visible: tab.ai !== null
        Layout.fillWidth: true
        ink: tab.ink; shadow: tab.shadow
        opacity: 0.75
        font.pixelSize: 11
        wrapMode: Text.WordWrap
        elide: Text.ElideNone
        text: {
            if (!tab.ai) return ""
            const budget = tab.ctx.cfg.tokenBudget5h
            let line = qsTr("Input + output tokens, measured from local logs. Last activity %1, %2 active.")
                .arg(tab.ctx.fmtAgo(tab.ai.last)).arg(tab.ai.active_sessions)
            if (budget > 0 && tab.ctx.ai5h !== null)
                line += qsTr(" 5 h is %1% of your own budget (%2).").arg(Math.round(100 * tab.ctx.ai5h / budget)).arg(tab.ctx.fmtTokens(budget))
            return line
        }
    }

    // Plan limits, only as reported by a tool itself (never computed here).
    readonly property var limits: ai && ai.limits && ai.limits.ok ? ai.limits.tools : []
    Repeater {
        model: {
            const rows = []
            for (const tool of tab.limits)
                for (const window of tool.windows) rows.push({ tool: tool, window: window })
            return rows
        }
        MeterRow {
            required property var modelData
            ctx: tab.ctx; ink: tab.ink; shadow: tab.shadow
            label: qsTr("%1 · %2 left").arg(modelData.tool.name).arg(modelData.window.label)
            valueText: qsTr("%1% · %2").arg(Math.round(modelData.window.remaining)).arg(tab.ctx.fmtUntil(modelData.window.resets_at))
                + (modelData.tool.stale ? qsTr(" · stale") : "")
            percent: modelData.window.remaining
            warn: modelData.window.remaining < 15
            opacity: modelData.tool.stale ? 0.6 : 1
            accent: tab.accent
            tipText: {
                const t = modelData.tool, w = modelData.window
                const lines = [qsTr("%1% used, %2% left.").arg(w.used).arg(w.remaining),
                               qsTr("Resets %1.").arg(tab.ctx.fmtClock(w.resets_at)),
                               qsTr("Last refreshed %1.").arg(tab.ctx.fmtAgo(t.updated))]
                if (t.stale) lines.push(qsTr("Stale: the last refresh failed (%1).").arg(t.error || "?"))
                if (t.plan) lines.push(qsTr("Plan: %1.").arg(t.plan))
                if (t.reached) lines.push(qsTr("The provider reports the limit as reached (%1).").arg(t.reached))
                if (t.reset_credits !== undefined && t.reset_credits !== null) lines.push(qsTr("Reset credits available: %1.").arg(t.reset_credits))
                if (t.account) lines.push(qsTr("Account-wide tokens as counted by the provider: %1 today, %2 lifetime. Separate from the local totals below.")
                    .arg(tab.ctx.fmtTokens(t.account.today_tokens)).arg(tab.ctx.fmtTokens(t.account.lifetime_tokens)))
                lines.push(qsTr("Source: %1").arg(t.src))
                return lines.join("\n")
            }
        }
    }

    // A limit the source does not report right now (Claude Fable without a Fable scope): say so, never estimate.
    Repeater {
        model: tab.limits.filter(t => t.unavailable && t.windows.length === 0)
        T {
            required property var modelData
            Layout.fillWidth: true
            ink: tab.ink; shadow: tab.shadow
            opacity: 0.65
            font.weight: Font.DemiBold
            text: qsTr("%1 · limit unavailable").arg(modelData.name)
            tipText: modelData.unavailable + qsTr("\nSource: %1").arg(modelData.src)
        }
    }

    // What the logs say where no percentage exists (ChatGPT through OpenCode).
    Repeater {
        model: tab.ai && tab.ai.limits && tab.ai.limits.notes ? tab.ai.limits.notes : []
        RowLayout {
            id: note
            required property var modelData
            Layout.fillWidth: true
            T {
                Layout.fillWidth: true
                ink: tab.ink; shadow: tab.shadow
                font.weight: Font.DemiBold
                text: note.modelData.name
                tipText: note.modelData.why + qsTr("\nSource: %1").arg(note.modelData.src)
            }
            T {
                ink: note.modelData.blocked ? tab.ctx.warnColor : tab.accent
                shadow: tab.shadow
                font.weight: Font.DemiBold
                text: note.modelData.blocked
                    ? qsTr("limit hit %1 · no request since").arg(tab.ctx.fmtAgo(note.modelData.since))
                    : qsTr("working · last request %1").arg(tab.ctx.fmtAgo(note.modelData.since))
                tipText: note.modelData.why
            }
        }
    }

    // Last 24 hours, one bar per hour.
    ColumnLayout {
        visible: tab.ai !== null
        Layout.fillWidth: true
        spacing: 3
        Sparkline {
            Layout.fillWidth: true
            implicitHeight: 34
            bars: true
            maximum: 0
            slots: 24
            values: tab.ai ? tab.ai.hourly : []
            accent: tab.accent
        }
        RowLayout {
            Layout.fillWidth: true
            T { ink: tab.ink; shadow: tab.shadow; opacity: 0.6; font.pixelSize: 10; text: qsTr("24 h ago") }
            T { Layout.fillWidth: true; horizontalAlignment: Text.AlignHCenter; ink: tab.ink; shadow: tab.shadow; opacity: 0.6
                font.pixelSize: 10; text: qsTr("input + output per hour") }
            T { ink: tab.ink; shadow: tab.shadow; opacity: 0.6; font.pixelSize: 10; text: qsTr("now") }
        }
    }

    // Table
    RowLayout {
        visible: tab.ai !== null
        Layout.fillWidth: true
        spacing: 4
        T {
            Layout.fillWidth: true
            ink: tab.ink; shadow: tab.shadow
            font.weight: Font.DemiBold
            text: qsTr("Tokens · %1").arg(tab.windows[tab.windowIndex].title)
        }
        Repeater {
            model: [{ t: qsTr("In"), tip: qsTr("Uncached input tokens") },
                    { t: qsTr("Out"), tip: qsTr("Output tokens, including reasoning") },
                    { t: qsTr("Cache R"), tip: qsTr("Tokens read from the prompt cache") },
                    { t: qsTr("Cache W"), tip: qsTr("Tokens written to the prompt cache") }]
            T {
                required property var modelData
                Layout.preferredWidth: tab.columnWidth
                horizontalAlignment: Text.AlignRight
                ink: tab.ink; shadow: tab.shadow
                opacity: 0.7
                font.pixelSize: 10
                font.weight: Font.DemiBold
                text: modelData.t
                tipText: modelData.tip
            }
        }
    }
    Repeater {
        model: tab.rows
        RowLayout {
            id: line
            required property var modelData
            Layout.fillWidth: true
            Layout.leftMargin: modelData.level * 10
            spacing: 4
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                T {
                    Layout.fillWidth: true
                    ink: tab.ink; shadow: tab.shadow
                    opacity: line.modelData.level > 0 ? 0.85 : 1
                    font.weight: line.modelData.level === 0 ? Font.DemiBold : Font.Normal
                    font.pixelSize: line.modelData.level === 0 ? 12 : 11
                    text: line.modelData.title
                    tipText: line.modelData.tip
                }
                T {
                    Layout.fillWidth: true
                    visible: line.modelData.sub.length > 0
                    ink: tab.ink; shadow: tab.shadow
                    opacity: 0.6
                    font.pixelSize: 10
                    text: line.modelData.sub
                }
            }
            T {
                visible: !line.modelData.ok
                ink: tab.ink; shadow: tab.shadow
                opacity: 0.65
                text: qsTr("unavailable")
                tipText: line.modelData.tip
            }
            Repeater {
                model: line.modelData.ok ? ["input", "output", "cache_read", "cache_write"] : []
                T {
                    required property string modelData
                    Layout.preferredWidth: tab.columnWidth - line.modelData.level * 0
                    Layout.alignment: Qt.AlignTop
                    horizontalAlignment: Text.AlignRight
                    ink: line.modelData.level === 0 ? tab.accent : tab.ink
                    shadow: tab.shadow
                    font.weight: line.modelData.level === 0 ? Font.DemiBold : Font.Normal
                    font.pixelSize: line.modelData.level === 0 ? 12 : 11
                    text: tab.ctx.fmtTokens(line.modelData.bucket[modelData])
                }
            }
        }
    }

    T {
        visible: tab.ai !== null && tab.limits.length === 0
        Layout.fillWidth: true
        Layout.topMargin: 2
        ink: tab.ink; shadow: tab.shadow
        opacity: 0.65
        font.pixelSize: 10
        wrapMode: Text.WordWrap
        elide: Text.ElideNone
        text: tab.ctx.limitsOn
            ? qsTr("Remaining plan limit (5 h and week): unavailable (hover for why).")
            : qsTr("Remaining plan limit: off. Turn on “Query remaining plan limits” in the settings.")
        tipText: tab.ai && tab.ai.limits ? (tab.ai.limits.why || "") : ""
    }
}
