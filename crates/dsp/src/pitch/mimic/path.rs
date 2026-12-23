//! From one moment to the next: of all the mouths that would explain each
//! moment, the row that also moves like a mouth.

use super::fit::{BEST, Cand, N};

/// Octaves a formant usually moves in ten milliseconds.
const PACE: [f32; N] = [0.40, 0.32, 0.24];
/// Badness of the greatest leap. After a t the tongue may be anywhere.
const LEAP: f32 = 25.0;
/// Badness of closing the mouth for a hum or opening it again.
const TURN: f32 = 8.0;
/// A mouth that does nothing.
pub const REST: Cand = Cand { f: [8.965_784, 10.55, 11.287], cost: 0.0, tilt: 0.0, nose: 0, gain: 0.0 };
/// Moments that can be looked back at.
const KEPT: usize = 8;

#[derive(Clone, Copy)]
struct Moment {
    set: [Cand; BEST],
    n: usize,
    /// Which candidate of the moment before each one follows.
    from: [u8; BEST],
}

const START: Moment = Moment { set: [REST; BEST], n: 1, from: [0; BEST] };

pub struct Path {
    kept: [Moment; KEPT],
    count: usize,
    cost: [f32; BEST],
    /// Moments since something was heard.
    blind: usize,
    /// 1 / (octaves per step)².
    firm: [f32; N],
}

impl Path {
    /// `dt`: seconds from moment to moment.
    pub fn new(dt: f32) -> Self {
        Self {
            kept: [START; KEPT],
            count: KEPT,
            cost: [0.0; BEST],
            blind: 0,
            firm: PACE.map(|p| (0.01 / (p * dt)).powi(2)),
        }
    }

    pub fn reset(&mut self) {
        (self.kept, self.count) = ([START; KEPT], KEPT);
        (self.cost, self.blind) = ([0.0; BEST], 0);
    }

    /// Nothing to be learnt from this moment: the mouth stays.
    pub fn hold(&mut self) {
        let last = self.kept[(self.count - 1) % KEPT];
        self.kept[self.count % KEPT] = Moment { from: std::array::from_fn(|i| i as u8), ..last };
        self.count += 1;
        self.blind += 1;
    }

    /// Add a moment; `trust` 0..1 says how clear it was.
    pub fn push(&mut self, set: &[Cand; BEST], n: usize, trust: f32) {
        if n == 0 {
            return self.hold();
        }
        let before = self.kept[(self.count - 1) % KEPT];
        let mut now = Moment { set: *set, n, from: [0; BEST] };
        let mut cost = [f32::MAX; BEST];
        // While nobody was looking it had time to move.
        let loose = 1.0 / (1 + self.blind) as f32;
        self.blind = 0;
        for i in 0..n {
            let mut best = (f32::MAX, 0);
            for j in 0..before.n {
                let far: f32 = (0..N).map(|k| self.firm[k] * (loose * (set[i].f[k] - before.set[j].f[k])).powi(2)).sum();
                let far = far.min(loose * LEAP);
                let turn = if (set[i].nose > 0) == (before.set[j].nose > 0) { 0.0 } else { TURN };
                let c = self.cost[j] + far + loose * turn;
                if c < best.0 {
                    best = (c, j as u8);
                }
            }
            cost[i] = best.0 + trust * set[i].cost;
            now.from[i] = best.1;
        }
        let least = cost.iter().copied().fold(f32::MAX, f32::min);
        // Bounded, so that an old belief can't outvote the present for long.
        self.cost = cost.map(|c| (c - least).min(40.0));
        self.kept[self.count % KEPT] = now;
        self.count += 1;
    }

    /// The best explanation of the moment `back` steps before the newest.
    pub fn at(&self, back: usize) -> &Cand {
        let newest = &self.kept[(self.count - 1) % KEPT];
        let mut i = (0..newest.n).min_by(|a, b| self.cost[*a].total_cmp(&self.cost[*b])).unwrap_or(0);
        for k in 0..back.min(KEPT - 1) {
            i = self.kept[(self.count - 1 - k) % KEPT].from[i] as usize;
        }
        &self.kept[(self.count - 1 - back.min(KEPT - 1)) % KEPT].set[i]
    }
}
