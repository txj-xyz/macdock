#pragma once

#include <QAbstractListModel>
#include <QDateTime>
#include <QQmlEngine>
#include <QTimer>
#include <QUrl>

class KDirWatch;

/**
 * The contents of a folder shown as a dock "stack" (like ~/Downloads),
 * most recently modified first, kept live with KDirWatch.
 */
class FolderStackModel : public QAbstractListModel
{
    Q_OBJECT
    QML_ELEMENT

    Q_PROPERTY(QString folder READ folder WRITE setFolder NOTIFY folderChanged)
    Q_PROPERTY(int limit READ limit WRITE setLimit NOTIFY limitChanged)
    Q_PROPERTY(int count READ count NOTIFY countChanged)
    Q_PROPERTY(QString folderIcon READ folderIcon NOTIFY folderChanged)
    Q_PROPERTY(QString folderName READ folderName NOTIFY folderChanged)
    Q_PROPERTY(QUrl folderUrl READ folderUrl NOTIFY folderChanged)
    /// Only an active model watches and lists its folder (i.e. while its popup is open),
    /// so e.g. a busy Downloads folder costs nothing while the stack is closed.
    Q_PROPERTY(bool active READ active WRITE setActive NOTIFY activeChanged)

public:
    enum Roles {
        NameRole = Qt::UserRole + 1,
        UrlRole,
        IconNameRole,
        IsDirRole,
        IsImageRole,
        ModifiedRole,
    };

    explicit FolderStackModel(QObject *parent = nullptr);

    QString folder() const { return m_folder; }
    void setFolder(const QString &folder);
    bool active() const { return m_active; }
    void setActive(bool active);
    int limit() const { return m_limit; }
    void setLimit(int limit);
    int count() const { return m_entries.size(); }
    QString folderIcon() const;
    QString folderName() const;
    QUrl folderUrl() const { return QUrl::fromLocalFile(m_folder); }

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    Q_INVOKABLE QString iconAt(int row) const;

Q_SIGNALS:
    void folderChanged();
    void limitChanged();
    void countChanged();
    void activeChanged();

private:
    void reload();

    struct Entry {
        QString name;
        QUrl url;
        QString iconName;
        bool isDir = false;
        bool isImage = false;
        QDateTime modified;
    };

    QString m_folder;
    int m_limit = 30;
    bool m_active = false;
    QList<Entry> m_entries;
    KDirWatch *m_watch = nullptr;
    QTimer m_reloadTimer;
};
