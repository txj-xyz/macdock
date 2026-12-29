//! The settings window, after the demo app of rust-glass: the wallpaper, a
//! floating sidebar of glass, dark cards and glass controls.

use crate::anim::{Anim, out_cubic};
use crate::dock::Dock;
use crate::glass::{self, Glass, Material};
use crate::settings::Settings;
use crate::wm::{WindowBlur, Shape};
use crate::{apps, icons, screen, wallpaper};
use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, CursorStyle, Div, Entity, Font, FontWeight,
    GlassBackdrop, Hsla, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement as _, PathPromptOptions, Pixels, Render, RenderImage, ResizeEdge,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Subscription, TextRun,
    Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowHandle,
    WindowOptions, canvas, div, font, img, prelude::FluentBuilder as _, px, rgb, rgba, size,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

/// Name and icon, drawn in a box of 24.
const PAGES: [(&str, &str); 5] = [
    ("General", r#"<path d="M4 7h9M19 7h1M4 17h1M11 17h9"/><circle cx="16" cy="7" r="3"/><circle cx="8" cy="17" r="3"/>"#),
    ("Appearance", r#"<path d="M12 3c4 5 6.5 8 6.5 11.5a6.5 6.5 0 0 1-13 0C5.500 11 8 8 12 3z"/>"#),
    ("Hiding", r#"<rect x="3" y="4" width="18" height="16" rx="3"/><path d="M7 16h10"/>"#),
    ("Behavior", r#"<path d="M6 3l13 10-6 1-3 6z"/>"#),
    ("Items", r#"<rect x="4" y="4" width="6.500" height="6.500" rx="1.500"/><rect x="13.500" y="4" width="6.500" height="6.500" rx="1.500"/><rect x="4" y="13.500" width="6.500" height="6.500" rx="1.500"/><rect x="13.500" y="13.500" width="6.500" height="6.500" rx="1.500"/>"#),
];
const RADIUS: f32 = 22.0;
const TEXT: f32 = 14.0;

struct Slider {
    id: &'static str,
    from: i32,
    to: i32,
    set: fn(&mut Settings, i32),
}

/// What the glass bends. The window itself is see-through, so this has to be
/// the very part of the wallpaper that is behind it.
struct Scene {
    at: Option<(i32, i32)>,
    size: (u32, u32),
    desk: Arc<image::RgbaImage>,
    /// None while other windows are behind this one: nobody but KWin can see
    /// those, so the panels are frosted instead.
    behind: Option<Arc<GlassBackdrop>>,
    /// For the sample of the dock's glass, which always shows a wallpaper.
    sample: Arc<GlassBackdrop>,
}

const TITLE: &str = "Dock Settings";

pub struct SettingsWindow {
    dock: Entity<Dock>,
    page: usize,
    outputs: Vec<String>,
    mac_themes: Vec<String>,
    vicinae: bool,
    dragging: Option<(Slider, Rc<Cell<Bounds<Pixels>>>)>,
    /// The switch or button that is held down.
    held: Option<SharedString>,
    motion: RefCell<HashMap<String, Anim>>,
    scene: Option<Scene>,
    blur: Option<WindowBlur>,
    glyphs: HashMap<(usize, bool, u32), Arc<RenderImage>>,
    seen: Settings,
    seen_tray: usize,
    _changes: Subscription,
}

pub fn open(dock: Entity<Dock>, cx: &mut App) -> gpui::Task<anyhow::Result<WindowHandle<SettingsWindow>>> {
    let bounds = Bounds::centered(None, size(px(920.0), px(680.0)), cx);
    let options = WindowOptions {
        titlebar: Some(gpui::TitlebarOptions {
            title: Some(TITLE.into()),
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(760.0), px(480.0))),
        app_id: Some("macdock".into()),
        window_background: WindowBackgroundAppearance::Transparent,
        window_decorations: Some(WindowDecorations::Client),
        inactive_frame_interval: None,
        ..Default::default()
    };
    cx.open_window(options, move |_, cx| {
        cx.new(|cx| SettingsWindow {
            // The dock redraws for every move of the pointer. This window only
            // cares about the settings and the wallpaper.
            _changes: cx.observe(&dock, |this: &mut Self_, dock, cx| {
                let dock = dock.read(cx);
                let same_desk = match (&this.scene, dock.desk()) {
                    (Some(scene), Some(desk)) => {
                        Arc::ptr_eq(&scene.desk, &desk) && scene.at == dock.on_wallpaper(TITLE)
                    }
                    (None, None) => true,
                    _ => false,
                };
                let tray = dock.tray_count();
                if this.seen != *dock.settings() || !same_desk || this.seen_tray != tray {
                    this.seen_tray = tray;
                    this.seen = dock.settings().clone();
                    cx.notify();
                }
            }),
            seen: dock.read(cx).settings().clone(),
            seen_tray: dock.read(cx).tray_count(),
            dock,
            page: 0,
            outputs: screen::outputs().into_iter().map(|o| o.name).collect(),
            mac_themes: icons::mac_themes(),
            vicinae: which("vicinae"),
            dragging: None,
            held: None,
            motion: RefCell::default(),
            scene: None,
            blur: None,
            glyphs: HashMap::new(),
        })
    })
}
type Self_ = SettingsWindow;

fn which(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
}

fn autostart_file() -> PathBuf {
    crate::settings::config_dir().join("autostart/macdock.desktop")
}

fn set_autostart(on: bool) -> std::io::Result<()> {
    let path = autostart_file();
    if !on {
        return std::fs::remove_file(path);
    }
    std::fs::create_dir_all(path.parent().expect("has a folder"))?;
    let exec = std::env::current_exe()?;
    std::fs::write(
        path,
        format!(
            "[Desktop Entry]\nType=Application\nName=MacDock\nComment=macOS-style dock for KDE Plasma\n\
             Exec={}\nIcon=macdock\nTerminal=false\nX-KDE-autostart-phase=2\n\
             X-KDE-Wayland-Interfaces=org_kde_plasma_window_management\n",
            exec.display()
        ),
    )
}

impl SettingsWindow {
    fn change(&self, f: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        self.dock.update(cx, |dock, cx| dock.change(f, cx));
    }

    fn slide(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some((slider, bounds)) = &self.dragging else { return };
        let b = bounds.get();
        let t = f32::from(x - b.left()) / f32::from(b.size.width).max(1.0);
        let value = slider.from + ((slider.to - slider.from) as f32 * t.clamp(0.0, 1.0)).round() as i32;
        let set = slider.set;
        self.dock.update(cx, |dock, cx| dock.preview(|s| set(s, value), cx));
    }
}

/// A piece of a page. Rows between two titles share a card.
enum Part {
    Title(String),
    Row(AnyElement),
    /// A strip of the dock's glass.
    Sample,
}
impl From<Div> for Part {
    fn from(d: Div) -> Self {
        Self::Row(d.into_any_element())
    }
}

/// The look of the controls, for the current theme.
struct Ui<'a> {
    dark: bool,
    text: Hsla,
    quiet: Hsla,
    line: Hsla,
    /// Tracks and unselected controls.
    fill: Hsla,
    accent: Hsla,
    backdrop: Option<Arc<GlassBackdrop>>,
    sample: Option<Arc<GlassBackdrop>>,
    kwin_glass: bool,
    motion: &'a RefCell<HashMap<String, Anim>>,
    held: Option<SharedString>,
    now: Instant,
    window: &'a Window,
}

impl Ui<'_> {
    /// Glass behind the content of a `relative` parent.
    fn pane(&self, radius: f32, material: Material) -> Div {
        match self.backdrop.clone() {
            Some(backdrop) => Glass::behind(radius, material, self.dark, backdrop),
            None => div()
                .absolute()
                .inset_0()
                .rounded(px(radius))
                .border_1()
                .border_color(gpui::white().opacity(if self.dark { 0.16 } else { 0.5 }))
                .bg(if self.dark { rgba(0x3a3a3c80) } else { rgba(0xf2f2f780) }),
        }
    }

    fn button_material(&self) -> Material {
        Material {
            shadow: 0.0,
            // On a white card the dark edge would be a black outline.
            dark_edge: if self.dark { Material::REGULAR.dark_edge } else { 0.0 },
            ..Material::REGULAR
        }
    }

    /// The value on its way to `target`.
    fn moved(&self, id: impl Into<String>, target: f32) -> f32 {
        let mut motion = self.motion.borrow_mut();
        let anim = motion.entry(id.into()).or_insert_with(|| Anim::at(target, 220.0, out_cubic));
        anim.go(target, self.now);
        anim.value(self.now)
    }

    fn width(&self, text: &str) -> f32 {
        let run = TextRun {
            len: text.len(),
            font: Font { weight: FontWeight::SEMIBOLD, ..font(crate::theme::font()) },
            color: Default::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = self.window.text_system().shape_line(text.to_string().into(), px(13.0), &[run], None);
        f32::from(line.width())
    }

    /// The white capsule of sliders and switches: solid at rest, a lens while
    /// it is held, as in rust-glass.
    fn knob(&self, x: f32, y: f32, lift: f32) -> Div {
        let (w, h) = (36.0 + 14.8 * lift, 23.0 + 10.8 * lift);
        div()
            .absolute()
            .left(px(x - w / 2.0))
            .top(px(y - h / 2.0))
            .w(px(w))
            .h(px(h))
            .when(lift > 0.01, |d| d.child(self.pane(h / 2.0, Material::LENS)))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(h / 2.0))
                    .bg(gpui::white().opacity(1.0 - 0.72 * lift))
                    .when(lift < 0.5, |d| d.shadow_sm()),
            )
    }

    fn row(&self, label: &str, enabled: bool, control: impl IntoElement) -> Div {
        self.labelled(div().flex_1().min_w(px(120.0)).child(label.to_string()), enabled, control)
    }

    fn labelled(&self, label: Div, enabled: bool, control: impl IntoElement) -> Div {
        div()
            .min_h(px(48.0))
            .py(px(8.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .when(!enabled, |d| d.opacity(0.4))
            .child(label)
            .child(control)
    }

    fn note(&self, text: &str) -> Div {
        div().py(px(10.0)).text_size(px(13.0)).text_color(self.quiet).child(text.to_string())
    }

    fn button(&self, id: impl Into<SharedString>, text: impl Into<SharedString>, on: bool) -> Stateful<Div> {
        div()
            .id(id.into())
            .relative()
            .h(px(32.0))
            .px(px(15.0))
            .flex()
            .flex_none()
            .items_center()
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .child(self.pane(16.0, self.button_material()))
            .when(on, |d| {
                d.text_color(gpui::white())
                    .child(div().absolute().inset_0().rounded(px(16.0)).bg(self.accent.opacity(0.82)))
            })
            .hover(|s| s.opacity(0.85))
            .child(div().relative().child(text.into()))
    }

    fn toggle(
        &self,
        label: &'static str,
        on: bool,
        enabled: bool,
        set: fn(&mut Settings, bool),
        cx: &mut Context<SettingsWindow>,
    ) -> Part {
        self.switch(label, on, enabled, move |this, cx| this.change(|s| set(s, !on), cx), cx)
    }

    fn switch(
        &self,
        label: &'static str,
        on: bool,
        enabled: bool,
        click: impl Fn(&mut SettingsWindow, &mut Context<SettingsWindow>) + 'static,
        cx: &mut Context<SettingsWindow>,
    ) -> Part {
        let t = self.moved(format!("{label} on"), if on { 1.0 } else { 0.0 });
        let held = self.held.as_ref().is_some_and(|h| h == label);
        let lift = self.moved(format!("{label} lift"), if held { 1.0 } else { 0.0 });
        let part = |color: Hsla| div().absolute().inset_0().rounded(px(13.5)).bg(color);
        let track = div()
            .id(label)
            .relative()
            .w(px(60.0))
            .h(px(27.0))
            .flex_none()
            .child(part(self.fill))
            .child(part(Hsla::from(rgb(0x34c759)).opacity(t)))
            .child(self.knob(20.0 + 20.0 * t, 13.5, lift))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.held = Some(label.into());
                            cx.notify();
                        }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| click(this, cx)))
            });
        self.row(label, enabled, track).into()
    }

    #[allow(clippy::too_many_arguments)]
    fn slider(
        &self,
        label: &'static str,
        unit: &str,
        value: i32,
        range: (i32, i32),
        enabled: bool,
        set: fn(&mut Settings, i32),
        cx: &mut Context<SettingsWindow>,
    ) -> Part {
        const W: f32 = 260.0;
        let (from, to) = range;
        let t = ((value - from) as f32 / (to - from).max(1) as f32).clamp(0.0, 1.0);
        let held = self.held.as_ref().is_some_and(|h| h == label);
        let lift = self.moved(format!("{label} lift"), if held { 1.0 } else { 0.0 });
        let x = 18.0 + (W - 36.0) * t;
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let (seen, grabbed) = (bounds.clone(), bounds);
        let bar = |w: f32, color: Hsla| {
            div().absolute().left(px(0.0)).top(px(13.0)).w(px(w)).h(px(6.0)).rounded(px(3.0)).bg(color)
        };
        let track = div()
            .id(label)
            .relative()
            .w(px(W))
            .h(px(32.0))
            .child(canvas(move |b, _, _| seen.set(b), |_, _, _, _| {}).absolute().size_full())
            .child(bar(W, self.fill))
            .child(bar(x, self.accent))
            .child(self.knob(x, 16.0, lift))
            .when(enabled, |d| {
                d.cursor_pointer().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        let slider = Slider { id: label, from, to, set };
                        this.dragging = Some((slider, grabbed.clone()));
                        this.held = Some(label.into());
                        this.slide(e.position.x, cx);
                        cx.notify();
                    }),
                )
            });
        let control = div().flex().items_center().gap(px(12.0)).child(track).child(
            div().w(px(62.0)).text_right().text_color(self.quiet).child(format!("{value}{unit}")),
        );
        self.row(label, enabled, control).into()
    }

    /// A capsule of options with a piece of glass on the chosen one. Options
    /// that do not fit next to each other become buttons.
    fn choice(
        &self,
        label: &'static str,
        options: Vec<(SharedString, bool, Rc<dyn Fn(&mut Settings)>)>,
        cx: &mut Context<SettingsWindow>,
    ) -> Part {
        let widths: Vec<f32> = options.iter().map(|o| self.width(&o.0).ceil() + 30.0).collect();
        let total: f32 = widths.iter().sum();
        if total > 440.0 {
            let buttons = options.into_iter().enumerate().map(|(i, (text, on, set))| {
                self.button(format!("{label}{i}"), text, on)
                    .on_click(cx.listener(move |this, _, _, cx| this.change(|s| set(s), cx)))
            });
            let control = div().flex().flex_wrap().justify_end().gap(px(6.0)).max_w(px(420.0));
            return self.row(label, true, control.children(buttons.collect::<Vec<_>>())).into();
        }
        let mut control = div()
            .relative()
            .flex()
            .flex_none()
            .w(px(total))
            .h(px(34.0))
            .rounded(px(17.0))
            .bg(self.fill.opacity(0.55));
        if let Some(chosen) = options.iter().position(|o| o.1) {
            let x = self.moved(format!("{label} x"), widths[..chosen].iter().sum());
            let w = self.moved(format!("{label} w"), widths[chosen]);
            control = control.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(0.0))
                    .w(px(w))
                    .h(px(34.0))
                    .child(self.pane(17.0, self.button_material()))
                    .child(div().absolute().inset_0().rounded(px(17.0)).bg(gpui::white().opacity(
                        if self.dark { 0.14 } else { 0.5 },
                    ))),
            );
        }
        let cells = options.into_iter().enumerate().map(|(i, (text, on, set))| {
            div()
                .id(SharedString::from(format!("{label}{i}")))
                .relative()
                .w(px(widths[i]))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .whitespace_nowrap()
                .text_size(px(13.0))
                .cursor_pointer()
                .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                .text_color(if on { self.text } else { self.quiet })
                .child(text)
                .on_click(cx.listener(move |this, _, _, cx| this.change(|s| set(s), cx)))
        });
        self.row(label, true, control.children(cells.collect::<Vec<_>>())).into()
    }

    /// Dark, almost solid, as rust-glass's demo keeps text readable.
    fn card(&self, rows: Vec<AnyElement>) -> Div {
        let last = rows.len().saturating_sub(1);
        div()
            .relative()
            .px(px(18.0))
            .py(px(4.0))
            .mb(px(14.0))
            .rounded(px(RADIUS))
            .bg(if self.dark { rgba(0x1f1f1f99) } else { rgba(0xffffffa6) })
            .children(rows.into_iter().enumerate().map(|(i, row)| {
                div()
                    .when(i < last, |d| d.border_b_1().border_color(self.line))
                    .child(row)
            }))
    }
}

