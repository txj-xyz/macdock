#pragma once

#include <KSharedConfig>
#include <QObject>
#include <QQmlEngine>
#include <QStringList>
#include <QTimer>

/**
 * Persistent dock preferences, stored in ~/.config/macdockrc.
 *
 * Every Q_PROPERTY declared here is loaded from / saved to the config file
 * automatically (by introspecting the meta object), so adding a setting only
 * requires declaring the property and its member.
 */
class DockSettings : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    // Size & magnification
    Q_PROPERTY(int iconSize MEMBER m_iconSize NOTIFY iconSizeChanged)
    Q_PROPERTY(bool magnification MEMBER m_magnification NOTIFY magnificationChanged)
    Q_PROPERTY(int magnifiedSize MEMBER m_magnifiedSize NOTIFY magnifiedSizeChanged)
    Q_PROPERTY(int floatingGap MEMBER m_floatingGap NOTIFY floatingGapChanged)
    // Dock corner roundness in percent: 0 = square corners, 100 = fully round ends (pill)
    Q_PROPERTY(int cornerRoundness MEMBER m_cornerRoundness NOTIFY cornerRoundnessChanged)
    Q_PROPERTY(QString screenName MEMBER m_screenName NOTIFY screenNameChanged)

    // Visibility
    Q_PROPERTY(bool autoHide MEMBER m_autoHide NOTIFY autoHideChanged)
    Q_PROPERTY(bool dodgeWindows MEMBER m_dodgeWindows NOTIFY dodgeWindowsChanged)
    Q_PROPERTY(bool dodgeActiveOnly MEMBER m_dodgeActiveOnly NOTIFY dodgeActiveOnlyChanged)
    Q_PROPERTY(int showDelay MEMBER m_showDelay NOTIFY showDelayChanged)
    Q_PROPERTY(int hideDelay MEMBER m_hideDelay NOTIFY hideDelayChanged)

    // Behaviour
    Q_PROPERTY(bool windowPreviews MEMBER m_windowPreviews NOTIFY windowPreviewsChanged)
    Q_PROPERTY(bool highlightWindows MEMBER m_highlightWindows NOTIFY highlightWindowsChanged)
    Q_PROPERTY(bool showIndicators MEMBER m_showIndicators NOTIFY showIndicatorsChanged)
    Q_PROPERTY(bool bounceOnLaunch MEMBER m_bounceOnLaunch NOTIFY bounceOnLaunchChanged)
    Q_PROPERTY(bool bounceOnAttention MEMBER m_bounceOnAttention NOTIFY bounceOnAttentionChanged)
    Q_PROPERTY(bool showBadges MEMBER m_showBadges NOTIFY showBadgesChanged)
    Q_PROPERTY(bool clickToMinimize MEMBER m_clickToMinimize NOTIFY clickToMinimizeChanged)
    Q_PROPERTY(bool currentDesktopOnly MEMBER m_currentDesktopOnly NOTIFY currentDesktopOnlyChanged)
    Q_PROPERTY(bool scrollToCycle MEMBER m_scrollToCycle NOTIFY scrollToCycleChanged)

    // Appearance
    Q_PROPERTY(int theme MEMBER m_theme NOTIFY themeChanged) // 0 = follow system, 1 = light, 2 = dark
    Q_PROPERTY(bool blurBehind MEMBER m_blurBehind NOTIFY blurBehindChanged)
    // 0 = MacDock's own glass (shader + KWin Blur), 1 = Liquid Glass (KWin "Glass" effect with refraction),
    // 2 = Dark, 3 = Light: performance themes (flat opaque panels, no shader, blur or Glass effect)
    Q_PROPERTY(int glassMaterial MEMBER m_glassMaterial NOTIFY glassMaterialChanged)
    Q_PROPERTY(int liquidRefraction MEMBER m_liquidRefraction NOTIFY liquidRefractionChanged) // 0..20
    Q_PROPERTY(int liquidEdgeSize MEMBER m_liquidEdgeSize NOTIFY liquidEdgeSizeChanged)       // 0..20 (x10 px)
    Q_PROPERTY(int liquidFringing MEMBER m_liquidFringing NOTIFY liquidFringingChanged)       // 0..20
    Q_PROPERTY(int liquidBlur MEMBER m_liquidBlur NOTIFY liquidBlurChanged)                   // 1..15
    Q_PROPERTY(bool liquidEdgeLighting MEMBER m_liquidEdgeLighting NOTIFY liquidEdgeLightingChanged)
    // macOS-style icons: the dock (only) uses an installed macOS-like icon theme
    // (MacTahoe, WhiteSur...). Empty theme = pick the best installed one.
    Q_PROPERTY(bool macIcons MEMBER m_macIcons NOTIFY macIconsChanged)
    Q_PROPERTY(QString macIconTheme MEMBER m_macIconTheme NOTIFY macIconThemeChanged)
    // The user's own icon files (e.g. genuine macOS .icns copied from a Mac), kept in
    // ~/.local/share/macdock/icons. They take precedence over any icon theme.
    Q_PROPERTY(bool customIcons MEMBER m_customIcons NOTIFY customIconsChanged)

    // Meta ("Windows") key
    Q_PROPERTY(bool metaRevealsDock MEMBER m_metaRevealsDock NOTIFY metaRevealsDockChanged)
    // Command run when Meta is tapped (e.g. "vicinae toggle"). Empty = Plasma's own launcher.
    Q_PROPERTY(QString metaLauncherCommand MEMBER m_metaLauncherCommand NOTIFY metaLauncherCommandChanged)

    // Content
    Q_PROPERTY(bool showTrash MEMBER m_showTrash NOTIFY showTrashChanged)
    Q_PROPERTY(bool showTray MEMBER m_showTray NOTIFY showTrayChanged) // background apps (tray icons)
    Q_PROPERTY(QStringList hiddenApps MEMBER m_hiddenApps NOTIFY hiddenAppsChanged)      // app keys
    Q_PROPERTY(QStringList hiddenTrayItems MEMBER m_hiddenTrayItems NOTIFY hiddenTrayItemsChanged) // tray ids
    Q_PROPERTY(QStringList stacks MEMBER m_stacks NOTIFY stacksChanged)
    Q_PROPERTY(QStringList launchers MEMBER m_launchers NOTIFY launchersChanged)

