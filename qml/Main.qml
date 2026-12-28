import QtQuick
import QtQuick.Window
import org.kde.taskmanager as TaskManager
import MacDock

// The dock itself: a full-width, mostly transparent layer-shell surface glued
// to the bottom of the screen. Only the glass bar (and magnified icons) accept
// input; everything else is click-through via the surface's input region.
Window {
    id: dock

    visible: false
    color: "transparent"
    title: "MacDock"

    // ================================================================ metrics
    readonly property real s: DockSettings.iconSize
    readonly property real maxS: DockSettings.magnification ? Math.max(DockSettings.magnifiedSize, s) : s
    // While the separator is being dragged, icons are only *scaled* from a fixed
    // large raster; they are re-rasterized at the final size on release.
    readonly property real renderSize: resizing ? Math.max(maxS, maxIconSize) : maxS
    readonly property real gap: Math.max(2, Math.round(s * 0.08))
    readonly property real padH: Math.round(s * 0.17)
    readonly property real padTop: Math.round(s * 0.13)
    readonly property real padBottom: Math.round(s * 0.18)
    readonly property real barH: s + padTop + padBottom
    readonly property real barRadius: Math.round(barH * 0.5 * Math.max(0, Math.min(100, DockSettings.cornerRoundness)) / 100)
    readonly property real dotSize: Math.max(3, Math.round(s * 0.085))
    readonly property real sepSlotW: Math.max(11, Math.round(s * 0.30))
    readonly property real floatGap: DockSettings.floatingGap
    readonly property real labelSpace: 46
    readonly property real riseSpace: Math.max(maxS - s, s * 0.62)
    // The surface is sized for the largest possible icon size so it never has to be
    // resized while the dock is resized (resizing a bottom-anchored layer surface
    // shifts every local coordinate and makes a live drag feed back on itself).
    // It is transparent and input-masked, so the extra height costs nothing.
    readonly property int maxIconSize: 128
    readonly property int windowHeightWanted: {
        const big = Math.max(s, maxIconSize);
        const bigMax = DockSettings.magnification ? Math.max(DockSettings.magnifiedSize, big) : big;
        return Math.ceil(floatGap + Math.round(big * 0.18) + Math.max(bigMax, big * 1.62) + labelSpace);
    }

    // --- live resizing by dragging the separator
    property bool resizing: false
    property int frozenExclusiveZone: 0
    readonly property int liveExclusiveZone: visibilityMode === 0 ? Math.round(barH + floatGap) : 0
    readonly property real barBottom: height - floatGap
    readonly property real barTop: barBottom - barH
    readonly property real magnifiedTop: barBottom - padBottom - maxS
    readonly property int edgeStrip: 2

    // 0 = always visible, 1 = auto-hide, 2 = dodge windows
    property int visibilityModeOverride: -1 // self-test only
    readonly property int visibilityMode: visibilityModeOverride >= 0 ? visibilityModeOverride
                                          : (DockSettings.autoHide ? 1 : (DockSettings.dodgeWindows ? 2 : 0))
    readonly property rect screenGeometry: controller.screenGeometry
    property alias proxyLayer: proxyLayer

    signal publishGeometryRequested()

    DockController {
        id: controller
        window: dock
        screenName: DockSettings.screenName
        windowHeight: dock.windowHeightWanted
        // Frozen during a resize drag so maximized windows aren't re-laid-out on every step.
        exclusiveZone: dock.resizing ? dock.frozenExclusiveZone : dock.liveExclusiveZone
        blurEnabled: Theme.frosted
        onScreenGeometryChanged: dock.publishGeometryRequested()
    }

    Component.onCompleted: {
        DockSystem.window = dock;
        controller.show();
        liquidGlassTimer.restart();
        if (!selfTest)
            DockSystem.setMetaLauncherCommand(DockSettings.metaLauncherCommand);
    }

    Connections {
        target: DockSettings
        function onGlassMaterialChanged() { liquidGlassTimer.restart(); }
        function onMetaLauncherCommandChanged() { DockSystem.setMetaLauncherCommand(DockSettings.metaLauncherCommand); }
        function onLiquidRefractionChanged() { liquidGlassTimer.restart(); }
        function onLiquidEdgeSizeChanged() { liquidGlassTimer.restart(); }
        function onLiquidFringingChanged() { liquidGlassTimer.restart(); }
        function onLiquidBlurChanged() { liquidGlassTimer.restart(); }
        function onLiquidEdgeLightingChanged() { liquidGlassTimer.restart(); }
    }
    onBarRadiusChanged: if (DockSettings.glassMaterial === 1) liquidGlassTimer.restart()
    Connections {
        target: DockSystem
        // e.g. the Glass effect was just installed while the dock is running
        function onEffectsChanged() {
            if (DockSettings.glassMaterial === 1 && DockSystem.liquidGlassInstalled && !DockSystem.liquidGlassLoaded)
                liquidGlassTimer.restart();
        }
    }

    // Push Liquid Glass settings into KWin's Glass effect (debounced: sliders).
    function applyLiquidGlass() {
        if (!DockSystem.liquidGlassInstalled)
            return;
        DockSystem.applyLiquidGlass(DockSettings.glassMaterial === 1, {
            refraction: DockSettings.liquidRefraction,
            edgeSize: DockSettings.liquidEdgeSize,
            fringing: DockSettings.liquidFringing,
            blur: DockSettings.liquidBlur,
            edgeLighting: DockSettings.liquidEdgeLighting,
            dockRadius: dock.barRadius,
            menuRadius: Theme.menuRadius,
        });
        dock.regionsDirty = true;
    }
    Timer {
        id: liquidGlassTimer
        interval: 350
        onTriggered: dock.applyLiquidGlass()
    }
    onHeightChanged: { publishGeometryRequested(); regionsDirty = true; }

    // ================================================================ models
    TaskManager.VirtualDesktopInfo { id: virtualDesktopInfo }

    // Background apps (system tray items), shown next to the Trash.
    TrayModel {
        id: trayModel
        active: DockSettings.showTray && (!dock.selfTest || DockSystem.env("MACDOCK_SELFTEST_TRAY") !== "" || DockSystem.env("MACDOCK_SELFTEST_TRAYADD") !== "" || DockSystem.env("MACDOCK_SELFTEST_HIDE") !== "")
        hiddenIds: DockSettings.hiddenTrayItems
    }
    readonly property real traySlotRatio: 0.8
    TaskManager.ActivityInfo { id: activityInfo }

    TaskManager.TasksModel {
        id: tasksModel

        property bool launchersLoaded: false

        sortMode: TaskManager.TasksModel.SortManual
        groupMode: TaskManager.TasksModel.GroupApplications
        groupInline: false
        groupingWindowTasksThreshold: -1
        separateLaunchers: false
        launchInPlace: true
        hideActivatedLaunchers: true
        taskReorderingEnabled: true
        filterByVirtualDesktop: DockSettings.currentDesktopOnly
        virtualDesktop: virtualDesktopInfo.currentDesktop
        filterByActivity: true
        activity: activityInfo.currentActivity
        filterByScreen: false

        Component.onCompleted: {
            launcherList = DockSettings.launchers;
            launchersLoaded = true;
        }

        onLauncherListChanged: {
            if (launchersLoaded)
                DockSettings.launchers = launcherList;
        }
    }

    // Ungrouped list of visible windows on this desktop, for "dodge windows" and
    // for the Liquid Glass lens (which only shows the wallpaper truthfully while no
    // window is behind the dock). A second TasksModel tracks every window, so it
    // only exists when one of them needs it.
    Instantiator {
        id: dodgeModelHolder
        model: dock.visibilityMode === 2 || dock.lensWanted ? 1 : 0
        delegate: TaskManager.TasksModel {
            groupMode: TaskManager.TasksModel.GroupDisabled
            sortMode: TaskManager.TasksModel.SortDisabled
            filterByVirtualDesktop: true
            virtualDesktop: virtualDesktopInfo.currentDesktop
            filterByActivity: true
            activity: activityInfo.currentActivity
            filterMinimized: true
            filterByScreen: false
        }
        onObjectAdded: overlapTimer.restart()
    }
    readonly property var windowsModel: dodgeModelHolder.object

    // ================================================================ layout
    property real hoverX: -1
    property real hoverY: -1
    property bool inZone: false
    property int gapIndex: -1          // insertion point among (non-dragged) tasks
    property var dragTaskItem: null    // delegate being dragged by the user
    property string dragTaskKey: ""
    // Follows the delegate if its row shifts while dragging (e.g. a window opens).
    readonly property int dragTaskIndex: dragTaskKey !== "" && dragTaskItem ? dragTaskItem.index : -1
    // Snapshot taken when the drag starts: the delegate may be gone by the time it ends.
    property var dragSource: null
    property bool dragLeftDock: false
    property bool dragHandledInside: false
    property bool externalDrag: false
    property var dropTarget: ({ kind: "", index: -1 })
    property var dragInfo: ({ internal: false, apps: [], dirs: [], files: [] })

    readonly property bool anyPopupOpen: contextMenu.visible || stackPopup.visible || confirmDialog.visible
    readonly property bool magnifyWanted: DockSettings.magnification && inZone && !anyPopupOpen && !resizing
                                          && dragTaskKey === "" && !externalDrag && hideProgress < 0.01
    property real magnifyAmount: magnifyWanted ? 1 : 0
    Behavior on magnifyAmount { NumberAnimation { duration: 170; easing.type: Easing.OutCubic } }
    readonly property bool animateLayout: layoutReady && magnifyAmount < 0.001 && !resizing
    // The layout is first computed before the window has its real size (it is only
    // shown once KScreen is ready), so everything sits around x=0 and would then
    // slide in from the screen's left edge. Snap instead of animating until the
    // width has settled, at startup and when moving to a screen of another width.
    property bool layoutReady: false
    onWidthChanged: {
        regionsDirty = true;
        layoutReady = false;
        layoutReadyTimer.restart();
    }
    onVisibleChanged: if (visible) layoutReadyTimer.restart()
    Timer {
        id: layoutReadyTimer
        interval: 250
        onTriggered: dock.layoutReady = dock.visible && dock.width > 0
    }

    readonly property var layout: computeLayout(taskRepeater.count, DockSettings.stacks.length, DockSettings.showTrash, trayModel.count,
                                                DockSettings.hiddenApps,
                                                hoverX, magnifyAmount, gapIndex, dragTaskIndex, width, s, maxS)

    function computeLayout() {
        const n = taskRepeater.count;
        const stackCount = DockSettings.stacks.length;
        const showTrash = DockSettings.showTrash;
        const trayCount = DockSettings.showTray ? trayModel.count : 0;
        const slots = [];
        const baseTask = [];
        const baseRows = [];
        // While an app starts, TasksModel briefly has both its launcher row and
        // the new startup/window row; showing only the latter keeps the dock
        // from widening for a moment and shoving every icon sideways.
        const running = {};
        for (let i = 0; i < n; ++i) {
            const t = taskRepeater.itemAt(i);
            if (t && !t.isLauncher)
                running[t.appKey] = true;
        }
        let visibleTasks = 0;
        for (let i = 0; i < n; ++i) {
            const t = taskRepeater.itemAt(i);
            if (i === dragTaskIndex || isHiddenRow(i) || (t && t.isLauncher && running[t.appKey]))
                continue;
            if (gapIndex === visibleTasks)
                slots.push({ kind: "gap", index: -1, w: s, icon: true });
            slots.push({ kind: "task", index: i, w: s, icon: true });
            ++visibleTasks;
        }
        if (gapIndex >= 0 && gapIndex >= visibleTasks)
            slots.push({ kind: "gap", index: -1, w: s, icon: true });
        if (stackCount > 0 || showTrash || trayCount > 0) {
            slots.push({ kind: "sep", index: 0, w: sepSlotW, icon: false });
            for (let j = 0; j < stackCount; ++j)
                slots.push({ kind: "stack", index: j, w: s, icon: true });
            for (let j = 0; j < trayCount; ++j)
                slots.push({ kind: "tray", index: j, w: Math.round(s * traySlotRatio), icon: true });
            if (showTrash)
                slots.push({ kind: "trash", index: 0, w: s, icon: true });
        }

        // Resting positions (no magnification), centred on screen.
        let total = 0;
        for (const sl of slots)
            total += sl.w;
        total += gap * Math.max(0, slots.length - 1);
        let x = Math.round((width - total) / 2);
        for (const sl of slots) {
            sl.restX = x;
            sl.restC = x + sl.w / 2;
            x += sl.w + gap;
        }
        // Resting task centres *without* a drop gap: stable drop-index targets.
        {
            const gapless = slots.filter(sl => sl.kind !== "gap");
            let t = 0;
            for (const sl of gapless)
                t += sl.w;
            t += gap * Math.max(0, gapless.length - 1);
            let gx = Math.round((width - t) / 2);
            for (const sl of gapless) {
                if (sl.kind === "task") {
                    baseTask.push(gx + sl.w / 2);
                    baseRows.push(sl.index);
                }
                gx += sl.w + gap;
            }
        }

        // Magnification: a cosine falloff around the pointer. Growth is
        // distributed so the point under the cursor stays under the cursor,
        // which makes the dock expand outwards on both sides (like macOS).
        const amt = magnifyAmount;
        if (amt > 0.001 && slots.length > 0 && maxS > s) {
            const M = maxS / s - 1;
            const range = s * 3.0;
            for (const sl of slots) {
                if (!sl.icon) {
                    sl.mw = sl.w;
                    continue;
                }
                const d = Math.abs(hoverX - sl.restC) / range;
                const f = d >= 1 ? 0 : (Math.cos(Math.PI * d) + 1) / 2;
                sl.mw = sl.w * (1 + amt * M * f);
            }
            const last = slots.length - 1;
            let k = -1;
            if (hoverX < slots[0].restX - gap / 2) {
                slots[0].x = slots[0].restX;
                k = 0;
            } else if (hoverX >= slots[last].restX + slots[last].w + gap / 2) {
                slots[last].x = slots[last].restX + slots[last].w - slots[last].mw;
                k = last;
            } else {
                for (let i = 0; i <= last; ++i) {
                    const a = slots[i].restX - gap / 2;
                    const b = slots[i].restX + slots[i].w + gap / 2;
                    if (hoverX >= a && hoverX < b) {
                        const t = (hoverX - a) / (b - a);
                        slots[i].x = hoverX - t * (slots[i].mw + gap) + gap / 2;
                        k = i;
                        break;
                    }
                }
                if (k < 0) {
                    k = 0;
                    slots[0].x = slots[0].restX;
                }
            }
            for (let i = k + 1; i <= last; ++i)
                slots[i].x = slots[i - 1].x + slots[i - 1].mw + gap;
            for (let i = k - 1; i >= 0; --i)
                slots[i].x = slots[i + 1].x - gap - slots[i].mw;
        } else {
            for (const sl of slots) {
                sl.x = sl.restX;
                sl.mw = sl.w;
            }
        }

        const result = { slots: slots, tasks: [], stacks: [], tray: [], trash: null, sep: null, gap: null,
                         baseTaskCenters: baseTask, baseTaskRows: baseRows };
        for (const sl of slots) {
            const geo = { x: sl.x, w: sl.mw, restX: sl.restX, restW: sl.w, kind: sl.kind, index: sl.index };
            if (sl.kind === "task")
                result.tasks[sl.index] = geo;
            else if (sl.kind === "stack")
                result.stacks[sl.index] = geo;
            else if (sl.kind === "tray")
                result.tray[sl.index] = geo;
            else if (sl.kind === "trash")
                result.trash = geo;
            else if (sl.kind === "sep")
                result.sep = geo;
            else if (sl.kind === "gap")
                result.gap = geo;
        }
        if (slots.length > 0) {
            const first = slots[0], lastSlot = slots[slots.length - 1];
            result.bgLeft = first.x - padH;
            result.bgRight = lastSlot.x + lastSlot.mw + padH;
            result.restBgLeft = first.restX - padH;
            result.restBgRight = lastSlot.restX + lastSlot.w + padH;
        } else {
            result.bgLeft = result.restBgLeft = width / 2 - s / 2 - padH;
            result.bgRight = result.restBgRight = width / 2 + s / 2 + padH;
        }
        return result;
    }

    function hitTest(x) {
        for (const sl of layout.slots) {
            if (x >= sl.x - gap / 2 && x < sl.x + sl.mw + gap / 2)
                return { kind: sl.kind, index: sl.index };
        }
        return { kind: "", index: -1 };
    }

    function isHiddenRow(i) {
        const hidden = DockSettings.hiddenApps;
        if (hidden.length === 0)
            return false;
        const t = taskRepeater.itemAt(i);
        return !!t && hidden.indexOf(t.appKey) >= 0;
    }

    // Visible insertion index (as used by the gap) -> final model row for
    // TasksModel.move()/launcher placement, accounting for hidden and dragged rows.
    function modelPositionForGap(k, excludeRow) {
        const rows = layout.baseTaskRows;
        const target = k < rows.length ? rows[k] : -1; // insert before this row (-1 = at the end)
        let pos = 0;
        for (let i = 0; i < taskRepeater.count; ++i) {
            if (i === excludeRow)
                continue;
            if (i === target)
                return pos;
            ++pos;
        }
        return pos;
    }

    function insertionIndexFor(x) {
        const centers = layout.baseTaskCenters;
        let i = 0;
        while (i < centers.length && centers[i] < x)
            ++i;
        return i;
    }

    readonly property var hoveredItem: inZone && hideProgress < 0.5 && dragTaskKey === "" && !externalDrag && !resizing
                                       ? hitTest(hoverX) : ({ kind: "", index: -1 })

    // ================================================================ visibility
    property bool revealed: false
    property bool overlapping: false
    // --- Liquid Glass lens (LiquidGlassLens.qml, ported from vendor/liquidglass)
    readonly property bool lensWanted: DockSettings.glassMaterial === 1 && DockSettings.blurBehind
                                       && controller.wallpaper.toString() !== ""
    // A window is behind the bar: the lens would show wallpaper where the window is.
    property bool lensOccluded: false
    readonly property bool holdOpen: anyPopupOpen || previewPopup.visible || dragTaskKey !== "" || externalDrag || resizing
    property bool forceHidden: false // self-test only
    readonly property bool wantVisible: !forceHidden && (visibilityMode === 0 || holdOpen || revealed || keyRevealed
                                                        || (visibilityMode === 2 && !overlapping))
    property real hideProgress: wantVisible ? 0 : 1
    Behavior on hideProgress { NumberAnimation { duration: 300; easing.type: Easing.InOutCubic } }
    readonly property real hideOffset: hideProgress * (barH + floatGap + 18)

    Timer {
        id: showTimer
        interval: Math.max(0, DockSettings.showDelay)
        onTriggered: if (hover.hovered) dock.revealed = true
    }
    Timer {
        id: hideTimer
        interval: Math.max(0, DockSettings.hideDelay)
        onTriggered: if (!dock.inZone) dock.revealed = false
    }

    function pointerMoved(x, y) {
        hoverX = x;
        hoverY = y;
        const L = layout;
        if (hideProgress > 0.5) {
            // Hidden: we only receive events on the edge strip.
            inZone = false;
            if (!revealed && !showTimer.running)
                showTimer.restart();
            return;
        }
        const top = inZone ? Math.min(barTop, magnifiedTop - 4) : barTop;
        const left = inZone ? Math.min(L.bgLeft, L.restBgLeft) : L.bgLeft;
        const right = inZone ? Math.max(L.bgRight, L.restBgRight) : L.bgRight;
        inZone = x >= left && x <= right && y >= top + hideOffset;
        if (inZone) {
            hideTimer.stop();
            keyRevealed = false; // pointer-driven reveal takes over
            if (visibilityMode !== 0)
                revealed = true;
        } else if (revealed) {
            hideTimer.restart();
        }
    }

    // --- Meta ("Windows") key: tap to show the dock, tap again to hide it.
    property bool keyRevealed: false
    property real keyRevealedAt: 0

    function metaTapped() {
        if (DockSettings.metaRevealsDock)
            toggleKeyReveal();
    }

    function toggleKeyReveal() {
        if (visibilityMode === 0)
            return;
        if (keyRevealed) {
            keyRevealed = false;
            return;
        }
        if (hideProgress < 0.5)
            return; // already showing
        keyRevealed = true;
        keyRevealedAt = Date.now();
        keyRevealTimer.restart();
    }
    Timer {
        id: keyRevealTimer
        interval: 6000
        onTriggered: if (!dock.inZone) dock.keyRevealed = false
    }
    Connections {
        target: DockSystem
        function onMetaKeyTapped() { dock.metaTapped(); }
        function onToggleDockRequested() { dock.toggleKeyReveal(); }
    }
    Connections {
        target: tasksModel
        // Picking an app (from the launcher or elsewhere) dismisses a Meta-revealed dock.
        function onActiveTaskChanged() {
            if (dock.keyRevealed && tasksModel.activeTask.valid && Date.now() - dock.keyRevealedAt > 400)
                dock.keyRevealed = false;
        }
    }

    function pointerLeft() {
        inZone = false;
        showTimer.stop();
        if (revealed)
            hideTimer.restart();
    }

    onVisibilityModeChanged: {
        revealed = false;
        overlapTimer.restart();
    }

    // --- dodge windows
    function computeOverlap() {
        if (visibilityMode !== 2)
            return false;
        return windowOverBar(DockSettings.dodgeActiveOnly, false);
    }
    // Is a (the active, with activeOnly) window over the bar at rest (or, with
    // current, wherever the bar is now, magnified or not)?
    function windowOverBar(activeOnly, current) {
        const R = TaskManager.AbstractTasksModel;
        if (!windowsModel)
            return false;
        const g = screenGeometry;
        const L = layout;
        const rx = g.x + (current ? Math.min(L.restBgLeft, L.bgLeft) : L.restBgLeft);
        const ry = g.y + g.height - floatGap - barH;
        const rr = g.x + (current ? Math.max(L.restBgRight, L.bgRight) : L.restBgRight);
        const rb = g.y + g.height;
        for (let i = 0; i < windowsModel.count; ++i) {
            const idx = windowsModel.makeModelIndex(i);
            if (windowsModel.data(idx, R.IsWindow) !== true || windowsModel.data(idx, R.IsHidden) === true)
                continue;
            if (activeOnly && windowsModel.data(idx, R.IsActive) !== true)
                continue;
            const wg = windowsModel.data(idx, R.Geometry);
            if (!wg || !(wg.width > 0))
                continue;
            if (wg.x < rr && wg.x + wg.width > rx && wg.y < rb && wg.y + wg.height > ry)
                return true;
        }
        return false;
    }
    Timer {
        id: overlapTimer
        interval: 60
        onTriggered: {
            dock.overlapping = dock.computeOverlap();
            dock.lensOccluded = dock.lensWanted && dock.windowOverBar(false, true);
        }
    }
    onLensWantedChanged: overlapTimer.restart()
    Connections {
        target: dock.visibilityMode === 2 || dock.lensWanted ? dock.windowsModel : null
        function onDataChanged() { overlapTimer.restart(); }
        function onRowsInserted() { overlapTimer.restart(); }
        function onRowsRemoved() { overlapTimer.restart(); }
        function onModelReset() { overlapTimer.restart(); }
        function onLayoutChanged() { overlapTimer.restart(); }
        function onCountChanged() { overlapTimer.restart(); }
    }
    Connections {
        target: DockSettings
        function onDodgeActiveOnlyChanged() { overlapTimer.restart(); }
    }
    onScreenGeometryChanged: overlapTimer.restart()
    onLayoutChanged: {
        if ((visibilityMode === 2 || lensWanted) && (layout.restBgLeft !== _lastRestLeft || layout.restBgRight !== _lastRestRight)) {
            _lastRestLeft = layout.restBgLeft;
            _lastRestRight = layout.restBgRight;
            overlapTimer.restart();
        }
    }
    property real _lastRestLeft: 0
    property real _lastRestRight: 0

    // ================================================================ compositor regions
    readonly property var regionInputs: [layout, hideProgress, inZone, holdOpen, label.opacity, label.x, label.y,
                                         label.width, barBg.x, barBg.width, width, height, Theme.frosted, Theme.liquid]
    onRegionInputsChanged: regionsDirty = true

    // --- per-frame work: pointer handling and compositor region updates are
    // coalesced to at most once per rendered frame.
    property real pendingX: -1
    property real pendingY: -1
    property bool pointerDirty: false
    property bool regionsDirty: false

    function queuePointer(x, y) {
        pendingX = x;
        pendingY = y;
        pointerDirty = true;
    }

    FrameAnimation {
        id: frameTick
        running: dock.pointerDirty || dock.regionsDirty
        onTriggered: {
            if (dock.pointerDirty) {
                dock.pointerDirty = false;
                dock.pointerMoved(dock.pendingX, dock.pendingY);
            }
            if (dock.regionsDirty) {
                dock.regionsDirty = false;
                dock.updateRegions();
            }
        }
    }

    function updateRegions() {
        const L = layout;
        const off = hideOffset;
        const input = [];
        if (hideProgress > 0.98 && !holdOpen) {
            const left = Math.max(0, L.restBgLeft - s);
            const right = Math.min(width, L.restBgRight + s);
            input.push({ x: left, y: height - edgeStrip, width: right - left, height: edgeStrip });
        } else {
            const top = inZone ? Math.min(barTop, magnifiedTop - 4) : barTop;
            const left = Math.min(barBg.x, L.bgLeft);
            const right = Math.max(barBg.x + barBg.width, L.bgRight);
            input.push({ x: left, y: top + off, width: right - left, height: height - top - off + 1 });
        }
        controller.setInputRegion(input);

        const blur = [];
        if (hideProgress < 0.999)
            blur.push({ x: barBg.x, y: barTop + off, width: barBg.width, height: barH, radius: barRadius });
        // KWin's Glass effect shapes its glass from the bounding box of the whole
        // region, so adding the label would stretch the dock's glass up to it and
        // make the dock's edge jump on hover. The label paints its own backing then.
        if (label.opacity > 0.01 && !Theme.liquid)
            blur.push({ x: label.x, y: label.y + off, width: label.width, height: label.height, radius: label.radius });
        controller.setBlurRegion(blur);
    }

    // ================================================================ launching
    // Launch bounces are keyed by app, not owned by a delegate: when an app
    // starts, TasksModel replaces its launcher row with a startup and then a
    // window row, destroying the delegate mid-bounce. Driving every bounce from
    // one clock lets the replacement delegate continue in mid-air, and a
    // finished launch lands at the end of the current hop instead of snapping.
    readonly property int launchTimeout: 12000
    readonly property int bouncePeriod: 910
    property var launching: ({})   // key -> { start, end } (end: landing time once done, else 0)
    property int launchCount: 0
    property real bounceClock: 0

    function markLaunching(key) {
        const now = Date.now();
        const l = launching[key];
        if (l && (!l.end || now < l.end)) {
            l.end = 0; // still in the air: keep the same rhythm
        } else {
            launching[key] = { start: now, end: 0 };
            launchCount = Object.keys(launching).length;
        }
        bounceClock = now;
    }
    function clearLaunching(key) {
        const l = launching[key];
        if (l && !l.end)
            l.end = l.start + Math.ceil((Date.now() - l.start) / bouncePeriod) * bouncePeriod;
    }
    function launchLift(key) {
        const l = launching[key];
        if (!l || !DockSettings.bounceOnLaunch)
            return 0;
        const t = bounceClock - l.start;
        if (t < 0 || (l.end && bounceClock >= l.end))
            return 0;
        return bounceShape(t % bouncePeriod);
    }
    // One hop plus a small rebound and a pause (bouncePeriod ms in total).
    function bounceShape(p) {
        const hi = s * 0.52, lo = s * 0.10;
        if (p < 270) { const u = p / 270; return hi * (1 - (1 - u) * (1 - u)); }   // OutQuad up
        p -= 270;
        if (p < 330) { const u = p / 330; return hi * (1 - u * u); }               // InQuad down
        p -= 330;
        if (p < 110) { const u = p / 110; return lo * (1 - (1 - u) * (1 - u)); }
        p -= 110;
        if (p < 110) { const u = p / 110; return lo * (1 - u * u); }
        return 0;
    }
    FrameAnimation {
        running: dock.launchCount > 0
        onTriggered: {
            const now = Date.now();
            let changed = false;
            for (const key in dock.launching) {
                const l = dock.launching[key];
                if (!l.end && now - l.start > dock.launchTimeout)
                    dock.clearLaunching(key);
                if (l.end && now >= l.end) {
                    delete dock.launching[key];
                    changed = true;
                }
            }
            dock.bounceClock = now;
            if (changed)
                dock.launchCount = Object.keys(dock.launching).length;
        }
    }

    // ================================================================ helpers
    function taskAt(i) {
        return taskRepeater.itemAt(i);
    }

    function findTaskRowByKey(key) {
        for (let i = 0; i < taskRepeater.count; ++i) {
            const t = taskRepeater.itemAt(i);
            if (t && t.appKey === key)
                return i;
        }
        return -1;
    }

    function availableAbove(anchorY) {
        return screenGeometry.height - (height - anchorY) - 16;
    }

    // TasksModel.move() reorders rows but not its launcher list.
    function moveTask(from, to) {
        if (from < 0 || to < 0 || from === to)
            return;
        // syncLaunchers() updates launcherList from the new row order without
        // re-sorting the rows; assigning launcherList directly makes TasksModel
        // rebuild its manual order and scrambles the icons.
        if (tasksModel.move(from, to))
            tasksModel.syncLaunchers();
    }

    function addLauncherAt(url, pos) {
        const key = DockSystem.launcherKey(url);
        if (findTaskRowByKey(key) < 0 || tasksModel.launcherPosition(url) < 0)
            tasksModel.requestAddLauncher(url);
        Qt.callLater(() => {
            const row = dock.findTaskRowByKey(key);
            if (row >= 0 && pos >= 0 && row !== pos)
                dock.moveTask(row, Math.min(pos, taskRepeater.count - 1));
        });
    }

    function togglePinned(task) {
        if (task.pinned) {
            tasksModel.requestRemoveLauncher(task.launcherUrl);
        } else {
            const row = task.index;
            const key = task.appKey;
            tasksModel.requestAddLauncher(task.launcherUrl);
            Qt.callLater(() => {
                const now = dock.findTaskRowByKey(key);
                if (now >= 0 && now !== row)
                    dock.moveTask(now, row);
            });
        }
    }

    function poofAt(cx, cy) {
        poofComponent.createObject(hideLayer, { x: cx - s * 0.65, y: cy - s * 0.65, size: s * 1.3 });
    }

    // ================================================================ previews
    property int previewSuppressedFor: -1

    function dismissPreview() {
        previewTimer.stop();
        previewPopup.hide();
        if (hoveredItem.kind === "task")
            previewSuppressedFor = hoveredItem.index;
    }

    function previewAnchorFor(task) {
        return task.slot ? task.slot.restX + s / 2 : task.centerX;
    }

    onHoveredItemChanged: {
        if (hoveredItem.kind !== "task" || hoveredItem.index !== previewSuppressedFor)
            previewSuppressedFor = -1;
        if (hoveredItem.kind === "task") {
            previewHideTimer.stop();
            const task = taskAt(hoveredItem.index);
            if (previewPopup.visible) {
                if (task && task.hasWindows && DockSettings.windowPreviews) {
                    previewPopup.anchorX = previewAnchorFor(task);
                    previewPopup.showFor(task);
                } else {
                    previewPopup.hide();
                }
            } else {
                previewTimer.restart();
            }
        } else {
            previewTimer.stop();
            if (previewPopup.visible)
                previewHideTimer.restart();
        }
    }

    Timer {
        id: previewTimer
        interval: 450
        onTriggered: {
            if (!DockSettings.windowPreviews || dock.anyPopupOpen || dock.hoveredItem.kind !== "task")
                return;
            if (dock.hoveredItem.index === dock.previewSuppressedFor)
                return;
            const task = dock.taskAt(dock.hoveredItem.index);
            if (!task || !task.hasWindows)
                return;
            previewPopup.anchorX = dock.previewAnchorFor(task);
            previewPopup.anchorBottom = dock.magnifiedTop - 10;
            previewPopup.showFor(task);
        }
    }
    Timer {
        id: previewHideTimer
        interval: 320
        onTriggered: {
            if (!previewPopup.hovered && dock.hoveredItem.kind !== "task")
                previewPopup.hide();
        }
    }

    PreviewPopup {
        id: previewPopup
        dockWindow: dock
        taskSource: tasksModel
        anchorBottom: dock.magnifiedTop - 10
        onHoveredChanged: hovered ? previewHideTimer.stop() : previewHideTimer.restart()
    }

    // ================================================================ menus
    GlassMenu { id: contextMenu }
    StackPopup {
        id: stackPopup
        onVisibleChanged: if (!visible && stack) stack.active = false
    }
    ConfirmDialog { id: confirmDialog }

    function showMenu(entries, anchorX) {
        dismissPreview();
        const anchorY = barTop - 6;
        if (contextMenu.visible) {
            // A popup can't be unmapped and remapped in the same frame on Wayland.
            contextMenu.dismissAll();
            menuReopen.pending = { entries: entries, anchorX: anchorX, anchorY: anchorY };
            menuReopen.restart();
            return;
        }
        contextMenu.popupAbove(entries, dock, anchorX, anchorY, availableAbove(anchorY));
    }
    Timer {
        id: menuReopen
        property var pending: null
        interval: 80
        onTriggered: {
            const p = pending;
            pending = null;
            if (p)
                contextMenu.popupAbove(p.entries, dock, p.anchorX, p.anchorY, dock.availableAbove(p.anchorY));
        }
    }

    function openTaskMenu(task) {
        const entries = [];
        const wins = task.windowEntries();
        const row = task.index;
        const isGroup = task.isGroup;
        wins.forEach((w, c) => {
            entries.push({
                text: w.title || task.appName,
                checked: w.active,
                icon: w.minimized ? "window-minimize" : "",
                action: () => tasksModel.requestActivate(isGroup ? tasksModel.makeModelIndex(row, c) : tasksModel.makeModelIndex(row)),
            });
        });
        if (wins.length > 0)
            entries.push({ separator: true });

        const actions = DockSystem.appActions(task.launcherUrl);
        for (const a of actions) {
            const name = a.name;
            const url = task.launcherUrl;
            entries.push({ text: a.text, icon: a.icon, action: () => DockSystem.runAppAction(url, name) });
        }
        if (actions.length > 0)
            entries.push({ separator: true });

        const url = task.launcherUrl;
        const hasUrl = url.toString() !== "";
        const options = [
            { text: "Keep in Dock", checked: task.pinned, enabled: hasUrl, action: () => dock.togglePinned(task) },
            { text: "Open at Login", checked: hasUrl && DockSystem.appLaunchesAtLogin(url), enabled: hasUrl,
              action: () => DockSystem.setAppLaunchesAtLogin(url, !DockSystem.appLaunchesAtLogin(url)) },
        ];
        options.push({ text: "Hide from Dock", action: () => DockSettings.setAppHidden(task.appKey, true) });
        if (hasUrl && DockSystem.canEditApplication(url)) {
            options.push({ separator: true });
            options.push({ text: "Edit Application…", icon: "document-edit", action: () => DockSystem.editApplication(url) });
        }
        const key = task.appKey;
        options.push({ separator: true });
        options.push({ text: "Change Icon…", icon: "preferences-desktop-icons", enabled: key !== "",
                       action: () => DockSystem.chooseCustomIcon(key) });
        if (DockSystem.hasCustomIcon(key))
            options.push({ text: "Use Default Icon", action: () => DockSystem.resetCustomIcon(key) });
        if (task.hasWindows && (task.model.AppPid ?? 0) > 0) {
            const pid = task.model.AppPid;
            options.push({ separator: true });
            options.push({ text: "Force Quit", icon: "process-stop", action: () => DockSystem.killProcess(pid) });
        }
        entries.push({ text: "Options", submenu: options });
        entries.push({ separator: true });

        if (task.hasWindows) {
            if (task.model.CanLaunchNewInstance !== false)
                entries.push({ text: "New Window", icon: "window-new", action: () => task.newInstance() });
            const uuids = wins.map(w => w.uuid).filter(u => !!u);
            entries.push({ text: "Show All Windows", enabled: uuids.length > 0, action: () => DockSystem.presentWindows(uuids) });
            entries.push({ text: "Hide", enabled: wins.some(w => !w.minimized), action: () => task.minimizeAll() });
            entries.push({ separator: true });
            entries.push({ text: "Quit", action: () => task.closeAll() });
        } else if (!task.isStartup) {
            entries.push({ text: "Open", action: () => task.launch() });
        }
        showMenu(entries, previewAnchorFor(task));
    }

    function openDockMenu(anchorX) {
        showMenu([
            { text: DockSettings.autoHide ? "Turn Hiding Off" : "Turn Hiding On",
              action: () => DockSettings.autoHide = !DockSettings.autoHide },
            { text: DockSettings.magnification ? "Turn Magnification Off" : "Turn Magnification On",
              action: () => DockSettings.magnification = !DockSettings.magnification },
            { text: "Hide When Windows Overlap", checked: DockSettings.dodgeWindows, enabled: !DockSettings.autoHide,
              action: () => DockSettings.dodgeWindows = !DockSettings.dodgeWindows },
            { text: "Show Window Previews", checked: DockSettings.windowPreviews,
              action: () => DockSettings.windowPreviews = !DockSettings.windowPreviews },
            { separator: true },
            { text: "Dock Settings…", icon: "configure", action: () => dock.openSettings() },
            { separator: true },
            { text: "Quit Dock", icon: "application-exit", action: () => Qt.quit() },
        ], anchorX);
    }

    function openStackMenu(item) {
        const path = item.path;
        showMenu([
            { text: "Open “" + item.label + "”", icon: item.iconSource, action: () => DockSystem.openUrl(DockSystem.fileUrl(path)) },
            { separator: true },
            { text: "Remove from Dock", action: () => DockSettings.removeStack(path) },
        ], item.restCenter);
    }

    // --- background apps (tray)
    function globalPoint(x, y) {
        const g = screenGeometry;
        return Qt.point(Math.round(g.x + x), Math.round(g.y + g.height - height + y));
    }

    property string pendingTrayMenu: ""
    property real pendingTrayAnchor: 0
    property string pendingTrayItemId: ""

    function openTrayMenu(item) {
        dismissPreview();
        pendingTrayMenu = item.key;
        pendingTrayItemId = item.itemId;
        pendingTrayAnchor = item.restCenter;
        const p = globalPoint(item.restCenter, barTop);
        trayModel.requestMenu(item.key, p.x, p.y);
    }

    function trayMenuEntries(key, entries) {
        return entries.map(e => {
            if (e.separator)
                return { separator: true };
            const id = e.id;
            const out = { text: e.text, icon: e.icon, enabled: e.enabled };
            if (e.checked !== undefined)
                out.checked = e.checked;
            if (e.submenu)
                out.submenu = dock.trayMenuEntries(key, e.submenu);
            else
                out.action = () => trayModel.menuEvent(key, id);
            return out;
        });
    }

    Connections {
        target: trayModel
        function onMenuReady(key, entries) {
            if (dock.selfTest) {
                const summarize = list => list.map(e => e.separator ? "---" : (e.text + (e.checked !== undefined ? (e.checked ? "[x]" : "[ ]") : "")
                                                                               + (e.enabled === false ? "(disabled)" : "")
                                                                               + (e.submenu ? " >{" + summarize(e.submenu) + "}" : ""))).join(" | ");
                console.warn("SELFTEST menu", key.split("/")[0], ":", summarize(entries));
            }
            if (key !== dock.pendingTrayMenu || entries.length === 0)
                return;
            dock.pendingTrayMenu = "";
            const id = dock.pendingTrayItemId;
            const menu = dock.trayMenuEntries(key, entries);
            if (id !== "")
                menu.push({ separator: true }, { text: "Hide from Dock", action: () => DockSettings.setTrayItemHidden(id, true) });
            dock.showMenu(menu, dock.pendingTrayAnchor);
        }
    }

    function openTrashMenu(item) {
        showMenu([
            { text: "Open", action: () => DockSystem.openTrash() },
            { separator: true },
            { text: "Empty Trash…", enabled: !DockSystem.trashEmpty, action: () => dock.confirmEmptyTrash(item.restCenter) },
        ], item.restCenter);
    }

    function confirmEmptyTrash(anchorX) {
        confirmDialog.ask(dock, anchorX, barTop - 8, {
            icon: "user-trash-full",
            title: "Are you sure you want to permanently erase the items in the Trash?",
            message: "You can’t undo this action.",
            confirmText: "Empty Trash",
            destructive: true,
            onConfirm: () => DockSystem.emptyTrash(),
        });
    }

    function openStack(item) {
        dismissPreview();
        item.stackModel.active = true; // lists the folder now, watches it while open
        const anchorBottom = barTop - 8;
        stackPopup.openFor(item.stackModel, dock, item.restCenter, anchorBottom, availableAbove(anchorBottom));
    }

    // ================================================================ settings
    Loader {
        id: settingsLoader
        active: false
        sourceComponent: SettingsWindow {
            dockController: controller
            dockRef: dock
        }
    }

    // --- lists for Settings → Hidden Items
    readonly property var knownApps: {
        taskRepeater.count; // dependencies
        DockSettings.hiddenApps;
        const list = [];
        const seen = {};
        for (let i = 0; i < taskRepeater.count; ++i) {
            const t = taskRepeater.itemAt(i);
            if (!t || !t.appKey || seen[t.appKey])
                continue;
            seen[t.appKey] = true;
            list.push({ key: t.appKey, name: t.appName || t.appKey, icon: t.icon });
        }
        for (const key of DockSettings.hiddenApps)
            if (!seen[key])
                list.push({ key: key, name: key + " (not running)", icon: "application-x-executable" });
        return list;
    }
    property var knownTrayItems: []
    function refreshTrayItems() {
        const list = trayModel.allItems();
        const seen = {};
        for (const it of list)
            seen[it.itemId] = true;
        for (const id of DockSettings.hiddenTrayItems)
            if (!seen[id])
                list.push({ itemId: id, title: id + " (not running)", icon: "application-x-executable" });
        knownTrayItems = list;
    }
    Connections {
        target: trayModel
        function onItemsChanged() { dock.refreshTrayItems(); }
    }
    Connections {
        target: DockSettings
        function onHiddenTrayItemsChanged() { dock.refreshTrayItems(); }
    }

    function openSettings() {
        DockSystem.refreshEffects();
        settingsLoader.active = true;
        const w = settingsLoader.item;
        w.show();
        w.raise();
        w.requestActivate();
    }

    Connections {
        target: DockSystem
        function onSettingsRequested() { dock.openSettings(); }
    }

    // ================================================================ drag and drop
    function beginTaskDrag(task) {
        dismissPreview();
        dragHandledInside = false;
        dragLeftDock = false;
        dragSource = { key: task.appKey, pinned: task.pinned, launcherUrl: task.launcherUrl,
                       restX: task.slot ? task.slot.restX : -1 };
        dragTaskItem = task;
        dragTaskKey = task.appKey;
        gapIndex = insertionIndexFor(hoverX);
    }

    // Leaves drag mode. Called on drop *and* from Drag.onDragFinished, because the
    // latter is not reliable: it lives on the dragged delegate, which the reorder
    // can recreate, and then it never fires, leaving the dock stuck mid-drag.
    function endTaskDrag() {
        dragTaskKey = "";
        dragTaskItem = null;
        gapIndex = -1;
        dropTarget = { kind: "", index: -1 };
        dragLeftDock = false;
    }

    function finishTaskDrag(task, dropAction) {
        if (dragHandledInside)
            return; // dropped on the dock: dragDropped() finishes up
        const src = dragSource;
        const leftDock = dragTaskKey !== "" && dragLeftDock && !dragHandledInside;
        endTaskDrag();
        dragSource = null;
        dragHandledInside = false;
        if (leftDock && src && src.pinned) {
            poofAt(src.restX >= 0 ? src.restX + s / 2 : hoverX, barTop + barH / 2);
            tasksModel.requestRemoveLauncher(src.launcherUrl);
        }
    }

    function completeInternalDrop(target, insertAt) {
        const src = dragSource;
        const item = dragTaskItem;
        if (dragTaskKey === "" || !src) { // already cleaned up
            dragHandledInside = false;
            return;
        }
        let from = dragTaskIndex;
        if (from < 0 || !taskAt(from) || taskAt(from).appKey !== src.key)
            from = findTaskRowByKey(src.key);
        if (target.kind === "trash") {
            const trashX = layout.trash ? layout.trash.x + s / 2 : hoverX;
            endTaskDrag();
            if (src.pinned) {
                poofAt(trashX, barTop + barH / 2);
                tasksModel.requestRemoveLauncher(src.launcherUrl);
            }
        } else {
            // Land the icon exactly in the gap it was dropped into.
            if (item && layout.gap)
                item.heldX = layout.gap.x;
            const to = from >= 0 && insertAt >= 0 ? modelPositionForGap(insertAt, from) : -1;
            if (to >= 0)
                moveTask(from, to);
            endTaskDrag();
        }
        dragSource = null;
        dragHandledInside = false;
    }

    function classifyDrag(drag) {
        const info = { internal: false, apps: [], dirs: [], files: [] };
        if (drag.formats.indexOf("application/x-macdock-task") >= 0) {
            info.internal = true;
            return info;
        }
        for (const u of drag.urls) {
            const url = String(u);
            const app = DockSystem.normalizeLauncherUrl(url);
            if (app.toString() !== "")
                info.apps.push(app);
            else if (DockSystem.isDirectory(url))
                info.dirs.push(url);
            else
                info.files.push(url);
        }
        return info;
    }

    function dragUpdate(drag) {
        const info = dragInfo;
        const x = drag.x;
        if (info.internal) {
            dragLeftDock = false;
            const hit = hitTest(x);
            if (hit.kind === "trash") {
                gapIndex = -1;
                dropTarget = hit;
            } else {
                dropTarget = { kind: "", index: -1 };
                gapIndex = insertionIndexFor(x);
            }
            drag.accept(Qt.MoveAction);
            return;
        }
        const hasFiles = info.files.length > 0 || info.dirs.length > 0;
        if (info.apps.length > 0 && !hasFiles) {
            gapIndex = insertionIndexFor(x);
            dropTarget = { kind: "", index: -1 };
            drag.accept(Qt.CopyAction);
            return;
        }
        gapIndex = -1;
        const hit = hitTest(x);
        const sepX = layout.sep ? layout.sep.x : width;
        if (hit.kind === "task" && hasFiles) {
            dropTarget = hit;
            drag.accept(Qt.CopyAction);
        } else if (hit.kind === "trash" && hasFiles) {
            dropTarget = hit;
            drag.accept(Qt.MoveAction);
        } else if (info.dirs.length > 0 && x >= sepX - gap) {
            dropTarget = { kind: "stacks", index: -1 };
            drag.accept(Qt.LinkAction);
        } else {
            dropTarget = { kind: "", index: -1 };
            drag.accepted = false;
        }
    }

    function dragDropped(drop) {
        const info = dragInfo;
        const target = dropTarget;
        const insertAt = gapIndex;
        externalDrag = false;

        if (info.internal) {
            dragHandledInside = true;
            drop.accept(Qt.MoveAction);
            // Touch the model only once the drag has fully unwound. Until then the
            // gap stays open and the dragged icon hidden, so nothing moves twice.
            Qt.callLater(() => dock.completeInternalDrop(target, insertAt));
            return;
        }
        gapIndex = -1;
        dropTarget = { kind: "", index: -1 };
        if (info.apps.length > 0 && insertAt >= 0) {
            const base = dock.modelPositionForGap(insertAt, -1);
            info.apps.forEach((url, i) => dock.addLauncherAt(url, base + i));
            drop.accept(Qt.CopyAction);
            return;
        }
        const urls = info.files.concat(info.dirs);
        if (target.kind === "task") {
            tasksModel.requestOpenUrls(tasksModel.makeModelIndex(target.index), urls);
            drop.accept(Qt.CopyAction);
        } else if (target.kind === "trash") {
            DockSystem.moveToTrash(urls);
            drop.accept(Qt.MoveAction);
        } else if (target.kind === "stacks") {
            for (const d of info.dirs)
                DockSettings.addStack(DockSystem.localPath(d));
            drop.accept(Qt.LinkAction);
        }
    }

    // ================================================================ scene
    Item {
        id: root
        anchors.fill: parent

        HoverHandler {
            id: hover
            // High-polling-rate mice report 1000+ positions a second; only keep the
            // latest and process it once per frame (see frameTick).
            onPointChanged: dock.queuePointer(point.position.x, point.position.y)
            onHoveredChanged: {
                if (!hovered) {
                    dock.pointerDirty = false;
                    dock.pointerLeft();
                }
            }
        }

        DropArea {
            anchors.fill: parent
            onEntered: drag => {
                dock.dragInfo = dock.classifyDrag(drag);
                if (!dock.dragInfo.internal)
                    dock.externalDrag = true;
                dock.dragUpdate(drag);
                // Always accept entry: a DropArea that rejects the enter event gets
                // no further move events, so dragging on to a valid target would fail.
                if (dock.dragInfo.internal || drag.hasUrls)
                    drag.accepted = true;
            }
            onPositionChanged: drag => dock.dragUpdate(drag)
            onExited: {
                if (dock.dragInfo.internal)
                    dock.dragLeftDock = true;
                dock.externalDrag = false;
                dock.gapIndex = -1;
                dock.dropTarget = { kind: "", index: -1 };
            }
            onDropped: drop => dock.dragDropped(drop)
        }

        // Genie (Magic Lamp) targets live here: unaffected by auto-hide sliding.
        Item {
            id: proxyLayer
            anchors.fill: parent
        }

        Item {
            id: hideLayer
            width: parent.width
            height: parent.height
            y: dock.hideOffset
            opacity: 1 - Math.max(0, dock.hideProgress - 0.85) / 0.15

            GlassPanel {
                id: barBg
                x: dock.layout.bgLeft
                width: dock.layout.bgRight - dock.layout.bgLeft
                y: dock.barTop
                height: dock.barH
                radius: dock.barRadius
                shadowMargin: 26
                rimWidth: 1.5
                Behavior on x { enabled: dock.animateLayout; NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }
                Behavior on width { enabled: dock.animateLayout; NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }

                // Liquid Glass: the wallpaper behind the bar, refracted (vendor/liquidglass's
                // <lg-dock> shelf). The settings sliders map onto the library's optics.
                LiquidGlassLens {
                    anchors.fill: parent
                    active: dock.lensWanted && !dock.lensOccluded
                    source: controller.wallpaper
                    fillMode: controller.wallpaperFillMode
                    backgroundColor: controller.wallpaperColor
                    screenSize: Qt.size(dock.screenGeometry.width, dock.screenGeometry.height)
                    // The surface spans the screen's width and sits on its bottom edge.
                    screenPos: Qt.point(barBg.x, dock.screenGeometry.height - dock.height + barBg.y + dock.hideOffset)
                    radius: barBg.radius
                    refraction: DockSettings.liquidRefraction * 1.8                 // 10 -> 18 px
                    bezel: Math.max(0.15, Math.min(1, DockSettings.liquidEdgeSize / 4)) // 2 -> 0.5
                    chroma: DockSettings.liquidFringing / 30                         // 3 -> 0.1
                    blur: DockSettings.liquidBlur * 0.5                              // 4 -> 2 px
                    tint: Theme.lensTint
                    borderColor: Theme.lensBorder
                }

                // Empty bar space: right-click for the dock menu.
                MouseArea {
                    anchors.fill: parent
                    acceptedButtons: Qt.RightButton
                    onPressed: event => dock.openDockMenu(barBg.x + event.x)
                }
            }

            // Separator between apps and folders/trash. Drag it vertically to resize the dock.
            Item {
                visible: dock.layout.sep !== null
                x: dock.layout.sep ? dock.layout.sep.x : 0
                width: dock.layout.sep ? dock.layout.sep.w : 0
                y: dock.barTop
                height: dock.barH
                Behavior on x { enabled: dock.animateLayout; NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }

                Rectangle {
                    anchors.centerIn: parent
                    width: 1
                    height: Math.round(dock.barH * 0.62)
                    color: Theme.separator
                }
                MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.SizeVerCursor
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    preventStealing: true
                    property real startFromBottom: 0
                    property int startSize: 0

                    // Distance from the screen's bottom edge: the surface is anchored
                    // there, so this is stable no matter how the dock re-lays itself out.
                    function fromBottom(event) {
                        return root.height - mapToItem(root, event.x, event.y).y;
                    }
                    function finish() {
                        if (!dock.resizing)
                            return;
                        dock.resizing = false;
                        if (!hover.hovered)
                            hideTimer.restart();
                    }

                    onPressed: event => {
                        if (event.button === Qt.RightButton) {
                            dock.openDockMenu(parent.x + parent.width / 2);
                            return;
                        }
                        dock.dismissPreview();
                        startFromBottom = fromBottom(event);
                        startSize = DockSettings.iconSize;
                        dock.frozenExclusiveZone = dock.liveExclusiveZone;
                        dock.resizing = true;
                    }
                    onPositionChanged: event => {
                        if (!dock.resizing || !(pressedButtons & Qt.LeftButton))
                            return;
                        // The bar is ~1.31x the icon size tall: scale so its top edge
                        // tracks the pointer.
                        const delta = fromBottom(event) - startFromBottom;
                        const size = Math.max(24, Math.min(dock.maxIconSize, Math.round(startSize + delta / 1.31)));
                        if (size !== DockSettings.iconSize)
                            DockSettings.iconSize = size;
                    }
                    onReleased: finish()
                    onCanceled: finish()
                }
            }

            Repeater {
                id: taskRepeater
                model: tasksModel
                readonly property bool debugRows: DockSystem.env("MACDOCK_DEBUG_TASKS") !== ""
                function dumpRows(why) {
                    if (!debugRows)
                        return;
                    const r = [];
                    for (let i = 0; i < count; ++i) {
                        const t = itemAt(i);
                        r.push(t ? t.appKey + (t.isStartup ? "[S]" : t.isLauncher ? "[L]" : "[W" + t.windowCount + "]") : "?");
                    }
                    console.warn("ROWS", Date.now() % 100000, why, r.join(" "));
                }
                onItemAdded: (i, item) => Qt.callLater(() => dumpRows("+" + i))
                onItemRemoved: (i, item) => Qt.callLater(() => dumpRows("-" + i))
                delegate: TaskDelegate {
                    dockView: dock
                    taskSource: tasksModel
                    // Don't slide a new delegate in before it has been placed once, and
                    // don't animate the dragged icon: on drop it lands right in the gap.
                    Behavior on x { enabled: dock.animateLayout && settled && !isDragSource; NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }
                }
            }

            // Folder stacks (e.g. Downloads).
            Repeater {
                id: stackRepeater
                model: DockSettings.stacks
                delegate: SlotIcon {
                    id: stackItem
                    required property int index
                    required property string modelData
                    readonly property string path: modelData
                    property alias stackModel: folderModel
                    slot: dock.layout.stacks[index] ?? null
                    iconSource: folderModel.folderIcon
                    label: folderModel.folderName
                    hovered: dock.hoveredItem.kind === "stack" && dock.hoveredItem.index === index
                    isDropTarget: dock.dropTarget.kind === "stacks"
                    onActivated: dock.openStack(stackItem)
                    onMenuRequested: dock.openStackMenu(stackItem)

                    FolderStackModel {
                        id: folderModel
                        folder: stackItem.modelData
                        limit: 40
                    }
                }
            }

            // Background apps (tray icons).
            Repeater {
                id: trayRepeater
                model: trayModel
                delegate: TraySlot {}
            }

            SlotIcon {
                id: trashItem
                visible: DockSettings.showTrash && slot !== null
                slot: dock.layout.trash
                iconSource: DockSystem.trashEmpty ? "user-trash" : "user-trash-full"
                iconKey: DockSystem.trashEmpty ? "trash" : "trash-full"
                label: "Trash"
                hovered: dock.hoveredItem.kind === "trash"
                isDropTarget: dock.dropTarget.kind === "trash"
                onActivated: DockSystem.openTrash()
                onMenuRequested: dock.openTrashMenu(trashItem)
            }

            LabelBubble {
                id: label
                readonly property Item target: {
                    const h = dock.hoveredItem;
                    if (h.kind === "task")
                        return dock.taskAt(h.index);
                    if (h.kind === "stack")
                        return stackRepeater.itemAt(h.index);
                    if (h.kind === "tray")
                        return trayRepeater.itemAt(h.index);
                    if (h.kind === "trash")
                        return trashItem;
                    return null;
                }
                maxX: dock.width
                shown: target !== null && !previewPopup.visible && !dock.anyPopupOpen
                       && dock.dragTaskKey === "" && dock.hideProgress < 0.01
                text: target ? (target.appName ?? target.label ?? "") : ""
                anchorX: target ? target.centerX : 0
                anchorBottom: target ? target.iconTop - 10 : 0
            }
        }
    }

    Component {
        id: poofComponent
        PoofEffect {}
    }

    // ================================================================ self-test
    // `macdock --selftest` drives the UI through its states without touching
    // real input or settings, so it can be verified with screenshots.
    readonly property bool selfTest: Qt.application.arguments.indexOf("--selftest") >= 0
    property int selfTestStep: 0
    property var selfTestLaunchers: []
    property int selfTestOrigSize: 0
    Timer {
        id: hoverSweep
        interval: 1
        repeat: true
        property real phase: 0
        onTriggered: {
            phase += 0.002;
            dock.selfTestPointer(dock.width / 2 + Math.sin(phase) * 400, dock.barTop + dock.barH / 2);
        }
    }
    Timer {
        id: resizeSweep
        interval: 16
        repeat: true
        property int t: 0
        onTriggered: {
            const phase = t++ / 60;            // ~1s up, ~1s down
            const k = phase < 1 ? phase : 2 - phase;
            DockSettings.iconSize = Math.round(dock.selfTestOrigSize + 48 * Math.max(0, k));
            if (phase >= 2) {
                stop();
                console.warn("SELFTEST sweep done, window height", dock.height, "zone", controller.exclusiveZone);
            }
        }
    }
    property string selfTestTrayId: ""
    // MACDOCK_SELFTEST_TRAYADD: track how far left each tray icon gets while settling
    Timer {
        id: trayXSampler
        property var minX: ({})
        property int ticks: 0
        interval: 8
        repeat: true
        onRunningChanged: if (running) ticks = 0
        onTriggered: {
            for (let i = 0; i < trayRepeater.count; ++i) {
                const it = trayRepeater.itemAt(i);
                if (it && it.visible)
                    minX[it.itemId] = Math.min(minX[it.itemId] ?? Infinity, it.x);
            }
            if (++ticks > 60)
                stop();
        }
    }
    function selfTestRows() {
        const r = [];
        for (let i = 0; i < taskRepeater.count; ++i)
            r.push(taskRepeater.itemAt(i) ? taskRepeater.itemAt(i).appKey : "?");
        return r.join(",");
    }
    // what HoverHandler.onPointChanged does with a real pointer
    function selfTestPointer(x, y) {
        queuePointer(x, y);
    }
    function firstRunningTask() {
        for (let i = 0; i < taskRepeater.count; ++i) {
            const t = taskRepeater.itemAt(i);
            if (t && t.hasWindows)
                return t;
        }
        return null;
    }
    Timer {
        running: dock.selfTest
        interval: parseInt(DockSystem.env("MACDOCK_SELFTEST_INTERVAL")) || 2500
        repeat: true
        onTriggered: {
            const step = dock.selfTestStep++;
            const t = dock.firstRunningTask();
            console.warn("SELFTEST step", step, Date.now());
            if (DockSystem.env("MACDOCK_SELFTEST_HIDE") !== "") {
                const visibleTasks = () => dock.layout.slots.filter(sl => sl.kind === "task").length;
                if (step === 0) {
                    console.warn("SELFTEST before: task slots", visibleTasks(), "rows", taskRepeater.count, "tray", trayModel.count, "known tray", dock.knownTrayItems.length);
                    DockSettings.setAppHidden("steam", true);
                    DockSettings.setTrayItemHidden("steam", true);
                } else if (step === 1) {
                    console.warn("SELFTEST hidden: task slots", visibleTasks(), "rows", taskRepeater.count, "tray", trayModel.count,
                                 "| rows", JSON.stringify(dock.layout.baseTaskRows),
                                 "| gap 4 -> model pos", dock.modelPositionForGap(4, -1), "| gap 5 -> model pos", dock.modelPositionForGap(5, -1),
                                 "| steam menu entry in settings list:", dock.knownApps.some(a => a.key === "steam"));
                    DockSettings.setAppHidden("steam", false);
                    DockSettings.setTrayItemHidden("steam", false);
                } else if (step === 2) {
                    console.warn("SELFTEST restored: task slots", visibleTasks(), "tray", trayModel.count, "hiddenApps", JSON.stringify(DockSettings.hiddenApps), "hiddenTray", JSON.stringify(DockSettings.hiddenTrayItems));
                } else {
                    Qt.quit();
                }
                return;
            }
            if (DockSystem.env("MACDOCK_SELFTEST_TRAYADD") !== "") {
                // hide a tray item, show it again, and check it doesn't slide in from the left
                if (step === 0) {
                    const first = trayRepeater.itemAt(0);
                    dock.selfTestTrayId = first ? first.itemId : "";
                    console.warn("SELFTEST tray items:", trayModel.count, "hiding", dock.selfTestTrayId);
                    if (dock.selfTestTrayId !== "")
                        DockSettings.setTrayItemHidden(dock.selfTestTrayId, true);
                } else if (step === 1) {
                    trayXSampler.minX = {};
                    DockSettings.setTrayItemHidden(dock.selfTestTrayId, false);
                    trayXSampler.restart();
                } else if (step === 2) {
                    const r = [];
                    for (let i = 0; i < trayRepeater.count; ++i) {
                        const it = trayRepeater.itemAt(i);
                        r.push(`${it.itemId}: min ${Math.round(trayXSampler.minX[it.itemId] ?? -1)} rest ${Math.round(it.slot ? it.slot.x : -1)}`);
                    }
                    console.warn("SELFTEST tray re-added | bg", Math.round(dock.layout.bgLeft), "|", r.join(" | "));
                } else {
                    Qt.quit();
                }
                return;
            }
            if (DockSystem.env("MACDOCK_SELFTEST_TRAY") !== "") {
                // fetch every background app's menu and log what was parsed
                if (step === 0) {
                    console.warn("SELFTEST tray items:", trayModel.count);
                    for (let i = 0; i < trayRepeater.count; ++i) {
                        const it = trayRepeater.itemAt(i);
                        console.warn("SELFTEST tray", i, JSON.stringify(it.title), "isMenu:", it.itemIsMenu);
                        trayModel.requestMenu(it.key, 0, 0);
                    }
                } else if (step >= 2) {
                    Qt.quit();
                }
                return;
            }
            if (DockSystem.env("MACDOCK_SELFTEST_REORDER") !== "") {
                // simulate drag-reordering exactly like the DropArea path does
                const dump = why => {
                    const r = [];
                    for (let i = 0; i < taskRepeater.count; ++i) {
                        const it = taskRepeater.itemAt(i);
                        r.push(it ? `${i}:${it.appKey}${it.isLauncher ? "[L]" : ""}@${Math.round(it.x)}/${it.slot ? Math.round(it.slot.x) : "-"}${it.visible ? "" : "(hidden)"}` : `${i}:?`);
                    }
                    const m = [];
                    for (let i = 0; i < tasksModel.count; ++i)
                        m.push(DockSystem.launcherKey(tasksModel.data(tasksModel.makeModelIndex(i), TaskManager.AbstractTasksModel.LauncherUrlWithoutIcon) ?? ""));
                    console.warn("SELFTEST", why, "| model", m.join(","), "| bg", Math.round(dock.layout.bgLeft), "-", Math.round(dock.layout.bgRight),
                                 "|", r.join(" "), "| launchers", tasksModel.launcherList.map(u => DockSystem.launcherKey(u)).join(","));
                };
                const simulateDrag = (row, gap) => {
                    const it = taskRepeater.itemAt(row);
                    dock.beginTaskDrag(it);
                    dock.dragInfo = { internal: true, apps: [], dirs: [], files: [] };
                    dock.gapIndex = gap;
                    dock.dragDropped({ accept: () => {} });
                    dock.finishTaskDrag(it, Qt.MoveAction);
                };
                if (step === 0) {
                    dock.selfTestLaunchers = tasksModel.launcherList.slice();
                    dump("start");
                    simulateDrag(0, dock.layout.baseTaskRows.length - 1);
                    dump("moved first->last (immediate)");
                    Qt.callLater(() => dump("moved first->last (next tick)"));
                } else if (step === 1) {
                    dump("settled");
                    simulateDrag(taskRepeater.count - 1, 0);
                    dump("moved last->first (immediate)");
                } else if (step === 2) {
                    dump("settled");
                    simulateDrag(1, 3);
                    dump("moved 1->gap3 (immediate)");
                } else if (step === 3) {
                    dump("settled");
                } else {
                    Qt.quit();
                }
                return;
            }
            if (DockSystem.env("MACDOCK_SELFTEST_HOVER") !== "") {
                // stress: a 1000 Hz mouse sweeping across the dock (real pointer path)
                if (step === 0) { dock.visibilityModeOverride = 0; hoverSweep.start(); }
                if (step >= 5) { hoverSweep.stop(); dock.inZone = false; Qt.quit(); }
                return;
            }
            if (DockSystem.env("MACDOCK_SELFTEST_LEAK") !== "") {
                // stress: previews (PipeWire streams) open/close + hover sweeps
                if (step >= 80) { Qt.quit(); return; }
                if (step % 2 === 0) {
                    dock.inZone = true;
                    dock.hoverX = (step * 37) % dock.width;
                    if (t) { previewPopup.anchorX = dock.previewAnchorFor(t); previewPopup.showFor(t); }
                } else {
                    dock.inZone = false;
                    previewPopup.hide();
                }
                return;
            }
            if (DockSystem.env("MACDOCK_SELFTEST_RESIZE") !== "") {
                // simulate a separator drag: sweep the size up and back down
                if (step === 0) {
                    dock.selfTestOrigSize = DockSettings.iconSize;
                    dock.frozenExclusiveZone = dock.liveExclusiveZone;
                    dock.resizing = true;
                    console.warn("SELFTEST resize start, window height", dock.height, "zone", controller.exclusiveZone);
                    resizeSweep.start();
                } else if (step === 2) {
                    dock.resizing = false;
                    DockSettings.iconSize = dock.selfTestOrigSize;
                    console.warn("SELFTEST resize end, window height", dock.height, "zone", controller.exclusiveZone);
                } else if (step > 2) {
                    Qt.quit();
                }
                return;
            }
            if (DockSystem.env("MACDOCK_SELFTEST_ZONE") !== "") {
                // exclusive-zone toggling: always-visible / auto-hide / always-visible
                if (step < 3) {
                    dock.visibilityModeOverride = step === 1 ? 1 : 0;
                    console.warn("SELFTEST zone mode", dock.visibilityMode, "requested zone", controller.exclusiveZone);
                } else {
                    Qt.quit();
                }
                return;
            }
            switch (step) {
            case 0: // hover-magnify over the first running app
                dock.inZone = true;
                dock.hoverX = t ? t.slot.restX + dock.s / 2 : dock.width / 2;
                break;
            case 1: // keep hovering: the dwell timer has opened the window previews
                break;
            case 2: // task context menu
                dock.inZone = false;
                previewPopup.hide();
                if (t) dock.openTaskMenu(t);
                break;
            case 3: // cascade into "Options"
                for (let i = 0; i < contextMenu.items.length; ++i)
                    if (contextMenu.items[i].submenu) { contextMenu.highlighted = i; contextMenu.openSubmenu(i); }
                break;
            case 4: // dock background menu (showMenu() handles re-opening)
                dock.openDockMenu(dock.width / 2);
                break;
            case 5: // folder stack
                contextMenu.dismissAll();
                if (stackRepeater.count > 0) dock.openStack(stackRepeater.itemAt(0));
                break;
            case 6: // confirmation sheet
                stackPopup.close();
                dock.confirmEmptyTrash(trashItem.restCenter);
                break;
            case 7: // auto-hide slide-out
                confirmDialog.close();
                dock.forceHidden = true;
                break;
            case 8: // and back
                dock.forceHidden = false;
                break;
            case 9: // dodge windows: hides if a window covers the dock area
                dock.visibilityModeOverride = 2;
                break;
            case 10:
                console.warn("SELFTEST dodge overlapping =", dock.overlapping, "hideProgress =", dock.hideProgress);
                break;
            case 11: // reorder (and then restore) the first two pinned apps
                dock.visibilityModeOverride = -1;
                dock.selfTestLaunchers = tasksModel.launcherList.slice();
                console.warn("SELFTEST launchers before:", tasksModel.launcherList);
                console.warn("SELFTEST rows before:", dock.selfTestRows());
                dock.moveTask(0, 1);
                console.warn("SELFTEST rows after:", dock.selfTestRows());
                console.warn("SELFTEST launchers after move(0,1):", tasksModel.launcherList, "saved:", DockSettings.launchers);
                break;
            case 12:
                dock.moveTask(1, 0);
                console.warn("SELFTEST rows restored:", dock.selfTestRows());
                console.warn("SELFTEST launchers restored:", tasksModel.launcherList,
                             "identical:", JSON.stringify(tasksModel.launcherList) === JSON.stringify(dock.selfTestLaunchers));
                break;
            case 13: { // pin by "dropping" a .desktop file at position 2
                const url = DockSystem.normalizeLauncherUrl("file:///usr/share/applications/systemsettings.desktop");
                console.warn("SELFTEST normalized drop url:", url);
                dock.addLauncherAt(url, 2);
                break;
            }
            case 14:
                console.warn("SELFTEST rows after pin:", dock.selfTestRows(), "launchers:", tasksModel.launcherList);
                tasksModel.requestRemoveLauncher(DockSystem.normalizeLauncherUrl("file:///usr/share/applications/systemsettings.desktop"));
                break;
            case 15:
                console.warn("SELFTEST rows after unpin:", dock.selfTestRows(), "launchers:", tasksModel.launcherList);
                break;
            default:
                Qt.quit();
            }
        }
    }

    // A background app (StatusNotifierItem), drawn a little smaller than apps.
    component TraySlot: Item {
        id: traySlot

        required property int index
        required property string key
        required property string itemId
        required property string title
        required property var icon
        required property bool needsAttention
        required property bool itemIsMenu

        readonly property var slot: dock.layout.tray[index] ?? null
        readonly property string label: title
        readonly property real centerX: x + width / 2
        readonly property real restCenter: slot ? slot.restX + slot.restW / 2 : centerX
        readonly property real iconTop: trayIcon.y + trayIcon.iconTop
        readonly property bool hovered: dock.hoveredItem.kind === "tray" && dock.hoveredItem.index === index

        // Same as TaskDelegate: hold the last position while there is no slot and
        // only animate once placed, or a tray icon that appears (an app starting in
        // the background) slides in from the screen's left edge.
        property real heldX: 0
        property bool settled: false
        x: slot ? slot.x : heldX
        width: slot ? slot.w : 0
        height: dock.height
        visible: slot !== null
        Behavior on x { enabled: dock.animateLayout && traySlot.settled; NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }
        onSlotChanged: {
            if (!slot)
                return;
            heldX = slot.x;
            if (!settled)
                Qt.callLater(() => { traySlot.settled = true; });
        }
        Component.onCompleted: {
            if (slot) {
                heldX = slot.x;
                Qt.callLater(() => { traySlot.settled = true; });
            }
        }

        DockIcon {
            id: trayIcon
            size: traySlot.width * 0.8
            renderSize: dock.renderSize * 0.8
            anchors.horizontalCenter: parent.horizontalCenter
            // centred where a full-size icon's centre would be
            y: dock.barBottom - dock.padBottom - (traySlot.width / dock.traySlotRatio) / 2 - height / 2
            source: traySlot.icon
            appName: traySlot.title
            pressed: trayMouse.pressed && trayMouse.containsMouse
        }

        // needs-attention dot
        Rectangle {
            visible: traySlot.needsAttention
            width: Math.max(6, Math.round(dock.s * 0.14))
            height: width
            radius: width / 2
            color: Theme.badge
            x: trayIcon.x + trayIcon.width - width * 0.6
            y: trayIcon.iconTop + trayIcon.y - height * 0.4
        }

        MouseArea {
            id: trayMouse
            width: parent.width
            y: trayIcon.y + trayIcon.iconTop - 4
            height: Math.max(0, dock.barBottom - y)
            acceptedButtons: Qt.LeftButton | Qt.MiddleButton | Qt.RightButton
            property real wheelDelta: 0
            onPressed: event => {
                if (event.button === Qt.RightButton)
                    dock.openTrayMenu(traySlot);
            }
            onClicked: event => {
                const p = dock.globalPoint(traySlot.restCenter, dock.barTop);
                if (event.button === Qt.LeftButton) {
                    dock.dismissPreview();
                    if (traySlot.itemIsMenu)
                        dock.openTrayMenu(traySlot);
                    else
                        trayModel.activate(traySlot.key, p.x, p.y);
                } else if (event.button === Qt.MiddleButton) {
                    trayModel.secondaryActivate(traySlot.key, p.x, p.y);
                }
            }
            onWheel: event => {
                wheelDelta += event.angleDelta.y || event.angleDelta.x;
                if (Math.abs(wheelDelta) >= 120) {
                    trayModel.scroll(traySlot.key, wheelDelta > 0 ? 120 : -120, event.angleDelta.y === 0);
                    wheelDelta = 0;
                }
            }
        }
    }

    // A non-app dock item (folder stack or Trash).
    component SlotIcon: Item {
        id: slotItem

        property var slot: null
        property var iconSource
        property string iconKey // name of a matching custom icon file, e.g. "trash"
        property string label
        property bool hovered: false
        property bool isDropTarget: false
        signal activated()
        signal menuRequested()

        readonly property real centerX: x + width / 2
        readonly property real restCenter: slot ? slot.restX + dock.s / 2 : centerX
        readonly property real iconTop: slotIcon.y + slotIcon.iconTop

        // Like TraySlot: a newly added stack must not slide in from the left edge.
        property real heldX: 0
        property bool settled: false
        x: slot ? slot.x : heldX
        width: slot ? slot.w : 0
        height: dock.height
        Behavior on x { enabled: dock.animateLayout && slotItem.settled; NumberAnimation { duration: 220; easing.type: Easing.OutCubic } }
        onSlotChanged: {
            if (!slot)
                return;
            heldX = slot.x;
            if (!settled)
                Qt.callLater(() => { slotItem.settled = true; });
        }
        Component.onCompleted: {
            if (slot) {
                heldX = slot.x;
                Qt.callLater(() => { slotItem.settled = true; });
            }
        }

        DockIcon {
            id: slotIcon
            anchors.horizontalCenter: parent.horizontalCenter
            y: dock.barBottom - dock.padBottom - height
            size: slotItem.width
            renderSize: dock.renderSize
            source: slotItem.iconSource
            appKey: slotItem.iconKey
            appName: slotItem.label
            pressed: slotMouse.pressed && slotMouse.containsMouse
            highlighted: slotItem.isDropTarget
        }

        MouseArea {
            id: slotMouse
            width: parent.width
            y: slotIcon.y + slotIcon.iconTop
            height: Math.max(0, dock.barBottom - y)
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onPressed: event => {
                if (event.button === Qt.RightButton)
                    slotItem.menuRequested();
            }
            onClicked: event => {
                if (event.button === Qt.LeftButton)
                    slotItem.activated();
            }
        }
    }
}
