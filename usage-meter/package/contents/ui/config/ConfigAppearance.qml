// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Kirigami.FormLayout {
    property alias cfg_useGlass: glass.checked
    property alias cfg_cornerRadius: corners.value
    property alias cfg_liveWallpaper: live.checked
    property alias cfg_textShadow: shadow.checked
    property alias cfg_vramWarnPct: vram.value
    property alias cfg_gpuTempWarn: gpuTemp.value
    property alias cfg_cpuTempWarn: cpuTemp.value
    property string cfg_warnColor
    property int cfg_fastIntervalMs
    property int cfg_slowIntervalS
    property int cfg_aiIntervalS
    property int cfg_activeMinutes
    property bool cfg_toolClaude
    property bool cfg_toolOpencode
    property bool cfg_toolCodex
    property bool cfg_showAi
    property bool cfg_showSystem
    property bool cfg_showGpu
    property int cfg_tokenBudget5h
    property bool cfg_liveLimits
    property bool cfg_binaryUnits
    property bool cfg_fahrenheit
    property bool cfg_netBits
    property int cfg_activeTab
    property int cfg_aiWindow

    Item { Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("Glass") }
    QQC2.CheckBox {
        id: glass
        Kirigami.FormData.label: qsTr("Desktop:")
        text: qsTr("Use the mineralGL glass pane")
    }
    QQC2.Label {
        text: qsTr("The material follows System Settings → Desktop Effects → mineralGL. Without mineralGL the standard Plasma background is used.")
        wrapMode: Text.WordWrap
        Layout.maximumWidth: Kirigami.Units.gridUnit * 22
        opacity: 0.7
    }
    QQC2.SpinBox {
        id: corners
        Kirigami.FormData.label: qsTr("Corner radius:")
        from: 0; to: 100
    }
    QQC2.CheckBox { id: live; text: qsTr("Follow animated wallpaper continuously") }
    QQC2.CheckBox { id: shadow; text: qsTr("Text shadow when Adaptive Contrast is off") }

    Item { Kirigami.FormData.isSection: true; Kirigami.FormData.label: qsTr("Warnings") }
    QQC2.SpinBox {
        id: vram
        Kirigami.FormData.label: qsTr("VRAM used above (%):")
        from: 10; to: 100
    }
    QQC2.SpinBox {
        id: gpuTemp
        Kirigami.FormData.label: qsTr("GPU junction or memory above (°C):")
        from: 40; to: 120
    }
    QQC2.SpinBox {
        id: cpuTemp
        Kirigami.FormData.label: qsTr("CPU above (°C):")
        from: 40; to: 110
    }
    RowLayout {
        Kirigami.FormData.label: qsTr("Warning color:")
        Rectangle {
            width: Kirigami.Units.gridUnit * 2
            height: Kirigami.Units.gridUnit * 1.4
            radius: 4
            color: cfg_warnColor
            border.color: Kirigami.Theme.textColor
            border.width: 1
            MouseArea { anchors.fill: parent; onClicked: picker.open() }
        }
        QQC2.Button { text: qsTr("Choose…"); onClicked: picker.open() }
        QQC2.Button { text: qsTr("Reset"); onClicked: cfg_warnColor = "#ff6b5e" }
    }
    ColorDialog {
        id: picker
        selectedColor: cfg_warnColor
        onAccepted: cfg_warnColor = selectedColor.toString()
    }
}
