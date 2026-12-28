cmake_minimum_required(VERSION 3.21)
project(macdock VERSION 1.0.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

include(GNUInstallDirs)

find_package(Qt6 6.6 REQUIRED COMPONENTS Core Gui Qml Quick QuickControls2 Widgets DBus ShaderTools)
find_package(KF6Config REQUIRED)
find_package(KF6CoreAddons REQUIRED)
find_package(KF6DBusAddons REQUIRED)
find_package(KF6KIO REQUIRED)
find_package(KF6WidgetsAddons REQUIRED)
find_package(KF6Service REQUIRED)
find_package(KF6WindowSystem REQUIRED)
find_package(KF6GlobalAccel REQUIRED)
find_package(LayerShellQt REQUIRED)
find_package(KF6Screen REQUIRED)

qt_standard_project_setup(REQUIRES 6.6)
qt_policy(SET QTP0004 NEW)

qt_add_executable(macdock
    src/main.cpp
)

set_source_files_properties(qml/Theme.qml PROPERTIES QT_QML_SINGLETON_TYPE TRUE)

qt_add_qml_module(macdock
    URI MacDock
    VERSION 1.0
    RESOURCE_PREFIX /qt/qml
    NO_IMPORT_SCAN
    SOURCES
        src/docksettings.h src/docksettings.cpp
        src/dockcontroller.h src/dockcontroller.cpp
        src/docksystem.h src/docksystem.cpp
        src/folderstackmodel.h src/folderstackmodel.cpp
        src/launcherentries.h src/launcherentries.cpp
        src/traymodel.h src/traymodel.cpp
    QML_FILES
        qml/Main.qml
        qml/Theme.qml
        qml/GlassPanel.qml
        qml/LiquidGlassLens.qml
        qml/DockIcon.qml
        qml/TaskDelegate.qml
        qml/LabelBubble.qml
        qml/GlassMenu.qml
        qml/PreviewPopup.qml
        qml/WindowThumbnail.qml
        qml/StackPopup.qml
        qml/ConfirmDialog.qml
        qml/PoofEffect.qml
        qml/SettingsWindow.qml
)


qt_add_shaders(macdock "macdock_shaders"
    PREFIX "/qt/qml/MacDock"
    FILES
        shaders/glass.frag
        shaders/liquidglass.frag
)

target_link_libraries(macdock PRIVATE
    Qt6::Core Qt6::Gui Qt6::Qml Qt6::Quick Qt6::QuickControls2 Qt6::Widgets Qt6::DBus
    KF6::ConfigCore
    KF6::CoreAddons
    KF6::DBusAddons
    KF6::KIOCore
    KF6::KIOGui
    KF6::KIOWidgets
    KF6::WidgetsAddons
    KF6::Service
    KF6::WindowSystem
    KF6::GlobalAccel
    LayerShellQt::Interface
    KF6::Screen
)

target_include_directories(macdock PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/src)
target_compile_definitions(macdock PRIVATE MACDOCK_VERSION="${PROJECT_VERSION}")

install(TARGETS macdock RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})

# The desktop file doubles as KWin's trust declaration: KWin only exposes the
# privileged window-management / screencast protocols to executables whose
# desktop entry lists them in X-KDE-Wayland-Interfaces, matched by absolute Exec path.
set(MACDOCK_EXEC "${CMAKE_INSTALL_FULL_BINDIR}/macdock")
configure_file(data/macdock.desktop.in ${CMAKE_CURRENT_BINARY_DIR}/macdock.desktop @ONLY)
install(FILES ${CMAKE_CURRENT_BINARY_DIR}/macdock.desktop DESTINATION ${CMAKE_INSTALL_DATADIR}/applications)
install(FILES data/macdock.svg DESTINATION ${CMAKE_INSTALL_DATADIR}/icons/hicolor/scalable/apps)
