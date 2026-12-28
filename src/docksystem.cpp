#include "docksystem.h"
#include "dockcontroller.h"
#include "docksettings.h"

#include <KApplicationTrader>
#include <KConfigGroup>
#include <KConfigWatcher>
#include <KDirWatch>
#include <KIO/ApplicationLauncherJob>
#include <KIO/CommandLauncherJob>
#include <KIO/CopyJob>
#include <KIO/EmptyTrashJob>
#include <KIO/Global>
#include <KIO/OpenFileManagerWindowJob>
#include <KIO/OpenUrlJob>
#include <KPageWidget>
#include <KPageWidgetModel>
#include <KPropertiesDialog>
#include <KTerminalLauncherJob>
#include <KGlobalAccel>
#include <QAction>
#include <KSharedConfig>
#include <KWaylandExtras>
#include <KWindowEffects>
#include <KWindowSystem>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusReply>
#include <QDBusVariant>
#include <QDir>
#include <QFile>
#include <QFileDialog>
#include <QFileInfo>
#include <QLineEdit>
#include <QGuiApplication>
#include <QIcon>
#include <QRegularExpression>
#include <QTimer>
#include <QStandardPaths>

#include <signal.h>

namespace
{
const QString KWinService = QStringLiteral("org.kde.KWin");
const QString EffectsPath = QStringLiteral("/Effects");
const QString EffectsIface = QStringLiteral("org.kde.kwin.Effects");
const QString DockDesktopId = QStringLiteral("macdock.desktop");
const QString GlassEffectId = QStringLiteral("glass");
const QString GlassConfigGroup = QStringLiteral("Effect-blurplus");
const QString DockWindowClass = QStringLiteral("macdock");
const QString MacIconsPackage = QStringLiteral("mactahoe-icon-theme-git");

QString systemIconThemeName()
{
    const KConfigGroup icons(KSharedConfig::openConfig(QStringLiteral("kdeglobals"), KConfig::NoGlobals), QStringLiteral("Icons"));
    return icons.readEntry("Theme", QStringLiteral("breeze"));
}

QStringList listOfEffects()
{
    QDBusMessage msg = QDBusMessage::createMethodCall(KWinService, EffectsPath, QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("Get"));
    msg << EffectsIface << QStringLiteral("listOfEffects");
    const QDBusReply<QDBusVariant> reply = QDBusConnection::sessionBus().call(msg, QDBus::Block, 1500);
    return reply.isValid() ? reply.value().variant().toStringList() : QStringList();
}

void reconfigureKWin()
{
    QDBusConnection::sessionBus().asyncCall(QDBusMessage::createMethodCall(KWinService, QStringLiteral("/KWin"), QStringLiteral("org.kde.KWin"),
                                                                          QStringLiteral("reconfigure")));
}

bool isEffectLoaded(const QString &name)
{
    QDBusMessage msg = QDBusMessage::createMethodCall(KWinService, EffectsPath, EffectsIface, QStringLiteral("isEffectLoaded"));
    msg << name;
    const QDBusReply<bool> reply = QDBusConnection::sessionBus().call(msg, QDBus::Block, 1500);
    return reply.isValid() && reply.value();
}
}

DockSystem *DockSystem::instance()
{
    static DockSystem *s_instance = new DockSystem();
    return s_instance;
}

DockSystem *DockSystem::create(QQmlEngine *, QJSEngine *)
{
    auto *s = instance();
    QJSEngine::setObjectOwnership(s, QJSEngine::CppOwnership);
    return s;
}

DockSystem::DockSystem(QObject *parent)
    : QObject(parent)
{
    refreshEffects();

    QDBusConnection::sessionBus().connect(QStringLiteral("org.kde.kglobalaccel"), QStringLiteral("/component/plasmashell"),
                                          QStringLiteral("org.kde.kglobalaccel.Component"), QStringLiteral("globalShortcutPressed"), this,
                                          SLOT(onGlobalShortcutPressed(QString, QString, qlonglong)));
    cleanupLegacyMetaShortcut();

    // A dedicated, user-assignable shortcut (System Settings → Shortcuts → MacDock).
    m_toggleAction = new QAction(QStringLiteral("Show/Hide Dock"), this);
    m_toggleAction->setObjectName(QStringLiteral("toggle-dock"));
    m_toggleAction->setProperty("componentDisplayName", QStringLiteral("MacDock"));
    KGlobalAccel::self()->setDefaultShortcut(m_toggleAction, {});
    KGlobalAccel::self()->setShortcut(m_toggleAction, {}, KGlobalAccel::Autoloading);
    connect(m_toggleAction, &QAction::triggered, this, &DockSystem::toggleDockRequested);

    // Holds the Meta key while a custom launcher command is configured.
    m_metaAction = new QAction(QStringLiteral("Meta Key: Run Launcher and Show Dock"), this);
    m_metaAction->setObjectName(QStringLiteral("meta-launcher"));
    m_metaAction->setProperty("componentDisplayName", QStringLiteral("MacDock"));
    KGlobalAccel::self()->setDefaultShortcut(m_metaAction, {});
    KGlobalAccel::self()->setShortcut(m_metaAction, {}, KGlobalAccel::Autoloading);
    connect(m_metaAction, &QAction::triggered, this, &DockSystem::onMetaAction);

    const QString trashrc = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/trashrc");
    m_trashWatch = new KDirWatch(this);
    m_trashWatch->addFile(trashrc);
    connect(m_trashWatch, &KDirWatch::dirty, this, &DockSystem::updateTrashState);
    connect(m_trashWatch, &KDirWatch::created, this, &DockSystem::updateTrashState);
    connect(m_trashWatch, &KDirWatch::deleted, this, &DockSystem::updateTrashState);
    updateTrashState();

    // macOS-style icons. Remember the user's own theme first: switching the dock's
    // theme changes QIcon::themeName() for this process.
    m_systemIconTheme = systemIconThemeName();
    m_systemFallbackTheme = QIcon::fallbackThemeName();
    refreshIconThemes();
    auto *settings = DockSettings::instance();
    connect(settings, &DockSettings::macIconsChanged, this, &DockSystem::updateIconTheme);
    connect(settings, &DockSettings::macIconThemeChanged, this, &DockSystem::updateIconTheme);
    // Changing the system icon theme makes the platform theme reset ours: re-apply after it.
    m_globalsWatcher = KConfigWatcher::create(KSharedConfig::openConfig(QStringLiteral("kdeglobals"), KConfig::NoGlobals));
    connect(m_globalsWatcher.data(), &KConfigWatcher::configChanged, this, [this](const KConfigGroup &group) {
        if (group.name() == QLatin1String("Icons")) {
            m_systemIconTheme = systemIconThemeName();
            QTimer::singleShot(250, this, [this] {
                m_iconTheme.clear(); // force a re-apply
                updateIconTheme();
            });
        }
    });
    updateIconTheme();

    // The user's own icon files: rescan (debounced) whenever the folder changes.
    m_customIconsRescan = new QTimer(this);
    m_customIconsRescan->setSingleShot(true);
    m_customIconsRescan->setInterval(250);
    connect(m_customIconsRescan, &QTimer::timeout, this, &DockSystem::refreshCustomIcons);
    m_customIconsWatch = new KDirWatch(this);
    m_customIconsWatch->addDir(customIconsFolder()); // also notices the folder being created
    for (auto signal : {&KDirWatch::dirty, &KDirWatch::created, &KDirWatch::deleted}) {
        connect(m_customIconsWatch, signal, m_customIconsRescan, qOverload<>(&QTimer::start));
    }
    connect(settings, &DockSettings::customIconsChanged, this, [this] {
        if (DockSettings::instance()->property("customIcons").toBool()) {
            QDir().mkpath(customIconsFolder());
        }
        Q_EMIT iconThemeChanged(); // re-render every dock icon
    });
    refreshCustomIcons();
}

