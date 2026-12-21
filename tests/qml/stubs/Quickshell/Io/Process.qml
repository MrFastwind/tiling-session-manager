import QtQuick

QtObject {
    property var command: []
    property bool running: false
    property StdioCollector stdout: null
    property StdioCollector stderr: null

    signal exited(int exitCode)
}
