// SPDX-License-Identifier: GPL-3.0-or-later
// Label, value and bar: one reading.
import QtQuick
import QtQuick.Layouts

ColumnLayout {
    id: row
    required property var ctx
    property color ink: "white"
    property bool shadow: false
    property string label: ""
    property string valueText: ""
    property var percent: null       // null: no bar value
    property bool showBar: true
    property bool available: true
    property bool warn: false
    property color accent: "#75d2ff"
    property string tipText: ""
    property int textSize: 12

    spacing: 4
    Layout.fillWidth: true

    RowLayout {
        Layout.fillWidth: true
        T {
            Layout.fillWidth: true
            ink: row.ink; shadow: row.shadow
            text: row.label
            font.pixelSize: row.textSize
            font.weight: Font.DemiBold
        }
        T {
            ink: row.available ? (row.warn ? row.ctx.warnColor : row.accent) : row.ink
            shadow: row.shadow
            opacity: row.available ? 1 : 0.65
            text: row.available ? row.valueText : qsTr("unavailable")
            font.pixelSize: row.textSize
            font.weight: Font.DemiBold
            tipText: row.tipText
        }
    }
    Meter {
        Layout.fillWidth: true
        visible: row.showBar
        available: row.available && row.percent !== null
        value: row.percent !== null ? row.percent : 0
        accent: row.warn ? row.ctx.warnColor : row.accent
    }
}
