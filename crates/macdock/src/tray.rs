//! The system tray: a StatusNotifierItem host. Nothing here waits for an app
//! longer than a few seconds, and never on the main thread.

use crate::menu::Entry;
use futures::channel::mpsc::UnboundedSender;
use futures::stream::FuturesUnordered;
use futures::{FutureExt as _, StreamExt as _};
use gpui::BackgroundExecutor;
use image::RgbaImage;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;
use zbus::zvariant::{OwnedValue, Value};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    pub name: String,
    /// A file from the app's own icon folder.
    pub file: Option<PathBuf>,
    pub pixels: Option<RgbaImage>,
}

impl Picture {
    pub fn is_empty(&self) -> bool {
        self.name.is_empty() && self.file.is_none() && self.pixels.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrayItem {
    pub key: String,
    service: String,
    path: String,
    iface: String,
    /// The unique bus name behind `service`: signals come from it.
    owner: String,
    /// Stable across sessions; what the settings remember hidden items by.
    pub id: String,
    pub title: String,
    pub status: String,
    pub icon: Picture,
    pub attention_icon: Picture,
    pub menu: Option<String>,
    pub item_is_menu: bool,
}

impl TrayItem {
    pub fn attention(&self) -> bool {
        self.status == "NeedsAttention"
    }
    pub fn shown_icon(&self) -> &Picture {
        if self.attention() && !self.attention_icon.is_empty() { &self.attention_icon } else { &self.icon }
    }
}

type Props = HashMap<String, OwnedValue>;

fn split(key: &str) -> (String, String) {
    match key.find('/') {
        Some(at) if at > 0 => (key[..at].into(), key[at..].into()),
        _ => (key.into(), "/StatusNotifierItem".into()),
    }
}

fn text(props: &Props, key: &str) -> String {
    props.get(key).and_then(|v| <&str>::try_from(v).ok()).unwrap_or_default().to_string()
}

/// The largest picture of an `a(iiay)`: ARGB, big endian.
fn pixels(value: Option<&OwnedValue>) -> Option<RgbaImage> {
    let list = Vec::<(i32, i32, Vec<u8>)>::try_from(value?.try_clone().ok()?).ok()?;
    let (w, h, mut data) = list
        .into_iter()
        .filter(|(w, h, d)| *w > 0 && *h > 0 && d.len() as i64 >= *w as i64 * *h as i64 * 4)
        .max_by_key(|(w, _, _)| *w)?;
    data.truncate(w as usize * h as usize * 4);
    data.chunks_exact_mut(4).for_each(|p| p.rotate_left(1));
    RgbaImage::from_raw(w as u32, h as u32, data)
}

fn find_file(folder: &std::path::Path, name: &str, depth: u32) -> Option<PathBuf> {
    let direct = ["svg", "png"].map(|e| folder.join(format!("{name}.{e}")));
    if let Some(found) = direct.into_iter().find(|p| p.is_file()) {
        return Some(found);
    }
    if depth == 0 {
        return None;
    }
    let folders = std::fs::read_dir(folder).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir());
    folders.filter_map(|p| find_file(&p, name, depth - 1)).last()
}

fn picture(props: &Props, name: &str, pixmap: &str) -> Picture {
    let theme = text(props, "IconThemePath");
    let name = text(props, name);
    let file = if name.starts_with('/') {
        Some(PathBuf::from(&name)).filter(|p| p.is_file())
    } else if !theme.is_empty() && !name.is_empty() {
        find_file(theme.as_ref(), &name, 4)
    } else {
        None
    };
    Picture { file, pixels: pixels(props.get(pixmap)), name }
}

async fn within<T>(
    executor: &BackgroundExecutor,
    call: impl Future<Output = zbus::Result<T>>,
) -> zbus::Result<T> {
    futures::select_biased! {
        result = std::pin::pin!(call.fuse()) => result,
        _ = std::pin::pin!(executor.timer(TIMEOUT).fuse()) => {
            Err(zbus::Error::Failure("no answer in time".into()))
        }
    }
}

async fn fetch(bus: &zbus::Connection, key: &str) -> zbus::Result<TrayItem> {
    let (service, path) = split(key);
    let mut last = zbus::Error::InvalidReply;
    // Some implementations use the freedesktop name.
    for iface in ["org.kde.StatusNotifierItem", "org.freedesktop.StatusNotifierItem"] {
        let reply = bus
            .call_method(
                Some(service.as_str()),
                path.as_str(),
                Some("org.freedesktop.DBus.Properties"),
                "GetAll",
                &iface,
            )
            .await;
        let reply = match reply {
            Ok(reply) => reply,
            Err(error) => {
                last = error;
                continue;
            }
        };
        let props: Props = reply.body().deserialize()?;
        if props.is_empty() {
            continue;
        }
        let title = [text(&props, "Title"), tooltip(&props), text(&props, "Id")];
        return Ok(TrayItem {
            key: key.into(),
            owner: reply.header().sender().map(|s| s.to_string()).unwrap_or_default(),
            iface: iface.into(),
            id: text(&props, "Id"),
            title: title.into_iter().find(|t| !t.is_empty()).unwrap_or_default(),
            status: text(&props, "Status"),
            icon: picture(&props, "IconName", "IconPixmap"),
            attention_icon: picture(&props, "AttentionIconName", "AttentionIconPixmap"),
            menu: props
                .get("Menu")
                .and_then(|v| match &**v {
                    Value::ObjectPath(p) => Some(p.to_string()),
                    Value::Str(p) => Some(p.to_string()),
                    _ => None,
                })
                .filter(|p| p.len() > 1 && p != "/NO_DBUSMENU"),
            item_is_menu: props.get("ItemIsMenu").and_then(|v| bool::try_from(v).ok()).unwrap_or(false),
            service,
            path,
        });
    }
    Err(last)
}

fn tooltip(props: &Props) -> String {
    let fields = props.get("ToolTip").map(|v| &**v);
    let Some(Value::Structure(s)) = fields else { return String::new() };
    match s.fields().get(2) {
        Some(Value::Str(title)) => title.to_string(),
        _ => String::new(),
    }
}

pub async fn watch(
    bus: zbus::Connection,
    executor: BackgroundExecutor,
    out: UnboundedSender<Vec<TrayItem>>,
) -> zbus::Result<()> {
    let signals = |iface: &'static str| {
        zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(iface)
            .map(|r| r.build())
    };
    let mut watcher = zbus::MessageStream::for_match_rule(signals(WATCHER)?, &bus, None).await?.fuse();
    let kde = zbus::MessageStream::for_match_rule(signals("org.kde.StatusNotifierItem")?, &bus, None).await?;
    let other =
        zbus::MessageStream::for_match_rule(signals("org.freedesktop.StatusNotifierItem")?, &bus, None)
            .await?;
    let mut changes = futures::stream::select(kde, other).fuse();
    let dbus = zbus::fdo::DBusProxy::new(&bus).await?;
    let mut owners = dbus.receive_name_owner_changed_with_args(&[(0, WATCHER)]).await?.fuse();

