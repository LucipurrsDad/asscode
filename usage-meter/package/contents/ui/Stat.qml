// SPDX-License-Identifier: GPL-3.0-or-later
// Small caption over a value, for grids of readings.
import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: stat
    property var ctx
    property color ink: "white"
    property bool shadow: false
    property string label: ""
    property var metric: undefined
    property string valueText: ""
    property bool warn: false
    readonly property bool available: !!(metric && metric.ok)

    spacing: 1
    Layout.fillWidth: true
    T {
        Layout.fillWidth: true
        ink: stat.ink; shadow: stat.shadow
        opacity: 0.7
        text: stat.label
        font.pixelSize: 10
        font.weight: Font.DemiBold
    }
    T {
        Layout.fillWidth: true
        ink: stat.warn && stat.available ? stat.ctx.warnColor : stat.ink
        shadow: stat.shadow
        opacity: stat.available ? 1 : 0.65
        text: stat.available ? stat.valueText : qsTr("unavailable")
        font.pixelSize: 13
        font.weight: Font.DemiBold
        tipText: stat.ctx ? stat.ctx.tip(stat.metric) : ""
    }
}