void DockSystem::setWindow(QQuickWindow *window)
{
    if (m_window != window) {
        m_window = window;
        Q_EMIT windowChanged();
    }
}

// ---------------------------------------------------------------- KWin effects

void DockSystem::refreshEffects()
{
    const bool genie = isEffectLoaded(QStringLiteral("magiclamp"));
    const bool blur = isEffectLoaded(QStringLiteral("blur"));
    const bool glassInstalled = listOfEffects().contains(GlassEffectId);
    const bool glass = glassInstalled && isEffectLoaded(GlassEffectId);
    const bool translucency = isEffectLoaded(QStringLiteral("translucency"));
    if (genie != m_genieEnabled || blur != m_blurLoaded || glassInstalled != m_glassInstalled || glass != m_glassLoaded
        || translucency != m_translucencyLoaded) {
        m_genieEnabled = genie;
        m_blurLoaded = blur;
        m_glassInstalled = glassInstalled;
        m_glassLoaded = glass;
        m_translucencyLoaded = translucency;
        Q_EMIT effectsChanged();
    }
}

void DockSystem::setKWinEffect(const QString &name, bool enabled)
{
    KSharedConfig::Ptr kwinrc = KSharedConfig::openConfig(QStringLiteral("kwinrc"), KConfig::NoGlobals);
    KConfigGroup plugins = kwinrc->group(QStringLiteral("Plugins"));
    plugins.writeEntry(QString(name + QStringLiteral("Enabled")), enabled, KConfig::Notify);
    kwinrc->sync();

    QDBusMessage msg = QDBusMessage::createMethodCall(KWinService, EffectsPath, EffectsIface,
                                                      enabled ? QStringLiteral("loadEffect") : QStringLiteral("unloadEffect"));
    msg << name;
    QDBusConnection::sessionBus().call(msg, QDBus::Block, 3000);
}

void DockSystem::setGenieEnabled(bool enabled)
{
    // Magic Lamp is KWin's genie minimize animation; it is mutually exclusive
    // with Squash, the stock minimize animation.
    if (enabled) {
        setKWinEffect(QStringLiteral("squash"), false);
        setKWinEffect(QStringLiteral("magiclamp"), true);
    } else {
        setKWinEffect(QStringLiteral("magiclamp"), false);
        setKWinEffect(QStringLiteral("squash"), true);
    }
    refreshEffects();
}

void DockSystem::setBlurEffectEnabled(bool enabled)
{
    setKWinEffect(QStringLiteral("blur"), enabled);
    refreshEffects();
}

void DockSystem::highlightWindows(const QStringList &uuids)
{
    QDBusMessage msg = QDBusMessage::createMethodCall(QStringLiteral("org.kde.KWin.HighlightWindow"),
                                                      QStringLiteral("/org/kde/KWin/HighlightWindow"),
                                                      QStringLiteral("org.kde.KWin.HighlightWindow"),
                                                      QStringLiteral("highlightWindows"));
    msg << uuids;
    QDBusConnection::sessionBus().asyncCall(msg);
}

void DockSystem::presentWindows(const QStringList &uuids)
{
    if (uuids.isEmpty()) {
        return;
    }
    QDBusMessage msg = QDBusMessage::createMethodCall(QStringLiteral("org.kde.KWin.Effect.WindowView1"),
                                                      QStringLiteral("/org/kde/KWin/Effect/WindowView1"),
                                                      QStringLiteral("org.kde.KWin.Effect.WindowView1"),
                                                      QStringLiteral("activate"));
    msg << uuids;
    QDBusConnection::sessionBus().asyncCall(msg);
}

