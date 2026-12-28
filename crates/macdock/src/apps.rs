//! Installed applications: finding the one a window or launcher belongs to,
//! its icon, and starting it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Action {
    pub id: String,
    pub name: String,
    pub exec: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    /// The desktop file's name without `.desktop`, as written.
    pub id: String,
    pub name: String,
    pub icon: String,
    pub path: PathBuf,
    pub wm_class: String,
    pub hidden: bool,
    pub single_window: bool,
    pub actions: Vec<Action>,
}

/// The key windows, launchers and settings share: the lower-case desktop id.
pub fn key(id: &str) -> String {
    let id = id.to_lowercase();
    id.strip_suffix(".desktop").unwrap_or(&id).to_string()
}

pub fn path_from_url(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| rest.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(bytes[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    Some(PathBuf::from(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(out)))
}

pub fn data_dirs() -> Vec<PathBuf> {
    let system = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let system = if system.is_empty() { "/usr/local/share:/usr/share".into() } else { system };
    std::iter::once(crate::settings::data_dir())
        .chain(system.split(':').filter(|s| !s.is_empty()).map(PathBuf::from))
        .collect()
}

fn languages() -> Vec<String> {
    let raw = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()))
        .unwrap_or_default();
    let full = raw.split(['.', '@']).next().unwrap_or("").to_string();
    let short = full.split('_').next().unwrap_or("").to_string();
    vec![full, short]
}

fn parse(id: String, path: PathBuf, text: &str, languages: &[String]) -> Option<App> {
    let mut groups: HashMap<&str, HashMap<&str, &str>> = HashMap::new();
    let mut group = "";
    for line in text.lines().map(str::trim) {
        if line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            group = name;
        } else if let Some((k, v)) = line.split_once('=') {
            groups.entry(group).or_default().entry(k.trim()).or_insert(v.trim());
        }
    }
    let localized = |g: &HashMap<&str, &str>, k: &str| -> String {
        languages
            .iter()
            .filter(|l| !l.is_empty())
            .find_map(|l| g.get(format!("{k}[{l}]").as_str()))
            .or_else(|| g.get(k))
            .map(|s| s.to_string())
            .unwrap_or_default()
    };
    let main = groups.get("Desktop Entry")?;
    if main.get("Type").is_some_and(|t| *t != "Application") {
        return None;
    }
    let is = |k: &str| main.get(k).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let actions = main
        .get("Actions")
        .map(|list| list.split(';').filter(|a| !a.is_empty()).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|action| {
            let g = groups.get(format!("Desktop Action {action}").as_str())?;
            Some(Action {
                id: action.to_string(),
                name: localized(g, "Name"),
                exec: g.get("Exec")?.to_string(),
            })
        })
        .collect();
    Some(App {
        name: localized(main, "Name"),
        icon: localized(main, "Icon"),
        wm_class: main.get("StartupWMClass").unwrap_or(&"").to_string(),
        hidden: is("Hidden") || is("NoDisplay"),
        single_window: is("SingleMainWindow") || is("X-GNOME-SingleWindow"),
        actions,
        id,
        path,
    })
}

#[derive(Default)]
pub struct Apps {
    by_key: HashMap<String, App>,
    by_class: HashMap<String, String>,
    /// The keys of the apps behind `preferred://`. Asking takes a process, far
    /// too slow for every refresh.
    preferred: HashMap<&'static str, String>,
}

impl Apps {
    pub fn load() -> Self {
        let mut apps = Self::default();
        let languages = languages();
        // The user's own files win over the system's.
        for dir in data_dirs() {
            let root = dir.join("applications");
            apps.scan(&root, &root, &languages, 0);
        }
        // A class several apps claim goes to one that shows in menus.
        let mut list: Vec<&App> = apps.by_key.values().filter(|a| !a.wm_class.is_empty()).collect();
        list.sort_by(|a, b| (a.hidden, &a.id).cmp(&(b.hidden, &b.id)));
        for app in list {
            apps.by_class.entry(app.wm_class.to_lowercase()).or_insert_with(|| key(&app.id));
        }
        for (role, mime) in [
            ("filemanager", "inode/directory"),
            ("browser", "x-scheme-handler/https"),
            ("mailer", "x-scheme-handler/mailto"),
        ] {
            if let Some(id) = default_for(mime) {
                apps.preferred.insert(role, key(&id));
            }
        }
        apps
    }

