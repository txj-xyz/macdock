//! KWin's windows, over `org_kde_plasma_window_management`.
//!
//! It runs on gpui's own Wayland connection, with its own event queue and
//! thread: the target of the minimize animation is given relative to the
//! dock's surface, so both have to live on the same connection.

use anyhow::{Context as _, Result};
use image::RgbaImage;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use std::collections::HashMap;
use std::io::Read;
use std::os::fd::AsFd;
use std::sync::{Arc, Mutex};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
    backend::{Backend, ObjectId},
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_callback::WlCallback, wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry::WlRegistry,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1,
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_protocols_plasma::plasma_window_management::client::{
    org_kde_plasma_stacking_order::OrgKdePlasmaStackingOrder,
    org_kde_plasma_window::{self, OrgKdePlasmaWindow},
    org_kde_plasma_window_management::{self, OrgKdePlasmaWindowManagement, State},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowInfo {
    pub uuid: String,
    pub app_id: String,
    pub title: String,
    pub icon: String,
    /// The icon as pixels, from a window that names none.
    pub picture: Option<Arc<RgbaImage>>,
    pub pid: u32,
    pub active: bool,
    pub minimized: bool,
    pub attention: bool,
    pub skip_taskbar: bool,
    pub desktops: Vec<String>,
    /// x, y, width, height in the compositor's space.
    pub geometry: (i32, i32, i32, i32),
    /// Grows with every activation, so windows can be sorted by last use.
    pub last_active: u64,
    pub order: u64,
}

struct Tracked {
    info: WindowInfo,
    ready: bool,
}

#[derive(Default)]
struct Shared {
    windows: HashMap<String, OrgKdePlasmaWindow>,
}

struct Tracker {
    shared: Arc<Mutex<Shared>>,
    windows: HashMap<String, Tracked>,
    clock: u64,
    changed: bool,
}

/// Sends requests to KWin. Every method is a single message, so they are
/// called straight from the UI thread.
#[derive(Clone)]
pub struct Windows {
    connection: Connection,
    surface: WlSurface,
    shared: Arc<Mutex<Shared>>,
    queue: QueueHandle<Tracker>,
    effects: Option<ExtBackgroundEffectManagerV1>,
    blur: Option<(WlCompositor, ExtBackgroundEffectSurfaceV1)>,
}

/// A rounded rectangle in a surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub radius: i32,
}

impl Shape {
    fn add_to(self, region: &WlRegion) {
        let Self { x, y, w, h, radius } = self;
        let r = radius.min(w / 2).min(h / 2).max(0);
        region.add(x, y + r, w, h - 2 * r);
        for i in 0..r {
            let up = r as f32 - i as f32 - 0.5;
            let inset = (r as f32 - ((r * r) as f32 - up * up).max(0.0).sqrt()).round() as i32;
            region.add(x + inset, y + i, w - 2 * inset, 1);
            region.add(x + inset, y + h - 1 - i, w - 2 * inset, 1);
        }
    }
}

/// Blurs what is behind a see-through window.
pub struct WindowBlur {
    compositor: WlCompositor,
    effect: ExtBackgroundEffectSurfaceV1,
    queue: QueueHandle<Tracker>,
    shape: Option<Shape>,
}

impl WindowBlur {
    /// Takes effect with the next frame.
    pub fn set(&mut self, shape: Shape) {
        if self.shape == Some(shape) {
            return;
        }
        let region = self.compositor.create_region(&self.queue, ());
        shape.add_to(&region);
        self.effect.set_blur_region(Some(&region));
        region.destroy();
        self.shape = Some(shape);
    }
}

impl Drop for WindowBlur {
    fn drop(&mut self) {
        self.effect.destroy();
    }
}

