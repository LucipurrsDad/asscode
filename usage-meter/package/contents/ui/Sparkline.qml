// SPDX-License-Identifier: GPL-3.0-or-later
// Line (or bars) over an in-memory list of samples; null samples leave a gap.
import QtQuick

Canvas {
    id: canvas
    property var values: []
    property real maximum: 100      // <= 0: scale to the largest sample
    property color accent: "#75d2ff"
    property bool bars: false
    property int slots: 180

    implicitHeight: 26
    onValuesChanged: if (visible) requestPaint()
    onVisibleChanged: if (visible) requestPaint()
    onAccentChanged: requestPaint()
    onWidthChanged: requestPaint()

    onPaint: {
        const ctx = getContext("2d")
        ctx.reset()
        const n = values.length
        if (n === 0 || width <= 0) return
        let top = maximum
        if (top <= 0) {
            top = 1
            for (let i = 0; i < n; i++) if (values[i] !== null && values[i] > top) top = values[i]
        }
        const count = Math.max(slots, n)
        const step = width / (bars ? count : Math.max(1, count - 1))
        const offset = count - n
        const h = height - 2
        if (bars) {
            ctx.fillStyle = accent
            for (let i = 0; i < n; i++) {
                if (values[i] === null) continue
                const bh = Math.max(values[i] > 0 ? 1.5 : 0, h * Math.min(1, values[i] / top))
                ctx.fillRect((offset + i) * step + 0.5, height - bh, Math.max(1, step - 1.5), bh)
            }
            return
        }
        ctx.lineWidth = 1.5
        ctx.strokeStyle = accent
        ctx.lineJoin = "round"
        let open = false
        let firstX = 0
        let lastX = 0
        const fill = Qt.rgba(accent.r, accent.g, accent.b, 0.18)
        function close() {
            if (!open) return
            ctx.stroke()
            ctx.lineTo(lastX, height)
            ctx.lineTo(firstX, height)
            ctx.closePath()
            ctx.fillStyle = fill
            ctx.fill()
            open = false
        }
        for (let i = 0; i < n; i++) {
            if (values[i] === null) { close(); continue }
            const x = (offset + i) * step
            const y = 1 + h * (1 - Math.min(1, values[i] / top))
            if (!open) { ctx.beginPath(); ctx.moveTo(x, y); firstX = x; open = true }
            else ctx.lineTo(x, y)
            lastX = x
        }
        close()
    }
}
