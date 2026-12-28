//! The rest of the desktop, over D-Bus: the wallpaper, the current virtual
//! desktop, badges and KWin's effects.

use crate::wallpaper::{self, PlasmaShellProxy, Wallpaper};
use futures::StreamExt;
use futures::channel::mpsc::UnboundedSender;
use std::collections::HashMap;
use zbus::zvariant::OwnedValue;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Badge {
    pub count: Option<i64>,
    pub progress: Option<f64>,
    pub urgent: bool,
}

#[derive(Debug)]
pub enum Event {
    Wallpaper(Option<Wallpaper>),
    Desktop(String),
    Badge(String, Badge),
    /// A bus name went away, and with it what it published.
    Gone(Vec<String>),
}

#[zbus::proxy(
    interface = "org.kde.KWin.VirtualDesktopManager",
    default_service = "org.kde.KWin",
    default_path = "/VirtualDesktopManager"
)]
trait VirtualDesktops {
    #[zbus(property, name = "current")]
    fn current(&self) -> zbus::Result<String>;
}

pub async fn watch_wallpaper(
    bus: zbus::Connection,
    screen: u32,
    pixels: (u32, u32),
    dark: bool,
    out: UnboundedSender<Event>,
) -> zbus::Result<()> {
    // For trying the dock without Plasma.
    if let Some(path) = std::env::var_os("MACDOCK_WALLPAPER") {
        let wallpaper = Wallpaper { path: path.into(), fill_mode: 2, color: [0, 0, 0, 255] };
        out.unbounded_send(Event::Wallpaper(Some(wallpaper))).ok();
        return Ok(());
    }
    let shell = PlasmaShellProxy::new(&bus).await?;
    let mut changes = shell.receive_wallpaper_changed().await?.fuse();
    let mut owners = shell.inner().receive_owner_changed().await?.fuse();
    loop {
        match wallpaper::query(&shell, screen, pixels, dark).await {
            Ok(found) => {
                if out.unbounded_send(Event::Wallpaper(found)).is_err() {
                    return Ok(());
                }
            }
            Err(error) => log::warn!("no wallpaper from Plasma: {error}"),
        }
        // Again when it changes, or when plasmashell comes back.
        futures::select! {
            next = changes.next() => if next.is_none() { return Ok(()) },
            next = owners.next() => if next.is_none() { return Ok(()) },
        }
    }
}

pub async fn watch_desktop(bus: zbus::Connection, out: UnboundedSender<Event>) -> zbus::Result<()> {
    let desktops = VirtualDesktopsProxy::new(&bus).await?;
    let mut changes = desktops.receive_current_changed().await;
    // The stream starts with the current value.
    while let Some(change) = changes.next().await {
        if out.unbounded_send(Event::Desktop(change.get().await?)).is_err() {
            break;
        }
    }
    Ok(())
}

fn number(value: Option<&OwnedValue>) -> Option<f64> {
    use zbus::zvariant::Value;
    match &**value? {
        Value::I32(v) => Some(*v as f64),
        Value::U32(v) => Some(*v as f64),
        Value::I64(v) => Some(*v as f64),
        Value::U64(v) => Some(*v as f64),
        Value::F64(v) => Some(*v),
        _ => None,
    }
}

/// `com.canonical.Unity.LauncherEntry`: the badges and progress bars apps
/// publish for their icon.
pub async fn watch_badges(bus: zbus::Connection, out: UnboundedSender<Event>) -> zbus::Result<()> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("com.canonical.Unity.LauncherEntry")?
        .member("Update")?
        .build();
    // Apps only publish badges while someone has this name.
    if !crate::aside() {
        bus.request_name_with_flags(
            "com.canonical.Unity",
            zbus::fdo::RequestNameFlags::DoNotQueue.into(),
        )
        .await
        .ok();
    }
    let mut updates = zbus::MessageStream::for_match_rule(rule, &bus, None).await?.fuse();
    let names = zbus::fdo::DBusProxy::new(&bus).await?;
    let mut owners = names.receive_name_owner_changed().await?.fuse();
    let mut badges: HashMap<String, (Badge, String)> = HashMap::new();
    loop {
        futures::select! {
            message = updates.next() => {
                let Some(message) = message else { return Ok(()) };
                let message = message?;
                let body = message.body();
                let Ok((uri, props)) = body.deserialize::<(String, HashMap<String, OwnedValue>)>()
                else { continue };
                let key = crate::apps::key(uri.strip_prefix("application://").unwrap_or(&uri));
                let sender = message.header().sender().map(|s| s.to_string()).unwrap_or_default();
                let (badge, owner) = badges.entry(key.clone()).or_default();
                *owner = sender;
                let flag = |k: &str| props.get(k).and_then(|v| bool::try_from(v).ok());
                // Updates only carry what changed.
                if let Some(count) = number(props.get("count")) {
                    badge.count = Some(count as i64);
                }
                if flag("count-visible") == Some(false) {
                    badge.count = None;
                }
                if let Some(progress) = number(props.get("progress")) {
                    badge.progress = Some(progress);
                }
                if flag("progress-visible") == Some(false) {
                    badge.progress = None;
                }
                if let Some(urgent) = flag("urgent") {
                    badge.urgent = urgent;
                }
                if out.unbounded_send(Event::Badge(key, badge.clone())).is_err() {
                    return Ok(());
                }
            }
            change = owners.next() => {
                let Some(change) = change else { return Ok(()) };
                let args = change.args()?;
                if args.new_owner().is_none() {
                    let name = args.name().to_string();
                    let gone: Vec<String> = badges
                        .extract_if(|_, (_, owner)| *owner == name)
                        .map(|(key, _)| key)
                        .collect();
                    if !gone.is_empty() && out.unbounded_send(Event::Gone(gone)).is_err() {
                        return Ok(());
                    }
                }
            }
        }
    }
}

/// KWin's overview of just these windows.
pub async fn present_windows(bus: zbus::Connection, uuids: Vec<String>) -> zbus::Result<()> {
    bus.call_method(
        Some("org.kde.KWin.Effect.WindowView1"),
        "/org/kde/KWin/Effect/WindowView1",
        Some("org.kde.KWin.Effect.WindowView1"),
        "activate",
        &(uuids,),
    )
    .await
    .map(|_| ())
}

pub fn trash_empty() -> bool {
    std::fs::read_to_string(crate::settings::config_dir().join("trashrc"))
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("Empty=").map(|v| v.trim() == "true"))
        .unwrap_or(true)
}

/// Whether the desktop's colour scheme is dark, going by its window colour.
pub fn system_dark() -> bool {
    let text =
        std::fs::read_to_string(crate::settings::config_dir().join("kdeglobals")).unwrap_or_default();
    let mut inside = false;
    for line in text.lines() {
        if line.starts_with('[') {
            inside = line == "[Colors:Window]";
        } else if inside && let Some(rgb) = line.strip_prefix("BackgroundNormal=") {
            let parts: Vec<f32> = rgb.split(',').filter_map(|c| c.trim().parse().ok()).collect();
            if let [r, g, b, ..] = parts[..] {
                return 0.299 * r + 0.587 * g + 0.114 * b < 128.0;
            }
        }
    }
    false
}
