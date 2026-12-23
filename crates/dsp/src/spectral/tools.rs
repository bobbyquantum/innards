//! Spectral building blocks: envelopes, onsets, smoothing.

/// A spectral peak and the bins that belong to it, `from..to`.
#[derive(Clone, Copy)]
pub(crate) struct Region {
    pub from: usize,
    pub peak: usize,
    pub to: usize,
}

/// The spectrum cut into regions of influence, one per partial.
pub(crate) struct Peaks(Vec<Region>);

impl Peaks {
    pub fn new(bins: usize) -> Self {
        Self(Vec::with_capacity(bins))
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn region(&self, i: usize) -> Region {
        self.0[i]
    }

    /// Bins larger than two neighbours either side; borders at the lowest
    /// bin in between.
    pub fn find(&mut self, x: &[f32]) {
        self.0.clear();
        let n = x.len();
        let (mut lowest, mut from) = (0, 0);
        for k in 0..n {
            let v = x[k];
            if v < x[lowest] {
                lowest = k;
            }
            let left = (k < 1 || v > x[k - 1]) && (k < 2 || v > x[k - 2]);
            let right = (k + 1 >= n || v >= x[k + 1]) && (k + 2 >= n || v >= x[k + 2]);
            if !(left && right && v > 1e-14) {
                continue;
            }
            if let Some(last) = self.0.last_mut() {
                from = lowest.max(last.peak + 1);
                last.to = from;
            }
            self.0.push(Region {
                from,
                peak: k,
                to: n,
            });
            lowest = k;
        }
    }
}

/// log2 good to 1e-3, in a form that vectorises. `x` must be positive.
#[inline(always)]
pub(crate) fn log2_rough(x: f32) -> f32 {
    let bits = x.to_bits() as i32;
    let e = ((bits >> 23) - 127) as f32;
    let m = f32::from_bits((bits & 0x007f_ffff | 0x3f80_0000) as u32);
    e + (-2.153_620_7 + m * (3.047_884_1 + m * (-1.051_875_1 + m * 0.158_248_71)))
}

/// Smooth spectral envelope (vocal tract, body) from magnitudes: the crest
/// over about one harmonic spacing, then averaged so the harmonics vanish.
pub(crate) struct Envelope {
    /// Crest half-width in bins.
    reach: usize,
    work: Vec<f32>,
}

impl Envelope {
    pub fn new(bins: usize, bin_hz: f32) -> Self {
        Self {
            reach: ((170.0 / bin_hz).round() as usize).max(2),
            work: vec![0.0; bins],
        }
    }

    pub fn run(&mut self, mag: &[f32], out: &mut [f32]) {
        let n = mag.len();
        out.copy_from_slice(mag);
        // Dilate by growing steps: log₂ passes instead of `reach`.
        let (mut done, mut step) = (0, 1);
        while done < self.reach {
            let s = step.min(self.reach - done);
            self.work.copy_from_slice(out);
            let w = &self.work;
            for (o, x) in out[s..].iter_mut().zip(&w[..n - s]) {
                *o = o.max(*x);
            }
            for (o, x) in out[..n - s].iter_mut().zip(&w[s..]) {
                *o = o.max(*x);
            }
            done += s;
            step *= 2;
        }
        box_blur(out, &mut self.work, self.reach);
        box_blur(out, &mut self.work, self.reach / 2);
    }
}

/// Centred moving average over `2·r + 1` bins, edges held.
pub(crate) fn box_blur(x: &mut [f32], work: &mut [f32], r: usize) {
    let n = x.len();
    let r = r.min(n / 2 - 1);
    if r == 0 {
        return;
    }
    work.copy_from_slice(x);
    let at = |i: isize| work[i.clamp(0, n as isize - 1) as usize] as f64;
    let mut sum: f64 = (-(r as isize)..=r as isize).map(at).sum();
    let k = 1.0 / (2 * r + 1) as f64;
    for (i, o) in x.iter_mut().enumerate() {
        *o = (sum * k).max(0.0) as f32;
        sum += at(i as isize + r as isize + 1) - at(i as isize - r as isize);
    }
}

/// Linear interpolation into a spectrum, silent above the top.
#[inline]
pub(crate) fn sample_at(x: &[f32], pos: f32) -> f32 {
    let p = pos.max(0.0);
    let i = p as usize;
    if i + 1 >= x.len() {
        return 0.0;
    }
    x[i] + (x[i + 1] - x[i]) * (p - i as f32)
}

/// Finds attacks to within a millisecond, so phases can be lined up there.
pub(crate) struct Onsets {
    chunk: usize,
    fill: usize,
    energy: f32,
    /// Loudest slope in the chunk and where it was.
    steepest: (f32, i64),
    recent: [f32; Self::MEMORY],
    slot: usize,
    prev: f32,
    now: i64,
    last: i64,
    rest: i64,
}

impl Onsets {
    /// Chunks remembered, ~27 ms: longer than a period of a bass note, whose
    /// pulses would otherwise count as attacks.
    const MEMORY: usize = 20;
    /// Never: far enough back to be outside any window.
    const NEVER: i64 = i64::MIN / 2;

