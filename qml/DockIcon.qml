import QtQuick
import QtQuick.Effects
import org.kde.kirigami as Kirigami
import MacDock

// An icon in the dock. It is rasterized once at `renderSize` (the fully
// magnified size) into a mipmapped layer and then only *scaled*, so
// magnification stays crisp and never re-renders SVGs per frame.
Item {
    id: root

    property var source
    // Used to match the user's own icon files (see DockSystem.themedIcon).
    property string appKey
    property string appName
    property real size: 48
    property real renderSize: 96
    property bool pressed: false
    property bool highlighted: false
    property real lift: 0

    property bool badgeVisible: false
    property var badgeCount: 0
    property bool progressVisible: false
    property real progress: 0
    property bool urgent: false

    width: size
    height: size

    Item {
        id: iconLayer
        width: root.renderSize
        height: root.renderSize
        x: (root.width - width) / 2
        y: root.height - height - root.lift
        transformOrigin: Item.Bottom
        scale: root.renderSize > 0 ? root.size / root.renderSize : 1

        layer.enabled: true
        layer.mipmap: true
        layer.smooth: true

        Kirigami.Icon {
            id: icon
            anchors.fill: parent
            // The user's own icon files, else the dock's own icon theme (macOS-style icons).
            source: DockSystem.themedIcon(root.source, root.appKey, root.appName)
            roundToIconSize: false
            smooth: true
            animated: false

            // Kirigami keeps the rendered pixmap: drop it so the new theme is drawn.
            Connections {
                target: DockSystem
                function onIconThemeChanged() {
                    icon.source = "";
                    icon.source = Qt.binding(() => DockSystem.themedIcon(root.source, root.appKey, root.appName));
                }
            }
        }

        // macOS darkens an icon while it is held down, and lights it up as a drop target.
        Loader {
            anchors.fill: parent
            active: root.pressed || root.highlighted
            sourceComponent: MultiEffect {
                source: icon
                brightness: root.pressed ? -0.38 : 0.22
            }
        }
    }

    // Visual bounds of the (lifted) icon, for badges/progress.
    readonly property real iconTop: root.height - root.size - root.lift

    // Notification badge (Unity LauncherEntry count, or urgency).
    Rectangle {
        id: badge
        readonly property string label: {
            const n = Number(root.badgeCount);
            if (!root.badgeVisible || !(n > 0))
                return "";
            return n > 999 ? "999+" : String(n);
        }
        visible: label !== "" || root.urgent
        height: Math.max(14, Math.round(root.size * 0.36))
        width: label.length > 1 ? Math.max(height, badgeText.implicitWidth + height * 0.6) : height
        radius: height / 2
        color: Theme.badge
        border.width: 0
        x: root.width - width * 0.78
        y: root.iconTop - height * 0.22

        layer.enabled: visible
        layer.effect: MultiEffect {
            shadowEnabled: true
            shadowColor: Qt.rgba(0, 0, 0, 0.35)
            shadowBlur: 0.35
            shadowVerticalOffset: 1
        }

        Text {
            id: badgeText
            anchors.centerIn: parent
            text: badge.label
            color: "white"
            font.family: Theme.fontFamily
            font.pixelSize: Math.round(badge.height * 0.62)
            font.weight: Font.DemiBold
        }
    }

    // Progress bar (e.g. downloads) laid over the bottom of the icon.
    Rectangle {
        visible: root.progressVisible
        width: Math.round(root.size * 0.78)
        height: Math.max(4, Math.round(root.size * 0.11))
        radius: height / 2
        x: (root.width - width) / 2
        y: root.iconTop + root.size * 0.80
        color: Qt.rgba(0.15, 0.15, 0.15, 0.80)
        border.color: Qt.rgba(1, 1, 1, 0.55)
        border.width: 1

        Rectangle {
            x: 1
            y: 1
            height: parent.height - 2
            width: Math.max(height, (parent.width - 2) * Math.max(0, Math.min(1, root.progress)))
            radius: height / 2
            color: Theme.accent
        }
    }
}
