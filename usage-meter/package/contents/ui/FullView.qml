// SPDX-License-Identifier: GPL-3.0-or-later
import QtQuick
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Item {
    id: full
    required property var ctx

    // Shown directly on the desktop (glass pane) or inside the panel popup
    // (KWin's mineralGL effect styles the popup window itself).
    readonly property bool inline: ctx.onDesktop && Window.window !== null && Window.window === ctx.Window.window
    readonly property bool onGlass: inline && ctx.glass
    readonly property color ink: onGlass ? ctx.glassInk : Kirigami.Theme.textColor
    readonly property bool lightInk: ink.hslLightness > .5
    readonly property bool shadow: onGlass && ctx.cfg.textShadow && !ctx.adaptiveContrast
    readonly property color faint: Qt.rgba(ink.r, ink.g, ink.b, 0.14)

    readonly property var tabs: {
        const list = []
        if (ctx.cfg.showAi) list.push({ key: "ai", title: qsTr("AI") })
        if (ctx.cfg.showSystem) list.push({ key: "system", title: qsTr("System") })
        if (ctx.cfg.showGpu) list.push({ key: "gpu", title: qsTr("GPU") })
        return list
    }
    readonly property int current: Math.max(0, Math.min(tabs.length - 1, ctx.cfg.activeTab))
    readonly property string currentKey: tabs.length > 0 ? tabs[current].key : ""

    Layout.minimumWidth: 300
    Layout.minimumHeight: 300
    Layout.preferredWidth: 400
    Layout.preferredHeight: 540
    implicitWidth: 400
    implicitHeight: 540

    Pane { ctx: full.ctx; lightInk: full.lightInk; active: full.onGlass }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: full.inline ? 18 : Kirigami.Units.smallSpacing
        spacing: 10

        RowLayout {
            Layout.fillWidth: true
            spacing: 6
            T {
                Layout.fillWidth: true
                ink: full.ink; shadow: full.shadow
                text: qsTr("Usage")
                font.pixelSize: 15
                font.weight: Font.DemiBold
            }
            Repeater {
                model: full.tabs
                Rectangle {
                    id: tab
                    required property var modelData
                    required property int index
                    readonly property bool selected: index === full.current
                    implicitWidth: tabLabel.implicitWidth + 22
                    implicitHeight: 26
                    radius: height / 2
                    color: selected ? full.faint : (tabMouse.containsMouse ? Qt.rgba(full.ink.r, full.ink.g, full.ink.b, 0.07) : "transparent")
                    T {
                        id: tabLabel
                        anchors.centerIn: parent
                        ink: tab.selected ? full.ctx.accent(tab.modelData.key === "system" ? "cpu" : tab.modelData.key, full.lightInk) : full.ink
                        shadow: full.shadow
                        text: tab.modelData.title
                        font.weight: Font.DemiBold
                    }
                    MouseArea {
                        id: tabMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        onClicked: full.ctx.cfg.activeTab = tab.index
                    }
                }
            }
        }

        T {
            Layout.fillWidth: true
            visible: !full.ctx.snap
            ink: full.ink; shadow: full.shadow
            wrapMode: Text.WordWrap
            elide: Text.ElideNone
            text: qsTr("Waiting for the helper. No values are shown until it reports real data.")
        }

        Flickable {
            id: flick
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            visible: full.ctx.snap !== null
            contentWidth: width
            contentHeight: content.item ? content.item.implicitHeight : 0
            boundsBehavior: Flickable.StopAtBounds
            Loader {
                id: content
                width: flick.width
                readonly property var files: ({ ai: "AiTab.qml", system: "SystemTab.qml", gpu: "GpuTab.qml" })
                function reload() {
                    if (files[full.currentKey])
                        setSource(Qt.resolvedUrl(files[full.currentKey]), { ctx: full.ctx, ink: full.ink, shadow: full.shadow })
                    else
                        source = ""
                }
                Component.onCompleted: reload()
                Connections {
                    target: full
                    function onCurrentKeyChanged() { content.reload() }
                }
                onLoaded: {
                    item.ink = Qt.binding(() => full.ink)
                    item.shadow = Qt.binding(() => full.shadow)
                    flick.contentY = 0
                }
            }
        }
    }
}
