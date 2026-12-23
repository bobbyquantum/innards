//! Notes from nothing: rhythms, melodies, a drummer's touch.

use innards_song::{Key, Note, PPQ, Tick};

use super::{Phrase, Rng, harmony};

/// `hits` spread as evenly as possible over `steps`, turned by `rotate`.
pub fn euclid(hits: usize, steps: usize, rotate: usize) -> Vec<bool> {
    let steps = steps.max(1);
    let hits = hits.min(steps);
    (0..steps).map(|i| ((i + rotate) % steps * hits) % steps < hits).collect()
}

/// What a random melody is like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Melody {
    pub seed: u64,
    /// 0 sparse … 1 a note on every step.
    pub density: f32,
    /// 0 walks from step to step … 1 leaps.
    pub leaps: f32,
    /// Compass in scale steps.
    pub range: i32,
    /// Around which key.
    pub middle: u8,
}

impl Melody {
    /// A tune from `from` to `to` in bars of `bar`: a phrase of one bar, an
    /// answer, and the phrase again with an ending on the root.
    pub fn write(&self, key: Key, step: Tick, bar: Tick, from: Tick, to: Tick) -> Vec<Note> {
        let steps = (bar / step.max(1)).max(1) as usize;
        let bars = ((to - from + bar - 1) / bar).max(1) as usize;
        let mut out = Vec::new();
        for b in 0..bars {
            // A A' B A: what comes back is remembered.
            let idea = [0, 0, 1, 0][b % 4];
            let mut rng = Rng::new(self.seed.wrapping_mul(31).wrapping_add(idea));
            let mut phrase = self.bar(key, step, steps, &mut rng);
            if b % 4 == 1 {
                let up = harmony::step(key, 60, 1) as i32 - 60;
                phrase.iter_mut().skip(steps / 4).for_each(|n| {
                    n.key = harmony::snap(key, (n.key as i32 + up).clamp(0, 127) as u8);
                });
            }
            if b + 1 == bars
                && let Some(n) = phrase.last_mut()
            {
                n.key = harmony::nearest_tone(key, n.key, 0);
                n.len = bar - n.start;
            }
            let at = from + b as Tick * bar;
            out.extend(phrase.into_iter().map(|n| Note { start: n.start + at, ..n }).filter(|n| n.start < to));
        }
        for n in &mut out {
            n.len = n.len.min(to - n.start);
        }
        out
    }

    fn bar(&self, key: Key, step: Tick, steps: usize, rng: &mut Rng) -> Vec<Note> {
        let mut starts: Vec<usize> = Vec::new();
        for i in 0..steps {
            let on = i as Tick * step;
            let weight = match on {
                0 => 1.0,
                t if t % PPQ == 0 => 0.75,
                t if t % (PPQ / 2) == 0 => 0.55,
                _ => 0.3,
            };
            if i == 0 || rng.unit() < weight * (0.25 + 1.6 * self.density) {
                starts.push(i);
            }
        }
        let middle = harmony::degree(key, self.middle);
        let half = (self.range / 2).max(1);
        let mut d = middle + [0, 2, 4][rng.below(3)].min(half);
        let mut out = Vec::new();
        for (k, &i) in starts.iter().enumerate() {
            let next = starts.get(k + 1).copied().unwrap_or(steps);
            let reach = 1 + (self.leaps * 5.0 * rng.unit()) as i32;
            // Far from the middle it rather turns back.
            let home = (middle - d) as f32 / half as f32;
            let up = rng.unit() < 0.5 + 0.45 * home;
            d = (d + if up { reach } else { -reach }).clamp(middle - half, middle + half);
            let mut pitch = harmony::from_degree(key, d);
            if (i as Tick * step) % (2 * PPQ) == 0 {
                pitch = harmony::nearest_tone(key, pitch, [0, 2, 4][rng.below(3)] as usize);
                d = harmony::degree(key, pitch);
            }
            let room = (next - i) as Tick * step;
            let len = if rng.unit() < 0.25 { room / 2 } else { room * 9 / 10 };
            let accent = if (i as Tick * step) % PPQ == 0 { 0.82 } else { 0.66 };
            let vel = (accent + 0.12 * rng.around()).clamp(0.1, 1.0);
            out.push(Note { start: i as Tick * step, len: len.max(super::SHORTEST), key: pitch, vel, ..Default::default() });
        }
        out
    }
}

/// How a drummer would play it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Feel {
    /// ½ straight … ¾ hard swing of the sixteenths.
    pub swing: f32,
    /// How much beats stand out from what's between them.
    pub accents: f32,
    /// How many ghost notes surround the snare.
    pub ghosts: f32,
    /// Small random differences in time and loudness.
    pub loose: f32,
    pub seed: u64,
}

const SNARES: [u8; 2] = [38, 40];

impl Phrase {
    /// `origin` is where a bar begins in these notes' time.
    pub fn feel(&mut self, f: &Feel, origin: Tick, period: Tick) {
        let step = PPQ / 4;
        if f.ghosts > 0.0 {
            self.ghosts(f, step, period);
        }
        let mut rng = Rng::new(f.seed);
        self.each(|n| {
            let t = n.start - origin;
            let line = (t + step / 2).div_euclid(step);
            let on_grid = (t - line * step).abs() <= step / 6;
            let weight = match line.rem_euclid(4) {
                0 => 1.0,
                2 => 0.35,
                _ => -0.6,
            };
            // Ghosts stay ghosts.
            if n.vel > 0.4 {
                n.vel = (n.vel * (1.0 + 0.4 * f.accents * weight)).min(1.0);
            }
            if on_grid && line.rem_euclid(2) == 1 {
                n.start += ((2.0 * f.swing - 1.0) * step as f32) as Tick;
            }
            n.start = (n.start + (rng.around() * f.loose * 22.0) as Tick).max(0);
            n.vel = (n.vel + rng.around() * f.loose * 0.16).clamp(0.05, 1.0);
        });
    }

    fn ghosts(&mut self, f: &Feel, step: Tick, period: Tick) {
        let mut rng = Rng::new(f.seed ^ 0x6057);
        let hits: Vec<Note> = self.picked().filter(|n| SNARES.contains(&n.key) && n.vel > 0.4).cloned().collect();
        let mut new: Vec<Note> = Vec::new();
        for h in &hits {
            for (d, chance) in [(-1, 0.7), (3, 0.9), (5, 0.55), (2, 0.35)] {
                let start = h.start + d * step;
                let busy = |n: &Note| n.key == h.key && (n.start - start).abs() < step;
                let taken = self.notes.iter().chain(&new).any(busy);
                if start < 0 || start >= period || taken || rng.unit() > chance * f.ghosts {
                    continue;
                }
                let vel = 0.18 + 0.12 * rng.unit();
                new.push(Note { start, len: step / 2, vel, ..h.clone() });
            }
        }
        let from = self.notes.len();
        self.notes.extend(new);
        self.pick.extend(from..self.notes.len());
    }
}
