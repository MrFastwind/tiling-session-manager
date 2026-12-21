pragma Singleton
import QtQuick
import Quickshell
import Quickshell.Io

// Shared adapter between the DMS widget and the `tsm` CLI.
// All Process I/O is handled here: a command only completes after the process
// exited AND both stdout/stderr collectors finished, and commands are queued
// serially so refreshes are never dropped.
Singleton {
    id: root

    property string binaryPath: "tsm"
    property bool defaultScopeAll: false
    property bool scopeAll: false

    property bool binaryReady: false
    property string binaryVersion: ""
    property string binaryError: ""

    property var sessions: []
    property bool sessionsLoading: false
    property bool sessionsLoaded: false
    property string sessionsError: ""

    property var apps: []
    property bool appsLoading: false
    property bool appsLoaded: false
    property string appsError: ""
    property bool appsScopeAll: false
    property var appSelection: ({})

    readonly property int selectedCount: {
        const sel = root.appSelection
        let count = 0
        for (let i = 0; i < root.apps.length; i++) {
            if (sel[root.apps[i].id] === true)
                count++
        }
        return count
    }

    property bool busy: false
    property string activeOp: ""
    property var lastOperation: null

    property string _probedPath: ""
    property bool _scopeInitialized: false
    property var _queue: []
    property var _current: null
    property bool _active: false
    property string _stdout: ""
    property string _stderr: ""
    property bool _exitSeen: false
    property bool _outSeen: false
    property bool _errSeen: false
    property int _exitCode: -1

    signal saved(string name)
    signal restored(var report)
    signal renamed(string oldName, string newName)
    signal deleted(string name)

    function resolveBinary(raw) {
        var value = (raw === undefined || raw === null) ? "" : String(raw).trim()
        if (value.length >= 2) {
            const first = value[0]
            const last = value[value.length - 1]
            if ((first === '"' && last === '"') || (first === "'" && last === "'"))
                value = value.slice(1, -1).trim()
        }
        if (value.length === 0)
            return "tsm"
        if (value === "~")
            return Quickshell.env("HOME") || value
        if (value.indexOf("~/") === 0) {
            const home = Quickshell.env("HOME") || ""
            if (home.length > 0)
                return home + value.slice(1)
        }
        return value
    }

    function configure(rawBinary, defaultAll) {
        const resolved = root.resolveBinary(rawBinary)
        const nextDefault = defaultAll === true
        if (resolved !== root._probedPath) {
            root._probedPath = resolved
            root._cancelActiveRead()
            // Drop queued reads for the previous binary; finish active mutations first.
            const kept = []
            for (let i = 0; i < root._queue.length; i++) {
                const kind = root._queue[i].kind
                if (kind !== "list" && kind !== "apps" && kind !== "version")
                    kept.push(root._queue[i])
            }
            root._queue = kept
            root.sessionsLoading = false
            root.appsLoading = false
            root.binaryPath = resolved
            root.probe()
        }
        if (!root._scopeInitialized || root.defaultScopeAll !== nextDefault) {
            root.defaultScopeAll = nextDefault
            root.scopeAll = nextDefault
            root._scopeInitialized = true
        }
    }

    function probe() {
        root.binaryReady = false
        root.binaryError = ""
        root.binaryVersion = ""
        root.enqueue("version", ["--version"], 5000, {})
    }

    function _cancelActiveRead() {
        if (!root._active || !root._current)
            return
        const kind = root._current.kind
        if (kind !== "version" && kind !== "list" && kind !== "apps")
            return
        root._active = false
        opTimer.stop()
        proc.running = false
        root._current = null
        root._stdout = ""
        root._stderr = ""
        root.busy = false
        root.activeOp = ""
        root.sessionsLoading = false
        root.appsLoading = false
    }

    function _dropQueuedReads() {
        const kept = []
        for (let i = 0; i < root._queue.length; i++) {
            const kind = root._queue[i].kind
            if (kind !== "list" && kind !== "apps" && kind !== "version")
                kept.push(root._queue[i])
        }
        root._queue = kept
        root.sessionsLoading = false
        root.appsLoading = false
    }

    function retry() {
        root.binaryError = ""
        root.sessionsError = ""
        root.appsError = ""
        root.probe()
    }

    function refreshSessions() {
        root.enqueue("list", ["--json", "list"], 10000, {})
    }

    function refreshApps() {
        const args = ["--json", "apps"]
        if (root.scopeAll)
            args.push("--all")
        root.enqueue("apps", args, 10000, {
            scopeAll: root.scopeAll
        })
    }

    function setScopeAll(value) {
        const next = value === true
        if (root.scopeAll === next)
            return
        root.scopeAll = next
    }

    function toggleApp(id) {
        const next = Object.assign({}, root.appSelection)
        next[id] = next[id] !== true
        root.appSelection = next
    }

    function setAllApps(selected) {
        const next = {}
        const flag = selected === true
        for (let i = 0; i < root.apps.length; i++)
            next[root.apps[i].id] = flag && root.apps[i].included === true
        root.appSelection = next
    }

    function selectedWindowIds() {
        const ids = []
        const sel = root.appSelection
        for (let i = 0; i < root.apps.length; i++) {
            if (sel[root.apps[i].id] === true)
                ids.push(root.apps[i].id)
        }
        return ids
    }

    function clearLastOperation() {
        root.lastOperation = null
    }

    function saveSession(name) {
        const trimmed = String(name || "").trim()
        if (trimmed.length === 0) {
            root.lastOperation = {
                kind: "save",
                ok: false,
                message: "Enter a session name",
                detail: ""
            }
            return
        }
        const ids = root.selectedWindowIds()
        if (ids.length === 0) {
            root.lastOperation = {
                kind: "save",
                ok: false,
                message: "Select at least one window",
                detail: ""
            }
            return
        }
        const args = ["--json", "save", trimmed, "--force"]
        if (root.scopeAll)
            args.push("--all")
        for (let i = 0; i < ids.length; i++) {
            args.push("--include-window-id")
            args.push(String(ids[i]))
        }
        root.enqueue("save", args, 15000, {
            name: trimmed
        })
    }

    function restoreSession(name, targetWorkspace, toCurrentWorkspace) {
        const target = String(targetWorkspace || "").trim()
        const args = ["--json", "restore", name]
        if (toCurrentWorkspace === true) {
            args.push("--to-current-workspace")
        } else if (target.length > 0) {
            if (!/^[0-9]+$/.test(target)) {
                root.lastOperation = {
                    kind: "restore",
                    ok: false,
                    message: "Target workspace/tag must be a number",
                    detail: ""
                }
                return
            }
            args.push("--to-workspace")
            args.push(target)
        }
        // Restore can wait for many spawned windows; no adapter-side timeout.
        root.enqueue("restore", args, 0, {
            name: name
        })
    }

    function renameSession(oldName, newName) {
        const trimmed = String(newName || "").trim()
        if (trimmed.length === 0) {
            root.lastOperation = {
                kind: "rename",
                ok: false,
                message: "Enter a new session name",
                detail: ""
            }
            return
        }
        root.enqueue("rename", ["rename", oldName, trimmed], 10000, {
            oldName: oldName,
            newName: trimmed
        })
    }

    function deleteSession(name) {
        root.enqueue("delete", ["delete", name, "--yes"], 10000, {
            name: name
        })
    }

    function enqueue(kind, args, timeoutMs, meta) {
        // Coalesce pending read requests; mutations always run.
        if (kind === "list" || kind === "apps") {
            for (let i = root._queue.length - 1; i >= 0; i--) {
                if (root._queue[i].kind === kind)
                    root._queue.splice(i, 1)
            }
        }
        if (kind === "list") {
            root.sessionsLoading = true
            root.sessionsError = ""
        } else if (kind === "apps") {
            root.appsLoading = true
            root.appsError = ""
        }
        root._queue.push({
            kind: kind,
            args: args,
            timeoutMs: timeoutMs || 0,
            meta: meta || {}
        })
        root._pump()
    }

    function _pump() {
        if (root._active)
            return
        if (root._queue.length === 0) {
            root.busy = false
            root.activeOp = ""
            return
        }
        const op = root._queue.shift()
        root._current = op
        root._active = true
        root.busy = true
        root.activeOp = op.kind
        root._stdout = ""
        root._stderr = ""
        root._exitSeen = false
        root._outSeen = false
        root._errSeen = false
        root._exitCode = -1
        if (op.kind === "save" || op.kind === "restore" || op.kind === "rename" || op.kind === "delete")
            root.lastOperation = null
        op.bin = root.binaryPath
        if (op.timeoutMs > 0) {
            opTimer.interval = op.timeoutMs
            opTimer.restart()
        }
        console.log("[TsmClient]", "run", op.bin, op.args.join(" "))
        if (op.kind === "version") {
            // Probing through a shell fails fast when the binary does not exist.
            const script = 'command -v "$1" >/dev/null 2>&1 || { printf "Command not found: %s\\n" "$1" >&2; exit 127; }; exec "$1" --version'
            proc.command = ["/bin/sh", "-c", script, "sh", op.bin]
        } else {
            proc.command = [op.bin].concat(op.args)
        }
        proc.running = true
    }

    function _maybeComplete() {
        if (!root._active)
            return
        if (!root._exitSeen || !root._outSeen || !root._errSeen)
            return
        root._finishCurrent(false)
    }

    function _finishCurrent(timedOut) {
        if (!root._active)
            return
        root._active = false
        opTimer.stop()
        const op = root._current
        const out = root._stdout
        const err = root._stderr
        const code = root._exitCode
        root._current = null
        root._stdout = ""
        root._stderr = ""
        // Handle results only after all state was snapshotted: handlers may enqueue
        // follow-up commands (for example refreshSessions after save).
        root._handleResult(op, code, out, err, timedOut)
        root._pump()
    }

    function _parseJson(text) {
        const trimmed = String(text || "").trim()
        if (trimmed.length === 0)
            return { ok: false, error: "empty output", value: null }
        try {
            return { ok: true, error: "", value: JSON.parse(trimmed) }
        } catch (e) {
            return { ok: false, error: String(e), value: null }
        }
    }

    function _firstLine(text) {
        const lines = String(text || "").split("\n")
        for (let i = 0; i < lines.length; i++) {
            const line = lines[i].trim()
            if (line.length > 0)
                return line
        }
        return ""
    }

    function _errorText(op, code, out, err, timedOut) {
        const bin = (op && op.bin) ? op.bin : root.binaryPath
        let label = bin
        if (op && op.kind === "version") {
            label = bin + " --version"
        } else if (op && op.args) {
            const shown = op.args.filter(function (arg) {
                return arg !== "--json"
            }).slice(0, 2)
            if (shown.length > 0)
                label += " " + shown.join(" ")
        }
        if (timedOut)
            return "Timed out: " + label
        if (code === 127)
            return "Command not found: " + bin + " (check the binary path in plugin settings)"
        const fromErr = root._firstLine(err)
        if (fromErr.length > 0)
            return label + ": " + fromErr
        const fromOut = root._firstLine(out)
        if (fromOut.length > 0)
            return label + ": " + fromOut
        return label + " failed with exit code " + code
    }

    function _restoreFailures(report) {
        const entries = Array.isArray(report.entries) ? report.entries : []
        const lines = []
        for (let i = 0; i < entries.length; i++) {
            const entry = entries[i]
            if (entry.status === "failed")
                lines.push(entry.app_id + ": " + (entry.error || "failed"))
        }
        return lines.join("\n")
    }

    function _handleResult(op, code, out, err, timedOut) {
        if (!op)
            return
        const json = root._parseJson(out)
        const label = op.kind

        if (op.kind === "version") {
            if (code === 0 && !timedOut) {
                root.binaryReady = true
                root.binaryVersion = root._firstLine(out)
                root.binaryError = ""
            } else {
                root.binaryReady = false
                root.binaryError = root._errorText(op, code, out, err, timedOut)
                root._dropQueuedReads()
                console.warn("[TsmClient]", "version probe failed:", root.binaryError)
            }
            return
        }

        if (op.kind === "list") {
            root.sessionsLoading = false
            if (code === 0 && !timedOut && json.ok && Array.isArray(json.value)) {
                root.sessions = json.value
                root.sessionsLoaded = true
                root.sessionsError = ""
            } else if (code === 0 && !timedOut && !json.ok) {
                root.sessionsLoaded = true
                root.sessionsError = "Invalid JSON from tsm list: " + json.error
                console.warn("[TsmClient]", root.sessionsError)
            } else {
                root.sessionsLoaded = true
                root.sessionsError = root._errorText(op, code, out, err, timedOut)
                console.warn("[TsmClient]", root.sessionsError)
            }
            return
        }

        if (op.kind === "apps") {
            root.appsLoading = false
            if (code === 0 && !timedOut && json.ok && Array.isArray(json.value)) {
                root.apps = json.value
                root.appsScopeAll = op.meta.scopeAll === true
                root.appsLoaded = true
                root.appsError = ""
                const selection = {}
                for (let i = 0; i < root.apps.length; i++)
                    selection[root.apps[i].id] = root.apps[i].included === true
                root.appSelection = selection
            } else if (code === 0 && !timedOut && !json.ok) {
                root.appsError = "Invalid JSON from tsm apps: " + json.error
                console.warn("[TsmClient]", root.appsError)
            } else {
                root.appsError = root._errorText(op, code, out, err, timedOut)
                console.warn("[TsmClient]", root.appsError)
            }
            return
        }

        if (op.kind === "save") {
            if (code === 0 && !timedOut) {
                root.lastOperation = {
                    kind: "save",
                    ok: true,
                    message: "Saved '" + op.meta.name + "'",
                    detail: ""
                }
                root.saved(op.meta.name)
                root.refreshSessions()
            } else {
                const message = root._errorText(op, code, out, err, timedOut)
                root.lastOperation = {
                    kind: "save",
                    ok: false,
                    message: message,
                    detail: ""
                }
                console.warn("[TsmClient]", message)
            }
            return
        }

        if (op.kind === "restore") {
            const report = json.ok && json.value && typeof json.value === "object" && json.value.session !== undefined ? json.value : null
            if ((code === 0 || code === 1) && !timedOut && report !== null) {
                const failed = report.failed || 0
                const message = "Restored '" + report.session + "': " + (report.restored || 0) + " restored, " + (report.reused || 0) + " reused, " + (report.skipped || 0) + " skipped, " + failed + " failed"
                root.lastOperation = {
                    kind: "restore",
                    ok: code === 0 && failed === 0,
                    message: message,
                    detail: root._restoreFailures(report)
                }
                root.restored(report)
            } else {
                const message = root._errorText(op, code, out, err, timedOut)
                root.lastOperation = {
                    kind: "restore",
                    ok: false,
                    message: message,
                    detail: ""
                }
                console.warn("[TsmClient]", message)
            }
            return
        }

        if (op.kind === "rename") {
            if (code === 0 && !timedOut) {
                root.lastOperation = {
                    kind: "rename",
                    ok: true,
                    message: "Renamed '" + op.meta.oldName + "' to '" + op.meta.newName + "'",
                    detail: ""
                }
                root.renamed(op.meta.oldName, op.meta.newName)
                root.refreshSessions()
            } else {
                const message = root._errorText(op, code, out, err, timedOut)
                root.lastOperation = {
                    kind: "rename",
                    ok: false,
                    message: message,
                    detail: ""
                }
                console.warn("[TsmClient]", message)
            }
            return
        }

        if (op.kind === "delete") {
            if (code === 0 && !timedOut) {
                root.lastOperation = {
                    kind: "delete",
                    ok: true,
                    message: "Deleted '" + op.meta.name + "'",
                    detail: ""
                }
                root.deleted(op.meta.name)
                root.refreshSessions()
            } else {
                const message = root._errorText(op, code, out, err, timedOut)
                root.lastOperation = {
                    kind: "delete",
                    ok: false,
                    message: message,
                    detail: ""
                }
                console.warn("[TsmClient]", message)
            }
            return
        }

        console.warn("[TsmClient]", "unknown operation kind:", label)
    }

    Timer {
        id: opTimer
        repeat: false
        onTriggered: {
            if (!root._active)
                return
            console.warn("[TsmClient]", "command timed out:", root.activeOp, root.binaryPath)
            proc.running = false
            root._finishCurrent(true)
        }
    }

    Process {
        id: proc
        running: false

        stdout: StdioCollector {
            id: outCollector
            onStreamFinished: {
                if (!root._active)
                    return
                root._stdout = text || ""
                root._outSeen = true
                root._maybeComplete()
            }
        }

        stderr: StdioCollector {
            id: errCollector
            onStreamFinished: {
                if (!root._active)
                    return
                root._stderr = text || ""
                root._errSeen = true
                root._maybeComplete()
            }
        }

        onExited: function (code) {
            if (!root._active)
                return
            root._exitCode = code
            root._exitSeen = true
            root._maybeComplete()
        }
    }
}