    pub fn new(sr: f32) -> Self {
        Self {
            chunk: ((sr / 750.0) as usize).max(4),
            fill: 0,
            energy: 0.0,
            steepest: (0.0, 0),
            recent: [0.0; Self::MEMORY],
            slot: 0,
            prev: 0.0,
            now: 0,
            last: Self::NEVER,
            rest: (0.03 * sr) as i64,
        }
    }

    pub fn reset(&mut self) {
        let (chunk, rest) = (self.chunk, self.rest);
        *self = Self {
            chunk,
            rest,
            ..Self::new(48_000.0)
        };
    }

    pub fn push(&mut self, x: f32) {
        let d = x - self.prev;
        self.prev = x;
        self.energy += d * d;
        if d.abs() > self.steepest.0 {
            self.steepest = (d.abs(), self.now);
        }
        self.now += 1;
        self.fill += 1;
        if self.fill < self.chunk {
            return;
        }
        let usual = self.recent.iter().fold(0.0f32, |m, e| m.max(*e));
        if self.energy > 6.0 * usual + 1e-6 && self.steepest.1 - self.last > self.rest {
            self.last = self.steepest.1;
        }
        self.recent[self.slot] = self.energy;
        self.slot = (self.slot + 1) % Self::MEMORY;
        (self.fill, self.energy, self.steepest) = (0, 0.0, (0.0, 0));
    }

    /// Samples since the last attack.
    pub fn age(&self) -> i64 {
        self.now - 1 - self.last
    }
}

/// Bin frequencies as log2(Hz), for tilts and warps.
pub(crate) fn log_bins(bins: usize, bin_hz: f32) -> Vec<f32> {
    (0..bins)
        .map(|k| (k.max(1) as f32 * bin_hz).log2())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rough_log_is_close() {
        for i in 1..4000 {
            let x = i as f32 * 0.013;
            assert!(
                (log2_rough(x) - x.log2()).abs() < 2e-3,
                "{x}: {} {}",
                log2_rough(x),
                x.log2()
            );
        }
    }

    #[test]
    fn regions_tile_the_spectrum() {
        let x: Vec<f32> = (0..100).map(|k| 1.1 + (k as f32 * 0.7).sin()).collect();
        let mut p = Peaks::new(100);
        p.find(&x);
        assert!(p.len() > 8 && p.region(0).from == 0 && p.region(p.len() - 1).to == 100);
        for i in 1..p.len() {
            let (a, b) = (p.region(i - 1), p.region(i));
            assert!(a.to == b.from && a.peak < b.from && b.from <= b.peak);
        }
    }

    #[test]
    fn onsets_ignore_bass_and_find_hits() {
        let mut o = Onsets::new(48_000.0);
        let mut found = vec![];
        for i in 0..48_000i64 {
            let t = i as f32 / 48_000.0;
            let mut x = 0.4 * (t * 50.0 * std::f32::consts::TAU).sin();
            if i >= 30_000 {
                x += 0.5
                    * (-(i - 30_000) as f32 / 400.0).exp()
                    * if i % 3 == 0 { 1.0 } else { -0.5 };
            }
            o.push(x);
            if o.age() >= 0 && o.age() < 200 && found.last() != Some(&(i - o.age())) {
                found.push(i - o.age());
            }
        }
        assert!(
            found
                .iter()
                .all(|f| *f < 100 || (29_990..30_070).contains(f)),
            "{found:?}"
        );
        assert!(found.iter().any(|f| *f > 29_000), "{found:?}");
    }
}
