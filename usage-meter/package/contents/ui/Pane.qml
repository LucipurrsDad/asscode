// SPDX-License-Identifier: GPL-3.0-or-later
// Background for content shown directly on the desktop.
import QtQuick

Loader {
    id: pane
    required property var ctx
    property bool lightInk: true
    anchors.fill: parent
    active: ctx.glass
    source: "MineralGlass.qml"
    onLoaded: {
        item.radius = Qt.binding(() => pane.ctx.cfg.cornerRadius)
        item.useLightInk = Qt.binding(() => pane.lightInk)
        item.realtimeRefraction = Qt.binding(() => pane.ctx.cfg.liveWallpaper)
    }
}
