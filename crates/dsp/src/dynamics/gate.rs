//! Gate and downward expander.

use super::comp::{Detector, Meter, key_signal, write_meters};
use crate::filter::parts::{audio, flush, lim, prewarp, time_coef};
use crate::kernel::Kernel;
use crate::math::db_to_gain;

/// Fall time of the detector: long enough to bridge the zero crossings of
/// a low note, short enough not to matter next to the hold time.
const DETECTOR_FALL: f32 = 0.015;

pub struct Gate {
    sr: f32,
    det: Detector,
    fall: f32,
    level: f32,
    open: bool,
    held: f32,
    /// Current attenuation in dB.
    cut: f32,
    meters: [Meter; 2],
}

impl Gate {
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            det: Detector::new(sr),
            // dB per sample: one time constant is 8.7 dB.
            fall: 8.686 / (DETECTOR_FALL * sr),
            level: -200.0,
            open: false,
            held: 0.0,
            cut: 0.0,
            meters: [Meter::new(sr); 2],
        }
    }
}

impl Kernel for Gate {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        let n = o[0].len();
        let g = prewarp(i[12], 1.0 / self.sr, 5.0);
        let mut peaks = [0.0f32; 2];
        let tick = 1.0 / self.sr;
        for s in 0..n {
            let x = [audio(i[0][s]), audio(i[1][s])];
            let now = self.det.level(key_signal(i, s, x), g[s], i[12][s] > 20.0, 0.0);
            self.level = now.max(self.level - self.fall);
            let threshold = lim(i[5][s], -120.0, 24.0);
            if self.level >= threshold {
                self.open = true;
                self.held = 0.0;
            } else if self.level < threshold - lim(i[6][s], 0.0, 60.0) {
                self.held += tick;
                if self.held > lim(i[10][s], 0.0, 60.0) {
                    self.open = false;
                }
            } else if self.open {
                self.held = 0.0;
            }
            let range = lim(i[8][s], 0.0, 120.0);
            let want = if self.open {
                0.0
            } else {
                ((threshold - self.level).max(0.0) * (lim(i[7][s], 1.0, 1000.0) - 1.0)).min(range)
            };
            let time = if want < self.cut { i[9][s] } else { i[11][s] };
            self.cut += time_coef(time, self.sr) * (want - self.cut);
            let gain = db_to_gain(-self.cut);
            o[0][s] = x[0] * gain;
            o[1][s] = x[1] * gain;
            o[2][s] = if range > 0.0 { 1.0 - (self.cut / range).min(1.0) } else { self.open as u32 as f32 };
            peaks[0] = peaks[0].max(x[0].abs()).max(x[1].abs());
            peaks[1] = peaks[1].max(o[0][s].abs()).max(o[1][s].abs());
        }
        self.det.flush();
        flush(&mut self.cut);
        for (m, p) in self.meters.iter_mut().zip(peaks) {
            m.block(p, n);
        }
    }
    fn reset(&mut self) {
        self.det.reset();
        self.level = -200.0;
        self.open = false;
        self.held = 0.0;
        self.cut = 0.0;
        self.meters.iter_mut().for_each(Meter::reset);
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        write_meters(out, [self.cut, self.meters[0].db(), self.meters[1].db()])
    }
}
