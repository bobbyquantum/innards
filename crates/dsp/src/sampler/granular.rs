//! Clouds of short grains from a sample or from live sound.

use std::sync::Arc;

use crate::kernel::{Config, Kernel, KernelDef, MakeCtx, Rng, port};
use crate::math::{exp2, hermite};
use crate::osc::util::{Edge, bi, fin, lane_seed};
use crate::sample::Sample;

pub const DEF: KernelDef = KernelDef {
    kind: "granular",
    title: "Granular",
    group: "sampler",
    doc: "Up to 48 overlapping grains of the sample in its config. `speed` 1 plays through at normal pace whatever the pitch: time-stretching. Config mode 1 granulates the live inputs instead (last 4 seconds; position counts back from now).",
    inputs: &[
        port(
            "trig",
            0.0,
            0.0,
            1.0,
            "returns to `position` and starts a grain",
        ),
        port("gate", 1.0, 0.0, 1.0, "grains are born while above ½"),
        port(
            "note",
            60.0,
            0.0,
            127.0,
            "pitch, relative to the sample's root",
        ),
        port("pitch", 0.0, -24.0, 24.0, "semitones on top"),
        port("position", 0.25, 0.0, 1.0, "place in the sample"),
        port(
            "speed",
            0.0,
            -2.0,
            2.0,
            "drift through the sample: 0 frozen, 1 normal pace",
        ),
        port(
            "spray",
            0.03,
            0.0,
            1.0,
            "random spread of the position, seconds",
        ),
        port("size", 0.12, 0.005, 1.0, "length of a grain, seconds"),
        port("density", 25.0, 0.5, 200.0, "grains per second"),
        port(
            "jitter",
            0.5,
            0.0,
            1.0,
            "0 grains in lockstep (a pitch at high density), 1 scattered",
        ),
        port(
            "pitch spray",
            0.0,
            0.0,
            12.0,
            "random detune per grain, semitones",
        ),
        port(
            "reverse",
            0.0,
            0.0,
            1.0,
            "share of grains that play backwards",
        ),
        port("spread", 0.6, 0.0, 1.0, "stereo scatter"),
        port(
            "shape",
            0.5,
            0.0,
            1.0,
            "0 plucked, 0.5 smooth, 1 swelling backwards",
        ),
        port("in left", 0.0, -1.0, 1.0, "live input (mode 1)"),
        port("in right", 0.0, -1.0, 1.0, "live input (mode 1)"),
        port(
            "freeze",
            0.0,
            0.0,
            1.0,
            "above ½ the live recording holds still",
        ),
    ],
    outputs: &["left", "right", "position"],
    telemetry: "playhead (0..1), then for each grain: position (0..1), pan (−1..1), age (0..1), level",
    make: |c, cfg| Box::new(Granular::new(c, cfg)),
};

const GRAINS: usize = 48;
const LIVE_SECONDS: f32 = 4.0;

#[derive(Clone, Copy)]
struct Grain {
    /// Frames of life left; 0 for a free slot.
    left: u32,
    pos: f64,
    step: f64,
    age: f32,
    aging: f32,
    /// Share of the life spent rising.
    rise: f32,
    gain: [f32; 2],
    pan: f32,
}

const FREE: Grain = Grain {
    left: 0,
    pos: 0.0,
    step: 0.0,
    age: 0.0,
    aging: 0.0,
    rise: 0.5,
    gain: [0.0; 2],
    pan: 0.0,
};

/// Recorded past, as a ring; grains address it by absolute frame number.
struct Live {
    buf: [Vec<f32>; 2],
    now: u64,
}

struct Granular {
    sr: f32,
    seed: u64,
    rng: Rng,
    sample: Option<Arc<Sample>>,
    live: Option<Live>,
    grains: [Grain; GRAINS],
    /// Fraction of a grain interval until the next birth.
    wait: f32,
    /// How far `speed` has carried the playhead, frames.
    drift: f64,
    head: f32,
    trig: Edge,
}

