//! Autotune, harmony and the bare pitch tracker.

use super::psola::{Layer, Order, Range, Source};
use super::scale::{Picker, Scale};
use super::tracker::{Frame, HISTORY, Tracker};
use super::util::{audio, ctl};
use crate::kernel::{Config, Kernel, MakeCtx, Rng};
use crate::math::{exp2, note_to_hz, sin2pi, smooth_coef};

/// What was decided for one tracker frame.
#[derive(Clone, Copy, Default)]
struct Plan {
    /// Semitones from the sung note to the output note.
    shift: f32,
    /// Output note.
    out: f32,
}

/// Decisions stored alongside the tracker's frames, read back at the moment
/// the audio they belong to is resynthesised.
struct Plans(Vec<Plan>);

impl Plans {
    fn new() -> Self {
        Self(vec![Plan::default(); HISTORY])
    }
    /// Store the decision for the tracker's newest frame.
    fn set(&mut self, tracker: &Tracker, p: Plan) {
        self.0[(tracker.count() - 1) % HISTORY] = p;
    }
    fn order(&self, tracker: &Tracker, time: f64, formant: f32) -> Order {
        let (a, b, t) = tracker.locate(time);
        let f = tracker.at(time);
        let (pa, pb) = (self.0[a % HISTORY], self.0[b % HISTORY]);
        // A hard step between notes stays a step.
        let blend =
            tracker.frame(a).voiced && tracker.frame(b).voiced && (pa.out - pb.out).abs() < 0.5;
        let p = match (blend, t < 0.5) {
            (true, _) => Plan {
                shift: pa.shift + (pb.shift - pa.shift) * t,
                out: pa.out + (pb.out - pa.out) * t,
            },
            (false, true) => pa,
            (false, false) => pb,
        };
        Order {
            voiced: f.voiced,
            shift: p.shift,
            hz: note_to_hz(p.out),
            formant,
        }
    }
    fn reset(&mut self) {
        self.0.fill(Plan::default());
    }
}

/// Moves the correction towards the target like a singer (or a machine).
#[derive(Default)]
struct Retune {
    correction: f32,
    target: f32,
    /// Seconds the current target has been held.
    held: f32,
    /// Seconds since the last voiced frame.
    silent: f32,
}

impl Retune {
    /// Rests shorter than this (consonants) don't restart the glide.
    const BREATH: f32 = 0.12;

    fn rest(&mut self, dt: f32) {
        self.silent += dt;
    }

    /// Advance by one frame; returns the correction in semitones.
    fn step(&mut self, sung: f32, target: f32, speed: f32, humanize: f32, dt: f32) -> f32 {
        let fresh = self.silent > Self::BREATH;
        if fresh || (target - self.target).abs() > 0.5 {
            self.held = 0.0;
        }
        if fresh {
            self.correction = 0.0;
        }
        self.silent = 0.0;
        self.target = target;
        self.held += dt;
        // Held notes relax: the average is still corrected but vibrato and
        // drift faster than this pass through.
        let sustain = ((self.held - 0.08) / 0.27).clamp(0.0, 1.0);
        let seconds = speed / 3.0 + humanize * sustain * 0.35;
        let k = if seconds < 5e-4 {
            1.0
        } else {
            1.0 - (-dt / seconds).exp()
        };
        self.correction += (target - sung - self.correction) * k;
        self.correction
    }
}

/// Port order of `autotune`.
mod at {
    pub const LEFT: usize = 0;
    pub const RIGHT: usize = 1;
    pub const KEY: usize = 2;
    pub const SCALE: usize = 3;
    pub const NOTE: usize = 4;
    pub const SPEED: usize = 5;
    pub const HUMANIZE: usize = 6;
    pub const AMOUNT: usize = 7;
    pub const TRANSPOSE: usize = 8;
    pub const FORMANT: usize = 9;
    pub const SENSITIVITY: usize = 10;
    pub const MIX: usize = 11;
}

pub(super) struct Autotune {
    src: Source,
    layer: Layer,
    plans: Plans,
    picker: Picker,
    retune: Retune,
    custom: Option<u16>,
    target: f32,
    /// Smoothed control outputs: pitch and correction.
    shown: [f32; 2],
    was_voiced: bool,
}

