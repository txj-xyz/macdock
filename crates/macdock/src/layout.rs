//! Where everything in the dock goes: resting positions, magnification, the
//! gap that opens for a drop, and hit testing. Pure, so it can be tested.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Task(usize),
    Stack(usize),
    Tray(usize),
    Trash,
    Separator,
    Gap,
}

#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub kind: Kind,
    /// Position and width as drawn now.
    pub x: f32,
    pub w: f32,
    /// Position and width without magnification.
    pub rest_x: f32,
    pub rest_w: f32,
}

impl Slot {
    pub fn center(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn rest_center(&self) -> f32 {
        self.rest_x + self.rest_w / 2.0
    }
}

/// Every size of the dock follows from the icon size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub icon: f32,
    pub max_icon: f32,
    pub gap: f32,
    pub pad_h: f32,
    pub pad_bottom: f32,
    pub bar_height: f32,
    pub bar_radius: f32,
    pub dot: f32,
    pub separator: f32,
    pub floating_gap: f32,
}

/// The surface is as tall as the largest dock needs, so that resizing the dock
/// never resizes the surface.
pub const MAX_ICON: f32 = 128.0;
pub const TRAY_RATIO: f32 = 0.8;
const LABEL_SPACE: f32 = 46.0;

impl Metrics {
    pub fn new(icon: f32, magnified: Option<f32>, roundness: f32, floating_gap: f32) -> Self {
        let pad_top = (icon * 0.13).round();
        let pad_bottom = (icon * 0.18).round();
        let bar_height = icon + pad_top + pad_bottom;
        Self {
            icon,
            max_icon: magnified.map_or(icon, |m| m.max(icon)),
            gap: (icon * 0.08).round().max(2.0),
            pad_h: (icon * 0.17).round(),
            pad_bottom,
            bar_height,
            bar_radius: (bar_height * 0.5 * roundness.clamp(0.0, 100.0) / 100.0).round(),
            dot: (icon * 0.085).round().max(3.0),
            separator: (icon * 0.30).round().max(11.0),
            floating_gap,
        }
    }

