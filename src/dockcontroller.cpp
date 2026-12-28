#include "dockcontroller.h"

#include <KScreen/Config>
#include <KScreen/ConfigMonitor>
#include <KScreen/GetConfigOperation>
#include <KScreen/Output>
#include <KWindowEffects>
#include <LayerShellQt/Window>
#include <QDBusArgument>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDBusServiceWatcher>
#include <QDir>
#include <QFileInfo>
#include <QGuiApplication>
#include <QRegularExpression>
#include <QStyleHints>
#include <QTimer>
#include <QtMath>

#include <algorithm>

namespace
{
QRect rectFromVariant(const QVariant &v)
{
    if (v.canConvert<QRectF>() && v.metaType() != QMetaType::fromType<QVariantMap>()) {
        return v.toRectF().toAlignedRect();
    }
    const QVariantMap m = v.toMap();
    const QRectF r(m.value(QStringLiteral("x")).toReal(),
                   m.value(QStringLiteral("y")).toReal(),
                   m.value(QStringLiteral("width")).toReal(),
                   m.value(QStringLiteral("height")).toReal());
    return r.toAlignedRect();
}

const QString PlasmaShellService = QStringLiteral("org.kde.plasmashell");
const QString PlasmaShellPath = QStringLiteral("/PlasmaShell");
const QString PlasmaShellIface = QStringLiteral("org.kde.PlasmaShell");

/// Plasma's "Color" entry arrives over D-Bus as a (u) struct holding 0xAARRGGBB.
QColor colorFromDBus(const QVariant &v, const QColor &fallback)
{
    if (v.canConvert<QDBusArgument>()) {
        const QDBusArgument arg = v.value<QDBusArgument>();
        if (arg.currentType() == QDBusArgument::StructureType) {
            uint rgba = 0;
            arg.beginStructure();
            arg >> rgba;
            arg.endStructure();
            return QColor::fromRgba(rgba);
        }
    }
    if (v.canConvert<QColor>()) {
        const QColor c = v.value<QColor>();
        if (c.isValid()) {
            return c;
        }
    }
    return fallback;
}

/// A wallpaper package (e.g. /usr/share/wallpapers/Next) holds one image per
/// resolution in contents/images[_dark]/WxH.ext: pick the one closest to the screen.
QString imageFromPackage(const QString &dir, const QSize &screenPixels, bool dark)
{
    QStringList folders;
    if (dark) {
        folders << dir + QStringLiteral("/contents/images_dark");
    }
    folders << dir + QStringLiteral("/contents/images");
    static const QRegularExpression sizeRe(QStringLiteral("^(\\d+)x(\\d+)$"));
    const qint64 wanted = qint64(screenPixels.width()) * screenPixels.height();
    for (const QString &folder : std::as_const(folders)) {
        const QFileInfoList files = QDir(folder).entryInfoList(QDir::Files, QDir::Name);
        QString best;
        qint64 bestScore = std::numeric_limits<qint64>::max();
        for (const QFileInfo &fi : files) {
            const auto m = sizeRe.match(fi.completeBaseName());
            // Prefer the smallest image that still covers the screen, else the largest one.
            const qint64 area = m.hasMatch() ? m.captured(1).toLongLong() * m.captured(2).toLongLong() : 0;
            const qint64 score = area >= wanted ? area - wanted : (wanted - area) * 4;
            if (best.isEmpty() || score < bestScore) {
                best = fi.absoluteFilePath();
                bestScore = score;
            }
        }
        if (!best.isEmpty()) {
            return best;
        }
    }
    return QString();
}
}

DockController::DockController(QObject *parent)
    : QObject(parent)
{
    auto screensChanged = [this] {
        Q_EMIT screenNamesChanged();
        updateScreen();
    };
    connect(qApp, &QGuiApplication::screenAdded, this, screensChanged);
    connect(qApp, &QGuiApplication::screenRemoved, this, screensChanged);
    connect(qApp, &QGuiApplication::primaryScreenChanged, this, screensChanged);
    fetchKScreenConfig();

    // Wallpaper for the Liquid Glass lens: ask plasmashell, follow its changes,
    // and ask again whenever plasmashell (re)starts.
    QDBusConnection::sessionBus().connect(PlasmaShellService, PlasmaShellPath, PlasmaShellIface, QStringLiteral("wallpaperChanged"), this,
                                          SLOT(onPlasmaWallpaperChanged(uint)));
    auto *watcher = new QDBusServiceWatcher(PlasmaShellService, QDBusConnection::sessionBus(), QDBusServiceWatcher::WatchForRegistration, this);
    // plasmashell registers its service before its containments have loaded.
    connect(watcher, &QDBusServiceWatcher::serviceRegistered, this, [this] {
        QTimer::singleShot(1500, this, &DockController::fetchWallpaper);
    });
    // Wallpaper packages carry light and dark variants.
    connect(QGuiApplication::styleHints(), &QStyleHints::colorSchemeChanged, this, [this] {
        applyWallpaper(m_wallpaperConfig);
    });
}

