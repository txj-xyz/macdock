#include <KDBusService>
#include <KSignalHandler>
#include <QApplication>
#include <QCommandLineParser>
#include <QIcon>
#include <QQmlApplicationEngine>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QSurfaceFormat>
#include <QTimer>

#include <csignal>

#include "docksettings.h"
#include "docksystem.h"

int main(int argc, char *argv[])
{
    // The dock surface is mostly transparent; make sure we get an alpha channel.
    QSurfaceFormat format = QSurfaceFormat::defaultFormat();
    format.setAlphaBufferSize(8);
    QSurfaceFormat::setDefaultFormat(format);
    QQuickWindow::setDefaultAlphaBuffer(true);

    QApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("macdock"));
    app.setApplicationDisplayName(QStringLiteral("MacDock"));
    app.setOrganizationDomain(QStringLiteral("macdock"));
    app.setApplicationVersion(QStringLiteral(MACDOCK_VERSION));
    app.setDesktopFileName(QStringLiteral("macdock"));
    app.setWindowIcon(QIcon::fromTheme(QStringLiteral("macdock"), QIcon::fromTheme(QStringLiteral("user-desktop"))));
    app.setQuitOnLastWindowClosed(false);

    QCommandLineParser parser;
    parser.setApplicationDescription(QStringLiteral("A macOS-style dock for KDE Plasma"));
    parser.addHelpOption();
    parser.addVersionOption();
    QCommandLineOption settingsOption(QStringLiteral("settings"), QStringLiteral("Open the Dock settings window."));
    parser.addOption(settingsOption);
    QCommandLineOption selfTestOption(QStringLiteral("selftest"), QStringLiteral("Cycle through the dock's UI states for testing, then quit."));
    selfTestOption.setFlags(QCommandLineOption::HiddenFromHelp);
    parser.addOption(selfTestOption);
    parser.process(app);

    // Single instance: launching MacDock again (e.g. from the app menu) opens its settings.
    KDBusService service(KDBusService::Unique);
    QObject::connect(&service, &KDBusService::activateRequested, DockSystem::instance(), &DockSystem::requestSettings);

    if (QQuickStyle::name().isEmpty()) {
        QQuickStyle::setStyle(QStringLiteral("org.kde.desktop"));
    }

    QQmlApplicationEngine engine;
    QObject::connect(&engine, &QQmlApplicationEngine::objectCreationFailed, &app, [] {
        QCoreApplication::exit(1);
    }, Qt::QueuedConnection);
    engine.loadFromModule("MacDock", "Main");
    if (engine.rootObjects().isEmpty()) {
        return 1;
    }

    if (parser.isSet(settingsOption)) {
        QTimer::singleShot(300, DockSystem::instance(), &DockSystem::requestSettings);
    }

    // Quit cleanly on SIGTERM/SIGINT (e.g. at logout) so aboutToQuit runs.
    KSignalHandler::self()->watchSignal(SIGTERM);
    KSignalHandler::self()->watchSignal(SIGINT);
    QObject::connect(KSignalHandler::self(), &KSignalHandler::signalReceived, &app, [](int) {
        QCoreApplication::quit();
    });

    QObject::connect(&app, &QCoreApplication::aboutToQuit, [] {
        DockSettings::instance()->sync();
        // Give Meta back to Plasma so it still works while the dock isn't running.
        DockSystem::instance()->releaseMetaKey();
    });

    return app.exec();
}
