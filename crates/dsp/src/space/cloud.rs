//! Grains dissolved in a diffuse hall.

use super::parts::*;
use super::tank::{Shape, Tank, Tuning};
use crate::kernel::{Config, MakeCtx, Rng};
use crate::math::{clean, exp2, sin2pi, tanh};

effect! { Cloud, "cloud", "Cloud", "space",
    "Turns whatever you play into weather: the last seconds are scattered into overlapping grains, pitched, and melted in a diffuse space. `freeze` keeps harvesting the same moment for ever.",
    "per grain (up to 20): seconds back, pan, level";
    GRAIN = "grain", 0.22, 0.02, 1.0, "grain length in seconds: dust to drone";
    DENSITY = "density", 0.6, 0.0, 1.0, "sparse droplets to a solid wash";
    SCATTER = "scatter", 0.4, 0.0, 3.0, "how many seconds back grains may reach";
    PITCH = "pitch", 0.0, -24.0, 24.0, "semitones";
    SPARKLE = "sparkle", 0.2, 0.0, 1.0, "chance that a grain jumps an octave";
    FEEDBACK = "feedback", 0.35, 0.0, 0.95, "grains of grains of grains";
    DECAY = "decay", 3.5, 0.2, 60.0, "seconds the space rings on";
    DAMPING = "damping", 0.45, 0.0, 1.0, "how much faster the highs die";
    BLUR = "blur", 0.7, 0.0, 1.0, "bare grains to pure reverb";
    WIDTH = "width", 1.0, 0.0, 1.5, "0 mono, 1 natural, more is wider";
    LOW_CUT = "low cut", 100.0, 20.0, 1000.0, "Hz";
    HIGH_CUT = "high cut", 11_000.0, 1000.0, 20_000.0, "Hz";
    FREEZE = "freeze", 0.0, 0.0, 1.0, "above 0.5 the memory stops recording";
    MIX = "mix", 0.4, 0.0, 1.0, "dry to wet";
}

const SHAPE: Shape = Shape {
    shortest: 0.029,
    longest: 0.097,
    ap_shortest: 0.0071,
    ap_longest: 0.0229,
    ap_gain: 0.62,
    max_size: 1.0,
};

const GRAINS: usize = 20;
/// Memory: scatter, plus what a grain two octaves up runs through.
const MEMORY: f32 = 3.0 + 3.3;

#[derive(Clone, Copy, Default)]
struct Grain {
    delay: f32,
    rate: f32,
    /// 0..1 through the window; idle at 1 and beyond.
    at: f32,
    step: f32,
    gain: Frame,
}

struct Cloud {
    sr: f32,
    seed: u64,
    rng: Rng,
    rings: [Ring; 2],
    /// 1 while recording. Fades so that the seam in memory is silent.
    record: f32,
    grains: [Grain; GRAINS],
    until: f32,
    diffuser: Diffuser,
    tank: Tank,
    cuts: Cuts,
    back: Frame,
}

/// How many grains sound at once.
fn overlap(density: f32) -> f32 {
    0.6 * exp2(4.6 * density)
}

impl Cloud {
    fn spawn(&mut self, c: &Ctl<N>) {
        let count = overlap(c.target(DENSITY));
        let len = (c.target(GRAIN) * (0.75 + 0.5 * self.rng.unit())).max(0.01) * self.sr;
        // Irregular, or the grain rate would be heard as a buzz.
        self.until = c.target(GRAIN) * self.sr / count * (0.4 + 1.2 * self.rng.unit());
        let Some(g) = self.grains.iter_mut().find(|g| g.at >= 1.0 || g.step == 0.0) else {
            return;
        };
        let mut pitch = c.target(PITCH);
        if self.rng.unit() < c.target(SPARKLE) {
            pitch += if self.rng.unit() < 0.7 { 12.0 } else { -12.0 };
        }
        let rate = exp2((pitch / 12.0).clamp(-2.5, 2.0));
        let u = self.rng.unit();
        let back = c.target(SCATTER) * self.sr * u;
        // Room to run ahead: a fast grain must not overtake the present.
        let ahead = (rate - 1.0).max(0.0) * len + 4.0;
        let pan = self.rng.bipolar();
        // Hann windows overlap in power; sparse clouds keep single grains
        // at full level.
        let level = 1.0 / (0.375 * count).max(0.7).sqrt() * (0.7 + 0.3 * self.rng.unit());
        *g = Grain {
            delay: (back + ahead).min((MEMORY - 0.05) * self.sr),
            rate,
            at: 0.0,
            step: 1.0 / len,
            gain: seat(0.8 * pan).map(|p| p * level * std::f32::consts::SQRT_2),
        };
    }
}