    fn scan(&mut self, root: &Path, dir: &Path, languages: &[String], depth: u32) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for path in entries.flatten().map(|e| e.path()) {
            if path.is_dir() {
                if depth < 4 {
                    self.scan(root, &path, languages, depth + 1);
                }
                continue;
            }
            if path.extension().is_none_or(|e| e != "desktop") {
                continue;
            }
            let Ok(relative) = path.strip_prefix(root) else { continue };
            let id = relative.with_extension("").to_string_lossy().replace('/', "-");
            if self.by_key.contains_key(&key(&id)) {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&path)
                && let Some(app) = parse(id.clone(), path, &text, languages)
            {
                self.by_key.insert(key(&id), app);
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<&App> {
        self.by_key.get(key)
    }

    /// The app a window with this app id belongs to.
    pub fn for_window(&self, app_id: &str) -> Option<&App> {
        let k = key(app_id);
        // Steam's shortcuts know their game only by its icon.
        if let Some(game) = k.strip_prefix("steam_app_") {
            let icon = format!("steam_icon_{game}");
            if let Some(app) = self.by_key.values().filter(|a| a.icon == icon).min_by_key(|a| &a.id) {
                return Some(app);
            }
        }
        self.by_key
            .get(&k)
            .or_else(|| self.by_class.get(&k).and_then(|k| self.by_key.get(k)))
            .or_else(|| {
                // org.kde.konsole is also known as konsole, and the other way round.
                let tail = k.rsplit('.').next().unwrap_or(&k);
                if tail != k {
                    return self.by_key.get(tail);
                }
                let suffix = format!(".{k}");
                self.by_key
                    .values()
                    .filter(|a| !a.hidden && key(&a.id).ends_with(&suffix))
                    .min_by(|a, b| a.id.cmp(&b.id))
            })
    }

    /// The app that calls itself `name`.
    pub fn named(&self, name: &str) -> Option<&App> {
        self.by_key.values().filter(|a| !a.hidden && a.name.eq_ignore_ascii_case(name)).min_by_key(|a| &a.id)
    }

    /// The app of a launcher as Plasma writes them: `applications:x.desktop`,
    /// `preferred://browser` or a file.
    pub fn for_launcher(&self, url: &str) -> Option<&App> {
        let url = url.split('?').next().unwrap_or(url);
        if let Some(id) = url.strip_prefix("applications:") {
            return self.get(&key(id));
        }
        if let Some(role) = url.strip_prefix("preferred://") {
            return self.get(self.preferred.get(role)?);
        }
        let path = path_from_url(url)?;
        self.by_key.values().find(|a| a.path == path)
    }
}

fn default_for(mime: &str) -> Option<String> {
    let out = Command::new("xdg-mime").args(["query", "default", mime]).output().ok()?;
    let id = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!id.is_empty()).then_some(id)
}

/// Runs a program that lives on without the dock, and reaps it.
pub fn spawn(program: &str, args: &[&str]) {
    let child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    match child {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(error) => log::error!("could not start {program}: {error}"),
    }
}

/// `kstart` goes through KDE's own launcher job, which gives each app its own
/// systemd scope: it outlives the dock and shows up right in System Monitor.
pub fn launch(app: &App) {
    spawn("kstart", &["--application", &app.id]);
}

pub fn run_action(action: &Action) {
    // Field codes stand for files, and there are none.
    let words: Vec<String> = split_command(&action.exec)
        .into_iter()
        .filter(|w| !(w.len() == 2 && w.starts_with('%') && w != "%%"))
        .collect();
    if let Some((program, args)) = words.split_first() {
        let mut all = vec!["--", program.as_str()];
        all.extend(args.iter().map(String::as_str));
        spawn("kstart", &all);
    }
}

fn split_command(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            '\\' if quoted => word.get_or_insert_default().extend(chars.next()),
            c if c.is_whitespace() && !quoted => words.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

pub fn open(path_or_url: &str) {
    spawn("xdg-open", &[path_or_url]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, text: &str) -> App {
        parse(id.into(), PathBuf::from(format!("/x/{id}.desktop")), text, &["de_DE".into(), "de".into()])
            .unwrap()
    }

    #[test]
    fn reads_a_desktop_file() {
        let a = app(
            "zen",
            "[Desktop Entry]\nType=Application\nName=Zen\nName[de]=Zen DE\nIcon=zen-browser\n\
             StartupWMClass=zen\nActions=new;gone;\n[Desktop Action new]\nName=New Window\nExec=zen --new %u\n",
        );
        assert_eq!((a.name.as_str(), a.icon.as_str()), ("Zen DE", "zen-browser"));
        assert_eq!(a.actions.len(), 1);
    }

    #[test]
    fn finds_the_app_of_a_window() {
        let mut apps = Apps::default();
        for a in [
            app("PoB Redux", "[Desktop Entry]\nName=PoB\nStartupWMClass=pob-redux\n"),
            app("Some Game", "[Desktop Entry]\nName=Game\nIcon=steam_icon_42\n"),
            app("org.kde.konsole", "[Desktop Entry]\nName=Konsole\n"),
        ] {
            if !a.wm_class.is_empty() {
                apps.by_class.insert(a.wm_class.to_lowercase(), key(&a.id));
            }
            apps.by_key.insert(key(&a.id), a);
        }
        assert_eq!(apps.for_window("pob-redux").unwrap().id, "PoB Redux");
        assert_eq!(apps.for_window("konsole").unwrap().id, "org.kde.konsole");
        assert_eq!(apps.for_launcher("applications:PoB Redux.desktop").unwrap().name, "PoB");
        assert_eq!(apps.for_window("steam_app_42").unwrap().id, "Some Game");
        assert!(apps.for_window("nothing").is_none());
    }

    #[test]
    fn splits_commands_and_urls() {
        assert_eq!(split_command(r#""/opt/a b/run" --x "say \"hi\"" %U"#), ["/opt/a b/run", "--x", "say \"hi\"", "%U"]);
        assert_eq!(path_from_url("file:///a%20b/%C3%A9").unwrap(), PathBuf::from("/a b/é"));
        assert!(path_from_url("https://x").is_none());
    }
}