fn number(value: i32, current: i32, set: fn(&mut Settings, i32)) -> (bool, Rc<dyn Fn(&mut Settings)>) {
    (value == current, Rc::new(move |s| set(s, value)))
}

impl SettingsWindow {
    fn general(&self, ui: &Ui, s: &Settings, cx: &mut Context<Self>) -> Vec<Part> {
        let mut screens: Vec<(SharedString, bool, Rc<dyn Fn(&mut Settings)>)> = vec![(
            "Primary".into(),
            s.screen_name.is_empty(),
            Rc::new(|s| s.screen_name.clear()),
        )];
        for name in &self.outputs {
            let set = name.clone();
            screens.push((
                name.clone().into(),
                *name == s.screen_name,
                Rc::new(move |s| s.screen_name = set.clone()),
            ));
        }
        vec![
            Part::Title("Dock".into()),
            ui.slider("Size", "", s.icon_size, (24, 128), true, |s, v| s.icon_size = v, cx),
            ui.toggle("Magnification", s.magnification, true, |s, v| s.magnification = v, cx),
            ui.slider(
                "Magnified size",
                "",
                s.magnified_size,
                (s.icon_size.max(24), 192),
                s.magnification,
                |s, v| s.magnified_size = v,
                cx,
            ),
            ui.slider("Corner roundness", "%", s.corner_roundness, (0, 100), true, |s, v| s.corner_roundness = v, cx),
            ui.slider("Distance from screen edge", " px", s.floating_gap, (0, 48), true, |s, v| s.floating_gap = v, cx),
            ui.choice("Screen", screens, cx),
            Part::Title("Startup".into()),
            ui.switch(
                "Launch Dock at login",
                autostart_file().exists(),
                true,
                |_, cx| {
                    if let Err(error) = set_autostart(!autostart_file().exists()) {
                        log::error!("could not change the login item: {error}");
                    }
                    cx.notify();
                },
                cx,
            ),
        ]
    }

