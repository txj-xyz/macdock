#pragma once

#include <KConfigWatcher>
#include <KService>
#include <QHash>
#include <QIcon>
#include <QObject>
#include <QPointer>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QUrl>

class KDirWatch;
class QTimer;

/**
 * Glue to the rest of the desktop: KWin effects (genie / blur), window
 * highlighting and "Show All Windows", autostart entries, desktop-file
 * actions, launching URLs with proper Wayland activation, and the Trash.
 */
class KPropertiesDialog;

class DockSystem : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(QQuickWindow *window READ window WRITE setWindow NOTIFY windowChanged)
    Q_PROPERTY(bool genieEnabled READ genieEnabled WRITE setGenieEnabled NOTIFY effectsChanged)
    Q_PROPERTY(bool blurEffectLoaded READ blurEffectLoaded NOTIFY effectsChanged)
    Q_PROPERTY(bool liquidGlassInstalled READ liquidGlassInstalled NOTIFY effectsChanged)
    Q_PROPERTY(bool liquidGlassLoaded READ liquidGlassLoaded NOTIFY effectsChanged)
    Q_PROPERTY(bool translucencyLoaded READ translucencyLoaded NOTIFY effectsChanged)
    Q_PROPERTY(bool aurHelperAvailable READ aurHelperAvailable CONSTANT)
    Q_PROPERTY(bool launchAtLogin READ launchAtLogin WRITE setLaunchAtLogin NOTIFY launchAtLoginChanged)
    Q_PROPERTY(bool trashEmpty READ trashEmpty NOTIFY trashEmptyChanged)
    Q_PROPERTY(QString version READ version CONSTANT)
    // macOS-style icon themes installed on the system (MacTahoe, WhiteSur...), best first.
    Q_PROPERTY(QStringList macIconThemes READ macIconThemes NOTIFY macIconThemesChanged)
    // The icon theme the dock is using instead of the system's; empty = system theme.
    Q_PROPERTY(QString iconTheme READ iconTheme NOTIFY iconThemeChanged)
    // Folder holding the user's own icon files, and how many it holds.
    Q_PROPERTY(QString customIconsFolder READ customIconsFolder CONSTANT)
    Q_PROPERTY(int customIconCount READ customIconCount NOTIFY customIconsChanged)

public:
    static DockSystem *instance();
    static DockSystem *create(QQmlEngine *, QJSEngine *);

    QQuickWindow *window() const { return m_window; }
    void setWindow(QQuickWindow *window);

    bool genieEnabled() const { return m_genieEnabled; }
    void setGenieEnabled(bool enabled);
    bool blurEffectLoaded() const { return m_blurLoaded; }
    bool liquidGlassInstalled() const { return m_glassInstalled; }
    bool liquidGlassLoaded() const { return m_glassLoaded; }
    bool translucencyLoaded() const { return m_translucencyLoaded; }
    bool aurHelperAvailable() const;

    bool launchAtLogin() const;
    void setLaunchAtLogin(bool enabled);

    bool trashEmpty() const { return m_trashEmpty; }
    QString version() const { return QStringLiteral(MACDOCK_VERSION); }
    QStringList macIconThemes() const { return m_macIconThemes; }
    QString iconTheme() const { return m_iconTheme; }
    QString customIconsFolder() const;
    int customIconCount() const { return m_customIcons.size(); }

    // KWin
    Q_INVOKABLE void refreshEffects();
    Q_INVOKABLE void setBlurEffectEnabled(bool enabled);
    Q_INVOKABLE void highlightWindows(const QStringList &uuids);
    Q_INVOKABLE void presentWindows(const QStringList &uuids);
    Q_INVOKABLE void setEffectEnabled(const QString &name, bool enabled);

    // Liquid Glass: the third-party KWin "Glass" effect (github.com/4v3ngR/kwin-effects-glass),
    // a fork of KWin's blur with real refraction of what is behind the surface.
    Q_INVOKABLE void applyLiquidGlass(bool enabled, const QVariantMap &params);
    Q_INVOKABLE void installLiquidGlass();
    Q_INVOKABLE void openLiquidGlassHomepage();

    // macOS-style icons: only the dock's own process switches icon theme
    // (QIcon::setThemeName), the rest of the desktop keeps the system theme.
    Q_INVOKABLE void refreshIconThemes();
    Q_INVOKABLE void installMacIcons();
    Q_INVOKABLE void openMacIconsHomepage();
    /// Icon names given to Kirigami are resolved by KIconLoader, which always uses
    /// the system theme. While the dock has its own theme, this turns a name into
    /// a QIcon from that theme; anything else (QIcon, path, URL) is returned as is.
    ///
    /// With "Use my own icons" on, a file in customIconsFolder() wins first. It is
    /// matched by name (case ignored, any supported extension) against, in order:
    /// the app key (e.g. org.kde.konsole), its last part (konsole), the icon
    /// name and the app's display name (e.g. "Visual Studio Code.icns").
    Q_INVOKABLE QVariant themedIcon(const QVariant &source, const QString &appKey = QString(), const QString &appName = QString()) const;
    Q_INVOKABLE void refreshCustomIcons();
    Q_INVOKABLE void openCustomIconsFolder();
    /// Lets the user pick an image file and copies it in as <appKey>.<ext>.
    Q_INVOKABLE void chooseCustomIcon(const QString &appKey);
    Q_INVOKABLE bool hasCustomIcon(const QString &appKey) const;
    Q_INVOKABLE void resetCustomIcon(const QString &appKey);

    /// Removes the obsolete kwinrc [ModifierOnlyShortcuts] entry written by
    /// MacDock 1.0 (KWin 6.8 handles a lone Meta through KGlobalAccel instead).
    void cleanupLegacyMetaShortcut();

    /// With a command, MacDock takes the Meta key from Plasma's launcher and runs
    /// the command instead (showing the dock too); empty gives Meta back.
    Q_INVOKABLE void setMetaLauncherCommand(const QString &command);
    /// Hand Meta back to Plasma (on quit, so Meta works while the dock isn't running).
    Q_INVOKABLE void releaseMetaKey();
    Q_INVOKABLE QString findExecutable(const QString &name) const;

    // Applications
    Q_INVOKABLE QVariantList appActions(const QUrl &launcherUrl) const;
    Q_INVOKABLE void runAppAction(const QUrl &launcherUrl, const QString &actionName);
    Q_INVOKABLE bool appLaunchesAtLogin(const QUrl &launcherUrl) const;
    Q_INVOKABLE void setAppLaunchesAtLogin(const QUrl &launcherUrl, bool enabled);
    /// Opens KDE's properties dialog for the app's desktop entry on its Application
    /// page (command, arguments, environment...). Edits to a system entry are
    /// saved as a per-user copy in ~/.local/share/applications.
    Q_INVOKABLE void editApplication(const QUrl &launcherUrl);
    Q_INVOKABLE bool canEditApplication(const QUrl &launcherUrl) const;
    Q_INVOKABLE QString launcherKey(const QUrl &launcherUrl) const;
    Q_INVOKABLE QString appKey(const QString &appId) const;
    /// Returns an "applications:" launcher URL if @p url points at an application, else an empty URL.
    Q_INVOKABLE QUrl normalizeLauncherUrl(const QUrl &url) const;
    Q_INVOKABLE void killProcess(int pid);

    // Files
    Q_INVOKABLE void openUrl(const QUrl &url);
    Q_INVOKABLE void showInFolder(const QUrl &url);
    Q_INVOKABLE bool isDirectory(const QUrl &url) const;
    Q_INVOKABLE QString iconForUrl(const QUrl &url) const;
    Q_INVOKABLE QString nameForUrl(const QUrl &url) const;
    Q_INVOKABLE QUrl fileUrl(const QString &path) const { return QUrl::fromLocalFile(path); }
    Q_INVOKABLE QString localPath(const QUrl &url) const { return url.toLocalFile(); }
    Q_INVOKABLE QString env(const QString &name) const { return qEnvironmentVariable(name.toLocal8Bit().constData()); }

    // Trash
    Q_INVOKABLE void openTrash();
    Q_INVOKABLE void emptyTrash();
    Q_INVOKABLE void moveToTrash(const QList<QUrl> &urls);

    // Misc
    Q_INVOKABLE void openSettingsModule(const QString &module);
    Q_INVOKABLE void requestSettings() { Q_EMIT settingsRequested(); }
    /// Frosted-glass blur for auxiliary windows (menus, previews, stacks).
    /// Shapes are {x, y, width, height, radius} in window coordinates.
    Q_INVOKABLE void setWindowBlur(QWindow *window, bool enabled, const QVariantList &shapes);

