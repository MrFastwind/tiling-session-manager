pragma Singleton
import QtQuick

QtObject {
    readonly property real spacingXS: 4
    readonly property real spacingS: 8
    readonly property real spacingM: 16
    readonly property real cornerRadius: 8
    readonly property real fontSizeSmall: 12
    readonly property real fontSizeMedium: 14
    readonly property real fontSizeLarge: 18
    readonly property real iconSize: 18

    readonly property color primary: "#d0bcff"
    readonly property color error: "#f2b8b5"
    readonly property color surfaceText: "#ffffff"
    readonly property color chipSurface: "#333333"
    readonly property color surfaceContainerHigh: "#222222"
    readonly property color widgetIconColor: "#ffffff"

    function barIconSize(barThickness, offset, maximize, scale) {
        return 16
    }

    function hairline(dpr) {
        return 1
    }
}