    pub fn window_height(&self) -> f32 {
        let big = self.icon.max(MAX_ICON);
        let tallest = self.max_icon.max(big);
        (self.floating_gap + (big * 0.18).round() + tallest.max(big * 1.62) + LABEL_SPACE).ceil()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Input {
    /// Rows of the task list to show, in order.
    pub tasks: Vec<usize>,
    pub stacks: usize,
    pub tray: usize,
    pub trash: bool,
    /// Where a drop would insert, counted in `tasks`.
    pub gap: Option<usize>,
    pub width: f32,
    pub pointer: f32,
    /// 0 is at rest, 1 is fully magnified.
    pub magnify: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub slots: Vec<Slot>,
    pub left: f32,
    pub right: f32,
    pub rest_left: f32,
    pub rest_right: f32,
    /// Centres of the tasks as they would be without a drop gap, so that the
    /// gap opening does not move the drop targets.
    task_centers: Vec<f32>,
}

impl Layout {
    pub fn compute(m: &Metrics, input: &Input) -> Self {
        let mut kinds = Vec::new();
        for (n, &row) in input.tasks.iter().enumerate() {
            if input.gap == Some(n) {
                kinds.push(Kind::Gap);
            }
            kinds.push(Kind::Task(row));
        }
        if input.gap.is_some_and(|g| g >= input.tasks.len()) {
            kinds.push(Kind::Gap);
        }
        if input.stacks > 0 || input.tray > 0 || input.trash {
            kinds.push(Kind::Separator);
            kinds.extend((0..input.stacks).map(Kind::Stack));
            kinds.extend((0..input.tray).map(Kind::Tray));
            if input.trash {
                kinds.push(Kind::Trash);
            }
        }
        if kinds.is_empty() {
            let (left, right) = (
                input.width / 2.0 - m.icon / 2.0 - m.pad_h,
                input.width / 2.0 + m.icon / 2.0 + m.pad_h,
            );
            return Self { left, right, rest_left: left, rest_right: right, ..Self::default() };
        }

        let width_of = |kind: Kind| match kind {
            Kind::Separator => m.separator,
            Kind::Tray(_) => (m.icon * TRAY_RATIO).round(),
            _ => m.icon,
        };
        let place = |kinds: &[Kind]| -> Vec<Slot> {
            let total = kinds.iter().map(|k| width_of(*k)).sum::<f32>()
                + m.gap * (kinds.len() - 1) as f32;
            let mut x = ((input.width - total) / 2.0).round();
            kinds
                .iter()
                .map(|&kind| {
                    let w = width_of(kind);
                    let slot = Slot { kind, x, w, rest_x: x, rest_w: w };
                    x += w + m.gap;
                    slot
                })
                .collect()
        };
        let mut slots = place(&kinds);
        let gapless: Vec<Kind> = kinds.iter().copied().filter(|k| *k != Kind::Gap).collect();
        let task_centers = if gapless.is_empty() {
            Vec::new()
        } else {
            place(&gapless)
                .iter()
                .filter(|s| matches!(s.kind, Kind::Task(_)))
                .map(Slot::rest_center)
                .collect()
        };

        if input.magnify > 0.001 && m.max_icon > m.icon {
            magnify(m, input, &mut slots);
        }
        let (first, last) = (slots[0], slots[slots.len() - 1]);
        Self {
            left: first.x - m.pad_h,
            right: last.x + last.w + m.pad_h,
            rest_left: first.rest_x - m.pad_h,
            rest_right: last.rest_x + last.rest_w + m.pad_h,
            task_centers,
            slots,
        }
    }

    pub fn hit(&self, m: &Metrics, x: f32) -> Option<Slot> {
        let half = m.gap / 2.0;
        self.slots.iter().copied().find(|s| x >= s.x - half && x < s.x + s.w + half)
    }

    #[cfg(test)]
    fn find(&self, kind: Kind) -> Option<Slot> {
        self.slots.iter().copied().find(|s| s.kind == kind)
    }

    /// The insertion point for a drop at `x`.
    pub fn insertion(&self, x: f32) -> usize {
        self.task_centers.iter().take_while(|c| **c < x).count()
    }
}

/// A cosine falloff around the pointer. The point under the pointer stays under
/// it, which makes the dock grow outwards to both sides, as on macOS.
fn magnify(m: &Metrics, input: &Input, slots: &mut [Slot]) {
    let grow = m.max_icon / m.icon - 1.0;
    let range = m.icon * 3.0;
    let x = input.pointer;
    for s in slots.iter_mut().filter(|s| s.kind != Kind::Separator) {
        let d = (x - s.rest_center()).abs() / range;
        let falloff = if d >= 1.0 { 0.0 } else { ((std::f32::consts::PI * d).cos() + 1.0) / 2.0 };
        s.w = s.rest_w * (1.0 + input.magnify * grow * falloff);
    }
    let last = slots.len() - 1;
    let half = m.gap / 2.0;
    let fixed = if x < slots[0].rest_x - half {
        0
    } else if x >= slots[last].rest_x + slots[last].rest_w + half {
        slots[last].x = slots[last].rest_x + slots[last].rest_w - slots[last].w;
        last
    } else {
        let k = slots
            .iter()
            .position(|s| x < s.rest_x + s.rest_w + half)
            .unwrap_or(last);
        let s = &mut slots[k];
        let t = (x - (s.rest_x - half)) / (s.rest_w + m.gap);
        s.x = x - t * (s.w + m.gap) + half;
        k
    };
    for i in fixed + 1..=last {
        slots[i].x = slots[i - 1].x + slots[i - 1].w + m.gap;
    }
    for i in (0..fixed).rev() {
        slots[i].x = slots[i + 1].x - m.gap - slots[i].w;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics() -> Metrics {
        Metrics::new(42.0, Some(64.0), 45.0, 0.0)
    }
    fn input(pointer: f32, magnify: f32) -> Input {
        Input {
            tasks: (0..8).collect(),
            stacks: 1,
            tray: 2,
            trash: true,
            width: 3440.0,
            pointer,
            magnify,
            gap: None,
        }
    }

    #[test]
    fn rests_centred_with_even_gaps() {
        let m = metrics();
        let l = Layout::compute(&m, &input(0.0, 0.0));
        assert!(((l.left + l.right) / 2.0 - 1720.0).abs() <= 1.0);
        for pair in l.slots.windows(2) {
            assert!((pair[1].x - pair[0].x - pair[0].w - m.gap).abs() < 0.01);
        }
        assert_eq!(l.slots.len(), 8 + 1 + 1 + 2 + 1);
    }

    #[test]
    fn the_icon_under_the_pointer_stays_under_it() {
        let m = metrics();
        let rest = Layout::compute(&m, &input(0.0, 0.0));
        let mut x = rest.left + m.pad_h;
        while x < rest.right - m.pad_h {
            let big = Layout::compute(&m, &input(x, 1.0));
            assert_eq!(rest.hit(&m, x).map(|s| s.kind), big.hit(&m, x).map(|s| s.kind), "at {x}");
            for pair in big.slots.windows(2) {
                assert!((pair[1].x - pair[0].x - pair[0].w - m.gap).abs() < 0.01);
            }
            x += 1.0;
        }
    }

    #[test]
    fn magnifies_to_the_chosen_size_at_the_pointer() {
        let m = metrics();
        let rest = Layout::compute(&m, &input(0.0, 0.0));
        let target = rest.find(Kind::Task(3)).unwrap();
        let big = Layout::compute(&m, &input(target.rest_center(), 1.0));
        assert!((big.find(Kind::Task(3)).unwrap().w - 64.0).abs() < 0.01);
        assert!((big.find(Kind::Separator).unwrap().w - m.separator).abs() < 0.01);
        assert!(big.left < rest.left && big.right > rest.right);
    }

    #[test]
    fn an_open_gap_does_not_move_the_drop_targets() {
        let m = metrics();
        let closed = Layout::compute(&m, &input(0.0, 0.0));
        for x in (1300..2100).step_by(7) {
            let at = closed.insertion(x as f32);
            let open = Layout::compute(&m, &Input { gap: Some(at), ..input(0.0, 0.0) });
            assert_eq!(open.insertion(x as f32), at);
            assert!(open.find(Kind::Gap).is_some());
        }
    }

    #[test]
    fn an_empty_dock_still_has_a_bar() {
        let l = Layout::compute(&metrics(), &Input { width: 1000.0, ..Input::default() });
        assert!(l.right > l.left && l.slots.is_empty());
    }
}
