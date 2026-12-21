import QtQuick
import QtQuick.Layouts
import Quickshell
import qs.Common
import qs.Widgets
import qs.DCommon.Widgets
import qs.Modules.Plugins
import "."

PluginComponent {
    id: root

    readonly property string configuredPath: (pluginData && pluginData.binaryPath !== undefined) ? pluginData.binaryPath : "tsm"
    readonly property bool configuredScopeAll: pluginData ? pluginData.defaultScopeAll === true : false

    property string tab: "sessions"
    property string localError: ""
    property string newName: ""
    property bool restoreCurrent: false
    property string renameTarget: ""
    property string renameText: ""
    property string deleteTarget: ""

    readonly property string adapterError: {
        if (TsmClient.binaryError.length > 0)
            return TsmClient.binaryError
        if (root.tab === "sessions" && TsmClient.sessionsError.length > 0)
            return TsmClient.sessionsError
        if (root.tab === "save" && TsmClient.appsError.length > 0)
            return TsmClient.appsError
        return ""
    }

    readonly property string statusMessage: {
        if (root.localError.length > 0)
            return root.localError
        if (TsmClient.lastOperation && TsmClient.lastOperation.message)
            return TsmClient.lastOperation.message
        return ""
    }

    readonly property bool statusIsError: root.localError.length > 0 || (TsmClient.lastOperation !== null && TsmClient.lastOperation && !TsmClient.lastOperation.ok)

    readonly property string statusDetail: {
        if (root.localError.length > 0)
            return ""
        if (TsmClient.lastOperation && TsmClient.lastOperation.detail)
            return TsmClient.lastOperation.detail
        return ""
    }

    function syncSettings() {
        TsmClient.configure(root.configuredPath, root.configuredScopeAll)
    }

    function refreshActive() {
        if (root.tab === "save")
            TsmClient.refreshApps()
        else
            TsmClient.refreshSessions()
    }

    function retryAll() {
        root.localError = ""
        TsmClient.retry()
        root.refreshActive()
    }

    function openTab(next) {
        root.tab = next
        root.localError = ""
        if (next === "save")
            TsmClient.refreshApps()
        else
            TsmClient.refreshSessions()
    }

    function restoreSession(name) {
        root.localError = ""
        TsmClient.clearLastOperation()
        TsmClient.restoreSession(name, root.restoreCurrent)
    }

    function startSave() {
        root.localError = ""
        TsmClient.clearLastOperation()
        if (root.newName.trim().length === 0) {
            root.localError = "Enter a session name"
            return
        }
        if (TsmClient.selectedCount === 0) {
            root.localError = "Select at least one window"
            return
        }
        TsmClient.saveSession(root.newName)
    }

    function startRename() {
        root.localError = ""
        TsmClient.clearLastOperation()
        if (root.renameText.trim().length === 0) {
            root.localError = "Enter a new session name"
            return
        }
        TsmClient.renameSession(root.renameTarget, root.renameText)
    }

    function startDelete() {
        root.localError = ""
        TsmClient.clearLastOperation()
        TsmClient.deleteSession(root.deleteTarget)
    }

    function toggleScope() {
        root.localError = ""
        TsmClient.setScopeAll(!TsmClient.scopeAll)
        TsmClient.refreshApps()
    }

    onPluginDataChanged: syncSettings()
    onPluginServiceChanged: syncSettings()
    onInteractionActiveChanged: {
        if (!interactionActive)
            return
        root.localError = ""
        syncSettings()
        root.refreshActive()
    }

    Connections {
        target: TsmClient

        function onSaved(name) {
            root.newName = ""
            root.localError = ""
            root.tab = "sessions"
        }

        function onRenamed(oldName, newName) {
            root.renameTarget = ""
            root.renameText = ""
        }

        function onDeleted(name) {
            root.deleteTarget = ""
        }
    }

    horizontalBarPill: Component {
        Row {
            spacing: Theme.spacingXS
            anchors.verticalCenter: parent.verticalCenter

            DIcon {
                name: "layers"
                size: Theme.barIconSize(root.barThickness, undefined, root.barConfig?.maximizeWidgetIcons, root.barConfig?.iconScale)
                color: Theme.widgetIconColor
                anchors.verticalCenter: parent.verticalCenter
            }
        }
    }

    verticalBarPill: Component {
        Column {
            spacing: Theme.hairline(root.dpr)
            anchors.horizontalCenter: parent.horizontalCenter

            DIcon {
                name: "layers"
                size: Theme.barIconSize(root.barThickness, undefined, root.barConfig?.maximizeWidgetIcons, root.barConfig?.iconScale)
                color: Theme.widgetIconColor
                anchors.horizontalCenter: parent.horizontalCenter
            }
        }
    }

    popoutWidth: 440
    popoutHeight: 600

    popoutContent: Component {
        PopoutComponent {
            id: popout

            headerText: "Tiling Session Manager"
            detailsText: TsmClient.busy ? "Running " + TsmClient.activeOp + "..." : (TsmClient.binaryError.length > 0 ? "tsm unavailable" : (TsmClient.binaryVersion.length > 0 ? TsmClient.binaryVersion : "Save, restore, rename, delete window sessions"))

            Column {
                width: parent.width
                spacing: Theme.spacingS

                Row {
                    spacing: Theme.spacingS
                    width: parent.width

                    DButton {
                        text: "Sessions"
                        iconName: "bookmarks"
                        onClicked: root.openTab("sessions")
                    }

                    DButton {
                        text: "Save"
                        iconName: "add"
                        onClicked: root.openTab("save")
                    }

                    DButton {
                        text: "Refresh"
                        iconName: "refresh"
                        enabled: !TsmClient.busy
                        onClicked: {
                            root.localError = ""
                            root.refreshActive()
                        }
                    }
                }

                // Adapter error banner (wrong binary, tsm failure, timeout, bad JSON)
                StyledRect {
                    visible: root.adapterError.length > 0
                    width: parent.width
                    height: errorColumn.implicitHeight + Theme.spacingM * 2
                    radius: Theme.cornerRadius
                    color: Theme.surfaceContainerHigh

                    Column {
                        id: errorColumn
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.verticalCenter: parent.verticalCenter
                        anchors.margins: Theme.spacingM
                        spacing: Theme.spacingS

                        StyledText {
                            text: "Adapter error"
                            color: Theme.error
                            font.pixelSize: Theme.fontSizeMedium
                            font.weight: Font.Medium
                        }

                        StyledText {
                            text: root.adapterError
                            color: Theme.error
                            font.pixelSize: Theme.fontSizeSmall
                            wrapMode: Text.WordWrap
                            width: parent.width
                        }

                        DButton {
                            text: "Retry"
                            iconName: "refresh"
                            enabled: !TsmClient.busy
                            onClicked: root.retryAll()
                        }
                    }
                }

                // Sessions view
                Column {
                    visible: root.tab === "sessions"
                    width: parent.width
                    spacing: Theme.spacingS

                    Row {
                        width: parent.width
                        spacing: Theme.spacingS

                        DButton {
                            id: targetToggle
                            readonly property bool savedMode: !root.restoreCurrent
                            text: ""
                            iconName: targetToggle.savedMode ? "bookmarks" : "my_location"
                            variant: targetToggle.savedMode ? "filled" : "outlined"
                            tooltipText: targetToggle.savedMode ? "Target: saved workspace/tag (selected). Click to restore into current workspace/tag." : "Target: current workspace/tag. Click to restore into saved workspace/tag."
                            width: 40
                            minimumWidth: 0
                            maximumWidth: 40
                            enabled: !TsmClient.busy
                            onClicked: {
                                root.restoreCurrent = !root.restoreCurrent
                                root.localError = ""
                            }
                        }

                        StyledText {
                            text: targetToggle.savedMode ? "Saved workspace/tag" : "Current workspace/tag"
                            color: Theme.surfaceText
                            opacity: 0.75
                            font.pixelSize: Theme.fontSizeSmall
                            anchors.verticalCenter: parent.verticalCenter
                        }
                    }

                    StyledText {
                        visible: TsmClient.sessionsLoading && TsmClient.sessions.length === 0
                        text: "Loading sessions..."
                        color: Theme.surfaceText
                        opacity: 0.7
                        font.pixelSize: Theme.fontSizeSmall
                    }

                    ListView {
                        visible: TsmClient.sessions.length > 0
                        width: parent.width
                        height: 300
                        boundsBehavior: Flickable.StopAtBounds
                        clip: true
                        spacing: Theme.spacingS
                        model: TsmClient.sessions

                        delegate: StyledRect {
                            required property var modelData
                            width: ListView.view.width
                            height: sessionColumn.implicitHeight + Theme.spacingM * 2
                            radius: Theme.cornerRadius
                            color: Theme.surfaceContainerHigh

                            Column {
                                id: sessionColumn
                                anchors.left: parent.left
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                anchors.margins: Theme.spacingM
                                spacing: Theme.spacingS

                                Row {
                                    width: parent.width
                                    spacing: Theme.spacingS

                                    StyledText {
                                        text: modelData.name
                                        color: Theme.surfaceText
                                        font.pixelSize: Theme.fontSizeMedium
                                        font.weight: Font.Medium
                                        elide: Text.ElideRight
                                        width: Math.min(implicitWidth, sessionColumn.width - countText.implicitWidth - Theme.spacingS)
                                    }

                                    StyledText {
                                        id: countText
                                        text: (modelData.windows ? modelData.windows.length : 0) + " windows"
                                        color: Theme.surfaceText
                                        opacity: 0.65
                                        font.pixelSize: Theme.fontSizeSmall
                                        anchors.verticalCenter: parent.verticalCenter
                                    }
                                }

                                Row {
                                    spacing: Theme.spacingS

                                    DButton {
                                        text: "Restore"
                                        iconName: "restore"
                                        enabled: !TsmClient.busy
                                        onClicked: root.restoreSession(modelData.name)
                                    }

                                    DButton {
                                        text: "Rename"
                                        iconName: "edit"
                                        enabled: !TsmClient.busy
                                        onClicked: {
                                            root.renameTarget = modelData.name
                                            root.renameText = modelData.name
                                            root.deleteTarget = ""
                                            root.localError = ""
                                        }
                                    }

                                    DButton {
                                        text: "Delete"
                                        iconName: "delete"
                                        enabled: !TsmClient.busy
                                        onClicked: {
                                            root.deleteTarget = modelData.name
                                            root.renameTarget = ""
                                            root.localError = ""
                                        }
                                    }
                                }

                                Row {
                                    visible: root.renameTarget === modelData.name
                                    width: parent.width
                                    spacing: Theme.spacingS

                                    DTextField {
                                        width: parent.width - applyRenameButton.width - cancelRenameButton.width - Theme.spacingS * 2
                                        text: root.renameText
                                        placeholderText: "New name"
                                        onTextEdited: root.renameText = text
                                        onAccepted: root.startRename()
                                    }

                                    DButton {
                                        id: applyRenameButton
                                        text: "Save"
                                        iconName: "check"
                                        enabled: !TsmClient.busy
                                        onClicked: root.startRename()
                                    }

                                    DButton {
                                        id: cancelRenameButton
                                        text: "Cancel"
                                        enabled: !TsmClient.busy
                                        onClicked: root.renameTarget = ""
                                    }
                                }

                                Row {
                                    visible: root.deleteTarget === modelData.name
                                    spacing: Theme.spacingS

                                    StyledText {
                                        text: "Delete this session?"
                                        color: Theme.error
                                        font.pixelSize: Theme.fontSizeSmall
                                        anchors.verticalCenter: parent.verticalCenter
                                    }

                                    DButton {
                                        text: "Confirm"
                                        iconName: "delete"
                                        enabled: !TsmClient.busy
                                        onClicked: root.startDelete()
                                    }

                                    DButton {
                                        text: "Cancel"
                                        enabled: !TsmClient.busy
                                        onClicked: root.deleteTarget = ""
                                    }
                                }
                            }
                        }
                    }

                    StyledText {
                        visible: TsmClient.sessionsLoaded && !TsmClient.sessionsLoading && TsmClient.sessionsError.length === 0 && TsmClient.binaryError.length === 0 && TsmClient.sessions.length === 0
                        text: "No sessions yet. Open Save to create one from the current workspace/tag."
                        color: Theme.surfaceText
                        opacity: 0.7
                        font.pixelSize: Theme.fontSizeSmall
                        wrapMode: Text.WordWrap
                        width: parent.width
                    }
                }

                // Save view
                Column {
                    visible: root.tab === "save"
                    width: parent.width
                    spacing: Theme.spacingS

                    DTextField {
                        width: parent.width
                        placeholderText: "Session name"
                        text: root.newName
                        onTextEdited: root.newName = text
                        onAccepted: root.startSave()
                    }

                    DButton {
                        text: TsmClient.scopeAll ? "Scope: All windows" : "Scope: Current workspace/tag"
                        iconName: "filter_list"
                        enabled: !TsmClient.busy
                        width: parent.width
                        onClicked: root.toggleScope()
                    }

                    Row {
                        spacing: Theme.spacingS
                        width: parent.width

                        DButton {
                            text: "Select included"
                            iconName: "check_box"
                            enabled: !TsmClient.busy && TsmClient.apps.length > 0
                            width: (parent.width - Theme.spacingS) / 2
                            onClicked: TsmClient.setAllApps(true)
                        }

                        DButton {
                            text: "Clear"
                            iconName: "check_box_outline_blank"
                            enabled: !TsmClient.busy && TsmClient.selectedCount > 0
                            width: (parent.width - Theme.spacingS) / 2
                            onClicked: TsmClient.setAllApps(false)
                        }
                    }

                    StyledText {
                        visible: TsmClient.appsLoading && TsmClient.apps.length === 0
                        text: "Loading windows..."
                        color: Theme.surfaceText
                        opacity: 0.7
                        font.pixelSize: Theme.fontSizeSmall
                    }

                    ListView {
                        visible: TsmClient.apps.length > 0
                        width: parent.width
                        height: 240
                        clip: true
                        boundsBehavior: Flickable.StopAtBounds
                        spacing: Theme.spacingXS
                        model: TsmClient.apps

                        delegate: StyledRect {
                            id: appRowRect
                            required property var modelData
                            readonly property bool checked: {
                                const sel = TsmClient.appSelection
                                return sel[modelData.id] === true
                            }
                            width: ListView.view.width
                            height: appRow.implicitHeight + Theme.spacingS * 2
                            radius: Theme.cornerRadius
                            color: checked ? Theme.chipSurface : Theme.surfaceContainerHigh
                            opacity: modelData.included ? 1.0 : 0.65

                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: TsmClient.toggleApp(modelData.id)
                            }

                            Row {
                                id: appRow
                                anchors.left: parent.left
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                anchors.margins: Theme.spacingM
                                spacing: Theme.spacingS

                                DIcon {
                                    name: appRowRect.checked ? "check_box" : "check_box_outline_blank"
                                    size: Theme.iconSize
                                    color: appRowRect.checked ? Theme.primary : Theme.surfaceText
                                    anchors.verticalCenter: parent.verticalCenter
                                }

                                Column {
                                    width: parent.width - Theme.iconSize - Theme.spacingS
                                    spacing: 2

                                    Row {
                                        width: parent.width
                                        spacing: Theme.spacingS

                                        StyledText {
                                            text: modelData.app_id
                                            color: Theme.surfaceText
                                            font.pixelSize: Theme.fontSizeMedium
                                            font.weight: Font.Medium
                                            elide: Text.ElideRight
                                            wrapMode: Text.NoWrap
                                            width: Math.max(0, parent.width - whereText.implicitWidth - Theme.spacingS)
                                        }

                                        StyledText {
                                            id: whereText
                                            text: modelData.monitor + " " + modelData.workspace.kind + ":" + modelData.workspace.value
                                            color: Theme.surfaceText
                                            opacity: 0.6
                                            font.pixelSize: Theme.fontSizeSmall
                                            elide: Text.ElideRight
                                            wrapMode: Text.NoWrap
                                            anchors.verticalCenter: parent.verticalCenter
                                        }
                                    }

                                    StyledText {
                                        text: modelData.title
                                        color: Theme.surfaceText
                                        opacity: 0.75
                                        font.pixelSize: Theme.fontSizeSmall
                                        elide: Text.ElideRight
                                        wrapMode: Text.NoWrap
                                        width: parent.width
                                    }
                                }
                            }
                        }
                    }

                    StyledText {
                        visible: TsmClient.appsLoaded && !TsmClient.appsLoading && TsmClient.appsError.length === 0 && TsmClient.binaryError.length === 0 && TsmClient.apps.length === 0
                        text: "No windows found in this scope."
                        color: Theme.surfaceText
                        opacity: 0.7
                        font.pixelSize: Theme.fontSizeSmall
                        width: parent.width
                    }

                    DButton {
                        text: TsmClient.selectedCount > 0 ? "Save session (" + TsmClient.selectedCount + " of " + TsmClient.apps.length + " windows)" : "Save session (0 selected)"
                        iconName: "save"
                        enabled: !TsmClient.busy && TsmClient.selectedCount > 0 && root.newName.trim().length > 0
                        width: parent.width
                        onClicked: root.startSave()
                    }
                }

                // Operation / validation status
                Column {
                    visible: root.statusMessage.length > 0
                    width: parent.width
                    spacing: 2

                    StyledText {
                        text: root.statusMessage
                        color: root.statusIsError ? Theme.error : Theme.primary
                        font.pixelSize: Theme.fontSizeSmall
                        wrapMode: Text.WordWrap
                        maximumLineCount: 3
                        elide: Text.ElideRight
                        width: parent.width
                    }

                    StyledText {
                        visible: root.statusDetail.length > 0
                        text: root.statusDetail
                        color: Theme.error
                        font.pixelSize: Theme.fontSizeSmall
                        wrapMode: Text.WordWrap
                        maximumLineCount: 4
                        elide: Text.ElideRight
                        width: parent.width
                    }
                }
            }
        }
    }
}
