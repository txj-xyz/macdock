//! The dock's menus: real popups, so they reach past the dock's surface and
//! close when something else is clicked.

use crate::glass::{Glass, Material};
use crate::theme::Theme;
use gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Font, FontWeight, GlassBackdrop, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, Render, SharedString,
    Styled as _, TextRun, Window, WindowBackgroundAppearance,
    WindowBounds, WindowHandle, WindowKind, WindowOptions, div, font, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    prelude::FluentBuilder as _,
    px, size,
};
use std::rc::Rc;
use std::sync::Arc;

pub type Run = Rc<dyn Fn(&mut App)>;

pub enum Entry {
    Separator,
    Item { text: SharedString, checked: bool, enabled: bool, run: Option<Run>, submenu: Rc<Vec<Entry>> },
}

impl Entry {
    pub fn new(text: impl Into<SharedString>, run: impl Fn(&mut App) + 'static) -> Self {
        Self::Item {
            text: text.into(),
            checked: false,
            enabled: true,
            run: Some(Rc::new(run)),
            submenu: Rc::default(),
        }
    }
    pub fn submenu(text: impl Into<SharedString>, entries: Vec<Entry>) -> Self {
        Self::Item { text: text.into(), checked: false, enabled: true, run: None, submenu: Rc::new(entries) }
    }
    pub fn checked(mut self, on: bool) -> Self {
        if let Self::Item { checked, .. } = &mut self {
            *checked = on;
        }
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        if let Self::Item { enabled, .. } = &mut self {
            *enabled = on;
        }
        self
    }
}

const ROW: f32 = 24.0;
const SEPARATOR: f32 = 11.0;
const PAD: f32 = 5.0;
const RADIUS: f32 = 12.0;
const TEXT: f32 = 13.0;

/// Where something is on the screen, from its corner.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Place {
    pub fn meets(&self, other: &Self) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }
}

/// The wallpaper behind a place, when that is what is behind it.
pub type Behind = Rc<dyn Fn(Place) -> Option<Arc<GlassBackdrop>>>;

#[derive(Clone)]
pub struct Look {
    pub theme: Theme,
    pub screen: (f32, f32),
    pub behind: Behind,
}

pub struct Menu {
    entries: Rc<Vec<Entry>>,
    look: Look,
    place: Place,
    backdrop: Option<Arc<GlassBackdrop>>,
    /// The menus this one came from, outermost first.
    parents: Vec<AnyWindowHandle>,
    child: Option<(usize, Option<WindowHandle<Menu>>)>,
}

fn row_height(entry: &Entry) -> f32 {
    if matches!(entry, Entry::Separator) { SEPARATOR } else { ROW }
}

fn line(text: &str) -> SharedString {
    // Titles of windows can hold line breaks, which one line cannot.
    let mut out: String =
        text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(70).collect();
    if out.len() < text.len() {
        out.push('…');
    }
    out.into()
}

fn measure(entries: &[Entry], window: &Window) -> (f32, f32) {
    let mut width: f32 = 160.0;
    for entry in entries {
        let Entry::Item { text, .. } = entry else { continue };
        let text = line(text);
        let run = TextRun {
            len: text.len(),
            font: Font { weight: FontWeight::MEDIUM, ..font(crate::theme::font()) },
            color: Default::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(text, px(TEXT), &[run], None);
        width = width.max(f32::from(shaped.width()) + 62.0);
    }
    let height: f32 = entries.iter().map(row_height).sum();
    (width.min(460.0).ceil(), height + PAD * 2.0)
}

/// Opens a menu centred above `x`, with its bottom at `y`, in the dock's window.
pub fn open(
    entries: Vec<Entry>,
    parent: AnyWindowHandle,
    x: f32,
    y: f32,
    look: Look,
    window: &Window,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<Menu>>> {
    let (w, h) = measure(&entries, window);
    let (sw, sh) = look.screen;
    let bottom = sh - f32::from(window.viewport_size().height) + y;
    // As the compositor will place it.
    let place = Place { x: (x - w / 2.0).min(sw - w).max(0.0), y: (bottom - h).max(0.0), w, h };
    let popup = PopupOptions {
        parent,
        anchor_rect: Bounds::new(point(px(x), px(y)), size(px(1.0), px(1.0))),
        anchor: PopupAnchor::Top,
        gravity: PopupGravity::Top,
        constraint_adjustment: PopupConstraintAdjustment::SLIDE_X
            | PopupConstraintAdjustment::SLIDE_Y,
        offset: point(px(0.0), px(0.0)),
        grab: true,
    };
    show(Rc::new(entries), popup, Vec::new(), look, place, cx)
}

fn show(
    entries: Rc<Vec<Entry>>,
    popup: PopupOptions,
    parents: Vec<AnyWindowHandle>,
    look: Look,
    place: Place,
    cx: &mut App,
) -> gpui::Task<anyhow::Result<WindowHandle<Menu>>> {
    let (width, height) = (place.w, place.h);
    let theme = look.theme;
    let backdrop = (look.behind)(place);
    let blurred = backdrop.is_none() && !theme.solid && theme.panel.a < 0.9;
    cx.open_window(
        WindowOptions {
            titlebar: None,
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                size(px(width), px(height)),
            ))),
            inactive_frame_interval: None,
            window_background: if blurred {
                WindowBackgroundAppearance::Blurred
            } else {
                WindowBackgroundAppearance::Transparent
            },
            kind: WindowKind::AnchoredPopup(popup),
            ..Default::default()
        },
        move |window, cx| {
            window.set_client_corner_radii(gpui::Corners::all(px(RADIUS)));
            cx.new(|_| Menu { entries, look, place, backdrop, parents, child: None })
        },
    )
}

