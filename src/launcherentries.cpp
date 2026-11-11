#include "launcherentries.h"

#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusServiceWatcher>

LauncherEntries *LauncherEntries::instance()
{
    static LauncherEntries *s_instance = new LauncherEntries();
    return s_instance;
}

LauncherEntries *LauncherEntries::create(QQmlEngine *, QJSEngine *)
{
    auto *s = instance();
    QJSEngine::setObjectOwnership(s, QJSEngine::CppOwnership);
    return s;
}

LauncherEntries::LauncherEntries(QObject *parent)
    : QObject(parent)
{
    QDBusConnection bus = QDBusConnection::sessionBus();
    bus.connect(QString(), QString(), QStringLiteral("com.canonical.Unity.LauncherEntry"), QStringLiteral("Update"), this,
                SLOT(onUpdate(QString, QVariantMap)));

    // Some toolkits only emit badges when a "Unity" launcher is present on the bus.
    // Plasma may already own the name; failing to register is harmless.
    if (bus.interface() && !bus.interface()->isServiceRegistered(QStringLiteral("com.canonical.Unity"))) {
        bus.registerService(QStringLiteral("com.canonical.Unity"));
    }

    m_watcher = new QDBusServiceWatcher(this);
    m_watcher->setConnection(bus);
    m_watcher->setWatchMode(QDBusServiceWatcher::WatchForUnregistration);
    connect(m_watcher, &QDBusServiceWatcher::serviceUnregistered, this, [this](const QString &service) {
        bool any = false;
        for (auto it = m_senderForKey.begin(); it != m_senderForKey.end();) {
            if (it.value() == service) {
                m_entries.remove(it.key());
                it = m_senderForKey.erase(it);
                any = true;
            } else {
                ++it;
            }
        }
        m_watcher->removeWatchedService(service);
        if (any) {
            ++m_revision;
            Q_EMIT changed();
        }
    });
}

QString LauncherEntries::keyFromUri(const QString &uri)
{
    QString key = uri;
    if (key.startsWith(QLatin1String("application://"))) {
        key = key.mid(14);
    }
    key = key.toLower();
    if (key.endsWith(QLatin1String(".desktop"))) {
        key.chop(8);
    }
    return key;
}

void LauncherEntries::onUpdate(const QString &appUri, const QVariantMap &properties)
{
    const QString key = keyFromUri(appUri);
    if (key.isEmpty()) {
        return;
    }
    QVariantMap &entry = m_entries[key];
    bool changed = false;
    for (auto it = properties.cbegin(); it != properties.cend(); ++it) {
        if (entry.value(it.key()) != it.value()) {
            entry.insert(it.key(), it.value());
            changed = true;
        }
    }

    // Remember the sender so we can clear badges when the app exits.
    if (calledFromDBus()) {
        const QString sender = message().service();
        if (!sender.isEmpty() && m_senderForKey.value(key) != sender) {
            m_senderForKey.insert(key, sender);
            m_watcher->addWatchedService(sender);
        }
    }

    if (changed) {
        ++m_revision;
        Q_EMIT this->changed();
    }
}

QVariantMap LauncherEntries::entry(const QString &key) const
{
    const QVariantMap e = m_entries.value(key.toLower());
    return {
        {QStringLiteral("count"), e.value(QStringLiteral("count"), 0).toLongLong()},
        {QStringLiteral("countVisible"), e.value(QStringLiteral("count-visible"), false).toBool()},
        {QStringLiteral("progress"), e.value(QStringLiteral("progress"), 0.0).toDouble()},
        {QStringLiteral("progressVisible"), e.value(QStringLiteral("progress-visible"), false).toBool()},
        {QStringLiteral("urgent"), e.value(QStringLiteral("urgent"), false).toBool()},
    };
}
