#include "traymodel.h"
#include "docksystem.h"

#include <KWaylandExtras>
#include <KWindowSystem>
#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusServiceWatcher>
#include <QDBusVariant>
#include <QDateTime>
#include <QDirIterator>
#include <QFileInfo>
#include <QImage>
#include <QPixmap>
#include <QtEndian>

namespace
{
const QString WatcherService = QStringLiteral("org.kde.StatusNotifierWatcher");
const QString WatcherPath = QStringLiteral("/StatusNotifierWatcher");
const QString WatcherIface = QStringLiteral("org.kde.StatusNotifierWatcher");
const QString PropertiesIface = QStringLiteral("org.freedesktop.DBus.Properties");
const QString MenuIface = QStringLiteral("com.canonical.dbusmenu");
constexpr int CallTimeoutMs = 3000;

QString cleanLabel(QString label)
{
    // dbusmenu mnemonics: "_File" -> "File", "__" -> "_"
    label.replace(QLatin1String("__"), QStringLiteral("\x01"));
    label.remove(QLatin1Char('_'));
    label.replace(QStringLiteral("\x01"), QStringLiteral("_"));
    return label;
}
}

TrayModel::TrayModel(QObject *parent)
    : QAbstractListModel(parent)
    , m_hostName(QStringLiteral("org.kde.StatusNotifierHost-%1-macdock").arg(QCoreApplication::applicationPid()))
{
}

TrayModel::~TrayModel()
{
    stop();
}

void TrayModel::setActive(bool active)
{
    if (m_active == active) {
        return;
    }
    m_active = active;
    active ? start() : stop();
    Q_EMIT activeChanged();
}

void TrayModel::start()
{
    if (m_started) {
        return;
    }
    m_started = true;
    QDBusConnection bus = QDBusConnection::sessionBus();
    bus.registerService(m_hostName);

    bus.connect(WatcherService, WatcherPath, WatcherIface, QStringLiteral("StatusNotifierItemRegistered"), this,
                SLOT(onItemRegistered(QString)));
    bus.connect(WatcherService, WatcherPath, WatcherIface, QStringLiteral("StatusNotifierItemUnregistered"), this,
                SLOT(onItemUnregistered(QString)));

    auto init = [this] {
        QDBusConnection bus = QDBusConnection::sessionBus();
        QDBusMessage reg = QDBusMessage::createMethodCall(WatcherService, WatcherPath, WatcherIface, QStringLiteral("RegisterStatusNotifierHost"));
        reg << m_hostName;
        bus.asyncCall(reg, CallTimeoutMs);

        QDBusMessage get = QDBusMessage::createMethodCall(WatcherService, WatcherPath, PropertiesIface, QStringLiteral("Get"));
        get << WatcherIface << QStringLiteral("RegisteredStatusNotifierItems");
        auto *w = new QDBusPendingCallWatcher(bus.asyncCall(get, CallTimeoutMs), this);
        connect(w, &QDBusPendingCallWatcher::finished, this, [this](QDBusPendingCallWatcher *w) {
            w->deleteLater();
            const QDBusMessage reply = w->reply();
            if (reply.type() != QDBusMessage::ReplyMessage || reply.arguments().isEmpty()) {
                return;
            }
            const QStringList items = reply.arguments().first().value<QDBusVariant>().variant().toStringList();
            for (const QString &key : items) {
                addItem(key);
            }
        });
    };

    // The watcher lives in kded; pick up its (re)starts.
    m_watcherWatcher = new QDBusServiceWatcher(WatcherService, bus, QDBusServiceWatcher::WatchForRegistration, this);
    connect(m_watcherWatcher, &QDBusServiceWatcher::serviceRegistered, this, init);
    init();
}

void TrayModel::stop()
{
    if (!m_started) {
        return;
    }
    m_started = false;
    QDBusConnection bus = QDBusConnection::sessionBus();
    bus.disconnect(WatcherService, WatcherPath, WatcherIface, QStringLiteral("StatusNotifierItemRegistered"), this,
                   SLOT(onItemRegistered(QString)));
    bus.disconnect(WatcherService, WatcherPath, WatcherIface, QStringLiteral("StatusNotifierItemUnregistered"), this,
                   SLOT(onItemUnregistered(QString)));
    bus.unregisterService(m_hostName);
    delete m_watcherWatcher;
    m_watcherWatcher = nullptr;
    const QStringList keys = m_order;
    for (const QString &key : keys) {
        removeItem(key);
    }
}

