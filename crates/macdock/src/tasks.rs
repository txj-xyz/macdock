//! What the dock shows for applications: launchers and windows, merged.

use crate::apps::{self, Apps};
use crate::settings::Settings;
use crate::wm::WindowInfo;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Task {
    pub key: String,
    pub name: String,
    pub icon: String,
    /// The launcher as written in the settings, when pinned.
    pub launcher: Option<String>,
    /// The desktop file's id, when the app is known.
    pub app: Option<String>,
    pub windows: Vec<WindowInfo>,
}

impl Task {
    pub fn active(&self) -> bool {
        self.windows.iter().any(|w| w.active)
    }
    /// The icon its windows brought along, if any.
    pub fn picture(&self) -> Option<&image::RgbaImage> {
        self.windows.iter().find_map(|w| w.picture.as_deref())
    }
    pub fn attention(&self) -> bool {
        self.windows.iter().any(|w| w.attention)
    }
}

pub fn build(
    settings: &Settings,
    apps: &Apps,
    windows: &[WindowInfo],
    desktop: Option<&str>,
) -> Vec<Task> {
    let mut tasks: Vec<Task> = Vec::new();
    for url in &settings.launchers {
        let app = apps.for_launcher(url);
        let key = app.map_or_else(|| url.clone(), |a| apps::key(&a.id));
        if tasks.iter().any(|t| t.key == key) {
            continue;
        }
        tasks.push(Task {
            name: app.map_or_else(|| url.clone(), |a| a.name.clone()),
            icon: app.map(|a| a.icon.clone()).unwrap_or_default(),
            app: app.map(|a| a.id.clone()),
            launcher: Some(url.clone()),
            windows: Vec::new(),
            key,
        });
    }
    for window in windows {
        if settings.current_desktop_only && !on_desktop(window, desktop) {
            continue;
        }
        let app = apps.for_window(&window.app_id);
        let key = app.map_or_else(|| apps::key(&window.app_id), |a| apps::key(&a.id));
        let index = tasks.iter().position(|t| t.key == key).unwrap_or_else(|| {
            tasks.push(Task {
                name: app.map_or_else(|| window.title.clone(), |a| a.name.clone()),
                icon: app.map_or_else(|| window.icon.clone(), |a| a.icon.clone()),
                app: app.map(|a| a.id.clone()),
                launcher: None,
                windows: Vec::new(),
                key: key.clone(),
            });
            tasks.len() - 1
        });
        tasks[index].windows.push(window.clone());
    }
    tasks.retain(|t| !settings.hidden_apps.contains(&t.key));
    tasks
}

/// A window on no desktop in particular is on all of them.
pub fn on_desktop(window: &WindowInfo, desktop: Option<&str>) -> bool {
    match desktop {
        Some(desktop) => window.desktops.is_empty() || window.desktops.iter().any(|d| d == desktop),
        None => true,
    }
}

/// What a click on an app does.
#[derive(Debug, PartialEq)]
pub enum Click {
    Launch,
    Minimize(Vec<String>),
    Activate(Vec<String>),
}

pub fn click(task: &Task, click_to_minimize: bool) -> Click {
    let mut windows: Vec<&WindowInfo> = task.windows.iter().collect();
    if windows.is_empty() {
        return Click::Launch;
    }
    windows.sort_by_key(|w| w.last_active);
    let ids = |list: &[&WindowInfo]| list.iter().map(|w| w.uuid.clone()).collect::<Vec<_>>();
    let shown: Vec<&WindowInfo> = windows.iter().copied().filter(|w| !w.minimized).collect();
    if shown.is_empty() {
        // All minimized: bring back the last one used.
        return Click::Activate(ids(&windows[windows.len() - 1..]));
    }
    match (task.active(), click_to_minimize) {
        (true, true) => Click::Minimize(ids(&shown)),
        (true, false) if shown.len() > 1 => Click::Activate(ids(&shown[..1])),
        (true, false) => Click::Activate(Vec::new()),
        (false, _) => Click::Activate(ids(&shown)),
    }
}

/// The window to switch to when scrolling over an app.
pub fn cycle(task: &Task, forward: bool) -> Option<String> {
    let mut windows: Vec<&WindowInfo> = task.windows.iter().collect();
    windows.sort_by_key(|w| w.last_active);
    let at = if forward { 0 } else { windows.len().saturating_sub(2) };
    windows.get(at).map(|w| w.uuid.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(uuid: &str, app: &str, last: u64, minimized: bool, active: bool) -> WindowInfo {
        WindowInfo {
            uuid: uuid.into(),
            app_id: app.into(),
            title: format!("{app} {uuid}"),
            last_active: last,
            minimized,
            active,
            ..Default::default()
        }
    }

    #[test]
    fn merges_windows_into_launchers() {
        let settings = Settings {
            launchers: vec!["applications:a.desktop".into(), "applications:b.desktop".into()],
            hidden_apps: vec!["hidden".into()],
            ..Settings::default()
        };
        // Without installed apps the launchers are known by their URL.
        let windows = [window("1", "c", 1, false, false), window("2", "c", 2, false, true), window("3", "hidden", 3, false, false)];
        let tasks = build(&settings, &Apps::default(), &windows, None);
        assert_eq!(tasks.len(), 3);
        assert_eq!((tasks[2].key.as_str(), tasks[2].windows.len()), ("c", 2));
        assert!(tasks[2].active() && tasks[0].launcher.is_some());
    }

    #[test]
    fn clicks_follow_macos_with_click_to_minimize() {
        let task = |windows: Vec<WindowInfo>| Task { windows, ..Default::default() };
        assert_eq!(click(&task(vec![]), true), Click::Launch);
        let front = task(vec![window("1", "a", 5, false, true), window("2", "a", 1, false, false), window("3", "a", 2, true, false)]);
        assert_eq!(click(&front, true), Click::Minimize(vec!["2".into(), "1".into()]));
        assert_eq!(click(&front, false), Click::Activate(vec!["2".into()]));
        let hidden = task(vec![window("1", "a", 5, true, false), window("2", "a", 9, true, false)]);
        assert_eq!(click(&hidden, true), Click::Activate(vec!["2".into()]));
        assert_eq!(cycle(&front, true), Some("2".into()));
    }

    #[test]
    fn windows_on_all_desktops_are_on_each() {
        let mut w = window("1", "a", 0, false, false);
        assert!(on_desktop(&w, Some("x")));
        w.desktops = vec!["y".into()];
        assert!(!on_desktop(&w, Some("x")) && on_desktop(&w, Some("y")) && on_desktop(&w, None));
    }
}