impl Autotune {
    pub fn new(c: &MakeCtx, cfg: &Config) -> Self {
        Self {
            src: Source::new(c.sample_rate, Range::from_mode(cfg.mode), 0.0),
            layer: Layer::new(),
            plans: Plans::new(),
            picker: Picker::default(),
            retune: Retune::default(),
            custom: cfg.text.as_deref().and_then(Scale::parse),
            target: 57.0,
            shown: [57.0, 0.0],
            was_voiced: false,
        }
    }

    fn decide(&mut self, i: &[&[f32]], s: usize) {
        let f = *self.src.tracker.latest();
        let dt = self.src.tracker.hop() as f32 / self.src.sr;
        let transpose = ctl(i[at::TRANSPOSE][s], -24.0, 24.0, 0.0);
        if !f.voiced {
            self.retune.rest(dt);
            if self.retune.silent > Retune::BREATH {
                self.picker.release();
            }
            self.plans.set(
                &self.src.tracker,
                Plan {
                    shift: 0.0,
                    out: f.note,
                },
            );
            return;
        }
        let played = ctl(i[at::NOTE][s], 0.0, 127.0, 0.0);
        self.target = if played > 0.0 {
            played
        } else {
            let scale = Scale::from_ports(
                ctl(i[at::KEY][s], 0.0, 11.0, 0.0),
                ctl(i[at::SCALE][s], 0.0, 99.0, 0.0),
            );
            self.picker.pick(f.note, &scale.with_mask(self.custom), dt) as f32
        };
        let speed = ctl(i[at::SPEED][s], 0.0, 2000.0, 0.0) * 1e-3;
        let humanize = ctl(i[at::HUMANIZE][s], 0.0, 1.0, 0.0);
        let amount = ctl(i[at::AMOUNT][s], 0.0, 1.0, 1.0);
        let fix = self.retune.step(f.note, self.target, speed, humanize, dt);
        let shift = (fix * amount + transpose).clamp(-36.0, 36.0);
        self.plans.set(
            &self.src.tracker,
            Plan {
                shift,
                out: f.note + shift,
            },
        );
    }

    /// Pitch, voiced and correction at the time of the audio leaving now.
    fn report(&mut self) -> [f32; 3] {
        let t = (self.src.now - self.src.delay) as f64;
        let f = self.src.tracker.at(t);
        let o = self.plans.order(&self.src.tracker, t, 1.0);
        let k = if f.voiced && !self.was_voiced {
            1.0
        } else {
            smooth_coef(0.002, self.src.sr)
        };
        let correction = if f.voiced { o.shift } else { 0.0 };
        self.shown[0] += (f.note - self.shown[0]) * k;
        self.shown[1] += (correction - self.shown[1]) * k;
        self.was_voiced = f.voiced;
        [self.shown[0], f.voiced as u8 as f32, self.shown[1]]
    }
}

impl Kernel for Autotune {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        self.src
            .tracker
            .set_sensitivity(ctl(i[at::SENSITIVITY][0], 0.0, 1.0, 0.5));
        for s in 0..o[0].len() {
            if self.src.push(audio(i[at::LEFT][s]), audio(i[at::RIGHT][s])) {
                self.decide(i, s);
            }
            let formant = formant_ratio(i[at::FORMANT][s]);
            let plans = &self.plans;
            let (l, r) = self
                .layer
                .run(&mut self.src, 0.0, |t, time| plans.order(t, time, formant));
            let (dl, dr) = self.src.dry();
            let mix = ctl(i[at::MIX][s], 0.0, 1.0, 1.0);
            o[0][s] = dl + (l - dl) * mix;
            o[1][s] = dr + (r - dr) * mix;
            let [pitch, voiced, correction] = self.report();
            o[2][s] = pitch;
            o[3][s] = voiced;
            o[4][s] = correction;
        }
    }

    fn reset(&mut self) {
        self.src.reset();
        self.layer.reset();
        self.plans.reset();
        self.picker.release();
        self.retune = Retune::default();
        self.target = 57.0;
        self.shown = [57.0, 0.0];
        self.was_voiced = false;
    }

    fn latency(&self) -> usize {
        self.src.delay as usize
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let f = self.src.tracker.latest();
        let corrected =
            f.note + self.plans.0[self.src.tracker.count().saturating_sub(1) % HISTORY].shift;
        fill(
            out,
            &[
                f.note,
                self.target,
                corrected,
                f.clarity,
                f.voiced as u8 as f32,
            ],
        )
    }
}

