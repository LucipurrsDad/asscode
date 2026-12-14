// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as QQC2
import org.kde.kirigami as Kirigami

Kirigami.FormLayout {
    property alias cfg_fastIntervalMs: fast.value
    property alias cfg_slowIntervalS: slow.value
    property alias cfg_aiIntervalS: ai.value
    property alias cfg_activeMinutes: active.value
    property alias cfg_toolClaude: claude.checked
    property alias cfg_toolOpencode: opencode.checked
    property alias cfg_toolCodex: codex.checked
    property alias cfg_showAi: showAi.checked
    property alias cfg_showSystem: showSystem.checked
    property alias cfg_showGpu: showGpu.checked
    property alias cfg_tokenBudget5h: budget.value
    property alias cfg_liveLimits: live.checked
    property alias cfg_binaryUnits: binary.checked
    property alias cfg_fahrenheit: fahrenheit.checked
    property alias cfg_netBits: bits.checked
    // Not edited here, but Plasma assigns every config key to the page.
    property int cfg_activeTab
    property int cfg_aiWindow
    property int cfg_vramWarnPct
    property int cfg_gpuTempWarn
    property int cfg_cpuTempWarn
    property string cfg_warnColor
    property bool cfg_useGlass
    property int cfg_cornerRadius
    property bool cfg_liveWallpaper
    property bool cfg_textShadow

    Item { Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("Sections") }
    QQC2.CheckBox { id: showAi; Kirigami.FormData.label: qsTr("Show:"); text: qsTr("AI usage") }
    QQC2.CheckBox { id: showSystem; text: qsTr("System") }
    QQC2.CheckBox { id: showGpu; text: qsTr("GPU") }

    Item { Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("AI tools") }
    QQC2.CheckBox { id: claude; Kirigami.FormData.label: qsTr("Include:"); text: qsTr("Claude Code (~/.claude/projects)") }
    QQC2.CheckBox { id: opencode; text: qsTr("OpenCode (~/.local/share/opencode/opencode.db)") }
    QQC2.CheckBox { id: codex; text: qsTr("Codex CLI (detected only; not counted)") }
    QQC2.SpinBox {
        id: active
        Kirigami.FormData.label: qsTr("A session is active for (minutes):")
        from: 1; to: 240
    }
    QQC2.CheckBox {
        id: live
        Kirigami.FormData.label: qsTr("Plan limits:")
        text: qsTr("Query remaining plan limits (Claude and ChatGPT)")
    }
    QQC2.Label {
        text: qsTr("Off by default. Every 5 minutes: for ChatGPT the helper runs the Codex CLI's documented app server, which uses its own login (run `codex login` once); the helper never sees that token. For Claude it reads your login token from ~/.claude/.credentials.json and asks api.anthropic.com, the way Claude Code's usage screen does; that endpoint is undocumented and can stop working. Tokens are never stored or logged. Right-click the widget to refresh now.")
        wrapMode: Text.WordWrap
        Layout.maximumWidth: Kirigami.Units.gridUnit * 22
        opacity: 0.7
    }
    QQC2.SpinBox {
        id: budget
        Kirigami.FormData.label: qsTr("Your own 5-hour token budget:")
        from: 0; to: 2000000000; stepSize: 50000
        editable: true
    }
    QQC2.Label {
        text: qsTr("0 hides the bar. This is a number you choose, not your plan's limit; no local source reports plan limits.")
        wrapMode: Text.WordWrap
        Layout.maximumWidth: Kirigami.Units.gridUnit * 22
        opacity: 0.7
    }

    Item { Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("Polling") }
    QQC2.SpinBox {
        id: fast
        Kirigami.FormData.label: qsTr("CPU, GPU, network (ms):")
        from: 500; to: 10000; stepSize: 250
    }
    QQC2.SpinBox {
        id: slow
        Kirigami.FormData.label: qsTr("Per-app VRAM, disk (s):")
        from: 1; to: 120
    }
    QQC2.SpinBox {
        id: ai
        Kirigami.FormData.label: qsTr("AI usage (s):")
        from: 10; to: 600; stepSize: 5
    }

    Item { Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("Units") }
    QQC2.CheckBox { id: binary; Kirigami.FormData.label: qsTr("Memory:"); text: qsTr("Binary units (GiB) instead of decimal (GB)") }
    QQC2.CheckBox { id: fahrenheit; Kirigami.FormData.label: qsTr("Temperature:"); text: qsTr("Fahrenheit") }
    QQC2.CheckBox { id: bits; Kirigami.FormData.label: qsTr("Network:"); text: qsTr("Bits per second") }
}
