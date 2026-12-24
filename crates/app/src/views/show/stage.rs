//! The floor of the stage, seen in perspective. Every lane of the song is a
//! ring on it, in its colour. What will sound comes from behind along both
//! sides, lights up when it is at the side, and goes out on its way to the
//! front. Over that place stands the lane's beam: its level, left and right.

use std::f32::consts::{FRAC_PI_2, TAU};

use innards_ui::theme::{self, Hue};
use innards_ui::{Align, Color, Paint, Painter, Rect, Vec2, rect, smoothstep, vec2};

use super::score::{Lane, Score};
use crate::parts::peaks::Peaks;

/// How the eye sees the floor: x to the right, y up, z away, the edge of the
/// floor at 1.
#[derive(Clone, Copy)]
pub struct Eye {
    middle: f32,
    horizon: f32,
    zoom: f32,
    height: f32,
}

/// From the eye to the middle of the floor.
const AWAY: f32 = 2.6;
/// The free place in the middle, at least.
const HOLE: f32 = 0.36;
/// The widest a lane gets.
const WIDE: f32 = 0.085;

impl Eye {
    /// The floor reaches down to `front`, over `tall` of the screen.
    pub fn new(r: Rect, front: f32, tall: f32) -> Self {
        let zoom = (r.w * 1.1).min(r.h * 2.1);
        let height = (tall / (zoom * (1.0 / (AWAY - 1.0) - 1.0 / (AWAY + 1.0)))).clamp(0.35, 1.5);
        Self { middle: r.center().x, horizon: front - zoom * height / (AWAY - 1.0), zoom, height }
    }

    pub fn see(&self, x: f32, y: f32, z: f32) -> Vec2 {
        let k = self.scale(z);
        vec2(self.middle + x * k, self.horizon + (self.height - y) * k)
    }

    /// Pixels per unit at that depth.
    pub fn scale(&self, z: f32) -> f32 {
        self.zoom / (AWAY + z)
    }

    /// On a ring: `angle` 0 is the side, a quarter turn is the back.
    fn on(&self, radius: f32, angle: f32, side: f32) -> Vec2 {
        let (s, c) = angle.sin_cos();
        self.see(side * radius * c, 0.0, radius * s)
    }
}

pub struct Floor<'a> {
    pub eye: Eye,
    pub score: &'a Score,
    pub now: f32,
    /// Seconds from the back to the side.
    pub ahead: f32,
    /// How high a full beam is, in pixels.
    pub tall: f32,
    /// Small screens get by with less.
    pub simple: bool,
}

/// What is known about a lane at this moment.
pub struct Live<'a> {
    pub level: [f32; 2],
    /// The latest moments of its sound, about ±1.
    pub wave: &'a [f32],
}

