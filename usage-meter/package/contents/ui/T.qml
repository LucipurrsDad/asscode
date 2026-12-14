// SPDX-License-Identifier: GPL-3.0-or-later
// Text with the widget's ink and an optional readability shadow.
import QtQuick
import QtQuick.Controls as QQC2

Text {
    id: label
    property color ink: "white"
    property bool shadow: false
    // Optional metric object {v, ok, src, why}; drives "unavailable" and the tooltip.
    property var metric: undefined
    property string tipText: ""
    readonly property bool lightInk: ink.hslLightness > .5

    color: ink
    font.pixelSize: 12
    elide: Text.ElideRight
    style: shadow ? Text.Raised : Text.Normal
    styleColor: lightInk ? "#99000000" : "#80ffffff"

    HoverHandler { id: hover; enabled: label.tipText.length > 0 }
    QQC2.ToolTip.visible: hover.hovered && tipText.length > 0
    QQC2.ToolTip.text: tipText
    QQC2.ToolTip.delay: 500
}
