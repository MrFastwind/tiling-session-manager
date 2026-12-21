import QtQuick

Item {
    property string text: ""
    property string iconName: ""
    property string variant: "filled"
    property var tooltipText: null
    property bool enabled: true
    property real minimumWidth: 0
    property real maximumWidth: Infinity
    implicitWidth: 80
    implicitHeight: 32

    signal clicked()
}
