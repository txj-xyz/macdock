//! Global shortcuts: showing the dock, and the Meta key when it opens a
//! launcher of the user's choice.

use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedSender;
use std::path::PathBuf;

const SERVICE: &str = "org.kde.kglobalaccel";
const PATH: &str = "/kglobalaccel";
const IFACE: &str = "org.kde.KGlobalAccel";
const META: i32 = 0x0100_0022;
const ALT_F1: i32 = 0x0800_0000 | 0x0100_0030;
/// `KGlobalAccel::GlobalShortcutLoading` and friends.
const SET_PRESENT: u32 = 2;
const NO_AUTOLOADING: u32 = 4;

/// A key sequence as KDE sends it: up to four key codes.
type Key = (Vec<i32>,);

const TOGGLE: [&str; 4] = ["macdock", "toggle-dock", "MacDock", "Show/Hide Dock"];
const LAUNCHER: [&str; 4] =
    ["macdock", "meta-launcher", "MacDock", "Meta Key: Run Launcher and Show Dock"];
const PLASMA: [&str; 4] = [
    "plasmashell",
    "activate application launcher",
    "plasmashell",
    "Activate Application Launcher",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pressed {
    Toggle,
    /// Meta, while it is ours.
    Launcher,
    /// Meta, or whatever opens Plasma's launcher.
    Plasma,
}

fn key(code: i32) -> Key {
    (vec![code, 0, 0, 0],)
}

fn is_meta(key: &Key) -> bool {
    // With or without the modifier bit of Meta itself.
    key.0.first().is_some_and(|k| k & !0x1000_0000 == META) && key.0.iter().skip(1).all(|k| *k == 0)
}

fn store() -> PathBuf {
    crate::settings::data_dir().join("macdock/plasma-launcher-keys")
}

async fn call<R>(
    bus: &zbus::Connection,
    method: &str,
    args: &(impl serde::Serialize + zbus::zvariant::DynamicType),
) -> zbus::Result<R>
where
    R: serde::de::DeserializeOwned + zbus::zvariant::Type,
{
    bus.call_method(Some(SERVICE), PATH, Some(IFACE), method, args).await?.body().deserialize()
}

async fn keys(bus: &zbus::Connection, action: [&str; 4]) -> zbus::Result<Vec<Key>> {
    call(bus, "shortcutKeys", &(action.to_vec(),)).await
}

/// Registers what the user can assign in System Settings.
pub async fn register(bus: &zbus::Connection) -> zbus::Result<()> {
    for action in [TOGGLE, LAUNCHER] {
        call::<()>(bus, "doRegister", &(action.to_vec(),)).await?;
        let none: Vec<Key> = Vec::new();
        call::<Vec<Key>>(bus, "setShortcutKeys", &(action.to_vec(), none, SET_PRESENT)).await?;
    }
    Ok(())
}

/// Takes the Meta key from Plasma's launcher, remembering what it had.
pub async fn take_meta(bus: &zbus::Connection) -> zbus::Result<()> {
    if keys(bus, LAUNCHER).await?.iter().any(is_meta) {
        return Ok(());
    }
    let plasma = keys(bus, PLASMA).await?;
    let meta = plasma.iter().find(|k| is_meta(k)).cloned().unwrap_or_else(|| key(META));
    if plasma.iter().any(is_meta) {
        let text: Vec<String> = plasma
            .iter()
            .map(|k| k.0.iter().map(i32::to_string).collect::<Vec<_>>().join(","))
            .collect();
        let path = store();
        std::fs::create_dir_all(path.parent().expect("has a folder"))
            .and_then(|_| std::fs::write(&path, text.join("\n")))
            .map_err(|e| zbus::Error::InputOutput(e.into()))?;
    }
    let rest: Vec<Key> = plasma.into_iter().filter(|k| !is_meta(k)).collect();
    call::<()>(bus, "setForeignShortcutKeys", &(PLASMA.to_vec(), rest)).await?;
    let flags = SET_PRESENT | NO_AUTOLOADING;
    call::<Vec<Key>>(bus, "setShortcutKeys", &(LAUNCHER.to_vec(), vec![meta], flags)).await?;
    Ok(())
}

/// Gives the Meta key back to Plasma, if it is ours.
pub async fn release_meta(bus: &zbus::Connection) -> zbus::Result<()> {
    if !keys(bus, LAUNCHER).await?.iter().any(is_meta) {
        return Ok(());
    }
    let none: Vec<Key> = Vec::new();
    let flags = SET_PRESENT | NO_AUTOLOADING;
    call::<Vec<Key>>(bus, "setShortcutKeys", &(LAUNCHER.to_vec(), none, flags)).await?;
    let mut saved = parse(&std::fs::read_to_string(store()).unwrap_or_default());
    if !saved.iter().any(is_meta) {
        saved = vec![key(META), key(ALT_F1)];
    }
    call::<()>(bus, "setForeignShortcutKeys", &(PLASMA.to_vec(), saved)).await
}

fn parse(text: &str) -> Vec<Key> {
    text.lines()
        .map(|l| (l.split(',').filter_map(|c| c.trim().parse().ok()).collect::<Vec<i32>>(),))
        .filter(|k| k.0.len() == 4)
        .collect()
}

pub async fn watch(bus: zbus::Connection, out: UnboundedSender<Pressed>) -> zbus::Result<()> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.kde.kglobalaccel.Component")?
        .member("globalShortcutPressed")?
        .build();
    let mut presses = zbus::MessageStream::for_match_rule(rule, &bus, None).await?;
    while let Some(message) = presses.next().await {
        let message = message?;
        let body = message.body();
        let Ok((component, action, _)) = body.deserialize::<(String, String, i64)>() else { continue };
        let is = |a: [&str; 4]| component == a[0] && action == a[1];
        let pressed = if is(TOGGLE) {
            Pressed::Toggle
        } else if is(LAUNCHER) {
            Pressed::Launcher
        } else if is(PLASMA) {
            Pressed::Plasma
        } else {
            continue;
        };
        if out.unbounded_send(pressed).is_err() {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_meta_key() {
        assert!(is_meta(&key(META)));
        assert!(is_meta(&key(META | 0x1000_0000)));
        assert!(!is_meta(&key(ALT_F1)));
        assert!(!is_meta(&(vec![META, 65, 0, 0],)));
    }

    #[test]
    fn reads_back_saved_keys() {
        assert_eq!(parse("16777250,0,0,0\n150994992,0,0,0\nrubbish\n"), [key(META), key(ALT_F1 | 0x0000_0000)]);
    }
}
