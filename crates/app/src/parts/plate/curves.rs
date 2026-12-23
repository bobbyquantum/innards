//! The mathematics behind the pictures: automation, filter responses,
//! transfer curves.

use std::f32::consts::{PI, TAU};

use innards_engine::ParamSpec;
use innards_song::Lane;
use innards_song::score::bend;

/// What an automation lane says at a time, as the engine computes it.
pub fn lane_value(l: &Lane, s: &ParamSpec, tick: f64) -> f32 {
    let i = l.points.partition_point(|p| p.tick as f64 <= tick);
    let (a, b) = (i.checked_sub(1).map(|i| l.points[i]), l.points.get(i));
    match (a, b) {
        (Some(a), Some(b)) if !a.hold => {
            let t = ((tick - a.tick as f64) / (b.tick - a.tick).max(1) as f64) as f32;
            let (u, v) = (s.to_unit(a.value), s.to_unit(b.value));
            s.from_unit(u + (v - u) * bend(t, a.bend))
        }
        (Some(a), _) => a.value,
        (None, Some(b)) => b.value,
        (None, None) => s.default,
    }
}

#[derive(Clone, Copy)]
struct Complex(f32, f32);

impl Complex {
    fn times(self, o: Self) -> Self {
        Self(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn plus(self, k: f32) -> Self {
        Self(self.0 + k, self.1)
    }
    fn abs(self) -> f32 {
        self.0.hypot(self.1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pass {
    Low,
    Band,
    High,
    Notch,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Four poles with feedback around them.
    Ladder(Pass),
    /// Two poles.
    Clean(Pass),
    Comb,
    Vowel,
}

/// Gain in dB of a filter at `hz`.
pub fn response(shape: Shape, cutoff: f32, resonance: f32, hz: f32) -> f32 {
    let x = hz / cutoff.max(1.0);
    let res = resonance.clamp(0.0, 1.2);
    let gain = match shape {
        Shape::Ladder(pass) => {
            let k = 3.98 * res.min(1.0);
            let s = Complex(1.0, x);
            let s2 = s.times(s);
            let below = s2.times(s2).plus(k).abs().max(1e-4);
            // The bass that resonance takes is partly given back.
            let made = 1.0 + 0.6 * k;
            match pass {
                Pass::Low => made / below,
                Pass::Band => 4.0 * x * x / below,
                Pass::High => x.powi(4) / below,
                Pass::Notch => (1.0 - 4.0 * x * x / below).abs().max(0.02),
            }
        }
        Shape::Clean(pass) => {
            let k = 2.0 - 1.96 * res.min(1.0);
            let below = Complex(1.0 - x * x, k * x).abs().max(1e-4);
            match pass {
                Pass::Low => 1.0 / below,
                Pass::Band => k.max(0.3) * x / below,
                Pass::High => x * x / below,
                Pass::Notch => (1.0 - x * x).abs().max(0.01) / below,
            }
        }
        Shape::Comb => {
            let fb = (0.96 * res).min(0.97);
            let w = TAU * x;
            1.0 / Complex(1.0 - fb * w.cos(), fb * w.sin()).abs().max(0.03)
        }
        Shape::Vowel => {
            let formants = vowel(0.8 * (cutoff / 150.0).max(1.0).log2());
            let q = 5.0 + 12.0 * res;
            let sum: f32 = formants
                .iter()
                .zip([1.0, 0.6, 0.35])
                .map(|(f, a)| {
                    let x = hz / f;
                    a * x / Complex((1.0 - x * x) * q, x).abs().max(1e-3)
                })
                .sum();
            sum * 1.6
        }
    };
    20.0 * gain.max(1e-4).log10()
}

/// First three formants of a, e, i, o, u and what lies between.
fn vowel(v: f32) -> [f32; 3] {
    const TABLE: [[f32; 3]; 5] =
        [[800.0, 1150.0, 2900.0], [400.0, 1700.0, 2600.0], [270.0, 2300.0, 3000.0], [450.0, 800.0, 2830.0], [325.0, 700.0, 2530.0]];
    let v = v.clamp(0.0, 4.0);
    let i = (v as usize).min(3);
    let t = v - i as f32;
    std::array::from_fn(|k| TABLE[i][k] * (TABLE[i + 1][k] / TABLE[i][k]).powf(t))
}

/// Static curves of the dynamics chips: level in → level out, in dB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transfer {
    Compress { threshold: f32, ratio: f32, knee: f32 },
    /// Pushed by `gain` against a ceiling.
    Limit { gain: f32, ceiling: f32 },
    Clip { gain: f32, ceiling: f32, soft: f32 },
    Gate { threshold: f32, ratio: f32, range: f32 },
}

impl Transfer {
    pub fn out(&self, x: f32) -> f32 {
        match *self {
            Transfer::Compress { threshold, ratio, knee } => {
                let over = x - threshold;
                let slope = 1.0 / ratio.max(1.0) - 1.0;
                if 2.0 * over <= -knee {
                    x
                } else if 2.0 * over < knee {
                    x + slope * (over + knee * 0.5).powi(2) / (2.0 * knee.max(1e-3))
                } else {
                    x + slope * over
                }
            }
            Transfer::Limit { gain, ceiling } => (x + gain).min(ceiling),
            Transfer::Clip { gain, ceiling, soft } => {
                let y = x + gain - ceiling;
                // From a hard corner to a long bend.
                let bend = 0.5 + 11.5 * soft.clamp(0.0, 1.0);
                ceiling - bend * (1.0 + (-y / bend).exp()).ln().max(0.0)
            }
            Transfer::Gate { threshold, ratio, range } => {
                let under = (threshold - x).max(0.0);
                x - (under * (ratio.max(1.0) - 1.0)).min(range)
            }
        }
    }
}

/// Shape of a duck: gain over one interval.
pub fn duck(phase: f32, depth: f32, length: f32, curve: f32) -> f32 {
    let t = (phase / length.max(0.02)).min(1.0);
    let t = bend(t, curve);
    1.0 - depth * (0.5 + 0.5 * (PI * t).cos())
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_song::{Point, Target};

    #[test]
    fn lanes_match_their_points() {
        let s = ParamSpec::new("cutoff", 100.0, 20.0, 20_000.0).log();
        let mut l = Lane { target: Target::Gain, points: vec![Point::new(0.0, 20.0), Point::new(2.0, 20_000.0)], off: false };
        let mid = l.points[1].tick as f64 / 2.0;
        assert!((lane_value(&l, &s, mid) - 632.5).abs() < 1.0);
        assert_eq!(lane_value(&l, &s, 1e9), 20_000.0);
        l.points[0].hold = true;
        assert_eq!(lane_value(&l, &s, mid), 20.0);
    }

    #[test]
    fn filters_pass_what_they_should() {
        let low = |hz| response(Shape::Ladder(Pass::Low), 1000.0, 0.0, hz);
        assert!(low(50.0).abs() < 0.5 && low(8000.0) < -40.0);
        let ring = response(Shape::Ladder(Pass::Low), 1000.0, 0.95, 1000.0);
        assert!(ring > 12.0, "{ring}");
        assert!(response(Shape::Clean(Pass::Notch), 1000.0, 0.5, 1000.0) < -30.0);
        assert!(response(Shape::Clean(Pass::High), 1000.0, 0.2, 60.0) < -40.0);
    }

    #[test]
    fn transfer_curves_bend_where_they_should() {
        let c = Transfer::Compress { threshold: -20.0, ratio: 4.0, knee: 0.0 };
        assert_eq!((c.out(-40.0), c.out(0.0)), (-40.0, -15.0));
        let g = Transfer::Gate { threshold: -40.0, ratio: 20.0, range: 60.0 };
        assert_eq!((g.out(-30.0), g.out(-60.0)), (-30.0, -120.0));
        let l = Transfer::Clip { gain: 12.0, ceiling: -1.0, soft: 0.0 };
        assert!((l.out(0.0) + 1.0).abs() < 0.1 && (l.out(-40.0) + 28.0).abs() < 0.1);
    }
}