void TrayModel::onItemRegistered(const QString &key)
{
    addItem(key);
}

void TrayModel::onItemUnregistered(const QString &key)
{
    removeItem(key);
}

TrayModel::Item *TrayModel::item(const QString &key)
{
    auto it = m_items.find(key);
    return it == m_items.end() ? nullptr : &it.value();
}

void TrayModel::addItem(const QString &key)
{
    if (m_items.contains(key) || key.isEmpty()) {
        return;
    }
    Item item;
    item.key = key;
    const int slash = key.indexOf(QLatin1Char('/'));
    item.service = slash > 0 ? key.left(slash) : key;
    item.path = slash > 0 ? key.mid(slash) : QStringLiteral("/StatusNotifierItem");
    m_items.insert(key, item);
    m_order.append(key);

    // Property-change signals: re-read the item (debounced).
    QDBusConnection bus = QDBusConnection::sessionBus();
    for (const char *sig : {"NewIcon", "NewAttentionIcon", "NewOverlayIcon", "NewTitle", "NewToolTip", "NewMenu"}) {
        bus.connect(item.service, item.path, item.iface, QString::fromLatin1(sig), this, SLOT(onItemChanged()));
    }
    bus.connect(item.service, item.path, item.iface, QStringLiteral("NewStatus"), this, SLOT(onItemChanged()));

    auto *timer = new QTimer(this);
    timer->setSingleShot(true);
    timer->setInterval(120);
    connect(timer, &QTimer::timeout, this, [this, key] {
        fetch(key);
    });
    m_refetch.insert(key, timer);
    fetch(key);
}

void TrayModel::removeItem(const QString &key)
{
    if (!m_items.contains(key)) {
        return;
    }
    const Item item = m_items.take(key);
    m_order.removeAll(key);
    if (QTimer *t = m_refetch.take(key)) {
        t->deleteLater();
    }
    QDBusConnection bus = QDBusConnection::sessionBus();
    for (const char *sig : {"NewIcon", "NewAttentionIcon", "NewOverlayIcon", "NewTitle", "NewToolTip", "NewMenu", "NewStatus"}) {
        bus.disconnect(item.service, item.path, item.iface, QString::fromLatin1(sig), this, SLOT(onItemChanged()));
    }
    rebuildVisible();
    Q_EMIT itemsChanged();
}

void TrayModel::onItemChanged()
{
    // Signals arrive from the item's unique bus name; match on owner + path.
    const QDBusMessage msg = QDBusContext::calledFromDBus() ? message() : QDBusMessage();
    const QString sender = msg.service();
    const QString path = msg.path();
    QDBusConnectionInterface *bus = QDBusConnection::sessionBus().interface();
    for (const Item &item : std::as_const(m_items)) {
        if (item.path != path) {
            continue;
        }
        if (item.service == sender || (bus && bus->serviceOwner(item.service).value() == sender)) {
            if (QTimer *t = m_refetch.value(item.key)) {
                t->start();
            }
        }
    }
}

QDBusMessage TrayModel::itemCall(const Item &item, const QString &method) const
{
    return QDBusMessage::createMethodCall(item.service, item.path, item.iface, method);
}

void TrayModel::fetch(const QString &key)
{
    Item *it = item(key);
    if (!it) {
        return;
    }
    QDBusMessage msg = QDBusMessage::createMethodCall(it->service, it->path, PropertiesIface, QStringLiteral("GetAll"));
    msg << it->iface;
    auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(msg, CallTimeoutMs), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this, key](QDBusPendingCallWatcher *w) {
        w->deleteLater();
        Item *it = item(key);
        if (!it) {
            return;
        }
        const QDBusMessage reply = w->reply();
        if (reply.type() != QDBusMessage::ReplyMessage || reply.arguments().isEmpty()) {
            // Some implementations use the freedesktop interface name.
            if (it->iface == QLatin1String("org.kde.StatusNotifierItem")) {
                it->iface = QStringLiteral("org.freedesktop.StatusNotifierItem");
                fetch(key);
            }
            return;
        }
        const QVariantMap props = qdbus_cast<QVariantMap>(reply.arguments().first());
        applyProperties(*it, props);
        it->loaded = true;
        rebuildVisible();
        Q_EMIT itemsChanged();
        const int row = m_visible.indexOf(key);
        if (row >= 0) {
            Q_EMIT dataChanged(index(row), index(row));
        }
    });
}

