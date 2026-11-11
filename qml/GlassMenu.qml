import QtQuick
import QtQuick.Window
import org.kde.kirigami as Kirigami
import MacDock

// A macOS-style glass context menu shown in its own xdg_popup (with a grab),
// so the compositor dismisses it when clicking anywhere else.
//
// Entries: { text, icon, checked, enabled, action, submenu: [...] }
//          { separator: true }
//          { header: "Title" }
Window {
    id: menu

    flags: Qt.Popup | Qt.FramelessWindowHint | Qt.NoDropShadowWindowHint
    color: "transparent"

    property var items: []
    property var parentMenu: null
    property var childMenu: null
    property int highlighted: -1
    signal aboutToHide()

    readonly property real m: Theme.shadowMargin
    readonly property real rowH: 24
    readonly property real sepH: 11
    readonly property real headerH: 22
    readonly property real vPad: 5
    readonly property real hInset: 5
    readonly property bool anyCheckable: items.some(e => e && e.checked !== undefined)
    readonly property bool anyIcon: items.some(e => e && e.icon)
    readonly property real textLeft: hInset + 9 + (anyCheckable ? 16 : 0) + (anyIcon ? 22 : 0)

    property real maxPanelHeight: 800

    readonly property real contentHeight: {
        let h = vPad * 2;
        for (const e of items)
            h += e.separator ? sepH : (e.header !== undefined ? headerH : rowH);
        return h;
    }
    readonly property real panelWidth: {
        let w = 160;
        for (const e of items) {
            if (e.separator)
                continue;
            const t = e.header !== undefined ? e.header : (e.text ?? "");
            w = Math.max(w, textLeft + fm.advanceWidth(t) + 18 + (e.submenu ? 18 : 0));
        }
        return Math.ceil(Math.min(w, 460));
    }
    readonly property real panelHeight: Math.min(contentHeight, maxPanelHeight)

    width: panelWidth + 2 * m
    height: panelHeight + 2 * m

    FontMetrics {
        id: fm
        font.family: Theme.fontFamily
        font.pixelSize: Theme.fontSize
    }

    // Show the menu with its bottom-centre at (anchorX, anchorY) of `parentWin`,
    // clamped to the parent's width.
    function popupAbove(entries, parentWin, anchorX, anchorY, availableHeight) {
        items = entries;
        maxPanelHeight = Math.max(120, availableHeight);
        transientParent = parentWin;
        const px = Math.max(8, Math.min(parentWin.width - panelWidth - 8, anchorX - panelWidth / 2));
        x = parentWin.x + px - m;
        y = parentWin.y + anchorY - panelHeight - m;
        open();
    }

    // Show as a cascading submenu next to a row of `parentWin` (another GlassMenu).
    function popupBeside(entries, parentWin, rowX, rowY) {
        items = entries;
        maxPanelHeight = 900;
        transientParent = parentWin;
        x = parentWin.x + rowX - m;
        y = parentWin.y + rowY - vPad - m;
        open();
    }

    function open() {
        highlighted = -1;
        content.opacity = 0;
        show();
        requestActivate();
        content.forceActiveFocus();
        fadeIn.restart();
        Qt.callLater(updateBlur);
    }

    function updateBlur() {
        DockSystem.setWindowBlur(menu, Theme.frosted, [{ x: m, y: m, width: panelWidth, height: panelHeight, radius: Theme.menuRadius }]);
    }

    function rootMenu() {
        let r = menu;
        while (r.parentMenu)
            r = r.parentMenu;
        return r;
    }

    function closeChild() {
        const child = childMenu;
        childMenu = null;
        if (child)
            child.close(); // the child destroys itself once hidden
    }

    function dismissAll() {
        rootMenu().close();
    }

    function trigger(i) {
        const e = items[i];
        if (!e || e.separator || e.header !== undefined || e.enabled === false)
            return;
        if (e.submenu) {
            openSubmenu(i);
            return;
        }
        const action = e.action;
        dismissAll();
        if (action)
            Qt.callLater(action);
    }

    function rowY(i) {
        let y = vPad;
        for (let k = 0; k < i; ++k) {
            const e = items[k];
            y += e.separator ? sepH : (e.header !== undefined ? headerH : rowH);
        }
        return y - flick.contentY;
    }

    function openSubmenu(i) {
        const e = items[i];
        if (!e || !e.submenu)
            return;
        if (childMenu && childMenu.sourceRow === i)
            return;
        closeChild();
        const comp = Qt.createComponent("GlassMenu.qml");
        const child = comp.createObject(null, { parentMenu: menu, sourceRow: i });
        childMenu = child;
        child.popupBeside(e.submenu, menu, m + panelWidth - 4, m + rowY(i));
    }

    property int sourceRow: -1

    onVisibleChanged: {
        if (!visible) {
            closeChild();
            aboutToHide();
            if (parentMenu) {
                if (parentMenu.childMenu === menu)
                    parentMenu.childMenu = null;
                Qt.callLater(() => menu.destroy());
            }
        }
    }

    Timer {
        id: submenuTimer
        interval: 160
        property int row: -1
        onTriggered: {
            const e = menu.items[row];
            if (e && e.submenu && e.enabled !== false)
                menu.openSubmenu(row);
            else
                menu.closeChild();
        }
    }

    function moveHighlight(step) {
        const n = items.length;
        let i = highlighted;
        for (let k = 0; k < n; ++k) {
            i = (i + step + n) % n;
            const e = items[i];
            if (e && !e.separator && e.header === undefined && e.enabled !== false) {
                highlighted = i;
                return;
            }
        }
    }

    Item {
        id: content
        anchors.fill: parent
        focus: true

        NumberAnimation on opacity { id: fadeIn; from: 0; to: 1; duration: 110; running: false }

        Keys.onPressed: event => {
            switch (event.key) {
            case Qt.Key_Escape:
                if (menu.parentMenu) menu.close(); else menu.dismissAll();
                break;
            case Qt.Key_Down: menu.moveHighlight(1); break;
            case Qt.Key_Up: menu.moveHighlight(-1); break;
            case Qt.Key_Right: menu.openSubmenu(menu.highlighted); break;
            case Qt.Key_Left: if (menu.parentMenu) menu.close(); break;
            case Qt.Key_Return:
            case Qt.Key_Enter:
            case Qt.Key_Space:
                menu.trigger(menu.highlighted);
                break;
            default:
                return;
            }
            event.accepted = true;
        }

        GlassPanel {
            id: panel
            x: menu.m
            y: menu.m
            width: menu.panelWidth
            height: menu.panelHeight
            radius: Theme.menuRadius
            tint: Theme.popoverTint
            rimColor: Theme.popoverRim
            borderColor: Theme.popoverBorder
            shadowColor: Theme.popoverShadow
            shadowMargin: menu.m
            rimWidth: 1.1

            Flickable {
                id: flick
                anchors.fill: parent
                contentHeight: menu.contentHeight
                interactive: contentHeight > height
                clip: interactive
                boundsBehavior: Flickable.StopAtBounds

                Column {
                    y: menu.vPad
                    width: flick.width

                    Repeater {
                        model: menu.items

                        delegate: Item {
                            id: row
                            required property var modelData
                            required property int index
                            readonly property bool isSeparator: modelData.separator === true
                            readonly property bool isHeader: modelData.header !== undefined
                            readonly property bool enabled_: modelData.enabled !== false && !isSeparator && !isHeader
                            readonly property bool isHighlighted: menu.highlighted === index && enabled_

                            width: parent.width
                            height: isSeparator ? menu.sepH : (isHeader ? menu.headerH : menu.rowH)

                            Rectangle {
                                visible: row.isSeparator
                                x: menu.hInset + 6
                                width: parent.width - 2 * (menu.hInset + 6)
                                y: Math.round(parent.height / 2)
                                height: 1
                                color: Theme.separator
                            }

                            Rectangle {
                                visible: row.isHighlighted
                                x: menu.hInset
                                width: parent.width - 2 * menu.hInset
                                height: parent.height
                                radius: 7
                                color: Theme.accent
                            }

                            Text {
                                visible: !row.isSeparator && !row.isHeader && row.modelData.checked === true
                                x: menu.hInset + 8
                                anchors.verticalCenter: parent.verticalCenter
                                text: "✓"
                                font.family: Theme.fontFamily
                                font.pixelSize: Theme.fontSize
                                font.weight: Font.DemiBold
                                color: row.isHighlighted ? Theme.accentText : Theme.text
                            }

                            Kirigami.Icon {
                                visible: !row.isSeparator && !!row.modelData.icon
                                source: row.modelData.icon ?? ""
                                width: 16
                                height: 16
                                x: menu.hInset + 9 + (menu.anyCheckable ? 16 : 0)
                                anchors.verticalCenter: parent.verticalCenter
                                opacity: row.enabled_ ? 1 : 0.4
                                isMask: false
                            }

                            Text {
                                visible: !row.isSeparator
                                x: row.isHeader ? menu.hInset + 9 : menu.textLeft
                                width: parent.width - x - 14 - (row.modelData.submenu ? 16 : 0)
                                anchors.verticalCenter: parent.verticalCenter
                                text: row.isHeader ? row.modelData.header : (row.modelData.text ?? "")
                                elide: Text.ElideRight
                                font.family: Theme.fontFamily
                                font.pixelSize: row.isHeader ? Theme.fontSize - 2 : Theme.fontSize
                                font.weight: row.isHeader ? Font.DemiBold : Font.Normal
                                color: row.isHighlighted ? Theme.accentText
                                     : (row.isHeader ? Theme.secondaryText
                                     : (row.enabled_ ? Theme.text : Theme.disabledText))
                            }

                            Text {
                                visible: !!row.modelData.submenu
                                anchors.right: parent.right
                                anchors.rightMargin: menu.hInset + 8
                                anchors.verticalCenter: parent.verticalCenter
                                text: "›"
                                font.pixelSize: Theme.fontSize + 4
                                color: row.isHighlighted ? Theme.accentText : Theme.secondaryText
                            }

                            MouseArea {
                                anchors.fill: parent
                                hoverEnabled: true
                                enabled: !row.isSeparator && !row.isHeader
                                onEntered: {
                                    menu.highlighted = row.enabled_ ? row.index : -1;
                                    submenuTimer.row = row.index;
                                    submenuTimer.restart();
                                }
                                onExited: if (menu.highlighted === row.index && !row.modelData.submenu) menu.highlighted = -1
                                onClicked: menu.trigger(row.index)
                            }
                        }
                    }
                }
            }
        }
    }
}