    let host = format!("org.kde.StatusNotifierHost-{}", std::process::id());
    bus.request_name(host.as_str()).await?;

    let mut order: Vec<String> = Vec::new();
    let mut items: HashMap<String, TrayItem> = HashMap::new();
    let mut queued: HashSet<String> = HashSet::new();
    let mut fetches = FuturesUnordered::new();
    let start = |key: String, wait: u64| {
        let (bus, executor) = (bus.clone(), executor.clone());
        async move {
            executor.timer(Duration::from_millis(wait)).await;
            let item = within(&executor, fetch(&bus, &key)).await;
            (key, item)
        }
        .boxed()
    };
    let mut list_items = true;
    loop {
        if std::mem::take(&mut list_items) {
            let call = async {
                let at = (Some(WATCHER), WATCHER_PATH);
                bus.call_method(at.0, at.1, Some(WATCHER), "RegisterStatusNotifierHost", &host.as_str())
                    .await?;
                let reply = bus
                    .call_method(
                        at.0,
                        at.1,
                        Some("org.freedesktop.DBus.Properties"),
                        "Get",
                        &(WATCHER, "RegisteredStatusNotifierItems"),
                    )
                    .await?;
                let value: OwnedValue = reply.body().deserialize()?;
                Ok(Vec::<String>::try_from(value)?)
            };
            match within(&executor, call).await {
                Ok(keys) => {
                    items.retain(|k, _| keys.contains(k));
                    for key in &keys {
                        if queued.insert(key.clone()) {
                            fetches.push(start(key.clone(), 0));
                        }
                    }
                    order = keys;
                }
                Err(error) => log::warn!("no system tray yet: {error}"),
            }
        }
        let mut changed = false;
        futures::select! {
            message = watcher.next() => {
                let Some(message) = message else { return Ok(()) };
                let message = message?;
                let Ok(key) = message.body().deserialize::<String>() else { continue };
                match message.header().member().map(|m| m.to_string()).as_deref() {
                    Some("StatusNotifierItemRegistered") => {
                        if !order.contains(&key) {
                            order.push(key.clone());
                        }
                        if queued.insert(key.clone()) {
                            fetches.push(start(key, 0));
                        }
                    }
                    Some("StatusNotifierItemUnregistered") => {
                        order.retain(|k| *k != key);
                        changed = items.remove(&key).is_some();
                    }
                    _ => {}
                }
            }
            message = changes.next() => {
                let Some(message) = message else { return Ok(()) };
                let message = message?;
                let header = message.header();
                let sender = header.sender().map(|s| s.to_string()).unwrap_or_default();
                let path = header.path().map(|p| p.to_string()).unwrap_or_default();
                let hit = items.values().find(|i| i.owner == sender && i.path == path);
                if let Some(key) = hit.map(|i| i.key.clone())
                    && queued.insert(key.clone())
                {
                    // Apps tend to send several of these in a row.
                    fetches.push(start(key, 120));
                }
            }
            change = owners.next() => {
                let Some(change) = change else { return Ok(()) };
                if change.args()?.new_owner().is_some() {
                    list_items = true;
                } else {
                    order.clear();
                    items.clear();
                    changed = true;
                }
            }
            done = fetches.select_next_some() => {
                let (key, item) = done;
                queued.remove(&key);
                match item {
                    Ok(item) if order.contains(&key) => {
                        changed = items.get(&key) != Some(&item);
                        items.insert(key, item);
                    }
                    Ok(_) => {}
                    Err(error) => log::warn!("tray item {key}: {error}"),
                }
            }
        }
        if changed {
            let list = order.iter().filter_map(|k| items.get(k).cloned()).collect();
            if out.unbounded_send(list).is_err() {
                return Ok(());
            }
        }
    }
}