impl Menu {
    fn close_child(&mut self, cx: &mut Context<Self>) {
        if let Some((_, Some(child))) = self.child.take() {
            child
                .update(cx, |menu, window, cx| {
                    menu.close_child(cx);
                    window.remove_window();
                })
                .ok();
        }
    }

    /// The pointer is on row `i`: its submenu is the one to show, if any.
    fn hover(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.child.as_ref().is_some_and(|(at, _)| *at == i) {
            return;
        }
        self.close_child(cx);
        cx.notify();
        let Entry::Item { submenu, enabled: true, .. } = &self.entries[i] else { return };
        if submenu.is_empty() {
            return;
        }
        let top: f32 = PAD + self.entries[..i].iter().map(row_height).sum::<f32>();
        let this = window.window_handle();
        let popup = PopupOptions {
            parent: this,
            anchor_rect: Bounds::new(
                point(px(0.0), px(top - PAD)),
                size(window.viewport_size().width, px(ROW)),
            ),
            anchor: PopupAnchor::TopRight,
            gravity: PopupGravity::BottomRight,
            constraint_adjustment: PopupConstraintAdjustment::FLIP_X
                | PopupConstraintAdjustment::SLIDE_Y,
            offset: point(px(-3.0), px(0.0)),
            grab: false,
        };
        let parents = self.parents.iter().copied().chain([this]).collect();
        let (w, h) = measure(submenu, window);
        let (sw, sh) = self.look.screen;
        let from = self.place;
        let right = from.x + from.w - 3.0;
        let place = Place {
            x: if right + w > sw { from.x - w + 3.0 } else { right },
            y: (from.y + top - PAD).min(sh - h).max(0.0),
            w,
            h,
        };
        let opening = show(submenu.clone(), popup, parents, self.look.clone(), place, cx);
        self.child = Some((i, None));
        cx.spawn(async move |this, cx| {
            let child = match opening.await {
                Ok(child) => child,
                Err(error) => return log::error!("could not open the submenu: {error:#}"),
            };
            let kept = this.update(cx, |menu, _| match &mut menu.child {
                Some((at, slot @ None)) if *at == i => {
                    *slot = Some(child);
                    true
                }
                _ => false,
            });
            // The pointer has moved on already.
            if !kept.unwrap_or(false) {
                child.update(cx, |_, window, _| window.remove_window()).ok();
            }
        })
        .detach();
    }

    fn choose(&mut self, run: Option<Run>, window: &mut Window, cx: &mut Context<Self>) {
        // Popups have to go innermost first.
        self.close_child(cx);
        window.remove_window();
        let parents = std::mem::take(&mut self.parents);
        cx.defer(move |cx| {
            for parent in parents.into_iter().rev() {
                parent.update(cx, |_, window, _| window.remove_window()).ok();
            }
            if let Some(run) = run {
                run(cx);
            }
        });
    }
}

impl Render for Menu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.look.theme;
        let accent = theme.accent;
        let mark = |s: &'static str| div().w(px(14.0)).flex_none().child(s);
        let open = self.child.as_ref().map(|(at, _)| *at);
        let rows = self.entries.iter().enumerate().map(|(i, entry)| {
            let Entry::Item { text, checked, enabled, run, submenu } = entry else {
                return div()
                    .h(px(SEPARATOR))
                    .px(px(9.0))
                    .flex()
                    .items_center()
                    .child(div().h(px(1.0)).w_full().bg(theme.separator))
                    .into_any_element();
            };
            let nested = !submenu.is_empty();
            let run = run.clone();
            div()
                .id(i)
                .h(px(ROW))
                .px(px(9.0))
                .rounded(px(7.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .whitespace_nowrap()
                .child(mark(if *checked { "✓" } else { "" }))
                .child(div().flex_1().overflow_hidden().text_ellipsis().child(line(text)))
                .when(nested, |r| r.child("›"))
                .when(!*enabled, |r| r.text_color(theme.text_dim))
                .when(open == Some(i), |r| r.bg(accent).text_color(gpui::white()))
                .on_mouse_move(cx.listener(move |menu, _, window, cx| menu.hover(i, window, cx)))
                .when(*enabled, |r| {
                    r.hover(move |s| s.bg(accent).text_color(gpui::white())).when(!nested, |r| {
                        r.on_mouse_up(
                            MouseButton::Left,
                            cx.listener(move |menu, _, window, cx| {
                                menu.choose(run.clone(), window, cx)
                            }),
                        )
                    })
                })
                .into_any_element()
        });
        div()
            .size_full()
            .p(px(PAD - 1.0))
            .rounded(px(RADIUS))
            .relative()
            .map(|d| match self.backdrop.clone() {
                Some(backdrop) => {
                    d.p(px(PAD)).child(Glass::behind(RADIUS, Material::REGULAR, theme.dark, backdrop))
                }
                None => d.border_1().border_color(theme.panel_border).bg(theme.panel),
            })
            .text_color(theme.text)
            .font_family(crate::theme::font())
            .text_size(px(TEXT))
            .font_weight(FontWeight::MEDIUM)
            .flex()
            .flex_col()
            .children(rows.collect::<Vec<_>>())
    }
}
