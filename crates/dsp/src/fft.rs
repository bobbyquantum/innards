//! In-place radix-2 complex FFT with precomputed twiddles. No allocation
//! after construction, so it is safe on the audio thread.

#[derive(Clone)]
pub struct Fft {
    n: usize,
    cos: Vec<f32>,
    sin: Vec<f32>,
    rev: Vec<u32>,
}

impl Fft {
    /// `n` must be a power of two ≥ 2.
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two() && n >= 2);
        let bits = n.trailing_zeros();
        let (mut cos, mut sin) = (Vec::with_capacity(n / 2), Vec::with_capacity(n / 2));
        for i in 0..n / 2 {
            let a = -std::f64::consts::TAU * i as f64 / n as f64;
            cos.push(a.cos() as f32);
            sin.push(a.sin() as f32);
        }
        let rev = (0..n as u32).map(|i| i.reverse_bits() >> (32 - bits)).collect();
        Self { n, cos, sin, rev }
    }

    pub fn size(&self) -> usize {
        self.n
    }

    /// Forward transform, unnormalised.
    pub fn forward(&self, re: &mut [f32], im: &mut [f32]) {
        let n = self.n;
        assert!(re.len() == n && im.len() == n);
        for i in 0..n {
            let j = self.rev[i] as usize;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let (half, step) = (len / 2, n / len);
            for start in (0..n).step_by(len) {
                for k in 0..half {
                    let (c, s) = (self.cos[k * step], self.sin[k * step]);
                    let (a, b) = (start + k, start + k + half);
                    let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            len *= 2;
        }
    }

    /// Inverse transform including the 1/n factor.
    pub fn inverse(&self, re: &mut [f32], im: &mut [f32]) {
        self.forward(im, re);
        let k = 1.0 / self.n as f32;
        for x in re.iter_mut().chain(im.iter_mut()) {
            *x *= k;
        }
    }
}

/// Periodic Hann window.
pub fn hann(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos() as f32)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_a_bin_and_round_trips() {
        let f = Fft::new(256);
        let orig: Vec<f32> = (0..256)
            .map(|i| (std::f32::consts::TAU * 9.0 * i as f32 / 256.0).cos())
            .collect();
        let (mut re, mut im) = (orig.clone(), vec![0.0; 256]);
        f.forward(&mut re, &mut im);
        assert!((re[9] - 128.0).abs() < 1e-2 && re[10].abs() < 1e-2);
        f.inverse(&mut re, &mut im);
        assert!(re.iter().zip(&orig).all(|(a, b)| (a - b).abs() < 1e-5));
    }
}
