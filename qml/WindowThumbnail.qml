import QtQuick
import org.kde.kirigami as Kirigami
import org.kde.pipewire as PipeWire
import org.kde.taskmanager as TaskManager
import MacDock

// A live window thumbnail (KWin screencast over PipeWire) with title and a
// macOS "traffic light" close button.
Item {
    id: thumb

    property string uuid
    property string title
    property bool minimized
    property bool active
    property var appIcon
    property real thumbW: 200
    property real thumbH: 120
    readonly property real pad: 8
    readonly property real titleH: 22
    readonly property bool hovered: mouse.containsMouse || closeMouse.containsMouse

    signal activateRequested()
    signal closeRequested()

    width: thumbW + 2 * pad
    height: thumbH + titleH + 2 * pad

    Rectangle {
        anchors.fill: parent
        radius: 11
        color: thumb.hovered ? Theme.hover : "transparent"
        Behavior on color { ColorAnimation { duration: 100 } }
    }

    Item {
        id: frame
        x: thumb.pad
        y: thumb.pad
        width: thumb.thumbW
        height: thumb.thumbH

        Rectangle {
            anchors.fill: parent
            radius: 8
            color: Theme.dark ? Qt.rgba(1, 1, 1, 0.05) : Qt.rgba(0, 0, 0, 0.04)
            visible: !pipewire.ready
        }

        TaskManager.ScreencastingRequest {
            id: screencast
            uuid: thumb.uuid
        }

        // Must stay visible: the item pauses its stream while hidden, so
        // gating visibility on `ready` would never let a frame arrive.
        PipeWire.PipeWireSourceItem {
            id: pipewire
            anchors.fill: parent
            nodeId: screencast.nodeId
            visible: screencast.nodeId > 0
            opacity: ready ? (thumb.minimized ? 0.55 : 1) : 0
            Behavior on opacity { NumberAnimation { duration: 120 } }
        }

        Kirigami.Icon {
            anchors.centerIn: parent
            width: Math.min(64, thumb.thumbH * 0.5)
            height: width
            source: thumb.appIcon
            visible: !pipewire.ready || thumb.minimized
            opacity: pipewire.ready ? 0.9 : 1
        }
    }

    Text {
        x: thumb.pad + 2
        width: thumb.thumbW - 4
        y: frame.y + frame.height + 4
        height: thumb.titleH - 4
        verticalAlignment: Text.AlignVCenter
        horizontalAlignment: Text.AlignHCenter
        text: thumb.title
        elide: Text.ElideRight
        color: thumb.minimized ? Theme.secondaryText : Theme.text
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontSize - 1
        font.weight: thumb.active ? Font.DemiBold : Font.Normal
    }

    MouseArea {
        id: mouse
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.MiddleButton
        onClicked: event => {
            if (event.button === Qt.MiddleButton)
                thumb.closeRequested();
            else
                thumb.activateRequested();
        }
    }

    // Close button, top-left like macOS window controls.
    Rectangle {
        id: closeButton
        width: 16
        height: 16
        radius: 8
        x: frame.x - 5
        y: frame.y - 5
        color: closeMouse.pressed ? Qt.darker(Theme.closeButton, 1.25) : Theme.closeButton
        border.color: Qt.rgba(0, 0, 0, 0.18)
        border.width: 0.5
        opacity: thumb.hovered ? 1 : 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: 100 } }

        Canvas {
            anchors.centerIn: parent
            width: 8
            height: 8
            opacity: closeMouse.containsMouse ? 0.85 : 0
            onPaint: {
                const ctx = getContext("2d");
                ctx.reset();
                ctx.strokeStyle = "#4d0000";
                ctx.lineWidth = 1.4;
                ctx.lineCap = "round";
                ctx.beginPath();
                ctx.moveTo(1, 1); ctx.lineTo(7, 7);
                ctx.moveTo(7, 1); ctx.lineTo(1, 7);
                ctx.stroke();
            }
        }

        MouseArea {
            id: closeMouse
            anchors.fill: parent
            anchors.margins: -3
            hoverEnabled: true
            onClicked: thumb.closeRequested()
        }
    }
}
