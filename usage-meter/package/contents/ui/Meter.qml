// SPDX-License-Identifier: GPL-3.0-or-later
// Thin bar in the style of the mineralGL System load widget.
import QtQuick

Rectangle {
    id: track
    property real value: 0          // 0..100
    property bool available: true
    property color accent: "#75d2ff"
    property bool animate: true

    implicitHeight: 9
    radius: height / 2
    color: "#96101a2b"
    border.color: "#408caac6"

    Rectangle {
        x: 1
        y: 1
        visible: track.available
        width: (track.width - 2) * Math.max(0, Math.min(100, track.value)) / 100
        height: track.height - 2
        radius: Math.min(width / 2, height / 2)
        gradient: Gradient {
            GradientStop { position: 0; color: Qt.lighter(track.accent, 1.22) }
            GradientStop { position: 1; color: Qt.darker(track.accent, 1.25) }
        }
        Behavior on width { enabled: track.animate; NumberAnimation { duration: 200; easing.type: Easing.OutCubic } }
    }
}