    fn appearance(&self, ui: &Ui, s: &Settings, cx: &mut Context<Self>) -> Vec<Part> {
        let material = |v| number(v, s.glass_material, |s, v| s.glass_material = v);
        let colors = |v| number(v, s.theme, |s, v| s.theme = v);
        let named = |name: &str, (on, set): (bool, Rc<dyn Fn(&mut Settings)>)| (name.to_string().into(), on, set);
        let liquid = s.glass_material == 1 && s.blur_behind;
        let preset = |style| {
            let mut wanted = s.clone();
            glass::preset(&mut wanted, style);
            let set: Rc<dyn Fn(&mut Settings)> = Rc::new(move |s| glass::preset(s, style));
            (wanted == *s, set)
        };
        let mut list = vec![
            Part::Title("Theme".into()),
            ui.choice(
                "Style",
                vec![
                    named("Liquid Glass", material(1)),
                    named("Frosted", material(0)),
                    named("Flat Dark", material(2)),
                    named("Flat Light", material(3)),
                ],
                cx,
            ),
            ui.choice(
                "Colors",
                vec![named("Follow system", colors(0)), named("Light", colors(1)), named("Dark", colors(2))],
                cx,
            ),
            ui.toggle("Translucent", s.blur_behind, s.glass_material < 2, |s, v| s.blur_behind = v, cx),
            Part::Title("Liquid Glass".into()),
            Part::Sample,
            ui.choice(
                "Preset",
                vec![
                    named("rust-glass Clear", preset(0)),
                    named("rust-glass Regular", preset(1)),
                ],
                cx,
            ),
            ui.slider("Refraction", "", s.liquid_refraction, (0, 20), liquid, |s, v| s.liquid_refraction = v, cx),
            ui.slider("Bevel width", "", s.liquid_edge_size, (0, 20), liquid, |s, v| s.liquid_edge_size = v, cx),
            ui.slider("Color fringing", "", s.liquid_fringing, (0, 20), liquid, |s, v| s.liquid_fringing = v, cx),
            ui.slider("Frost", "", s.liquid_blur, (1, 15), liquid, |s, v| s.liquid_blur = v, cx),
            ui.toggle("Edge lighting", s.liquid_edge_lighting, liquid, |s, v| s.liquid_edge_lighting = v, cx),
            ui.note(if ui.kwin_glass {
                "KWin draws the Dock’s glass out of whatever is behind it. Changes show on the Dock right away."
            } else {
                "The strip above is the Dock’s own glass, which only bends the wallpaper. With KWin’s Glass effect (kwin-effects-glass) it bends windows as well."
            }).into(),
            Part::Title("Icons".into()),
            ui.toggle(
                "macOS-style icons",
                s.mac_icons,
                !self.mac_themes.is_empty(),
                |s, v| s.mac_icons = v,
                cx,
            ),
        ];
        if self.mac_themes.is_empty() {
            list.push(
                ui.note("These need an icon theme such as MacTahoe or WhiteSur. None is installed.").into(),
            );
        } else if s.mac_icons && self.mac_themes.len() > 1 {
            let mut sets = vec![(
                "Automatic".into(),
                s.mac_icon_theme.is_empty(),
                Rc::new(|s: &mut Settings| s.mac_icon_theme.clear()) as Rc<dyn Fn(&mut Settings)>,
            )];
            for name in &self.mac_themes {
                let set = name.clone();
                sets.push((
                    name.clone().into(),
                    *name == s.mac_icon_theme,
                    Rc::new(move |s| s.mac_icon_theme = set.clone()),
                ));
            }
            list.push(ui.choice("Icon set", sets, cx));
        }
        list.push(ui.toggle("Use my own icons", s.custom_icons, true, |s, v| s.custom_icons = v, cx));
        if s.custom_icons {
            list.push(
                ui.row(
                    "Files named after the app, as .png, .svg or .icns",
                    true,
                    ui.button("icons", "Open Icons Folder", false).on_click(|_, _, _| {
                        let folder = icons::Icons::custom_folder();
                        std::fs::create_dir_all(&folder).ok();
                        apps::open(&folder.to_string_lossy());
                    }),
                ).into(),
            );
        }
        list
    }

