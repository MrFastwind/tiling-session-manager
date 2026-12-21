import QtQuick

Item {
    property string text: ""
    property string placeholderText: ""
    implicitWidth: 160
    implicitHeight: 32

    signal textEdited()
    signal accepted()
}