void DockController::fetchKScreenConfig()
{
    auto *op = new KScreen::GetConfigOperation(KScreen::GetConfigOperation::NoEDID);
    connect(op, &KScreen::ConfigOperation::finished, this, [this](KScreen::ConfigOperation *op) {
        if (!op->hasError()) {
            m_kscreenConfig = qobject_cast<KScreen::GetConfigOperation *>(op)->config();
            KScreen::ConfigMonitor::instance()->addConfig(m_kscreenConfig);
            connect(m_kscreenConfig.data(), &KScreen::Config::prioritiesChanged, this, &DockController::updatePrimaryFromKScreen);
            connect(m_kscreenConfig.data(), &KScreen::Config::outputAdded, this, &DockController::updatePrimaryFromKScreen);
            connect(m_kscreenConfig.data(), &KScreen::Config::outputRemoved, this, &DockController::updatePrimaryFromKScreen);
            connect(KScreen::ConfigMonitor::instance(), &KScreen::ConfigMonitor::configurationChanged, this,
                    &DockController::updatePrimaryFromKScreen);
        }
        m_kscreenReady = true;
        updatePrimaryFromKScreen();
        if (m_showPending) {
            doShow();
        }
    });
}

void DockController::updatePrimaryFromKScreen()
{
    QString name;
    if (m_kscreenConfig) {
        if (const KScreen::OutputPtr primary = m_kscreenConfig->primaryOutput()) {
            name = primary->name();
        }
    }
    if (name != m_primaryName) {
        m_primaryName = name;
        Q_EMIT screenNamesChanged();
        updateScreen();
    }
    // Plasma numbers its screens by output priority, which may just have changed.
    fetchWallpaper();
}

DockController::~DockController() = default;

void DockController::setWindow(QQuickWindow *window)
{
    if (m_window == window) {
        return;
    }
    m_window = window;
    Q_EMIT windowChanged();
}

void DockController::setScreenName(const QString &name)
{
    if (m_screenName == name) {
        return;
    }
    m_screenName = name;
    Q_EMIT screenNameChanged();
    updateScreen();
}

void DockController::setWindowHeight(int height)
{
    height = qMax(64, height);
    if (m_windowHeight == height) {
        return;
    }
    m_windowHeight = height;
    if (m_window) {
        m_window->setHeight(height);
    }
    Q_EMIT windowHeightChanged();
}

void DockController::setExclusiveZone(int zone)
{
    if (m_exclusiveZone == zone) {
        return;
    }
    m_exclusiveZone = zone;
    if (m_window && m_shown) {
        LayerShellQt::Window::get(m_window)->setExclusiveZone(zone);
    }
    Q_EMIT exclusiveZoneChanged();
}

void DockController::setBlurEnabled(bool enabled)
{
    if (m_blurEnabled == enabled) {
        return;
    }
    m_blurEnabled = enabled;
    m_blurApplied = false;
    applyBlur();
    Q_EMIT blurEnabledChanged();
}

QScreen *DockController::targetScreen() const
{
    const auto screens = QGuiApplication::screens();
    for (const QString &wanted : {m_screenName, m_primaryName}) {
        if (wanted.isEmpty()) {
            continue;
        }
        for (QScreen *s : screens) {
            if (s->name() == wanted) {
                return s;
            }
        }
    }
    return QGuiApplication::primaryScreen();
}

QRect DockController::screenGeometry() const
{
    return m_screen ? m_screen->geometry() : QRect();
}

QString DockController::currentScreenName() const
{
    return m_screen ? m_screen->name() : QString();
}

QStringList DockController::screenNames() const
{
    QStringList names;
    const auto screens = QGuiApplication::screens();
    for (QScreen *s : screens) {
        names << s->name();
    }
    return names;
}