// ---------------------------------------------------------------- Autostart

QString DockSystem::autostartDir()
{
    return QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/autostart");
}

bool DockSystem::launchAtLogin() const
{
    return QFile::exists(autostartDir() + QLatin1Char('/') + DockDesktopId);
}

void DockSystem::setLaunchAtLogin(bool enabled)
{
    const QString path = autostartDir() + QLatin1Char('/') + DockDesktopId;
    if (enabled) {
        QDir().mkpath(autostartDir());
        QFile file(path);
        if (file.open(QIODevice::WriteOnly | QIODevice::Truncate)) {
            const QString exec = QFileInfo(QCoreApplication::applicationFilePath()).canonicalFilePath();
            file.write(QStringLiteral("[Desktop Entry]\n"
                                      "Type=Application\n"
                                      "Name=MacDock\n"
                                      "Comment=macOS-style dock for KDE Plasma\n"
                                      "Exec=%1\n"
                                      "Icon=macdock\n"
                                      "Terminal=false\n"
                                      "X-KDE-autostart-phase=2\n"
                                      "X-KDE-Wayland-Interfaces=org_kde_plasma_window_management,zkde_screencast_unstable_v1,org_kde_plasma_activation_feedback\n")
                           .arg(exec)
                           .toUtf8());
        }
    } else {
        QFile::remove(path);
    }
    Q_EMIT launchAtLoginChanged();
}

// ---------------------------------------------------------------- Applications

KService::Ptr DockSystem::serviceForUrl(const QUrl &url) const
{
    if (!url.isValid()) {
        return {};
    }
    const QString scheme = url.scheme();
    if (scheme == QLatin1String("applications")) {
        return KService::serviceByStorageId(url.path());
    }
    if (scheme == QLatin1String("preferred")) {
        const QString what = url.host();
        if (what == QLatin1String("filemanager")) {
            return KApplicationTrader::preferredService(QStringLiteral("inode/directory"));
        }
        if (what == QLatin1String("browser")) {
            return KApplicationTrader::preferredService(QStringLiteral("x-scheme-handler/https"));
        }
        if (what == QLatin1String("mailer")) {
            return KApplicationTrader::preferredService(QStringLiteral("x-scheme-handler/mailto"));
        }
        return {};
    }
    if (url.isLocalFile() && url.toLocalFile().endsWith(QLatin1String(".desktop"))) {
        const QString path = url.toLocalFile();
        if (KService::Ptr byPath = KService::serviceByDesktopPath(path)) {
            return byPath;
        }
        KService::Ptr service(new KService(path));
        return service->isValid() ? service : KService::Ptr();
    }
    return {};
}

QVariantList DockSystem::appActions(const QUrl &launcherUrl) const
{
    QVariantList result;
    const KService::Ptr service = serviceForUrl(launcherUrl);
    if (!service) {
        return result;
    }
    const auto actions = service->actions();
    for (const KServiceAction &action : actions) {
        if (action.noDisplay() || action.isSeparator() || action.text().isEmpty()) {
            continue;
        }
        result.append(QVariantMap{
            {QStringLiteral("name"), action.name()},
            {QStringLiteral("text"), action.text()},
            {QStringLiteral("icon"), action.icon()},
        });
    }
    return result;
}

void DockSystem::runAppAction(const QUrl &launcherUrl, const QString &actionName)
{
    const KService::Ptr service = serviceForUrl(launcherUrl);
    if (!service) {
        return;
    }
    const auto actions = service->actions();
    for (const KServiceAction &action : actions) {
        if (action.name() != actionName) {
            continue;
        }
        withActivationToken(service->desktopEntryName(), [action](const QByteArray &token) {
            auto *job = new KIO::ApplicationLauncherJob(action);
            if (!token.isEmpty()) {
                job->setStartupId(token);
            }
            job->start();
        });
        return;
    }
}

bool DockSystem::appLaunchesAtLogin(const QUrl &launcherUrl) const
{
    const KService::Ptr service = serviceForUrl(launcherUrl);
    return service && QFile::exists(autostartDir() + QLatin1Char('/') + QFileInfo(service->entryPath()).fileName());
}

void DockSystem::setAppLaunchesAtLogin(const QUrl &launcherUrl, bool enabled)
{
    const KService::Ptr service = serviceForUrl(launcherUrl);
    if (!service) {
        return;
    }
    const QString target = autostartDir() + QLatin1Char('/') + QFileInfo(service->entryPath()).fileName();
    if (enabled) {
        QDir().mkpath(autostartDir());
        QFile::remove(target);
        QFile::copy(service->entryPath(), target);
    } else {
        QFile::remove(target);
    }
}

namespace
{
QString desktopFilePath(const KService::Ptr &service)
{
    if (!service) {
        return {};
    }
    const QString path = service->entryPath();
    if (path.isEmpty() || QDir::isAbsolutePath(path)) {
        return path;
    }
    return QStandardPaths::locate(QStandardPaths::ApplicationsLocation, path);
}
}

bool DockSystem::canEditApplication(const QUrl &launcherUrl) const
{
    const QString path = desktopFilePath(serviceForUrl(launcherUrl));
    return !path.isEmpty() && QFile::exists(path);
}