impl Floor<'_> {
    /// Inner radius and width of a lane.
    fn lane(&self, i: usize) -> (f32, f32) {
        let n = self.score.lanes.len().max(1) as f32;
        let w = ((1.0 - HOLE) / n).min(WIDE);
        (1.0 - w * (n - i as f32), w)
    }

    fn angle(&self, at: f32) -> f32 {
        (at - self.now) / self.ahead * FRAC_PI_2
    }

    /// What is far or long gone is faint.
    fn light(angle: f32) -> f32 {
        if angle > 0.0 { 1.0 - smoothstep(0.55, 1.0, angle / FRAC_PI_2) } else { 1.0 - smoothstep(0.0, 0.62, -angle / FRAC_PI_2) }
    }

    /// All that sounds, low to high, as a curtain behind the stage.
    pub fn curtain(&self, p: &mut Painter, bands: &[f32], hue: Hue) {
        let n = bands.len() as f32;
        for (i, b) in bands.iter().enumerate().filter(|b| *b.1 > 0.01) {
            // From the middle to the sides.
            let at = |i: f32| self.eye.on(1.06, FRAC_PI_2 * (1.0 - 0.80 * (i / n)), 1.0);
            let (a, c) = (at(i as f32), at(i as f32 + 1.0));
            let (w, high) = ((c.x - a.x) * 0.62, self.tall * 0.62 * b * b);
            let light = 0.05 + 0.20 * b;
            for x in [a.x, 2.0 * self.eye.middle - a.x - w] {
                p.fill(rect(x, a.y - high, w, high), 0.0, Paint::vertical(hue.base.alpha(0.0), hue.base.alpha(light)));
                p.fill(rect(x, a.y - high, w, 1.0), 0.0, hue.base.alpha(light * 1.5));
            }
        }
    }

    /// Who has just begun to play, over the right beam.
    pub fn names(&self, p: &mut Painter, right: f32) {
        let foot = self.eye.see(0.0, 0.0, 0.0).y;
        let mut taken: Vec<Rect> = Vec::new();
        for (i, lane) in self.score.lanes.iter().enumerate().rev() {
            // Heads have their names with them.
            if lane.mouth.is_some() {
                continue;
            }
            let Some(since) = lane.busy.iter().map(|b| self.now - b.0).find(|s| (-0.2..4.0).contains(s)) else { continue };
            let seen = smoothstep(-0.2, 0.2, since) * (1.0 - smoothstep(3.0, 4.0, since));
            let (r, w) = self.lane(i);
            let x = self.eye.see(r + w * 0.5, 0.0, 0.0).x;
            let st = theme::engraved().color(lane.hue.base.alpha(seen));
            let wide = p.text_width(&lane.name, &st);
            let at = |row: usize| rect((x - wide * 0.5).min(right - 12.0 - wide), foot - self.tall - 24.0 - 15.0 * row as f32, wide + 8.0, 13.0);
            if let Some(at) = (0..6).map(at).find(|r| !taken.iter().any(|t| t.intersects(*r))) {
                taken.push(at);
                p.text_in(at, Align::Left, &lane.name, &st);
            }
        }
    }

    pub fn rings(&self, p: &mut Painter, live: &[Live]) {
        let n = if self.simple { 40 } else { 72 };
        let mut points = Vec::with_capacity(n + 1);
        let mut colors = Vec::with_capacity(n + 1);
        for (i, (lane, now)) in self.score.lanes.iter().zip(live).enumerate() {
            let (r, w) = self.lane(i);
            let loud = now.level[0].max(now.level[1]);
            points.clear();
            colors.clear();
            for k in 0..=n {
                // Begins and ends in front, where nothing is lit.
                let a = k as f32 / n as f32 * TAU - FRAC_PI_2;
                points.push(self.eye.see((r + w * 0.5) * a.cos(), 0.0, (r + w * 0.5) * a.sin()));
                let near = 0.5 + 0.5 * a.sin();
                colors.push(lane.hue.base.alpha((0.05 + 0.10 * near) * (1.0 - near * 0.4) + 0.30 * loud * (1.0 - near).max(0.25)));
            }
            p.with_glow(loud * 0.6, |p| p.polyline_colored(&points, &colors, 1.0 + 1.2 * loud));
        }
    }

    /// Bars and beats, lines across the lanes that come along.
    pub fn bars(&self, p: &mut Painter, beats: impl Iterator<Item = (f32, bool)>) {
        let (inner, _) = self.lane(0);
        for (at, bar) in beats {
            let a = self.angle(at);
            let c = theme::BONE.alpha(Self::light(a) * if bar { 0.22 } else { 0.07 });
            if c.a < 0.01 {
                continue;
            }
            for side in [-1.0, 1.0] {
                p.line(self.eye.on(inner, a, side), self.eye.on(1.0, a, side), (1.0, c));
            }
        }
    }

    pub fn notes(&self, p: &mut Painter) {
        let mut points = Vec::new();
        for (i, lane) in self.score.lanes.iter().enumerate() {
            let (r, w) = self.lane(i);
            for h in lane.between(self.now - self.ahead * 0.62, self.now + self.ahead) {
                let (a, b) = (self.angle(h.start).max(-1.0), self.angle(h.end).min(FRAC_PI_2));
                let on = self.now >= h.start && self.now < h.end;
                let since = self.now - h.start;
                let struck = if since >= 0.0 { (-since * 5.0).exp() * h.vel } else { 0.0 };
                let light = Self::light(if on { 0.0 } else if a > 0.0 { a } else { b });
                if light < 0.02 {
                    continue;
                }
                if lane.drums {
                    // A stroke across the lane.
                    let a = self.angle(h.start);
                    let c = lane.hue.base.mix(lane.hue.bright, struck).alpha(light * (0.35 + 0.5 * h.vel).max(struck));
                    let wide = 1.2 + 2.6 * h.vel + 3.0 * struck;
                    for side in [-1.0, 1.0] {
                        let ends = (self.eye.on(r + w * 0.12, a, side), self.eye.on(r + w * 0.88, a, side));
                        p.with_glow(1.6 * struck, |p| p.line(ends.0, ends.1, (wide, c)));
                    }
                    continue;
                }
                let at = r + w * (0.16 + 0.68 * h.up);
                let steps = (((b - a) / 0.09).ceil() as usize).clamp(1, 24);
                let c = match on {
                    true => lane.hue.base.mix(lane.hue.bright, 0.5 + 0.5 * struck).alpha(0.75 + 0.25 * h.vel),
                    false if a > 0.0 => lane.hue.base.alpha(light * (0.30 + 0.45 * h.vel)),
                    false => lane.hue.dim.alpha(light * 0.8),
                };
                let deep = at * ((a + b) * 0.5).sin();
                let wide = (w * 0.20 * self.eye.scale(deep)).clamp(1.2, 9.0) * (1.0 + 0.7 * struck);
                for side in [-1.0, 1.0] {
                    points.clear();
                    points.extend((0..=steps).map(|k| self.eye.on(at, a + (b - a) * k as f32 / steps as f32, side)));
                    p.with_glow(if on { 0.5 + struck } else { 0.0 }, |p| p.polyline(&points, (wide, c)));
                }
            }
        }
    }

    /// Recordings lie on their lane as they sound.
    pub fn tape(&self, p: &mut Painter, i: usize, columns: &[(f32, f32)]) {
        let (r, w) = self.lane(i);
        let hue = self.score.lanes[i].hue;
        for (at, loud) in columns {
            let a = self.angle(*at);
            let hot = (1.0 - (a * 9.0).abs()).max(0.0);
            let c = hue.base.mix(hue.bright, hot).alpha(Self::light(a) * (0.45 + 0.5 * hot));
            let half = w * 0.46 * loud.powf(0.6).min(1.0);
            for side in [-1.0, 1.0] {
                p.line(self.eye.on(r + w * 0.5 - half, a, side), self.eye.on(r + w * 0.5 + half, a, side), (1.4, c));
            }
        }
    }

    /// The moments a tape is drawn at.
    pub fn moments(&self) -> impl Iterator<Item = f32> + use<> {
        let n = if self.simple { 40 } else { 90 };
        let (from, long) = (-0.62 * self.ahead, 1.62 * self.ahead);
        let step = long / n as f32;
        // They come along with the sound instead of standing still.
        let first = ((self.now + from) / step).ceil();
        (0..n).map(move |k| (first + k as f32) * step)
    }

    pub fn beams(&self, p: &mut Painter, live: &[Live]) {
        let foot = self.eye.scale(0.0);
        for (i, (lane, now)) in self.score.lanes.iter().zip(live).enumerate().rev() {
            let (r, w) = self.lane(i);
            let wide = (w * foot * 0.66).min(34.0);
            for (side, level) in [(-1.0, now.level[0]), (1.0, now.level[1])] {
                let at = self.eye.see(side * (r + w * 0.5), 0.0, 0.0);
                let up = self.tall * level;
                if up > 1.0 {
                    let hue = lane.hue;
                    let body = rect(at.x - wide * 0.5, at.y - up, wide, up);
                    p.with_additive(|p| {
                        p.fill(body, 0.0, Paint::vertical(hue.base.alpha(0.05), hue.base.alpha(0.18 + 0.30 * level)));
                        // It shines on the floor.
                        let shine = Paint::vertical(hue.base.alpha(0.20 * level), Color::TRANSPARENT);
                        p.fill(rect(body.x, at.y, wide, up * 0.16), 0.0, shine);
                    });
                    self.string(p, at, up, wide, side, now, lane);
                    p.with_glow(0.6 + level, |p| p.fill(rect(body.x, body.y - 1.0, wide, 2.0), 1.0, hue.bright.alpha(0.4 + 0.6 * level)));
                }
            }
            self.sparks(p, lane, r, w);
        }
    }

    /// The sound itself, standing in its beam.
    #[allow(clippy::too_many_arguments)]
    fn string(&self, p: &mut Painter, at: Vec2, up: f32, wide: f32, side: f32, now: &Live, lane: &Lane) {
        let n = now.wave.len();
        if n < 2 || self.simple {
            return p.with_glow(0.5, |p| p.line(at, at - vec2(0.0, up), (1.0, lane.hue.base.alpha(0.8))));
        }
        let points: Vec<Vec2> = (0..n)
            .map(|k| {
                let u = k as f32 / (n - 1) as f32;
                // Held at both ends.
                let free = (u * (1.0 - u) * 4.0).sqrt();
                at + vec2(side * now.wave[k] * wide * 0.5 * free, -up * u)
            })
            .collect();
        p.with_glow(0.7, |p| p.polyline(&points, (1.1, lane.hue.base)));
    }

    /// Every note that is struck sends a light up.
    fn sparks(&self, p: &mut Painter, lane: &Lane, r: f32, w: f32) {
        const LIFE: f32 = 1.3;
        let first = lane.hits.partition_point(|h| h.start < self.now - LIFE);
        for h in lane.hits[first..].iter().take_while(|h| h.start <= self.now) {
            let t = self.now - h.start;
            let left = (1.0 - t / LIFE).powi(2) * (0.35 + 0.65 * h.vel);
            let up = self.tall * (0.25 + 0.75 * h.vel) * (1.0 - (-2.4 * t).exp());
            let c = lane.hue.bright.alpha(left);
            for side in [-1.0, 1.0] {
                let x = if lane.drums { 0.5 } else { 0.16 + 0.68 * h.up };
                let at = self.eye.see(side * (r + w * x), 0.0, 0.0) - vec2(0.0, up);
                if lane.drums {
                    let half = w * self.eye.scale(0.0) * 0.36 * (0.4 + 0.6 * left);
                    p.with_glow(left, |p| p.line(at - vec2(half, 0.0), at + vec2(half, 0.0), (1.6, c)));
                } else {
                    p.with_glow(1.4 * left, |p| p.circle(at, 1.2 + 2.2 * h.vel * left, c));
                }
            }
        }
    }
}

/// How loud a recording is at these moments.
pub fn columns(lane: &Lane, moments: impl Iterator<Item = f32>, mut peaks: impl FnMut(&str) -> Option<std::sync::Arc<Peaks>>, rate: impl Fn(&str) -> f32, step: f32) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for at in moments {
        let Some(t) = lane.tapes.iter().find(|t| at >= t.start && at < t.end) else { continue };
        let Some(p) = peaks(&t.clip.sample) else { continue };
        let into = at - t.start;
        let into = t.again.filter(|l| *l > 0.0).map_or(into, |l| into % l) as f64;
        let rate = rate(&t.clip.sample) as f64;
        let frame = |s: f64| match t.clip.reverse {
            true => p.frames() as f64 - (t.clip.start + s * t.clip.rate) * rate,
            false => (t.clip.start + s * t.clip.rate) * rate,
        };
        let (a, b) = (frame(into), frame(into + step as f64));
        let [lo, hi] = p.span(a.min(b), a.max(b));
        let loud = hi.max(-lo) * 10f32.powf(t.clip.gain_db / 20.0);
        out.push((at, loud.min(1.0)));
    }
    out
}