void DockController::trackScreen(QScreen *screen)
{
    if (m_screen) {
        disconnect(m_screen, nullptr, this, nullptr);
    }
    m_screen = screen;
    if (m_screen) {
        connect(m_screen, &QScreen::geometryChanged, this, [this] {
            if (m_window) {
                m_window->setWidth(m_screen->geometry().width());
            }
            Q_EMIT screenGeometryChanged();
            applyWallpaper(m_wallpaperConfig); // a package's best size depends on the screen's
        });
    }
    Q_EMIT screenGeometryChanged();
    fetchWallpaper();
}

void DockController::configureLayerShell()
{
    auto *lsw = LayerShellQt::Window::get(m_window);
    lsw->setScope(QStringLiteral("dock"));
    lsw->setLayer(LayerShellQt::Window::LayerTop);
    lsw->setAnchors(LayerShellQt::Window::Anchors(LayerShellQt::Window::AnchorBottom | LayerShellQt::Window::AnchorLeft
                                                  | LayerShellQt::Window::AnchorRight));
    lsw->setExclusiveEdge(LayerShellQt::Window::AnchorBottom);
    lsw->setExclusiveZone(m_exclusiveZone);
    // Never take keyboard focus: clicking the dock must not deactivate the
    // application whose icon is being clicked (click-to-minimize relies on it).
    lsw->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityNone);
    lsw->setActivateOnShow(false);
    lsw->setWantsToBeOnActiveScreen(false);
    lsw->setScreen(m_screen);
    lsw->setCloseOnDismissed(false);
}

void DockController::show()
{
    if (!m_window) {
        qWarning() << "DockController: no window set";
        return;
    }
    if (!m_kscreenReady) {
        // Wait (briefly) for KScreen so we start on the right output.
        m_showPending = true;
        QTimer::singleShot(1500, this, [this] {
            if (m_showPending) {
                doShow();
            }
        });
        return;
    }
    doShow();
}

void DockController::doShow()
{
    m_showPending = false;
    if (m_shown) {
        return;
    }
    trackScreen(targetScreen());
    m_window->setScreen(m_screen);
    m_window->setWidth(m_screen->geometry().width());
    m_window->setHeight(m_windowHeight);
    configureLayerShell();
    m_window->setMask(m_inputRegion.isEmpty() ? QRegion(0, m_windowHeight - 1, m_screen->geometry().width(), 1) : m_inputRegion);
    m_window->show();
    m_shown = true;
    m_blurApplied = false;
    m_blurWasEnabled = true; // fresh surface: state unknown, send once
    applyBlur();
}

void DockController::updateScreen()
{
    QScreen *screen = targetScreen();
    if (screen == m_screen) {
        return;
    }
    if (!m_shown || !m_window) {
        trackScreen(screen);
        return;
    }
    // A layer surface is bound to its output for life: remap it on the new one.
    m_window->hide();
    m_shown = false;
    doShow();
}

void DockController::setInputRegion(const QVariantList &rects)
{
    QRegion region;
    for (const QVariant &v : rects) {
        const QRect r = rectFromVariant(v);
        if (r.isValid()) {
            region += r;
        }
    }
    if (region.isEmpty() && m_window) {
        // Qt treats an empty mask as "no mask" (fully opaque to input), so keep a
        // 1px sliver at the very bottom edge instead.
        region = QRegion(0, m_window->height() - 1, m_window->width(), 1);
    }
    if (region == m_inputRegion) {
        return;
    }
    m_inputRegion = region;
    if (m_window) {
        m_window->setMask(region);
    }
}

QRegion DockController::roundedRectRegion(const QRect &rect, int radius)
{
    radius = qMin(radius, qMin(rect.width(), rect.height()) / 2);
    if (radius <= 0) {
        return QRegion(rect);
    }
    QRegion region(rect.adjusted(0, radius, 0, -radius));
    // Scanline approximation of the four corner arcs.
    for (int i = 0; i < radius; ++i) {
        const qreal dy = radius - i - 0.5;
        const int inset = qRound(radius - std::sqrt(qMax<qreal>(0.0, radius * radius - dy * dy)));
        const QRect top(rect.left() + inset, rect.top() + i, rect.width() - 2 * inset, 1);
        const QRect bottom(rect.left() + inset, rect.bottom() - i, rect.width() - 2 * inset, 1);
        region += top;
        region += bottom;
    }
    return region;
}

void DockController::setBlurRegion(const QVariantList &shapes)
{
    QRegion region;
    for (const QVariant &v : shapes) {
        const QVariantMap m = v.toMap();
        const QRect r = rectFromVariant(v);
        if (!r.isValid() || r.isEmpty()) {
            continue;
        }
        region += roundedRectRegion(r, qRound(m.value(QStringLiteral("radius")).toReal()));
    }
    if (m_window) {
        region &= QRegion(0, 0, m_window->width(), m_window->height());
    }
    if (region == m_blurRegion && m_blurApplied) {
        return;
    }
    m_blurRegion = region;
    m_blurApplied = false;
    applyBlur();
}

