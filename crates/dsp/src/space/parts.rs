//! Pieces shared by the reverbs, on top of the general effect parts.

pub(crate) use crate::time::parts::*;
use crate::math::clean;

/// Turns a click into a short burst of noise-like echoes: four allpasses per
/// side, of slightly different lengths left and right.
pub(crate) struct Diffuser {
    stages: [[Allpass; 4]; 2],
}

impl Diffuser {
    pub fn new(seconds: [f32; 4], sr: f32) -> Self {
        let side = |stretch: f32| seconds.map(|s| Allpass::new(s * stretch, sr));
        Self {
            stages: [side(1.0), side(1.071)],
        }
    }
    /// `g` is the allpass coefficient, 0 (off) to about 0.75.
    #[inline(always)]
    pub fn tick(&mut self, x: Frame, g: f32) -> Frame {
        let mut y = x;
        for (y, side) in y.iter_mut().zip(&mut self.stages) {
            for (i, a) in side.iter_mut().enumerate() {
                *y = a.tick(*y, if i < 2 { g } else { 0.85 * g });
            }
        }
        y
    }
    /// [`Self::tick`] for up to a period of frames, in place.
    pub fn run(&mut self, x: &mut [Frame], g: impl Fn(usize) -> f32) {
        let m = x.len();
        let g: [f32; PERIOD] = std::array::from_fn(g);
        let g2 = g.map(|g| 0.85 * g);
        for (c, side) in self.stages.iter_mut().enumerate() {
            let mut y = [0.0f32; PERIOD];
            y.iter_mut().zip(&*x).for_each(|(y, x)| *y = x[c]);
            for (i, a) in side.iter_mut().enumerate() {
                a.run(&mut y[..m], if i < 2 { &g } else { &g2 });
            }
            x.iter_mut().zip(&y).for_each(|(x, y)| x[c] = *y);
        }
    }
    pub fn clear(&mut self) {
        self.stages.iter_mut().flatten().for_each(Allpass::clear);
    }
}

/// Constant-power gains for a pan of -1..1.
pub(crate) fn seat(pan: f32) -> Frame {
    let p = 0.125 + 0.125 * pan.clamp(-1.0, 1.0);
    [crate::math::sin2pi(0.25 - p), crate::math::sin2pi(p)]
}

/// Damping knob (0..1) to the decay of the highs relative to the mids.
pub(crate) fn damping(amount: f32) -> f32 {
    crate::math::exp2(-3.6 * amount)
}

/// A chain of first-order allpasses: passes every frequency at full level
/// but not at the same time. With positive `a` the highs arrive last (coil
/// springs), with negative `a` the lows do (bending waves in a steel plate).
/// Lanes are independent signals processed side by side.
pub(crate) struct Chirp<const LANES: usize> {
    state: Vec<[f32; LANES]>,
}

impl<const LANES: usize> Chirp<LANES> {
    pub fn new(stages: usize) -> Self {
        Self {
            state: vec![[0.0; LANES]; stages],
        }
    }
    #[inline(always)]
    pub fn tick(&mut self, mut x: [f32; LANES], a: f32) -> [f32; LANES] {
        for s in &mut self.state {
            for i in 0..LANES {
                let y = a * x[i] + s[i];
                s[i] = clean(x[i] - a * y);
                x[i] = y;
            }
        }
        x
    }
    /// Delay in samples at a frequency given in cycles per sample.
    pub fn delay(&self, a: f32, cycles: f32) -> f32 {
        let c = (std::f32::consts::TAU * cycles).cos();
        self.state.len() as f32 * (1.0 - a * a) / (1.0 + 2.0 * a * c + a * a)
    }
    pub fn clear(&mut self) {
        self.state.fill([0.0; LANES]);
    }
}
