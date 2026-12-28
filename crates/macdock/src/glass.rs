//! The Liquid Glass material: rust-glass's presets and the conversion to the
//! records of its shader (`Paint::glass_inst` in rust-glass's paint.rs).

use gpui::{
    App, Bounds, Element, ElementId, GlassBackdrop, GlassPaint, GlobalElementId,
    InspectorElementId, LayoutId, Pixels, Style, Window, point, px, relative, size,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub refraction: f32,
    pub depth: f32,
    pub outer_refraction: f32,
    pub outer_depth: f32,
    pub dispersion: f32,
    pub blur: f32,
    pub haze: f32,
    pub haze_radius: f32,
    pub light_range: (f32, f32),
    pub dark_range: (f32, f32),
    pub range_slope: (f32, f32),
    pub saturation: f32,
    pub rim: f32,
    pub rim_width: f32,
    pub rim_base: f32,
    pub dark_edge: f32,
    pub edge_sides: f32,
    pub light_spill: f32,
    pub inner_glow: f32,
    pub inner_shadow: f32,
    pub shadow: f32,
    pub shadow_radius: f32,
    pub shadow_y: f32,
    pub shadow_tint: f32,
}

impl Material {
    /// rust-glass's `Material::REGULAR`: bars, buttons and menus.
    pub const REGULAR: Self = Self {
        refraction: 31.0,
        depth: 14.0,
        outer_refraction: 3.0,
        outer_depth: 4.0,
        dispersion: 0.0,
        blur: 0.6,
        haze: 0.7,
        haze_radius: 20.0,
        light_range: (0.49, 0.992),
        dark_range: (0.114, 0.585),
        range_slope: (0.34, 0.92),
        saturation: 1.12,
        rim: 0.42,
        rim_width: 0.8,
        rim_base: 0.34,
        dark_edge: 0.74,
        edge_sides: 1.0,
        light_spill: 0.0,
        inner_glow: 0.4,
        inner_shadow: 0.024,
        shadow: 0.013,
        shadow_radius: 5.8,
        shadow_y: 6.5,
        shadow_tint: 0.0,
    };

    /// rust-glass's `Material::CLEAR`: see-through, with a rainbow at the edge.
    pub const CLEAR: Self = Self {
        refraction: 24.0,
        depth: 18.0,
        outer_refraction: 4.0,
        outer_depth: 4.0,
        dispersion: 0.20,
        blur: 0.5,
        haze: 0.0,
        light_range: (0.10, 1.0),
        dark_range: (0.04, 0.92),
        range_slope: (0.0, 0.0),
        rim: 0.85,
        dark_edge: 0.22,
        edge_sides: 0.0,
        light_spill: 0.18,
        inner_glow: 0.12,
        inner_shadow: 0.07,
        shadow: 0.16,
        shadow_radius: 16.0,
        shadow_y: 6.0,
        shadow_tint: 0.35,
        ..Self::REGULAR
    };

    /// rust-glass's `Material::LENS`: a slider or switch while it is held.
    pub const LENS: Self = Self {
        refraction: 17.4,
        depth: 7.4,
        outer_refraction: 6.0,
        outer_depth: 1.6,
        dispersion: 0.0,
        blur: 0.0,
        haze: 0.0,
        light_range: (0.09, 1.0),
        dark_range: (0.083, 1.0),
        range_slope: (0.0, 0.0),
        saturation: 1.0,
        rim: 0.35,
        rim_width: 0.75,
        rim_base: 0.06,
        dark_edge: 0.8,
        edge_sides: 1.0,
        inner_glow: 0.14,
        inner_shadow: 0.0,
        shadow: 0.1,
        shadow_radius: 8.3,
        shadow_y: 7.7,
        ..Self::REGULAR
    };