/// `Activate`, `SecondaryActivate` or `ContextMenu`, at a point on the screen.
pub async fn point_call(bus: zbus::Connection, item: TrayItem, method: &'static str, x: i32, y: i32) {
    let at = (x, y);
    let call = bus.call_method(
        Some(item.service.as_str()),
        item.path.as_str(),
        Some(item.iface.as_str()),
        method,
        &at,
    );
    if let Err(error) = call.await {
        log::info!("{method} on {}: {error}", item.id);
    }
}

pub async fn scroll(bus: zbus::Connection, item: TrayItem, delta: i32, direction: &'static str) {
    bus.call_method(
        Some(item.service.as_str()),
        item.path.as_str(),
        Some(item.iface.as_str()),
        "Scroll",
        &(delta, direction),
    )
    .await
    .ok();
}

// ------------------------------------------------------------------- menus

const MENU: &str = "com.canonical.dbusmenu";

/// An entry of an app's menu, before it becomes one of ours.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Separator,
    Item { id: i32, text: String, checked: bool, enabled: bool, children: Vec<Node> },
}

type Layout<'a> = (i32, HashMap<String, Value<'a>>, Vec<Value<'a>>);

/// `_` marks a shortcut, `__` is an underscore.
fn label(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        out.extend(if c == '_' { chars.next() } else { Some(c) });
    }
    out
}

fn parse(layout: Layout) -> Option<Node> {
    let (id, props, children) = layout;
    let string = |k: &str| match props.get(k) {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    };
    let flag = |k: &str| match props.get(k) {
        Some(Value::Bool(b)) => *b,
        _ => true,
    };
    if !flag("visible") {
        return None;
    }
    if string("type") == "separator" {
        return Some(Node::Separator);
    }
    let children = children
        .into_iter()
        .filter_map(|child| {
            let child = if let Value::Value(inner) = child { *inner } else { child };
            parse(Layout::try_from(child).ok()?)
        })
        .collect();
    Some(Node::Item {
        id,
        text: label(&string("label")),
        checked: matches!(props.get("toggle-state"), Some(Value::I32(1))),
        enabled: flag("enabled"),
        children: tidy(children),
    })
}

/// No separators at the ends or next to each other.
fn tidy(nodes: Vec<Node>) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::new();
    for node in nodes {
        if node != Node::Separator || out.last().is_some_and(|n| *n != Node::Separator) {
            out.push(node);
        }
    }
    if out.last() == Some(&Node::Separator) {
        out.pop();
    }
    out
}

