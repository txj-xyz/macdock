//! Icon files: the user's own, then the dock's macOS-style theme, then the
//! system's theme.

use crate::settings::Settings;
use gpui::RenderImage;
use image::{Frame, RgbaImage, imageops};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Theme {
    /// Folders that hold icons, with the size drawn for and whether they scale.
    folders: Vec<(PathBuf, u32, bool)>,
}

pub struct Icons {
    custom: HashMap<String, PathBuf>,
    themes: Vec<Theme>,
    images: RefCell<HashMap<(PathBuf, u32), Option<Arc<RenderImage>>>>,
    /// Icons that tray apps sent as pixels.
    pictures: RefCell<Vec<(RgbaImage, Arc<RenderImage>)>>,
}

fn icon_roots() -> Vec<PathBuf> {
    std::iter::once(crate::settings::home().join(".icons"))
        .chain(crate::apps::data_dirs().into_iter().map(|d| d.join("icons")))
        .collect()
}

fn ini(path: &Path) -> Option<HashMap<String, HashMap<String, String>>> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut groups: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut group = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            group = name.to_string();
        } else if let Some((k, v)) = line.split_once('=') {
            groups.entry(group.clone()).or_default().insert(k.trim().into(), v.trim().into());
        }
    }
    Some(groups)
}

fn load_theme(name: &str, roots: &[PathBuf], seen: &mut HashSet<String>, out: &mut Vec<Theme>) {
    if name.is_empty() || !seen.insert(name.to_string()) {
        return;
    }
    let Some(index) = roots.iter().find_map(|r| ini(&r.join(name).join("index.theme"))) else {
        return;
    };
    let main = index.get("Icon Theme").cloned().unwrap_or_default();
    let list = |key: &str| -> Vec<String> {
        main.get(key)
            .map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default()
    };
    let mut folders = Vec::new();
    for sub in list("Directories").into_iter().chain(list("ScaledDirectories")) {
        if sub.contains("symbolic") {
            continue;
        }
        let info = index.get(&sub);
        let number = |key: &str| info.and_then(|i| i.get(key)).and_then(|v| v.parse::<u32>().ok());
        let size = number("Size").unwrap_or(48) * number("Scale").unwrap_or(1);
        let scalable = info.and_then(|i| i.get("Type")).is_some_and(|t| t == "Scalable");
        for root in roots {
            let dir = root.join(name).join(&sub);
            if dir.is_dir() {
                folders.push((dir, size, scalable));
            }
        }
    }
    // The largest first: icons are shown magnified.
    folders.sort_by_key(|(_, size, scalable)| std::cmp::Reverse((*scalable, *size)));
    out.push(Theme { folders });
    for parent in list("Inherits") {
        if parent != "hicolor" {
            load_theme(&parent, roots, seen, out);
        }
    }
}

/// Installed icon themes modelled on macOS, best first.
pub fn mac_themes() -> Vec<String> {
    const FAMILIES: [&str; 11] = [
        "mactahoe", "whitesur", "mcmojave", "mcsur", "cupertino", "mkos-big-sur", "bigsur",
        "monterey", "ventura", "sonoma", "sequoia",
    ];
    let mut found: Vec<String> = Vec::new();
    for root in icon_roots() {
        for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_lowercase();
            if found.contains(&name) || !FAMILIES.iter().any(|f| lower.starts_with(f)) {
                continue;
            }
            // Cursor themes have an index too, but no folders of icons.
            let has_icons = ini(&entry.path().join("index.theme"))
                .and_then(|i| i.get("Icon Theme").map(|t| t.contains_key("Directories")))
                .unwrap_or(false);
            if has_icons {
                found.push(name);
            }
        }
    }
    found.sort_by_key(|name| {
        let lower = name.to_lowercase();
        let family = FAMILIES.iter().position(|f| lower.starts_with(f)).unwrap_or(9).min(2);
        (family, name.contains('-'), lower)
    });
    found
}

fn system_theme() -> String {
    ini(&crate::settings::config_dir().join("kdeglobals"))
        .and_then(|g| g.get("Icons")?.get("Theme").cloned())
        .unwrap_or_else(|| "breeze".into())
}