void DockSystem::editApplication(const QUrl &launcherUrl)
{
    const QString path = desktopFilePath(serviceForUrl(launcherUrl));
    if (path.isEmpty() || !QFile::exists(path)) {
        return;
    }

    QPointer<KPropertiesDialog> dialog = m_editDialogs.value(path);
    if (!dialog) {
        // KPropertiesDialog saves edits to a read-only entry (e.g. in /usr/share)
        // as a per-user copy, which then takes precedence over the system one.
        dialog = new KPropertiesDialog(QUrl::fromLocalFile(path));
        dialog->setAttribute(Qt::WA_DeleteOnClose);
        m_editDialogs.insert(path, dialog);
        connect(dialog, &QObject::destroyed, this, [this, path] {
            m_editDialogs.remove(path);
        });

        // Open on the Application page (the one with the command line). Look it up
        // by its widgets rather than its translated title.
        if (auto *pages = dialog->findChild<KPageWidget *>()) {
            if (auto *model = qobject_cast<KPageWidgetModel *>(pages->model())) {
                for (int i = 0; i < model->rowCount(); ++i) {
                    KPageWidgetItem *item = model->item(model->index(i, 0));
                    if (item && item->widget() && item->widget()->findChild<QLineEdit *>(QStringLiteral("programEdit"))) {
                        dialog->setCurrentPage(item);
                        break;
                    }
                }
            }
        }
    }

    // The dock never takes focus, so hand the dialog an activation token or KWin
    // may open it behind the active window.
    withActivationToken(QString(), [dialog](const QByteArray &token) {
        if (!dialog) {
            return;
        }
        if (!token.isEmpty()) {
            KWindowSystem::setCurrentXdgActivationToken(QString::fromUtf8(token));
        }
        dialog->show();
        dialog->raise();
        dialog->activateWindow();
        if (dialog->windowHandle()) {
            KWindowSystem::activateWindow(dialog->windowHandle());
        }
    });
}

QString DockSystem::launcherKey(const QUrl &launcherUrl) const
{
    if (const KService::Ptr service = serviceForUrl(launcherUrl)) {
        return appKey(service->storageId());
    }
    return launcherUrl.toString(QUrl::RemoveQuery);
}

QString DockSystem::appKey(const QString &appId) const
{
    QString key = appId.toLower();
    if (key.endsWith(QLatin1String(".desktop"))) {
        key.chop(8);
    }
    return key;
}

QUrl DockSystem::normalizeLauncherUrl(const QUrl &url) const
{
    if (url.scheme() == QLatin1String("applications") || url.scheme() == QLatin1String("preferred")) {
        return url;
    }
    if (const KService::Ptr service = serviceForUrl(url)) {
        if (!service->storageId().isEmpty() && KService::serviceByStorageId(service->storageId())) {
            return QUrl(QStringLiteral("applications:") + service->storageId());
        }
        return url; // a .desktop file outside the menu; TasksModel handles file URLs
    }
    return {};
}

void DockSystem::killProcess(int pid)
{
    if (pid > 1) {
        ::kill(pid, SIGKILL);
    }
}

void DockSystem::withActivationToken(const QString &appId, std::function<void(const QByteArray &)> callback)
{
    if (!KWindowSystem::isPlatformWayland() || !m_window) {
        callback({});
        return;
    }
    KWaylandExtras::xdgActivationToken(m_window, appId).then(this, [callback](const QString &token) {
        callback(token.toUtf8());
    });
}

// ---------------------------------------------------------------- Files

void DockSystem::openUrl(const QUrl &url)
{
    withActivationToken(QString(), [url](const QByteArray &token) {
        auto *job = new KIO::OpenUrlJob(url);
        job->setRunExecutables(false);
        job->setShowOpenOrExecuteDialog(false);
        if (!token.isEmpty()) {
            job->setStartupId(token);
        }
        job->start();
    });
}

void DockSystem::showInFolder(const QUrl &url)
{
    withActivationToken(QString(), [url](const QByteArray &token) {
        KIO::highlightInFileManager({url}, token);
    });
}

bool DockSystem::isDirectory(const QUrl &url) const
{
    return url.isLocalFile() && QFileInfo(url.toLocalFile()).isDir();
}

QString DockSystem::iconForUrl(const QUrl &url) const
{
    return KIO::iconNameForUrl(url);
}

QString DockSystem::nameForUrl(const QUrl &url) const
{
    if (url.isLocalFile()) {
        const QString path = url.toLocalFile();
        if (path == QDir::homePath()) {
            return QStringLiteral("Home");
        }
        return QFileInfo(path).fileName();
    }
    return url.fileName();
}

// ---------------------------------------------------------------- Trash

void DockSystem::updateTrashState()
{
    KConfig trashrc(QStringLiteral("trashrc"), KConfig::SimpleConfig);
    const bool empty = trashrc.group(QStringLiteral("Status")).readEntry("Empty", true);
    if (empty != m_trashEmpty) {
        m_trashEmpty = empty;
        Q_EMIT trashEmptyChanged();
    }
}

void DockSystem::openTrash()
{
    openUrl(QUrl(QStringLiteral("trash:/")));
}

void DockSystem::emptyTrash()
{
    KIO::Job *job = KIO::emptyTrash();
    connect(job, &KJob::result, this, &DockSystem::updateTrashState);
}

void DockSystem::moveToTrash(const QList<QUrl> &urls)
{
    if (urls.isEmpty()) {
        return;
    }
    KIO::Job *job = KIO::trash(urls);
    connect(job, &KJob::result, this, &DockSystem::updateTrashState);
}

void DockSystem::openSettingsModule(const QString &module)
{
    auto *job = new KIO::CommandLauncherJob(QStringLiteral("systemsettings"), {module});
    job->setDesktopName(QStringLiteral("systemsettings"));
    withActivationToken(QStringLiteral("systemsettings"), [job](const QByteArray &token) {
        if (!token.isEmpty()) {
            job->setStartupId(token);
        }
        job->start();
    });
}

