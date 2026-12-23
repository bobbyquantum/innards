//! Tools that change the time, length and height of notes.

use innards_song::{Key, Note, Tick};

use super::{Phrase, Rng, SHORTEST, harmony};

/// Which way a chord is spread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Strum {
    #[default]
    Up,
    Down,
    /// Up on one chord, down on the next.
    Both,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Arp {
    #[default]
    Up,
    Down,
    UpDown,
    /// Outside in.
    Inward,
    Random,
}

/// The grid line nearest to `t`. With `swing` above ½ every second line is
/// late: it divides a pair of steps in that ratio.
pub fn nearest_line(t: Tick, step: Tick, swing: f32) -> Tick {
    let pair = 2 * step.max(1);
    let base = t.div_euclid(pair) * pair;
    let off = base + (pair as f64 * swing as f64).round() as Tick;
    let near = |l: &Tick| (l - t).abs();
    [base, off, base + pair].into_iter().min_by_key(near).unwrap_or(base)
}

impl Phrase {
    /// Pull starts (and `ends`) towards the grid. `origin` is where the
    /// grid's 0 lies in these notes' time.
    pub fn quantise(&mut self, step: Tick, strength: f32, swing: f32, ends: bool, origin: Tick) {
        let pull = |t: Tick| {
            let to = nearest_line(t - origin, step, swing) + origin;
            t + ((to - t) as f64 * strength as f64).round() as Tick
        };
        self.each(|n| {
            let end = n.end();
            n.start = pull(n.start).max(0);
            if ends {
                let end = pull(end);
                n.len = if end > n.start { (end - n.start).max(SHORTEST) } else { step };
            }
        });
    }

    /// Random small shifts of up to `time` ticks and `vel` of loudness.
    /// Notes of a chord drift together, mostly. `late` moves all of them.
    pub fn humanise(&mut self, time: Tick, vel: f32, late: Tick, seed: u64) {
        let mut rng = Rng::new(seed);
        for g in self.chords(SHORTEST) {
            let (dt, dv) = (rng.around(), rng.around());
            for i in g {
                let n = &mut self.notes[i];
                let t = 0.75 * dt + 0.25 * rng.around();
                let v = 0.6 * dv + 0.4 * rng.around();
                n.start = (n.start + late + (t * time as f32) as Tick).max(0);
                n.vel = (n.vel + v * vel).clamp(0.02, 1.0);
            }
        }
    }

    /// Let every note last until the next one begins, minus `gap` (negative:
    /// they overlap).
    pub fn legato(&mut self, gap: Tick) {
        let groups = self.chords(SHORTEST);
        let starts: Vec<Tick> = groups.iter().map(|g| self.notes[g[0]].start).collect();
        for (g, next) in groups.iter().zip(starts.iter().skip(1)) {
            for i in g {
                let n = &mut self.notes[*i];
                n.len = (next - gap - n.start).max(SHORTEST);
            }
        }
    }

    /// Shorten every note to a share of its length.
    pub fn staccato(&mut self, share: f32) {
        self.each(|n| n.len = ((n.len as f32 * share) as Tick).max(SHORTEST.min(n.len)));
    }

    /// Play it backwards.
    pub fn reverse(&mut self) {
        let Some((a, b)) = self.span() else { return };
        self.each(|n| n.start = a + b - n.end());
    }

    /// `k` times as long, from the first note on.
    pub fn stretch(&mut self, k: f64) {
        let Some((a, _)) = self.span() else { return };
        self.each(|n| {
            n.start = a + ((n.start - a) as f64 * k).round() as Tick;
            n.len = ((n.len as f64 * k).round() as Tick).max(SHORTEST.min(n.len));
        });
    }