    /// rust-glass's own material with the dock's sliders applied. The defaults
    /// of the sliders (10, 2, 3, 4) give exactly rust-glass's values.
    pub fn for_dock(s: &crate::settings::Settings) -> Self {
        let base = if s.liquid_style == 1 { Self::REGULAR } else { Self::CLEAR };
        let v = |x: i32, d: f32| x as f32 / d;
        let bevel = match v(s.liquid_edge_size, 2.0) {
            b if b <= 1.0 => 0.15 + 0.85 * b,
            b => 1.0 + (b - 1.0) * 0.06,
        };
        Self {
            refraction: base.refraction * v(s.liquid_refraction, 10.0),
            depth: base.depth * bevel,
            dispersion: (base.dispersion + Self::CLEAR.dispersion * (v(s.liquid_fringing, 3.0) - 1.0))
                .max(0.0),
            blur: base.blur * v(s.liquid_blur, 4.0).powf(2.4),
            rim: if s.liquid_edge_lighting { base.rim } else { 0.0 },
            light_spill: if s.liquid_edge_lighting { base.light_spill } else { 0.0 },
            ..base
        }
    }
}

/// Puts the sliders where they give rust-glass's own look.
pub fn preset(s: &mut crate::settings::Settings, style: i32) {
    (s.glass_material, s.blur_behind, s.liquid_style) = (1, true, style);
    (s.liquid_refraction, s.liquid_edge_size, s.liquid_fringing, s.liquid_blur) = (10, 2, 3, 4);
    s.liquid_edge_lighting = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn presets_are_rust_glass_own_materials() {
        let mut s = Settings { liquid_blur: 15, liquid_fringing: 0, ..Settings::default() };
        preset(&mut s, 0);
        assert_eq!(Material::for_dock(&s), Material::CLEAR);
        preset(&mut s, 1);
        assert_eq!(Material::for_dock(&s), Material::REGULAR);
    }

    #[test]
    fn every_slider_changes_the_material_all_the_way() {
        let at = |f: &dyn Fn(&mut Settings)| {
            let mut s = Settings::default();
            f(&mut s);
            Material::for_dock(&s)
        };
        for v in 1..20 {
            assert!(at(&|s| s.liquid_refraction = v + 1).refraction > at(&|s| s.liquid_refraction = v).refraction);
            assert!(at(&|s| s.liquid_edge_size = v + 1).depth > at(&|s| s.liquid_edge_size = v).depth);
            assert!(at(&|s| s.liquid_fringing = v + 1).dispersion > at(&|s| s.liquid_fringing = v).dispersion);
            assert!(at(&|s| s.liquid_blur = v + 1).blur > at(&|s| s.liquid_blur = v).blur);
        }
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `Corner::Radius` of rust-glass: a superellipse with continuous curvature
/// that touches the circle of radius `r` on the diagonal.
fn corner(r: f32, w: f32, h: f32) -> (f32, f32) {
    let half = w.min(h) * 0.5;
    let want = r * 1.35;
    let k = ((half - r).max(0.0) / (want - r).max(0.01)).clamp(0.0, 1.0);
    (lerp(r.min(half), want, k).max(0.01), lerp(2.0, 2.83, k))
}

/// How far the shadow shows outside the shape, in points.
fn shadow_reach(m: &Material) -> f32 {
    const UNSEEN: f32 = 0.5 / 1023.0;
    (0.38 * m.shadow_radius * (m.shadow / UNSEEN).max(1.0).ln()).max(0.0)
}

/// Builds the shader records for a rounded rectangle of glass. Returns what it
/// covers with its shadow, in points.
pub fn build(
    shape: Bounds<Pixels>,
    radius: f32,
    material: &Material,
    dark: bool,
    presence: f32,
    backdrop: Arc<GlassBackdrop>,
    scale: f32,
) -> (Bounds<Pixels>, GlassPaint) {
    let m = material;
    let (x, y) = (f32::from(shape.origin.x), f32::from(shape.origin.y));
    let (w, h) = (f32::from(shape.size.width), f32::from(shape.size.height));
    let d = if dark { 1.0 } else { 0.0 };
    let min_half = w.min(h) * 0.5;
    // The curved part cannot be wider than the element, and the bend scales
    // with it.
    let k = (min_half * 0.98 / m.depth.max(0.1)).min(1.0);
    let refraction = m.refraction * k.max(0.35) * presence;
    let lo = lerp(m.light_range.0, m.dark_range.0, d);
    let hi = lerp(m.light_range.1, m.dark_range.1, d);
    let asked = lerp(m.range_slope.0, m.range_slope.1, d);
    let slope = if asked > 0.0 && asked < hi - lo { asked } else { asked.max(hi - lo) };

    let far = shadow_reach(m);
    let line = if m.edge_sides < 1.0 { 6.5 } else { 3.0 };
    let (left, right) = (x - far.max(line), x + w + far.max(line));
    let top = (y - line).min(y - far + m.shadow_y);
    let bottom = (y + h + line).max(y + h + far + m.shadow_y);

    let s = scale;
    let element: [f32; 60] = [
        // bounds, clip
        left * s, top * s, right * s, bottom * s,
        left * s, top * s, right * s, bottom * s,
        // sideways, corner dispersion, darkness, tint follow
        0.0, 0.0, d, 1.0,
        // shape start and count (set by the renderer), mask, fuse
        0.0, 0.0, 0.0, 0.0,
        refraction * s, m.depth * k * s,
        m.outer_refraction * k * presence * s, m.outer_depth * k * s,
        m.dispersion, m.blur * s * presence.sqrt(), 1.0, presence,
        lo, hi, m.saturation, 0.0,
        (m.rim * lerp(1.0, 0.72, d)).min(1.0), m.rim_width * s.max(1.0),
        m.dark_edge.min(0.9), m.light_spill * presence,
        m.inner_glow * lerp(1.0, 0.6, d), m.inner_shadow, 0.0, m.rim_base,
        // pinch, its width, origin
        0.0, s, (x + w / 2.0) * s, (y + h / 2.0) * s,
        m.shadow * presence, m.shadow_radius * s, m.shadow_y * s, m.shadow_tint,
        // press light
        0.0, 0.0, 0.0, 73.0 * s,
        m.edge_sides, slope, 0.0, 0.0,
        // no half resolution interior
        0.0, 0.0, 0.0, 0.0,
        // the last word tells the renderer the scale
        m.haze * presence, m.haze_radius * s, 0.0, s,
    ];
    let (r, power) = corner(radius, w, h);
    let part: [f32; 20] = [
        (x + w / 2.0) * s, (y + h / 2.0) * s, w / 2.0 * s, h / 2.0 * s,
        r * s, r * s, power, 0.0,
        0.0, 0.0, 0.0, 0.0,
        // shares of the blend, the refraction and the shadow; brightness
        1.0, 1.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 0.0,
    ];
    let covered = Bounds::new(
        point(px(left), px(top)),
        size(px(right - left), px(bottom - top)),
    );
    let paint = GlassPaint {
        backdrop,
        element: element.map(f32::to_bits),
        shapes: vec![part.map(f32::to_bits)],
        // rust-glass's resting light: straight from above.
        light: [0.0, -1.0],
    };
    (covered, paint)
}

/// An element filled with glass.
pub struct Glass {
    pub radius: f32,
    pub material: Material,
    pub dark: bool,
    pub presence: f32,
    pub backdrop: Arc<GlassBackdrop>,
}

impl Glass {
    /// Glass as the back of its parent, which must be `relative`.
    pub fn behind(radius: f32, material: Material, dark: bool, backdrop: Arc<GlassBackdrop>) -> gpui::Div {
        use gpui::{ParentElement as _, Styled as _};
        let glass = Self { radius, material, dark, presence: 1.0, backdrop };
        gpui::div().absolute().inset_0().child(glass)
    }
}

impl Element for Glass {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        if self.presence <= 0.001 {
            return;
        }
        let (covered, mut paint) = build(
            bounds,
            self.radius,
            &self.material,
            self.dark,
            self.presence,
            self.backdrop.clone(),
            window.scale_factor(),
        );
        let (mask, scale) = (window.content_mask().bounds, window.scale_factor());
        let edges = [mask.left(), mask.top(), mask.right(), mask.bottom()];
        for (word, edge) in paint.element[4..8].iter_mut().zip(edges) {
            *word = (f32::from(edge) * scale).to_bits();
        }
        window.paint_glass(covered, Arc::new(paint));
    }
}
