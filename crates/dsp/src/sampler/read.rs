//! Band-limited reading of samples at any speed.
//!
//! Polyphase windowed sincs, one set per quarter octave of upward pitch
//! shift: the faster a sample is read, the longer and duller the kernel, so
//! transposing up doesn't fold the top of the spectrum back down.

use std::sync::OnceLock;

use crate::osc::blep::windowed_sinc;
use crate::sample::Sample;
use crate::simd::F4;

const PHASES: usize = 128;
const SETS: usize = 13;
const MAX_TAPS: usize = 128;

struct Kernels {
    taps: usize,
    /// (PHASES + 1) rows of `taps`.
    rows: Vec<f32>,
}

fn kernels() -> &'static [Kernels; SETS] {
    static T: OnceLock<[Kernels; SETS]> = OnceLock::new();
    T.get_or_init(|| {
        std::array::from_fn(|k| {
            let stretch = (k as f64 / 4.0).exp2();
            let taps = ((16.0 * stretch / 8.0).round() as usize * 8).min(MAX_TAPS);
            let half = taps as f64 / 2.0;
            let mut rows = Vec::with_capacity((PHASES + 1) * taps);
            for p in 0..=PHASES {
                let x = p as f64 / PHASES as f64;
                let row: Vec<f64> = (0..taps)
                    .map(|i| windowed_sinc(i as f64 - (half - 1.0) - x, half, 0.46 / stretch, 7.5))
                    .collect();
                let sum: f64 = row.iter().sum();
                rows.extend(row.iter().map(|v| (v / sum) as f32));
            }
            Kernels { taps, rows }
        })
    })
}

/// Region that repeats, in frames of the direction of play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Loop {
    pub from: f64,
    pub to: f64,
    /// Length of the crossfade before `to`, frames. 0 splices directly.
    pub fade: f64,
    /// There is nothing before `from` to fade over to: the beginning turned
    /// around stands in for it.
    pub mirror: bool,
    /// Went round already: what comes before `from` is the end of the loop.
    pub wrapped: bool,
}

/// Seconds of crossfade that hide a splice well enough.
const HIDES: f64 = 0.005;

impl Loop {
    /// Go round between two frames with a crossfade of `wanted` frames, where
    /// `before` frames of sound lead up to `from`. The loop never gets longer
    /// or shorter for it, or it would drift against the song.
    pub fn new(s: &Sample, rev: bool, (from, to): (f64, f64), before: f64, wanted: f64) -> Self {
        let real = wanted.min(before).min(0.5 * (to - from)).max(0.0);
        // Loops that were made as loops go round as they are.
        let made = s.loop_points.is_some() || s.bpm.is_some();
        let mirror = !made && real < wanted.min(HIDES * s.sample_rate as f64) && !fits(s, rev, from, to);
        let fade = if mirror { wanted.min(0.5 * (to - from)) } else { real };
        Self { from, to, fade, mirror, wrapped: false }
    }
}

/// Whether the wave goes on at `from` where it stops at `to`: the jump is no
/// bigger than the steps around it.
fn fits(s: &Sample, rev: bool, from: f64, to: f64) -> bool {
    let (from, to, last) = (from as usize, to as usize, s.len().saturating_sub(1));
    s.channels.iter().all(|c| {
        let at = |i: usize| c.get(if rev { last.saturating_sub(i) } else { i }).copied().unwrap_or(0.0);
        let step = |i: usize| (at(i + 1) - at(i)).abs();
        let around = (0..8).flat_map(|i| [step(from + i), step((to + i).saturating_sub(10))]).fold(0.0, f32::max);
        (at(from) - at(to.saturating_sub(1))).abs() <= 2.0 * around + 1e-4
    })
}

/// Reads one sample. Copy it freely; the tables are shared.
#[derive(Clone, Copy)]
pub(crate) struct Reader {
    sets: &'static [Kernels; SETS],
}

impl Reader {
    pub fn new() -> Self {
        Self { sets: kernels() }
    }

    /// Left and right at position `pos` of `s` (backwards from the end if
    /// `rev`), for a speed of `octaves` above one frame per frame.
    #[inline]
    pub fn read(
        &self,
        s: &Sample,
        rev: bool,
        pos: f64,
        octaves: f32,
        lp: Option<Loop>,
    ) -> (f32, f32) {
        // A little aliasing above 19 kHz buys a brighter top.
        let k = (4.0 * octaves - 0.35)
            .ceil()
            .max(0.0)
            .min((SETS - 1) as f32) as usize;
        let set = &self.sets[k];
        match lp {
            Some(l) if l.fade >= 1.0 && pos > l.to - l.fade => {
                let g = ((pos - (l.to - l.fade)) / l.fade).min(1.0) as f32;
                let a = self.at(set, s, rev, pos, None);
                let b = if l.mirror {
                    self.at(set, s, rev, l.from + (l.to - pos).abs(), Some(Loop { wrapped: true, ..l }))
                } else {
                    self.at(set, s, rev, pos - (l.to - l.from), None)
                };
                (a.0 + (b.0 - a.0) * g, a.1 + (b.1 - a.1) * g)
            }
            Some(l) if l.fade < 1.0 || l.mirror => self.at(set, s, rev, pos, Some(l)),
            _ => self.at(set, s, rev, pos, None),
        }
    }