    fn hiding(&self, ui: &Ui, s: &Settings, cx: &mut Context<Self>) -> Vec<Part> {
        let hides = s.auto_hide || s.dodge_windows;
        let mut list = vec![
            Part::Title("Hiding".into()),
            ui.toggle("Automatically hide and show the Dock", s.auto_hide, true, |s, v| s.auto_hide = v, cx),
            ui.toggle(
                "Hide when a window overlaps the Dock",
                s.dodge_windows,
                !s.auto_hide,
                |s, v| s.dodge_windows = v,
                cx,
            ),
            ui.toggle(
                "Only dodge the active window",
                s.dodge_active_only,
                !s.auto_hide && s.dodge_windows,
                |s, v| s.dodge_active_only = v,
                cx,
            ),
            ui.slider("Reveal delay", " ms", s.show_delay, (0, 2000), hides, |s, v| s.show_delay = v / 10 * 10, cx),
            ui.slider("Hide delay", " ms", s.hide_delay, (0, 3000), hides, |s, v| s.hide_delay = v / 10 * 10, cx),
            Part::Title("Meta Key".into()),
            ui.toggle("Meta key shows the Dock", s.meta_reveals_dock, true, |s, v| s.meta_reveals_dock = v, cx),
        ];
        let command = |name: &str, command: &'static str| {
            (
                name.to_string().into(),
                s.meta_launcher_command == command,
                Rc::new(move |s: &mut Settings| s.meta_launcher_command = command.into())
                    as Rc<dyn Fn(&mut Settings)>,
            )
        };
        let mut launchers = vec![command("Plasma launcher", "")];
        if self.vicinae {
            launchers.push(command("Vicinae", "vicinae toggle"));
        }
        let own = !["", "vicinae toggle"].contains(&s.meta_launcher_command.as_str());
        if own {
            launchers.push((s.meta_launcher_command.clone().into(), true, Rc::new(|_| {})));
        }
        list.push(ui.choice("Meta key opens", launchers, cx));
        list.push(
            ui.note("For another command, set metaLauncherCommand in ~/.config/macdockrc and restart the Dock.").into(),
        );
        list
    }

    fn behavior(&self, ui: &Ui, s: &Settings, cx: &mut Context<Self>) -> Vec<Part> {
        vec![
            Part::Title("Windows".into()),
            ui.toggle("Click the active app to minimize it", s.click_to_minimize, true, |s, v| s.click_to_minimize = v, cx),
            ui.toggle("Scroll on an icon to cycle windows", s.scroll_to_cycle, true, |s, v| s.scroll_to_cycle = v, cx),
            ui.toggle("Only show windows of the current desktop", s.current_desktop_only, true, |s, v| s.current_desktop_only = v, cx),
            Part::Title("Indicators & Animation".into()),
            ui.toggle("Show indicators for open apps", s.show_indicators, true, |s, v| s.show_indicators = v, cx),
            ui.toggle("Show notification badges", s.show_badges, true, |s, v| s.show_badges = v, cx),
            ui.toggle("Animate opening apps", s.bounce_on_launch, true, |s, v| s.bounce_on_launch = v, cx),
            ui.toggle("Bounce apps that need attention", s.bounce_on_attention, true, |s, v| s.bounce_on_attention = v, cx),
        ]
    }

    fn items(&self, ui: &Ui, s: &Settings, cx: &mut Context<Self>) -> Vec<Part> {
        type Remove = fn(&mut Settings, &str);
        type Icon = Option<Arc<RenderImage>>;
        let rows = |title: &str, names: Vec<(String, Icon)>, button: &'static str, remove: Remove| {
            let mut out = vec![Part::Title(title.to_string())];
            if names.is_empty() {
                out.push(ui.note("None").into());
            }
            for (key, icon) in names {
                let id = format!("{title}{key}");
                let label = div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(div().size(px(28.0)).flex_none().children(icon.map(|i| img(i).size_full())))
                    .child(div().flex_1().min_w(px(0.0)).child(key.clone()));
                let control = ui.button(id, button, false).on_click(
                    cx.listener(move |this, _, _, cx| this.change(|s| remove(s, &key), cx)),
                );
                out.push(ui.labelled(label, true, control).into());
            }
            out
        };
        let size = (28.0 * ui.window.scale_factor()).ceil() as u32;
        let dock = self.dock.read(cx);
        let folders = s.stacks.iter().map(|k| (k.clone(), dock.stack_icon(k, size))).collect();
        let hidden = |list: &[String]| -> Vec<(String, Icon)> {
            list.iter().map(|k| (k.clone(), dock.hidden_icon(k, size))).collect()
        };
        let (hidden_apps, hidden_tray) = (hidden(&s.hidden_apps), hidden(&s.hidden_tray_items));
        let mut stacks = rows("Folder Stacks", folders, "Remove", |s, k| s.stacks.retain(|p| p != k));
        let hidden = rows("Hidden Apps", hidden_apps, "Show", |s, k| s.hidden_apps.retain(|p| p != k));
        let tray = rows("Hidden Background Apps", hidden_tray, "Show", |s, k| {
            s.hidden_tray_items.retain(|p| p != k)
        });
        stacks.push(
            div()
                .pt(px(8.0))
                .flex()
                .child(ui.button("add folder", "Add Folder…", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        let picked = cx.prompt_for_paths(PathPromptOptions {
                            files: false,
                            directories: true,
                            multiple: true,
                            prompt: Some("Add to Dock".into()),
                        });
                        let dock = this.dock.clone();
                        cx.spawn(async move |_, cx| {
                            let Ok(Ok(Some(paths))) = picked.await else { return };
                            dock.update(cx, |dock, cx| {
                                dock.change(
                                    |s| {
                                        for path in paths {
                                            let path = path.to_string_lossy().into_owned();
                                            if !s.stacks.contains(&path) {
                                                s.stacks.push(path);
                                            }
                                        }
                                    },
                                    cx,
                                )
                            });
                        })
                        .detach();
                    },
                ))).into(),
        );
        let mut list = vec![
            Part::Title("Shown in the Dock".into()),
            ui.toggle("Show background apps", s.show_tray, true, |s, v| s.show_tray = v, cx),
            ui.toggle("Show Trash", s.show_trash, true, |s, v| s.show_trash = v, cx),
            ui.note("Drag a .desktop file or a running app among the pinned ones to pin it, and drag an icon off the Dock to remove it.").into(),
        ];
        list.extend(stacks);
        list.extend(hidden);
        list.extend(tray);
        list
    }
}

