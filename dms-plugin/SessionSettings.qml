import QtQuick
import qs.Common
import qs.Modules.Plugins

PluginSettings {
    id: root
    pluginId: "tilingSessionManager"

    StringSetting {
        settingKey: "binaryPath"
        label: "tsm binary"
        description: "Path or command name for the tiling-session-manager CLI. Use an absolute path if tsm is not in the compositor's PATH."
        placeholder: "tsm"
        defaultValue: "tsm"
    }

    ToggleSetting {
        settingKey: "defaultScopeAll"
        label: "Save all windows by default"
        description: "When off, the app selector shows only windows on the focused workspace/tag of the focused monitor. When on, it shows every window on every monitor."
        defaultValue: false
        onValueChanged: {
            if (root.pluginService) {
                // Scope is read on the next Save tab refresh.
            }
        }
    }
}
