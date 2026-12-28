#pragma once

#include <QColor>
#include <QObject>
#include <QPointer>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QRect>
#include <QRegion>
#include <QScreen>
#include <QUrl>
#include <QVariantMap>

#include <KScreen/Types>

/**
 * Turns a QML Window into a wlr-layer-shell surface glued to the bottom of a
 * screen, and manages everything the compositor needs to know about it:
 * the input region (so the transparent part of the surface is click-through),
 * the blur / background-contrast region (frosted glass), and the exclusive
 * zone (so maximized windows stop above the dock when it is always visible).
 *
 * It also tracks the Plasma wallpaper of the dock's screen: the Liquid Glass
 * lens (LiquidGlassLens.qml) refracts an aligned copy of it, the technique of
 * vendor/liquidglass, because a Wayland client cannot read what is behind it.
 */
class DockController : public QObject
{
    Q_OBJECT
    QML_ELEMENT

    Q_PROPERTY(QQuickWindow *window READ window WRITE setWindow NOTIFY windowChanged)
    Q_PROPERTY(QString screenName READ screenName WRITE setScreenName NOTIFY screenNameChanged)
    Q_PROPERTY(int windowHeight READ windowHeight WRITE setWindowHeight NOTIFY windowHeightChanged)
    Q_PROPERTY(int exclusiveZone READ exclusiveZone WRITE setExclusiveZone NOTIFY exclusiveZoneChanged)
    Q_PROPERTY(bool blurEnabled READ blurEnabled WRITE setBlurEnabled NOTIFY blurEnabledChanged)
    Q_PROPERTY(QRect screenGeometry READ screenGeometry NOTIFY screenGeometryChanged)
    Q_PROPERTY(QString currentScreenName READ currentScreenName NOTIFY screenGeometryChanged)
    Q_PROPERTY(QStringList screenNames READ screenNames NOTIFY screenNamesChanged)
    // The wallpaper image Plasma shows on the dock's screen (empty when it isn't a
    // plain image, e.g. a slideshow or a plugin), with its fill mode (a QML
    // Image.FillMode, as Plasma stores it) and the colour around a fitted image.
    Q_PROPERTY(QUrl wallpaper READ wallpaper NOTIFY wallpaperChanged)
    Q_PROPERTY(int wallpaperFillMode READ wallpaperFillMode NOTIFY wallpaperChanged)
    Q_PROPERTY(QColor wallpaperColor READ wallpaperColor NOTIFY wallpaperChanged)

public:
    explicit DockController(QObject *parent = nullptr);
    ~DockController() override;

    QQuickWindow *window() const { return m_window; }
    void setWindow(QQuickWindow *window);

    QString screenName() const { return m_screenName; }
    void setScreenName(const QString &name);

    int windowHeight() const { return m_windowHeight; }
    void setWindowHeight(int height);

    int exclusiveZone() const { return m_exclusiveZone; }
    void setExclusiveZone(int zone);

    bool blurEnabled() const { return m_blurEnabled; }
    void setBlurEnabled(bool enabled);

    QRect screenGeometry() const;
    QString currentScreenName() const;
    QStringList screenNames() const;

    QUrl wallpaper() const { return m_wallpaper; }
    int wallpaperFillMode() const { return m_wallpaperFillMode; }
    QColor wallpaperColor() const { return m_wallpaperColor; }

    /// Map shapes are {x, y, width, height} in window coordinates.
    Q_INVOKABLE void setInputRegion(const QVariantList &rects);
    /// Map shapes are {x, y, width, height, radius} in window coordinates.
    Q_INVOKABLE void setBlurRegion(const QVariantList &shapes);
    /// Configure the layer surface and map it.
    Q_INVOKABLE void show();

    static QRegion roundedRectRegion(const QRect &rect, int radius);

Q_SIGNALS:
    void windowChanged();
    void screenNameChanged();
    void windowHeightChanged();
    void exclusiveZoneChanged();
    void blurEnabledChanged();
    void screenGeometryChanged();
    void screenNamesChanged();
    void wallpaperChanged();

private:
    QScreen *targetScreen() const;
    void configureLayerShell();
    void updateScreen();
    void applyBlur();
    void trackScreen(QScreen *screen);
    void fetchKScreenConfig();
    void updatePrimaryFromKScreen();
    void doShow();
    int plasmaScreenId() const;
    void fetchWallpaper();
    void applyWallpaper(const QVariantMap &config);

private Q_SLOTS:
    void onPlasmaWallpaperChanged(uint screenNum);

private:
    QPointer<QQuickWindow> m_window;
    QPointer<QScreen> m_screen;
    QString m_screenName;
    int m_windowHeight = 600;
    int m_exclusiveZone = 0;
    bool m_blurEnabled = true;
    bool m_shown = false;
    QRegion m_inputRegion;
    QRegion m_blurRegion;
    bool m_blurApplied = false;
    bool m_blurWasEnabled = false;
    bool m_showPending = false;
    bool m_kscreenReady = false;
    QString m_primaryName; // KDE's priority-1 output (Qt on Wayland doesn't know it)
    KScreen::ConfigPtr m_kscreenConfig;

    QVariantMap m_wallpaperConfig; // last answer from plasmashell (re-resolved on colour scheme changes)
    QUrl m_wallpaper;
    int m_wallpaperFillMode = 2; // Image.PreserveAspectCrop, Plasma's default
    QColor m_wallpaperColor = Qt::black;
    int m_wallpaperRequest = 0; // ignores replies to superseded requests
};