void DockSystem::setWindowBlur(QWindow *window, bool enabled, const QVariantList &shapes)
{
    if (!window) {
        return;
    }
    QRegion region;
    for (const QVariant &v : shapes) {
        const QVariantMap m = v.toMap();
        const QRect r = QRectF(m.value(QStringLiteral("x")).toReal(),
                               m.value(QStringLiteral("y")).toReal(),
                               m.value(QStringLiteral("width")).toReal(),
                               m.value(QStringLiteral("height")).toReal())
                            .toAlignedRect();
        if (!r.isEmpty()) {
            region += DockController::roundedRectRegion(r, qRound(m.value(QStringLiteral("radius")).toReal()));
        }
    }
    const bool enable = enabled && !region.isEmpty();
    KWindowEffects::enableBlurBehind(window, enable, region);
    KWindowEffects::enableBackgroundContrast(window, enable, 1.0, 1.0, 1.7, region);
}

void DockSystem::setEffectEnabled(const QString &name, bool enabled)
{
    setKWinEffect(name, enabled);
    refreshEffects();
}

// ---------------------------------------------------------------- Liquid Glass

void DockSystem::applyLiquidGlass(bool enabled, const QVariantMap &params)
{
    refreshEffects();
    if (!m_glassInstalled) {
        return;
    }
    KSharedConfig::Ptr kwinrc = KSharedConfig::openConfig(QStringLiteral("kwinrc"), KConfig::NoGlobals);
    KSharedConfig::Ptr ownrc = KSharedConfig::openConfig(QStringLiteral("macdockrc"), KConfig::SimpleConfig);
    KConfigGroup restore = ownrc->group(QStringLiteral("Restore"));
    KConfigGroup plugins = kwinrc->group(QStringLiteral("Plugins"));

    if (!enabled) {
        if (restore.readEntry("glassEnabledByDock", false)) {
            // Put KWin back the way it was before MacDock switched to Liquid Glass.
            setKWinEffect(GlassEffectId, false);
            if (restore.readEntry("blurWasEnabled", false)) {
                setKWinEffect(QStringLiteral("blur"), true);
            }
            restore.writeEntry("glassEnabledByDock", false);
            ownrc->sync();
        }
        refreshEffects();
        return;
    }

    if (!m_glassLoaded && !restore.readEntry("glassEnabledByDock", false)) {
        restore.writeEntry("glassEnabledByDock", true);
        restore.writeEntry("blurWasEnabled", m_blurLoaded);
        ownrc->sync();
    }

    KConfigGroup glass = kwinrc->group(GlassConfigGroup);

    // Only glass the dock (and its popups) unless the user configured the effect
    // for other windows themselves: merge rather than overwrite their class list.
    const bool configuredBefore = glass.hasKey("WindowClasses") || glass.hasKey("BlurMatching");
    QStringList classes = glass.readEntry("WindowClasses", QString()).split(QLatin1Char('\n'), Qt::SkipEmptyParts);
    const bool whitelist = configuredBefore ? glass.readEntry("BlurMatching", false) : true;
    if (whitelist) {
        if (!classes.contains(DockWindowClass)) {
            classes.append(DockWindowClass);
        }
        glass.writeEntry("BlurMatching", true);
        glass.writeEntry("BlurNonMatching", false);
    } else {
        classes.removeAll(DockWindowClass);
    }
    glass.writeEntry("WindowClasses", classes.join(QLatin1Char('\n')));

    const auto num = [&params](const char *key, double def) {
        return params.value(QString::fromLatin1(key), def).toDouble();
    };
    glass.writeEntry("RefractionStrength", num("refraction", 10));
    glass.writeEntry("RefractionEdgeSize", num("edgeSize", 2));
    glass.writeEntry("RefractionRGBFringing", num("fringing", 3));
    glass.writeEntry("RefractionNormalPow", 2.0);
    glass.writeEntry("RefractionExcludeDocks", false);
    glass.writeEntry("RefractionExcludeMenus", false);
    glass.writeEntry("RefractionExcludeTooltips", false);
    glass.writeEntry("DockBlurStrength", qRound(num("blur", 4)));
    glass.writeEntry("BlurStrength", qRound(num("blur", 4)));
    glass.writeEntry("DockCornerRadius", num("dockRadius", 28));
    glass.writeEntry("MenuCornerRadius", num("menuRadius", 12));
    glass.writeEntry("EdgeLighting", params.value(QStringLiteral("edgeLighting"), true).toBool());
    // "Exclude docks" in the effect's terms. The effect lights the edges of the
    // bounding box of the whole blur region, so on the dock it drew a thick white
    // band that vanished whenever the name label joined the region (on hover).
    // Keep it for menus and previews only.
    glass.writeEntry("EdgeLightingDock", true);
    glass.writeEntry("ExcludeDocks", true);      // no tint from the effect: MacDock tints itself
    glass.writeEntry("BlurDocks", false);        // the dock declares its own blur region
    kwinrc->sync();

    if (m_blurLoaded) {
        setKWinEffect(QStringLiteral("blur"), false); // the Glass effect replaces Blur
    }
    if (!m_glassLoaded) {
        setKWinEffect(GlassEffectId, true);
    }
    QDBusMessage msg = QDBusMessage::createMethodCall(KWinService, EffectsPath, EffectsIface, QStringLiteral("reconfigureEffect"));
    msg << GlassEffectId;
    QDBusConnection::sessionBus().call(msg, QDBus::Block, 3000);
    refreshEffects();
}

bool DockSystem::aurHelperAvailable() const
{
    return !QStandardPaths::findExecutable(QStringLiteral("yay")).isEmpty() || !QStandardPaths::findExecutable(QStringLiteral("paru")).isEmpty();
}

