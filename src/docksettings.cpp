#include "docksettings.h"

#include <KConfigGroup>
#include <KService>
#include <QDir>
#include <QMetaProperty>
#include <QStandardPaths>

namespace
{
constexpr auto ConfigGroupName = "General";
}

DockSettings *DockSettings::instance()
{
    static DockSettings *s_instance = new DockSettings();
    return s_instance;
}

DockSettings *DockSettings::create(QQmlEngine *, QJSEngine *)
{
    auto *s = instance();
    QJSEngine::setObjectOwnership(s, QJSEngine::CppOwnership);
    return s;
}

DockSettings::DockSettings(QObject *parent)
    : QObject(parent)
    , m_config(KSharedConfig::openConfig(QStringLiteral("macdockrc"), KConfig::SimpleConfig))
{
    m_saveTimer.setSingleShot(true);
    m_saveTimer.setInterval(250);
    connect(&m_saveTimer, &QTimer::timeout, this, &DockSettings::save);

    const QString downloads = QStandardPaths::writableLocation(QStandardPaths::DownloadLocation);
    if (!downloads.isEmpty() && QDir(downloads).exists()) {
        m_stacks = {downloads};
    }

    load();

    // Persist any property change.
    const QMetaObject *mo = metaObject();
    const QMetaMethod saveSlot = mo->method(mo->indexOfMethod("scheduleSave()"));
    for (int i = mo->propertyOffset(); i < mo->propertyCount(); ++i) {
        const QMetaProperty prop = mo->property(i);
        if (prop.hasNotifySignal()) {
            connect(this, prop.notifySignal(), this, saveSlot);
        }
    }
}

void DockSettings::load()
{
    m_loading = true;
    m_config->reparseConfiguration();
    const KConfigGroup group = m_config->group(QString::fromLatin1(ConfigGroupName));
    const QMetaObject *mo = metaObject();
    for (int i = mo->propertyOffset(); i < mo->propertyCount(); ++i) {
        const QMetaProperty prop = mo->property(i);
        const QString key = QString::fromLatin1(prop.name());
        if (!group.hasKey(key)) {
            continue;
        }
        const QVariant def = prop.read(this);
        QVariant value = group.readEntry(prop.name(), def);
        if (value.convert(def.metaType())) {
            prop.write(this, value);
        }
    }

    if (!group.hasKey("launchers")) {
        QStringList imported = importPlasmaLaunchers();
        m_launchers = imported.isEmpty() ? defaultLaunchers() : imported;
    }
    m_loading = false;
}

void DockSettings::scheduleSave()
{
    if (!m_loading) {
        m_saveTimer.start();
    }
}

void DockSettings::save()
{
    KConfigGroup group = m_config->group(QString::fromLatin1(ConfigGroupName));
    const QMetaObject *mo = metaObject();
    for (int i = mo->propertyOffset(); i < mo->propertyCount(); ++i) {
        const QMetaProperty prop = mo->property(i);
        group.writeEntry(prop.name(), prop.read(this));
    }
    m_config->sync();
}

void DockSettings::sync()
{
    if (m_saveTimer.isActive()) {
        m_saveTimer.stop();
        save();
    }
}

void DockSettings::addStack(const QString &path)
{
    QString clean = QDir::cleanPath(path);
    if (clean.isEmpty() || m_stacks.contains(clean)) {
        return;
    }
    m_stacks.append(clean);
    Q_EMIT stacksChanged();
}

void DockSettings::removeStack(const QString &path)
{
    if (m_stacks.removeAll(QDir::cleanPath(path)) > 0) {
        Q_EMIT stacksChanged();
    }
}

void DockSettings::resetToDefaults()
{
    const QStringList launchers = m_launchers; // keep pinned apps
    m_config->deleteGroup(QString::fromLatin1(ConfigGroupName));
    m_config->sync();
    DockSettings defaults; // fresh object carries all default member values
    defaults.m_saveTimer.stop();
    const QMetaObject *mo = metaObject();
    for (int i = mo->propertyOffset(); i < mo->propertyCount(); ++i) {
        const QMetaProperty prop = mo->property(i);
        prop.write(this, prop.read(&defaults));
    }
    m_launchers = launchers;
    Q_EMIT launchersChanged();
    save();
}

QStringList DockSettings::importPlasmaLaunchers()
{
    // Carry over pinned apps from an existing Plasma "Icons-only Task Manager" / "Task Manager".
    KSharedConfig::Ptr appletsrc = KSharedConfig::openConfig(QStringLiteral("plasma-org.kde.plasma.desktop-appletsrc"), KConfig::SimpleConfig);
    const KConfigGroup containments = appletsrc->group(QStringLiteral("Containments"));
    for (const QString &containmentId : containments.groupList()) {
        const KConfigGroup applets = containments.group(containmentId).group(QStringLiteral("Applets"));
        for (const QString &appletId : applets.groupList()) {
            const KConfigGroup applet = applets.group(appletId);
            const QString plugin = applet.readEntry("plugin", QString());
            if (plugin != QLatin1String("org.kde.plasma.icontasks") && plugin != QLatin1String("org.kde.plasma.taskmanager")) {
                continue;
            }
            const QStringList launchers =
                applet.group(QStringLiteral("Configuration")).group(QStringLiteral("General")).readEntry("launchers", QStringList());
            if (!launchers.isEmpty()) {
                return launchers;
            }
        }
    }
    return {};
}

QStringList DockSettings::defaultLaunchers()
{
    QStringList result{QStringLiteral("preferred://filemanager"), QStringLiteral("preferred://browser")};
    const QStringList candidates{
        QStringLiteral("org.kde.konsole"),
        QStringLiteral("org.kde.kate"),
        QStringLiteral("org.kde.discover"),
        QStringLiteral("systemsettings"),
    };
    for (const QString &name : candidates) {
        if (KService::Ptr service = KService::serviceByDesktopName(name)) {
            result.append(QStringLiteral("applications:") + service->storageId());
        }
    }
    return result;
}

void DockSettings::setAppHidden(const QString &key, bool hidden)
{
    if (key.isEmpty() || m_hiddenApps.contains(key) == hidden) {
        return;
    }
    hidden ? m_hiddenApps.append(key) : (void)m_hiddenApps.removeAll(key);
    Q_EMIT hiddenAppsChanged();
}

void DockSettings::setTrayItemHidden(const QString &id, bool hidden)
{
    if (id.isEmpty() || m_hiddenTrayItems.contains(id) == hidden) {
        return;
    }
    hidden ? m_hiddenTrayItems.append(id) : (void)m_hiddenTrayItems.removeAll(id);
    Q_EMIT hiddenTrayItemsChanged();
}