impl Fx<N> for Cloud {
    const MIX: Option<usize> = Some(MIX);
    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        let seed = c.seed ^ ((c.lane as u64) << 32);
        Self {
            sr,
            seed,
            rng: Rng::new(seed),
            rings: [Ring::seconds(MEMORY, sr), Ring::seconds(MEMORY, sr)],
            record: 1.0,
            grains: [Grain::default(); GRAINS],
            until: 0.0,
            diffuser: Diffuser::new([0.0061, 0.0089, 0.0157, 0.0233], sr),
            tank: Tank::new(&SHAPE, sr),
            cuts: Cuts::default(),
            back: [0.0; 2],
        }
    }

    fn update(&mut self, c: &Ctl<N>) {
        self.until -= PERIOD as f32;
        if self.until <= 0.0 {
            self.spawn(c);
        }
        self.tank.tune(&Tuning {
            size: 1.0,
            decay: c.v[DECAY],
            bass: 1.0,
            treble: damping(c.v[DAMPING]),
            low_hz: 220.0,
            high_hz: 4500.0,
            drift: 0.0005,
            rate: 0.6,
            freeze: 0.0,
        });
        self.cuts.set(c.v[LOW_CUT], c.v[HIGH_CUT], self.sr);
    }

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        let step = 1.0 / (0.008 * self.sr);
        let recording = !c.on(FREEZE);
        for (x, y) in x.iter().zip(y) {
            c.tick();
            self.record = (self.record + if recording { step } else { -step }).clamp(0.0, 1.0);
            let moving = self.record > 0.0;
            if moving {
                for i in 0..2 {
                    self.rings[i].push(self.record * clean(x[i] + self.back[i]));
                }
            }
            let flow = moving as u32 as f32;
            let mut cloud = [0.0; 2];
            for g in &mut self.grains {
                if g.at >= 1.0 || g.step == 0.0 {
                    continue;
                }
                let s = sin2pi(0.5 * g.at);
                let w = s * s;
                // Grains hear both sides, placed by their own pan.
                let d = g.delay as f64;
                let (l, r) = (self.rings[0].read(d), self.rings[1].read(d));
                cloud[0] += w * g.gain[0] * (0.75 * l + 0.25 * r);
                cloud[1] += w * g.gain[1] * (0.75 * r + 0.25 * l);
                g.delay = (g.delay + flow - g.rate).max(1.0);
                g.at += g.step;
            }
            let fb = 0.8 * c.v[FEEDBACK];
            self.back = cloud.map(|v| tanh(fb * v));

            let tail = self.tank.tick(self.diffuser.tick(cloud, 0.7));
            let wet = blend(cloud, tail.map(|v| 1.5 * v), c.v[BLUR]);
            let wet = widen(self.cuts.tick(wet), c.v[WIDTH]);
            *y = blend(*x, wet, c.v[MIX]);
        }
    }

    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        self.rings.iter_mut().for_each(Ring::clear);
        self.record = 1.0;
        self.grains = [Grain::default(); GRAINS];
        self.until = 0.0;
        self.diffuser.clear();
        self.tank.clear();
        self.cuts.clear();
        self.back = [0.0; 2];
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let live = self.grains.iter().filter(|g| g.at < 1.0 && g.step > 0.0);
        let mut n = 0;
        for (g, slot) in live.zip(out.chunks_exact_mut(3)) {
            let s = sin2pi(0.5 * g.at);
            slot[0] = g.delay / self.sr;
            slot[1] = (g.gain[1] - g.gain[0]) / (g.gain[0] + g.gain[1]).max(1e-6);
            slot[2] = s * s;
            n += 3;
        }
        n
    }
}
