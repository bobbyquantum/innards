//! Streaming short-time Fourier transform for stereo kernels.
//!
//! Both channels go through one complex transform (left as the real part,
//! right as the imaginary part), so stereo costs the same as mono and stays
//! phase coherent. Phases refer to the middle of the stretch that is played
//! back, so moving a partial there is a plain rotation.
//!
//! The analysis window may be longer than the synthesis window: the delay is
//! that of the short one, the frequency resolution nearly that of the long.

use super::fast::Fast;
use crate::fft::hann;

/// Half spectra (bins `0..=n/2`) of a stereo frame, indexed by channel.
pub(crate) struct Spectrum {
    pub re: [Vec<f32>; 2],
    pub im: [Vec<f32>; 2],
}

impl Spectrum {
    pub fn new(bins: usize) -> Self {
        let v = || [vec![0.0; bins], vec![0.0; bins]];
        Self { re: v(), im: v() }
    }
    pub fn bins(&self) -> usize {
        self.re[0].len()
    }
    pub fn clear(&mut self) {
        for v in self.re.iter_mut().chain(&mut self.im) {
            v.fill(0.0);
        }
    }
    pub fn copy_from(&mut self, o: &Spectrum) {
        for c in 0..2 {
            self.re[c].copy_from_slice(&o.re[c]);
            self.im[c].copy_from_slice(&o.im[c]);
        }
    }
    /// Power of both channels together.
    pub fn power(&self, out: &mut [f32]) {
        let [lr, rr] = &self.re;
        let [li, ri] = &self.im;
        for k in 0..out.len() {
            out[k] = lr[k] * lr[k] + li[k] * li[k] + rr[k] * rr[k] + ri[k] * ri[k];
        }
    }
}

/// Transform size for this sample rate that lasts as long as `at_48k`
/// samples do at 48 kHz.
pub(crate) fn size_for(sr: f32, at_48k: usize) -> usize {
    let want = at_48k as f32 * sr / 48_000.0;
    (want.log2().round().exp2() as usize).clamp(64, 65_536)
}

/// Sizes of a streaming transform.
#[derive(Clone, Copy)]
pub(crate) struct Shape {
    /// Transform and analysis window.
    pub n: usize,
    /// Synthesis window, at the newest end of the frame; sets the delay.
    pub span: usize,
    /// Samples between frames.
    pub hop: usize,
}

impl Shape {
    /// Plain symmetric Hann frames.
    pub fn even(n: usize, overlap: usize) -> Self {
        Self {
            n,
            span: n,
            hop: n / overlap,
        }
    }
    /// Twice the frequency resolution of an even frame with the same delay.
    pub fn sharp(span: usize, overlap: usize) -> Self {
        Self {
            n: span * 2,
            span,
            hop: span / overlap,
        }
    }

    /// (analysis, synthesis) windows. Their product is a squared Hann of
    /// `span` samples, scaled so overlapping frames add up to one.
    pub fn windows(&self) -> (Vec<f32>, Vec<f32>) {
        let short = hann(self.span);
        let lead = self.n - self.span;
        let slow = 2 * (self.n - self.span / 2);
        let gain = self.hop as f32 / short.iter().map(|w| w * w).sum::<f32>();
        let long = hann(slow);
        let mut back = vec![0.0; self.n];
        let front = (0..self.n)
            .map(|i| {
                let s = if i < lead { 0.0 } else { short[i - lead] };
                let w = if i < slow / 2 { long[i] } else { s };
                back[i] = gain * s * s / w.max(1e-9);
                w
            })
            .collect();
        (front, back)
    }
}

/// `PAIRS` stereo inputs analysed together, one stereo output.
pub(crate) struct Stft<const PAIRS: usize> {
    n: usize,
    hop: usize,
    span: usize,
    /// Frame index that phases refer to.
    origin: usize,
    fft: Fast,
    window: Vec<f32>,
    /// Synthesis window including the overlap gain.
    back: Vec<f32>,
    input: [[Vec<f32>; 2]; PAIRS],
    output: [Vec<f32>; 2],
    pos: usize,
    until: usize,
    re: Vec<f32>,
    im: Vec<f32>,
    spectra: [Spectrum; PAIRS],
}

impl<const PAIRS: usize> Stft<PAIRS> {
    pub fn new(shape: Shape) -> Self {
        let Shape { n, span, hop } = shape;
        let (window, back) = shape.windows();
        let zero = || vec![0.0; n];
        Self {
            n,
            hop,
            span,
            origin: n - span / 2,
            fft: Fast::new(n),
            back,
            window,
            input: std::array::from_fn(|_| [zero(), zero()]),
            output: [zero(), zero()],
            pos: 0,
            until: hop,
            re: zero(),
            im: zero(),
            spectra: std::array::from_fn(|_| Spectrum::new(n / 2 + 1)),
        }
    }

