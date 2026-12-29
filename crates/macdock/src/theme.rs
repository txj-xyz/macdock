//! Colours, after macOS 26.

use crate::settings::Settings;
use gpui::{Hsla, Rgba, rgba};

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub dark: bool,
    /// Flat, opaque panels without any glass.
    pub solid: bool,
    pub bar: Hsla,
    pub bar_border: Hsla,
    pub panel: Hsla,
    pub panel_border: Hsla,
    pub label: Hsla,
    pub text: Hsla,
    pub text_dim: Hsla,
    pub separator: Hsla,
    pub indicator: Hsla,
    pub accent: Hsla,
    pub badge: Hsla,
}

fn mono(v: f32, a: f32) -> Hsla {
    Rgba { r: v, g: v, b: v, a }.into()
}

impl Theme {
    pub fn new(settings: &Settings, system_dark: bool) -> Self {
        let solid = settings.glass_material >= 2;
        let dark = match (settings.glass_material, settings.theme) {
            (2, _) => true,
            (3, _) => false,
            (_, 1) => false,
            (_, 2) => true,
            _ => system_dark,
        };
        let frosted = !solid && settings.blur_behind;
        // rust-glass Clear is barely tinted.
        let clear = settings.glass_material == 1 && settings.liquid_style == 0;
        let pick = |d: Hsla, l: Hsla| if dark { d } else { l };
        Self {
            dark,
            solid,
            bar: match (solid, frosted) {
                (true, _) => pick(rgba(0x1e1e21ff).into(), rgba(0xf2f2f4ff).into()),
                (_, true) if clear => pick(mono(0.11, 0.18), mono(1.0, 0.14)),
                (_, true) => pick(mono(0.11, 0.38), mono(1.0, 0.30)),
                _ => pick(mono(0.12, 0.95), mono(0.95, 0.95)),
            },
            bar_border: pick(mono(1.0, 0.18), mono(1.0, 0.55)),
            panel: match (solid, frosted) {
                (true, _) => pick(rgba(0x242427ff).into(), rgba(0xf8f8faff).into()),
                (_, true) => pick(mono(0.10, 0.62), mono(0.98, 0.62)),
                _ => pick(mono(0.12, 0.97), mono(0.97, 0.97)),
            },
            panel_border: pick(mono(1.0, 0.18), mono(0.0, 0.12)),
            label: pick(mono(0.10, 0.86), mono(0.97, 0.86)),
            text: pick(rgba(0xf5f5f7ff).into(), rgba(0x1d1d1fff).into()),
            text_dim: pick(mono(1.0, 0.32), mono(0.0, 0.30)),
            separator: pick(mono(1.0, 0.18), mono(0.0, 0.14)),
            indicator: pick(mono(1.0, 0.78), mono(0.0, 0.62)),
            accent: rgba(0x0a84ffff).into(),
            badge: rgba(0xff3b30ff).into(),
        }
    }
}

/// The interface font. gpui's own fallback finds one too, but loses the weight.
pub fn font() -> gpui::SharedString {
    FONT.get().cloned().unwrap_or(".SystemUIFont".into())
}

pub fn find_font(cx: &gpui::App) {
    let installed = cx.text_system().all_font_names();
    let wanted = ["SF Pro Text", "Inter", "Inter Variable", "Adwaita Sans", "Noto Sans"];
    if let Some(name) = wanted.into_iter().find(|w| installed.iter().any(|i| i == w)) {
        FONT.set(name.into()).ok();
    }
}

static FONT: std::sync::OnceLock<gpui::SharedString> = std::sync::OnceLock::new();