void DockSystem::installLiquidGlass()
{
    const QString helper = !QStandardPaths::findExecutable(QStringLiteral("paru")).isEmpty() ? QStringLiteral("paru") : QStringLiteral("yay");
    // Runs in the user's terminal so they see (and authorize) exactly what is installed.
    const QString command = QStringLiteral("sh -c '%1 -S --needed kwin-effects-glass-git; echo; echo \"Done. Return to Dock Settings.\"; read -r _'").arg(helper);
    auto *job = new KTerminalLauncherJob(command);
    withActivationToken(QString(), [job](const QByteArray &token) {
        if (!token.isEmpty()) {
            job->setStartupId(token);
        }
        job->start();
    });
}

void DockSystem::openLiquidGlassHomepage()
{
    openUrl(QUrl(QStringLiteral("https://github.com/4v3ngR/kwin-effects-glass")));
}

// ---------------------------------------------------------------- macOS icons

void DockSystem::refreshIconThemes()
{
    // Community icon sets modelled on macOS (we never ship Apple's own artwork).
    static const QRegularExpression macLike(QStringLiteral("^(MacTahoe|WhiteSur|McMojave|McSur|Cupertino|Mkos-Big-Sur|BigSur|Monterey|Ventura|Sonoma|Sequoia|macOS)"),
                                            QRegularExpression::CaseInsensitiveOption);
    QStringList dirs = QStandardPaths::locateAll(QStandardPaths::GenericDataLocation, QStringLiteral("icons"), QStandardPaths::LocateDirectory);
    dirs.prepend(QDir::homePath() + QStringLiteral("/.icons"));

    QStringList found;
    for (const QString &dir : std::as_const(dirs)) {
        const QStringList entries = QDir(dir).entryList(QDir::Dirs | QDir::NoDotAndDotDot);
        for (const QString &name : entries) {
            if (found.contains(name) || !macLike.match(name).hasMatch()) {
                continue;
            }
            const QString index = dir + QLatin1Char('/') + name + QStringLiteral("/index.theme");
            if (!QFileInfo::exists(index)) {
                continue;
            }
            // Cursor themes have an index.theme too, but no icon directories.
            const KConfigGroup theme(KSharedConfig::openConfig(index, KConfig::SimpleConfig), QStringLiteral("Icon Theme"));
            if (theme.readEntry("Directories", QString()).isEmpty()) {
                continue;
            }
            found.append(name);
        }
    }
    // Newest look first (MacTahoe = macOS 26), and each family's plain variant before -dark/-light.
    const auto rank = [](const QString &name) {
        const int family = name.startsWith(QLatin1String("MacTahoe"), Qt::CaseInsensitive) ? 0
            : name.startsWith(QLatin1String("WhiteSur"), Qt::CaseInsensitive)              ? 1
                                                                                            : 2;
        return family * 10 + (name.contains(QLatin1Char('-')) ? 1 : 0);
    };
    std::sort(found.begin(), found.end(), [&rank](const QString &a, const QString &b) {
        const int ra = rank(a), rb = rank(b);
        return ra != rb ? ra < rb : a.compare(b, Qt::CaseInsensitive) < 0;
    });
    if (found != m_macIconThemes) {
        m_macIconThemes = found;
        Q_EMIT macIconThemesChanged();
        updateIconTheme();
    }
}

void DockSystem::updateIconTheme()
{
    const auto *settings = DockSettings::instance();
    QString wanted;
    if (settings->property("macIcons").toBool() && !m_macIconThemes.isEmpty()) {
        const QString chosen = settings->property("macIconTheme").toString();
        wanted = m_macIconThemes.contains(chosen) ? chosen : m_macIconThemes.first();
    }
    if (wanted == m_iconTheme && QIcon::themeName() == (wanted.isEmpty() ? m_systemIconTheme : wanted)) {
        return;
    }
    m_iconTheme = wanted;
    if (wanted.isEmpty()) {
        QIcon::setFallbackThemeName(m_systemFallbackTheme);
        QIcon::setThemeName(m_systemIconTheme);
    } else {
        // Apps the macOS set has no icon for keep the user's usual icon.
        QIcon::setFallbackThemeName(m_systemIconTheme);
        QIcon::setThemeName(wanted);
    }
    Q_EMIT iconThemeChanged();
}

QVariant DockSystem::themedIcon(const QVariant &source, const QString &appKey, const QString &appName) const
{
    if (!m_customIcons.isEmpty() && DockSettings::instance()->property("customIcons").toBool()) {
        QStringList names;
        if (!appKey.isEmpty()) {
            names << appKey;
            const qsizetype dot = appKey.lastIndexOf(QLatin1Char('.'));
            if (dot > 0 && dot < appKey.size() - 1) {
                names << appKey.mid(dot + 1); // org.kde.konsole -> konsole
            }
        }
        if (source.typeId() == QMetaType::QString) {
            const QString name = source.toString();
            if (!name.contains(QLatin1Char('/')) && !name.contains(QLatin1Char(':'))) {
                names << name;
            }
        } else if (source.canConvert<QIcon>()) {
            names << source.value<QIcon>().name();
        }
        names << appName;
        const QString path = customIconPath(names);
        if (!path.isEmpty()) {
            auto it = m_customIconCache.constFind(path);
            if (it == m_customIconCache.constEnd()) {
                // QIcon reads every size stored in an .icns/.ico, so it stays sharp when magnified.
                it = m_customIconCache.insert(path, QIcon(path));
            }
            if (!it->isNull()) {
                return QVariant::fromValue(*it);
            }
        }
    }

    if (m_iconTheme.isEmpty() || source.typeId() != QMetaType::QString) {
        return source;
    }
    const QString name = source.toString();
    if (name.isEmpty() || name.contains(QLatin1Char('/')) || name.contains(QLatin1Char(':'))) {
        return source; // a path or URL, not a theme icon name
    }
    const QIcon icon = QIcon::fromTheme(name);
    return icon.isNull() ? source : QVariant::fromValue(icon);
}