impl SettingsWindow {
    fn cards(&self, ui: &Ui, s: &Settings, parts: Vec<Part>) -> Vec<AnyElement> {
        let mut out: Vec<AnyElement> = Vec::new();
        let mut rows: Vec<AnyElement> = Vec::new();
        for part in parts {
            if !matches!(part, Part::Row(_)) && !rows.is_empty() {
                out.push(ui.card(std::mem::take(&mut rows)).into_any_element());
            }
            match part {
                Part::Row(row) => rows.push(row),
                Part::Title(title) => out.push(
                    div()
                        .flex()
                        .mb(px(8.0))
                        .child(
                            div()
                                .relative()
                                .px(px(14.0))
                                .py(px(5.0))
                                .child(ui.pane(14.0, ui.button_material()))
                                .child(div().relative().font_weight(FontWeight::SEMIBOLD).child(title)),
                        )
                        .into_any_element(),
                ),
                // The Dock itself shows the changes, and this could not.
                Part::Sample if ui.kwin_glass => {}
                Part::Sample => {
                    let m = Dock::metrics(s);
                    let tile = |c: u32| {
                        div()
                            .size(px(m.icon.min(64.0)))
                            .flex_none()
                            .rounded(px(m.icon.min(64.0) * 0.23))
                            .bg(rgb(c))
                    };
                    let bar = div()
                        .relative()
                        .h(px(m.bar_height.min(84.0)))
                        .px(px(m.gap.max(8.0)))
                        .flex()
                        .items_center()
                        .gap(px(m.gap))
                        .map(|d| match ui.sample.clone().filter(|_| s.glass_material == 1 && s.blur_behind) {
                            Some(backdrop) => d.child(Glass::behind(
                                m.bar_radius,
                                Material::for_dock(s),
                                ui.dark,
                                backdrop,
                            )),
                            None => d.rounded(px(m.bar_radius)).bg(ui.fill),
                        })
                        .child(tile(0x0a84ff))
                        .child(div().w(px(200.0)))
                        .child(tile(0x34c759));
                    out.push(
                        div()
                            .h(px(120.0))
                            .mb(px(14.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(bar)
                            .into_any_element(),
                    );
                }
            }
        }
        if !rows.is_empty() {
            out.push(ui.card(rows).into_any_element());
        }
        out
    }

    fn refresh_scene(&mut self, window: &Window, cx: &App) {
        let dock = self.dock.read(cx);
        let Some(desk) = dock.desk() else {
            self.scene = None;
            return;
        };
        let at = dock.on_wallpaper(TITLE);
        let (view, scale) = (window.viewport_size(), window.scale_factor());
        let wanted = |v: Pixels| ((f32::from(v) * scale).round() as u32).max(1);
        let size = (wanted(view.width), wanted(view.height));
        let same = |s: &Scene| s.size == size && Arc::ptr_eq(&s.desk, &desk);
        if self.scene.as_ref().is_some_and(|s| same(s) && s.at == at) {
            return;
        }
        let behind = at.map(|(x, y)| wallpaper::crop(&desk, x, y, size.0, size.1));
        let sample = match (&behind, &self.scene) {
            (Some(behind), _) => behind.clone(),
            (None, Some(old)) if same(old) => old.sample.clone(),
            _ => wallpaper::fill(&desk, size.0, size.1),
        };
        self.scene = Some(Scene { at, size, desk, behind, sample });
    }

    fn glyph(&mut self, page: usize, dark: bool, scale: f32) -> Option<Arc<RenderImage>> {
        let pixels = (20.0 * scale).ceil() as u32;
        if let Some(image) = self.glyphs.get(&(page, dark, pixels)) {
            return Some(image.clone());
        }
        let color = if dark { "#f5f5f7" } else { "#1d1d1f" };
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="{color}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">{}</svg>"#,
            PAGES[page].1
        );
        let image = icons::to_image(icons::rasterize_svg(svg.as_bytes(), pixels, None).ok()?);
        self.glyphs.insert((page, dark, pixels), image.clone());
        Some(image)
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        if self.held.take().is_some() {
            cx.notify();
        }
        if let Some((slider, _)) = self.dragging.take() {
            log::debug!("{} changed", slider.id);
            self.change(|_| {}, cx);
        }
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (settings, theme) = {
            let dock = self.dock.read(cx);
            (dock.settings().clone(), dock.theme())
        };
        let (dark, scale) = (theme.dark, window.scale_factor());
        self.refresh_scene(window, cx);
        if self.blur.is_none() {
            self.blur = self.dock.read(cx).wm().and_then(|wm| wm.blur_for(window));
        }
        if let Some(blur) = &mut self.blur {
            let view = window.viewport_size();
            let (w, h) = (f32::from(view.width) as i32, f32::from(view.height) as i32);
            blur.set(Shape { x: 0, y: 0, w, h, radius: RADIUS as i32 + 6 });
        }
        let glyphs: Vec<_> = (0..PAGES.len()).map(|i| self.glyph(i, dark, scale)).collect();
        let mono = |a: f32| if dark { gpui::white().opacity(a) } else { gpui::black().opacity(a) };
        let ui = Ui {
            dark,
            text: theme.text,
            quiet: mono(0.55),
            line: mono(0.1),
            fill: mono(if dark { 0.236 } else { 0.14 }),
            accent: theme.accent,
            backdrop: self.scene.as_ref().and_then(|s| s.behind.clone()),
            sample: self.scene.as_ref().map(|s| s.sample.clone()),
            kwin_glass: self.dock.read(cx).kwin_draws_glass(),
            motion: &self.motion,
            held: self.held.clone(),
            now: Instant::now(),
            window,
        };
        let parts = match self.page {
            0 => self.general(&ui, &settings, cx),
            1 => self.appearance(&ui, &settings, cx),
            2 => self.hiding(&ui, &settings, cx),
            3 => self.behavior(&ui, &settings, cx),
            _ => self.items(&ui, &settings, cx),
        };
        let content = self.cards(&ui, &settings, parts);
        let y = ui.moved("page", self.page as f32 * 42.0);
        let pages = PAGES.iter().zip(glyphs).enumerate().map(|(i, ((name, _), glyph))| {
            div()
                .id(*name)
                .relative()
                .h(px(38.0))
                .mb(px(4.0))
                .px(px(14.0))
                .flex()
                .items_center()
                .gap(px(12.0))
                .cursor_pointer()
                .child(div().size(px(20.0)).children(glyph.map(|g| img(g).size_full())))
                .child(*name)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.page = i;
                    cx.notify();
                }))
        });
        let sidebar = div()
            .relative()
            .w(px(220.0))
            .flex_none()
            .p(px(12.0))
            .flex()
            .flex_col()
            .font_weight(FontWeight::MEDIUM)
            .child(ui.pane(RADIUS, Material::REGULAR))
            .child(
                div().relative().px(px(8.0)).pt(px(6.0)).pb(px(14.0)).text_size(px(17.0))
                    .font_weight(FontWeight::SEMIBOLD).child("MacDock"),
            )
            .child(
                div()
                    .relative()
                    .child(
                        div().absolute().left(px(0.0)).top(px(y)).w_full().h(px(38.0))
                            .rounded(px(19.0)).bg(mono(if dark { 0.2 } else { 0.1 })),
                    )
                    .children(pages.collect::<Vec<_>>()),
            )
            .child(div().flex_1())
            .child(
                div().relative().px(px(8.0)).pb(px(10.0)).text_size(px(12.0)).text_color(ui.quiet)
                    .child(concat!("Version ", env!("CARGO_PKG_VERSION"))),
            )
            .child(ui.button("quit", "Quit Dock", false).justify_center().on_click(|_, _, cx| cx.quit()));
        let close = div()
            .id("close")
            .relative()
            .size(px(34.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_size(px(18.0))
            .child(ui.pane(17.0, ui.button_material()))
            .child(div().relative().child("×"))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, window, _| window.remove_window());
        let header = div()
            .h(px(46.0))
            .mb(px(10.0))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .child(
                div()
                    .relative()
                    .px(px(18.0))
                    .py(px(4.0))
                    .child(ui.pane(21.0, ui.button_material()))
                    .child(
                        div()
                            .relative()
                            .text_size(px(24.0))
                            .font_weight(FontWeight::BOLD)
                            .child(PAGES[self.page].0),
                    ),
            )
            .child(close);
        let moving = ui.motion.borrow().values().any(|a| a.running(ui.now));
        drop(ui);
        if moving {
            window.request_animation_frame();
        }

        let grip = |id: &'static str, edge: ResizeEdge, cursor: CursorStyle| {
            div().id(id).absolute().cursor(cursor).on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(edge);
            })
        };
        const G: f32 = 6.0;
        div()
            .size_full()
            .relative()
            .rounded(px(RADIUS + 6.0))
            .border_1()
            .border_color(mono(0.12))
            .bg(if dark { rgba(0x1c1c1e80) } else { rgba(0xf2f2f780) })
            .font_family(crate::theme::font())
            .text_color(theme.text)
            .text_size(px(TEXT))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    this.slide(e.position.x, cx);
                } else {
                    // Released outside the window.
                    this.let_go(cx);
                }
            }))
            .capture_any_mouse_up(cx.listener(|this, _, _, cx| this.let_go(cx)))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .p(px(12.0))
                    .flex()
                    .gap(px(18.0))
                    .child(sidebar)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .child(header.id("header").on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.start_window_move()
                            }))
                            .child(
                                div()
                                    .id(("content", self.page))
                                    .flex_1()
                                    .min_h(px(0.0))
                                    .overflow_y_scroll()
                                    .rounded(px(RADIUS))
                                    .children(content),
                            ),
                    ),
            )
            .child(grip("left", ResizeEdge::Left, CursorStyle::ResizeLeftRight).left_0().top_0().h_full().w(px(G)))
            .child(grip("right", ResizeEdge::Right, CursorStyle::ResizeLeftRight).right_0().top_0().h_full().w(px(G)))
            .child(grip("top", ResizeEdge::Top, CursorStyle::ResizeUpDown).left_0().top_0().w_full().h(px(G)))
            .child(grip("bottom", ResizeEdge::Bottom, CursorStyle::ResizeUpDown).left_0().bottom_0().w_full().h(px(G)))
            .child(
                grip("corner", ResizeEdge::BottomRight, CursorStyle::ResizeUpLeftDownRight)
                    .right_0().bottom_0().size(px(G * 3.0)),
            )
    }
}