void TrayModel::applyProperties(Item &item, const QVariantMap &props)
{
    item.id = props.value(QStringLiteral("Id")).toString();
    item.title = props.value(QStringLiteral("Title")).toString();
    item.status = props.value(QStringLiteral("Status"), QStringLiteral("Active")).toString();
    item.itemIsMenu = props.value(QStringLiteral("ItemIsMenu")).toBool();
    item.menuPath = props.value(QStringLiteral("Menu")).value<QDBusObjectPath>().path();
    if (item.menuPath == QLatin1String("/NO_DBUSMENU")) {
        item.menuPath.clear();
    }

    // ToolTip: (sa(iiay)ss) -> icon name, pixmaps, title, description
    item.toolTip.clear();
    const QVariant tip = props.value(QStringLiteral("ToolTip"));
    if (tip.canConvert<QDBusArgument>()) {
        const QDBusArgument arg = tip.value<QDBusArgument>();
        if (arg.currentType() == QDBusArgument::StructureType) {
            QString iconName, title, description;
            arg.beginStructure();
            arg >> iconName;
            arg.beginArray();
            while (!arg.atEnd()) {
                int w, h;
                QByteArray bytes;
                arg.beginStructure();
                arg >> w >> h >> bytes;
                arg.endStructure();
            }
            arg.endArray();
            arg >> title >> description;
            arg.endStructure();
            item.toolTip = title;
        }
    }

    const QString themePath = props.value(QStringLiteral("IconThemePath")).toString();
    item.icon = iconFrom(props, QStringLiteral("IconName"), QStringLiteral("IconPixmap"), themePath);
    item.attentionIcon = iconFrom(props, QStringLiteral("AttentionIconName"), QStringLiteral("AttentionIconPixmap"), themePath);
}

QIcon TrayModel::iconFrom(const QVariantMap &props, const QString &nameKey, const QString &pixmapKey, const QString &themePath) const
{
    const QString name = props.value(nameKey).toString();
    if (!name.isEmpty()) {
        if (QFileInfo(name).isAbsolute() && QFileInfo::exists(name)) {
            return QIcon(name);
        }
        if (!themePath.isEmpty()) {
            // App-provided icon directory (not part of the global theme).
            QDirIterator it(themePath, {name + QStringLiteral(".svg"), name + QStringLiteral(".png"), name + QStringLiteral(".xpm")},
                            QDir::Files, QDirIterator::Subdirectories);
            QIcon icon;
            while (it.hasNext()) {
                icon.addFile(it.next());
            }
            if (!icon.isNull()) {
                return icon;
            }
        }
        if (QIcon::hasThemeIcon(name)) {
            return QIcon::fromTheme(name);
        }
    }
    const QVariant pix = props.value(pixmapKey);
    if (pix.canConvert<QDBusArgument>()) {
        const QIcon icon = iconFromPixmaps(pix.value<QDBusArgument>());
        if (!icon.isNull()) {
            return icon;
        }
    }
    return name.isEmpty() ? QIcon() : QIcon::fromTheme(name);
}

QIcon TrayModel::iconFromPixmaps(const QDBusArgument &arg)
{
    // a(iiay): ARGB32 in network byte order
    QIcon icon;
    arg.beginArray();
    while (!arg.atEnd()) {
        int w = 0, h = 0;
        QByteArray bytes;
        arg.beginStructure();
        arg >> w >> h >> bytes;
        arg.endStructure();
        if (w <= 0 || h <= 0 || bytes.size() < w * h * 4) {
            continue;
        }
        QImage image(w, h, QImage::Format_ARGB32);
        const auto *src = reinterpret_cast<const quint32 *>(bytes.constData());
        for (int y = 0; y < h; ++y) {
            auto *dst = reinterpret_cast<quint32 *>(image.scanLine(y));
            for (int x = 0; x < w; ++x) {
                dst[x] = qFromBigEndian(src[y * w + x]);
            }
        }
        icon.addPixmap(QPixmap::fromImage(image));
    }
    arg.endArray();
    return icon;
}

