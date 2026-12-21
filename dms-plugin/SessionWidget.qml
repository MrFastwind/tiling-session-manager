import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import qs.Common
import qs.Widgets
import qs.DCommon.Widgets
import qs.Modules.Plugins

PluginComponent {
    id: root

    readonly property string binPath: (pluginData.binaryPath || "tsm").trim()
    property bool scopeAll: pluginData.defaultScopeAll ?? false

    property var sessions: []
    property var apps: []
    property var checks: ({})
    property string tab: "sessions"

    property bool busy: false
    property string pendingKind: ""
    property string status: ""
    property bool statusError: false

    property string newName: ""
    property string targetWorkspace: ""
    property string renameTarget: ""
    property string renameText: ""
    property string deleteTarget: ""

    function notify(text, isError) {
        status = text
        statusError = isError
    }

    function refreshSessions() {
        if (busy)
            return
        runTsm(["list", "--json"], "list")
    }

    function refreshApps() {
        if (busy)
            return
        var args = ["apps"]
        if (scopeAll)
            args.push("--all")
        args.push("--json")
        runTsm(args, "apps")
    }

    function openTab(next) {
        tab = next
        status = ""
        statusError = false
        if (next === "save")
            refreshApps()
        else
            refreshSessions()
    }

    function runTsm(args, kind) {
        if (busy)
            return
        busy = true
        pendingKind = kind
        execOut.text = ""
        execErr.text = ""
        execProc.command = [binPath].concat(args)
        execProc.running = true
    }

    function handleExit(code, out, err) {
        busy = false
        var kind = pendingKind
        pendingKind = ""

        if (code !== 0 && kind !== "restore") {
            notify((err.trim() || out.trim() || "tsm failed").split("\n")[0], true)
            return
        }

        var data = null
        var trimmed = out.trim()
        if (trimmed.length > 0) {
            try {
                data = JSON.parse(trimmed)
            } catch (e) {
                data = null
            }
        }

        if (kind === "list") {
            sessions = Array.isArray(data) ? data : []
        } else if (kind === "apps") {
            apps = Array.isArray(data) ? data : []
            var nextChecks = {}
            for (var i = 0; i < apps.length; i++)
                nextChecks[apps[i].id] = apps[i].included
            checks = nextChecks
        } else if (kind === "save") {
            newName = ""
            tab = "sessions"
            notify("Session saved", false)
            refreshSessions()
        } else if (kind === "rename") {
            renameTarget = ""
            renameText = ""
            notify("Session renamed", false)
            refreshSessions()
        } else if (kind === "delete") {
            deleteTarget = ""
            notify("Session deleted", false)
            refreshSessions()
        } else if (kind === "restore") {
            if (data && data.session) {
                var failed = data.failed || 0
                notify("Restored '" + data.session + "': " + (data.restored || 0) + " restored, " + (data.reused || 0) + " reused, " + (data.skipped || 0) + " skipped, " + failed + " failed", failed > 0)
            } else {
                notify((err.trim() || out.trim() || "restore failed").split("\n")[0], true)
            }
        }
    }

    function toggleApp(id) {
        var next = Object.assign({}, checks)
        next[id] = !next[id]
        checks = next
    }

    function selectedApps() {
        var ids = []
        var seen = {}
        for (var i = 0; i < apps.length; i++) {
            var a = apps[i]
            if (checks[a.id] && !seen[a.app_id]) {
                seen[a.app_id] = true
                ids.push(a.app_id)
            }
        }
        return ids
    }

    function saveSession() {
        var name = newName.trim()
        if (name.length === 0) {
            notify("Enter a session name", true)
            return
        }
        var ids = selectedApps()
        if (ids.length === 0) {
            notify("Select at least one app", true)
            return
        }
        var args = ["save", name, "--force"]
        if (scopeAll)
            args.push("--all")
        for (var i = 0; i < ids.length; i++) {
            args.push("--include-app")
            args.push(ids[i])
        }
        runTsm(args, "save")
    }

    function restoreSession(name) {
        var args = ["restore", name, "--json"]
        var target = targetWorkspace.trim()
        if (target.length > 0) {
            if (!/^[0-9]+$/.test(target)) {
                notify("Target workspace/tag must be a number", true)
                return
            }
            args.push("--to-workspace")
            args.push(target)
        }
        runTsm(args, "restore")
    }

    function applyRename() {
        var next = renameText.trim()
        if (next.length === 0) {
            notify("Enter a new session name", true)
            return
        }
        runTsm(["rename", renameTarget, next], "rename")
    }

    function applyDelete() {
        runTsm(["delete", deleteTarget, "--yes"], "delete")
    }

    onPluginServiceChanged: {
        if (pluginService)
            refreshSessions()
    }

    Component.onCompleted: refreshSessions()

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
    popoutHeight: 560

    popoutContent: Component {
        PopoutComponent {
            id: popout

            headerText: "Tiling Session Manager"
            detailsText: root.busy ? "Working..." : (root.status.length > 0 ? root.status : "Save, restore, rename, delete window sessions")

            Column {
                width: parent.width
                spacing: Theme.spacingM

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
                        enabled: !root.busy
                        onClicked: root.tab === "save" ? root.refreshApps() : root.refreshSessions()
                    }
                }

                // Sessions view
                Column {
                    visible: root.tab === "sessions"
                    width: parent.width
                    spacing: Theme.spacingS

                    DTextField {
                        id: targetField
                        width: parent.width
                        placeholderText: "Target workspace/tag (optional, shifts all saved ones)"
                        text: root.targetWorkspace
                        onTextEdited: root.targetWorkspace = text
                    }

                    ListView {
                        width: parent.width
                        height: 340
                        clip: true
                        spacing: Theme.spacingS
                        model: root.sessions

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
                                        enabled: !root.busy
                                        onClicked: root.restoreSession(modelData.name)
                                    }

                                    DButton {
                                        text: "Rename"
                                        iconName: "edit"
                                        enabled: !root.busy
                                        onClicked: {
                                            root.renameTarget = modelData.name
                                            root.renameText = modelData.name
                                            root.deleteTarget = ""
                                        }
                                    }

                                    DButton {
                                        text: "Delete"
                                        iconName: "delete"
                                        enabled: !root.busy
                                        onClicked: {
                                            root.deleteTarget = modelData.name
                                            root.renameTarget = ""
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
                                        onAccepted: root.applyRename()
                                    }

                                    DButton {
                                        id: applyRenameButton
                                        text: "Save"
                                        iconName: "check"
                                        enabled: !root.busy
                                        onClicked: root.applyRename()
                                    }

                                    DButton {
                                        id: cancelRenameButton
                                        text: "Cancel"
                                        enabled: !root.busy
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
                                        enabled: !root.busy
                                        onClicked: root.applyDelete()
                                    }

                                    DButton {
                                        text: "Cancel"
                                        enabled: !root.busy
                                        onClicked: root.deleteTarget = ""
                                    }
                                }
                            }
                        }
                    }

                    StyledText {
                        visible: root.sessions.length === 0 && !root.busy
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
                        onAccepted: root.saveSession()
                    }

                    Row {
                        spacing: Theme.spacingS

                        DButton {
                            text: root.scopeAll ? "Scope: All windows" : "Scope: Current workspace/tag"
                            iconName: "filter_list"
                            enabled: !root.busy
                            onClicked: {
                                root.scopeAll = !root.scopeAll
                                root.refreshApps()
                            }
                        }
                    }

                    ListView {
                        width: parent.width
                        height: 280
                        clip: true
                        spacing: Theme.spacingXS
                        model: root.apps

                        delegate: StyledRect {
                            required property var modelData
                            readonly property bool checked: root.checks[modelData.id] === true
                            width: ListView.view.width
                            height: appRow.implicitHeight + Theme.spacingS * 2
                            radius: Theme.cornerRadius
                            color: checked ? Theme.chipSurface : Theme.surfaceContainerHigh
                            opacity: modelData.included ? 1.0 : 0.6

                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: root.toggleApp(modelData.id)
                            }

                            Row {
                                id: appRow
                                anchors.left: parent.left
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                anchors.margins: Theme.spacingM
                                spacing: Theme.spacingS

                                DIcon {
                                    name: checked ? "check_box" : "check_box_outline_blank"
                                    size: Theme.iconSize
                                    color: checked ? Theme.primary : Theme.surfaceText
                                    anchors.verticalCenter: parent.verticalCenter
                                }

                                Column {
                                    width: parent.width - Theme.iconSize - Theme.spacingS
                                    spacing: 2

                                    StyledText {
                                        text: modelData.app_id
                                        color: Theme.surfaceText
                                        font.pixelSize: Theme.fontSizeMedium
                                        font.weight: Font.Medium
                                        elide: Text.ElideRight
                                        width: parent.width
                                    }

                                    StyledText {
                                        text: modelData.title + "  •  " + modelData.monitor + " " + modelData.workspace.kind + ":" + modelData.workspace.value
                                        color: Theme.surfaceText
                                        opacity: 0.65
                                        font.pixelSize: Theme.fontSizeSmall
                                        elide: Text.ElideRight
                                        width: parent.width
                                    }
                                }
                            }
                        }
                    }

                    StyledText {
                        visible: root.apps.length === 0 && !root.busy
                        text: "No windows found in this scope."
                        color: Theme.surfaceText
                        opacity: 0.7
                        font.pixelSize: Theme.fontSizeSmall
                        width: parent.width
                    }

                    Row {
                        spacing: Theme.spacingS

                        DButton {
                            text: "Save session"
                            iconName: "save"
                            enabled: !root.busy
                            onClicked: root.saveSession()
                        }
                    }
                }

                StyledText {
                    visible: root.status.length > 0
                    text: root.status
                    color: root.statusError ? Theme.error : Theme.primary
                    font.pixelSize: Theme.fontSizeSmall
                    wrapMode: Text.WordWrap
                    width: parent.width
                }
            }
        }
    }

    Process {
        id: execProc
        command: [root.binPath]
        stdout: StdioCollector {
            id: execOut
        }
        stderr: StdioCollector {
            id: execErr
        }
        onExited: function (code) {
            root.handleExit(code, execOut.text, execErr.text)
        }
    }
}
