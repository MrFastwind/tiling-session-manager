import QtQuick

QtObject {
    property string settingKey: ""
    property string label: ""
    property string description: ""
    property bool defaultValue: false
    property bool value: defaultValue
    signal valueChanged()
}
