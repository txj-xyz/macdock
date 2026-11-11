#pragma once

#include <QDBusContext>
#include <QHash>
#include <QObject>
#include <QQmlEngine>
#include <QVariantMap>

class QDBusServiceWatcher;

/**
 * Listens to the de-facto standard "com.canonical.Unity.LauncherEntry" D-Bus
 * signal that apps (Discord, Telegram, Thunderbird, Chromium downloads...)
 * use to publish badge counts, progress and urgency for their launcher.
 */
class LauncherEntries : public QObject, protected QDBusContext
{
    Q_OBJECT
    QML_ELEMENT
    QML_SINGLETON

    Q_PROPERTY(int revision READ revision NOTIFY changed)

public:
    static LauncherEntries *instance();
    static LauncherEntries *create(QQmlEngine *, QJSEngine *);

    int revision() const { return m_revision; }

    /// Returns {count, countVisible, progress, progressVisible, urgent} for an app key
    /// (lower-cased desktop file id without ".desktop").
    Q_INVOKABLE QVariantMap entry(const QString &key) const;

Q_SIGNALS:
    void changed();

private Q_SLOTS:
    void onUpdate(const QString &appUri, const QVariantMap &properties);

private:
    explicit LauncherEntries(QObject *parent = nullptr);
    static QString keyFromUri(const QString &uri);

    QHash<QString, QVariantMap> m_entries;
    QHash<QString, QString> m_senderForKey;
    QDBusServiceWatcher *m_watcher = nullptr;
    int m_revision = 0;
};
