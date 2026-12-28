//! Settings, in the same `~/.config/macdockrc` the Qt version uses. Entries and
//! groups this version does not know are kept as they are.

use std::path::{Path, PathBuf};

pub fn config_dir() -> PathBuf {
    env_dir("XDG_CONFIG_HOME", ".config")
}
pub fn data_dir() -> PathBuf {
    env_dir("XDG_DATA_HOME", ".local/share")
}
pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}
fn env_dir(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => home().join(fallback),
    }
}

trait Value: Sized {
    fn parse(raw: &str) -> Option<Self>;
    fn print(&self) -> String;
}
impl Value for bool {
    fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_lowercase().as_str() {
            "true" | "on" | "yes" | "1" => Some(true),
            "false" | "off" | "no" | "0" => Some(false),
            _ => None,
        }
    }
    fn print(&self) -> String {
        self.to_string()
    }
}
impl Value for i32 {
    fn parse(raw: &str) -> Option<Self> {
        raw.parse().ok()
    }
    fn print(&self) -> String {
        self.to_string()
    }
}
impl Value for String {
    fn parse(raw: &str) -> Option<Self> {
        Some(unescape(raw))
    }
    fn print(&self) -> String {
        escape(self)
    }
}
impl Value for Vec<String> {
    fn parse(raw: &str) -> Option<Self> {
        Some(split_list(&unescape(raw)))
    }
    fn print(&self) -> String {
        let items: Vec<String> =
            self.iter().map(|s| s.replace('\\', "\\\\").replace(',', "\\,")).collect();
        // KConfig writes a list holding one empty string as `\0`.
        if self.len() == 1 && self[0].is_empty() { "\\\\0".into() } else { escape(&items.join(",")) }
    }
}

/// KConfig's escapes for one value.
fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => out.extend(['\\', other]),
            None => out.push('\\'),
        }
    }
    out
}
fn escape(value: &str) -> String {
    let mut out = value
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
        .replace('\r', "\\r");
    if out.starts_with(' ') {
        out.replace_range(0..1, "\\s");
    }
    if out.len() > 1 && out.ends_with(' ') {
        out.replace_range(out.len() - 1.., "\\s");
    }
    out
}
/// Splits at commas that are not escaped.
fn split_list(value: &str) -> Vec<String> {
    if value.is_empty() {
        return Vec::new();
    }
    if value == "\\0" {
        return vec![String::new()];
    }
    let mut list = vec![String::new()];
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        let item = list.last_mut().expect("never empty");
        match c {
            '\\' => item.extend(chars.next()),
            ',' => list.push(String::new()),
            c => item.push(c),
        }
    }
    list
}

