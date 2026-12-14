// SPDX-License-Identifier: GPL-3.0-or-later
import org.kde.plasma.configuration

ConfigModel {
    ConfigCategory {
        name: qsTr("General")
        icon: "preferences-system"
        source: "config/ConfigGeneral.qml"
    }
    ConfigCategory {
        name: qsTr("Appearance")
        icon: "preferences-desktop-theme"
        source: "config/ConfigAppearance.qml"
    }
}
