#include "dockcontroller.h"

#include <KScreen/Config>
#include <KScreen/ConfigMonitor>
#include <KScreen/GetConfigOperation>
#include <KScreen/Output>
#include <KWindowEffects>
#include <LayerShellQt/Window>
#include <QGuiApplication>
#include <QTimer>
#include <QtMath>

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
        });
    }
    Q_EMIT screenGeometryChanged();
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
