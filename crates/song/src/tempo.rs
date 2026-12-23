//! Musical time ↔ real time.

use serde::{Deserialize, Serialize};

use crate::model::{FASTEST, PPQ, SLOWEST, Tick};

/// Tempo from `tick` onwards.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TempoPoint {
    pub tick: Tick,
    pub bpm: f64,
}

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
        for t in p.iter().filter(|p| p.tick > 0) {
            let (tick0, sec0, bpm0) = segs[segs.len() - 1];
            let tick = t.tick as f64;
            let sec = sec0 + (tick - tick0) * 60.0 / (bpm0 * PPQ as f64);
            segs.push((tick, sec, t.bpm.clamp(SLOWEST, FASTEST)));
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

    pub fn bpm_at(&self, tick: f64) -> f64 {
        let i = self.segs.partition_point(|s| s.0 <= tick).max(1) - 1;
        self.segs[i].2
    }
}
