use std::time::Instant;

/// A value on its way somewhere.
#[derive(Clone, Copy, Debug)]
pub struct Anim {
    from: f32,
    to: f32,
    start: Instant,
    ms: f32,
    ease: fn(f32) -> f32,
}

pub fn out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}
pub fn in_out_cubic(t: f32) -> f32 {
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (2.0 - 2.0 * t).powi(3) / 2.0 }
}

impl Anim {
    pub fn at(value: f32, ms: f32, ease: fn(f32) -> f32) -> Self {
        Self { from: value, to: value, start: Instant::now(), ms, ease }
    }
    pub fn value(&self, now: Instant) -> f32 {
        let t = now.saturating_duration_since(self.start).as_secs_f32() * 1000.0 / self.ms;
        if t >= 1.0 { self.to } else { self.from + (self.to - self.from) * (self.ease)(t) }
    }
    pub fn running(&self, now: Instant) -> bool {
        self.from != self.to
            && now.saturating_duration_since(self.start).as_secs_f32() * 1000.0 < self.ms
    }
    /// Heads for `to` from wherever it is now.
    pub fn go(&mut self, to: f32, now: Instant) {
        if to != self.to {
            *self = Self { from: self.value(now), to, start: now, ..*self };
        }
    }
    pub fn jump(&mut self, to: f32) {
        (self.from, self.to) = (to, to);
    }
}

pub const BOUNCE_MS: f32 = 910.0;

/// Height of an icon `ms` into a bounce, for a hop of 1: up, down, a small
/// rebound and a rest.
pub fn bounce(ms: f32) -> f32 {
    let up = |t: f32| 1.0 - (1.0 - t) * (1.0 - t);
    let down = |t: f32| 1.0 - t * t;
    match ms {
        p if p < 0.0 => 0.0,
        p if p < 270.0 => up(p / 270.0),
        p if p < 600.0 => down((p - 270.0) / 330.0),
        p if p < 710.0 => 0.19 * up((p - 600.0) / 110.0),
        p if p < 820.0 => 0.19 * down((p - 710.0) / 110.0),
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn turns_round_without_a_jump() {
        let mut a = Anim::at(0.0, 100.0, out_cubic);
        let t0 = Instant::now();
        a.go(1.0, t0);
        let half = t0 + Duration::from_millis(50);
        let before = a.value(half);
        a.go(0.0, half);
        assert!((a.value(half) - before).abs() < 1e-5);
        assert_eq!(a.value(half + Duration::from_millis(101)), 0.0);
    }

    #[test]
    fn bounces_land() {
        assert_eq!(bounce(0.0), 0.0);
        assert!((bounce(270.0) - 1.0).abs() < 1e-5);
        assert!(bounce(599.9) < 0.01 && bounce(819.9) < 0.01);
        assert_eq!(bounce(900.0), 0.0);
    }
}