macro_rules! settings {
    ($($(#[$doc:meta])* $field:ident / $key:literal : $ty:ty = $default:expr;)*) => {
        #[derive(Clone, Debug, PartialEq)]
        pub struct Settings { $($(#[$doc])* pub $field: $ty,)* }

        impl Default for Settings {
            fn default() -> Self { Self { $($field: $default,)* } }
        }
        impl Settings {
            fn set(&mut self, key: &str, raw: &str) {
                match key {
                    $($key => if let Some(v) = <$ty as Value>::parse(raw) { self.$field = v; },)*
                    _ => {}
                }
            }
            fn entries(&self) -> Vec<(&'static str, String)> {
                vec![$(($key, self.$field.print()),)*]
            }
        }
    };
}

settings! {
    icon_size / "iconSize": i32 = 52;
    magnification / "magnification": bool = true;
    magnified_size / "magnifiedSize": i32 = 100;
    floating_gap / "floatingGap": i32 = 6;
    /// 0 is square corners, 100 a pill.
    corner_roundness / "cornerRoundness": i32 = 80;
    /// Output to live on. Empty is the primary one.
    screen_name / "screenName": String = String::new();
    auto_hide / "autoHide": bool = false;
    dodge_windows / "dodgeWindows": bool = false;
    dodge_active_only / "dodgeActiveOnly": bool = false;
    show_delay / "showDelay": i32 = 120;
    hide_delay / "hideDelay": i32 = 350;
    window_previews / "windowPreviews": bool = true;
    highlight_windows / "highlightWindows": bool = true;
    show_indicators / "showIndicators": bool = true;
    bounce_on_launch / "bounceOnLaunch": bool = true;
    bounce_on_attention / "bounceOnAttention": bool = true;
    show_badges / "showBadges": bool = true;
    click_to_minimize / "clickToMinimize": bool = true;
    current_desktop_only / "currentDesktopOnly": bool = false;
    scroll_to_cycle / "scrollToCycle": bool = true;
    /// 0 follows the system, 1 is light, 2 is dark.
    theme / "theme": i32 = 0;
    blur_behind / "blurBehind": bool = true;
    /// 0 frosted glass, 1 Liquid Glass, 2 flat dark, 3 flat light.
    glass_material / "glassMaterial": i32 = 1;
    /// 0 is rust-glass's Clear, 1 its Regular.
    liquid_style / "liquidStyle": i32 = 0;
    liquid_refraction / "liquidRefraction": i32 = 10;
    liquid_edge_size / "liquidEdgeSize": i32 = 2;
    liquid_fringing / "liquidFringing": i32 = 3;
    liquid_blur / "liquidBlur": i32 = 4;
    liquid_edge_lighting / "liquidEdgeLighting": bool = true;
    mac_icons / "macIcons": bool = false;
    mac_icon_theme / "macIconTheme": String = String::new();
    custom_icons / "customIcons": bool = false;
    meta_reveals_dock / "metaRevealsDock": bool = true;
    meta_launcher_command / "metaLauncherCommand": String = String::new();
    show_trash / "showTrash": bool = true;
    show_tray / "showTray": bool = true;
    hidden_apps / "hiddenApps": Vec<String> = Vec::new();
    hidden_tray_items / "hiddenTrayItems": Vec<String> = Vec::new();
    stacks / "stacks": Vec<String> = Vec::new();
    launchers / "launchers": Vec<String> = Vec::new();
}

const GROUP: &str = "[General]";

impl Settings {
    pub fn path() -> PathBuf {
        config_dir().join("macdockrc")
    }

    pub fn load(path: &Path) -> Self {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let mut settings = Self::from_text(&text);
        if !text.contains("\nstacks=") {
            let downloads = home().join("Downloads");
            if downloads.is_dir() {
                settings.stacks = vec![downloads.to_string_lossy().into_owned()];
            }
        }
        if !text.contains("\nlaunchers=") {
            settings.launchers = vec!["preferred://browser".into(), "preferred://filemanager".into()];
        }
        settings
    }

    fn from_text(text: &str) -> Self {
        let mut settings = Self::default();
        let mut inside = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                inside = line == GROUP;
            } else if inside && let Some((key, value)) = line.split_once('=') {
                settings.set(key.trim(), value.trim());
            }
        }
        settings
    }

    /// `text` with this version's entries replaced and everything else kept.
    fn merged_into(&self, text: &str) -> String {
        let entries = self.entries();
        let mut rest = Vec::new();
        let mut kept = Vec::new();
        let mut inside = false;
        for line in text.lines() {
            if line.trim().starts_with('[') {
                inside = line.trim() == GROUP;
                if inside {
                    continue;
                }
            }
            if !inside {
                rest.push(line.to_string());
            } else if let Some((key, _)) = line.split_once('=')
                && !entries.iter().any(|(known, _)| *known == key.trim())
            {
                kept.push(line.to_string());
            }
        }
        kept.extend(entries.iter().map(|(key, value)| format!("{key}={value}")));
        kept.sort();
        let mut out = format!("{GROUP}\n{}\n", kept.join("\n"));
        let rest = rest.join("\n");
        if !rest.trim().is_empty() {
            out.push('\n');
            out.push_str(rest.trim());
            out.push('\n');
        }
        out
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let old = std::fs::read_to_string(path).unwrap_or_default();
        let new = self.merged_into(&old);
        if new == old {
            return Ok(());
        }
        // Written next to it first, so a crash never leaves half a file.
        let temp = path.with_extension("new");
        std::fs::write(&temp, new)?;
        std::fs::rename(temp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "[General]\nautoHide=true\nhiddenApps=\niconSize=42\n\
        launchers=applications:zen.desktop,applications:PoB Redux.desktop\n\
        metaRunsPrevious=true\nstacks=/home/a/With\\\\, comma,/b\n\n\
        [Restore]\nlauncherKeys=Meta,Alt+F1\n";

    #[test]
    fn reads_what_the_qt_version_wrote() {
        let s = Settings::from_text(FILE);
        assert!(s.auto_hide);
        assert_eq!(s.icon_size, 42);
        assert!(s.hidden_apps.is_empty());
        assert_eq!(s.launchers[1], "applications:PoB Redux.desktop");
        assert_eq!(s.stacks, ["/home/a/With, comma", "/b"]);
    }

    #[test]
    fn keeps_what_it_does_not_know() {
        let s = Settings::from_text(FILE);
        let out = s.merged_into(FILE);
        assert!(out.contains("metaRunsPrevious=true"));
        assert!(out.contains("[Restore]\nlauncherKeys=Meta,Alt+F1"));
        assert_eq!(Settings::from_text(&out), s);
        assert_eq!(s.merged_into(&out), out);
    }

    #[test]
    fn bad_values_fall_back_to_defaults() {
        let s = Settings::from_text("[General]\niconSize=big\nautoHide=perhaps\n");
        assert_eq!(s, Settings::default());
    }
}
