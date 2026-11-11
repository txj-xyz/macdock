import QtQuick
import QtQuick.Window
import org.kde.kirigami as Kirigami
import MacDock

// A folder "stack" opened as a grid above its dock icon (macOS Grid view).
Window {
    id: popup

    flags: Qt.Popup | Qt.FramelessWindowHint | Qt.NoDropShadowWindowHint
    color: "transparent"

    property FolderStackModel stack: null
    property Window dockWindow
    property real anchorX: 0
    property real anchorBottom: 0
    property real availableHeight: 600

    readonly property real m: Theme.shadowMargin
    readonly property real pad: 14
    readonly property real headerH: 34
    readonly property real footerH: 40
    readonly property real cellW: 96
    readonly property real cellH: 104
    readonly property int count: stack ? stack.count : 0
    readonly property int columns: Math.max(3, Math.min(6, Math.ceil(Math.sqrt(count * 1.4))))
    readonly property int rows: Math.max(1, Math.ceil(count / columns))
    readonly property real gridH: Math.min(rows * cellH, Math.max(cellH, availableHeight - headerH - footerH - 2 * pad - 2 * m))
    readonly property real panelW: columns * cellW + 2 * pad
    readonly property real panelH: headerH + gridH + footerH + 2 * pad

    width: panelW + 2 * m
    height: panelH + 2 * m

    function openFor(stackModel, parentWin, ax, ab, avail) {
        stack = stackModel;
        dockWindow = parentWin;
        transientParent = parentWin;
        anchorX = ax;
        anchorBottom = ab;
        availableHeight = avail;
        const px = Math.max(8, Math.min(parentWin.width - panelW - 8, anchorX - panelW / 2));
        x = parentWin.x + px - m;
        y = parentWin.y + anchorBottom - panelH - m;
        grid.contentY = 0;
        content.opacity = 0;
        show();
        requestActivate();
        fadeIn.restart();
        Qt.callLater(updateBlur);
    }

    function updateBlur() {
        DockSystem.setWindowBlur(popup, Theme.frosted, [{ x: m, y: m, width: panelW, height: panelH, radius: Theme.popoverRadius + 4 }]);
    }

    Item {
        id: content
        anchors.fill: parent
        focus: true
        NumberAnimation on opacity { id: fadeIn; from: 0; to: 1; duration: 140; running: false }
        Keys.onEscapePressed: popup.close()

        GlassPanel {
            x: popup.m
            y: popup.m
            width: popup.panelW
            height: popup.panelH
            radius: Theme.popoverRadius + 4
            tint: Theme.popoverTint
            rimColor: Theme.popoverRim
            borderColor: Theme.popoverBorder
            shadowColor: Theme.popoverShadow
            shadowMargin: popup.m

            Text {
                x: popup.pad + 4
                y: popup.pad
                height: popup.headerH
                width: parent.width - 2 * popup.pad
                verticalAlignment: Text.AlignVCenter
                text: popup.stack ? popup.stack.folderName : ""
                color: Theme.text
                elide: Text.ElideRight
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontSize + 3
                font.weight: Font.Bold
            }

            Text {
                anchors.centerIn: parent
                visible: popup.count === 0
                text: "Folder is empty"
                color: Theme.secondaryText
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontSize
            }

            GridView {
                id: grid
                x: popup.pad
                y: popup.pad + popup.headerH
                width: popup.columns * popup.cellW
                height: popup.gridH
                cellWidth: popup.cellW
                cellHeight: popup.cellH
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: popup.stack

                delegate: Item {
                    id: cell
                    required property int index
                    required property string name
                    required property url url
                    required property string iconName
                    required property bool isImage

                    width: grid.cellWidth
                    height: grid.cellHeight

                    Rectangle {
                        anchors.fill: parent
                        anchors.margins: 3
                        radius: 9
                        color: cellMouse.containsMouse ? Theme.hover : "transparent"
                    }

                    Item {
                        id: iconBox
                        width: 56
                        height: 56
                        x: (parent.width - width) / 2
                        y: 8

                        Kirigami.Icon {
                            anchors.fill: parent
                            source: cell.iconName
                            visible: !cell.isImage || preview.status !== Image.Ready
                        }
                        Image {
                            id: preview
                            anchors.fill: parent
                            visible: cell.isImage && status === Image.Ready
                            source: cell.isImage ? cell.url : ""
                            sourceSize: Qt.size(112, 112)
                            fillMode: Image.PreserveAspectFit
                            asynchronous: true
                            smooth: true
                            mipmap: true
                        }
                    }

                    Text {
                        x: 4
                        width: parent.width - 8
                        y: iconBox.y + iconBox.height + 5
                        horizontalAlignment: Text.AlignHCenter
                        text: cell.name
                        color: Theme.text
                        wrapMode: Text.WrapAnywhere
                        maximumLineCount: 2
                        elide: Text.ElideMiddle
                        font.family: Theme.fontFamily
                        font.pixelSize: Theme.fontSize - 2
                    }

                    // Files can be dragged out of the stack into other apps.
                    Item {
                        id: dragCarrier
                        Drag.dragType: Drag.Automatic
                        Drag.supportedActions: Qt.CopyAction | Qt.MoveAction | Qt.LinkAction
                        Drag.mimeData: ({ "text/uri-list": cell.url.toString() })
                        Drag.imageSource: cell.dragImage
                        Drag.hotSpot: Qt.point(28, 28)
                    }
                    property url dragImage

                    MouseArea {
                        id: cellMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton | Qt.RightButton
                        property point pressPos
                        property bool dragging: false
                        onPressed: event => {
                            pressPos = Qt.point(event.x, event.y);
                            dragging = false;
                            iconBox.grabToImage(r => { cell.dragImage = r.url; });
                        }
                        onPositionChanged: event => {
                            if (pressed && !dragging && Math.hypot(event.x - pressPos.x, event.y - pressPos.y) > 8
                                    && cell.dragImage.toString() !== "") {
                                dragging = true;
                                dragCarrier.Drag.active = true;
                                popup.close();
                            }
                        }
                        onClicked: event => {
                            if (dragging)
                                return;
                            popup.close();
                            if (event.button === Qt.RightButton)
                                DockSystem.showInFolder(cell.url);
                            else
                                DockSystem.openUrl(cell.url);
                        }
                    }
                }
            }

            Rectangle {
                x: popup.pad
                width: parent.width - 2 * popup.pad
                y: popup.pad + popup.headerH + popup.gridH + 4
                height: 1
                color: Theme.separator
            }

            Rectangle {
                id: openButton
                anchors.right: parent.right
                anchors.rightMargin: popup.pad
                y: popup.pad + popup.headerH + popup.gridH + 10
                height: 26
                width: openLabel.implicitWidth + 24
                radius: height / 2
                color: openMouse.pressed ? Qt.darker(Theme.hover, 1.6) : (openMouse.containsMouse ? Theme.hover : "transparent")
                border.color: Theme.separator

                Text {
                    id: openLabel
                    anchors.centerIn: parent
                    text: "Open in Files  ›"
                    color: Theme.text
                    font.family: Theme.fontFamily
                    font.pixelSize: Theme.fontSize - 1
                }
                MouseArea {
                    id: openMouse
                    anchors.fill: parent
                    hoverEnabled: true
                    onClicked: {
                        popup.close();
                        if (popup.stack)
                            DockSystem.openUrl(popup.stack.folderUrl);
                    }
                }
            }
        }
    }
}
