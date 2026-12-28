import QtQuick
import QtQuick.Window

// The dock's Liquid Glass shelf, after liquidglass.dev's <lg-dock> (vendor/liquidglass):
// a convex glass slab that refracts, frosts and lights the rim of an aligned copy
// of the backdrop. A Wayland client can't read the pixels behind its surface, so
// the backdrop is the Plasma wallpaper, drawn the way Plasma draws it; when a
// window covers the dock the lens is faded out (see `active`) and the ordinary
// glass underneath takes over.
//
// The optics properties are those of the library's createGlass() (DEFAULTS).
Item {
    id: root

    // --- backdrop
    property url source                         // wallpaper image
    property int fillMode: Image.PreserveAspectCrop
    property color backgroundColor: "black"     // around a fitted / padded image
    property size screenSize: Qt.size(1, 1)     // logical px
    property point screenPos: Qt.point(0, 0)    // this item's top-left on the screen

    // --- optics (vendor <lg-dock> surface defaults)
    property real radius: 24
    property real refraction: 18
    property real bezel: 0.5
    property real curvature: 4
    property real ior: 1.5
    property real chroma: 0.1
    property real blur: 2
    property real specular: 0.5
    property real specularWidth: 2
    property real lightAngle: -120              // degrees; -90 = light from the top
    property color tint: Qt.rgba(1, 1, 1, 0.14)
    property color borderColor: Qt.rgba(0, 0, 0, 0.1)

    property bool active: true
    readonly property bool ready: wallpaper.status === Image.Ready && wallpaper.implicitWidth > 0
    readonly property bool shown: opacity > 0

    opacity: active && ready ? 1 : 0
    visible: opacity > 0
    Behavior on opacity { NumberAnimation { duration: 260; easing.type: Easing.InOutQuad } }

    readonly property real dpr: Screen.devicePixelRatio > 0 ? Screen.devicePixelRatio : 1
    readonly property bool tiled: fillMode === Image.Tile || fillMode === Image.TileVertically
                                  || fillMode === Image.TileHorizontally
    readonly property bool natural: tiled || fillMode === Image.Pad

    Image {
        id: wallpaper
        visible: false
        source: root.source
        asynchronous: true
        cache: false
        smooth: true
        mipmap: true // the frost samples a mip level (see `lod`)
        // Decode no larger than the screen needs; a cropping fill mode keeps the
        // aspect ratio, so the image still maps exactly (see `wallRect`).
        sourceSize: root.natural ? undefined
                                 : Qt.size(Math.ceil(root.screenSize.width * root.dpr),
                                           Math.ceil(root.screenSize.height * root.dpr))
        fillMode: Image.PreserveAspectCrop
    }

    // Where the wallpaper lands on the screen, as Plasma's Image wallpaper fills it.
    readonly property rect wallRect: {
        const sw = screenSize.width, sh = screenSize.height;
        const iw = wallpaper.implicitWidth, ih = wallpaper.implicitHeight;
        if (!(iw > 0 && ih > 0))
            return Qt.rect(0, 0, sw, sh);
        let w = sw, h = sh;
        switch (fillMode) {
        case Image.Stretch:
            break;
        case Image.PreserveAspectFit: {
            const k = Math.min(sw / iw, sh / ih);
            w = iw * k; h = ih * k;
            break;
        }
        case Image.Pad:
        case Image.Tile:
        case Image.TileVertically:
        case Image.TileHorizontally:
            w = iw; h = ih;
            break;
        default: { // PreserveAspectCrop
            const k = Math.max(sw / iw, sh / ih);
            w = iw * k; h = ih * k;
        }
        }
        return Qt.rect((sw - w) / 2, (sh - h) / 2, w, h);
    }

    // Normalisation of the bend profile: profileTable() of liquid-glass.js.
    function profileMaxFor(k, n) {
        const N = 512;
        let max = 0;
        for (let i = 0; i <= N; ++i) {
            const s = Math.min(i / N, 1 - 1e-6);
            const a = Math.pow(1 - s, k);
            const slope = Math.pow(1 - s, k - 1) * Math.pow(Math.max(1 - a, 1e-9), 1 / k - 1);
            const theta = Math.atan(slope);
            const bend = Math.tan(theta - Math.asin(Math.sin(theta) / n));
            if (bend > max)
                max = bend;
        }
        return max || 1;
    }

    ShaderEffect {
        anchors.fill: parent
        visible: root.ready

        readonly property var source: wallpaper
        readonly property size itemSize: Qt.size(width, height)
        readonly property point origin: root.screenPos
        readonly property rect wallRect: root.wallRect
        readonly property color bgColor: root.backgroundColor
        readonly property real tileMode: root.tiled ? 1 : 0
        readonly property real radius: root.radius
        readonly property real dpr: root.dpr
        readonly property real refraction: root.refraction
        readonly property real bezel: root.bezel
        readonly property real curvature: Math.max(1.01, root.curvature)
        readonly property real ior: Math.max(1.01, root.ior)
        readonly property real profileMax: root.profileMaxFor(curvature, ior)
        readonly property real chroma: root.chroma
        readonly property real blur: root.blur
        // Texels per screen px; mip level that already spans about half the frost.
        readonly property real lod: {
            const texelsPerPx = wallpaper.implicitWidth > 0 ? wallpaper.implicitWidth / Math.max(1, root.wallRect.width) : 1;
            return Math.max(0, Math.log(Math.max(1e-3, root.blur * texelsPerPx)) / Math.LN2 - 1);
        }
        readonly property real specular: root.specular
        readonly property real specularWidth: root.specularWidth
        readonly property point lightDir: Qt.point(Math.cos(root.lightAngle * Math.PI / 180),
                                                   Math.sin(root.lightAngle * Math.PI / 180))
        readonly property color tint: root.tint
        readonly property color borderColor: root.borderColor

        fragmentShader: "qrc:/qt/qml/MacDock/shaders/liquidglass.frag.qsb"
    }
}
