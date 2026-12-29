//! Icon files: the user's own, then the dock's macOS-style theme, then the
//! system's theme.

use crate::settings::Settings;
use gpui::RenderImage;
use image::{Frame, RgbaImage, imageops};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long an icon that no theme has stays missing. An app being installed
/// may bring its icon a moment after its desktop file.
const MISSING_FOR: Duration = Duration::from_secs(5);

struct Theme {
    /// Folders that hold icons, with the size drawn for and whether they scale.
    folders: Vec<(PathBuf, u32, bool)>,
}

pub struct Icons {
    custom: HashMap<String, PathBuf>,
    themes: Vec<Theme>,
    /// Whether icons that fill their whole square are fitted to macOS's grid.
    tiles: bool,
    /// Where the themes have an icon, and when that was looked up. Themes have
    /// hundreds of folders, far too many to go through for every frame.
    found: RefCell<HashMap<String, (Option<PathBuf>, Instant)>>,
    images: RefCell<HashMap<(PathBuf, u32), Option<Arc<RenderImage>>>>,
    /// Icons that tray apps and windows sent as pixels, and the sizes of those
    /// fitted to the grid.
    pictures: RefCell<Vec<(RgbaImage, Option<(u32, u32)>, Arc<RenderImage>)>>,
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
        const KINDS: [&str; 8] = ["icns", "png", "svg", "svgz", "webp", "ico", "jpg", "jpeg"];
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
        Self {
            custom,
            themes,
            tiles: settings.mac_icons,
            found: RefCell::default(),
            images: RefCell::default(),
            pictures: RefCell::default(),
        }
    }

    fn themed(&self, name: &str) -> Option<PathBuf> {
        if let Some((path, at)) = self.found.borrow().get(name)
            && (path.is_some() || at.elapsed() < MISSING_FOR)
        {
            return path.clone();
        }
        let path = self.look_up(name);
        self.found.borrow_mut().insert(name.to_string(), (path.clone(), Instant::now()));
        path
    }

    fn look_up(&self, name: &str) -> Option<PathBuf> {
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
        // org.kde.konsole is konsole, but BeamNG.drive is not a drive.
        let tail = match app_key.rsplit_once('.') {
            Some((start, tail)) if start.contains('.') => tail,
            _ => "",
        };
        for name in [app_key, tail, icon, app_name] {
            if let Some(path) = self.custom.get(&name.to_lowercase()).filter(|_| !name.is_empty()) {
                return Some(path.clone());
            }
        }
        let file = if icon.starts_with('/') { Some(icon.into()) } else { crate::apps::path_from_url(icon) };
        if let Some(file) = file {
            return Some(file).filter(|p| p.is_file());
        }
        if icon.is_empty() {
            return None;
        }
        // Some apps write their icon's name as a file's.
        let bare = || [".png", ".svg", ".xpm", ".ico"].iter().find_map(|kind| icon.strip_suffix(kind));
        self.themed(icon).or_else(|| self.themed(bare()?))
    }

    /// The icon of an app, or the picture its window brought along.
    pub fn app(
        &self,
        icon: &str,
        app_key: &str,
        app_name: &str,
        picture: Option<&RgbaImage>,
        size: u32,
    ) -> Option<Arc<RenderImage>> {
        match picture {
            Some(picture) if self.path(icon, app_key, app_name).is_none() => {
                let margin = if self.tiles { tight_margin(picture) } else { None };
                let fitted = margin.map(|m| (size, fitted_size(size, picture.width(), m)));
                Some(self.pixels(picture, fitted))
            }
            _ => self.get(icon, app_key, app_name, size),
        }
    }

    pub fn get(&self, icon: &str, app_key: &str, app_name: &str, size: u32) -> Option<Arc<RenderImage>> {
        let path = self
            .path(icon, app_key, app_name)
            .or_else(|| self.themed("application-x-executable"))?;
        self.images
            .borrow_mut()
            .entry((path.clone(), size))
            .or_insert_with(|| match rasterize(&path, size) {
                Ok(picture) => {
                    let margin = if self.tiles { tight_margin(&picture) } else { None };
                    let fitted = margin.and_then(|m| rasterize(&path, fitted_size(size, size, m)).ok());
                    Some(to_image(fitted.map_or(picture, |p| tile(&p, size))))
                }
                Err(error) => {
                    log::warn!("could not read the icon {}: {error}", path.display());
                    None
                }
            })
            .clone()
    }

    pub fn tray(&self, picture: &crate::tray::Picture, size: u32) -> Option<Arc<RenderImage>> {
        let named = || (!picture.name.is_empty()).then(|| self.themed(&picture.name)).flatten();
        // As the icon theme standard has it, a-b-c may be shown as a-b or a.
        let similar = || {
            let mut name = picture.name.as_str();
            while let Some((shorter, _)) = name.rsplit_once('-') {
                name = shorter;
                if let Some(path) = self.themed(name) {
                    return Some(path);
                }
            }
            None
        };
        let similar = || if picture.pixels.is_none() { similar() } else { None };
        if let Some(path) = picture.file.clone().or_else(named).or_else(similar) {
            return self
                .images
                .borrow_mut()
                .entry((path.clone(), size))
                .or_insert_with(|| rasterize(&path, size).ok().map(to_image))
                .clone();
        }
        picture.pixels.as_ref().map(|pixels| self.pixels(pixels, None))
    }

    fn pixels(&self, pixels: &RgbaImage, fitted: Option<(u32, u32)>) -> Arc<RenderImage> {
        let mut known = self.pictures.borrow_mut();
        if let Some((_, _, image)) = known.iter().find(|(p, f, _)| *f == fitted && p == pixels) {
            return image.clone();
        }
        // Animated tray icons would pile up.
        if known.len() > 64 {
            known.clear();
        }
        let image = to_image(fitted.map_or_else(
            || pixels.clone(),
            |(size, drawn)| {
                tile(&imageops::resize(pixels, drawn, drawn, imageops::FilterType::Lanczos3), size)
            },
        ));
        known.push((pixels.clone(), fitted, image.clone()));
        image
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

/// How large the rounded tile of a macOS-style icon is within its square.
fn tile_size(size: u32) -> u32 {
    let margin = (size as f32 * 0.0625).round() as u32;
    size.saturating_sub(2 * margin).max(1)
}

/// How far a square tile is from the sides of its picture, where that is less
/// than on macOS-style icons. A disc has no straight sides, so it is no tile.
fn tight_margin(picture: &RgbaImage) -> Option<u32> {
    let (w, h) = picture.dimensions();
    if w != h || w < 8 {
        return None;
    }
    let solid = |x: u32, y: u32| picture.get_pixel(x, y).0[3] > 200;
    let margin = (w - tile_size(w)) / 2;
    (0..margin).find(|&near| {
        let far = w - 1 - near;
        (w * 6 / 25..w * 19 / 25).all(|i| solid(i, near) && solid(i, far) && solid(near, i) && solid(far, i))
    })
}

/// How large to draw a picture for its tile to have the size of the others.
fn fitted_size(size: u32, width: u32, margin: u32) -> u32 {
    let shown = width.saturating_sub(2 * margin).max(1) as f32 / width as f32;
    (tile_size(size) as f32 / shown).round() as u32
}

/// Cuts the tile out of the middle of a picture, rounds its corners and puts
/// it into the middle of a square.
fn tile(picture: &RgbaImage, size: u32) -> RgbaImage {
    let side = tile_size(size).min(picture.width());
    let cut = (picture.width() - side) / 2;
    let mut inner = imageops::crop_imm(picture, cut, cut, side, side).to_image();
    let radius = side as f32 * 0.225;
    for (x, y, pixel) in inner.enumerate_pixels_mut() {
        // How far into the corner's square the middle of the pixel is.
        let into = |v: u32| {
            let v = v as f32 + 0.5;
            (radius - v.min(side as f32 - v)).max(0.0)
        };
        let outside = into(x).hypot(into(y)) - radius;
        pixel.0[3] = (pixel.0[3] as f32 * (0.5 - outside).clamp(0.0, 1.0)).round() as u8;
    }
    let mut out = RgbaImage::new(size, size);
    let margin = ((size - side) / 2) as i64;
    imageops::replace(&mut out, &inner, margin, margin);
    out
}

/// The largest picture of an icon the way Qt writes one to a stream: each size
/// is a PNG among other fields.
pub fn from_qt(data: &[u8]) -> Option<RgbaImage> {
    const START: &[u8] = b"\x89PNG\r\n\x1a\n";
    let mut best: Option<(u32, &[u8])> = None;
    let mut at = 0;
    while let Some(found) = data[at..].windows(START.len()).position(|w| w == START) {
        let png = &data[at + found..];
        at += found + START.len();
        // The header comes first: length, "IHDR", width.
        let Some(width) = png.get(16..20) else { break };
        let width = u32::from_be_bytes(width.try_into().unwrap());
        if best.is_none_or(|(w, _)| width > w) {
            best = Some((width, png));
        }
    }
    let picture = image::load_from_memory_with_format(best?.1, image::ImageFormat::Png);
    picture.ok().map(|p| p.to_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_through_the_themes_once_for_an_icon() {
        let icons = icons(&[]);
        let path = PathBuf::from("/themes/a.svg");
        icons.found.borrow_mut().insert("a".into(), (Some(path.clone()), Instant::now()));
        assert_eq!(icons.path("a", "", ""), Some(path));
        // A missing one is looked for again after a while.
        assert_eq!(icons.path("no-such-icon", "", ""), None);
        let first = icons.found.borrow()["no-such-icon"].1;
        icons.path("no-such-icon", "", "");
        assert_eq!(icons.found.borrow()["no-such-icon"].1, first);
        let old = first.checked_sub(MISSING_FOR).unwrap();
        icons.found.borrow_mut().insert("no-such-icon".into(), (None, old));
        icons.path("no-such-icon", "", "");
        assert!(icons.found.borrow()["no-such-icon"].1 >= first);
    }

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

    #[test]
    fn finds_the_largest_picture_in_a_qt_icon() {
        let mut data = b"\0\0\0\x22QPixmapIconEngine".to_vec();
        for size in [16, 48, 32] {
            let mut png = std::io::Cursor::new(Vec::new());
            RgbaImage::new(size, size).write_to(&mut png, image::ImageFormat::Png).unwrap();
            data.extend(png.into_inner());
            data.extend(b"\0\0\0\x01");
        }
        assert_eq!(from_qt(&data).map(|p| p.width()), Some(48));
        assert_eq!(from_qt(b"QIconLoaderEngine folder"), None);
    }

    #[test]
    fn fits_only_full_squares_to_the_grid() {
        let full = RgbaImage::from_pixel(64, 64, image::Rgba([9, 9, 9, 255]));
        assert_eq!(tight_margin(&full), Some(0));
        let small = imageops::resize(&full, tile_size(64), tile_size(64), imageops::FilterType::Nearest);
        let fitted = tile(&small, 64);
        assert_eq!(fitted.dimensions(), (64, 64));
        assert_eq!(fitted.get_pixel(32, 5).0[3], 255);
        assert_eq!(fitted.get_pixel(32, 3).0[3], 0);
        assert_eq!(fitted.get_pixel(5, 5).0[3], 0);
        assert_eq!(tight_margin(&fitted), None);
        // A thin margin is made as wide as the others.
        let mut thin = RgbaImage::new(64, 64);
        imageops::replace(&mut thin, &imageops::crop_imm(&full, 0, 0, 60, 60).to_image(), 2, 2);
        assert_eq!(tight_margin(&thin), Some(2));
        assert_eq!(fitted_size(64, 64, 2), 60);
        for size in [32, 64, 128, 512] {
            let middle = size as f32 / 2.0;
            let disc = RgbaImage::from_fn(size, size, |x, y| {
                let far = (x as f32 + 0.5 - middle).hypot(y as f32 + 0.5 - middle) > middle;
                image::Rgba([9, 9, 9, if far { 0 } else { 255 }])
            });
            assert_eq!(tight_margin(&disc), None, "{size}");
        }
    }

    fn icons(custom: &[&str]) -> Icons {
        Icons {
            custom: custom.iter().map(|n| (n.to_string(), PathBuf::from(n))).collect(),
            themes: Vec::new(),
            tiles: true,
            found: RefCell::default(),
            images: RefCell::default(),
            pictures: RefCell::default(),
        }
    }

    #[test]
    fn matches_own_icons_by_the_end_of_a_reverse_domain_only() {
        let icons = icons(&["konsole", "drive"]);
        assert_eq!(icons.path("", "org.kde.konsole", ""), Some("konsole".into()));
        assert_eq!(icons.path("", "beamng.drive", "BeamNG.drive"), None);
    }

    #[test]
    fn a_window_brings_its_picture_only_where_no_file_is_known() {
        let icons = icons(&["known"]);
        let picture = RgbaImage::new(7, 7);
        let shown = icons.app("", "unknown", "", Some(&picture), 64).unwrap();
        assert_eq!(shown.size(0).width.0, 7);
        // The file is not really there, which must not matter here.
        assert!(icons.app("", "known", "", Some(&picture), 64).is_none());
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