impl Windows {
    /// Starts tracking windows. The stream yields the whole list, in the order
    /// the windows were opened, each time something changed.
    pub fn connect(
        window: &(impl HasWindowHandle + HasDisplayHandle),
    ) -> Result<(Self, UnboundedReceiver<Vec<WindowInfo>>)> {
        let display = HasDisplayHandle::display_handle(window)?;
        let RawDisplayHandle::Wayland(display) = display.as_raw() else {
            anyhow::bail!("not a Wayland session");
        };
        let handle = HasWindowHandle::window_handle(window)?;
        let RawWindowHandle::Wayland(handle) = handle.as_raw() else {
            anyhow::bail!("not a Wayland window");
        };
        // SAFETY: gpui keeps its connection open for as long as the app runs,
        // and the dock's window is open while its handle is borrowed here.
        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let id = unsafe {
            ObjectId::from_ptr(WlSurface::interface(), handle.surface.as_ptr().cast())
        }?;
        let surface = WlSurface::from_id(&connection, id)?;

        let (globals, mut queue) = registry_queue_init::<Tracker>(&connection)?;
        let qh = queue.handle();
        let _manager: OrgKdePlasmaWindowManagement = globals
            .bind(&qh, 13..=16, ())
            .context("KWin did not offer window management to this executable")?;
        let compositor = globals.bind::<WlCompositor, _, _>(&qh, 1..=6, ()).ok();
        let effects = globals.bind::<ExtBackgroundEffectManagerV1, _, _>(&qh, 1..=1, ()).ok();
        let blur = compositor
            .zip(effects.as_ref())
            .map(|(c, e)| (c, e.get_background_effect(&surface, &qh, ())));
        let shared = Arc::<Mutex<Shared>>::default();
        let mut tracker = Tracker {
            shared: shared.clone(),
            windows: HashMap::new(),
            clock: 0,
            changed: false,
        };
        let (sender, receiver) = unbounded();
        std::thread::Builder::new().name("windows".into()).spawn(move || {
            loop {
                if let Err(error) = queue.blocking_dispatch(&mut tracker) {
                    log::error!("lost the connection to KWin: {error}");
                    // gpui closes the connection these belong to. Dropping
                    // them after that would touch freed memory.
                    std::mem::forget((queue, tracker, sender));
                    crate::reconnect();
                }
                if std::mem::take(&mut tracker.changed) && !tracker.send(&sender) {
                    return;
                }
            }
        })?;
        Ok((Self { connection, surface, shared, queue: qh, effects, blur }, receiver))
    }

    /// Blurs what is behind part of the dock. Takes effect with the next frame.
    pub fn set_blur(&self, shape: Option<Shape>) {
        let Some((compositor, effect)) = &self.blur else { return };
        let Some(shape) = shape else {
            effect.set_blur_region(None);
            return;
        };
        let region = compositor.create_region(&self.queue, ());
        shape.add_to(&region);
        effect.set_blur_region(Some(&region));
        region.destroy();
    }

    /// Blur for another window of this app. gpui must not blur it as well.
    pub fn blur_for(&self, window: &impl HasWindowHandle) -> Option<WindowBlur> {
        let (compositor, _) = self.blur.as_ref()?;
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::Wayland(handle) = handle.as_raw() else { return None };
        // SAFETY: the window is open while its handle is borrowed.
        let id = unsafe {
            ObjectId::from_ptr(WlSurface::interface(), handle.surface.as_ptr().cast())
        }
        .ok()?;
        let surface = WlSurface::from_id(&self.connection, id).ok()?;
        Some(WindowBlur {
            compositor: compositor.clone(),
            effect: self.effects.as_ref()?.get_background_effect(&surface, &self.queue, ()),
            queue: self.queue.clone(),
            shape: None,
        })
    }

    fn with(&self, uuid: &str, f: impl FnOnce(&OrgKdePlasmaWindow)) {
        let window = self.shared.lock().unwrap().windows.get(uuid).cloned();
        if let Some(window) = window.filter(Proxy::is_alive) {
            f(&window);
            if let Err(error) = self.connection.flush() {
                log::warn!("could not reach KWin: {error}");
            }
        }
    }

    pub fn activate(&self, uuid: &str) {
        let minimized = State::Minimized.into();
        let active: u32 = State::Active.into();
        self.with(uuid, |w| {
            w.set_state(minimized, 0);
            w.set_state(active, active);
        });
    }

    pub fn minimize(&self, uuid: &str) {
        let flag: u32 = State::Minimized.into();
        self.with(uuid, |w| w.set_state(flag, flag));
    }

    pub fn close(&self, uuid: &str) {
        self.with(uuid, OrgKdePlasmaWindow::close);
    }

    /// Where the window shrinks to when minimized, relative to the dock's
    /// surface.
    pub fn set_minimize_target(&self, uuid: &str, x: f32, y: f32, size: f32) {
        let at = |v: f32| v.round().max(0.0) as u32;
        self.with(uuid, |w| {
            w.set_minimized_geometry(&self.surface, at(x), at(y), at(size), at(size));
        });
    }
}