void DockController::applyBlur()
{
    if (!m_window || !m_shown || m_blurApplied) {
        return;
    }
    const bool enable = m_blurEnabled && !m_blurRegion.isEmpty();
    m_blurApplied = true;
    if (!enable && !m_blurWasEnabled) {
        return; // already off; don't spam the compositor
    }
    m_blurWasEnabled = enable;
    KWindowEffects::enableBlurBehind(m_window, enable, m_blurRegion);
    // Vibrancy: boost saturation of what shows through the glass, like macOS.
    KWindowEffects::enableBackgroundContrast(m_window, enable, 1.0, 1.0, 1.7, m_blurRegion);
}

// ---------------------------------------------------------------- wallpaper

int DockController::plasmaScreenId() const
{
    // Plasma's screen ids follow output priority: the primary output is screen 0.
    if (!m_kscreenConfig || !m_screen) {
        return 0;
    }
    QList<KScreen::OutputPtr> outputs;
    const auto all = m_kscreenConfig->outputs();
    for (const KScreen::OutputPtr &output : all) {
        if (output->isConnected() && output->isEnabled()) {
            outputs << output;
        }
    }
    std::sort(outputs.begin(), outputs.end(), [](const KScreen::OutputPtr &a, const KScreen::OutputPtr &b) {
        return a->priority() < b->priority();
    });
    for (int i = 0; i < outputs.size(); ++i) {
        if (outputs[i]->name() == m_screen->name()) {
            return i;
        }
    }
    return 0;
}

void DockController::fetchWallpaper()
{
    if (!m_screen) {
        return;
    }
    QDBusMessage msg = QDBusMessage::createMethodCall(PlasmaShellService, PlasmaShellPath, PlasmaShellIface, QStringLiteral("wallpaper"));
    msg << uint(plasmaScreenId());
    const int request = ++m_wallpaperRequest;
    auto *call = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, 3000), this);
    connect(call, &QDBusPendingCallWatcher::finished, this, [this, request](QDBusPendingCallWatcher *w) {
        w->deleteLater();
        if (request != m_wallpaperRequest) {
            return;
        }
        const QDBusPendingReply<QVariantMap> reply = *w;
        if (reply.isError()) {
            // No plasmashell (yet): keep what we have; the service watcher asks again.
            return;
        }
        m_wallpaperConfig = reply.value();
        applyWallpaper(m_wallpaperConfig);
    });
}

void DockController::onPlasmaWallpaperChanged(uint screenNum)
{
    if (int(screenNum) == plasmaScreenId()) {
        fetchWallpaper();
    }
}

void DockController::applyWallpaper(const QVariantMap &config)
{
    QUrl url;
    int fillMode = 2;
    QColor color = Qt::black;
    // Only the plain "Image" plugin has one known picture; slideshows and other
    // plugins fall back to the dock's ordinary glass.
    if (config.value(QStringLiteral("wallpaperPlugin")).toString() == QLatin1String("org.kde.image")) {
        const QString image = config.value(QStringLiteral("Image")).toString();
        QString path = image.startsWith(QLatin1String("file:")) ? QUrl(image).toLocalFile() : image;
        const QFileInfo info(path);
        if (info.isDir()) {
            const QSize pixels = m_screen ? (QSizeF(m_screen->geometry().size()) * m_screen->devicePixelRatio()).toSize() : QSize(1920, 1080);
            const bool dark = QGuiApplication::styleHints()->colorScheme() == Qt::ColorScheme::Dark;
            path = imageFromPackage(info.absoluteFilePath(), pixels, dark);
        } else if (!info.isFile()) {
            path.clear();
        }
        if (!path.isEmpty()) {
            url = QUrl::fromLocalFile(path);
        }
        bool ok = false;
        const int mode = config.value(QStringLiteral("FillMode")).toInt(&ok);
        fillMode = ok ? mode : 2;
        color = colorFromDBus(config.value(QStringLiteral("Color")), Qt::black);
    }
    if (url == m_wallpaper && fillMode == m_wallpaperFillMode && color == m_wallpaperColor) {
        return;
    }
    m_wallpaper = url;
    m_wallpaperFillMode = fillMode;
    m_wallpaperColor = color;
    Q_EMIT wallpaperChanged();
}
