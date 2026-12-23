//! Three-band upward and downward compression.

use super::comp::write_meters;
use crate::filter::parts::{ThreeBand, audio, lim, prewarp, time_coef, to_db};
use crate::kernel::Kernel;
use crate::math::db_to_gain;

/// Per band: level above which it is held down, and below which it is lifted.
const DOWN_FROM: [f32; 3] = [-20.0, -24.0, -28.0];
const UP_FROM: [f32; 3] = [-28.0, -32.0, -36.0];
/// Fraction of the distance to the threshold that is taken away.
const DOWN_SLOPE: f32 = 0.85;
const UP_SLOPE: f32 = 0.7;
const MAX_LIFT: f32 = 26.0;
/// The lift fades out over the 15 dB below this, so silence and noise floors
/// stay where they are.
const LIFT_FLOOR: f32 = -60.0;
/// Makeup at full depth: keeps music at a normal working level (pink noise
/// around −18 dBFS RMS) equally loud while the depth is turned up.
const MAKEUP: f32 = 5.0;
const ATTACK: [f32; 3] = [0.02, 0.01, 0.004];
const RELEASE: [f32; 3] = [0.2, 0.15, 0.1];

pub struct Multiband {
    sr: f32,
    bands: ThreeBand,
    held: [f32; 3],
    level: [f32; 3],
    change: [f32; 3],
}

const QUIET: f32 = -120.0;

impl Multiband {
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            bands: ThreeBand::default(),
            held: [QUIET; 3],
            level: [QUIET; 3],
            change: [0.0; 3],
        }
    }
}

/// Static curve: gain change in dB for a band level.
#[inline(always)]
fn squash(b: usize, level: f32, up: f32, down: f32) -> f32 {
    let over = (level - DOWN_FROM[b]).max(0.0) * DOWN_SLOPE;
    let under = (UP_FROM[b] - level).max(0.0) * UP_SLOPE;
    let alive = lim(1.0 + (level - LIFT_FLOOR) * (1.0 / 15.0), 0.0, 1.0);
    under.min(MAX_LIFT) * alive * up - over * down
}

impl Kernel for Multiband {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let g_lo = prewarp(i[10], 1.0 / self.sr, 10.0);
        let g_hi = prewarp(i[11], 1.0 / self.sr, 10.0);
        for s in 0..o[0].len() {
            let push = db_to_gain(lim(i[6][s], -60.0, 60.0));
            let x = [audio(i[0][s]) * push, audio(i[1][s]) * push];
            let bands = self.bands.split(x, g_lo[s], g_hi[s].max(g_lo[s]));
            let depth = lim(i[2][s], 0.0, 1.0);
            let (up, down) = (depth * lim(i[3][s], 0.0, 1.0), depth * lim(i[4][s], 0.0, 1.0));
            let time = lim(i[5][s], 0.01, 100.0);
            let mut y = [0.0; 2];
            for (b, band) in bands.iter().enumerate() {
                let now = to_db(band[0].abs().max(band[1].abs())).max(QUIET);
                let (h, v) = (&mut self.held[b], &mut self.level[b]);
                *h = now.max(*h + time_coef(RELEASE[b] * time, self.sr) * (now - *h));
                *v += time_coef(ATTACK[b] * time, self.sr) * (*h - *v);
                self.change[b] = squash(b, *v, up, down);
                let g = db_to_gain(self.change[b] + lim(i[7 + b][s], -60.0, 24.0));
                y[0] += band[0] * g;
                y[1] += band[1] * g;
            }
            // Take half to all of the input push back, so it drives the
            // bands rather than merely amplifying.
            let undo = lim(i[6][s], -60.0, 60.0) * (1.0 - 0.5 * depth);
            let out = db_to_gain(lim(i[12][s], -60.0, 24.0) + MAKEUP * depth - undo);
            o[0][s] = y[0] * out;
            o[1][s] = y[1] * out;
        }
        self.bands.flush();
    }
    fn reset(&mut self) {
        *self = Self::new(self.sr);
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let (c, l) = (self.change, self.level);
        write_meters(out, [c[0], c[1], c[2], l[0], l[1], l[2]])
    }
}
