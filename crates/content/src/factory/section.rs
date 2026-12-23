//! Singers and players as sums of partials: exact pitch, spectra that follow
//! resonances, and sustained parts that repeat without a seam because every
//! motion in them fits the loop a whole number of times.

use innards_dsp::{Rng, Sample, math};

use super::offline::*;

/// What a tone function gets to know about one partial.
#[derive(Clone, Copy)]
pub struct Partial {
    pub hz: f32,
    /// Number of the harmonic, from 1.
    pub h: f32,
    /// How hard this player plays right now, 0..1.
    pub level: f32,
    /// Size of the body or vocal tract, about 1.
    pub size: f32,
    /// Seconds since the start.
    pub t: f32,
}

#[derive(Clone, Copy)]
pub struct Section {
    pub players: usize,
    /// Half the width of the tuning spread in cents.
    pub detune: f32,
    /// Rate in Hz, depth in cents.
    pub vibrato: (f32, f32),
    /// Slow wandering of the pitch, cents.
    pub wander: f32,
    /// Cents below the note at the very start.
    pub scoop: f32,
    /// Amplitude of a partial.
    pub tone: fn(Partial) -> f32,
    /// Breath or bow noise: level and spectrum.
    pub air: f32,
    pub air_tone: &'static [(f32, f32)],
    pub width: f32,
    /// Partials above this many Hz are left out: nobody misses them, and they
    /// cost as much as the others.
    pub top: f32,
}

/// Loudness of held notes, dB.
pub const HELD: f32 = -12.0;

/// Frames between two looks at the tone function.
const STEP: usize = 128;

/// A slow random curve in −1..1 made of whole cycles of `period` seconds.
fn drift(rng: &mut Rng, period: f32, rates: std::ops::Range<u32>) -> impl Fn(f32) -> f32 + use<> {
    let parts: Vec<(f32, f32, f32)> = rates.map(|k| (k as f32 / period, rng.unit(), 0.4 + 0.6 * rng.unit())).collect();
    let sum: f32 = parts.iter().map(|p| p.2).sum::<f32>().max(1e-6);
    move |t| parts.iter().map(|(hz, ph, a)| a * math::sin2pi((hz * t + ph).fract())).sum::<f32>() / sum
}

impl Section {
    /// `n` frames at `hz`. `level` is the dynamic over time. With `period`
    /// (frames) everything but the level repeats exactly after it.
    pub fn play(&self, hz: f32, n: usize, period: Option<usize>, level: impl Fn(f32) -> f32, seed: u64) -> Stereo {
        self.play_bent(hz, n, period, level, |_| 0.0, seed)
    }