void DockSystem::installMacIcons()
{
    const QString helper = !QStandardPaths::findExecutable(QStringLiteral("paru")).isEmpty() ? QStringLiteral("paru") : QStringLiteral("yay");
    // Runs in the user's terminal so they see (and authorize) exactly what is installed.
    const QString command = QStringLiteral("sh -c '%1 -S --needed %2; echo; echo \"Done. Return to Dock Settings.\"; read -r _'").arg(helper, MacIconsPackage);
    auto *job = new KTerminalLauncherJob(command);
    withActivationToken(QString(), [job](const QByteArray &token) {
        if (!token.isEmpty()) {
            job->setStartupId(token);
        }
        job->start();
    });
}

void DockSystem::openMacIconsHomepage()
{
    openUrl(QUrl(QStringLiteral("https://github.com/vinceliuice/MacTahoe-icon-theme")));
}

// ---------------------------------------------------------------- the user's own icons

namespace
{
// Image formats Qt reads here (.icns via qt6-imageformats).
const QStringList CustomIconSuffixes = {QStringLiteral("icns"), QStringLiteral("png"),  QStringLiteral("svg"),  QStringLiteral("svgz"),
                                        QStringLiteral("webp"), QStringLiteral("ico"),  QStringLiteral("jpg"),  QStringLiteral("jpeg")};
}

QString DockSystem::customIconsFolder() const
{
    return QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation) + QStringLiteral("/macdock/icons");
}

void DockSystem::refreshCustomIcons()
{
    QHash<QString, QString> found;
    const QFileInfoList files = QDir(customIconsFolder()).entryInfoList(QDir::Files | QDir::Readable, QDir::Name);
    for (const QFileInfo &file : files) {
        const int rank = CustomIconSuffixes.indexOf(file.suffix().toLower());
        if (rank < 0) {
            continue;
        }
        // Several files with one name: the earlier format in the list wins (.icns before .png...).
        const QString key = file.completeBaseName().toLower();
        const auto existing = found.constFind(key);
        if (existing != found.constEnd() && CustomIconSuffixes.indexOf(QFileInfo(*existing).suffix().toLower()) <= rank) {
            continue;
        }
        found.insert(key, file.absoluteFilePath());
    }
    m_customIconCache.clear(); // a file may have been replaced under the same name
    const bool countChanged = found.size() != m_customIcons.size();
    m_customIcons = found;
    if (countChanged) {
        Q_EMIT customIconsChanged();
    }
    Q_EMIT iconThemeChanged();
}

QString DockSystem::customIconPath(const QStringList &names) const
{
    for (const QString &name : names) {
        if (!name.isEmpty()) {
            const QString path = m_customIcons.value(name.toLower());
            if (!path.isEmpty()) {
                return path;
            }
        }
    }
    return {};
}

QStringList DockSystem::customIconFiles(const QString &appKey) const
{
    QStringList paths;
    if (appKey.isEmpty()) {
        return paths;
    }
    const QFileInfoList files = QDir(customIconsFolder()).entryInfoList(QDir::Files);
    for (const QFileInfo &file : files) {
        if (file.completeBaseName().compare(appKey, Qt::CaseInsensitive) == 0 && CustomIconSuffixes.contains(file.suffix().toLower())) {
            paths << file.absoluteFilePath();
        }
    }
    return paths;
}

void DockSystem::openCustomIconsFolder()
{
    QDir().mkpath(customIconsFolder());
    openUrl(QUrl::fromLocalFile(customIconsFolder()));
}

bool DockSystem::hasCustomIcon(const QString &appKey) const
{
    return !appKey.isEmpty() && m_customIcons.contains(appKey.toLower());
}

void DockSystem::resetCustomIcon(const QString &appKey)
{
    for (const QString &path : customIconFiles(appKey)) {
        QFile::moveToTrash(path);
    }
    refreshCustomIcons();
}

void DockSystem::chooseCustomIcon(const QString &appKey)
{
    if (appKey.isEmpty() || appKey.contains(QLatin1Char('/'))) {
        return;
    }
    QStringList patterns;
    for (const QString &suffix : CustomIconSuffixes) {
        patterns << QStringLiteral("*.") + suffix;
    }
    auto *dialog = new QFileDialog(nullptr, QStringLiteral("Choose an Icon"), QDir::homePath(),
                                   QStringLiteral("Icons (%1)").arg(patterns.join(QLatin1Char(' '))));
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    dialog->setFileMode(QFileDialog::ExistingFile);
    connect(dialog, &QFileDialog::fileSelected, this, [this, appKey](const QString &source) {
        const QString folder = customIconsFolder();
        QDir().mkpath(folder);
        const QString target = folder + QLatin1Char('/') + appKey + QLatin1Char('.') + QFileInfo(source).suffix().toLower();
        if (QFileInfo(source).absoluteFilePath() == QFileInfo(target).absoluteFilePath()) {
            return;
        }
        // Copy next to the old icon first, so a failed copy keeps it.
        const QString temp = target + QStringLiteral(".part");
        QFile::remove(temp);
        if (!QFile::copy(source, temp)) {
            return;
        }
        for (const QString &old : customIconFiles(appKey)) {
            QFile::moveToTrash(old); // recoverable, in case it was the user's only copy
        }
        QFile::rename(temp, target);
        if (!DockSettings::instance()->property("customIcons").toBool()) {
            DockSettings::instance()->setProperty("customIcons", true); // picking one means "use it"
        }
        refreshCustomIcons();
    });

    withActivationToken(QString(), [dialog = QPointer<QFileDialog>(dialog)](const QByteArray &token) {
        if (!dialog) {
            return;
        }
        if (!token.isEmpty()) {
            KWindowSystem::setCurrentXdgActivationToken(QString::fromUtf8(token));
        }
        dialog->show();
        dialog->raise();
        dialog->activateWindow();
    });
}

