import QtQuick
import QtQuick.Window
import MacDock

// A Liquid Glass slab. The item's own bounds are the glass body; the drop
// shadow is painted outside them (within `shadowMargin`).
Item {
    id: root

    property real radius: 16
    property real shadowMargin: Theme.shadowMargin
    property real rimWidth: 1.4
    property color tint: Theme.glassTint
    property color rimColor: Theme.glassRim
    property color borderColor: Theme.glassBorder
    property color shadowColor: Theme.glassShadow
    property real lensAmount: Theme.liquid ? 0 : 1

    // Performance themes: a plain rounded rectangle (no shader, no shadow).
    Rectangle {
        anchors.fill: parent
        visible: Theme.solid
        radius: root.radius
        color: root.tint
        border.width: 1
        border.color: root.borderColor
    }

    ShaderEffect {
        visible: !Theme.solid
        anchors.fill: parent
        anchors.margins: -root.shadowMargin

        readonly property size itemSize: Qt.size(width, height)
        readonly property real radius: root.radius
        readonly property real margin: root.shadowMargin
        readonly property real rimWidth: root.rimWidth
        readonly property real dpr: Screen.devicePixelRatio > 0 ? Screen.devicePixelRatio : 1
        readonly property color tint: root.tint
        readonly property color rimColor: root.rimColor
        readonly property color borderColor: root.borderColor
        readonly property color shadowColor: root.shadowColor
        readonly property real lensAmount: root.lensAmount

        fragmentShader: "qrc:/qt/qml/MacDock/shaders/glass.frag.qsb"
    }
}
