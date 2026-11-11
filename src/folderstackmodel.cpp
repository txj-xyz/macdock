#include "folderstackmodel.h"

#include <KDirWatch>
#include <KIO/Global>
#include <QDir>
#include <QFileInfo>
#include <QMimeDatabase>

FolderStackModel::FolderStackModel(QObject *parent)
    : QAbstractListModel(parent)
    , m_watch(new KDirWatch(this))
{
    m_reloadTimer.setSingleShot(true);
    m_reloadTimer.setInterval(250);
    connect(&m_reloadTimer, &QTimer::timeout, this, &FolderStackModel::reload);
    auto schedule = [this] {
        m_reloadTimer.start();
    };
    connect(m_watch, &KDirWatch::dirty, this, schedule);
    connect(m_watch, &KDirWatch::created, this, schedule);
    connect(m_watch, &KDirWatch::deleted, this, schedule);
}

void FolderStackModel::setFolder(const QString &folder)
{
    QString clean = folder.startsWith(QLatin1String("file:")) ? QUrl(folder).toLocalFile() : folder;
    clean = QDir::cleanPath(clean);
    if (clean == m_folder) {
        return;
    }
    if (m_active && !m_folder.isEmpty()) {
        m_watch->removeDir(m_folder);
    }
    m_folder = clean;
    if (m_active && !m_folder.isEmpty()) {
        m_watch->addDir(m_folder);
    }
    Q_EMIT folderChanged();
    if (m_active) {
        reload();
    }
}

void FolderStackModel::setActive(bool active)
{
    if (active == m_active) {
        return;
    }
    m_active = active;
    if (!m_folder.isEmpty()) {
        if (active) {
            m_watch->addDir(m_folder);
        } else {
            m_watch->removeDir(m_folder);
        }
    }
    m_reloadTimer.stop();
    if (active) {
        reload(); // synchronously, so a popup opening right after sees the contents
    }
    Q_EMIT activeChanged();
}

void FolderStackModel::setLimit(int limit)
{
    if (limit == m_limit) {
        return;
    }
    m_limit = limit;
    Q_EMIT limitChanged();
    if (m_active) {
        reload();
    }
}

QString FolderStackModel::folderIcon() const
{
    return m_folder.isEmpty() ? QStringLiteral("folder") : KIO::iconNameForUrl(QUrl::fromLocalFile(m_folder));
}

QString FolderStackModel::folderName() const
{
    if (m_folder == QDir::homePath()) {
        return QStringLiteral("Home");
    }
    return QFileInfo(m_folder).fileName();
}

void FolderStackModel::reload()
{
    QList<Entry> entries;
    if (!m_folder.isEmpty()) {
        static const QMimeDatabase db;
        QDir dir(m_folder);
        const QFileInfoList infos = dir.entryInfoList(QDir::AllEntries | QDir::NoDotAndDotDot, QDir::Time);
        for (const QFileInfo &info : infos) {
            if (entries.size() >= m_limit) {
                break;
            }
            // Skip in-progress browser downloads.
            const QString suffix = info.suffix();
            if (suffix == QLatin1String("part") || suffix == QLatin1String("crdownload")) {
                continue;
            }
            Entry e;
            e.name = info.fileName();
            e.url = QUrl::fromLocalFile(info.absoluteFilePath());
            e.isDir = info.isDir();
            e.modified = info.lastModified();
            if (e.isDir) {
                e.iconName = KIO::iconNameForUrl(e.url);
            } else {
                const QMimeType mime = db.mimeTypeForFile(info, QMimeDatabase::MatchExtension);
                e.iconName = mime.iconName();
                if (e.iconName.isEmpty()) {
                    e.iconName = mime.genericIconName();
                }
                e.isImage = mime.name().startsWith(QLatin1String("image/")) && info.size() < 40 * 1024 * 1024;
            }
            entries.append(e);
        }
    }
    const int oldCount = m_entries.size();
    beginResetModel();
    m_entries = entries;
    endResetModel();
    if (oldCount != m_entries.size()) {
        Q_EMIT countChanged();
    }
}

int FolderStackModel::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : m_entries.size();
}

QVariant FolderStackModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_entries.size()) {
        return {};
    }
    const Entry &e = m_entries.at(index.row());
    switch (role) {
    case Qt::DisplayRole:
    case NameRole:
        return e.name;
    case UrlRole:
        return e.url;
    case IconNameRole:
        return e.iconName;
    case IsDirRole:
        return e.isDir;
    case IsImageRole:
        return e.isImage;
    case ModifiedRole:
        return e.modified;
    }
    return {};
}

QHash<int, QByteArray> FolderStackModel::roleNames() const
{
    return {
        {NameRole, "name"},
        {UrlRole, "url"},
        {IconNameRole, "iconName"},
        {IsDirRole, "isDir"},
        {IsImageRole, "isImage"},
        {ModifiedRole, "modified"},
    };
}

QString FolderStackModel::iconAt(int row) const
{
    return row >= 0 && row < m_entries.size() ? m_entries.at(row).iconName : QString();
}