// ---------------------------------------------------------------- Meta key

void DockSystem::onGlobalShortcutPressed(const QString &component, const QString &shortcut, qlonglong)
{
    // Plasma 6 binds a lone Meta tap to plasmashell's "Activate Application
    // Launcher" global shortcut. Listening (rather than stealing the key) keeps
    // the launcher working and shows the dock alongside it, like Windows.
    if (component == QLatin1String("plasmashell") && shortcut == QLatin1String("activate application launcher")) {
        Q_EMIT metaKeyTapped();
    }
}

void DockSystem::cleanupLegacyMetaShortcut()
{
    KSharedConfig::Ptr kwinrc = KSharedConfig::openConfig(QStringLiteral("kwinrc"), KConfig::NoGlobals);
    KConfigGroup group = kwinrc->group(QStringLiteral("ModifierOnlyShortcuts"));
    const QString ours = QStringLiteral("macdock.macdock,/MacDock,org.macdock.Dock,MetaKeyPressed");
    if (group.readEntry("Meta", QString()) != ours) {
        return;
    }
    KSharedConfig::Ptr ownrc = KSharedConfig::openConfig(QStringLiteral("macdockrc"), KConfig::SimpleConfig);
    const QString previous = ownrc->group(QStringLiteral("Restore")).readEntry("metaShortcut", QString());
    if (previous.isEmpty() || previous == QLatin1String("__default__")) {
        group.deleteEntry("Meta");
    } else {
        group.writeEntry("Meta", previous);
    }
    if (group.keyList().isEmpty()) {
        group.deleteGroup();
    }
    kwinrc->sync();
    ownrc->group(QStringLiteral("Restore")).deleteEntry("metaShortcut");
    ownrc->sync();
    reconfigureKWin();
}

// ---------------------------------------------------------------- Meta key takeover

namespace
{
const QString PlasmaComponent = QStringLiteral("plasmashell");
const QString PlasmaLauncherAction = QStringLiteral("activate application launcher");

bool isBareMeta(const QKeySequence &seq)
{
    return seq.count() == 1 && seq[0].key() == Qt::Key_Meta;
}
}

QString DockSystem::findExecutable(const QString &name) const
{
    return QStandardPaths::findExecutable(name);
}

bool DockSystem::ownsMetaKey() const
{
    const QList<QKeySequence> keys = KGlobalAccel::self()->shortcut(m_metaAction);
    return std::any_of(keys.cbegin(), keys.cend(), isBareMeta);
}

void DockSystem::setMetaLauncherCommand(const QString &command)
{
    m_launcherCommand = command.trimmed();
    takeMetaKey(!m_launcherCommand.isEmpty());
}

void DockSystem::releaseMetaKey()
{
    takeMetaKey(false);
}

void DockSystem::takeMetaKey(bool take)
{
    KGlobalAccel *accel = KGlobalAccel::self();
    KSharedConfig::Ptr ownrc = KSharedConfig::openConfig(QStringLiteral("macdockrc"), KConfig::SimpleConfig);
    KConfigGroup restore = ownrc->group(QStringLiteral("Restore"));

    if (take) {
        if (ownsMetaKey()) {
            return;
        }
        // Remember Plasma's launcher keys so they can be given back exactly.
        const QList<QKeySequence> plasmaKeys = accel->globalShortcut(PlasmaComponent, PlasmaLauncherAction);
        QKeySequence meta(Qt::Key_Meta);
        QStringList saved;
        for (const QKeySequence &k : plasmaKeys) {
            saved << k.toString(QKeySequence::PortableText);
            if (isBareMeta(k)) {
                meta = k;
            }
        }
        if (!saved.isEmpty()) {
            restore.writeEntry("launcherKeys", saved);
            ownrc->sync();
        }
        KGlobalAccel::stealShortcutSystemwide(meta);
        accel->setShortcut(m_metaAction, {meta}, KGlobalAccel::NoAutoloading);
        return;
    }

    if (!ownsMetaKey()) {
        return;
    }
    accel->setShortcut(m_metaAction, {}, KGlobalAccel::NoAutoloading);

    QList<QKeySequence> keys;
    const QStringList saved = restore.readEntry("launcherKeys", QStringList());
    for (const QString &k : saved) {
        keys << QKeySequence::fromString(k, QKeySequence::PortableText);
    }
    if (keys.isEmpty()) {
        keys = {QKeySequence(Qt::Key_Meta), QKeySequence(Qt::ALT | Qt::Key_F1)};
    }
    const QStringList actionId{PlasmaComponent, PlasmaLauncherAction, PlasmaComponent, QStringLiteral("Activate Application Launcher")};
    QDBusMessage msg = QDBusMessage::createMethodCall(QStringLiteral("org.kde.kglobalaccel"), QStringLiteral("/kglobalaccel"),
                                                      QStringLiteral("org.kde.KGlobalAccel"), QStringLiteral("setForeignShortcutKeys"));
    msg << actionId << QVariant::fromValue(keys);
    QDBusConnection::sessionBus().call(msg, QDBus::Block, 3000);
}

void DockSystem::onMetaAction()
{
    if (!m_launcherCommand.isEmpty()) {
        const QString command = m_launcherCommand;
        withActivationToken(QString(), [command](const QByteArray &token) {
            auto *job = new KIO::CommandLauncherJob(command);
            if (!token.isEmpty()) {
                job->setStartupId(token);
            }
            job->start();
        });
    }
    Q_EMIT metaKeyTapped();
}
