pragma Singleton

import QtQuick
import MacDock

// Colours and metrics modelled on macOS 26/27 "Liquid Glass".
// Every translucent surface also gets KWin blur + saturation behind it; when the
// KWin Blur effect is unavailable the tints become more opaque so text stays legible.
QtObject {
    id: theme

    // Performance themes (glassMaterial 2 = Dark, 3 = Light): flat opaque
    // panels with no glass shader, no KWin blur and no Liquid Glass effect.
    readonly property bool solid: DockSettings.glassMaterial >= 2
    readonly property bool dark: solid ? DockSettings.glassMaterial === 2
                                       : DockSettings.theme === 2
                                         || (DockSettings.theme === 0 && Qt.styleHints.colorScheme === Qt.ColorScheme.Dark)
    // Liquid Glass: KWin's "Glass" effect refracts and blurs what is behind the
    // surface, so our own paint stays a whisper-thin tint plus the specular rim.
    readonly property bool liquid: DockSettings.glassMaterial === 1 && DockSystem.liquidGlassLoaded
    readonly property bool frosted: !solid && DockSettings.blurBehind && (DockSystem.blurEffectLoaded || liquid)

    readonly property SystemPalette palette: SystemPalette { colorGroup: SystemPalette.Active }

    // --- dock glass
    readonly property color glassTint: solid
        ? (dark ? "#1e1e21" : "#f2f2f4")
        : liquid && frosted
        ? (dark ? Qt.rgba(0.06, 0.06, 0.08, 0.16) : Qt.rgba(1.0, 1.0, 1.0, 0.10))
        : dark
        ? (frosted ? Qt.rgba(0.11, 0.11, 0.13, 0.38) : Qt.rgba(0.12, 0.12, 0.14, 0.95))
        : (frosted ? Qt.rgba(1.0, 1.0, 1.0, 0.30) : Qt.rgba(0.95, 0.95, 0.96, 0.95))
    readonly property color glassRim: dark ? Qt.rgba(1, 1, 1, 0.38) : Qt.rgba(1, 1, 1, 0.92)
    readonly property color glassBorder: solid ? (dark ? Qt.rgba(1, 1, 1, 0.12) : Qt.rgba(0, 0, 0, 0.12))
                                               : dark ? Qt.rgba(0, 0, 0, 0.55) : Qt.rgba(0, 0, 0, 0.09)
    readonly property color glassShadow: Qt.rgba(0, 0, 0, dark ? 0.40 : 0.16)
    // Liquid Glass lens (LiquidGlassLens.qml): the refracted wallpaper only needs
    // a whisper of tint, like liquidglass.dev's --lg-tint.
    readonly property color lensTint: dark ? Qt.rgba(0.05, 0.05, 0.07, 0.24) : Qt.rgba(1, 1, 1, 0.16)
    readonly property color lensBorder: dark ? Qt.rgba(0, 0, 0, 0.30) : Qt.rgba(0, 0, 0, 0.08)

    // --- menus, popovers and labels (a little denser than the dock)
    readonly property color popoverTint: solid
        ? (dark ? "#242427" : "#f8f8fa")
        : liquid && frosted
        ? (dark ? Qt.rgba(0.07, 0.07, 0.08, 0.42) : Qt.rgba(0.98, 0.98, 0.99, 0.40))
        : dark
        ? (frosted ? Qt.rgba(0.10, 0.10, 0.11, 0.62) : Qt.rgba(0.12, 0.12, 0.13, 0.97))
        : (frosted ? Qt.rgba(0.98, 0.98, 0.99, 0.62) : Qt.rgba(0.97, 0.97, 0.98, 0.97))
    // The dock's name label isn't blurred by KWin under Liquid Glass (see
    // Main.qml updateRegions), so it needs a denser tint to stay legible.
    readonly property color labelTint: liquid && frosted
        ? (dark ? Qt.rgba(0.10, 0.10, 0.11, 0.86) : Qt.rgba(0.97, 0.97, 0.98, 0.86))
        : popoverTint
    readonly property color popoverRim: dark ? Qt.rgba(1, 1, 1, 0.30) : Qt.rgba(1, 1, 1, 0.85)
    readonly property color popoverBorder: solid ? (dark ? Qt.rgba(1, 1, 1, 0.14) : Qt.rgba(0, 0, 0, 0.14))
                                                 : dark ? Qt.rgba(0, 0, 0, 0.60) : Qt.rgba(0, 0, 0, 0.12)
    readonly property color popoverShadow: Qt.rgba(0, 0, 0, dark ? 0.45 : 0.22)

    // --- content
    readonly property color text: dark ? "#f5f5f7" : "#1d1d1f"
    readonly property color secondaryText: dark ? Qt.rgba(1, 1, 1, 0.55) : Qt.rgba(0, 0, 0, 0.50)
    readonly property color disabledText: dark ? Qt.rgba(1, 1, 1, 0.28) : Qt.rgba(0, 0, 0, 0.26)
    readonly property color separator: dark ? Qt.rgba(1, 1, 1, 0.18) : Qt.rgba(0, 0, 0, 0.14)
    readonly property color indicator: dark ? Qt.rgba(1, 1, 1, 0.78) : Qt.rgba(0, 0, 0, 0.62)
    readonly property color hover: dark ? Qt.rgba(1, 1, 1, 0.10) : Qt.rgba(0, 0, 0, 0.06)
    readonly property color accent: palette.highlight
    readonly property color accentText: palette.highlightedText
    readonly property color badge: "#ff3b30"
    readonly property color closeButton: "#ff5f57"

    readonly property string fontFamily: (Qt.application.font && Qt.application.font.family) ? Qt.application.font.family : ""
    readonly property real fontSize: 13

    // popover metrics
    readonly property real popoverRadius: 14
    readonly property real menuRadius: 12
    readonly property real shadowMargin: 22
}