void TrayModel::rebuildVisible()
{
    QStringList visible;
    for (const QString &key : std::as_const(m_order)) {
        const Item &it = m_items[key];
        if (it.loaded && it.status != QLatin1String("Passive") && !m_hiddenIds.contains(it.id)) {
            visible.append(key);
        }
    }
    if (visible == m_visible) {
        return;
    }
    const int oldCount = m_visible.size();
    beginResetModel();
    m_visible = visible;
    endResetModel();
    if (oldCount != m_visible.size()) {
        Q_EMIT countChanged();
    }
}

int TrayModel::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : m_visible.size();
}

QVariant TrayModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_visible.size()) {
        return {};
    }
    const Item &it = m_items[m_visible.at(index.row())];
    const bool attention = it.status == QLatin1String("NeedsAttention");
    switch (role) {
    case KeyRole:
        return it.key;
    case ItemIdRole:
        return it.id;
    case TitleRole:
        return !it.title.isEmpty() ? it.title : (!it.toolTip.isEmpty() ? it.toolTip : it.id);
    case IconRole:
        return (attention && !it.attentionIcon.isNull()) ? it.attentionIcon : it.icon;
    case StatusRole:
        return it.status;
    case NeedsAttentionRole:
        return attention;
    case ItemIsMenuRole:
        return it.itemIsMenu;
    case HasMenuRole:
        return !it.menuPath.isEmpty();
    }
    return {};
}

QHash<int, QByteArray> TrayModel::roleNames() const
{
    return {
        {KeyRole, "key"},
        {ItemIdRole, "itemId"},
        {TitleRole, "title"},
        {IconRole, "icon"},
        {StatusRole, "status"},
        {NeedsAttentionRole, "needsAttention"},
        {ItemIsMenuRole, "itemIsMenu"},
        {HasMenuRole, "hasMenu"},
    };
}

void TrayModel::activate(const QString &key, int x, int y)
{
    const Item *it = item(key);
    if (!it) {
        return;
    }
    const Item copy = *it;
    auto send = [this, copy, x, y](const QString &token) {
        QDBusConnection bus = QDBusConnection::sessionBus();
        if (!token.isEmpty()) {
            // KDE extension: lets the app raise its window under Wayland focus rules.
            QDBusMessage provide = itemCall(copy, QStringLiteral("ProvideXdgActivationToken"));
            provide << token;
            bus.asyncCall(provide, CallTimeoutMs);
        }
        QDBusMessage msg = itemCall(copy, QStringLiteral("Activate"));
        msg << x << y;
        bus.asyncCall(msg, CallTimeoutMs);
    };
    QQuickWindow *window = DockSystem::instance()->window();
    if (KWindowSystem::isPlatformWayland() && window) {
        KWaylandExtras::xdgActivationToken(window, QString()).then(this, send);
    } else {
        send(QString());
    }
}

void TrayModel::secondaryActivate(const QString &key, int x, int y)
{
    if (const Item *it = item(key)) {
        QDBusMessage msg = itemCall(*it, QStringLiteral("SecondaryActivate"));
        msg << x << y;
        QDBusConnection::sessionBus().asyncCall(msg, CallTimeoutMs);
    }
}

void TrayModel::scroll(const QString &key, int delta, bool horizontal)
{
    if (const Item *it = item(key)) {
        QDBusMessage msg = itemCall(*it, QStringLiteral("Scroll"));
        msg << delta << (horizontal ? QStringLiteral("horizontal") : QStringLiteral("vertical"));
        QDBusConnection::sessionBus().asyncCall(msg, CallTimeoutMs);
    }
}

