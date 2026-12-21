import QtQuick

Item {
    property var pluginData: ({})
    property var pluginService: null
    property bool interactionActive: false
    property real barThickness: 40
    property real barConfig: null
    property real dpr: 1
    property Component horizontalBarPill: null
    property Component verticalBarPill: null
    property Component popoutContent: null
    property real popoutWidth: 400
    property real popoutHeight: 400

    signal pluginDataChanged()
    signal pluginServiceChanged()
    signal interactionActiveChanged()
}
