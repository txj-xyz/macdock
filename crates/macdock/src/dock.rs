//! The dock: a mostly transparent surface along the bottom of the screen. Only
//! the bar and its icons take input, everything else is click-through.

use crate::anim::{Anim, BOUNCE_MS, bounce, in_out_cubic, out_cubic};
use crate::apps::{self, Apps};
use crate::desktop::{self, Badge, Event};
use crate::glass::{Glass, Material};
use crate::icons::Icons;
use crate::kwin_glass;
use crate::layout::{Input, Kind, Layout, Metrics, Slot, TRAY_RATIO};
use crate::menu::{self, Entry};
use crate::screen::Output;
use crate::settings::Settings;
use crate::shortcuts::{self, Pressed};
use crate::tasks::{self, Click, Task};
use crate::theme::Theme;
use crate::tray::{self, TrayItem};
use crate::wallpaper;
use crate::wm::{Shape, WindowInfo, Windows};
use futures::StreamExt as _;
use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Div, Entity, ExternalPaths, FontWeight,
    GlassBackdrop, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Render, RenderImage, ScrollDelta,
    ScrollEvent, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, img,
    point, prelude::FluentBuilder as _, px, size,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const HOP_EVERY_MS: f32 = 6000.0;
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(12);
/// What is left of a hidden dock to touch.
const EDGE: f32 = 2.0;

#[derive(Clone, Copy, PartialEq)]
enum Visibility {
    Always,
    AutoHide,
    Dodge,
}

/// An icon held with the mouse. It becomes a drag after a few pixels.
struct Held {
    kind: Kind,
    from: (f32, f32),
    at: (f32, f32),
    dragging: bool,
}

struct Launch {
    start: Instant,
    /// Set once the app is up: the end of the bounce it is in.
    end: Option<Instant>,
}

struct Poof {
    x: f32,
    y: f32,
    start: Instant,
}

pub struct Dock {
    settings: Settings,
    config: PathBuf,
    apps: Apps,
    icons: Icons,
    theme: Theme,
    output: Output,
    screen_pixels: (u32, u32),
    this: WeakEntity<Self>,

    wm: Option<Windows>,
    windows: Vec<WindowInfo>,
    desktop: Option<String>,
    tasks: Vec<Task>,
    badges: HashMap<String, Badge>,
    tray: Vec<TrayItem>,
    trash_empty: bool,
    bus: Option<zbus::Connection>,

    /// The wallpaper as the screen shows it, in device pixels.
    desk: Option<Arc<image::RgbaImage>>,
    system_dark: bool,
    backdrop: Option<Arc<GlassBackdrop>>,
    /// The surface height the backdrop was cut for.
    backdrop_for: Option<u32>,

    layout: Layout,
    pointer: (f32, f32),
    over_bar: bool,
    revealed: bool,
    held: Option<Held>,
    drop_gap: Option<usize>,
    file_drag: bool,
    menu_open: bool,
    occluded: bool,
    overlapped: bool,

    magnify: Anim,
    hide: Anim,
    lens: Anim,
    slides: HashMap<String, Anim>,
    placed: Option<Instant>,
    launching: HashMap<String, Launch>,
    attention: HashMap<String, Instant>,
    poofs: Vec<Poof>,

    /// Shown by a key, since then.
    key_revealed: Option<Instant>,
    key_timer: Option<gpui::Task<()>>,
    show_timer: Option<gpui::Task<()>>,
    hide_timer: Option<gpui::Task<()>>,
    /// Wakes the dock for the next hop of an app that wants attention.
    hop_timer: Option<gpui::Task<()>>,
    /// KWin's Glass effect is there to draw the dock's glass.
    kwin_glass: bool,
    glass_timer: Option<gpui::Task<()>>,
    scroll: f32,

    sent_input: Vec<Bounds<Pixels>>,
    sent_zone: Option<i32>,
    sent_height: Option<f32>,
    sent_blur: Option<Option<Shape>>,
    sent_targets: HashMap<String, (i32, i32, i32)>,
}

impl Dock {
    pub fn metrics(settings: &Settings) -> Metrics {
        Metrics::new(
            settings.icon_size as f32,
            settings.magnification.then_some(settings.magnified_size as f32),
            settings.corner_roundness as f32,
            settings.floating_gap as f32,
        )
    }

    pub fn new(
        settings: Settings,
        config: PathBuf,
        output: Output,
        priority: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let now_hidden = settings.auto_hide;
        let theme = Theme::new(&settings, desktop::system_dark());
        let mut dock = Self {
            icons: Icons::load(&settings),
            apps: Apps::load(),
            theme,
            output,
            screen_pixels: (1, 1),
            config,
            this: cx.weak_entity(),
            wm: None,
            windows: Vec::new(),
            desktop: None,
            tasks: Vec::new(),
            badges: HashMap::new(),
            tray: Vec::new(),
            trash_empty: desktop::trash_empty(),
            bus: None,
            desk: None,
            system_dark: desktop::system_dark(),
            backdrop: None,
            backdrop_for: None,
            layout: Layout::default(),
            pointer: (-1.0, -1.0),
            over_bar: false,
            revealed: false,
            held: None,
            drop_gap: None,
            file_drag: false,
            menu_open: false,
            occluded: false,
            overlapped: false,
            magnify: Anim::at(0.0, 170.0, out_cubic),
            hide: Anim::at(if now_hidden { 1.0 } else { 0.0 }, 300.0, in_out_cubic),
            lens: Anim::at(1.0, 260.0, in_out_cubic),
            slides: HashMap::new(),
            placed: None,
            launching: HashMap::new(),
            attention: HashMap::new(),
            poofs: Vec::new(),
            key_revealed: None,
            key_timer: None,
            show_timer: None,
            hide_timer: None,
            hop_timer: None,
            kwin_glass: false,
            glass_timer: None,
            scroll: 0.0,
            sent_input: Vec::new(),
            sent_zone: None,
            sent_height: None,
            sent_blur: None,
            sent_targets: HashMap::new(),
            settings,
        };
        dock.connect(priority, window, cx);
        dock.rebuild();
        dock
    }