    pub fn bins(&self) -> usize {
        self.n / 2 + 1
    }
    pub fn latency(&self) -> usize {
        self.span - 1
    }

    pub fn reset(&mut self) {
        for v in self.input.iter_mut().flatten().chain(&mut self.output) {
            v.fill(0.0);
        }
        self.pos = 0;
        self.until = self.hop;
    }

    /// The first input as old as the output just returned by `run`, for a
    /// time-aligned dry path.
    pub fn dry(&self) -> [f32; 2] {
        let i = self.playing();
        [self.input[0][0][i], self.input[0][1][i]]
    }

    /// Ring index of the sample `latency()` ago.
    fn playing(&self) -> usize {
        (self.pos + self.n - self.span) & (self.n - 1)
    }

    /// Push one stereo sample per input pair, get one back. Every hop,
    /// `edit` sees the spectra; what it leaves in the first one is played.
    #[inline]
    pub fn run(
        &mut self,
        x: [[f32; 2]; PAIRS],
        edit: impl FnOnce(&mut [Spectrum; PAIRS]),
    ) -> [f32; 2] {
        for (ring, x) in self.input.iter_mut().zip(x) {
            ring[0][self.pos] = x[0];
            ring[1][self.pos] = x[1];
        }
        self.pos = (self.pos + 1) & (self.n - 1);
        self.until -= 1;
        if self.until == 0 {
            self.until = self.hop;
            self.analyse();
            edit(&mut self.spectra);
            self.synthesise();
        }
        let i = self.playing();
        std::array::from_fn(|c| std::mem::take(&mut self.output[c][i]))
    }

    fn analyse(&mut self) {
        let (n, half, turn) = (self.n, self.n / 2, self.n - self.origin);
        for (ring, spec) in self.input.iter().zip(&mut self.spectra) {
            for (ring, out) in ring.iter().zip([&mut self.re, &mut self.im]) {
                // Oldest sample first, rotated to put the origin at zero.
                let (new, old) = ring.split_at(self.pos);
                for (i, (x, w)) in old.iter().chain(new).zip(&self.window).enumerate() {
                    out[(i + turn) & (n - 1)] = x * w;
                }
            }
            self.fft.forward(&mut self.re, &mut self.im);
            let (re, im) = (&self.re, &self.im);
            let [lr, rr] = &mut spec.re;
            let [li, ri] = &mut spec.im;
            for k in 0..=half {
                let m = (n - k) & (n - 1);
                lr[k] = 0.5 * (re[k] + re[m]);
                li[k] = 0.5 * (im[k] - im[m]);
                rr[k] = 0.5 * (im[k] + im[m]);
                ri[k] = 0.5 * (re[m] - re[k]);
            }
        }
    }

    fn synthesise(&mut self) {
        let (n, half, turn) = (self.n, self.n / 2, self.n - self.origin);
        let spec = &self.spectra[0];
        let ([lr, rr], [li, ri]) = (&spec.re, &spec.im);
        for k in 1..half {
            self.re[k] = lr[k] - ri[k];
            self.im[k] = li[k] + rr[k];
            self.re[n - k] = lr[k] + ri[k];
            self.im[n - k] = rr[k] - li[k];
        }
        for k in [0, half] {
            self.re[k] = lr[k];
            self.im[k] = rr[k];
        }
        self.fft.inverse(&mut self.re, &mut self.im);
        for (out, y) in self.output.iter_mut().zip([&self.re, &self.im]) {
            let (new, old) = out.split_at_mut(self.pos);
            let quiet = n - self.span;
            for (i, (o, w)) in old
                .iter_mut()
                .chain(new)
                .zip(&self.back)
                .enumerate()
                .skip(quiet)
            {
                *o += y[(i + turn) & (n - 1)] * w;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::Rng;

    #[test]
    fn untouched_spectra_give_the_input_back() {
        for shape in [Shape::even(512, 4), Shape::sharp(512, 8)] {
            round_trip(shape);
        }
    }

    fn round_trip(shape: Shape) {
        let mut s = Stft::<1>::new(shape);
        let mut rng = Rng::new(5);
        let x: Vec<[f32; 2]> = (0..4000).map(|_| [rng.bipolar(), rng.bipolar()]).collect();
        let mut y = vec![];
        for x in &x {
            y.push(s.run([*x], |_| {}));
            let d = s.dry();
            let last: &[f32; 2] = y.last().unwrap();
            assert!(y.len() < 2000 || (d[0] - last[0]).abs() + (d[1] - last[1]).abs() < 2e-4);
        }
        let lag = s.latency();
        for i in 1500..3000 {
            for c in 0..2 {
                assert!((y[i + lag][c] - x[i][c]).abs() < 1e-4);
            }
        }
    }
}