    #[inline]
    fn at(&self, set: &Kernels, s: &Sample, rev: bool, pos: f64, wrap: Option<Loop>) -> (f32, f32) {
        let n = set.taps;
        let whole = pos.floor();
        let x = (pos - whole) as f32 * PHASES as f32;
        let p = (x as usize).min(PHASES - 1);
        let f = x - p as f32;
        let (a, b) = set.rows[p * n..(p + 2) * n].split_at(n);
        let first = whole as i64 - (n as i64 / 2 - 1);
        let len = s.len() as i64;
        let (left, right) = (s.left(), s.right());
        let stereo = s.channels.len() > 1;
        let inside = first >= 0 && first + n as i64 <= len;
        let clear =
            wrap.is_none_or(|l| ((first + n as i64) as f64) < l.to && first as f64 >= l.from);
        if inside && clear && !rev {
            let r = first as usize..first as usize + n;
            if !stereo {
                let [y] = dot([&left[r]], a, b, f);
                return (y, y);
            }
            let [l, r] = dot([&left[r.clone()], &right[r]], a, b, f);
            return (l, r);
        }
        // Edges, reversed play and tight loops: collect the frames first.
        let index = |i: usize| {
            let mut v = first + i as i64;
            if let Some(l) = wrap {
                let (from, size) = (l.from as i64, (l.to as i64 - l.from as i64).max(1));
                // Before the loop is first reached, the attack is real.
                let early = l.wrapped && v < from;
                if early && l.mirror {
                    v = 2 * from - v;
                } else if early || v >= l.to as i64 {
                    v = from + (v - from).rem_euclid(size);
                }
            }
            if rev { len - 1 - v } else { v }
        };
        let mut t = [0.0f32; MAX_TAPS];
        let mut gather = |c: &[f32]| {
            for (i, t) in t[..n].iter_mut().enumerate() {
                *t = usize::try_from(index(i))
                    .ok()
                    .and_then(|i| c.get(i))
                    .copied()
                    .unwrap_or(0.0);
            }
            let [y] = dot([&t[..n]], a, b, f);
            y
        };
        let l = gather(left);
        (l, if stereo { gather(right) } else { l })
    }
}

/// Σ x·(a + (b−a)·f) for one or two signals, in lanes of eight.
#[inline(always)]
fn dot<const N: usize>(x: [&[f32]; N], a: &[f32], b: &[f32], f: f32) -> [f32; N] {
    let f = F4::splat(f);
    let mut sum = [[F4::ZERO; 2]; N];
    for (i, (a, b)) in a.chunks_exact(8).zip(b.chunks_exact(8)).enumerate() {
        for j in 0..2 {
            let (a, b) = (F4::load(&a[4 * j..]), F4::load(&b[4 * j..]));
            let k = a + (b - a) * f;
            for (sum, x) in sum.iter_mut().zip(&x) {
                sum[j] += F4::load(&x[8 * i + 4 * j..]) * k;
            }
        }
    }
    let mut y = [0.0; N];
    for (y, s) in y.iter_mut().zip(sum) {
        let total = (s[0] + s[1]).sum();
        *y = if total.is_finite() { total } else { 0.0 };
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osc::measure::*;
    use crate::testkit::*;
    const SR: f32 = 48_000.0;

    fn shifted(x: Vec<f32>, octaves: f32) -> Vec<f32> {
        let s = Sample::mono("x", SR, x);
        let r = Reader::new();
        let step = octaves.exp2() as f64;
        let n = ((s.len() as f64 - 200.0) / step) as usize;
        (0..n)
            .map(|i| r.read(&s, false, 100.0 + i as f64 * step, octaves, None).0)
            .collect()
    }

    #[test]
    fn transposes_cleanly() {
        for (semis, limit) in [
            (-12.0f32, -65.0f32),
            (-7.0, -65.0),
            (3.0, -65.0),
            (12.0, -65.0),
            (24.0, -65.0),
            (36.0, -60.0),
        ] {
            // Partials all the way up, so whatever aliases shows.
            let hz = 997.0f32;
            let mut x = vec![0.0f32; 400_000];
            // (Going down, the top kilohertzes meet their own images.)
            for h in 1..=if semis < 0.0 { 15 } else { 23 } {
                sine(hz * h as f32, 0.04, SR, x.len())
                    .iter()
                    .zip(&mut x)
                    .for_each(|(s, x)| *x += s);
            }
            let y = shifted(x, semis / 12.0);
            let f = hz * (semis / 12.0).exp2();
            let a = alias_db(&y[..y.len().min(65_536)], f, SR);
            let near = |hz: f32| db(tone(&y, f * (hz / f).round().max(1.0), SR) / 0.04);
            println!(
                "{semis:+}: aliases {a:.0} dB, response near 7k {:.1}, 12k {:.1}, 15k {:.1} dB",
                near(7000.0),
                near(12_000.0),
                near(15_000.0)
            );
            assert!(a < limit, "{semis}: {a}");
        }
    }
}