    fn connect(&mut self, screen: u32, window: &mut Window, cx: &mut Context<Self>) {
        match Windows::connect(window) {
            Ok((wm, mut changes)) => {
                self.wm = Some(wm);
                cx.spawn(async move |this, cx| {
                    while let Some(list) = changes.next().await {
                        if this.update(cx, |dock, cx| dock.set_windows(list, cx)).is_err() {
                            break;
                        }
                    }
                })
                .detach();
            }
            Err(error) => log::error!("no windows, only launchers: {error:#}"),
        }

        let (sender, mut events) = futures::channel::mpsc::unbounded();
        let scale = window.scale_factor();
        let pixels = (
            (self.output.width as f32 * scale).round() as u32,
            (self.output.height as f32 * scale).round() as u32,
        );
        self.screen_pixels = pixels;
        let dark = self.theme.dark;
        cx.spawn(async move |this, cx| {
            let bus = match zbus::Connection::session().await {
                Ok(bus) => bus,
                Err(error) => return log::error!("no session bus: {error}"),
            };
            let executor = cx.background_executor().clone();
            let log = |what: &'static str, result: zbus::Result<()>| {
                if let Err(error) = result {
                    log::warn!("stopped watching {what}: {error}");
                }
            };
            let (b, s) = (bus.clone(), sender.clone());
            executor
                .spawn(async move {
                    log("the wallpaper", desktop::watch_wallpaper(b, screen, pixels, dark, s).await)
                })
                .detach();
            let (b, s) = (bus.clone(), sender.clone());
            executor
                .spawn(async move { log("the desktops", desktop::watch_desktop(b, s).await) })
                .detach();
            let (b, e, s) = (bus.clone(), executor.clone(), sender);
            executor
                .spawn(async move { log("badges", desktop::watch_badges(b, e, s).await) })
                .detach();
            let (send_tray, mut tray_items) = futures::channel::mpsc::unbounded();
            let (b, e) = (bus.clone(), executor.clone());
            executor
                .spawn(async move { log("the tray", tray::watch(b, e, send_tray).await) })
                .detach();
            let dock = this.clone();
            cx.spawn(async move |cx| {
                while let Some(items) = tray_items.next().await {
                    let updated = dock.update(cx, |dock, cx| {
                        dock.tray = items;
                        cx.notify();
                    });
                    if updated.is_err() {
                        break;
                    }
                }
            })
            .detach();
            if !crate::aside() {
                let (send_keys, mut keys) = futures::channel::mpsc::unbounded();
                let b = bus.clone();
                executor
                    .spawn(async move { log("shortcuts", shortcuts::watch(b, send_keys).await) })
                    .detach();
                if let Err(error) = shortcuts::register(&bus).await {
                    log::warn!("no global shortcuts: {error}");
                }
                let dock = this.clone();
                cx.spawn(async move |cx| {
                    while let Some(pressed) = keys.next().await {
                        if dock.update(cx, |dock, cx| dock.on_shortcut(pressed, cx)).is_err() {
                            break;
                        }
                    }
                })
                .detach();
            }
            let ready = this.update(cx, |dock, cx| {
                dock.bus = Some(bus);
                dock.watch_kwin_glass(cx);
                if !dock.settings.meta_launcher_command.trim().is_empty() {
                    dock.update_meta(cx);
                }
            });
            if ready.is_err() {
                return;
            }
            while let Some(event) = events.next().await {
                if this.update(cx, |dock, cx| dock.on_event(event, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        // Files that change now and then: a look every other second is cheaper
        // than it sounds, a few calls to stat.
        cx.spawn(async move |this, cx| {
            let mut seen = watched_files();
            let screens = |cx: &mut gpui::AsyncApp| {
                cx.update(|cx| cx.displays().iter().map(|d| d.bounds()).collect::<Vec<_>>())
            };
            let before = screens(cx);
            let mut last = before.clone();
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                // The dock's surface goes away with its screen. Start over once
                // the new arrangement has settled.
                let shown = screens(cx);
                if shown == last && shown != before && !shown.is_empty() {
                    this.update(cx, |dock, _| dock.save()).ok();
                    crate::restart(false);
                }
                last = shown;
                let now = watched_files();
                if now == seen {
                    continue;
                }
                let updated = this.update(cx, |dock, cx| {
                    if now[1..] != seen[1..] {
                        dock.apps = Apps::load();
                        dock.icons = Icons::load(&dock.settings);
                        dock.system_dark = desktop::system_dark();
                        dock.theme = Theme::new(&dock.settings, dock.system_dark);
                        dock.rebuild();
                    }
                    dock.trash_empty = desktop::trash_empty();
                    cx.notify();
                });
                if updated.is_err() {
                    break;
                }
                seen = now;
            }
        })
        .detach();
    }

    fn on_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Wallpaper(None) => {
                (self.desk, self.backdrop, self.backdrop_for) = (None, None, None);
            }
            Event::Wallpaper(Some(found)) => {
                let size = self.screen_pixels;
                cx.spawn(async move |this, cx| {
                    let work = async move { wallpaper::screen(&found, size) };
                    let desk = match cx.background_executor().spawn(work).await {
                        Ok(desk) => desk,
                        Err(error) => return log::warn!("could not read the wallpaper: {error:#}"),
                    };
                    this.update(cx, |dock, cx| {
                        dock.desk = Some(Arc::new(desk));
                        dock.backdrop_for = None;
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            Event::Desktop(id) => {
                self.desktop = Some(id);
                self.rebuild();
            }
            Event::Badge(key, badge) => {
                self.badges.insert(key, badge);
            }
            Event::Gone(keys) => {
                for key in keys {
                    self.badges.remove(&key);
                }
            }
        }
        cx.notify();
    }

    fn set_windows(&mut self, list: Vec<WindowInfo>, cx: &mut Context<Self>) {
        let active = |l: &[WindowInfo]| l.iter().find(|w| w.active).map(|w| w.uuid.clone());
        // Picking an app sends a dock that a key brought up away again.
        if self.key_revealed.is_some_and(|t| t.elapsed().as_millis() > 400)
            && active(&list).is_some_and(|new| active(&self.windows) != Some(new))
        {
            self.key_revealed = None;
        }
        self.windows = list;
        self.rebuild();
        cx.notify();
    }

    fn rebuild(&mut self) {
        let old = std::mem::take(&mut self.tasks);
        self.tasks =
            tasks::build(&self.settings, &self.apps, &self.windows, self.desktop.as_deref());
        let now = Instant::now();
        for task in &self.tasks {
            let before = old.iter().find(|t| t.key == task.key).map_or(0, |t| t.windows.len());
            if task.windows.len() > before
                && let Some(launch) = self.launching.get_mut(&task.key)
                && launch.end.is_none()
            {
                launch.end = Some(landing(launch.start, now));
            }
            if !task.attention() || task.active() || !self.settings.bounce_on_attention {
                self.attention.remove(&task.key);
            } else {
                self.attention.entry(task.key.clone()).or_insert(now);
            }
        }
        self.attention.retain(|key, _| self.tasks.iter().any(|t| t.key == *key));
        self.check_overlap();
    }

    fn save(&self) {
        if let Err(error) = self.settings.save(&self.config) {
            log::error!("could not save the settings: {error}");
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }
    pub fn theme(&self) -> Theme {
        self.theme
    }

    pub fn change(&mut self, f: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        self.preview(f, cx);
        self.save();
    }

    /// Shows a change without saving it, while a slider is moving.
    pub fn preview(&mut self, f: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let old = self.settings.clone();
        f(&mut self.settings);
        let new = &self.settings.clone();
        if new.screen_name != old.screen_name {
            self.save();
            return crate::restart(true);
        }
        if (new.mac_icons, new.custom_icons, &new.mac_icon_theme)
            != (old.mac_icons, old.custom_icons, &old.mac_icon_theme)
        {
            self.icons = Icons::load(new);
        }
        self.theme = Theme::new(new, self.system_dark);
        if kwin_glass::values(new) != kwin_glass::values(&old) {
            self.update_kwin_glass(cx);
        }
        if new.meta_launcher_command != old.meta_launcher_command {
            self.update_meta(cx);
        }
        self.revealed &= self.visibility() != Visibility::Always;
        self.rebuild();
        cx.notify();
    }

    fn update_kwin_glass(&mut self, cx: &mut Context<Self>) {
        let Some(values) = kwin_glass::values(&self.settings) else { return };
        let Some(bus) = self.bus.clone().filter(|_| self.kwin_glass && !crate::aside()) else { return };
        // A slider on the move changes it many times a second.
        let wait = cx.background_executor().timer(Duration::from_millis(120));
        self.glass_timer = Some(cx.background_spawn(async move {
            wait.await;
            if let Err(error) = kwin_glass::apply(bus, values).await {
                log::warn!("could not reach KWin's glass: {error}");
            }
        }));
    }

    /// Finds out now, and whenever KWin's settings change, who draws the glass.
    fn watch_kwin_glass(&self, cx: &mut Context<Self>) {
        let Some(bus) = self.bus.clone() else { return };
        cx.spawn(async move |this, cx| {
            let file = crate::settings::config_dir().join("kwinrc");
            let mut seen = None;
            loop {
                let now = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
                if seen != Some(now) {
                    seen = Some(now);
                    // KWin takes a moment to load an effect it was told to.
                    cx.background_executor().timer(Duration::from_millis(300)).await;
                    let running = kwin_glass::running(&bus).await;
                    let updated = this.update(cx, |dock, cx| {
                        if std::mem::replace(&mut dock.kwin_glass, running) != running {
                            dock.update_kwin_glass(cx);
                            cx.notify();
                        }
                    });
                    if updated.is_err() {
                        break;
                    }
                }
                cx.background_executor().timer(Duration::from_secs(2)).await;
            }
        })
        .detach();
    }

    pub fn kwin_draws_glass(&self) -> bool {
        self.liquid() && self.kwin_glass
    }

    /// Whether the dock has to make its own glass, out of the wallpaper.
    fn own_glass(&self) -> bool {
        self.liquid() && !self.kwin_glass
    }

    fn update_meta(&self, cx: &mut Context<Self>) {
        let Some(bus) = self.bus.clone().filter(|_| !crate::aside()) else { return };
        let take = !self.settings.meta_launcher_command.trim().is_empty();
        cx.background_spawn(async move {
            let done = if take {
                shortcuts::take_meta(&bus).await
            } else {
                shortcuts::release_meta(&bus).await
            };
            if let Err(error) = done {
                log::warn!("could not change the Meta key: {error}");
            }
        })
        .detach();
    }

    fn on_shortcut(&mut self, pressed: Pressed, cx: &mut Context<Self>) {
        if pressed == Pressed::Launcher {
            apps::spawn("sh", &["-c", &self.settings.meta_launcher_command]);
        }
        if (pressed != Pressed::Toggle && !self.settings.meta_reveals_dock)
            || self.visibility() == Visibility::Always
        {
            return;
        }
        let now = Instant::now();
        if self.key_revealed.take().is_none() && self.hide.value(now) >= 0.5 {
            self.key_revealed = Some(now);
            self.key_timer = self.after(6000, cx, |dock| dock.key_revealed = None);
        }
        cx.notify();
    }

    pub fn bus(&self) -> Option<zbus::Connection> {
        self.bus.clone()
    }

    // ------------------------------------------------------------ visibility

    fn visibility(&self) -> Visibility {
        match (self.settings.auto_hide, self.settings.dodge_windows) {
            (true, _) => Visibility::AutoHide,
            (_, true) => Visibility::Dodge,
            _ => Visibility::Always,
        }
    }

    fn dragging(&self) -> bool {
        self.held.as_ref().is_some_and(|h| h.dragging)
    }

    fn wants_to_show(&self) -> bool {
        self.revealed
            || self.key_revealed.is_some()
            || self.menu_open
            || self.dragging()
            || self.file_drag
            || match self.visibility() {
                Visibility::Always => true,
                Visibility::AutoHide => false,
                Visibility::Dodge => !self.overlapped,
            }
    }

    /// Looks for windows over the bar: to dodge them, and because the glass
    /// only shows the wallpaper, not a window that is in front of it.
    fn check_overlap(&mut self) {
        let m = Self::metrics(&self.settings);
        let o = &self.output;
        let left = o.x as f32 + self.layout.rest_left;
        let right = o.x as f32 + self.layout.rest_right;
        let bottom = (o.y + o.height) as f32;
        let top = bottom - m.floating_gap - m.bar_height;
        let over = |w: &WindowInfo| {
            let (x, y, width, height) = w.geometry;
            let (x, y) = (x as f32, y as f32);
            !w.minimized
                && width > 0
                && tasks::on_desktop(w, self.desktop.as_deref())
                && x < right
                && x + width as f32 > left
                && y < bottom
                && y + height as f32 > top
        };
        let active_only = self.settings.dodge_active_only;
        let occluded = self.windows.iter().any(over);
        let overlapped = self.windows.iter().any(|w| over(w) && (!active_only || w.active));
        (self.occluded, self.overlapped) = (occluded, overlapped);
    }

    fn after(
        &self,
        ms: i32,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Self) + 'static,
    ) -> Option<gpui::Task<()>> {
        let wait = Duration::from_millis(ms.max(0) as u64);
        Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |dock, cx| {
                f(dock);
                cx.notify();
            })
            .ok();
        }))
    }

    pub fn pointer_moved(&mut self, x: f32, y: f32, window: &Window, cx: &mut Context<Self>) {
        self.pointer = (x, y);
        if let Some(held) = &mut self.held {
            held.at = (x, y);
            let far = (x - held.from.0).hypot(y - held.from.1) > 8.0;
            if far && matches!(held.kind, Kind::Task(_)) {
                held.dragging = true;
            }
        }
        cx.notify();
        let now = Instant::now();
        if self.hide.value(now) > 0.5 {
            self.over_bar = false;
            if !self.revealed && self.show_timer.is_none() {
                self.show_timer = self.after(self.settings.show_delay, cx, |dock| {
                    dock.show_timer = None;
                    dock.revealed = true;
                });
            }
            return;
        }
        let m = Self::metrics(&self.settings);
        let bottom = f32::from(window.viewport_size().height) - m.floating_gap;
        let bar_top = bottom - m.bar_height;
        let (top, left, right) = if self.over_bar {
            let magnified = bottom - m.pad_bottom - m.max_icon - 4.0;
            (
                bar_top.min(magnified),
                self.layout.left.min(self.layout.rest_left),
                self.layout.right.max(self.layout.rest_right),
            )
        } else {
            (bar_top, self.layout.left, self.layout.right)
        };
        self.over_bar = x >= left && x <= right && y >= top;
        if self.over_bar {
            self.hide_timer = None;
            self.revealed = self.visibility() != Visibility::Always;
        } else {
            self.start_hiding(cx);
        }
    }

    fn pointer_left(&mut self, cx: &mut Context<Self>) {
        self.over_bar = false;
        self.show_timer = None;
        self.start_hiding(cx);
        cx.notify();
    }

    fn start_hiding(&mut self, cx: &mut Context<Self>) {
        if self.revealed && self.hide_timer.is_none() {
            self.hide_timer = self.after(self.settings.hide_delay, cx, |dock| {
                dock.hide_timer = None;
                if !dock.over_bar {
                    dock.revealed = false;
                }
            });
        }
    }

    // --------------------------------------------------------------- actions

    /// The tray items to show, in order.
    fn tray_items(&self) -> impl Iterator<Item = &TrayItem> {
        let hidden = &self.settings.hidden_tray_items;
        self.tray
            .iter()
            .filter(|i| self.settings.show_tray && i.status != "Passive" && !hidden.contains(&i.id))
    }

    /// Where an item's own window should open, on the screen.
    fn tray_point(&self, slot: Slot) -> (i32, i32) {
        let m = Self::metrics(&self.settings);
        let o = &self.output;
        let top = (o.y + o.height) as f32 - m.floating_gap - m.bar_height;
        (o.x + slot.rest_center().round() as i32, top.round() as i32)
    }

    fn tray_click(&self, slot: Slot, button: MouseButton, window: &Window, cx: &mut Context<Self>) {
        let Kind::Tray(i) = slot.kind else { return };
        let Some(item) = self.tray_items().nth(i).cloned() else { return };
        let Some(bus) = self.bus.clone() else { return };
        let (x, y) = self.tray_point(slot);
        let method = match button {
            MouseButton::Left if item.item_is_menu && item.menu.is_some() => {
                return self.tray_menu(slot, window, cx);
            }
            MouseButton::Left => "Activate",
            _ => "SecondaryActivate",
        };
        cx.background_spawn(tray::point_call(bus, item, method, x, y)).detach();
    }

    fn tray_menu(&self, slot: Slot, window: &Window, cx: &mut Context<Self>) {
        let Kind::Tray(i) = slot.kind else { return };
        let Some(item) = self.tray_items().nth(i).cloned() else { return };
        let Some(bus) = self.bus.clone() else { return };
        let (x, y) = self.tray_point(slot);
        let window = window.window_handle();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let nodes = tray::menu(bus.clone(), executor, item.clone()).await.unwrap_or_else(|e| {
                log::warn!("menu of {}: {e}", item.id);
                Vec::new()
            });
            if nodes.is_empty() {
                return tray::point_call(bus, item, "ContextMenu", x, y).await;
            }
            window
                .update(cx, |_, window, cx| {
                    this.update(cx, |dock, cx| {
                        let mut entries = tray::entries(&nodes, &item, &bus);
                        if !item.id.is_empty() {
                            let id = item.id.clone();
                            entries.push(Entry::Separator);
                            entries.push(Entry::new(
                                "Hide from Dock",
                                dock.action(move |d, cx| {
                                    d.change(|s| s.hidden_tray_items.push(id.clone()), cx)
                                }),
                            ));
                        }
                        dock.show_menu(entries, slot.rest_center(), window, cx);
                    })
                    .ok();
                })
                .ok();
        })
        .detach();
    }

