//! The picture behind the dock. A Wayland client cannot read what is below its
//! surface, so the glass refracts an aligned copy of Plasma's wallpaper.

use gpui::GlassBackdrop;
use image::{Rgba, RgbaImage, imageops};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Debug, PartialEq)]
pub struct Wallpaper {
    pub path: PathBuf,
    /// Qt's `Image.FillMode`, as Plasma stores it.
    pub fill_mode: i32,
    pub color: [u8; 4],
}

/// The part of the screen the dock's surface covers, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strip {
    pub screen: (u32, u32),
    pub top: u32,
    pub height: u32,
}

/// Where a picture of size `image` goes on a screen of size `screen`.
fn placement(image: (f64, f64), screen: (f64, f64), fill_mode: i32) -> (f64, f64, f64, f64) {
    let (sw, sh) = screen;
    let (iw, ih) = image;
    let (w, h) = match fill_mode {
        0 => (sw, sh),
        1 => {
            let k = (sw / iw).min(sh / ih);
            (iw * k, ih * k)
        }
        3..=6 => (iw, ih),
        _ => {
            let k = (sw / iw).max(sh / ih);
            (iw * k, ih * k)
        }
    };
    ((sw - w) / 2.0, (sh - h) / 2.0, w, h)
}

/// The wallpaper as the screen shows it. Slow: not for the main thread.
pub fn screen(wallpaper: &Wallpaper, size: (u32, u32)) -> anyhow::Result<RgbaImage> {
    let picture = image::ImageReader::open(&wallpaper.path)?.with_guessed_format()?.decode()?;
    let strip = Strip { screen: size, top: 0, height: size.1 };
    Ok(render(&picture.to_rgba8(), wallpaper, strip))
}

/// What is behind a part of the screen.
pub fn crop(screen: &RgbaImage, x: i32, y: i32, width: u32, height: u32) -> Arc<GlassBackdrop> {
    let (width, height) = (width.max(1), height.max(1));
    let (sw, sh) = (screen.width() as i32, screen.height() as i32);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    let raw = screen.as_raw();
    for row in y..y + height as i32 {
        let start = row.clamp(0, sh - 1) as usize * sw as usize * 4;
        if x >= 0 && x + width as i32 <= sw {
            let from = start + x as usize * 4;
            rgba.extend_from_slice(&raw[from..from + width as usize * 4]);
        } else {
            for column in x..x + width as i32 {
                let from = start + column.clamp(0, sw - 1) as usize * 4;
                rgba.extend_from_slice(&raw[from..from + 4]);
            }
        }
    }
    backdrop(width, height, rgba)
}

/// The wallpaper filling a window of its own shape.
pub fn fill(screen: &RgbaImage, width: u32, height: u32) -> Arc<GlassBackdrop> {
    let (sw, sh) = (screen.width() as f32, screen.height() as f32);
    let k = (sw / width.max(1) as f32).min(sh / height.max(1) as f32);
    let (w, h) = ((width as f32 * k) as u32, (height as f32 * k) as u32);
    let part = imageops::crop_imm(screen, (sw as u32 - w) / 2, (sh as u32 - h) / 2, w.max(1), h.max(1));
    let out = imageops::thumbnail(&part.to_image(), width.max(1), height.max(1));
    backdrop(out.width(), out.height(), out.into_raw())
}

fn backdrop(width: u32, height: u32, rgba: Vec<u8>) -> Arc<GlassBackdrop> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    Arc::new(GlassBackdrop { id: NEXT.fetch_add(1, Ordering::Relaxed), width, height, rgba })
}

fn render(picture: &RgbaImage, wallpaper: &Wallpaper, strip: Strip) -> RgbaImage {
    let (width, height) = (strip.screen.0, strip.height);
    let (iw, ih) = (picture.width() as f64, picture.height() as f64);
    let screen = (strip.screen.0 as f64, strip.screen.1 as f64);
    let (x, y, w, h) = placement((iw, ih), screen, wallpaper.fill_mode);
    let mut out = RgbaImage::from_pixel(width, height, Rgba(wallpaper.color));

    // Only the strip is scaled, from the part of the picture below it.
    let (top, bottom) = (strip.top as f64, (strip.top + height) as f64);
    let (left, right) = (x.max(0.0), (x + w).min(screen.0));
    let (from, to) = (top.max(y), bottom.min(y + h));
    if right > left && to > from {
        let (kx, ky) = (iw / w, ih / h);
        let crop_x = ((left - x) * kx).floor().clamp(0.0, iw - 1.0) as u32;
        let crop_y = ((from - y) * ky).floor().clamp(0.0, ih - 1.0) as u32;
        let crop_w = (((right - left) * kx).round() as u32).clamp(1, picture.width() - crop_x);
        let crop_h = (((to - from) * ky).round() as u32).clamp(1, picture.height() - crop_y);
        let part = imageops::crop_imm(picture, crop_x, crop_y, crop_w, crop_h).to_image();
        let target = (((right - left).round() as u32).max(1), ((to - from).round() as u32).max(1));
        let part = if target == (crop_w, crop_h) {
            part
        } else {
            imageops::resize(&part, target.0, target.1, imageops::FilterType::Triangle)
        };
        imageops::overlay(&mut out, &part, left.round() as i64, (from - top).round() as i64);
    }
    for pixel in out.pixels_mut() {
        pixel[3] = 255;
    }
    out
}