public:
    static DockSettings *instance();
    static DockSettings *create(QQmlEngine *, QJSEngine *);

    Q_INVOKABLE void addStack(const QString &path);
    Q_INVOKABLE void setAppHidden(const QString &key, bool hidden);
    Q_INVOKABLE void setTrayItemHidden(const QString &id, bool hidden);
    Q_INVOKABLE void removeStack(const QString &path);
    Q_INVOKABLE void resetToDefaults();
    /// Flush pending writes to disk immediately.
    Q_INVOKABLE void sync();

Q_SIGNALS:
    void iconSizeChanged();
    void magnificationChanged();
    void magnifiedSizeChanged();
    void floatingGapChanged();
    void cornerRoundnessChanged();
    void screenNameChanged();
    void autoHideChanged();
    void dodgeWindowsChanged();
    void dodgeActiveOnlyChanged();
    void showDelayChanged();
    void hideDelayChanged();
    void windowPreviewsChanged();
    void highlightWindowsChanged();
    void showIndicatorsChanged();
    void bounceOnLaunchChanged();
    void bounceOnAttentionChanged();
    void showBadgesChanged();
    void clickToMinimizeChanged();
    void currentDesktopOnlyChanged();
    void scrollToCycleChanged();
    void themeChanged();
    void blurBehindChanged();
    void glassMaterialChanged();
    void liquidRefractionChanged();
    void liquidEdgeSizeChanged();
    void liquidFringingChanged();
    void liquidBlurChanged();
    void liquidEdgeLightingChanged();
    void macIconsChanged();
    void macIconThemeChanged();
    void customIconsChanged();
    void metaRevealsDockChanged();
    void metaLauncherCommandChanged();
    void showTrashChanged();
    void showTrayChanged();
    void hiddenAppsChanged();
    void hiddenTrayItemsChanged();
    void stacksChanged();
    void launchersChanged();

private:
    explicit DockSettings(QObject *parent = nullptr);
    void load();
    Q_SLOT void scheduleSave();
    void save();
    static QStringList defaultLaunchers();
    static QStringList importPlasmaLaunchers();

    int m_iconSize = 52;
    bool m_magnification = true;
    int m_magnifiedSize = 100;
    int m_floatingGap = 6;
    int m_cornerRoundness = 80;
    QString m_screenName;

    bool m_autoHide = false;
    bool m_dodgeWindows = false;
    bool m_dodgeActiveOnly = false;
    int m_showDelay = 120;
    int m_hideDelay = 350;

    bool m_windowPreviews = true;
    bool m_highlightWindows = true;
    bool m_showIndicators = true;
    bool m_bounceOnLaunch = true;
    bool m_bounceOnAttention = true;
    bool m_showBadges = true;
    bool m_clickToMinimize = true;
    bool m_currentDesktopOnly = false;
    bool m_scrollToCycle = true;

    int m_theme = 0;
    bool m_blurBehind = true;
    int m_glassMaterial = 1;
    int m_liquidRefraction = 10;
    int m_liquidEdgeSize = 2;
    int m_liquidFringing = 3;
    int m_liquidBlur = 4;
    bool m_liquidEdgeLighting = true;
    bool m_macIcons = false;
    QString m_macIconTheme;
    bool m_customIcons = false;
    bool m_metaRevealsDock = true;
    QString m_metaLauncherCommand;

    bool m_showTrash = true;
    bool m_showTray = true;
    QStringList m_hiddenApps;
    QStringList m_hiddenTrayItems;
    QStringList m_stacks;
    QStringList m_launchers;

    KSharedConfig::Ptr m_config;
    QTimer m_saveTimer;
    bool m_loading = false;
};