    fn task_at(&self, x: f32) -> Option<&Task> {
        let m = Self::metrics(&self.settings);
        match self.layout.hit(&m, x)?.kind {
            Kind::Task(i) => self.tasks.get(i),
            _ => None,
        }
    }

    fn launch(&mut self, key: &str) {
        let Some(task) = self.tasks.iter().find(|t| t.key == key) else { return };
        let Some(app) = self.apps.get(&task.key) else {
            log::warn!("no desktop file for {key}");
            return;
        };
        apps::launch(app);
        self.launching
            .insert(key.to_string(), Launch { start: Instant::now(), end: None });
    }

    fn click(&mut self, kind: Kind) {
        match kind {
            Kind::Task(i) => {
                let Some(task) = self.tasks.get(i).cloned() else { return };
                match tasks::click(&task, self.settings.click_to_minimize) {
                    Click::Launch => self.launch(&task.key),
                    Click::Minimize(list) => self.each(&list, Windows::minimize),
                    Click::Activate(list) => self.each(&list, Windows::activate),
                }
            }
            Kind::Stack(i) => {
                if let Some(path) = self.settings.stacks.get(i) {
                    apps::open(path);
                }
            }
            Kind::Trash => apps::open("trash:/"),
            _ => {}
        }
    }

    fn each(&self, uuids: &[String], f: impl Fn(&Windows, &str)) {
        if let Some(wm) = &self.wm {
            uuids.iter().for_each(|uuid| f(wm, uuid));
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = (f32::from(event.position.x), f32::from(event.position.y));
        let m = Self::metrics(&self.settings);
        let slot = self.layout.hit(&m, x);
        if let Some(slot) = slot.filter(|s| matches!(s.kind, Kind::Tray(_)))
            && event.button == MouseButton::Right
        {
            return self.tray_menu(slot, window, cx);
        }
        match event.button {
            MouseButton::Left if event.modifiers.control => self.open_menu(slot, x, window, cx),
            MouseButton::Left => {
                if let Some(slot) = slot {
                    self.held =
                        Some(Held { kind: slot.kind, from: (x, y), at: (x, y), dragging: false });
                }
            }
            MouseButton::Right => self.open_menu(slot, x, window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, window: &Window, cx: &mut Context<Self>) {
        cx.notify();
        let x = f32::from(event.position.x);
        if event.button == MouseButton::Middle {
            let m = Self::metrics(&self.settings);
            if let Some(slot) = self.layout.hit(&m, x) {
                self.tray_click(slot, MouseButton::Middle, window, cx);
            }
            if let Some(key) = self.task_at(x).map(|t| t.key.clone()) {
                self.launch(&key);
            }
            return;
        }
        let Some(held) = self.held.take() else { return };
        if !held.dragging {
            let m = Self::metrics(&self.settings);
            if let Some(slot) = self.layout.hit(&m, x).filter(|s| s.kind == held.kind) {
                self.tray_click(slot, MouseButton::Left, window, cx);
                self.click(held.kind);
            }
            return;
        }
        let Kind::Task(i) = held.kind else { return };
        let Some(task) = self.tasks.get(i).cloned() else { return };
        if self.left_dock(held.at.1, window) || self.over_trash(held.at.0) {
            if let Some(url) = task.launcher {
                self.poofs.push(Poof { x: held.at.0, y: held.at.1, start: Instant::now() });
                self.change(|s| s.launchers.retain(|l| *l != url), cx);
            }
        } else {
            let at = self.layout.insertion(held.at.0);
            self.move_task(i, at, cx);
        }
    }

    fn left_dock(&self, y: f32, window: &Window) -> bool {
        let m = Self::metrics(&self.settings);
        let top = f32::from(window.viewport_size().height) - m.floating_gap - m.bar_height;
        y < top - m.icon * 0.9
    }

    fn over_trash(&self, x: f32) -> bool {
        let m = Self::metrics(&self.settings);
        self.layout.hit(&m, x).is_some_and(|s| s.kind == Kind::Trash)
    }

    /// Moves an app to insertion point `at`, counted without it. Dropping an
    /// app that is only running among the pinned ones pins it, as on macOS.
    fn move_task(&mut self, from: usize, at: usize, cx: &mut Context<Self>) {
        let mut rest = self.tasks.clone();
        let task = rest.remove(from);
        let pinned_before = rest[..at.min(rest.len())].iter().filter(|t| t.launcher.is_some()).count();
        let pinned_after = rest[at.min(rest.len())..].iter().any(|t| t.launcher.is_some());
        let url = match (&task.launcher, &task.app) {
            (Some(url), _) => url.clone(),
            (None, Some(app)) if pinned_after => format!("applications:{app}.desktop"),
            _ => return,
        };
        let neighbour = rest.iter().filter_map(|t| t.launcher.clone()).nth(pinned_before);
        self.change(
            |s| {
                s.launchers.retain(|l| *l != url);
                // Hidden apps are pinned too, so count from the neighbour.
                let index = neighbour
                    .and_then(|n| s.launchers.iter().position(|l| *l == n))
                    .unwrap_or(s.launchers.len());
                s.launchers.insert(index, url);
            },
            cx,
        );
    }

    fn scrolled(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let delta = match event.delta {
            ScrollDelta::Lines(p) => if p.y != 0.0 { p.y } else { p.x },
            ScrollDelta::Pixels(p) => f32::from(if p.y != px(0.0) { p.y } else { p.x }) / 40.0,
        };
        let m = Self::metrics(&self.settings);
        let slot = self.layout.hit(&m, f32::from(event.position.x));
        if let Some(Kind::Tray(i)) = slot.map(|s| s.kind) {
            if let (Some(item), Some(bus)) = (self.tray_items().nth(i).cloned(), self.bus.clone()) {
                let steps = (delta * 120.0) as i32;
                cx.background_spawn(tray::scroll(bus, item, steps, "vertical")).detach();
            }
            return;
        }
        self.scroll += delta;
        if self.scroll.abs() < 1.0 || !self.settings.scroll_to_cycle {
            return;
        }
        let forward = self.scroll < 0.0;
        self.scroll = 0.0;
        let next = self.task_at(f32::from(event.position.x)).and_then(|t| tasks::cycle(t, forward));
        if let Some(uuid) = next {
            self.each(&[uuid], Windows::activate);
        }
    }

    fn dropped(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        self.file_drag = false;
        self.drop_gap = None;
        let m = Self::metrics(&self.settings);
        let x = self.pointer.0;
        let at = self.layout.insertion(x);
        let slot = self.layout.hit(&m, x).map(|s| s.kind);
        let (desktop, files): (Vec<_>, Vec<_>) = paths
            .paths()
            .iter()
            .cloned()
            .partition(|p| p.extension().is_some_and(|e| e == "desktop"));
        for path in desktop {
            let id = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let url = format!("applications:{id}.desktop");
            if self.apps.for_launcher(&url).is_none() {
                continue;
            }
            let before = self.tasks[..at.min(self.tasks.len())]
                .iter()
                .filter(|t| t.launcher.is_some())
                .count();
            self.change(
                |s| {
                    s.launchers.retain(|l| *l != url);
                    s.launchers.insert(before.min(s.launchers.len()), url);
                },
                cx,
            );
        }
        if files.is_empty() {
            return;
        }
        let names: Vec<String> = files.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let list: Vec<&str> = names.iter().map(String::as_str).collect();
        match slot {
            Some(Kind::Trash) => {
                let args: Vec<&str> =
                    ["move"].into_iter().chain(list).chain(["trash:/"]).collect();
                apps::spawn("kioclient", &args);
            }
            Some(Kind::Task(i)) => {
                if let Some(app) = self.tasks.get(i).and_then(|t| t.app.clone()) {
                    for file in list {
                        apps::spawn("kstart", &["--application", &app, "--url", file]);
                    }
                }
            }
            _ => {
                let folders: Vec<String> =
                    files.iter().filter(|p| p.is_dir()).map(|p| p.to_string_lossy().into_owned()).collect();
                self.change(
                    |s| {
                        for folder in folders {
                            if !s.stacks.contains(&folder) {
                                s.stacks.push(folder);
                            }
                        }
                    },
                    cx,
                );
            }
        }
    }

    // ----------------------------------------------------------------- menus

    /// A menu action on the dock.
    fn action(&self, f: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> impl Fn(&mut App) + 'static {
        let this = self.this.clone();
        move |cx| {
            this.update(cx, |dock, cx| {
                f(dock, cx);
                cx.notify();
            })
            .ok();
        }
    }

    fn open_menu(&mut self, slot: Option<Slot>, x: f32, window: &mut Window, cx: &mut Context<Self>) {
        let entries = match slot.map(|s| s.kind) {
            Some(Kind::Task(i)) => self.task_menu(i),
            Some(Kind::Stack(i)) => self.stack_menu(i),
            Some(Kind::Trash) => vec![
                Entry::new("Open", |_| apps::open("trash:/")),
                Entry::Separator,
                // Asks before it deletes anything: the second level is the question.
                Entry::submenu(
                    "Empty Trash…",
                    vec![Entry::new("Permanently Erase the Items in the Trash", |_| {
                        apps::spawn("ktrash6", &["--empty"])
                    })],
                )
                .enabled(!self.trash_empty),
            ],
            _ => self.dock_menu(),
        };
        self.show_menu(entries, slot.map_or(x, |s| s.rest_center()), window, cx);
    }

    fn show_menu(&mut self, entries: Vec<Entry>, anchor: f32, window: &mut Window, cx: &mut Context<Self>) {
        let m = Self::metrics(&self.settings);
        let top = f32::from(window.viewport_size().height) - m.floating_gap - m.bar_height;
        let opening = menu::open(
            entries,
            window.window_handle(),
            anchor,
            top - 7.0,
            menu::Look {
                theme: self.theme,
                screen: (self.output.width as f32, self.output.height as f32),
                behind: self.behind(),
            },
            window,
            cx,
        );
        self.menu_open = true;
        cx.spawn(async move |this, cx| {
            let closed = match opening.await {
                Ok(menu) => {
                    let (sender, closed) = futures::channel::oneshot::channel::<()>();
                    let watching = cx.update(|cx| {
                        let entity: Option<Entity<menu::Menu>> = menu.entity(cx).ok();
                        entity.map(|e| cx.observe_release(&e, move |_, _| drop(sender)))
                    });
                    if let Some(subscription) = watching {
                        closed.await.ok();
                        drop(subscription);
                    }
                    Ok(())
                }
                Err(error) => Err(error),
            };
            if let Err(error) = closed {
                log::error!("could not open the menu: {error:#}");
            }
            this.update(cx, |dock, cx| {
                dock.menu_open = false;
                dock.start_hiding(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn task_menu(&self, i: usize) -> Vec<Entry> {
        let Some(task) = self.tasks.get(i).cloned() else { return Vec::new() };
        let mut entries: Vec<Entry> = task
            .windows
            .iter()
            .map(|w| {
                let uuid = w.uuid.clone();
                let title = if w.title.is_empty() { task.name.clone() } else { w.title.clone() };
                Entry::new(title, self.action(move |d, _| d.each(&[uuid.clone()], Windows::activate)))
                    .checked(w.active)
            })
            .collect();
        let rule = |entries: &mut Vec<Entry>| {
            if !entries.is_empty() {
                entries.push(Entry::Separator);
            }
        };
        rule(&mut entries);
        let actions = self.apps.get(&task.key).map(|a| a.actions.clone()).unwrap_or_default();
        let any = !actions.is_empty();
        entries.extend(actions.into_iter().map(|a| {
            Entry::new(a.name.clone(), move |_| apps::run_action(&a))
        }));
        if any {
            entries.push(Entry::Separator);
        }

        let mut options = Vec::new();
        let pinned = task.launcher.is_some();
        if let Some(url) =
            task.launcher.clone().or(task.app.as_ref().map(|a| format!("applications:{a}.desktop")))
        {
            options.push(
                Entry::new(
                    "Keep in Dock",
                    self.action(move |d, cx| {
                        let url = url.clone();
                        d.change(
                            |s| {
                                if pinned {
                                    s.launchers.retain(|l| *l != url);
                                } else {
                                    s.launchers.push(url);
                                }
                            },
                            cx,
                        )
                    }),
                )
                .checked(pinned),
            );
        }
        let key = task.key.clone();
        if let Some(path) = self.apps.get(&task.key).map(|a| a.path.clone()) {
            let login = crate::settings::config_dir()
                .join("autostart")
                .join(path.file_name().unwrap_or_default());
            let (on, file) = (login.exists(), path.clone());
            options.push(
                Entry::new("Open at Login", move |_| {
                    let done = if on {
                        std::fs::remove_file(&login)
                    } else {
                        std::fs::create_dir_all(login.parent().expect("has a folder"))
                            .and_then(|_| std::fs::copy(&file, &login).map(|_| ()))
                    };
                    if let Err(error) = done {
                        log::error!("could not change {}: {error}", login.display());
                    }
                })
                .checked(on),
            );
            // KDE's own dialog. It saves changes to a system file as a copy
            // for this user.
            options.push(Entry::new("Edit Application…", move |_| {
                apps::spawn("kioclient", &["openProperties", &path.to_string_lossy()])
            }));
        }
        options.push(Entry::new(
            "Hide from Dock",
            self.action(move |d, cx| d.change(|s| s.hidden_apps.push(key.clone()), cx)),
        ));
        if let Some(pid) = task.windows.first().map(|w| w.pid).filter(|pid| *pid > 1) {
            options.push(Entry::Separator);
            options.push(Entry::new("Force Quit", move |_| {
                apps::spawn("kill", &["-KILL", &pid.to_string()])
            }));
        }
        entries.push(Entry::submenu("Options", options));
        entries.push(Entry::Separator);

        let key = task.key.clone();
        let start = self.action(move |d, _| d.launch(&key));
        if task.windows.is_empty() {
            entries.push(Entry::new("Open", start));
            return entries;
        }
        if !self.apps.get(&task.key).is_some_and(|a| a.single_window) {
            entries.push(Entry::new("New Window", start));
        }
        let all: Vec<String> = task.windows.iter().map(|w| w.uuid.clone()).collect();
        let (present, hide) = (all.clone(), all.clone());
        entries.push(Entry::new(
            "Show All Windows",
            self.action(move |d, cx| {
                if let Some(bus) = d.bus.clone() {
                    let list = present.clone();
                    cx.background_spawn(async move {
                        if let Err(error) = desktop::present_windows(bus, list).await {
                            log::warn!("no window overview: {error}");
                        }
                    })
                    .detach();
                }
            }),
        ));
        entries.push(
            Entry::new("Hide", self.action(move |d, _| d.each(&hide, Windows::minimize)))
                .enabled(task.windows.iter().any(|w| !w.minimized)),
        );
        entries.push(Entry::Separator);
        entries.push(Entry::new("Quit", self.action(move |d, _| d.each(&all, Windows::close))));
        entries
    }

    fn stack_menu(&self, i: usize) -> Vec<Entry> {
        let Some(path) = self.settings.stacks.get(i).cloned() else { return Vec::new() };
        let open = path.clone();
        vec![
            Entry::new(format!("Open “{}”", folder_name(&path)), move |_| apps::open(&open)),
            Entry::Separator,
            Entry::new(
                "Remove from Dock",
                self.action(move |d, cx| d.change(|s| s.stacks.retain(|p| *p != path), cx)),
            ),
        ]
    }

    fn dock_menu(&self) -> Vec<Entry> {
        let s = &self.settings;
        let toggle = |f: fn(&mut Settings)| self.action(move |d, cx| d.change(f, cx));
        vec![
            Entry::new(
                if s.auto_hide { "Turn Hiding Off" } else { "Turn Hiding On" },
                toggle(|s| s.auto_hide = !s.auto_hide),
            ),
            Entry::new(
                if s.magnification { "Turn Magnification Off" } else { "Turn Magnification On" },
                toggle(|s| s.magnification = !s.magnification),
            ),
            Entry::new("Hide When Windows Overlap", toggle(|s| s.dodge_windows = !s.dodge_windows))
                .checked(s.dodge_windows)
                .enabled(!s.auto_hide),
            Entry::Separator,
            Entry::new("Dock Settings…", |cx| crate::show_settings(cx)),
            Entry::new("Quit Dock", |cx| cx.quit()),
        ]
    }

    // --------------------------------------------------------------- drawing

    fn liquid(&self) -> bool {
        self.settings.glass_material == 1 && self.settings.blur_behind
    }

    pub fn desk(&self) -> Option<Arc<image::RgbaImage>> {
        self.desk.clone()
    }

    fn refresh_backdrop(&mut self, scale: f32, height: f32) {
        let wanted = self.desk.as_ref().filter(|_| self.own_glass()).map(|desk| {
            ((height * scale).round() as u32).min(desk.height())
        });
        if wanted == self.backdrop_for {
            return;
        }
        self.backdrop = wanted.zip(self.desk.as_ref()).map(|(height, desk)| {
            wallpaper::crop(desk, 0, (desk.height() - height) as i32, desk.width(), height)
        });
        self.backdrop_for = wanted;
    }

    /// Where the windows on this desktop are, from the screen's corner.
    fn window_places(&self) -> Vec<menu::Place> {
        let (ox, oy) = (self.output.x, self.output.y);
        let shown = |w: &&WindowInfo| {
            !w.minimized && tasks::on_desktop(w, self.desktop.as_deref())
        };
        let place = |w: &WindowInfo| {
            let (x, y, width, height) = w.geometry;
            menu::Place { x: (x - ox) as f32, y: (y - oy) as f32, w: width as f32, h: height as f32 }
        };
        self.windows.iter().filter(shown).map(place).collect()
    }

    pub fn wm(&self) -> Option<&Windows> {
        self.wm.as_ref()
    }

    /// Where one of this app's windows is on the wallpaper, in device pixels.
    /// None while something else is behind it, or it is on another screen, or
    /// KWin draws what is behind.
    pub fn on_wallpaper(&self, title: &str) -> Option<(i32, i32)> {
        if self.kwin_draws_glass() {
            return None;
        }
        let own = self.windows.iter().find(|w| w.pid == std::process::id() && w.title == title)?;
        let (x, y, w, h) = own.geometry;
        let o = &self.output;
        let (x, y) = (x - o.x, y - o.y);
        if x < 0 || y < 0 || x + w > o.width as i32 || y + h > o.height as i32 {
            return None;
        }
        let area = menu::Place { x: x as f32, y: y as f32, w: w as f32, h: h as f32 };
        // Its own place is in the list as well.
        if self.window_places().iter().filter(|p| p.meets(&area)).count() > 1 {
            return None;
        }
        let scale = self.desk.as_ref()?.width() as f32 / o.width.max(1) as f32;
        Some(((area.x * scale).round() as i32, (area.y * scale).round() as i32))
    }

    /// Finds the wallpaper behind a popup, unless a window is in between. Works
    /// on the windows of this moment, so it can be asked while the dock is busy.
    fn behind(&self) -> menu::Behind {
        let desk = self.desk.clone().filter(|_| self.own_glass());
        let windows = self.window_places();
        let width = self.output.width.max(1) as f32;
        std::rc::Rc::new(move |area| {
            let desk = desk.as_ref().filter(|_| !windows.iter().any(|w| w.meets(&area)))?;
            let scale = desk.width() as f32 / width;
            let px = |v: f32| (v * scale).round();
            let (w, h) = (px(area.w) as u32, px(area.h) as u32);
            Some(wallpaper::crop(desk, px(area.x) as i32, px(area.y) as i32, w, h))
        })
    }

    /// Where something is shown: it slides when the dock rearranges, and
    /// follows directly while the dock is magnified.
    fn slide(&mut self, id: &str, x: f32, animate: bool, now: Instant) -> f32 {
        let anim = self
            .slides
            .entry(id.to_string())
            .or_insert_with(|| Anim::at(x, 220.0, out_cubic));
        if animate {
            anim.go(x, now);
        } else {
            anim.jump(x);
        }
        anim.value(now)
    }

    fn lift(&self, key: &str, now: Instant) -> f32 {
        let since = |start: Instant| now.saturating_duration_since(start).as_secs_f32() * 1000.0;
        let hop = |ms: f32| bounce(ms % BOUNCE_MS) * 0.52;
        if self.settings.bounce_on_launch
            && let Some(launch) = self.launching.get(key)
            && launch.end.is_none_or(|end| now < end)
        {
            return hop(since(launch.start));
        }
        // Three hops, then one every six seconds.
        match self.attention.get(key).map(|start| since(*start)) {
            Some(ms) if ms < BOUNCE_MS * 3.0 => hop(ms),
            Some(ms) => hop((ms % HOP_EVERY_MS).min(BOUNCE_MS - 1.0)),
            None => 0.0,
        }
    }

    /// Milliseconds until an app that wants attention moves: 0 while one does.
    fn next_hop(&self, now: Instant) -> Option<f32> {
        let wait = |start: &Instant| {
            hop_wait(now.saturating_duration_since(*start).as_secs_f32() * 1000.0)
        };
        self.attention.values().map(wait).min_by(f32::total_cmp)
    }

    pub fn stack_icon(&self, path: &str, size: u32) -> Option<Arc<RenderImage>> {
        let name = folder_name(path);
        let icon = match name.to_lowercase().as_str() {
            "downloads" => "folder-downloads",
            "documents" => "folder-documents",
            "pictures" => "folder-pictures",
            "music" => "folder-music",
            "videos" => "folder-videos",
            _ => "folder",
        };
        self.icons.get(icon, "", &name, size)
    }

    /// The icon of an app the dock does not show, by what the settings call it:
    /// the key of an app or the id of a tray item.
    pub fn hidden_icon(&self, id: &str, size: u32) -> Option<Arc<RenderImage>> {
        let item = self.tray.iter().find(|i| i.id == id);
        let app = self
            .apps
            .for_window(id)
            .or_else(|| self.apps.named(id))
            .or_else(|| self.apps.named(&item?.title));
        if let Some(app) = app {
            return self.icons.get(&app.icon, &apps::key(&app.id), &app.name, size);
        }
        let window = self.windows.iter().find(|w| w.picture.is_some() && apps::key(&w.app_id) == id);
        if let Some(window) = window {
            return self.icons.app("", id, &window.title, window.picture.as_deref(), size);
        }
        item.and_then(|i| self.icons.tray(i.shown_icon(), size)).or_else(|| {
            let name = if self.icons.path(id, id, id).is_some() { id } else { "application-x-executable" };
            self.icons.get(name, id, id, size)
        })
    }

    pub fn tray_count(&self) -> usize {
        self.tray.len()
    }

    fn icon(&self, kind: Kind, scale: f32, m: &Metrics) -> Option<Arc<RenderImage>> {
        let size = (m.max_icon * scale).ceil() as u32;
        match kind {
            Kind::Task(i) => {
                let t = self.tasks.get(i)?;
                self.icons.app(&t.icon, &t.key, &t.name, t.picture(), size)
            }
            Kind::Stack(i) => {
                let path = self.settings.stacks.get(i)?;
                self.stack_icon(path, size)
            }
            Kind::Tray(i) => {
                let size = (m.icon * TRAY_RATIO * scale).ceil() as u32;
                self.icons.tray(self.tray_items().nth(i)?.shown_icon(), size)
            }
            Kind::Trash if self.trash_empty => self.icons.get("user-trash", "trash", "Trash", size),
            Kind::Trash => self.icons.get("user-trash-full", "trash-full", "Trash", size),
            _ => None,
        }
    }

    fn name(&self, kind: Kind) -> Option<String> {
        match kind {
            Kind::Task(i) => self.tasks.get(i).map(|t| t.name.clone()),
            Kind::Stack(i) => self.settings.stacks.get(i).map(|p| folder_name(p)),
            Kind::Tray(i) => self.tray_items().nth(i).map(|t| t.title.clone()),
            Kind::Trash => Some("Trash".into()),
            _ => None,
        }
    }

    fn id(&self, kind: Kind) -> String {
        match kind {
            Kind::Task(i) => format!("task {}", self.tasks.get(i).map_or("", |t| &t.key)),
            Kind::Stack(i) => {
                format!("stack {}", self.settings.stacks.get(i).map_or("", String::as_str))
            }
            Kind::Tray(i) => format!("tray {}", self.tray_items().nth(i).map_or("", |t| &t.key)),
            Kind::Trash => "trash".into(),
            Kind::Separator => "separator".into(),
            Kind::Gap => "gap".into(),
        }
    }

    fn badge(&self, key: &str, w: f32) -> Option<Div> {
        let badge = self.badges.get(key).filter(|_| self.settings.show_badges)?;
        let count = badge.count.filter(|c| *c > 0)?;
        let text = if count > 999 { "999+".to_string() } else { count.to_string() };
        let h = (w * 0.36).round().max(14.0);
        Some(
            div()
                .absolute()
                .right(px(-h * 0.25))
                .top(px(-h * 0.22))
                .h(px(h))
                .min_w(px(h))
                .px(px(if text.len() > 1 { h * 0.3 } else { 0.0 }))
                .rounded(px(h / 2.0))
                .bg(self.theme.badge)
                .text_color(gpui::white())
                .text_size(px(h * 0.62))
                .line_height(px(h))
                .font_weight(FontWeight::SEMIBOLD)
                .flex()
                .items_center()
                .justify_center()
                .child(text),
        )
    }

    fn progress(&self, key: &str, w: f32) -> Option<Div> {
        let value = self.badges.get(key).filter(|_| self.settings.show_badges)?.progress?;
        let (width, h) = ((w * 0.78).round(), (w * 0.11).round().max(4.0));
        let filled = ((width - 2.0) * value.clamp(0.0, 1.0) as f32).max(h - 2.0);
        Some(
            div()
                .absolute()
                .left(px((w - width) / 2.0))
                .top(px(w * 0.8))
                .w(px(width))
                .h(px(h))
                .rounded(px(h / 2.0))
                .bg(gpui::rgba(0x262626cc))
                .border_1()
                .border_color(gpui::rgba(0xffffff8c))
                .child(div().h_full().w(px(filled)).rounded(px(h / 2.0)).bg(self.theme.accent)),
        )
    }

    /// Tells KWin what the dock covers: clicks, blur, reserved space and where
    /// minimized windows go.
    fn publish(&mut self, m: &Metrics, bar: (f32, f32), hidden: f32, lens: f32, window: &Window) {
        let view = window.viewport_size();
        let (width, height) = (f32::from(view.width), f32::from(view.height));
        let offset = hidden * (m.bar_height + m.floating_gap + 18.0);
        let bar_top = height - m.floating_gap - m.bar_height;
        let rect = |x: f32, y: f32, w: f32, h: f32| {
            Bounds::new(point(px(x.floor()), px(y.floor())), size(px(w.ceil()), px(h.ceil())))
        };
        let input = if hidden > 0.98 {
            let left = (self.layout.rest_left - m.icon).max(0.0);
            let right = (self.layout.rest_right + m.icon).min(width);
            vec![rect(left, height - EDGE, right - left, EDGE)]
        } else {
            let magnified = height - m.floating_gap - m.pad_bottom - m.max_icon - 4.0;
            let top = if self.over_bar { bar_top.min(magnified) } else { bar_top } + offset;
            let left = bar.0.min(self.layout.left);
            let right = bar.1.max(self.layout.right);
            vec![rect(left, top, right - left, height - top + 1.0)]
        };
        if input != self.sent_input {
            window.set_input_region(Some(&input));
            self.sent_input = input;
        }
        let zone = match self.visibility() {
            Visibility::Always => (m.bar_height + m.floating_gap).round() as i32,
            _ => 0,
        };
        if self.sent_zone != Some(zone) {
            window.set_exclusive_zone(px(zone as f32));
            self.sent_zone = Some(zone);
        }
        let Some(wm) = &self.wm else { return };
        // The glass brings its own blur; KWin's is for when windows show through.
        let blurred = !self.theme.solid && self.settings.blur_behind && lens < 0.999 && hidden < 0.999;
        let blur = blurred.then(|| Shape {
            x: bar.0.round() as i32,
            y: (bar_top + offset).round() as i32,
            w: (bar.1 - bar.0).round() as i32,
            h: m.bar_height as i32,
            radius: m.bar_radius as i32,
        });
        if self.sent_blur != Some(blur) {
            wm.set_blur(blur);
            self.sent_blur = Some(blur);
        }
        let y = height - m.floating_gap - m.pad_bottom - m.icon;
        let mut targets = HashMap::new();
        for slot in &self.layout.slots {
            let Kind::Task(i) = slot.kind else { continue };
            for w in self.tasks.get(i).into_iter().flat_map(|t| &t.windows) {
                let at = (slot.rest_x as i32, y as i32, m.icon as i32);
                if self.sent_targets.get(&w.uuid) != Some(&at) {
                    wm.set_minimize_target(&w.uuid, slot.rest_x, y, m.icon);
                }
                targets.insert(w.uuid.clone(), at);
            }
        }
        self.sent_targets = targets;
    }
}

fn watched_files() -> [Option<std::time::SystemTime>; 6] {
    let config = crate::settings::config_dir();
    let apps = crate::settings::data_dir().join("applications");
    [
        config.join("trashrc"),
        config.join("kdeglobals"),
        config.join("mimeapps.list"),
        Icons::custom_folder(),
        apps,
        PathBuf::from("/usr/share/applications"),
    ]
    .map(|path| std::fs::metadata(path).and_then(|m| m.modified()).ok())
}

/// How long an app that has wanted attention for `ms` rests before its next hop.
fn hop_wait(ms: f32) -> f32 {
    let into = ms % HOP_EVERY_MS;
    if ms < BOUNCE_MS * 3.0 || into < BOUNCE_MS { 0.0 } else { HOP_EVERY_MS - into }
}

fn landing(start: Instant, now: Instant) -> Instant {
    let hops = (now.saturating_duration_since(start).as_secs_f32() * 1000.0 / BOUNCE_MS).ceil();
    start + Duration::from_secs_f32(hops * BOUNCE_MS / 1000.0)
}

fn folder_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned())
}

fn at(x: f32, y: f32, w: f32, h: f32) -> Div {
    div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h))
}

impl Render for Dock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let scale = window.scale_factor();
        let view = window.viewport_size();
        let (width, height) = (f32::from(view.width), f32::from(view.height));
        let m = Self::metrics(&self.settings);
        let theme = self.theme;
        // Bigger icons need a taller surface.
        let wanted = m.window_height();
        if (height - wanted).abs() > 0.5 && self.sent_height != Some(wanted) {
            window.resize(size(view.width, px(wanted)));
            self.sent_height = Some(wanted);
        }
        self.refresh_backdrop(scale, height);

        self.launching.retain(|_, l| match l.end {
            Some(end) => now < end,
            None => now.saturating_duration_since(l.start) < LAUNCH_TIMEOUT,
        });
        self.poofs.retain(|p| now.saturating_duration_since(p.start).as_millis() < 320);

        self.hide.go(if self.wants_to_show() { 0.0 } else { 1.0 }, now);
        let hidden = self.hide.value(now);
        let dragging = self.dragging();
        let magnified = self.settings.magnification
            && self.over_bar
            && !self.menu_open
            && !dragging
            && !self.file_drag
            && hidden < 0.01;
        self.magnify.go(if magnified { 1.0 } else { 0.0 }, now);
        let grow = self.magnify.value(now);
        let lens_wanted = self.backdrop.is_some() && !self.occluded;
        self.lens.go(if lens_wanted { 1.0 } else { 0.0 }, now);
        let lens = if self.backdrop.is_some() { self.lens.value(now) } else { 0.0 };

        let held = self.held.as_ref().filter(|h| h.dragging);
        let dragged = held.and_then(|h| if let Kind::Task(i) = h.kind { Some(i) } else { None });
        let gap = match held {
            Some(h) if !self.left_dock(h.at.1, window) && !self.over_trash(h.at.0) => {
                Some(self.layout.insertion(h.at.0))
            }
            _ => self.drop_gap,
        };
        let layout = Layout::compute(
            &m,
            &Input {
                tasks: (0..self.tasks.len()).filter(|i| Some(*i) != dragged).collect(),
                stacks: self.settings.stacks.len(),
                tray: self.tray_items().count(),
                trash: self.settings.show_trash,
                gap,
                width,
                pointer: self.pointer.0,
                magnify: grow,
            },
        );
        let moved = layout.rest_left != self.layout.rest_left || layout.rest_right != self.layout.rest_right;
        self.layout = layout.clone();
        if moved {
            self.check_overlap();
        }

        // Nothing slides in before the dock has been on screen for a moment.
        let settled = self.placed.is_some_and(|t| now.saturating_duration_since(t).as_millis() > 400);
        if width > 1.0 {
            self.placed.get_or_insert(now);
        }
        let animate = settled && grow < 0.001;
        let left = self.slide("left", layout.left, animate, now);
        let right = self.slide("right", layout.right, animate, now);
        let slots: Vec<(Slot, String, f32)> = layout
            .slots
            .iter()
            .map(|slot| {
                let id = self.id(slot.kind);
                let x = self.slide(&id, slot.x, animate, now);
                (*slot, id, x)
            })
            .collect();
        let shown: std::collections::HashSet<&str> = slots.iter().map(|(_, id, _)| id.as_str()).collect();
        self.slides.retain(|id, _| id == "left" || id == "right" || shown.contains(id.as_str()));

        self.publish(&m, (left, right), hidden, lens, window);

        let bar_bottom = height - m.floating_gap;
        let bar_top = bar_bottom - m.bar_height;
        let base = bar_bottom - m.pad_bottom;
        let mut layer: Vec<AnyElement> = Vec::new();

        if lens < 0.999 {
            layer.push(
                at(left, bar_top, right - left, m.bar_height)
                    .rounded(px(m.bar_radius))
                    .bg(theme.bar)
                    .border_1()
                    .border_color(theme.bar_border)
                    .when(self.liquid() && !self.settings.liquid_edge_lighting, |d| {
                        d.border_color(gpui::transparent_black())
                    })
                    .opacity(1.0 - lens)
                    .into_any_element(),
            );
        }
        if let Some(backdrop) = self.backdrop.clone().filter(|_| lens > 0.001) {
            let material = Material::for_dock(&self.settings);
            layer.push(
                at(left, bar_top, right - left, m.bar_height)
                    .child(Glass {
                        radius: m.bar_radius,
                        material,
                        dark: theme.dark,
                        presence: lens,
                        backdrop,
                    })
                    .into_any_element(),
            );
        }

        let hovered = (self.over_bar && !self.menu_open && !dragging && !self.file_drag && hidden < 0.01)
            .then(|| layout.hit(&m, self.pointer.0))
            .flatten();
        for (slot, _, x) in &slots {
            match slot.kind {
                Kind::Gap => continue,
                Kind::Separator => {
                    let h = (m.bar_height * 0.62).round();
                    layer.push(
                        at((x + slot.w / 2.0).round(), bar_top + (m.bar_height - h) / 2.0, 1.0, h)
                            .bg(theme.separator)
                            .into_any_element(),
                    );
                    continue;
                }
                _ => {}
            }
            let small = if matches!(slot.kind, Kind::Tray(_)) { TRAY_RATIO } else { 1.0 };
            let w = slot.w * small;
            let task = if let Kind::Task(i) = slot.kind { self.tasks.get(i) } else { None };
            let lift = task.map_or(0.0, |t| self.lift(&t.key, now)) * m.icon;
            let pressed = self.held.as_ref().is_some_and(|h| !h.dragging && h.kind == slot.kind);
            let target = self.file_drag && layout.hit(&m, self.pointer.0).is_some_and(|s| s.kind == slot.kind);
            // Tray icons sit where the middle of a full-size icon would be.
            let full = if small < 1.0 { slot.w / TRAY_RATIO } else { w };
            let mut item = at(x + (slot.w - w) / 2.0, base - (full + w) / 2.0 - lift, w, w);
            if let Some(icon) = self.icon(slot.kind, scale, &m) {
                item = item.child(
                    img(icon).size_full().when(pressed, |i| i.opacity(0.6)).when(target, |i| i.opacity(0.75)),
                );
            }
            if let Some(task) = task {
                item = item.children(self.progress(&task.key, w)).children(self.badge(&task.key, w));
                if self.settings.show_indicators && !task.windows.is_empty() {
                    let y = bar_bottom - m.pad_bottom / 2.0 - m.dot / 2.0 + 1.0;
                    layer.push(
                        at(x + (slot.w - m.dot) / 2.0, y, m.dot, m.dot)
                            .rounded(px(m.dot / 2.0))
                            .bg(theme.indicator)
                            .into_any_element(),
                    );
                }
            }
            if let Kind::Tray(i) = slot.kind
                && self.tray_items().nth(i).is_some_and(|t| t.attention())
            {
                let d = (m.icon * 0.14).round().max(6.0);
                item = item.child(at(w - d * 0.6, -d * 0.4, d, d).rounded(px(d / 2.0)).bg(theme.badge));
            }
            layer.push(item.into_any_element());
        }

        if let Some(name) = hovered.and_then(|s| self.name(s.kind)) {
            let slot = hovered.expect("just matched");
            let bottom = base - slot.w - 10.0;
            let half = 220.0f32.min(slot.center()).min(width - slot.center());
            let area = menu::Place {
                x: slot.center() - 60.0,
                y: self.output.height as f32 - height + bottom - 28.0,
                w: 120.0,
                h: 28.0,
            };
            let label_glass = self.backdrop.clone().filter(|_| !self.window_places().iter().any(|w| w.meets(&area)));
            layer.push(
                at(slot.center() - half, bottom - 28.0, half * 2.0, 28.0)
                    .flex()
                    .justify_center()
                    .items_end()
                    .child(
                        div()
                            .relative()
                            .px(px(12.0))
                            .h(px(26.0))
                            .flex()
                            .items_center()
                            .rounded(px(13.0))
                            .map(|d| match label_glass {
                                Some(backdrop) => d.child(Glass::behind(
                                    13.0,
                                    Material::REGULAR,
                                    theme.dark,
                                    backdrop,
                                )),
                                None => d
                                    .bg(theme.label)
                                    .border_1()
                                    .border_color(theme.panel_border)
                                    .shadow_md(),
                            })
                            .text_color(theme.text)
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .whitespace_nowrap()
                            .child(div().max_w(px(half * 2.0 - 24.0)).overflow_hidden().text_ellipsis().child(name)),
                    )
                    .into_any_element(),
            );
        }
        if let (Some(i), Some(h)) = (dragged, self.held.as_ref())
            && let Some(icon) = self.icon(Kind::Task(i), scale, &m)
        {
            layer.push(
                at(h.at.0 - m.icon / 2.0, h.at.1 - m.icon / 2.0, m.icon, m.icon)
                    .opacity(if self.left_dock(h.at.1, window) { 0.6 } else { 0.9 })
                    .child(img(icon).size_full())
                    .into_any_element(),
            );
        }
        for poof in &self.poofs {
            let t = now.saturating_duration_since(poof.start).as_secs_f32() / 0.32;
            for k in 0..7 {
                let angle = k as f32 / 7.0 * std::f32::consts::TAU;
                let far = m.icon * (0.12 + 0.42 * out_cubic(t));
                let r = m.icon * 0.2 * (1.0 - 0.5 * t);
                layer.push(
                    at(poof.x + angle.cos() * far - r, poof.y + angle.sin() * far - r, r * 2.0, r * 2.0)
                        .rounded(px(r))
                        .bg(gpui::white())
                        .opacity(0.75 * (1.0 - t).max(0.0))
                        .into_any_element(),
                );
            }
        }

        let hop = self
            .next_hop(now)
            .filter(|_| self.settings.bounce_on_attention && hidden < 0.99);
        // Still between hops: no need to draw the same picture over and over.
        self.hop_timer = match hop {
            Some(ms) if ms > 0.0 => self.after(ms.ceil() as i32, cx, |_| {}),
            _ => None,
        };
        if self.hide.running(now)
            || self.magnify.running(now)
            || self.lens.running(now)
            || self.slides.values().any(|a| a.running(now))
            || (self.settings.bounce_on_launch && !self.launching.is_empty())
            || !self.poofs.is_empty()
            || hop == Some(0.0)
            || (!settled && width > 1.0)
        {
            window.request_animation_frame();
        }

        let offset = hidden * (m.bar_height + m.floating_gap + 18.0);
        div()
            .id("dock")
            .size_full()
            .font_family(crate::theme::font())
            .on_mouse_move(cx.listener(|dock, e: &MouseMoveEvent, window, cx| {
                dock.pointer_moved(f32::from(e.position.x), f32::from(e.position.y), window, cx)
            }))
            .on_hover(cx.listener(|dock, over: &bool, _, cx| {
                if !*over && !dock.dragging() {
                    dock.pointer_left(cx);
                }
            }))
            .on_any_mouse_down(cx.listener(|dock, e, window, cx| dock.mouse_down(e, window, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|dock, e, window, cx| dock.mouse_up(e, window, cx)),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|dock, e, window, cx| dock.mouse_up(e, window, cx)),
            )
            .on_scroll(cx.listener(|dock, e, _, cx| dock.scrolled(e, cx)))
            .on_drag_move(cx.listener(|dock, e: &gpui::DragMoveEvent<ExternalPaths>, _, cx| {
                let x = f32::from(e.event.position.x);
                dock.pointer = (x, f32::from(e.event.position.y));
                dock.file_drag = true;
                let app = |p: &PathBuf| p.extension().is_some_and(|e| e == "desktop");
                let apps_only = e.drag(cx).paths().iter().all(app);
                dock.drop_gap = apps_only.then(|| dock.layout.insertion(x));
                cx.notify();
            }))
            .on_drop(cx.listener(|dock, paths: &ExternalPaths, _, cx| {
                dock.dropped(paths, cx);
                cx.notify();
            }))
            .child(
                at(0.0, offset, width, height)
                    .opacity(1.0 - ((hidden - 0.85).max(0.0) / 0.15))
                    .children(layer),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rests_between_hops_until_the_next_one() {
        assert_eq!(hop_wait(0.0), 0.0);
        assert_eq!(hop_wait(BOUNCE_MS * 3.0 - 1.0), 0.0);
        assert_eq!(hop_wait(5000.0), 1000.0);
        assert_eq!(hop_wait(6100.0), 0.0);
        assert_eq!(hop_wait(7000.0), 5000.0);
    }
}
