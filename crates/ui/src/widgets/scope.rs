//! Pictures of signals: oscilloscope and spectrum.

use crate::geom::{Rect, Vec2, rect, vec2};
use crate::gfx::{Align, Paint, Painter};
use crate::theme::{self, Hue};

/// Where to start drawing so that a periodic signal stands still: the
/// steepest rising zero crossing in the first half.
pub fn trigger(samples: &[f32]) -> usize {
    let half = samples.len() / 2;
    let rising = |i: &usize| samples[*i] < 0.0 && samples[*i + 1] >= 0.0;
    let steep = |i: &usize| samples[*i + 1] - samples[*i];
    (0..half.saturating_sub(1))
        .filter(rising)
        .max_by(|a, b| steep(a).total_cmp(&steep(b)))
        .unwrap_or(0)
}

/// Samples as a luminous trace; ±1 fills the height. Brighter where the
/// beam is slow, like on a real tube.
pub fn scope(p: &mut Painter, r: Rect, samples: &[f32], hue: Hue) {
    if samples.len() < 2 || r.is_empty() {
        return;
    }
    let n = samples.len();
    // More than two points per pixel only make it muddy.
    let step = (n as f32 / (r.w * p.scale() * 1.5)).max(1.0);
    let count = (n as f32 / step) as usize;
    let mid = r.center().y;
    let points: Vec<Vec2> = (0..count.max(2))
        .map(|i| {
            let s = samples[((i as f32 * step) as usize).min(n - 1)];
            let s = if s.is_finite() {
                s.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            let x = r.x + r.w * i as f32 / (count.max(2) - 1) as f32;
            vec2(x, mid - s * r.h * 0.5)
        })
        .collect();
    let dx = r.w / count as f32;
    let colors: Vec<_> = points
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let b = points[(i + 1).min(points.len() - 1)];
            let speed = (a.distance(b) / dx).max(1.0);
            let light = (1.6 / speed.sqrt()).clamp(0.42, 1.0);
            hue.base.mix(hue.bright, light * light * 0.6).alpha(light)
        })
        .collect();
    p.with_glow(0.9, |p| p.polyline_colored(&points, &colors, 1.5));
}

/// Ground and zero line of a scope.
pub fn scope_grid(p: &mut Painter, r: Rect) {
    let hair = p.hair();
    p.hline(r.x, r.right(), r.center().y, hair, theme::EDGE);
    for i in 1..8 {
        let x = r.at(i as f32 / 8.0, 0.0).x;
        let len = if i == 4 { 5.0 } else { 3.0 };
        let y = r.center().y;
        p.vline(x, y - len, y + len, hair, theme::BONE_FAINT.alpha(0.7));
    }
}

/// Settings of [`spectrum`].
#[derive(Clone, Copy, Debug)]
pub struct SpectrumView {
    pub low_hz: f32,
    pub high_hz: f32,
    pub min_db: f32,
    pub max_db: f32,
    /// Tilt that makes typical music look level.
    pub db_per_octave: f32,
}

impl Default for SpectrumView {
    fn default() -> Self {
        Self {
            low_hz: 20.0,
            high_hz: 20_000.0,
            min_db: -84.0,
            max_db: 0.0,
            db_per_octave: 3.0,
        }
    }
}

impl SpectrumView {
    pub fn x(&self, r: Rect, hz: f32) -> f32 {
        r.x + r.w * (hz / self.low_hz).ln() / (self.high_hz / self.low_hz).ln()
    }
    pub fn hz(&self, r: Rect, x: f32) -> f32 {
        self.low_hz * (self.high_hz / self.low_hz).powf((x - r.x) / r.w)
    }
    pub fn y(&self, r: Rect, db: f32) -> f32 {
        r.y + r.h * (self.max_db - db) / (self.max_db - self.min_db)
    }

    /// Frequency and level lines. The numbers go on top of the curves: see
    /// [`numbers`](Self::numbers).
    pub fn grid(&self, p: &mut Painter, r: Rect) {
        let hair = p.hair();
        for hz in [
            30.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0,
        ] {
            let decade = [100.0, 1000.0, 10_000.0].contains(&hz);
            let x = self.x(r, hz);
            let c = theme::EDGE.alpha(if decade { 0.9 } else { 0.4 });
            p.vline(x, r.y, r.bottom(), hair, c);
        }
        let mut db = self.max_db - 12.0;
        while db > self.min_db + 1.0 {
            p.hline(r.x, r.right(), self.y(r, db), hair, theme::EDGE.alpha(0.5));
            db -= 12.0;
        }
    }

