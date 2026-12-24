//! Musical time ↔ real time.

use serde::{Deserialize, Serialize};

use crate::model::{FASTEST, PPQ, SLOWEST, Tick};

/// Tempo from `tick` onwards.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TempoPoint {
    pub tick: Tick,
    pub bpm: f64,
    /// Get faster or slower evenly until the next point, instead of keeping
    /// this tempo and jumping there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub glide: bool,
}

impl TempoPoint {
    pub fn new(tick: Tick, bpm: f64) -> Self {
        Self { tick, bpm, glide: false }
    }
}

/// A glide goes in steps of a 1/32 note, or longer ones if it takes very
/// long: far too small to hear, and exact to calculate with.
const GLIDE_STEP: Tick = PPQ / 8;
const MOST_STEPS: Tick = 512;

/// Piecewise-constant tempo with precomputed times.
#[derive(Clone, Debug, PartialEq)]
pub struct TempoMap {
    /// (tick, seconds at tick, bpm); never empty, first tick is 0.
    segs: Vec<(f64, f64, f64)>,
}

impl TempoMap {
    pub fn new(points: &[TempoPoint]) -> Self {
        let mut p: Vec<TempoPoint> = points.to_vec();
        p.sort_by_key(|p| p.tick);
        let first = p.iter().rfind(|p| p.tick <= 0).or(p.first()).map_or(120.0, |p| p.bpm);
        let mut segs = vec![(0.0, 0.0, first.clamp(SLOWEST, FASTEST))];
        let mut add = |tick: f64, bpm: f64| {
            let (tick0, sec0, bpm0) = segs[segs.len() - 1];
            let sec = sec0 + (tick - tick0) * 60.0 / (bpm0 * PPQ as f64);
            segs.push((tick, sec, bpm.clamp(SLOWEST, FASTEST)));
        };
        for (i, t) in p.iter().enumerate() {
            let from = t.tick.max(0);
            if t.tick > 0 {
                add(t.tick as f64, t.bpm);
            }
            let Some(next) = p.get(i + 1).filter(|n| t.glide && n.tick > from) else { continue };
            let span = next.tick - from;
            let n = (span / GLIDE_STEP).clamp(1, MOST_STEPS);
            for k in 1..n {
                let u = k as f64 / n as f64;
                add(from as f64 + span as f64 * u, t.bpm + (next.bpm - t.bpm) * u);
            }
        }
        Self { segs }
    }

    pub fn seconds(&self, tick: f64) -> f64 {
        let i = self.segs.partition_point(|s| s.0 <= tick).max(1) - 1;
        let (t0, s0, bpm) = self.segs[i];
        s0 + (tick - t0) * 60.0 / (bpm * PPQ as f64)
    }

    pub fn tick(&self, seconds: f64) -> f64 {
        let i = self.segs.partition_point(|s| s.1 <= seconds).max(1) - 1;
        let (t0, s0, bpm) = self.segs[i];
        t0 + (seconds - s0) * bpm * PPQ as f64 / 60.0
    }

    /// Where the tempo jumps, and to how much; glides are small jumps.
    pub fn steps(&self) -> impl Iterator<Item = (Tick, f64)> {
        self.segs.iter().map(|s| (s.0.round() as Tick, s.2))
    }

    pub fn bpm_at(&self, tick: f64) -> f64 {
        let i = self.segs.partition_point(|s| s.0 <= tick).max(1) - 1;
        self.segs[i].2
    }
}
