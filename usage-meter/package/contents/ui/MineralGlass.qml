// SPDX-License-Identifier: GPL-3.0-or-later
// The shared mineralGL pane. It reads the active material from the effect's
// settings, so switching materials restyles this widget with the others.
import QtQuick
import org.mineralgl

LiquidGlass {
    tint: useLightInk ? "black" : "white"
}
