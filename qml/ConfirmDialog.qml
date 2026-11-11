import QtQuick
import QtQuick.Window
import org.kde.kirigami as Kirigami
import MacDock

// A small glass confirmation sheet (e.g. "Empty Trash?") shown above the dock.
Window {
    id: dialog

    flags: Qt.Popup | Qt.FramelessWindowHint | Qt.NoDropShadowWindowHint
    color: "transparent"

    property string iconName: "dialog-warning"
    property string title
    property string message
    property string confirmText: "OK"
    property bool destructive: false
    property var onConfirm: null

    readonly property real m: Theme.shadowMargin
    readonly property real panelW: 300
    readonly property real panelH: column.implicitHeight + 36

    width: panelW + 2 * m
    height: panelH + 2 * m

    function ask(parentWin, anchorX, anchorBottom, opts) {
        iconName = opts.icon ?? "dialog-warning";
        title = opts.title ?? "";
        message = opts.message ?? "";
        confirmText = opts.confirmText ?? "OK";
        destructive = opts.destructive ?? false;
        onConfirm = opts.onConfirm ?? null;
        transientParent = parentWin;
        const px = Math.max(8, Math.min(parentWin.width - panelW - 8, anchorX - panelW / 2));
        x = parentWin.x + px - m;
        y = parentWin.y + anchorBottom - panelH - m;
        show();
        requestActivate();
        content.forceActiveFocus();
        Qt.callLater(() => DockSystem.setWindowBlur(dialog, Theme.frosted, [{ x: m, y: m, width: panelW, height: panelH, radius: 18 }]));
    }

    function accept() {
        const cb = onConfirm;
        close();
        if (cb)
            Qt.callLater(cb);
    }

    Item {
        id: content
        anchors.fill: parent
        focus: true
        Keys.onEscapePressed: dialog.close()
        Keys.onReturnPressed: dialog.accept()
        Keys.onEnterPressed: dialog.accept()

        GlassPanel {
            x: dialog.m
            y: dialog.m
            width: dialog.panelW
            height: dialog.panelH
            radius: 18
            tint: Theme.popoverTint
            rimColor: Theme.popoverRim
            borderColor: Theme.popoverBorder
            shadowColor: Theme.popoverShadow
            shadowMargin: dialog.m

            Column {
                id: column
                x: 18
                y: 18
                width: parent.width - 36
                spacing: 10

                Kirigami.Icon {
                    source: dialog.iconName
                    width: 48
                    height: 48
                    anchors.horizontalCenter: parent.horizontalCenter
                }
                Text {
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    text: dialog.title
                    color: Theme.text
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontSize
                    font.weight: Font.Bold
                }
                Text {
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    text: dialog.message
                    color: Theme.secondaryText
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontSize - 2
                }
                Item { width: 1; height: 4 }
                Row {
                    width: parent.width
                    spacing: 8
                    Repeater {
                        model: [
                            { text: "Cancel", primary: false },
                            { text: dialog.confirmText, primary: true },
                        ]
                        delegate: Rectangle {
                            required property var modelData
                            width: (column.width - 8) / 2
                            height: 28
                            radius: 14
                            color: modelData.primary
                                ? (dialog.destructive ? "#ff3b30" : Theme.accent)
                                : (Theme.dark ? Qt.rgba(1, 1, 1, 0.14) : Qt.rgba(0, 0, 0, 0.07))
                            opacity: btnMouse.pressed ? 0.75 : 1
                            Text {
                                anchors.centerIn: parent
                                text: parent.modelData.text
                                color: parent.modelData.primary ? "white" : Theme.text
                                font.family: Theme.fontFamily
                                font.pixelSize: Theme.fontSize
                                font.weight: Font.Medium
                            }
                            MouseArea {
                                id: btnMouse
                                anchors.fill: parent
                                onClicked: parent.modelData.primary ? dialog.accept() : dialog.close()
                            }
                        }
                    }
                }
            }
        }
    }
}