pub async fn menu(
    bus: zbus::Connection,
    executor: BackgroundExecutor,
    item: TrayItem,
) -> zbus::Result<Vec<Node>> {
    let Some(path) = item.menu.clone() else { return Ok(Vec::new()) };
    let service = item.service.as_str();
    // Apps fill in their menu on this; not all of them answer.
    let about = bus.call_method(Some(service), path.as_str(), Some(MENU), "AboutToShow", &0i32);
    within(&executor, about).await.ok();
    let none: Vec<&str> = Vec::new();
    let args = (0i32, -1i32, none);
    let call = bus.call_method(Some(service), path.as_str(), Some(MENU), "GetLayout", &args);
    let reply = within(&executor, call).await?;
    let body = reply.body();
    let (_, root): (u32, Layout) = body.deserialize()?;
    Ok(match parse(root) {
        Some(Node::Item { children, .. }) => children,
        _ => Vec::new(),
    })
}

/// Turns an app's menu into ours. Choosing an item tells the app.
pub fn entries(nodes: &[Node], item: &TrayItem, bus: &zbus::Connection) -> Vec<Entry> {
    nodes
        .iter()
        .map(|node| {
            let Node::Item { id, text, checked, enabled, children } = node else {
                return Entry::Separator;
            };
            if !children.is_empty() {
                return Entry::submenu(text.clone(), entries(children, item, bus)).enabled(*enabled);
            }
            let (bus, item, id) = (bus.clone(), item.clone(), *id);
            Entry::new(text.clone(), move |cx| {
                let (bus, item) = (bus.clone(), item.clone());
                cx.background_executor()
                    .spawn(async move {
                        let path = item.menu.unwrap_or_default();
                        let args = (id, "clicked", Value::from(0i32), 0u32);
                        let call = bus.call_method(
                            Some(item.service.as_str()),
                            path.as_str(),
                            Some(MENU),
                            "Event",
                            &args,
                        );
                        if let Err(error) = call.await {
                            log::warn!("menu of {}: {error}", item.id);
                        }
                    })
                    .detach();
            })
            .checked(*checked)
            .enabled(*enabled)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_keys() {
        assert_eq!(split(":1.5/org/a"), (":1.5".into(), "/org/a".into()));
        assert_eq!(split("org.b"), ("org.b".into(), "/StatusNotifierItem".into()));
    }

    #[test]
    fn labels_lose_their_shortcut_marks() {
        assert_eq!(label("_Quit"), "Quit");
        assert_eq!(label("snake__case _x"), "snake_case x");
    }

    #[test]
    fn takes_the_largest_pixmap_as_rgba() {
        let small = (1i32, 1i32, vec![9u8, 9, 9, 9]);
        let large = (2i32, 1i32, vec![255u8, 1, 2, 3, 128, 4, 5, 6]);
        let value = OwnedValue::try_from(Value::from(vec![small, large])).unwrap();
        let image = pixels(Some(&value)).unwrap();
        assert_eq!(image.into_raw(), [1, 2, 3, 255, 4, 5, 6, 128]);
    }

    #[test]
    fn reads_a_menu() {
        let leaf = |id: i32, props: &[(&str, Value<'static>)]| {
            let props: HashMap<String, Value> =
                props.iter().map(|(k, v)| (k.to_string(), v.try_clone().unwrap())).collect();
            Value::from((id, props, Vec::<Value>::new()))
        };
        let rule = || leaf(9, &[("type", "separator".into())]);
        let children = vec![
            rule(),
            leaf(1, &[("label", "_Mute".into()), ("toggle-state", 1i32.into())]),
            leaf(2, &[("label", "Secret".into()), ("visible", false.into())]),
            rule(),
            rule(),
            leaf(3, &[("label", "Quit".into()), ("enabled", false.into())]),
            rule(),
        ];
        let Some(Node::Item { children, .. }) = parse((0, HashMap::new(), children)) else {
            panic!("no menu")
        };
        let item = |id, text: &str, checked, enabled| Node::Item {
            id,
            text: text.into(),
            checked,
            enabled,
            children: vec![],
        };
        assert_eq!(
            children,
            [item(1, "Mute", true, true), Node::Separator, item(3, "Quit", false, false)]
        );
    }
}