fn fill(out: &mut [f32], values: &[f32]) -> usize {
    let n = out.len().min(values.len());
    out[..n].copy_from_slice(&values[..n]);
    n
}

/// Semitones to a frequency ratio, exactly 1 around zero so the cheap and
/// transparent path is used.
fn formant_ratio(semitones: f32) -> f32 {
    let st = ctl(semitones, -12.0, 12.0, 0.0);
    if st.abs() < 0.01 {
        1.0
    } else {
        exp2(st / 12.0)
    }
}

/// Extra voices in the harmony kernel.
const VOICES: usize = 3;

/// Port order of `harmony`.
mod hp {
    pub const IN: usize = 0;
    pub const KEY: usize = 1;
    pub const SCALE: usize = 2;
    pub const STEPS: usize = 3;
    pub const LEVEL: usize = 6;
    pub const TIGHT: usize = 9;
    pub const HUMANIZE: usize = 10;
    pub const SPREAD: usize = 11;
    pub const FORMANT: usize = 12;
    pub const DRY: usize = 13;
}

struct Singer {
    layer: Layer,
    plans: Plans,
    /// Smoothed interval above the lead, semitones.
    interval: f32,
    note: f32,
    /// Phases of two slow wanders (tuning and timing), cycles.
    wander: [f32; 2],
    rate: [f32; 2],
}

pub(super) struct Harmony {
    src: Source,
    singers: [Singer; VOICES],
    picker: Picker,
    custom: Option<u16>,
    seed: u64,
    fresh: bool,
}

/// Furthest a harmony voice lags behind the lead, seconds.
const LATEST: f32 = 0.032;

impl Harmony {
    pub fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let mut h = Self {
            src: Source::new(c.sample_rate, Range::from_mode(cfg.mode), LATEST),
            singers: std::array::from_fn(|_| Singer {
                layer: Layer::new(),
                plans: Plans::new(),
                interval: 0.0,
                note: 57.0,
                wander: [0.0; 2],
                rate: [0.0; 2],
            }),
            picker: Picker::default(),
            custom: cfg.text.as_deref().and_then(Scale::parse),
            seed: c.seed ^ (c.lane as u64) << 17,
            fresh: true,
        };
        h.seed_wander();
        h
    }

    fn seed_wander(&mut self) {
        let mut rng = Rng::new(self.seed);
        for v in &mut self.singers {
            v.wander = [rng.unit(), rng.unit()];
            v.rate = [0.31 + 0.5 * rng.unit(), 0.13 + 0.25 * rng.unit()];
        }
    }

    fn decide(&mut self, i: &[&[f32]], s: usize) {
        let f: Frame = *self.src.tracker.latest();
        let dt = self.src.tracker.hop() as f32 / self.src.sr;
        let humanize = ctl(i[hp::HUMANIZE][s], 0.0, 1.0, 0.0);
        let tight = ctl(i[hp::TIGHT][s], 0.0, 1.0, 0.0);
        let scale = Scale::from_ports(
            ctl(i[hp::KEY][s], 0.0, 11.0, 0.0),
            ctl(i[hp::SCALE][s], 0.0, 99.0, 1.0),
        )
        .with_mask(self.custom);
        if !f.voiced {
            self.picker.release();
            self.fresh = true;
        }
        let lead = if f.voiced {
            self.picker.pick(f.note, &scale, dt)
        } else {
            0
        };
        let glide = 1.0 - (-dt / 0.02).exp();
        for (v, singer) in self.singers.iter_mut().enumerate() {
            for (w, r) in singer.wander.iter_mut().zip(singer.rate) {
                *w = (*w + r * dt).fract();
            }
            let mut plan = Plan {
                shift: 0.0,
                out: f.note,
            };
            if f.voiced {
                let steps = ctl(i[hp::STEPS + v][s], -21.0, 21.0, 0.0).round() as i32;
                let want = (scale.step(lead, steps) - lead) as f32;
                singer.interval += (want - singer.interval) * if self.fresh { 1.0 } else { glide };
                // Two incommensurate sines: slow, never repeating audibly.
                let drift = 0.6 * sin2pi(singer.wander[0]) + 0.4 * sin2pi(2.7 * singer.wander[1]);
                let shift =
                    singer.interval + tight * (lead as f32 - f.note) + 0.16 * humanize * drift;
                plan = Plan {
                    shift: shift.clamp(-36.0, 36.0),
                    out: f.note + shift,
                };
                singer.note = plan.out;
            }
            singer.plans.set(&self.src.tracker, plan);
        }
        self.fresh &= !f.voiced;
    }
}

