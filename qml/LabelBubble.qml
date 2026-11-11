import QtQuick
import MacDock

// The glass name tag that floats above the hovered dock item.
GlassPanel {
    id: bubble

    property string text
    property real anchorX: 0      // centre x the bubble points at
    property real anchorBottom: 0 // y the bubble's bottom edge sits at
    property bool shown: false
    property real maxX: 10000

    readonly property real padH: 12
    width: Math.round(Math.min(label.implicitWidth, 420) + padH * 2)
    height: Math.round(label.implicitHeight + 10)
    x: Math.round(Math.max(8, Math.min(maxX - width - 8, anchorX - width / 2)))
    y: Math.round(anchorBottom - height)
    radius: height / 2
    tint: Theme.labelTint
    lensAmount: 1 // never refracted by KWin (see Theme.labelTint), so always paint our own lensing
    rimColor: Theme.popoverRim
    borderColor: Theme.popoverBorder
    shadowColor: Theme.popoverShadow
    shadowMargin: 14
    rimWidth: 1.1

    opacity: shown && text !== "" ? 1 : 0
    visible: opacity > 0
    Behavior on opacity { NumberAnimation { duration: 120 } }

    Text {
        id: label
        anchors.centerIn: parent
        text: bubble.text
        color: Theme.text
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontSize
        font.weight: Font.Medium
        elide: Text.ElideRight
        width: Math.min(implicitWidth, 420)
    }
}