    /// Turn it upside down, between its highest and lowest note. With a
    /// scale, steps of the scale are mirrored instead of semitones.
    pub fn invert(&mut self, scale: Option<Key>) {
        let Some((lo, hi)) = self.keys() else { return };
        self.each(|n| {
            n.key = match scale {
                Some(k) => {
                    let (l, h) = (harmony::degree(k, lo), harmony::degree(k, hi));
                    harmony::from_degree(k, l + h - harmony::degree(k, n.key))
                }
                None => lo + (hi - n.key),
            }
        });
    }

    /// Move by steps of the scale; notes between its tones go to the next
    /// one on the way.
    pub fn transpose_in(&mut self, key: Key, steps: i32) {
        self.each(|n| n.key = harmony::step(key, n.key, steps));
    }

    pub fn snap_to_scale(&mut self, key: Key) {
        self.each(|n| n.key = harmony::snap(key, n.key));
    }

    /// Spread chords in time: the last note of each comes `spread` ticks
    /// late. `fade` makes each string softer than the one before.
    pub fn strum(&mut self, spread: Tick, way: Strum, fade: f32) {
        for (nth, mut g) in self.chords(SHORTEST).into_iter().enumerate() {
            if g.len() < 2 {
                continue;
            }
            if way == Strum::Down || (way == Strum::Both && nth % 2 == 1) {
                g.reverse();
            }
            let last = (g.len() - 1) as f32;
            for (i, at) in g.into_iter().enumerate() {
                let n = &mut self.notes[at];
                let late = (spread as f32 * i as f32 / last) as Tick;
                let late = late.min(n.len - SHORTEST.min(n.len));
                n.start += late;
                n.len -= late;
                n.vel = (n.vel * (1.0 - fade * i as f32 / last)).max(0.02);
            }
        }
    }

    /// Play chords one note after the other, every `rate` ticks.
    pub fn arpeggiate(&mut self, how: Arp, rate: Tick, octaves: usize, gate: f32, seed: u64) {
        let rate = rate.max(SHORTEST);
        let mut rng = Rng::new(seed);
        let mut out = Vec::new();
        for g in self.chords(SHORTEST) {
            let first = &self.notes[g[0]];
            let start = g.iter().map(|i| self.notes[*i].start).min().unwrap_or(first.start);
            let end = g.iter().map(|i| self.notes[*i].end()).max().unwrap_or(first.end());
            let tones: Vec<Note> = (0..octaves.max(1) as u8)
                .flat_map(|o| g.iter().map(move |i| (o, *i)))
                .map(|(o, i)| Note { key: self.notes[i].key.saturating_add(12 * o).min(127), ..self.notes[i].clone() })
                .collect();
            let line = pattern(how, tones.len());
            let mut k = 0;
            let mut t = start;
            while t < end {
                let at = if how == Arp::Random { rng.below(tones.len()) } else { line[k % line.len()] };
                let len = ((rate as f32 * gate) as Tick).clamp(SHORTEST, (end - t).max(SHORTEST));
                out.push(Note { start: t, len, ..tones[at].clone() });
                k += 1;
                t += rate;
            }
        }
        self.delete();
        self.add(out);
    }

    /// Loudness from `from` at the first to `to` at the last note.
    pub fn ramp(&mut self, from: f32, to: f32) {
        let a = self.picked().map(|n| n.start).min().unwrap_or(0);
        let b = self.picked().map(|n| n.start).max().unwrap_or(0);
        self.each(|n| {
            let t = if b > a { (n.start - a) as f32 / (b - a) as f32 } else { 0.0 };
            n.vel = (from + (to - from) * t).clamp(0.01, 1.0);
        });
    }
}

/// The order in which `n` tones are played once around.
fn pattern(how: Arp, n: usize) -> Vec<usize> {
    let up = 0..n;
    match how {
        Arp::Up | Arp::Random => up.collect(),
        Arp::Down => up.rev().collect(),
        // Without repeating the turning points.
        Arp::UpDown => up.chain((1..n.saturating_sub(1)).rev()).collect(),
        Arp::Inward => up.map(|i| if i % 2 == 0 { i / 2 } else { n - 1 - i / 2 }).collect(),
    }
}
