mod anim;
mod apps;
mod desktop;
mod discord;
mod dock;
mod glass;
mod icons;
mod kwin_glass;
mod instance;
mod layout;
mod menu;
mod screen;
mod settings;
mod settings_window;
mod shortcuts;
mod tasks;
mod theme;
mod tray;
mod wallpaper;
mod wm;

use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use futures::StreamExt as _;
use gpui::{
    App, AppContext as _, Bounds, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, point, px, size,
};
use settings::Settings;
use std::path::PathBuf;

/// Running next to another dock, to try things: leaves the Meta key and the
/// name on the session bus alone.
pub fn aside() -> bool {
    std::env::var_os("MACDOCK_ASIDE").is_some()
}

/// Starts over in place, for what cannot change while running.
pub fn restart(settings: bool) {
    use std::os::unix::process::CommandExt as _;
    let Ok(exe) = std::env::current_exe() else { return };
    let mut command = std::process::Command::new(exe);
    if settings {
        command.arg("--settings");
    }
    log::error!("could not restart: {}", command.exec());
}

/// KWin closed the connection. Starts over if it is there, as after a restart
/// of KWin; at the end of the session it is not.
pub fn reconnect() -> ! {
    use std::os::unix::net::UnixStream;
    let young = STARTED.get().is_none_or(|t| t.elapsed().as_secs() < 10);
    std::thread::sleep(std::time::Duration::from_millis(500));
    let name = PathBuf::from(std::env::var_os("WAYLAND_DISPLAY").unwrap_or("wayland-0".into()));
    let folder = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default());
    if !young && UnixStream::connect(folder.join(name)).is_ok() {
        restart(false);
    }
    std::process::exit(1)
}

static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

struct Docks {
    dock: WindowHandle<dock::Dock>,
    settings: Option<WindowHandle<settings_window::SettingsWindow>>,
}
impl gpui::Global for Docks {}

pub fn show_settings(cx: &mut App) {
    let Some(docks) = cx.try_global::<Docks>() else { return };
    let (dock, open) = (docks.dock, docks.settings);
    if open.is_some_and(|w| w.update(cx, |_, window, _| window.activate_window()).is_ok()) {
        return;
    }
    let Ok(dock) = dock.entity(cx) else { return };
    let opening = settings_window::open(dock, cx);
    cx.spawn(async move |cx| match opening.await {
        Ok(window) => cx.update(|cx| cx.global_mut::<Docks>().settings = Some(window)),
        Err(error) => log::error!("could not open the settings: {error:#}"),
    })
    .detach();
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    STARTED.set(std::time::Instant::now()).ok();
    let mut show = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--settings" => show = true,
            "--version" | "-v" => return println!("macdock {}", env!("CARGO_PKG_VERSION")),
            _ => {
                return println!(
                    "MacDock, a macOS-style dock for KDE Plasma\n\n  --settings  open the settings window\n  --version   print the version"
                );
            }
        }
    }
    let (ask, mut asked) = futures::channel::mpsc::unbounded();
    let instance = if aside() {
        None
    } else {
        match instance::claim(ask) {
            Ok(None) => return,
            Ok(bus) => bus,
            Err(error) => {
                log::error!("no session bus: {error}");
                None
            }
        }
    };
    let config = std::env::var_os("MACDOCK_CONFIG").map_or_else(Settings::path, PathBuf::from);
    let settings = Settings::load(&config);

    gpui_platform::application().run(move |cx: &mut App| {
        theme::find_font(cx);
        let outputs = screen::outputs();
        let wanted = std::env::var("MACDOCK_OUTPUT").unwrap_or(settings.screen_name.clone());
        let index = outputs.iter().position(|o| o.name == wanted).unwrap_or(0);
        let displays = cx.displays();
        let output = outputs.get(index).cloned().or_else(|| {
            let b = displays.first()?.bounds();
            Some(screen::Output {
                name: String::new(),
                priority: 0,
                x: f32::from(b.origin.x) as i32,
                y: f32::from(b.origin.y) as i32,
                width: f32::from(b.size.width) as i32,
                height: f32::from(b.size.height) as i32,
            })
        });
        let Some(output) = output else {
            log::error!("no screen to put the dock on");
            return cx.quit();
        };
        let display = displays.iter().find(|d| {
            let origin = d.bounds().origin;
            (f32::from(origin.x) as i32, f32::from(origin.y) as i32) == (output.x, output.y)
        });
        let metrics = dock::Dock::metrics(&settings);
        let options = WindowOptions {
            titlebar: None,
            focus: false,
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                size(px(output.width as f32), px(metrics.window_height())),
            ))),
            display_id: display.map(|d| d.id()),
            app_id: Some("macdock".into()),
            window_background: WindowBackgroundAppearance::Transparent,
            // A dock never has the focus, but it does have animations.
            inactive_frame_interval: None,
            kind: WindowKind::LayerShell(LayerShellOptions {
                namespace: "dock".into(),
                layer: Layer::Top,
                anchor: Anchor::LEFT | Anchor::RIGHT | Anchor::BOTTOM,
                exclusive_edge: Some(Anchor::BOTTOM),
                // Taking the focus would deactivate the app whose icon is
                // clicked, and click-to-minimize relies on it being active.
                keyboard_interactivity: KeyboardInteractivity::None,
                ..Default::default()
            }),
            ..Default::default()
        };
        let opening = cx.open_window(options, move |window, cx| {
            cx.new(|cx| dock::Dock::new(settings, config, output, index as u32, window, cx))
        });
        cx.spawn(async move |cx| {
            let _instance = instance;
            let dock = match opening.await {
                Ok(dock) => dock,
                Err(error) => {
                    log::error!("could not open the dock: {error:#}");
                    return cx.update(|cx| cx.quit());
                }
            };
            cx.update(|cx| {
                cx.set_global(Docks { dock, settings: None });
                if show {
                    show_settings(cx);
                }
            });
            while asked.next().await.is_some() {
                cx.update(show_settings);
            }
            // Keeps the name when there is nobody to ask.
            futures::future::pending::<()>().await;
        })
        .detach();

        // Give Meta back to Plasma, so it still works without the dock.
        cx.on_app_quit(|cx| {
            let bus = cx
                .try_global::<Docks>()
                .map(|d| d.dock)
                .and_then(|dock| dock.read_with(cx, |dock, _| dock.bus()).ok().flatten());
            async move {
                if let Some(bus) = bus.filter(|_| !aside())
                    && let Err(error) = shortcuts::release_meta(&bus).await
                {
                    log::warn!("could not give the Meta key back: {error}");
                }
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            use async_signal::{Signal, Signals};
            match Signals::new([Signal::Term, Signal::Int]) {
                Ok(mut signals) => {
                    signals.next().await;
                    cx.update(|cx| cx.quit());
                }
                Err(error) => log::warn!("cannot listen for signals: {error}"),
            }
        })
        .detach();
    });
}