impl Kernel for Harmony {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        // Where each voice sits: left, right, slightly off centre.
        const PLACE: [f32; VOICES] = [-1.0, 1.0, 0.25];
        const LAG: [f32; VOICES] = [0.012, 0.021, 0.016];
        for s in 0..o[0].len() {
            let x = audio(i[hp::IN][s]);
            if self.src.push(x, x) {
                self.decide(i, s);
            }
            let formant = formant_ratio(i[hp::FORMANT][s]);
            let humanize = ctl(i[hp::HUMANIZE][s], 0.0, 1.0, 0.0);
            let spread = ctl(i[hp::SPREAD][s], 0.0, 1.0, 0.0);
            let dry = self.src.dry().0 * ctl(i[hp::DRY][s], 0.0, 2.0, 1.0);
            let (mut l, mut r) = (dry, dry);
            for (v, singer) in self.singers.iter_mut().enumerate() {
                let late = humanize * (LAG[v] + 0.008 * sin2pi(singer.wander[1]));
                let plans = &singer.plans;
                let behind = late.clamp(0.0, LATEST) as f64 * self.src.sr as f64;
                let (y, _) = singer.layer.run(&mut self.src, behind, |t, time| {
                    plans.order(t, time, formant)
                });
                let y = y * ctl(i[hp::LEVEL + v][s], 0.0, 2.0, 0.0);
                // Equal-power pan, unity in the centre.
                let a = 0.125 * (1.0 + PLACE[v] * spread);
                l += y * 1.414_2 * sin2pi(a + 0.25);
                r += y * 1.414_2 * sin2pi(a);
                o[2 + v][s] = singer.note;
            }
            o[0][s] = l;
            o[1][s] = r;
        }
    }

    fn reset(&mut self) {
        self.src.reset();
        self.picker.release();
        self.fresh = true;
        for v in &mut self.singers {
            v.layer.reset();
            v.plans.reset();
            v.interval = 0.0;
            v.note = 57.0;
        }
        self.seed_wander();
    }

    fn latency(&self) -> usize {
        self.src.delay as usize
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let f = self.src.tracker.latest();
        let [a, b, c] = &self.singers;
        fill(
            out,
            &[f.note, f.voiced as u8 as f32, a.note, b.note, c.note],
        )
    }
}

/// The tracker on its own.
pub(super) struct Track {
    tracker: Tracker,
    glide: f32,
    note: f32,
    level: f32,
    was_voiced: bool,
}

impl Track {
    pub fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let (lo, hi) = match cfg.mode {
            1 => (128.0, 2000.0),
            2 => (30.0, 500.0),
            _ => (65.0, 1200.0),
        };
        Self {
            tracker: Tracker::new(c.sample_rate, lo, hi),
            glide: smooth_coef(0.003, c.sample_rate),
            note: 57.0,
            level: 0.0,
            was_voiced: false,
        }
    }
}

impl Kernel for Track {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        self.tracker.set_sensitivity(ctl(i[1][0], 0.0, 1.0, 0.5));
        for s in 0..o[0].len() {
            self.tracker.push(audio(i[0][s]));
            let f = self.tracker.latest();
            // Jump to a new phrase, glide within one.
            let k = if f.voiced && !self.was_voiced {
                1.0
            } else {
                self.glide
            };
            self.was_voiced = f.voiced;
            self.note += (f.note - self.note) * k;
            self.level += (f.level - self.level) * self.glide;
            o[0][s] = self.note;
            o[1][s] = note_to_hz(self.note);
            o[2][s] = f.voiced as u8 as f32;
            o[3][s] = f.clarity;
            o[4][s] = self.level;
        }
    }

    fn reset(&mut self) {
        self.tracker.reset();
        self.note = 57.0;
        self.level = 0.0;
        self.was_voiced = false;
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let f = self.tracker.latest();
        fill(out, &[f.note, f.clarity, f.voiced as u8 as f32])
    }
}