impl Tracker {
    fn send(&self, sender: &UnboundedSender<Vec<WindowInfo>>) -> bool {
        let mut list: Vec<WindowInfo> = self
            .windows
            .values()
            .filter(|w| w.ready && !w.info.skip_taskbar)
            .map(|w| w.info.clone())
            .collect();
        list.sort_by_key(|w| w.order);
        sender.unbounded_send(list).is_ok()
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Tracker {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Tracker: ignore OrgKdePlasmaStackingOrder);
delegate_noop!(Tracker: ignore WlCompositor);
delegate_noop!(Tracker: ignore WlRegion);
delegate_noop!(Tracker: ignore ExtBackgroundEffectManagerV1);
delegate_noop!(Tracker: ignore ExtBackgroundEffectSurfaceV1);

impl Dispatch<OrgKdePlasmaWindowManagement, ()> for Tracker {
    fn event(
        this: &mut Self,
        manager: &OrgKdePlasmaWindowManagement,
        event: org_kde_plasma_window_management::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let org_kde_plasma_window_management::Event::WindowWithUuid { uuid, .. } = event {
            let window = manager.get_window_by_uuid(uuid.clone(), qh, uuid.clone());
            this.shared.lock().unwrap().windows.insert(uuid.clone(), window);
            this.clock += 1;
            let info = WindowInfo { uuid: uuid.clone(), order: this.clock, ..Default::default() };
            this.windows.insert(uuid, Tracked { info, ready: false });
        }
    }
}

/// Asks for a window's icon. KWin writes it into a pipe, which another thread
/// reads: this one has to keep answering KWin.
fn fetch_icon(window: &OrgKdePlasmaWindow, connection: &Connection, qh: &QueueHandle<Tracker>) {
    let Ok((mut from, to)) = std::io::pipe() else { return };
    window.get_icon(to.as_fd());
    drop(to);
    if connection.flush().is_err() {
        return;
    }
    let (window, connection, qh) = (window.clone(), connection.clone(), qh.clone());
    let read = move || {
        let mut data = Vec::new();
        // KWin closes its end when done, or when the window has gone.
        if from.read_to_end(&mut data).is_err() {
            return;
        }
        let Some(picture) = crate::icons::from_qt(&data) else { return };
        // The answer to this comes to the windows thread and wakes it.
        connection.display().sync(&qh, Icon { window, picture: Arc::new(picture) });
        connection.flush().ok();
    };
    std::thread::Builder::new().name("window icon".into()).spawn(read).ok();
}

struct Icon {
    window: OrgKdePlasmaWindow,
    picture: Arc<RgbaImage>,
}

impl Dispatch<WlCallback, Icon> for Tracker {
    fn event(
        this: &mut Self,
        _: &WlCallback,
        _: <WlCallback as Proxy>::Event,
        icon: &Icon,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(uuid) = icon.window.data::<String>() else { return };
        // It may have got a name, or gone, since.
        if let Some(tracked) = this.windows.get_mut(uuid).filter(|t| t.info.icon.is_empty()) {
            tracked.info.picture = Some(icon.picture.clone());
            this.changed |= tracked.ready;
        }
    }
}

impl Dispatch<OrgKdePlasmaWindow, String> for Tracker {
    fn event(
        this: &mut Self,
        window: &OrgKdePlasmaWindow,
        event: org_kde_plasma_window::Event,
        uuid: &String,
        connection: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        use org_kde_plasma_window::Event;
        if let Event::Unmapped = event {
            this.windows.remove(uuid);
            this.shared.lock().unwrap().windows.remove(uuid);
            window.destroy();
            this.changed = true;
            return;
        }
        let Some(tracked) = this.windows.get_mut(uuid) else { return };
        let before = tracked.info.clone();
        let info = &mut tracked.info;
        match event {
            Event::TitleChanged { title } => info.title = title,
            Event::AppIdChanged { app_id } => info.app_id = app_id,
            Event::ThemedIconNameChanged { name } => {
                info.icon = name;
                info.picture = None;
            }
            Event::IconChanged => {
                info.icon.clear();
                fetch_icon(window, connection, qh);
            }
            Event::PidChanged { pid } => info.pid = pid,
            Event::StateChanged { flags } => {
                let has = |state: State| flags & u32::from(state) != 0;
                let active = has(State::Active);
                if active && !info.active {
                    this.clock += 1;
                    info.last_active = this.clock;
                }
                info.active = active;
                info.minimized = has(State::Minimized);
                info.attention = has(State::DemandsAttention);
                info.skip_taskbar = has(State::Skiptaskbar);
            }
            Event::Geometry { x, y, width, height } => {
                info.geometry = (x, y, width as i32, height as i32);
            }
            Event::VirtualDesktopEntered { id } => {
                if !info.desktops.contains(&id) {
                    info.desktops.push(id);
                }
            }
            Event::VirtualDesktopLeft { is } => info.desktops.retain(|d| *d != is),
            Event::InitialState => {
                tracked.ready = true;
                this.changed = true;
            }
            _ => {}
        }
        this.changed |= tracked.ready && tracked.info != before;
    }
}