    /// Small numbers at the decades, readable over whatever is drawn there.
    pub fn numbers(&self, p: &mut Painter, r: Rect) {
        let st = theme::number().size(theme::T_TINY).color(theme::BONE_DIM);
        for (hz, s) in [(100.0, "100"), (1000.0, "1k"), (10_000.0, "10k")] {
            let x = self.x(r, hz) + 4.0;
            let w = p.text_width(s, &st);
            p.fill(rect(x - 2.0, r.bottom() - 15.0, w + 4.0, 13.0), 2.0, theme::FILM.alpha(0.72));
            p.text(x, r.bottom() - 5.0, s, &st);
        }
    }
}

/// Magnitudes in dB (evenly spaced bins from 0 Hz to `nyquist`) as a filled
/// curve over a logarithmic frequency axis.
pub fn spectrum(p: &mut Painter, r: Rect, db: &[f32], nyquist: f32, view: &SpectrumView, hue: Hue) {
    if db.len() < 2 || r.is_empty() {
        return;
    }
    let bin = |hz: f32| hz / nyquist * (db.len() - 1) as f32;
    let n = (r.w * 0.75) as usize + 2;
    let line: Vec<Vec2> = (0..n)
        .map(|i| {
            let x = r.x + r.w * i as f32 / (n - 1) as f32;
            let (h0, h1) = (view.hz(r, x), view.hz(r, x + r.w / n as f32));
            let (a, b) = (bin(h0), bin(h1));
            let level = if b - a > 1.0 {
                // Several bins per point: the loudest counts.
                let hi = (b as usize).min(db.len() - 1);
                db[(a as usize).min(hi)..=hi]
                    .iter()
                    .fold(f32::MIN, |m, v| m.max(*v))
            } else {
                smooth_at(db, a)
            };
            let tilt = view.db_per_octave * (h0 / 1000.0).log2();
            let y = view.y(r, (level + tilt).clamp(view.min_db, view.max_db));
            vec2(x, if y.is_finite() { y } else { r.bottom() })
        })
        .collect();
    let (near, far) = (hue.base.alpha(0.34), hue.base.alpha(0.03));
    p.with_clip(rect(r.x, r.y - 1.0, r.w, r.h + 1.0), 0.0, |p| {
        p.area(&line, r.bottom(), near, far);
        p.with_glow(0.6, |p| p.polyline(&line, (1.4, hue.base)));
    });
}

/// Catmull-Rom between bins: low frequencies have few.
fn smooth_at(v: &[f32], x: f32) -> f32 {
    let i = x.max(0.0) as usize;
    let t = x - i as f32;
    let at = |j: isize| v[(i as isize + j).clamp(0, v.len() as isize - 1) as usize];
    let (a, b, c, d) = (at(-1), at(0), at(1), at(2));
    b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
}

/// The playhead: a thin light, and behind it the glow it leaves on the film.
/// `trail` is its length in pixels: use `0.0` when stopped, about 40 when
/// playing.
pub fn playhead(p: &mut Painter, r: Rect, x: f32, trail: f32) {
    p.with_clip(rect(r.x, r.y - 6.0, r.w, r.h + 6.0), 0.0, |p| {
        p.with_snap(false, |p| {
            if trail > 0.0 {
                let light = theme::BONE;
                let paint = Paint::horizontal(light.alpha(0.0), light.alpha(0.13));
                p.with_additive(|p| p.fill(rect(x - trail, r.y, trail, r.h), 0.0, paint));
            }
            p.with_glow(0.7, |p| {
                p.fill(rect(x - 0.5, r.y, 1.0, r.h), 0.0, theme::BONE);
                p.polygon(
                    &[
                        vec2(x - 4.0, r.y - 5.0),
                        vec2(x + 4.0, r.y - 5.0),
                        vec2(x, r.y + 1.0),
                    ],
                    theme::BONE,
                );
            });
        });
    });
}

/// A caption in the corner of a display.
pub fn caption(p: &mut Painter, r: Rect, align: Align, text: &str) {
    let line = rect(r.x + 8.0, r.y + 6.0, r.w - 16.0, 12.0);
    p.text_in(line, align, text, &theme::engraved());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_finds_the_rising_edge() {
        let s: Vec<f32> = (0..400).map(|i| ((i as f32 - 37.0) * 0.1).sin()).collect();
        let i = trigger(&s);
        assert!(s[i] < 0.0 && s[i + 1] >= 0.0);
    }

    #[test]
    fn frequency_axis_inverts() {
        let (v, r) = (SpectrumView::default(), rect(10.0, 0.0, 300.0, 100.0));
        assert!((v.hz(r, v.x(r, 440.0)) - 440.0).abs() < 0.1);
    }
}
