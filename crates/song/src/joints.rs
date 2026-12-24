//! What keeps the sound in one piece: delays that line tracks up with each
//! other, and the mending of steps where a wave is cut.

pub(crate) type Stereo = [Vec<f32>; 2];

/// Holds a signal back by a fixed number of samples.
pub(crate) struct Delay {
    ring: Stereo,
    /// The oldest sample.
    at: usize,
}

impl Delay {
    pub fn new(samples: usize) -> Self {
        Self { ring: [vec![0.0; samples], vec![0.0; samples]], at: 0 }
    }

    pub fn len(&self) -> usize {
        self.ring[0].len()
    }

    /// Calls `f` with channel, frame and the late sample.
    pub fn run(&mut self, src: &Stereo, frames: usize, mut f: impl FnMut(usize, usize, f32)) {
        let len = self.len();
        for (c, (ring, src)) in self.ring.iter_mut().zip(src).enumerate() {
            if len == 0 {
                src[..frames].iter().enumerate().for_each(|(i, x)| f(c, i, *x));
                continue;
            }
            let mut at = self.at;
            for (i, x) in src[..frames].iter().enumerate() {
                f(c, i, std::mem::replace(&mut ring[at], *x));
                at = if at + 1 == len { 0 } else { at + 1 };
            }
        }
        if len > 0 {
            self.at = (self.at + frames) % len;
        }
    }

    /// Go on with what `old` holds. Returns whether it is all of it.
    pub fn adopt(&mut self, old: &mut Delay) -> bool {
        let (new, was) = (self.len(), old.len());
        if new == was {
            std::mem::swap(self, old);
            return true;
        }
        let keep = new.min(was);
        for (to, from) in self.ring.iter_mut().zip(&old.ring) {
            for i in 0..keep {
                to[new - keep + i] = from[(old.at + was - keep + i) % was];
            }
        }
        self.at = 0;
        false
    }
}

/// Is the wave cut here?
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Cut {
    No,
    /// Something was changed that may have cut it.
    Maybe,
    Yes,
}

/// Takes the step out of a wave where it was cut, and gives it back over a
/// few milliseconds: that is heard as an end and not as a click. What begins
/// there keeps its attack.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Mend {
    /// Per channel, the last two samples.
    last: [[f32; 2]; 2],
    step: [f32; 2],
    /// 1 at the cut, 0 when all is given back.
    left: [f32; 2],
}

const MEND_SECONDS: f32 = 0.005;

impl Mend {
    /// Nothing was heard and nothing is left to give back.
    pub fn rests(&self) -> bool {
        self.last == [[0.0; 2]; 2] && self.left == [0.0; 2]
    }

    /// Is there nothing left to give back?
    pub fn idle(&self) -> bool {
        self.left == [0.0; 2]
    }

    /// The next piece of the wave is whole.
    pub fn see(&mut self, x: &[f32], c: usize) {
        match x {
            [.., b, a] => self.last[c] = [*b, *a],
            [x] => self.last[c] = [self.last[c][1], *x],
            [] => {}
        }
    }

    /// The next piece of the wave, cut at its start or not.
    pub fn run(&mut self, x: &mut [f32], c: usize, cut: Cut, sr: f32) {
        let Some(first) = x.first() else { return };
        let [b, a] = self.last[c];
        if cut != Cut::No {
            // Where the wave was heading, in place of where it is.
            let step = a + (a - b) - first;
            let kink = |w: &[f32]| (w[2] - 2.0 * w[1] + w[0]).abs();
            if cut == Cut::Yes || step.abs() > 1e-4 + 2.0 * x.windows(3).map(kink).fold(0.0, f32::max) {
                (self.step[c], self.left[c]) = (step, if step == 0.0 { 0.0 } else { 1.0 });
            }
        }
        let fall = 1.0 / (MEND_SECONDS * sr);
        if self.left[c] > 0.0 {
            for x in &mut *x {
                let t = self.left[c];
                *x += self.step[c] * t * t * (3.0 - 2.0 * t);
                self.left[c] = (t - fall).max(0.0);
            }
        }
        self.see(x, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delay_goes_on_in_one_of_another_length() {
        let feed = |d: &mut Delay, x: std::ops::Range<usize>| {
            let x: Vec<f32> = x.map(|i| i as f32).collect();
            let mut out = Vec::new();
            d.run(&[x.clone(), x.clone()], x.len(), |c, _, y| if c == 0 { out.push(y) });
            out
        };
        for (old, new, want) in [(5, 5, [15.0, 16.0, 17.0]), (5, 3, [17.0, 18.0, 19.0]), (3, 5, [0.0, 0.0, 17.0]), (0, 2, [0.0, 0.0, 20.0])] {
            let (mut a, mut b) = (Delay::new(old), Delay::new(new));
            assert_eq!(*feed(&mut a, 1..20).last().unwrap(), (19 - old) as f32);
            b.adopt(&mut a);
            assert_eq!(feed(&mut b, 20..23), want, "{old} {new}");
        }
    }

    #[test]
    fn a_cut_wave_ends_without_a_step() {
        let sine = |i: usize| (i as f32 * 0.03).sin() * 0.5;
        let steepest = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        for (from, cut) in [(1000, Cut::Yes), (1000, Cut::Maybe), (100, Cut::Maybe)] {
            let mut x: Vec<f32> = (0..100).map(sine).collect();
            // It goes on elsewhere, nowhere, or here after all.
            for next in [(0..600).map(|i| sine(from + i)).collect::<Vec<_>>(), vec![0.0; 600]] {
                let mut m = Mend::default();
                m.run(&mut x, 0, Cut::No, 48_000.0);
                let mut y = next.clone();
                m.run(&mut y, 0, cut, 48_000.0);
                let all: Vec<f32> = x.iter().chain(&y).copied().collect();
                assert!(steepest(&all) < 0.03, "{}", steepest(&all));
                assert_eq!(y[300..], next[300..]);
                if from == 100 && next[1] != 0.0 {
                    assert_eq!(y, next);
                }
            }
        }
    }
}
