import QtQuick
import QtQuick.Window
import org.kde.taskmanager as TaskManager
import MacDock

// Hover previews of an app's windows, in a non-grabbing popup above the dock.
Window {
    id: popup

    flags: Qt.ToolTip | Qt.FramelessWindowHint | Qt.WindowDoesNotAcceptFocus | Qt.NoDropShadowWindowHint
    color: "transparent"

    property Item task: null
    property var taskSource
    property Window dockWindow
    property real anchorX: 0      // centre x in dock-window coordinates
    property real anchorBottom: 0 // bottom of the popup in dock-window coordinates
    readonly property bool hovered: hover.hovered

    property var entries: []
    property int entryCount: 0
    property real panelW: 200
    property real panelH: 120

    readonly property real m: Theme.shadowMargin
    readonly property real pad: 8
    readonly property real headerH: 26
    readonly property real cellPad: 8
    readonly property real titleH: 22

    width: panelW + 2 * m
    height: panelH + 2 * m

    function rebuild() {
        if (!task || !task.hasWindows) {
            entries = [];
            entryCount = 0;
            return;
        }
        const R = TaskManager.AbstractTasksModel;
        const wins = task.windowEntries();
        const n = wins.length;
        const th = n <= 3 ? 136 : (n <= 6 ? 112 : (n <= 12 ? 92 : 76));
        const screenW = dockWindow ? dockWindow.width : 1920;
        const maxRow = Math.max(300, screenW - 80);
        const list = [];
        let x = pad, y = pad + headerH, rowW = 0, widest = 0;
        const cellH = th + titleH + 2 * cellPad;
        for (const w of wins) {
            const g = taskSource.data(w.index, R.Geometry);
            const aspect = (g && g.width > 0 && g.height > 0) ? g.width / g.height : 1.6;
            const tw = Math.round(Math.max(th * 0.62, Math.min(th * 2.2, th * aspect)));
            const cellW = tw + 2 * cellPad;
            if (x + cellW > maxRow && x > pad) {
                x = pad;
                y += cellH;
            }
            list.push({
                x: x, y: y, tw: tw, th: th,
                uuid: w.uuid ?? "",
                title: w.title,
                minimized: w.minimized,
                active: w.active,
            });
            x += cellW;
            widest = Math.max(widest, x);
        }
        panelW = Math.max(widest + pad, headerText.implicitWidth + 2 * pad + 16, 160);
        panelH = y + cellH + pad;
        entries = list;
        entryCount = list.length;
        reposition();
    }

    function modelIndexFor(i) {
        if (!task)
            return null;
        return task.isGroup ? taskSource.makeModelIndex(task.index, i) : taskSource.makeModelIndex(task.index);
    }

    function reposition() {
        if (!dockWindow)
            return;
        const px = Math.max(8, Math.min(dockWindow.width - panelW - 8, anchorX - panelW / 2));
        x = dockWindow.x + px - m;
        y = dockWindow.y + anchorBottom - panelH - m;
        Qt.callLater(updateBlur);
    }

    function updateBlur() {
        if (visible)
            DockSystem.setWindowBlur(popup, Theme.frosted, [{ x: m, y: m, width: panelW, height: panelH, radius: Theme.popoverRadius }]);
    }

    function showFor(t) {
        task = t;
        transientParent = dockWindow;
        rebuild();
        if (entryCount === 0) {
            hide();
            return;
        }
        if (!visible) {
            content.opacity = 0;
            show();
            fadeIn.restart();
        }
        Qt.callLater(updateBlur);
    }

    onAnchorXChanged: if (visible) reposition()
    onVisibleChanged: {
        if (!visible) {
            DockSystem.highlightWindows([]);
            task = null;
            entries = [];
            entryCount = 0;
        }
    }

    // Keep thumbnails/titles current while shown.
    Connections {
        target: popup.visible ? popup.taskSource : null
        function onDataChanged() { rebuildTimer.restart(); }
        function onRowsInserted() { rebuildTimer.restart(); }
        function onRowsRemoved() { rebuildTimer.restart(); }
        function onRowsMoved() { rebuildTimer.restart(); }
        function onModelReset() { rebuildTimer.restart(); }
    }
    Timer {
        id: rebuildTimer
        interval: 80
        onTriggered: {
            if (!popup.visible)
                return;
            if (!popup.task || !popup.task.hasWindows)
                popup.hide();
            else
                popup.rebuild();
        }
    }

    Item {
        id: content
        anchors.fill: parent
        NumberAnimation on opacity { id: fadeIn; from: 0; to: 1; duration: 130; running: false }

        HoverHandler { id: hover }

        GlassPanel {
            x: popup.m
            y: popup.m
            width: popup.panelW
            height: popup.panelH
            radius: Theme.popoverRadius
            tint: Theme.popoverTint
            rimColor: Theme.popoverRim
            borderColor: Theme.popoverBorder
            shadowColor: Theme.popoverShadow
            shadowMargin: popup.m

            Text {
                id: headerText
                x: popup.pad + popup.cellPad
                y: popup.pad
                height: popup.headerH
                verticalAlignment: Text.AlignVCenter
                text: popup.task ? popup.task.appName : ""
                color: Theme.secondaryText
                font.family: Theme.fontFamily
                font.pixelSize: Theme.fontSize - 1
                font.weight: Font.DemiBold
            }

            Repeater {
                model: popup.entryCount
                delegate: WindowThumbnail {
                    required property int index
                    readonly property var e: popup.entries[index] ?? ({})
                    x: e.x ?? 0
                    y: e.y ?? 0
                    thumbW: e.tw ?? 160
                    thumbH: e.th ?? 100
                    uuid: e.uuid ?? ""
                    title: e.title ?? ""
                    minimized: e.minimized ?? false
                    active: e.active ?? false
                    appIcon: popup.task ? popup.task.icon : ""

                    onHoveredChanged: {
                        if (!DockSettings.highlightWindows)
                            return;
                        DockSystem.highlightWindows(hovered && uuid !== "" ? [uuid] : []);
                    }
                    onActivateRequested: {
                        const idx = popup.modelIndexFor(index);
                        popup.hide();
                        if (idx)
                            popup.taskSource.requestActivate(idx);
                    }
                    onCloseRequested: {
                        const idx = popup.modelIndexFor(index);
                        if (idx)
                            popup.taskSource.requestClose(idx);
                    }
                }
            }
        }
    }
}