impl Icons {
    pub fn custom_folder() -> PathBuf {
        crate::settings::data_dir().join("macdock/icons")
    }

    pub fn load(settings: &Settings) -> Self {
        const KINDS: [&str; 6] = ["icns", "png", "svg", "svgz", "webp", "jpg"];
        let mut custom: HashMap<String, PathBuf> = HashMap::new();
        if settings.custom_icons {
            let files = std::fs::read_dir(Self::custom_folder()).into_iter().flatten().flatten();
            for path in files.map(|f| f.path()) {
                let rank = |p: &Path| {
                    let kind = p.extension()?.to_str()?.to_lowercase();
                    KINDS.iter().position(|k| *k == kind)
                };
                let (Some(new), Some(stem)) = (rank(&path), path.file_stem()) else { continue };
                let stem = stem.to_string_lossy().to_lowercase();
                if custom.get(&stem).and_then(|p| rank(p)).is_none_or(|old| new < old) {
                    custom.insert(stem, path);
                }
            }
        }
        let roots = icon_roots();
        let (mut themes, mut seen) = (Vec::new(), HashSet::new());
        if settings.mac_icons {
            let installed = mac_themes();
            let chosen = installed
                .iter()
                .find(|t| **t == settings.mac_icon_theme)
                .or_else(|| installed.first());
            if let Some(theme) = chosen {
                // Only its own icons: its parents come after the user's theme.
                let mut own = Vec::new();
                load_theme(theme, &roots, &mut HashSet::new(), &mut own);
                own.truncate(1);
                themes.extend(own);
            }
        }
        load_theme(&system_theme(), &roots, &mut seen, &mut themes);
        load_theme("hicolor", &roots, &mut seen, &mut themes);
        load_theme("breeze", &roots, &mut seen, &mut themes);
        Self { custom, themes, images: RefCell::default(), pictures: RefCell::default() }
    }

    fn themed(&self, name: &str) -> Option<PathBuf> {
        for theme in &self.themes {
            for (folder, _, _) in &theme.folders {
                for kind in ["svg", "png", "svgz"] {
                    let path = folder.join(format!("{name}.{kind}"));
                    if path.is_file() {
                        return Some(path);
                    }
                }
            }
        }
        crate::apps::data_dirs().iter().find_map(|dir| {
            ["svg", "png"]
                .iter()
                .map(|kind| dir.join("pixmaps").join(format!("{name}.{kind}")))
                .find(|p| p.is_file())
        })
    }

    /// The file for an icon. The user's own icons are matched by app key, the
    /// last part of it, the icon's name and the app's name.
    pub fn path(&self, icon: &str, app_key: &str, app_name: &str) -> Option<PathBuf> {
        let tail = app_key.rsplit('.').next().unwrap_or("");
        for name in [app_key, tail, icon, app_name] {
            if let Some(path) = self.custom.get(&name.to_lowercase()).filter(|_| !name.is_empty()) {
                return Some(path.clone());
            }
        }
        if icon.starts_with('/') {
            return Some(PathBuf::from(icon)).filter(|p| p.is_file());
        }
        if icon.is_empty() { None } else { self.themed(icon) }
    }

    pub fn get(&self, icon: &str, app_key: &str, app_name: &str, size: u32) -> Option<Arc<RenderImage>> {
        let path = self
            .path(icon, app_key, app_name)
            .or_else(|| self.themed("application-x-executable"))?;
        self.images
            .borrow_mut()
            .entry((path.clone(), size))
            .or_insert_with(|| match rasterize(&path, size) {
                Ok(picture) => Some(to_image(picture)),
                Err(error) => {
                    log::warn!("could not read the icon {}: {error}", path.display());
                    None
                }
            })
            .clone()
    }