void TrayModel::requestMenu(const QString &key, int x, int y)
{
    const Item *it = item(key);
    if (!it) {
        return;
    }
    if (it->menuPath.isEmpty()) {
        // No exported menu: ask the app to show its own.
        QDBusMessage msg = itemCall(*it, QStringLiteral("ContextMenu"));
        msg << x << y;
        QDBusConnection::sessionBus().asyncCall(msg, CallTimeoutMs);
        return;
    }
    QDBusConnection bus = QDBusConnection::sessionBus();
    QDBusMessage about = QDBusMessage::createMethodCall(it->service, it->menuPath, MenuIface, QStringLiteral("AboutToShow"));
    about << 0;
    bus.asyncCall(about, CallTimeoutMs);

    QDBusMessage layout = QDBusMessage::createMethodCall(it->service, it->menuPath, MenuIface, QStringLiteral("GetLayout"));
    layout << 0 << -1 << QStringList();
    auto *w = new QDBusPendingCallWatcher(bus.asyncCall(layout, CallTimeoutMs), this);
    connect(w, &QDBusPendingCallWatcher::finished, this, [this, key](QDBusPendingCallWatcher *w) {
        w->deleteLater();
        const QDBusMessage reply = w->reply();
        if (reply.type() != QDBusMessage::ReplyMessage || reply.arguments().size() < 2) {
            return;
        }
        const QDBusArgument root = reply.arguments().at(1).value<QDBusArgument>();
        // root is (ia{sv}av): we want its children
        int id = 0;
        QVariantMap props;
        QVariantList entries;
        root.beginStructure();
        root >> id >> props;
        entries = parseMenu(root);
        root.endStructure();
        Q_EMIT menuReady(key, entries);
    });
}

QVariantList TrayModel::parseMenu(const QDBusArgument &arg)
{
    // arg is positioned at an "av" of child nodes, each a variant holding (ia{sv}av)
    QVariantList entries;
    arg.beginArray();
    while (!arg.atEnd()) {
        QDBusVariant v;
        arg >> v;
        const QDBusArgument child = v.variant().value<QDBusArgument>();
        int id = 0;
        QVariantMap props;
        child.beginStructure();
        child >> id >> props;
        const QVariantList children = parseMenu(child);
        child.endStructure();

        if (!props.value(QStringLiteral("visible"), true).toBool()) {
            continue;
        }
        QVariantMap entry;
        if (props.value(QStringLiteral("type")).toString() == QLatin1String("separator")) {
            entry.insert(QStringLiteral("separator"), true);
        } else {
            entry.insert(QStringLiteral("id"), id);
            entry.insert(QStringLiteral("text"), cleanLabel(props.value(QStringLiteral("label")).toString()));
            entry.insert(QStringLiteral("icon"), props.value(QStringLiteral("icon-name")).toString());
            entry.insert(QStringLiteral("enabled"), props.value(QStringLiteral("enabled"), true).toBool());
            if (!props.value(QStringLiteral("toggle-type")).toString().isEmpty()) {
                entry.insert(QStringLiteral("checked"), props.value(QStringLiteral("toggle-state")).toInt() == 1);
            }
            if (!children.isEmpty()) {
                entry.insert(QStringLiteral("submenu"), children);
            }
        }
        entries.append(entry);
    }
    arg.endArray();
    return entries;
}

void TrayModel::menuEvent(const QString &key, int id)
{
    const Item *it = item(key);
    if (!it || it->menuPath.isEmpty()) {
        return;
    }
    QDBusMessage msg = QDBusMessage::createMethodCall(it->service, it->menuPath, MenuIface, QStringLiteral("Event"));
    msg << id << QStringLiteral("clicked") << QVariant::fromValue(QDBusVariant(0)) << uint(QDateTime::currentSecsSinceEpoch());
    QDBusConnection::sessionBus().asyncCall(msg, CallTimeoutMs);
}

void TrayModel::setHiddenIds(const QStringList &ids)
{
    if (ids == m_hiddenIds) {
        return;
    }
    m_hiddenIds = ids;
    rebuildVisible();
    Q_EMIT hiddenIdsChanged();
}

QVariantList TrayModel::allItems() const
{
    QVariantList list;
    QStringList seen;
    for (const QString &key : m_order) {
        const Item &it = m_items[key];
        if (!it.loaded || it.id.isEmpty() || seen.contains(it.id)) {
            continue;
        }
        seen << it.id;
        list.append(QVariantMap{
            {QStringLiteral("itemId"), it.id},
            {QStringLiteral("title"), !it.title.isEmpty() ? it.title : it.id},
            {QStringLiteral("icon"), it.icon},
            {QStringLiteral("passive"), it.status == QLatin1String("Passive")},
        });
    }
    return list;
}
