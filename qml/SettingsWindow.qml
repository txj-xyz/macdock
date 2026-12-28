import QtQuick
import QtQuick.Controls as QQC2
import QtQuick.Dialogs
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import MacDock

// Dock preferences: a sidebar of categories, like macOS System Settings, so no
// single page has to scroll far.
QQC2.ApplicationWindow {
    id: settingsWindow

    property var dockController
    property var dockRef

    title: "Dock Settings"
    width: Kirigami.Units.gridUnit * 44
    height: Kirigami.Units.gridUnit * 30
    minimumWidth: Kirigami.Units.gridUnit * 34
    minimumHeight: Kirigami.Units.gridUnit * 20

    onVisibleChanged: if (visible) {
        DockSystem.refreshEffects();
        DockSystem.refreshIconThemes();
    }

    readonly property bool liquidControls: DockSettings.glassMaterial === 1 && DockSystem.liquidGlassInstalled
    // The Dock's own Liquid Glass lens (vendor/liquidglass optics) needs nothing installed.
    readonly property bool lensControls: DockSettings.glassMaterial === 1

    component SizeSlider: RowLayout {
        id: sliderRow
        property alias from: slider.from
        property alias to: slider.to
        property alias value: slider.value
        property string leftLabel: "Small"
        property string rightLabel: "Large"
        property string unit: " px"
        signal moved(real value)
        Layout.fillWidth: true
        QQC2.Label { text: sliderRow.leftLabel; opacity: 0.7 }
        QQC2.Slider {
            id: slider
            Layout.fillWidth: true
            Layout.minimumWidth: Kirigami.Units.gridUnit * 10
            onMoved: sliderRow.moved(value)
        }
        QQC2.Label { text: sliderRow.rightLabel; opacity: 0.7 }
        QQC2.Label {
            text: Math.round(slider.value) + sliderRow.unit
            Layout.minimumWidth: Kirigami.Units.gridUnit * 3
            horizontalAlignment: Text.AlignRight
            opacity: 0.7
        }
    }

    component HintLabel: QQC2.Label {
        wrapMode: Text.WordWrap
        Layout.maximumWidth: Kirigami.Units.gridUnit * 20
        opacity: 0.7
        font: Kirigami.Theme.smallFont
    }

    // One scrollable form per category.
    component SettingsPage: QQC2.ScrollView {
        id: page
        default property alias content: form.data
        readonly property real margin: Kirigami.Units.largeSpacing * 2
        contentWidth: availableWidth
        contentHeight: form.implicitHeight + margin * 2
        QQC2.ScrollBar.horizontal.policy: QQC2.ScrollBar.AlwaysOff

        Kirigami.FormLayout {
            id: form
            x: page.margin
            y: page.margin
            width: page.availableWidth - page.margin * 2
        }
    }

    FolderDialog {
        id: folderDialog
        title: "Add a Folder to the Dock"
        onAccepted: DockSettings.addStack(DockSystem.localPath(selectedFolder))
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0

        // ------------------------------------------------------------ sidebar
        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: Kirigami.Units.gridUnit * 11
            Kirigami.Theme.colorSet: Kirigami.Theme.View
            Kirigami.Theme.inherit: false
            color: Kirigami.Theme.backgroundColor

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: Kirigami.Units.smallSpacing
                spacing: Kirigami.Units.smallSpacing

                ListView {
                    id: sidebar
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    currentIndex: 0
                    keyNavigationEnabled: true
                    model: [
                        { name: "General", icon: "preferences-desktop" },
                        { name: "Appearance", icon: "preferences-desktop-theme" },
                        { name: "Visibility", icon: "view-visible" },
                        { name: "Behavior", icon: "preferences-system-windows" },
                        { name: "Items", icon: "view-list-icons" },
                        { name: "Keyboard", icon: "preferences-desktop-keyboard" },
                    ]
                    delegate: QQC2.ItemDelegate {
                        required property var modelData
                        required property int index
                        width: ListView.view.width
                        text: modelData.name
                        icon.name: modelData.icon
                        highlighted: ListView.isCurrentItem
                        onClicked: sidebar.currentIndex = index
                    }
                }

                QQC2.Button {
                    Layout.fillWidth: true
                    text: "Quit Dock"
                    icon.name: "application-exit"
                    onClicked: Qt.quit()
                }
                QQC2.Label {
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    text: "MacDock " + DockSystem.version
                    opacity: 0.5
                    font: Kirigami.Theme.smallFont
                }
            }
        }

        Kirigami.Separator { Layout.fillHeight: true }

        // ------------------------------------------------------------ pages
        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: sidebar.currentIndex

            // ======================================================== General
            SettingsPage {
                Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: "Dock" }

                SizeSlider {
                    Kirigami.FormData.label: "Size:"
                    from: 24
                    to: 128
                    value: DockSettings.iconSize
                    onMoved: v => DockSettings.iconSize = Math.round(v)
                }
                QQC2.Switch {
                    Kirigami.FormData.label: "Magnification:"
                    checked: DockSettings.magnification
                    onToggled: DockSettings.magnification = checked
                }
                SizeSlider {
                    enabled: DockSettings.magnification
                    from: Math.max(DockSettings.iconSize, 24)
                    to: 192
                    value: DockSettings.magnifiedSize
                    onMoved: v => DockSettings.magnifiedSize = Math.round(v)
                }
                SizeSlider {
                    Kirigami.FormData.label: "Corner roundness:"
                    leftLabel: "Square"
                    rightLabel: "Round"
                    unit: "%"
                    from: 0
                    to: 100
                    value: DockSettings.cornerRoundness
                    onMoved: v => DockSettings.cornerRoundness = Math.round(v)
                }
                QQC2.ComboBox {
                    Kirigami.FormData.label: "Screen:"
                    readonly property var names: settingsWindow.dockController ? settingsWindow.dockController.screenNames : []
                    model: ["Primary screen"].concat(names)
                    currentIndex: DockSettings.screenName === "" ? 0 : Math.max(0, names.indexOf(DockSettings.screenName) + 1)
                    onActivated: index => DockSettings.screenName = index === 0 ? "" : names[index - 1]
                }
                QQC2.SpinBox {
                    Kirigami.FormData.label: "Distance from screen edge:"
                    from: 0
                    to: 48
                    value: DockSettings.floatingGap
                    onValueModified: DockSettings.floatingGap = value
                    textFromValue: (v) => v + " px"
                    valueFromText: (t) => parseInt(t)
                }

                Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: "Startup" }

                QQC2.Switch {
                    Kirigami.FormData.label: "Launch Dock at login:"
                    checked: DockSystem.launchAtLogin
                    onToggled: DockSystem.launchAtLogin = checked
                }

                Item { Kirigami.FormData.isSection: true }

                QQC2.Button {
                    text: "Reset to Defaults"
                    icon.name: "edit-reset"
                    onClicked: DockSettings.resetToDefaults()
                }
            }

            // ======================================================== Appearance
            SettingsPage {
                Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: "Theme" }

                QQC2.ComboBox {
                    id: themeCombo
                    Kirigami.FormData.label: "Theme:"
                    // glassMaterial values, in menu order
                    readonly property var materials: [1, 0, 2, 3]
                    model: ["Liquid Glass", "MacDock Glass", "Dark (performance)", "Light (performance)"]
                    currentIndex: Math.max(0, materials.indexOf(DockSettings.glassMaterial))
                    onActivated: index => DockSettings.glassMaterial = materials[index]
                }
                HintLabel {
                    text: Theme.solid
                        ? "Flat, opaque panels with no blur, glass shader or shadows. Uses the least GPU."
                        : DockSettings.glassMaterial === 1
                        ? "Bends, frosts and lights the wallpaper behind the Dock like a slab of glass. When a window is behind the Dock it switches to frosted glass."
                        : "MacDock's own glass, drawn with a shader over KWin's Blur effect."
                }
                QQC2.ComboBox {
                    Kirigami.FormData.label: "Colors:"
                    visible: !Theme.solid
                    model: ["Follow system", "Light", "Dark"]
                    currentIndex: DockSettings.theme
                    onActivated: index => DockSettings.theme = index
                }
                QQC2.Switch {
                    Kirigami.FormData.label: "Translucent:"
                    visible: !Theme.solid
                    checked: DockSettings.blurBehind
                    onToggled: DockSettings.blurBehind = checked
                }

                Kirigami.InlineMessage {
                    Layout.fillWidth: true
                    Layout.maximumWidth: Kirigami.Units.gridUnit * 22
                    visible: DockSettings.glassMaterial === 1 && !DockSystem.liquidGlassInstalled
                    type: Kirigami.MessageType.Information
                    text: "Optional: the KWin “Glass” effect (kwin-effects-glass) also bends windows behind the Dock, and its menus and previews. It isn’t installed."
                    actions: [
                        Kirigami.Action {
                            text: "Install…"
                            icon.name: "install"
                            visible: DockSystem.aurHelperAvailable
                            onTriggered: DockSystem.installLiquidGlass()
                        },
                        Kirigami.Action {
                            text: "Check Again"
                            icon.name: "view-refresh"
                            onTriggered: {
                                DockSystem.refreshEffects();
                                DockSettings.glassMaterial = 0;
                                DockSettings.glassMaterial = 1; // re-apply
                            }
                        },
                        Kirigami.Action {
                            text: "Website"
                            icon.name: "internet-services"
                            onTriggered: DockSystem.openLiquidGlassHomepage()
                        }
                    ]
                }
                Kirigami.InlineMessage {
                    Layout.fillWidth: true
                    Layout.maximumWidth: Kirigami.Units.gridUnit * 22
                    visible: Theme.liquid && DockSystem.translucencyLoaded
                    type: Kirigami.MessageType.Warning
                    text: "KWin’s Translucency effect weakens Liquid Glass."
                    actions: [
                        Kirigami.Action {
                            text: "Disable Translucency"
                            onTriggered: DockSystem.setEffectEnabled("translucency", false)
                        }
                    ]
                }
                Kirigami.InlineMessage {
                    Layout.fillWidth: true
                    Layout.maximumWidth: Kirigami.Units.gridUnit * 22
                    visible: !Theme.solid && DockSettings.blurBehind && !Theme.liquid && !DockSystem.blurEffectLoaded
                             && !settingsWindow.liquidControls
                    type: Kirigami.MessageType.Information
                    text: "KWin's Blur effect is turned off, so the glass is drawn opaque. Enabling it affects every window that requests blur."
                    actions: [
                        Kirigami.Action {
                            text: "Enable Blur Effect"
                            icon.name: "blurfx"
                            onTriggered: DockSystem.setBlurEffectEnabled(true)
                        }
                    ]
                }

                Kirigami.Separator {
                    Kirigami.FormData.isSection: true
                    Kirigami.FormData.label: "Liquid Glass"
                    visible: settingsWindow.lensControls
                }
                SizeSlider {
                    Kirigami.FormData.label: "Refraction:"
                    visible: settingsWindow.lensControls
                    leftLabel: "Subtle"
                    rightLabel: "Strong"
                    unit: ""
                    from: 0
                    to: 20
                    value: DockSettings.liquidRefraction
                    onMoved: v => DockSettings.liquidRefraction = Math.round(v)
                }
                SizeSlider {
                    Kirigami.FormData.label: "Bevel width:"
                    visible: settingsWindow.lensControls
                    leftLabel: "Thin"
                    rightLabel: "Wide"
                    unit: ""
                    from: 0
                    to: 20
                    value: DockSettings.liquidEdgeSize
                    onMoved: v => DockSettings.liquidEdgeSize = Math.round(v)
                }
                SizeSlider {
                    Kirigami.FormData.label: "Color fringing:"
                    visible: settingsWindow.lensControls
                    leftLabel: "None"
                    rightLabel: "Prism"
                    unit: ""
                    from: 0
                    to: 20
                    value: DockSettings.liquidFringing
                    onMoved: v => DockSettings.liquidFringing = Math.round(v)
                }
                SizeSlider {
                    Kirigami.FormData.label: "Frost:"
                    visible: settingsWindow.lensControls
                    leftLabel: "Clear"
                    rightLabel: "Frosted"
                    unit: ""
                    from: 1
                    to: 15
                    value: DockSettings.liquidBlur
                    onMoved: v => DockSettings.liquidBlur = Math.round(v)
                }
                QQC2.CheckBox {
                    visible: settingsWindow.liquidControls
                    text: "Edge lighting on menus and previews"
                    checked: DockSettings.liquidEdgeLighting
                    onToggled: DockSettings.liquidEdgeLighting = checked
                }

                Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: "Icons" }

                QQC2.Switch {
                    Kirigami.FormData.label: "macOS-style icons:"
                    checked: DockSettings.macIcons
                    onToggled: DockSettings.macIcons = checked
                }
                QQC2.ComboBox {
                    Kirigami.FormData.label: "Icon set:"
                    visible: DockSettings.macIcons && DockSystem.macIconThemes.length > 1
                    model: ["Automatic (" + DockSystem.macIconThemes[0] + ")"].concat(DockSystem.macIconThemes)
                    currentIndex: Math.max(0, DockSystem.macIconThemes.indexOf(DockSettings.macIconTheme) + 1)
                    onActivated: index => DockSettings.macIconTheme = index === 0 ? "" : DockSystem.macIconThemes[index - 1]
                }
                HintLabel {
                    visible: DockSettings.macIcons && DockSystem.macIconThemes.length > 0
                    text: "Only the Dock’s icons change. Apps the set has no icon for keep your usual one."
                }
                Kirigami.InlineMessage {
                    Layout.fillWidth: true
                    Layout.maximumWidth: Kirigami.Units.gridUnit * 22
                    visible: DockSettings.macIcons && DockSystem.macIconThemes.length === 0
                    type: Kirigami.MessageType.Information
                    text: "macOS-style icons need a macOS-like icon theme, such as MacTahoe (macOS 26 style) or WhiteSur. None is installed yet."
                    actions: [
                        Kirigami.Action {
                            text: "Install MacTahoe…"
                            icon.name: "install"
                            visible: DockSystem.aurHelperAvailable
                            onTriggered: DockSystem.installMacIcons()
                        },
                        Kirigami.Action {
                            text: "Check Again"
                            icon.name: "view-refresh"
                            onTriggered: DockSystem.refreshIconThemes()
                        },
                        Kirigami.Action {
                            text: "Website"
                            icon.name: "internet-services"
                            onTriggered: DockSystem.openMacIconsHomepage()
                        }
                    ]
                }

                QQC2.Switch {
                    Kirigami.FormData.label: "Use my own icons:"
                    checked: DockSettings.customIcons
                    onToggled: DockSettings.customIcons = checked
                }
                HintLabel {
                    visible: DockSettings.customIcons
                    text: "Put .icns, .png or .svg files (such as genuine macOS icons copied from a Mac) in the icons folder. "
                        + "Name each one after the app (Firefox.icns, org.kde.dolphin.png), or right-click an app in the Dock and choose Options → Change Icon…. "
                        + "Trash uses trash and trash-full. These win over the icon set above."
                }
                RowLayout {
                    visible: DockSettings.customIcons
                    QQC2.Button {
                        text: "Open Icons Folder"
                        icon.name: "folder-open"
                        onClicked: DockSystem.openCustomIconsFolder()
                    }
                    QQC2.Label {
                        opacity: 0.7
                        text: DockSystem.customIconCount === 1 ? "1 icon" : DockSystem.customIconCount + " icons"
                    }
                }
            }

            // ======================================================== Visibility
            SettingsPage {
                Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: "Hiding" }

                QQC2.Switch {
                    Kirigami.FormData.label: "Automatically hide and show the Dock:"
                    checked: DockSettings.autoHide
                    onToggled: DockSettings.autoHide = checked
                }
                QQC2.Switch {
                    Kirigami.FormData.label: "Hide when a window overlaps the Dock:"
                    enabled: !DockSettings.autoHide
                    checked: DockSettings.dodgeWindows
                    onToggled: DockSettings.dodgeWindows = checked
                    QQC2.ToolTip.visible: hovered && DockSettings.autoHide
                    QQC2.ToolTip.text: "Not needed while the Dock always hides automatically."
                }
                QQC2.CheckBox {
                    text: "Only dodge the active window"
                    enabled: !DockSettings.autoHide && DockSettings.dodgeWindows
                    checked: DockSettings.dodgeActiveOnly
                    onToggled: DockSettings.dodgeActiveOnly = checked
                }

                Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: "Timing" }

                QQC2.SpinBox {
                    Kirigami.FormData.label: "Reveal delay:"
                    enabled: DockSettings.autoHide || DockSettings.dodgeWindows
                    from: 0
                    to: 2000
                    stepSize: 50
                    value: DockSettings.showDelay
                    onValueModified: DockSettings.showDelay = value
                    textFromValue: (v) => v + " ms"
                    valueFromText: (t) => parseInt(t)
                }
                QQC2.SpinBox {
                    Kirigami.FormData.label: "Hide delay:"
                    enabled: DockSettings.autoHide || DockSettings.dodgeWindows
                    from: 0
                    to: 3000
                    stepSize: 50
                    value: DockSettings.hideDelay
                    onValueModified: DockSettings.hideDelay = value
                    textFromValue: (v) => v + " ms"
                    valueFromText: (t) => parseInt(t)
                }
            }

            // ======================================================== Behavior
            SettingsPage {
                Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: "Windows" }

                QQC2.ComboBox {
                    Kirigami.FormData.label: "Minimize windows using:"
                    model: ["Genie effect", "Scale effect"]
                    currentIndex: DockSystem.genieEnabled ? 0 : 1
                    onActivated: index => DockSystem.genieEnabled = (index === 0)
                }
                QQC2.Switch {
                    Kirigami.FormData.label: "Show window previews on hover:"
                    checked: DockSettings.windowPreviews
                    onToggled: DockSettings.windowPreviews = checked
                }
                QQC2.CheckBox {
                    text: "Highlight the window under the pointer"
                    enabled: DockSettings.windowPreviews
                    checked: DockSettings.highlightWindows
                    onToggled: DockSettings.highlightWindows = checked
                }
                QQC2.Switch {
                    Kirigami.FormData.label: "Click the active app to minimize it:"
                    checked: DockSettings.clickToMinimize
                    onToggled: DockSettings.clickToMinimize = checked
                }
                QQC2.Switch {
                    Kirigami.FormData.label: "Scroll on an icon to cycle windows:"
                    checked: DockSettings.scrollToCycle
                    onToggled: DockSettings.scrollToCycle = checked
                }
                QQC2.Switch {
                    Kirigami.FormData.label: "Only show apps on the current desktop:"
                    checked: DockSettings.currentDesktopOnly
                    onToggled: DockSettings.currentDesktopOnly = checked
                }

                Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: "Indicators & Animation" }

                QQC2.Switch {
                    Kirigami.FormData.label: "Show indicators for open apps:"
                    checked: DockSettings.showIndicators
                    onToggled: DockSettings.showIndicators = checked
                }
                QQC2.Switch {
                    Kirigami.FormData.label: "Show notification badges:"
                    checked: DockSettings.showBadges
                    onToggled: DockSettings.showBadges = checked
                }
                QQC2.Switch {
                    Kirigami.FormData.label: "Animate opening apps:"
                    checked: DockSettings.bounceOnLaunch
                    onToggled: DockSettings.bounceOnLaunch = checked
                }
                QQC2.Switch {
                    Kirigami.FormData.label: "Bounce apps that need attention:"
                    checked: DockSettings.bounceOnAttention
                    onToggled: DockSettings.bounceOnAttention = checked
                }
            }

            // ======================================================== Items
            SettingsPage {
                Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: "Shown in the Dock" }

                QQC2.Switch {
                    Kirigami.FormData.label: "Show background apps:"
                    checked: DockSettings.showTray
                    onToggled: DockSettings.showTray = checked
                    QQC2.ToolTip.visible: hovered
                    QQC2.ToolTip.text: "Apps running in the background (system tray icons), shown next to the Trash."
                }
                QQC2.Switch {
                    Kirigami.FormData.label: "Show Trash:"
                    checked: DockSettings.showTrash
                    onToggled: DockSettings.showTrash = checked
                }
                ColumnLayout {
                    Kirigami.FormData.label: "Folder stacks:"
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.smallSpacing

                    Repeater {
                        model: DockSettings.stacks
                        delegate: RowLayout {
                            required property string modelData
                            Layout.fillWidth: true
                            Kirigami.Icon {
                                source: DockSystem.iconForUrl(DockSystem.fileUrl(modelData))
                                Layout.preferredWidth: Kirigami.Units.iconSizes.small
                                Layout.preferredHeight: Kirigami.Units.iconSizes.small
                            }
                            QQC2.Label {
                                text: modelData
                                elide: Text.ElideMiddle
                                Layout.fillWidth: true
                                Layout.maximumWidth: Kirigami.Units.gridUnit * 16
                            }
                            QQC2.ToolButton {
                                icon.name: "list-remove"
                                display: QQC2.AbstractButton.IconOnly
                                text: "Remove"
                                QQC2.ToolTip.text: text
                                QQC2.ToolTip.visible: hovered
                                onClicked: DockSettings.removeStack(modelData)
                            }
                        }
                    }
                    QQC2.Button {
                        text: "Add Folder…"
                        icon.name: "folder-new"
                        onClicked: folderDialog.open()
                    }
                }
                HintLabel {
                    Kirigami.FormData.label: "Pinned apps:"
                    text: "Drag apps from the launcher onto the Dock to pin them; drag an icon off the Dock to remove it."
                }

                Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: "Hidden Items" }

                ColumnLayout {
                    Kirigami.FormData.label: "Apps:"
                    Layout.fillWidth: true
                    spacing: 0
                    Repeater {
                        model: settingsWindow.dockRef ? settingsWindow.dockRef.knownApps : []
                        delegate: QQC2.CheckBox {
                            required property var modelData
                            text: modelData.name
                            icon.source: ""
                            checked: DockSettings.hiddenApps.indexOf(modelData.key) < 0
                            onToggled: DockSettings.setAppHidden(modelData.key, !checked)
                            leftPadding: indicator.width + Kirigami.Units.iconSizes.small + Kirigami.Units.largeSpacing
                            Kirigami.Icon {
                                source: modelData.icon
                                width: Kirigami.Units.iconSizes.small
                                height: width
                                x: parent.indicator.width + Kirigami.Units.smallSpacing * 2
                                anchors.verticalCenter: parent.verticalCenter
                            }
                        }
                    }
                }
                ColumnLayout {
                    Kirigami.FormData.label: "Background apps:"
                    Layout.fillWidth: true
                    spacing: 0
                    enabled: DockSettings.showTray
                    Repeater {
                        model: settingsWindow.dockRef ? settingsWindow.dockRef.knownTrayItems : []
                        delegate: QQC2.CheckBox {
                            required property var modelData
                            text: modelData.title + (modelData.passive ? "  (idle)" : "")
                            checked: DockSettings.hiddenTrayItems.indexOf(modelData.itemId) < 0
                            onToggled: DockSettings.setTrayItemHidden(modelData.itemId, !checked)
                            leftPadding: indicator.width + Kirigami.Units.iconSizes.small + Kirigami.Units.largeSpacing
                            Kirigami.Icon {
                                source: modelData.icon
                                width: Kirigami.Units.iconSizes.small
                                height: width
                                x: parent.indicator.width + Kirigami.Units.smallSpacing * 2
                                anchors.verticalCenter: parent.verticalCenter
                            }
                        }
                    }
                }
                HintLabel {
                    text: "Unchecked items are hidden from the Dock. You can also right-click an item and choose “Hide from Dock”."
                }
            }

            // ======================================================== Keyboard
            SettingsPage {
                Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: "Meta Key" }

                QQC2.Switch {
                    Kirigami.FormData.label: "Meta (Windows) key shows the Dock:"
                    checked: DockSettings.metaRevealsDock
                    onToggled: DockSettings.metaRevealsDock = checked
                    QQC2.ToolTip.visible: hovered
                    QQC2.ToolTip.text: "Tapping Meta opens the launcher and shows a hidden Dock with it; tap again to hide both."
                }
                RowLayout {
                    Kirigami.FormData.label: "Meta key launcher:"
                    QQC2.TextField {
                        Layout.preferredWidth: Kirigami.Units.gridUnit * 13
                        placeholderText: "Plasma launcher (default)"
                        text: DockSettings.metaLauncherCommand
                        onEditingFinished: DockSettings.metaLauncherCommand = text.trim()
                    }
                    QQC2.Button {
                        readonly property string detected: DockSystem.findExecutable("vicinae") !== "" ? "vicinae toggle" : ""
                        visible: detected !== "" && DockSettings.metaLauncherCommand !== detected
                        text: "Use Vicinae"
                        onClicked: DockSettings.metaLauncherCommand = detected
                    }
                    QQC2.ToolButton {
                        visible: DockSettings.metaLauncherCommand !== ""
                        icon.name: "edit-clear"
                        display: QQC2.AbstractButton.IconOnly
                        text: "Use Plasma launcher"
                        QQC2.ToolTip.text: text
                        QQC2.ToolTip.visible: hovered
                        onClicked: DockSettings.metaLauncherCommand = ""
                    }
                }
                HintLabel {
                    text: "A command run when you tap Meta, e.g. “vicinae toggle”. Leave empty to keep Plasma's launcher."
                }

                Kirigami.Separator { Kirigami.FormData.isSection: true; Kirigami.FormData.label: "Shortcuts" }

                RowLayout {
                    Kirigami.FormData.label: "Dedicated shortcut:"
                    QQC2.Label {
                        text: "“Show/Hide Dock”"
                        opacity: 0.7
                    }
                    QQC2.Button {
                        text: "Assign…"
                        icon.name: "configure-shortcuts"
                        onClicked: DockSystem.openSettingsModule("kcm_keys")
                    }
                }
            }
        }
    }
}