Q_SIGNALS:
    void windowChanged();
    void effectsChanged();
    void launchAtLoginChanged();
    void trashEmptyChanged();
    void settingsRequested();
    /// The Meta key was tapped (Plasma's "Activate Application Launcher" fired).
    void metaKeyTapped();
    /// MacDock's own "Show/Hide Dock" global shortcut was pressed.
    void toggleDockRequested();
    void macIconThemesChanged();
    void iconThemeChanged();
    void customIconsChanged();

private Q_SLOTS:
    void onGlobalShortcutPressed(const QString &component, const QString &shortcut, qlonglong timestamp);
    void onMetaAction();

private:
    explicit DockSystem(QObject *parent = nullptr);
    KService::Ptr serviceForUrl(const QUrl &url) const;
    void updateTrashState();
    void withActivationToken(const QString &appId, std::function<void(const QByteArray &)> callback);
    static void setKWinEffect(const QString &name, bool enabled);
    static QString autostartDir();
    void updateIconTheme();
    QString customIconPath(const QStringList &names) const;
    QStringList customIconFiles(const QString &appKey) const;

    QPointer<QQuickWindow> m_window;
    QHash<QString, QPointer<KPropertiesDialog>> m_editDialogs; // by desktop file path
    bool m_genieEnabled = false;
    bool m_blurLoaded = false;
    bool m_trashEmpty = true;
    bool m_glassInstalled = false;
    bool m_glassLoaded = false;
    bool m_translucencyLoaded = false;
    QAction *m_toggleAction = nullptr;
    QAction *m_metaAction = nullptr;
    QString m_launcherCommand;
    bool ownsMetaKey() const;
    void takeMetaKey(bool take);
    KDirWatch *m_trashWatch = nullptr;

    QStringList m_macIconThemes;
    QString m_iconTheme;
    QString m_systemIconTheme;     // the user's icon theme (kdeglobals)
    QString m_systemFallbackTheme; // the platform's fallback theme, restored when switching back
    KConfigWatcher::Ptr m_globalsWatcher;

    QHash<QString, QString> m_customIcons; // lower-case base name -> file path
    mutable QHash<QString, QIcon> m_customIconCache; // by file path
    KDirWatch *m_customIconsWatch = nullptr;
    QTimer *m_customIconsRescan = nullptr;
};
