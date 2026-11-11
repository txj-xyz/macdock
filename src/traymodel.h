#pragma once

#include <QAbstractListModel>
#include <QDBusArgument>
#include <QDBusContext>
#include <QDBusMessage>
#include <QHash>
#include <QIcon>
#include <QQmlEngine>
#include <QTimer>

class QDBusServiceWatcher;

/**
 * "Background apps": a StatusNotifierItem host (the system tray protocol used by
 * Discord, Steam, KDE Connect, Sunshine...). Every D-Bus call is asynchronous
 * with a short timeout so one unresponsive app can never stall the dock.
 * Menus are read over com.canonical.dbusmenu and handed to QML as plain data,
 * so they render as the dock's own glass menus.
 */
class TrayModel : public QAbstractListModel, protected QDBusContext
{
    Q_OBJECT
    QML_ELEMENT

    Q_PROPERTY(bool active READ active WRITE setActive NOTIFY activeChanged)
    Q_PROPERTY(int count READ count NOTIFY countChanged)
    /// Tray ids (the item's "Id", stable across sessions) the user chose to hide.
    Q_PROPERTY(QStringList hiddenIds READ hiddenIds WRITE setHiddenIds NOTIFY hiddenIdsChanged)

public:
    enum Roles {
        KeyRole = Qt::UserRole + 1,
        ItemIdRole,
        TitleRole,
        IconRole,
        StatusRole,
        NeedsAttentionRole,
        ItemIsMenuRole,
        HasMenuRole,
    };

    explicit TrayModel(QObject *parent = nullptr);
    ~TrayModel() override;

    bool active() const { return m_active; }
    void setActive(bool active);
    int count() const { return m_visible.size(); }
    QStringList hiddenIds() const { return m_hiddenIds; }
    void setHiddenIds(const QStringList &ids);

    /// Every known item, hidden or not: [{itemId, title, icon}] for the settings page.
    Q_INVOKABLE QVariantList allItems() const;

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    Q_INVOKABLE void activate(const QString &key, int x, int y);
    Q_INVOKABLE void secondaryActivate(const QString &key, int x, int y);
    Q_INVOKABLE void scroll(const QString &key, int delta, bool horizontal);
    /// Fetches the item's menu; answers with menuReady(), or asks the app to show
    /// its own menu (ContextMenu) when it doesn't export one.
    Q_INVOKABLE void requestMenu(const QString &key, int x, int y);
    Q_INVOKABLE void menuEvent(const QString &key, int id);

Q_SIGNALS:
    void activeChanged();
    void countChanged();
    void hiddenIdsChanged();
    void itemsChanged();
    void menuReady(const QString &key, const QVariantList &entries);

private Q_SLOTS:
    void onItemRegistered(const QString &item);
    void onItemUnregistered(const QString &item);
    void onItemChanged();

private:
    struct Item {
        QString key;     // as registered with the watcher
        QString service;
        QString path;
        QString iface = QStringLiteral("org.kde.StatusNotifierItem");
        QString id;
        QString title;
        QString toolTip;
        QString status = QStringLiteral("Active");
        QIcon icon;
        QIcon attentionIcon;
        QString menuPath;
        bool itemIsMenu = false;
        bool loaded = false;
    };

    void start();
    void stop();
    void addItem(const QString &key);
    void removeItem(const QString &key);
    void fetch(const QString &key);
    void applyProperties(Item &item, const QVariantMap &props);
    void rebuildVisible();
    Item *item(const QString &key);
    QDBusMessage itemCall(const Item &item, const QString &method) const;
    QIcon iconFrom(const QVariantMap &props, const QString &nameKey, const QString &pixmapKey, const QString &themePath) const;
    static QIcon iconFromPixmaps(const QDBusArgument &arg);
    static QVariantList parseMenu(const QDBusArgument &arg);

    bool m_active = false;
    bool m_started = false;
    QString m_hostName;
    QHash<QString, Item> m_items;
    QStringList m_order;   // registration order
    QStringList m_visible; // keys shown (non-passive, loaded, not hidden)
    QStringList m_hiddenIds;
    QHash<QString, QTimer *> m_refetch;
    QDBusServiceWatcher *m_watcherWatcher = nullptr;
};
