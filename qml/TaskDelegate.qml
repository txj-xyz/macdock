import QtQuick
import QtQuick.Window
import org.kde.taskmanager as TaskManager
import MacDock

// One application in the dock: a pinned launcher, a launching app, or a
// running app (possibly with several windows grouped together).
Item {
    id: task

    required property int index
    required property var model
    required property var dockView
    required property var taskSource

    readonly property var slot: dockView.layout.tasks[index] ?? null

    readonly property bool isLauncher: model.IsLauncher === true
    readonly property bool isStartup: model.IsStartup === true
    readonly property bool isGroup: model.IsGroupParent === true
    readonly property bool hasWindows: !isLauncher && !isStartup
    readonly property bool isActive: model.IsActive === true
    readonly property bool pinned: isLauncher || model.HasLauncher === true
    readonly property bool demandsAttention: model.IsDemandingAttention === true
    readonly property string appName: model.AppName || model.display || ""
    readonly property url launcherUrl: model.LauncherUrlWithoutIcon ?? ""
    readonly property string appKey: launcherUrl.toString() !== ""
        ? DockSystem.launcherKey(launcherUrl)
        : DockSystem.appKey(model.AppId ?? "")
    readonly property var winIds: model.WinIdList ?? []
    readonly property int windowCount: isGroup ? (model.ChildCount ?? 0) : (hasWindows ? 1 : 0)
    readonly property var icon: model.decoration

    readonly property bool isDragSource: dockView.dragTaskKey !== "" && dockView.dragTaskKey === appKey
    readonly property bool isDropTarget: dockView.dropTarget.kind === "task" && dockView.dropTarget.index === index
    readonly property bool hovered: dockView.hoveredItem.kind === "task" && dockView.hoveredItem.index === index

    readonly property real centerX: x + width / 2
    readonly property real iconTop: iconItem.y + iconItem.iconTop

    // Without a slot (being dragged, briefly hidden, not laid out yet) hold the
    // last position: falling back to 0 made icons slide in from the screen's edge.
    property real heldX: 0
    x: slot ? slot.x : heldX
    onSlotChanged: {
        if (!slot)
            return;
        heldX = slot.x;
        if (!settled)
            Qt.callLater(() => { task.settled = true; });
    }
    width: slot ? slot.w : 0
    height: dockView.height
    visible: slot !== null && width > 0.5
    opacity: isDragSource ? 0 : 1
    z: hovered ? 2 : 1

    // ------------------------------------------------------------------ badge
    readonly property var launcherEntry: {
        LauncherEntries.revision; // dependency
        return LauncherEntries.entry(appKey);
    }

    // ------------------------------------------------------------------ icon
    DockIcon {
        id: iconItem
        anchors.horizontalCenter: parent.horizontalCenter
        y: dockView.barBottom - dockView.padBottom - height
        size: task.width
        renderSize: dockView.renderSize
        source: task.icon
        appKey: task.appKey
        appName: task.appName
        pressed: mouse.pressed && mouse.containsMouse && !mouse.dragStarted && (mouse.pressedButtons & Qt.LeftButton)
        highlighted: task.isDropTarget
        lift: Math.max(task.bounce, task.launchLift)
        badgeVisible: DockSettings.showBadges && task.launcherEntry.countVisible
        badgeCount: task.launcherEntry.count
        progressVisible: DockSettings.showBadges && task.launcherEntry.progressVisible
        progress: task.launcherEntry.progress
        urgent: false
    }

    // Running indicator dot.
    Rectangle {
        readonly property real d: dockView.dotSize
        width: d
        height: d
        radius: d / 2
        x: (parent.width - d) / 2
        y: dockView.barBottom - dockView.padBottom / 2 - d / 2 + 1
        color: Theme.indicator
        opacity: DockSettings.showIndicators && task.hasWindows ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: 200 } }
    }

    // ------------------------------------------------------------------ bounce
    // Launch bounces live in the dock (see Main.qml) so they survive the row
    // swaps of a starting app; attention bounces only happen on window rows,
    // which are stable, so they stay local.
    readonly property real launchLift: {
        dockView.bounceClock; // dependency
        return dockView.launchLift(appKey);
    }
    property real bounce: 0
    property int attentionBouncesLeft: 0
    readonly property bool shouldBounce: attentionBouncesLeft > 0

    onShouldBounceChanged: if (shouldBounce && !bounceAnim.running) bounceAnim.start()
    onDemandsAttentionChanged: {
        if (demandsAttention && DockSettings.bounceOnAttention && !isActive)
            attentionBouncesLeft = 3;
        else if (!demandsAttention)
            attentionBouncesLeft = 0;
    }

    SequentialAnimation {
        id: bounceAnim
        NumberAnimation { target: task; property: "bounce"; to: dockView.s * 0.52; duration: 270; easing.type: Easing.OutQuad }
        NumberAnimation { target: task; property: "bounce"; to: 0; duration: 330; easing.type: Easing.InQuad }
        NumberAnimation { target: task; property: "bounce"; to: dockView.s * 0.10; duration: 110; easing.type: Easing.OutQuad }
        NumberAnimation { target: task; property: "bounce"; to: 0; duration: 110; easing.type: Easing.InQuad }
        PauseAnimation { duration: 90 }
        onRunningChanged: {
            if (running)
                return;
            if (task.attentionBouncesLeft > 0)
                task.attentionBouncesLeft--;
            if (task.shouldBounce)
                start();
        }
    }

    // Keep nagging (one bounce every few seconds) while the app wants attention.
    Timer {
        interval: 6000
        repeat: true
        running: task.demandsAttention && DockSettings.bounceOnAttention && !task.isActive
        onTriggered: if (task.attentionBouncesLeft === 0) task.attentionBouncesLeft = 1
    }

    // See the x Behavior on the delegate in Main.qml: only animate once placed.
    property bool settled: false

    Component.onCompleted: {
        if (isStartup)
            dockView.markLaunching(appKey); // launched from elsewhere (app menu, terminal, ...)
        else if (hasWindows)
            dockView.clearLaunching(appKey);
        geometryTimer.restart();
        if (slot) {
            heldX = slot.x;
            Qt.callLater(() => { task.settled = true; });
        }
    }
    onIsStartupChanged: if (isStartup) dockView.markLaunching(appKey)
    onHasWindowsChanged: {
        if (hasWindows)
            dockView.clearLaunching(appKey);
        geometryTimer.restart();
    }

    // ------------------------------------------------------------------ genie target
    // KWin's Magic Lamp animates minimizing windows into the rectangle published
    // here. This proxy lives in a layer that does not slide with auto-hide, so
    // windows always genie into where the icon sits when the dock is shown.
    property bool liveGeometry: false
    Item {
        id: minimizeTarget
        parent: task.dockView.proxyLayer
        visible: false
        x: task.liveGeometry ? task.x + iconItem.x : (task.slot ? task.slot.restX : 0)
        y: task.liveGeometry ? iconItem.y + iconItem.iconTop : task.dockView.barBottom - task.dockView.padBottom - task.dockView.s
        width: task.liveGeometry ? iconItem.size : task.dockView.s
        height: width
    }

    function publishGeometry() {
        if (!hasWindows || !slot)
            return;
        const g = dockView.screenGeometry;
        const oy = g.y + g.height - dockView.height;
        taskSource.requestPublishDelegateGeometry(
            taskSource.makeModelIndex(index),
            Qt.rect(g.x + minimizeTarget.x, oy + minimizeTarget.y, minimizeTarget.width, minimizeTarget.height),
            minimizeTarget);
    }

    Timer {
        id: geometryTimer
        interval: 120
        onTriggered: task.publishGeometry()
    }
    Timer {
        id: liveGeometryReset
        interval: 900
        onTriggered: {
            task.liveGeometry = false;
            geometryTimer.restart();
        }
    }
    Connections {
        target: task.dockView
        function onPublishGeometryRequested() { geometryTimer.restart(); }
    }
    // The layout object changes every magnification frame; only the resting slot matters here.
    readonly property real restX: slot ? slot.restX : -1
    onRestXChanged: if (restX >= 0 && !liveGeometry) geometryTimer.restart()
    // Other task managers (e.g. a Plasma panel) publish the same property; make
    // sure ours is current whenever the user is likely to minimize this app.
    onIsActiveChanged: {
        if (isActive) {
            attentionBouncesLeft = 0;
            geometryTimer.restart();
        }
    }
    onHoveredChanged: if (hovered && !liveGeometry) geometryTimer.restart()
    onWinIdsChanged: geometryTimer.restart()
    onWindowCountChanged: geometryTimer.restart()

    // Point the genie at the icon exactly as it looks right now (magnified).
    function publishLiveGeometry() {
        liveGeometry = true;
        publishGeometry();
        liveGeometryReset.restart();
    }

    // ------------------------------------------------------------------ windows
    function windowEntries() {
        const R = TaskManager.AbstractTasksModel;
        const list = [];
        if (isGroup) {
            const n = model.ChildCount ?? 0;
            for (let c = 0; c < n; ++c) {
                const idx = taskSource.makeModelIndex(index, c);
                list.push({
                    index: idx,
                    minimized: taskSource.data(idx, R.IsMinimized) === true,
                    active: taskSource.data(idx, R.IsActive) === true,
                    last: taskSource.data(idx, R.LastActivated),
                    uuid: (taskSource.data(idx, R.WinIdList) ?? [])[0],
                    title: taskSource.data(idx, Qt.DisplayRole) ?? "",
                });
            }
        } else if (hasWindows) {
            list.push({
                index: taskSource.makeModelIndex(index),
                minimized: model.IsMinimized === true,
                active: model.IsActive === true,
                last: model.LastActivated,
                uuid: winIds[0],
                title: model.display ?? "",
            });
        }
        return list;
    }

    function timeOf(v) {
        if (!v)
            return 0;
        const t = new Date(v).getTime();
        return isNaN(t) ? 0 : t;
    }

    function byLastActivated(a, b) {
        return timeOf(a.last) - timeOf(b.last);
    }

    function launch() {
        dockView.markLaunching(appKey);
        taskSource.requestNewInstance(taskSource.makeModelIndex(index));
    }

    function newInstance() {
        if (model.CanLaunchNewInstance === false)
            return;
        dockView.markLaunching(appKey);
        taskSource.requestNewInstance(taskSource.makeModelIndex(index));
    }

    // macOS semantics, plus optional click-to-minimize:
    //  - not running: launch
    //  - running, not frontmost: bring all its (non-minimized) windows forward,
    //    or restore the most recent one if they are all minimized
    //  - running & frontmost: minimize (if enabled), else restore minimized
    function activate() {
        if (isLauncher) {
            launch();
            return;
        }
        if (isStartup)
            return;
        const wins = windowEntries();
        if (wins.length === 0)
            return;
        wins.sort(byLastActivated);
        const visible = wins.filter(w => !w.minimized);

        if (isActive && visible.length > 0) {
            if (DockSettings.clickToMinimize) {
                publishLiveGeometry();
                for (const w of visible)
                    taskSource.requestToggleMinimized(w.index);
            } else if (visible.length > 1) {
                // cycle: raise the least recently used window
                taskSource.requestActivate(visible[0].index);
            }
            return;
        }
        if (visible.length > 0) {
            for (const w of visible)
                taskSource.requestActivate(w.index);
        } else {
            taskSource.requestActivate(wins[wins.length - 1].index);
        }
    }

    function cycleWindows(forward) {
        const wins = windowEntries();
        if (wins.length === 0)
            return;
        wins.sort(byLastActivated);
        // most recent is last; forward -> least recent, backward -> second most recent
        const target = forward ? wins[0] : wins[Math.max(0, wins.length - 2)];
        taskSource.requestActivate(target.index);
    }

    function minimizeAll() {
        publishGeometry();
        for (const w of windowEntries())
            if (!w.minimized)
                taskSource.requestToggleMinimized(w.index);
    }

    function closeAll() {
        for (const w of windowEntries())
            taskSource.requestClose(w.index);
    }

    // ------------------------------------------------------------------ dragging (system DnD)
    property url dragImage
    Item {
        id: dragCarrier
        Drag.dragType: Drag.Automatic
        Drag.supportedActions: Qt.MoveAction
        Drag.proposedAction: Qt.MoveAction
        Drag.mimeData: ({ "application/x-macdock-task": task.appKey })
        Drag.hotSpot: Qt.point(task.dockView.s / 2, task.dockView.s / 2)
        Drag.imageSource: task.dragImage
        Drag.onDragFinished: dropAction => task.dockView.finishTaskDrag(task, dropAction)
    }

    function prepareDragImage() {
        const px = Math.round(dockView.s * (Screen.devicePixelRatio || 1));
        iconItem.grabToImage(result => { task.dragImage = result.url; }, Qt.size(px, px));
    }

    function startDrag() {
        dockView.beginTaskDrag(task);
        dragCarrier.Drag.active = true; // the system drag starts asynchronously
    }

    // ------------------------------------------------------------------ input
    MouseArea {
        id: mouse
        x: 0
        width: parent.width
        y: iconItem.y + iconItem.iconTop
        height: Math.max(0, task.dockView.barBottom - y)
        acceptedButtons: Qt.LeftButton | Qt.MiddleButton | Qt.RightButton
        preventStealing: true
        pressAndHoldInterval: 550

        property point pressPos
        property bool dragStarted: false

        onPressed: event => {
            pressPos = Qt.point(event.x, event.y);
            dragStarted = false;
            if (event.button === Qt.RightButton) {
                task.dockView.openTaskMenu(task);
            } else if (event.button === Qt.LeftButton) {
                task.prepareDragImage();
            }
        }
        onPositionChanged: event => {
            if (dragStarted || !(pressedButtons & Qt.LeftButton))
                return;
            if (Math.hypot(event.x - pressPos.x, event.y - pressPos.y) > 8 && task.dragImage.toString() !== "") {
                dragStarted = true;
                task.startDrag();
            }
        }
        onPressAndHold: event => {
            if (!dragStarted && event.button === Qt.LeftButton)
                task.dockView.openTaskMenu(task);
        }
        onClicked: event => {
            if (dragStarted)
                return;
            if (event.button === Qt.LeftButton) {
                if (event.modifiers & Qt.ControlModifier)
                    task.dockView.openTaskMenu(task);
                else {
                    task.dockView.dismissPreview();
                    task.activate();
                }
            } else if (event.button === Qt.MiddleButton) {
                task.newInstance();
            }
        }
        property real wheelDelta: 0
        onWheel: event => {
            if (!DockSettings.scrollToCycle || !task.hasWindows)
                return;
            // touchpads deliver many small deltas; act once per notch (120)
            wheelDelta += event.angleDelta.y || event.angleDelta.x;
            if (Math.abs(wheelDelta) >= 120) {
                task.cycleWindows(wheelDelta < 0);
                wheelDelta = 0;
            }
        }
    }
}