    pub fn tray(&self, picture: &crate::tray::Picture, size: u32) -> Option<Arc<RenderImage>> {
        let named = || (!picture.name.is_empty()).then(|| self.themed(&picture.name)).flatten();
        if let Some(path) = picture.file.clone().or_else(named) {
            return self
                .images
                .borrow_mut()
                .entry((path.clone(), size))
                .or_insert_with(|| rasterize(&path, size).ok().map(to_image))
                .clone();
        }
        let pixels = picture.pixels.as_ref()?;
        let mut known = self.pictures.borrow_mut();
        if let Some((_, image)) = known.iter().find(|(p, _)| p == pixels) {
            return Some(image.clone());
        }
        // Animated tray icons would pile up.
        if known.len() > 64 {
            known.clear();
        }
        let image = to_image(pixels.clone());
        known.push((pixels.clone(), image.clone()));
        Some(image)
    }
}

pub fn to_image(mut picture: RgbaImage) -> Arc<RenderImage> {
    // gpui takes BGRA.
    for pixel in picture.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![Frame::new(picture)]))
}

/// The largest picture of a macOS icon file. All but the oldest hold PNGs.
fn icns(data: &[u8]) -> Option<&[u8]> {
    let mut rest = data.strip_prefix(b"icns")?.get(4..)?;
    let mut best: Option<&[u8]> = None;
    while rest.len() >= 8 {
        let length = u32::from_be_bytes(rest[4..8].try_into().ok()?) as usize;
        let entry = rest.get(8..length)?;
        if entry.starts_with(b"\x89PNG") && best.is_none_or(|b| entry.len() > b.len()) {
            best = Some(entry);
        }
        rest = &rest[length..];
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_largest_picture_in_an_icns() {
        let mut data = b"icns\0\0\0\0".to_vec();
        for (kind, body) in [(b"ic07", &b"\x89PNG1"[..]), (b"ic09", b"\x89PNG123"), (b"info", b"longer than both")] {
            data.extend(kind);
            data.extend((body.len() as u32 + 8).to_be_bytes());
            data.extend(body);
        }
        assert_eq!(icns(&data), Some(&b"\x89PNG123"[..]));
        assert_eq!(icns(b"nonsense"), None);
    }
}

fn rasterize(path: &Path, size: u32) -> anyhow::Result<RgbaImage> {
    let size = size.max(1);
    let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if kind == "svg" || kind == "svgz" {
        return rasterize_svg(&std::fs::read(path)?, size, path.parent());
    }
    let picture = if kind == "icns" {
        let data = std::fs::read(path)?;
        let png = icns(&data).ok_or_else(|| anyhow::anyhow!("no PNG picture in it"))?;
        image::load_from_memory(png)?
    } else {
        image::ImageReader::open(path)?.with_guessed_format()?.decode()?
    };
    let k = size as f64 / picture.width().max(picture.height()).max(1) as f64;
    let (w, h) = (
        ((picture.width() as f64 * k).round() as u32).clamp(1, size),
        ((picture.height() as f64 * k).round() as u32).clamp(1, size),
    );
    let small = imageops::resize(&picture.to_rgba8(), w, h, imageops::FilterType::Lanczos3);
    let mut out = RgbaImage::new(size, size);
    imageops::replace(&mut out, &small, ((size - w) / 2) as i64, ((size - h) / 2) as i64);
    Ok(out)
}

pub fn rasterize_svg(data: &[u8], size: u32, folder: Option<&Path>) -> anyhow::Result<RgbaImage> {
    use resvg::{tiny_skia, usvg};
    let options = usvg::Options { resources_dir: folder.map(Path::to_path_buf), ..Default::default() };
    let tree = usvg::Tree::from_data(data, &options)?;
    let mut pixmap = tiny_skia::Pixmap::new(size, size)
        .ok_or_else(|| anyhow::anyhow!("no room for {size} pixels"))?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let k = size as f32 / w.max(h);
    let transform = tiny_skia::Transform::from_translate(
        (size as f32 - w * k) / 2.0,
        (size as f32 - h * k) / 2.0,
    )
    .pre_scale(k, k);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let straight = pixmap.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    });
    RgbaImage::from_raw(size, size, straight.collect()).ok_or_else(|| anyhow::anyhow!("bad icon size"))
}