impl Granular {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let seed = lane_seed(c);
        let live = (cfg.mode == 1).then(|| {
            let n = ((LIVE_SECONDS * c.sample_rate) as usize).next_power_of_two();
            Live {
                buf: [vec![0.0; n], vec![0.0; n]],
                now: 0,
            }
        });
        let sample = cfg.sample.as_ref().and_then(|n| c.samples.get(n)).cloned();
        Self {
            sr: c.sample_rate,
            seed,
            rng: Rng::new(seed),
            sample: sample.filter(|s| s.len() > 8 && s.sample_rate > 0.0),
            live,
            grains: [FREE; GRAINS],
            wait: 0.0,
            drift: 0.0,
            head: 0.0,
            trig: Edge::default(),
        }
    }

    /// Length, frame rate and root note of the material.
    fn material(&self) -> Option<(f64, f32, f32)> {
        match (&self.live, &self.sample) {
            (Some(l), _) => Some(((l.buf[0].len() as f64 - 256.0).max(1.0), self.sr, 60.0)),
            (None, Some(s)) => Some((s.len() as f64, s.sample_rate, s.root)),
            _ => None,
        }
    }

    /// Start a grain with the ports as they are at frame `i`.
    fn spawn(&mut self, inp: &[&[f32]], i: usize, (len, rate, root): (f64, f32, f32)) {
        let Some(slot) = self.grains.iter().position(|g| g.left == 0) else {
            return;
        };
        let v = |k: usize, lo: f32, hi: f32| fin(inp[k][i], lo, hi);
        let r = &mut self.rng;
        let life = (v(7, 0.001, 4.0) * self.sr).max(8.0);
        let semis = v(2, 0.0, 127.0) - root + bi(inp[3][i], 96.0) + r.bipolar() * v(10, 0.0, 48.0);
        let speed = exp2(fin(semis / 12.0, -8.0, 5.0)) * rate / self.sr;
        let backwards = r.unit() < v(11, 0.0, 1.0);
        let spray = r.bipolar() * v(6, 0.0, 30.0) * rate;
        let travel = (speed * life) as f64;
        let mut pos = self.head as f64 * len + spray as f64;
        if let Some(l) = &self.live {
            // Position counts back from now, and no grain may outrun the
            // recording or fall off its far end.
            let back = pos.max(travel + 8.0).min(len);
            pos = l.now as f64 - back;
        } else {
            pos = pos.rem_euclid(len);
        }
        if backwards {
            pos += travel;
        }
        let pan = r.bipolar() * v(12, 0.0, 1.0);
        // Loudness of the cloud stays that of the material.
        let overlap = (v(8, 0.01, 2000.0) * life / self.sr).min(GRAINS as f32);
        let g = 1.0 / (0.375 * overlap.max(1.2)).sqrt();
        self.grains[slot] = Grain {
            left: life as u32,
            pos,
            step: if backwards { -speed } else { speed } as f64,
            age: 0.0,
            aging: 1.0 / life,
            rise: 0.02 + 0.96 * v(13, 0.0, 1.0),
            gain: [g * (1.0 - pan).sqrt(), g * (1.0 + pan).sqrt()],
            pan,
        };
    }
}

/// Render `out` frames of a grain; `at` gives four neighbouring frames.
#[inline(always)]
fn render(
    g: &mut Grain,
    stereo: bool,
    l: &mut [f32],
    r: &mut [f32],
    at: impl Fn(usize, i64) -> [f32; 4],
) {
    let n = l.len().min(g.left as usize);
    let (up, down) = (1.0 / g.rise, 1.0 / (1.0 - g.rise));
    // Reading fast: average two points per frame to soften the aliasing.
    let twice = g.step.abs() > 1.3;
    let point = |c: usize, pos: f64| {
        let k = pos.floor();
        let [a, b, cc, d] = at(c, k as i64);
        hermite(a, b, cc, d, (pos - k) as f32)
    };
    let read = |c: usize, pos: f64, half: f64| {
        if twice {
            0.5 * (point(c, pos) + point(c, pos + half))
        } else {
            point(c, pos)
        }
    };
    for i in 0..n {
        let x = if g.age < g.rise {
            g.age * up
        } else {
            (1.0 - g.age) * down
        };
        let x = x.clamp(0.0, 1.0);
        let w = x * x * (3.0 - 2.0 * x);
        let a = read(0, g.pos, 0.5 * g.step);
        let b = if stereo {
            read(1, g.pos, 0.5 * g.step)
        } else {
            a
        };
        l[i] += a * w * g.gain[0];
        r[i] += b * w * g.gain[1];
        g.age += g.aging;
        g.pos += g.step;
    }
    g.left -= n as u32;
}