    /// … with the pitch following `bend(t)` in semitones.
    pub fn play_bent(
        &self,
        hz: f32,
        n: usize,
        period: Option<usize>,
        level: impl Fn(f32) -> f32,
        bend: impl Fn(f32) -> f32,
        seed: u64,
    ) -> Stereo {
        let mut rng = Rng::new(seed);
        let cycle = period.map_or(4.0, |p| p as f32 / SR);
        let whole = |v: f64| if period.is_some() { (v * cycle as f64).round() / cycle as f64 } else { v };
        let mut out = Stereo::new(n);
        let points = n / STEP + 2;
        let share = 1.0 / (self.players as f32).sqrt();
        for p in 0..self.players {
            let place = if self.players > 1 { 2.0 * p as f32 / (self.players - 1) as f32 - 1.0 } else { 0.0 };
            let off = self.detune * (0.75 * place * if p % 2 == 0 { 1.0 } else { -1.0 } + 0.25 * rng.bipolar());
            let f = whole(hz as f64 * (off as f64 / 1200.0).exp2());
            let rate = whole((self.vibrato.0 * (1.0 + 0.12 * rng.bipolar())) as f64) as f32;
            let (depth, start) = (self.vibrato.1 * (0.7 + 0.6 * rng.unit()), rng.unit());
            let (wander, breathe) = (drift(&mut rng, cycle, 1..6), drift(&mut rng, cycle, 1..8));
            let size = 1.0 + 0.06 * rng.bipolar();
            let late = if self.players > 1 { 0.03 * rng.unit() } else { 0.0 };

            // Pitch: exact mean, so that the phase closes after a period.
            let mut phase = Vec::with_capacity(points * STEP);
            let mut turn = rng.unit() as f64;
            let mut step = 0.0;
            // The pitch at every look, so that vibrato moves partials
            // through the resonances.
            let mut now = Vec::with_capacity(points);
            for i in 0..points * STEP {
                let t = at(i);
                if i % 16 == 0 {
                    let swing = math::sin2pi((rate * t + start).fract()) * depth * (t / 0.5).min(1.0);
                    let cents = swing + self.wander * wander(t) - self.scoop * (-t / 0.035).exp() + 100.0 * bend(t);
                    let hz = f * (cents as f64 / 1200.0).exp2();
                    step = hz / SR as f64;
                    if i % STEP == 0 {
                        now.push(hz as f32);
                    }
                }
                phase.push(turn as f32);
                turn = (turn + step).fract();
            }
            if let Some(period) = period {
                // Vibrato in cents is not quite symmetric in Hz: spread the
                // little that is missing evenly over the period.
                close(&mut phase, period, n);
            }
            let look: Vec<(f32, f32)> = (0..points)
                .map(|k| {
                    let t = at(k * STEP);
                    let l = level((t - late).max(0.0)) * (1.0 + 0.1 * breathe(t));
                    (t, l.clamp(0.0, 1.2))
                })
                .collect();
            let (mut one, mut most) = (vec![0.0f32; phase.len()], 0.0f32);
            let top = (self.top / hz) as usize;
            let pan = place * self.width;
            let (gl, gr) = (share * (1.0 - pan.max(0.0) * 0.7), share * (1.0 + pan.min(0.0) * 0.7));
            for h in 1..=top.min(110) {
                let start = rng.unit();
                let gains: Vec<f32> = look
                    .iter()
                    .zip(&now)
                    .map(|((t, l), f)| (self.tone)(Partial { hz: f * h as f32, h: h as f32, level: *l, size, t: *t }) * l.min(1.0))
                    .collect();
                let loudest = gains.iter().fold(0.0f32, |m, g| m.max(*g));
                most = most.max(loudest);
                if loudest < 2e-4 * most {
                    continue;
                }
                for ((ph, o), w) in phase.chunks_exact(STEP).zip(one.chunks_exact_mut(STEP)).zip(gains.windows(2)) {
                    let slope = (w[1] - w[0]) / STEP as f32;
                    let mut a = [0.0f32; STEP];
                    for (j, a) in a.iter_mut().enumerate() {
                        *a = w[0] + slope * j as f32;
                    }
                    for j in 0..STEP {
                        o[j] += a[j] * math::sin2pi(ph[j] * h as f32 + start);
                    }
                }
            }
            add(&mut out.l, &one, gl);
            add(&mut out.r, &one, gr);
        }
        if self.air > 0.0 {
            for (side, s) in [(&mut out.l, 11u64), (&mut out.r, 12)] {
                let noise = steady_noise(n, period, self.air_tone, seed ^ s);
                for (i, (o, v)) in side.iter_mut().zip(&noise).enumerate() {
                    *o += v * self.air * level(at(i));
                }
            }
        }
        out
    }

    /// A held note ready for a sampler: 0.75 s in which it settles, then a
    /// loop of about `seconds`.
    pub fn held(&self, name: &str, note: f32, seconds: f32, level: impl Fn(f32) -> f32, seed: u64, desk: impl Fn(&mut Stereo)) -> Sample {
        let hz = math::note_to_hz(note);
        let cycles = (seconds * hz).round();
        let period = (cycles * SR / hz).round() as usize;
        let from = frames(0.75);
        let mut x = self.play(hz, from + period, Some(period), level, seed);
        desk(&mut x);
        x.filter(Filter::High, 20.0, 0.7);
        // Whatever is left of a difference at the seam fades across.
        let blend = frames(0.05).min(from);
        x.each(|c| {
            for i in 0..blend {
                let g = (i + 1) as f32 / blend as f32;
                let (a, b) = (from + period - blend + i, from - blend + i);
                c[a] += (c[b] - c[a]) * g;
            }
            for (i, v) in c.iter_mut().take(32).enumerate() {
                *v *= i as f32 / 32.0;
            }
        });
        let mut s = matched(sample(name, x), HELD);
        s.root = note;
        s.loop_points = Some((from, from + period));
        s
    }
}

/// Make the phase advance a whole number of cycles per period.
fn close(phase: &mut [f32], period: usize, n: usize) {
    if n <= period {
        return;
    }
    let settled = n - period - 1;
    let gap = phase[settled + period] - phase[settled];
    let gap = gap - gap.round();
    for (i, p) in phase.iter_mut().enumerate() {
        *p = (*p as f64 - gap as f64 * i as f64 / period as f64).rem_euclid(1.0) as f32;
    }
}

/// Noise with a spectrum that repeats after `period` frames without a seam.
pub fn steady_noise(n: usize, period: Option<usize>, tone: &[(f32, f32)], seed: u64) -> Vec<f32> {
    let Some(period) = period else {
        let mut x = hiss(n, tone, seed);
        x.truncate(n);
        return x;
    };
    let over = frames(0.25).min(period / 2);
    let src = hiss(period + over, tone, seed);
    let mut one = src[over..over + period].to_vec();
    for (i, early) in src.iter().enumerate().take(over) {
        // Two unrelated noises keep their level at equal power.
        let (s, c) = (0.25 * i as f32 / over as f32, 0.25 * i as f32 / over as f32 + 0.25);
        let k = period - over + i;
        one[k] = one[k] * math::sin2pi(c) + early * math::sin2pi(s);
    }
    (0..n).map(|i| one[i % period]).collect()
}