/// The picture of a wallpaper package that suits the screen best, as Plasma
/// picks it: the closest shape, then the closest size.
fn from_package(dir: &Path, screen: (u32, u32), dark: bool) -> Option<PathBuf> {
    let folders: &[&str] =
        if dark { &["contents/images_dark", "contents/images"] } else { &["contents/images"] };
    let score = |path: &Path| -> Option<f64> {
        let (w, h) = path.file_stem()?.to_str()?.split_once('x')?;
        let (w, h): (f64, f64) = (w.parse().ok()?, h.parse().ok()?);
        let (sw, sh) = (screen.0 as f64, screen.1 as f64);
        let small = if w < sw { 2.0 } else { 1.0 };
        Some((w / h - sw / sh).abs() * 25_000.0 + (w - sw).abs() * small)
    };
    folders.iter().find_map(|folder| {
        std::fs::read_dir(dir.join(folder))
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .filter_map(|path| Some((score(&path)?, path)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, path)| path)
    })
}

#[zbus::proxy(
    interface = "org.kde.PlasmaShell",
    default_service = "org.kde.plasmashell",
    default_path = "/PlasmaShell"
)]
pub trait PlasmaShell {
    #[zbus(name = "wallpaper")]
    fn wallpaper(
        &self,
        screen: u32,
    ) -> zbus::Result<std::collections::HashMap<String, zbus::zvariant::OwnedValue>>;

    #[zbus(signal, name = "wallpaperChanged")]
    fn wallpaper_changed(&self, screen: u32) -> zbus::Result<()>;
}

/// Asks Plasma for the wallpaper of a screen. `None` for slideshows and
/// plugins, whose current picture is not known.
pub async fn query(
    shell: &PlasmaShellProxy<'_>,
    screen: u32,
    pixels: (u32, u32),
    dark: bool,
) -> zbus::Result<Option<Wallpaper>> {
    let config = shell.wallpaper(screen).await?;
    let text = |key: &str| -> Option<String> {
        config.get(key).and_then(|v| <&str>::try_from(v).ok()).map(str::to_string)
    };
    if text("wallpaperPlugin").as_deref() != Some("org.kde.image") {
        return Ok(None);
    }
    let Some(image) = text("Image") else { return Ok(None) };
    let path = crate::apps::path_from_url(&image).unwrap_or_else(|| PathBuf::from(&image));
    let path = if path.is_dir() { from_package(&path, pixels, dark) } else { Some(path) };
    let fill_mode = config.get("FillMode").and_then(|v| i32::try_from(v).ok()).unwrap_or(2);
    Ok(path.filter(|p| p.is_file()).map(|path| Wallpaper { path, fill_mode, color: [0, 0, 0, 255] }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_repeat_the_edge_outside_the_screen() {
        let screen = RgbaImage::from_fn(4, 3, |x, y| Rgba([x as u8, y as u8, 0, 255]));
        let out = crop(&screen, 3, 2, 2, 2);
        assert_eq!((out.width, out.height), (2, 2));
        assert!(out.rgba.chunks(4).all(|p| p == [3, 2, 0, 255]));
        assert_eq!(crop(&screen, 1, 1, 2, 1).rgba, [1, 1, 0, 255, 2, 1, 0, 255]);
    }

    #[test]
    fn crops_to_the_strip_at_the_bottom() {
        // Each row holds its own number, so the strip shows which rows it got.
        let picture = RgbaImage::from_fn(200, 100, |_, y| Rgba([y as u8, 0, 0, 255]));
        let wallpaper = Wallpaper { path: PathBuf::new(), fill_mode: 2, color: [9, 9, 9, 255] };
        let strip = Strip { screen: (200, 100), top: 80, height: 20 };
        let out = render(&picture, &wallpaper, strip);
        assert_eq!(out.dimensions(), (200, 20));
        assert_eq!(out.as_raw()[0], 80);
        assert_eq!(out.as_raw()[(19 * 200 * 4) as usize], 99);
    }

    #[test]
    fn a_fitted_picture_leaves_the_color_around_it() {
        let picture = RgbaImage::from_pixel(100, 100, Rgba([200, 0, 0, 255]));
        let wallpaper = Wallpaper { path: PathBuf::new(), fill_mode: 1, color: [9, 9, 9, 255] };
        let strip = Strip { screen: (200, 100), top: 90, height: 10 };
        let out = render(&picture, &wallpaper, strip);
        assert_eq!(out.as_raw()[0], 9);
        assert_eq!(out.as_raw()[100 * 4], 200);
    }

    #[test]
    fn a_cropped_picture_fills_the_screen() {
        let (x, y, w, h) = placement((1000.0, 1000.0), (3440.0, 1440.0), 2);
        assert!(x <= 0.0 && y <= 0.0 && w >= 3440.0 && h >= 1440.0);
    }
}