impl Kernel for Granular {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        let n = out[0].len();
        let (left, rest) = out.split_at_mut(1);
        let (right, position) = rest.split_at_mut(1);
        let (left, right, position) = (&mut *left[0], &mut *right[0], &mut *position[0]);
        left.fill(0.0);
        right.fill(0.0);
        let Some(material) = self.material() else {
            position.fill(0.0);
            return;
        };
        let (len, rate, _) = material;
        let mut born = [(0usize, 0usize); 8];
        let mut births = 0;
        for i in 0..n {
            if let Some(l) = self
                .live
                .as_mut()
                .filter(|_| inp[16][i] <= 0.5 || inp[16][i].is_nan())
            {
                let k = l.now as usize & (l.buf[0].len() - 1);
                l.buf[0][k] = bi(inp[14][i], 16.0);
                l.buf[1][k] = bi(inp[15][i], 16.0);
                l.now += 1;
            }
            let hit = self.trig.rise(inp[0][i]);
            if hit {
                self.drift = 0.0;
                self.wait = 0.0;
            }
            self.drift += (bi(inp[5][i], 64.0) * rate / self.sr) as f64;
            let head = fin(inp[4][i], 0.0, 1.0) as f64 + self.drift / len;
            self.head = (head - head.floor()) as f32;
            position[i] = self.head;
            self.wait -= fin(inp[8][i], 0.01, 2000.0) / self.sr;
            if self.wait <= 0.0 && (inp[1][i] > 0.5 || hit) && births < born.len() {
                let free = self.grains.iter().position(|g| g.left == 0);
                self.spawn(inp, i, material);
                if let Some(slot) = free {
                    born[births] = (slot, i);
                    births += 1;
                }
                let scatter = fin(inp[9][i], 0.0, 1.0);
                self.wait += 1.0 + scatter * self.rng.bipolar();
            }
            self.wait = self.wait.max(0.0);
        }
        let first_frame = |slot: usize| {
            born[..births]
                .iter()
                .find(|(s, _)| *s == slot)
                .map_or(0, |(_, i)| *i)
        };
        for slot in 0..GRAINS {
            let g = &mut self.grains[slot];
            if g.left == 0 {
                continue;
            }
            let from = first_frame(slot);
            let (l, r) = (&mut left[from..], &mut right[from..]);
            if let Some(live) = &self.live {
                let mask = live.buf[0].len() - 1;
                render(g, true, l, r, |c, k| {
                    let b = &live.buf[c];
                    std::array::from_fn(|j| b[(k - 1 + j as i64) as usize & mask])
                });
            } else if let Some(s) = &self.sample {
                let ch = [s.left(), s.right()];
                render(g, s.channels.len() > 1, l, r, |c, k| {
                    let b = ch[c];
                    match usize::try_from(k - 1).ok().and_then(|a| b.get(a..a + 4)) {
                        Some(w) => [w[0], w[1], w[2], w[3]],
                        None => std::array::from_fn(|j| {
                            usize::try_from(k - 1 + j as i64)
                                .ok()
                                .and_then(|i| b.get(i))
                                .copied()
                                .unwrap_or(0.0)
                        }),
                    }
                });
            }
        }
        for v in left.iter_mut().chain(right.iter_mut()) {
            if !v.is_finite() {
                *v = 0.0;
            }
        }
    }

    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        self.grains = [FREE; GRAINS];
        self.wait = 0.0;
        self.drift = 0.0;
        self.head = 0.0;
        self.trig = Edge::default();
        if let Some(l) = &mut self.live {
            l.buf.iter_mut().for_each(|b| b.fill(0.0));
            l.now = 0;
        }
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let Some((head, rest)) = out.split_first_mut() else {
            return 0;
        };
        *head = self.head;
        let len = self.material().map_or(1.0, |m| m.0);
        let now = self.live.as_ref().map(|l| l.now as f64);
        let mut n = 1;
        for (g, o) in self
            .grains
            .iter()
            .filter(|g| g.left > 0)
            .zip(rest.chunks_exact_mut(4))
        {
            let at = now.map_or(g.pos, |now| now - g.pos) / len;
            o.copy_from_slice(&[
                at.clamp(0.0, 1.0) as f32,
                g.pan,
                g.age,
                g.gain[0].max(g.gain[1]),
            ]);
            n += 4;
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SamplePool;
    use crate::osc::measure::*;
    use crate::testkit::*;
    const SR: f32 = 48_000.0;

    fn pool(x: Vec<f32>) -> SamplePool {
        let mut p = SamplePool::default();
        p.insert("s", Arc::new(Sample::mono("s", SR, x)));
        p
    }
    fn cloud(p: &SamplePool, ins: &[(&str, &[f32])], n: usize) -> Vec<Vec<f32>> {
        let cfg = Config {
            sample: Some("s".into()),
            ..Default::default()
        };
        run("granular", make("granular", &cfg, SR, p).as_mut(), ins, n)
    }

    #[test]
    fn keeps_level_and_pitch() {
        let mut r = Rng::new(5);
        let p = pool((0..200_000).map(|_| r.bipolar() * 0.4).collect());
        for (density, size) in [
            (10.0f32, 0.3f32),
            (25.0, 0.12),
            (100.0, 0.05),
            (150.0, 0.25),
        ] {
            let o = cloud(
                &p,
                &[
                    ("density", &[density]),
                    ("size", &[size]),
                    ("spread", &[0.0]),
                    ("spray", &[1.0]),
                ],
                96_000,
            );
            let d = db(rms(&o[0][24_000..]) / (0.4 / 3f32.sqrt()));
            println!(
                "{density}/s x {size} s: {d:+.1} dB against the source, peak {:.2}",
                peak(&o[0])
            );
            assert!(d.abs() < 2.5);
        }
        let p = pool(sine(440.0, 0.4, SR, 200_000));
        for semis in [-12.0f32, 7.0] {
            let o = cloud(&p, &[("pitch", &[semis]), ("size", &[0.3])], 96_000);
            let hz = 440.0 * (semis / 12.0).exp2();
            let (bin, a) = spectrum(&o[0][20_000..], SR);
            let top = a
                .iter()
                .enumerate()
                .max_by(|p, q| p.1.total_cmp(q.1))
                .unwrap()
                .0 as f32
                * bin;
            assert!((top - hz).abs() < 6.0, "{top} vs {hz}");
        }
    }

    #[test]
    fn grains_are_smooth_and_heads_move() {
        let p = pool(sine(100.0, 0.4, SR, 96_000));
        let o = cloud(
            &p,
            &[
                ("speed", &[1.0]),
                ("position", &[0.0]),
                ("density", &[30.0]),
            ],
            48_000,
        );
        assert!(max_step(&o[0]) < 0.04, "{}", max_step(&o[0]));
        assert!((o[2][47_999] - 0.5).abs() < 0.01);
        let cfg = Config {
            sample: Some("s".into()),
            ..Default::default()
        };
        let mut k = make("granular", &cfg, SR, &p);
        run(
            "granular",
            k.as_mut(),
            &[("density", &[200.0]), ("size", &[1.0])],
            48_000,
        );
        let mut t = [0.0; 256];
        // Two hundred grains a second of a second each: every slot is busy.
        assert!(k.telemetry(&mut t) > 45 * 4);
    }

    #[test]
    fn granulates_live_sound_and_freezes() {
        let n = 96_000;
        let x: Vec<f32> = sine(300.0, 0.4, SR, n)
            .iter()
            .enumerate()
            .map(|(i, v)| if i < 48_000 { *v } else { 0.0 })
            .collect();
        let freeze: Vec<f32> = (0..n).map(|i| (i >= 48_000) as u8 as f32).collect();
        let cfg = Config {
            mode: 1,
            ..Default::default()
        };
        let mut k = make("granular", &cfg, SR, &SamplePool::default());
        let o = run(
            "granular",
            k.as_mut(),
            &[
                ("in left", &x),
                ("in right", &x),
                ("freeze", &freeze),
                ("position", &[0.05]),
            ],
            n,
        );
        let l = db(rms(&o[0][60_000..]));
        println!("frozen cloud: {l:.1} dB");
        assert!(l > -20.0);
    }
}
