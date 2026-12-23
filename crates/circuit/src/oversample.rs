//! Minimum-latency 2:1 rate changers: a halfband filter split into two
//! allpass chains (elliptic, polyphase IIR). Flat to 20 kHz at 48k with over
//! 100 dB of rejection for a handful of multiplies and about two samples of
//! delay, which matters inside feedback patches.

/// Allpass sections per branch.
const SECTIONS: usize = 5;

#[derive(Clone, Copy, Debug, Default)]
struct Chain {
    a: [f64; SECTIONS],
    x: [f64; SECTIONS],
    y: [f64; SECTIONS],
}

impl Chain {
    #[inline(always)]
    fn tick(&mut self, mut s: f64) -> f64 {
        for ((a, x), y) in self.a.iter().zip(&mut self.x).zip(&mut self.y) {
            let out = (s - *y) * a + *x;
            *x = s;
            *y = out;
            s = out;
        }
        s
    }
    fn clear(&mut self) {
        self.x = [0.0; SECTIONS];
        self.y = [0.0; SECTIONS];
    }
    /// Low-frequency delay in low-rate samples.
    fn delay(&self) -> f64 {
        self.a.iter().map(|a| (1.0 - a) / (1.0 + a)).sum()
    }
}

/// Elliptic halfband allpass coefficients for a normalised transition band
/// (Valenzuela & Constantinides, "Digital signal processing schemes for
/// efficient interpolation and decimation", 1983).
fn design(transition: f64) -> [f64; 2 * SECTIONS] {
    use std::f64::consts::PI;
    let k = ((1.0 - 2.0 * transition) * PI / 4.0).tan().powi(2);
    let root = (1.0 - k * k).powf(0.25);
    let e = 0.5 * (1.0 - root) / (1.0 + root);
    let e4 = e.powi(4);
    let q = e * (1.0 + e4 * (2.0 + e4 * (15.0 + 150.0 * e4)));
    let order = (4 * SECTIONS + 1) as f64;
    std::array::from_fn(|i| {
        let c = (i + 1) as f64;
        let (mut num, mut den) = (0.0, 0.5);
        for j in 0..12 {
            let (jf, sign) = (j as f64, if j % 2 == 0 { 1.0 } else { -1.0 });
            num += sign * q.powf(jf * (jf + 1.0)) * ((2.0 * jf + 1.0) * c * PI / order).sin();
            if j > 0 {
                den += sign * q.powf(jf * jf) * (2.0 * jf * c * PI / order).cos();
            }
        }
        let w = num * q.powf(0.25) / den;
        let w2 = w * w;
        let x = ((1.0 - w2 * k) * (1.0 - w2 / k)).sqrt() / (1.0 + w2);
        (1.0 - x) / (1.0 + x)
    })
}

#[derive(Clone, Copy, Debug)]
pub struct Halfband {
    even: Chain,
    odd: Chain,
}

impl Halfband {
    /// `transition` is the width of the band around a quarter of the high
    /// rate that is neither passed nor stopped, relative to the high rate.
    pub fn new(transition: f64) -> Self {
        let c = design(transition);
        let mut h = Halfband {
            even: Chain::default(),
            odd: Chain::default(),
        };
        for i in 0..SECTIONS {
            h.even.a[i] = c[2 * i];
            h.odd.a[i] = c[2 * i + 1];
        }
        h
    }
    #[inline(always)]
    pub fn up(&mut self, s: f64) -> [f64; 2] {
        [self.even.tick(s), self.odd.tick(s)]
    }
    #[inline(always)]
    pub fn down(&mut self, s: [f64; 2]) -> f64 {
        0.5 * (self.odd.tick(s[0]) + self.even.tick(s[1]))
    }
    pub fn clear(&mut self) {
        self.even.clear();
        self.odd.clear();
    }
    /// Settle on a constant input, as if it had always been there.
    pub fn fill(&mut self, s: f64) {
        for c in [&mut self.even, &mut self.odd] {
            c.x = [s; SECTIONS];
            c.y = [s; SECTIONS];
        }
    }
    /// Delay of one pass (up or down) at low frequencies, low-rate samples.
    pub fn delay(&self) -> f64 {
        0.5 * (self.even.delay() + self.odd.delay())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    /// Level in dB of a sine at `f` (of the high rate) after decimation.
    fn decimated(f: f64) -> f64 {
        let mut h = Halfband::new(0.0833);
        let mut power = 0.0f64;
        for n in 0..12000 {
            let s = |k: usize| (2.0 * PI * f * k as f64).sin();
            let y = h.down([s(2 * n), s(2 * n + 1)]);
            if n >= 2000 {
                power += y * y / 5000.0;
            }
        }
        10.0 * power.log10()
    }

    #[test]
    fn halfband_passes_20k_and_stops_aliases() {
        for hz in [101.0, 5003.0, 15013.0, 19901.0] {
            let db = decimated(hz / 96000.0);
            assert!(db.abs() < 0.05, "{hz}: {db}");
        }
        for hz in [28100.0, 32123.0, 40321.0, 47011.0] {
            let db = decimated(hz / 96000.0);
            assert!(db < -100.0, "{hz}: {db}");
        }
    }

    #[test]
    fn delay_is_small_and_known() {
        let h = Halfband::new(0.0833);
        let (mut a, mut b) = (h, h);
        let f = 0.002;
        let mut acc = (0.0, 0.0);
        for n in 0..5000 {
            let x = (2.0 * PI * f * n as f64).sin();
            let y = b.down(a.up(x));
            if (2000..4500).contains(&n) {
                acc.0 += y * (2.0 * PI * f * n as f64).sin();
                acc.1 += y * (2.0 * PI * f * n as f64).cos();
            }
        }
        let measured = -f64::atan2(acc.1, acc.0) / (2.0 * PI * f);
        let told = 2.0 * h.delay();
        assert!((measured - told).abs() < 0.3, "{measured} vs {told}");
        assert!(told < 6.0, "{told}");
    }
}
