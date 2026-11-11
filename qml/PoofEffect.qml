import QtQuick
import MacDock

// The little cloud puff shown when an icon is dragged off the dock.
Item {
    id: poof

    property real size: 64
    width: size
    height: size

    Repeater {
        model: 7
        delegate: Rectangle {
            required property int index
            readonly property real angle: index / 7 * Math.PI * 2 + 0.4
            readonly property real dist: poof.size * (0.18 + 0.32 * poof.t)
            width: poof.size * (0.28 + 0.22 * poof.t)
            height: width
            radius: width / 2
            x: poof.width / 2 + Math.cos(angle) * dist - width / 2
            y: poof.height / 2 + Math.sin(angle) * dist * 0.8 - height / 2 - poof.t * poof.size * 0.15
            color: Theme.dark ? Qt.rgba(0.92, 0.92, 0.95, 1) : Qt.rgba(1, 1, 1, 1)
            border.color: Qt.rgba(0, 0, 0, 0.12)
            opacity: (1 - poof.t) * 0.95
        }
    }
    Rectangle {
        width: poof.size * (0.45 + 0.2 * poof.t)
        height: width
        radius: width / 2
        anchors.centerIn: parent
        color: Theme.dark ? Qt.rgba(0.92, 0.92, 0.95, 1) : "white"
        opacity: (1 - poof.t) * 0.9
    }

    property real t: 0
    NumberAnimation on t {
        from: 0
        to: 1
        duration: 420
        easing.type: Easing.OutCubic
        onFinished: poof.destroy()
    }
}
