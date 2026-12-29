//! The rest of the desktop, over D-Bus: the wallpaper, the current virtual
//! desktop, badges and KWin's effects.

use crate::discord::{self, Unread};
use crate::wallpaper::{self, PlasmaShellProxy, Wallpaper};
use futures::{FutureExt, StreamExt};
use futures::channel::mpsc::UnboundedSender;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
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

/// How often to see whether Discord wrote something: a few calls to stat.
const DISCORD_EVERY: Duration = Duration::from_secs(2);

/// The badge as the dock is to show it.
fn shown(key: &str, badge: &Badge, discord: &Unread) -> Event {
    let mut badge = badge.clone();
    if key == discord::KEY {
        badge.count = discord.count(badge.count);
    }
    Event::Badge(key.into(), badge)
}

/// Badges by app, each with the bus name that published it.
type Badges = HashMap<String, (Badge, String)>;

/// Apps say how many notifications there are only when that changes, so a dock
/// that starts over has to remember. The last one known beats none at all, for
/// as long as the app that published it is running.
///
/// The file is gone after the session, like the bus names in it.
fn badge_file() -> Option<PathBuf> {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").filter(|_| !crate::aside())?;
    Some(PathBuf::from(folder).join("macdock-badges.json"))
}

/// What to remember, for the bus called `bus`. Progress is out of date at once.
fn remember(bus: &str, badges: &Badges) -> String {
    let mut list: Vec<_> = badges
        .iter()
        .filter(|(_, (badge, _))| badge.count.is_some())
        .map(|(key, (badge, owner))| (key, badge.count, owner))
        .collect();
    list.sort();
    serde_json::json!([bus, list]).to_string()
}

fn recall(bus: &str, text: &str) -> Badges {
    type Saved = (String, Vec<(String, Option<i64>, String)>);
    match serde_json::from_str::<Saved>(text) {
        Ok((from, list)) if from == bus => list
            .into_iter()
            .map(|(key, count, owner)| (key, (Badge { count, ..Default::default() }, owner)))
            .collect(),
        _ => HashMap::new(),
    }
}

fn write(path: &Path, text: &str) {
    let temp = path.with_extension("new");
    if let Err(error) = std::fs::write(&temp, text).and_then(|_| std::fs::rename(&temp, path)) {
        log::warn!("could not remember the badges: {error}");
    }
}

/// `com.canonical.Unity.LauncherEntry`: the badges and progress bars apps
/// publish for their icon.
pub async fn watch_badges(
    bus: zbus::Connection,
    executor: gpui::BackgroundExecutor,
    out: UnboundedSender<Event>,
) -> zbus::Result<()> {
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
    let mut badges = Badges::new();
    let mut discord = Unread::new();
    let mut tick = executor.timer(DISCORD_EVERY).fuse();
    let file = badge_file();
    let id = bus.server_guid().to_string();
    // Changes are being listened for by now, so an app that quits meanwhile is
    // not missed.
    let text = file.as_deref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    for (key, (badge, owner)) in recall(&id, &text) {
        let Ok(name) = zbus::names::BusName::try_from(owner.clone()) else { continue };
        if names.name_has_owner(name).await.unwrap_or(false) {
            if key == discord::KEY {
                discord.refresh();
            }
            if out.unbounded_send(shown(&key, &badge, &discord)).is_err() {
                return Ok(());
            }
            badges.insert(key, (badge, owner));
        }
    }
    let mut saved = None;
    loop {
        if let Some(file) = &file {
            let text = remember(&id, &badges);
            if saved.as_ref() != Some(&text) {
                write(file, &text);
                saved = Some(text);
            }
        }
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
                if key == discord::KEY {
                    discord.refresh();
                }
                if out.unbounded_send(shown(&key, badge, &discord)).is_err() {
                    return Ok(());
                }
            }
            // Discord may write its files after it sends the count.
            _ = tick => {
                tick = executor.timer(DISCORD_EVERY).fuse();
                if let Some((badge, _)) = badges.get(discord::KEY).filter(|(b, _)| b.count.is_some())
                    && discord.refresh()
                    && out.unbounded_send(shown(discord::KEY, badge, &discord)).is_err()
                {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_counts_on_the_same_bus_only() {
        let badge = Badge { count: Some(7), progress: Some(0.5), urgent: true };
        let none = Badge { progress: Some(0.1), ..Default::default() };
        let badges = Badges::from([
            ("discord".into(), (badge, ":1.4".into())),
            ("files".into(), (none, ":1.5".into())),
        ]);
        let text = remember("a", &badges);
        let back = recall("a", &text);
        assert_eq!(back.len(), 1);
        assert_eq!(back["discord"], (Badge { count: Some(7), ..Default::default() }, ":1.4".into()));
        assert!(recall("b", &text).is_empty());
        assert!(recall("a", "").is_empty());
    }
}
