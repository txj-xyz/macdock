//! KWin's Glass effect (kwin-effects-glass). It bends and blurs whatever is
//! behind the dock, windows and all, which only KWin can see. The dock's own
//! glass knows just the wallpaper and stands in where the effect is missing.
//! The effect has its own settings, so the dock's are passed on.

use crate::settings::Settings;
use std::process::Command;
use std::sync::Mutex;

const EFFECT: &str = "glass";
const GROUP: &str = "Effect-blurplus";

#[zbus::proxy(
    interface = "org.kde.kwin.Effects",
    default_service = "org.kde.KWin",
    default_path = "/Effects"
)]
trait Effects {
    #[zbus(name = "isEffectLoaded")]
    fn is_effect_loaded(&self, name: &str) -> zbus::Result<bool>;
    #[zbus(name = "reconfigureEffect")]
    fn reconfigure_effect(&self, name: &str) -> zbus::Result<()>;
}

pub type Values = [(&'static str, String); 5];

/// The effect's settings for the dock's, if it is to be liquid glass.
pub fn values(s: &Settings) -> Option<Values> {
    if s.glass_material != 1 || !s.blur_behind {
        return None;
    }
    // rust-glass Regular is hazier than Clear and has no rainbow of its own.
    let regular = s.liquid_style == 1;
    let fringing = if regular { (s.liquid_fringing - 3).max(0) } else { s.liquid_fringing };
    let blur = if regular { s.liquid_blur + 2 } else { s.liquid_blur }.clamp(1, 15);
    Some([
        ("RefractionStrength", s.liquid_refraction.to_string()),
        ("RefractionEdgeSize", s.liquid_edge_size.to_string()),
        ("RefractionRGBFringing", fringing.to_string()),
        ("BlurStrength", blur.to_string()),
        ("DockBlurStrength", blur.to_string()),
    ])
}

pub async fn running(bus: &zbus::Connection) -> bool {
    match EffectsProxy::new(bus).await {
        Ok(effects) => effects.is_effect_loaded(EFFECT).await.unwrap_or(false),
        Err(_) => false,
    }
}

/// Hands them to the effect.
pub async fn apply(bus: zbus::Connection, values: Values) -> zbus::Result<()> {
    write(&values);
    EffectsProxy::new(&bus).await?.reconfigure_effect(EFFECT).await
}

fn write(values: &Values) {
    // One change at a time, so that the last one wins.
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    for (key, value) in values {
        // KDE's own tool locks the file and leaves the rest of it alone.
        let done = Command::new("kwriteconfig6")
            .args(["--file", "kwinrc", "--group", GROUP, "--key", key, value])
            .status();
        if !done.as_ref().is_ok_and(|s| s.success()) {
            log::warn!("could not change KWin's glass: {done:?}");
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_and_preset_reaches_the_effect() {
        let mut s = Settings::default();
        crate::glass::preset(&mut s, 0);
        let clear = values(&s).unwrap();
        for change in [
            (|s| s.liquid_refraction += 1) as fn(&mut Settings),
            |s| s.liquid_edge_size += 1,
            |s| s.liquid_fringing += 1,
            |s| s.liquid_blur += 1,
            |s| crate::glass::preset(s, 1),
        ] {
            let mut changed = s.clone();
            change(&mut changed);
            assert_ne!(values(&changed).unwrap(), clear);
        }
        s.blur_behind = false;
        assert_eq!(values(&s), None);
    }
}
