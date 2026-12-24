//! Clocks, steps and the small sample-and-hold family.

use super::blep::Blep;
use super::util::{Edge, bi, fin, hash, lane_seed};
use crate::kernel::{Config, Kernel, KernelDef, MakeCtx, Rng, port};
use crate::math::{note_to_hz, sin2pi, smooth_coef};

pub const PULSE_TRAIN: KernelDef = KernelDef {
    kind: "pulse.train",
    title: "Pulse train",
    group: "oscillator",
    doc: "Band-limited clicks at a rate, from clockwork to geiger counter. `click` is sound (excite a string or a filter with it), `trig` fires envelopes and drums.",
    inputs: &[
        port("hz", 8.0, 0.1, 2000.0, "clicks per second"),
        port(
            "jitter",
            0.0,
            0.0,
            1.0,
            "0 steady, 1 completely random (same average rate)",
        ),
        port("chance", 1.0, 0.0, 1.0, "how many of the clicks survive"),
        port("reset", 0.0, 0.0, 1.0, "restarts the train with a click"),
    ],
    outputs: &["click", "trig"],
    telemetry: "",
    make: |c, _| {
        let seed = lane_seed(c);
        Box::new(PulseTrain {
            sr: c.sample_rate,
            seed,
            rng: Rng::new(seed),
            p: 1.0,
            next: 1.0,
            edge: Edge::default(),
            blep: Blep::new(),
        })
    },
};

struct PulseTrain {
    sr: f32,
    seed: u64,
    rng: Rng,
    p: f32,
    /// Cycles until the next click.
    next: f32,
    edge: Edge,
    blep: Blep,
}

/// Area that gives a band-limited click a peak of 1.
const CLICK_AREA: f32 = 1.0 / 0.9;

impl Kernel for PulseTrain {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            let f = fin(inp[0][i] / self.sr, 0.0, 0.49);
            let jitter = fin(inp[1][i], 0.0, 1.0);
            let chance = fin(inp[2][i], 0.0, 1.0);
            out[1][i] = 0.0;
            if self.edge.rise(inp[3][i]) {
                self.p = self.next;
            } else {
                self.p += f;
            }
            if self.p >= self.next {
                let ago = if f > 0.0 {
                    (self.p - self.next) / f
                } else {
                    0.0
                };
                self.p = (self.p - self.next).min(1.0);
                let random = -(1.0 - self.rng.unit()).max(1e-6).ln();
                self.next = (1.0 + (random - 1.0) * jitter).max(1e-3);
                if self.rng.unit() < chance {
                    self.blep.spike(i, ago, CLICK_AREA);
                    out[1][i] = 1.0;
                }
            }
            // Take out the average, so fast trains carry no dc.
            self.blep.naive(i, -f * chance * CLICK_AREA);
        }
        self.blep.finish(out[0]);
    }
    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        self.p = 1.0;
        self.next = 1.0;
        self.edge = Edge::default();
        self.blep.clear();
    }
}

pub const CLICK: KernelDef = KernelDef {
    kind: "click",
    title: "Click",
    group: "oscillator",
    doc: "A short burst on every trigger: from a tuned tick to a puff of noise. Adds attack to drums, or sets strings and resonators ringing.",
    inputs: &[
        port("trig", 0.0, 0.0, 1.0, "fires it"),
        port(
            "level",
            1.0,
            0.0,
            1.0,
            "peak, taken at the trigger; wire velocity here",
        ),
        port(
            "tone",
            2500.0,
            100.0,
            12_000.0,
            "pitch of the tick and brightness of the noise, Hz",
        ),
        port("length", 0.006, 0.0005, 0.2, "seconds to −60 dB"),
        port("noise", 0.3, 0.0, 1.0, "0 pure tick, 1 pure noise"),
    ],
    outputs: &["out"],
    telemetry: "",
    make: |c, _| {
        let seed = lane_seed(c);
        Box::new(Click {
            sr: c.sample_rate,
            seed,
            rng: Rng::new(seed),
            p: 0.0,
            env: 0.0,
            lp: [0.0; 2],
            edge: Edge::default(),
            decay: (0.0, 0.0),
            last: 0.0,
            slip: super::util::Declick::new(0.0005, c.sample_rate),
        })
    },
};

struct Click {
    sr: f32,
    seed: u64,
    rng: Rng,
    p: f32,
    env: f32,
    lp: [f32; 2],
    edge: Edge,
    decay: (f32, f32),
    last: f32,
    slip: super::util::Declick,
}

impl Kernel for Click {
    fn process_steady(&mut self, _: u32, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        // Rung out, and nobody strikes: only the dice keep rolling.
        if self.env == 0.0 && self.slip.is_over() && inp[0].iter().all(|t| *t <= 0.5) {
            self.edge.rise(0.0);
            self.last = 0.0;
            out[0].iter_mut().for_each(|y| {
                self.rng.next_u32();
                *y = 0.0;
            });
        } else {
            self.process(inp, out);
        }
    }
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            if self.edge.rise(inp[0][i]) {
                self.slip.jump(self.last, 0.0);
                self.env = fin(inp[1][i], 0.0, 4.0);
                self.p = 0.0;
                self.lp = [0.0; 2];
            }
            let f = fin(inp[2][i] / self.sr, 1e-4, 0.45);
            let length = fin(inp[3][i], 0.0001, 10.0);
            if self.decay.0 != length {
                self.decay = (length, (-6.9078 / (length * self.sr)).exp());
            }
            let mix = fin(inp[4][i], 0.0, 1.0);
            let white = self.rng.bipolar();
            let k = (4.0 * f).min(1.0);
            self.lp[0] += (white - self.lp[0]) * k;
            self.lp[1] += (self.lp[0] - self.lp[1]) * k;
            // The gain makes up for what the lowpass takes from the noise.
            let noise = self.lp[1] * (1.0 / k).sqrt() * 1.3;
            let tick = sin2pi(self.p);
            self.p = (self.p + f).fract();
            self.last = (tick + (noise - tick) * mix) * self.env;
            out[0][i] = self.last + self.slip.next();
            self.env *= self.decay.1;
            if self.env < 1e-6 {
                self.env = 0.0;
            }
        }
    }
    fn reset(&mut self) {
        self.rng = Rng::new(self.seed);
        self.env = 0.0;
        self.p = 0.0;
        self.lp = [0.0; 2];
        self.last = 0.0;
        self.slip.clear();
        self.edge = Edge::default();
    }
}

pub const STEPS: KernelDef = KernelDef {
    kind: "steps",
    title: "Step sequencer",
    group: "modulation",
    doc: "Plays the steps in its config, locked to the song: each point is (value, gate), gate being the held part of the step: 0 rests, 1 ties into the next step, which then slides to its value without a new trigger. Up to 64 steps.",
    inputs: &[
        port(
            "beats",
            0.0,
            0.0,
            1024.0,
            "song position; steps only run while it moves",
        ),
        port("rate", 4.0, 0.25, 16.0, "steps per beat: 4 = sixteenths"),
        port(
            "length",
            0.0,
            0.0,
            64.0,
            "use only the first steps; 0 uses all",
        ),
        port(
            "shift",
            0.0,
            -16.0,
            16.0,
            "rotate the pattern by whole steps",
        ),
        port(
            "swing",
            0.0,
            0.0,
            1.0,
            "delays every other step, up to a dotted feel",
        ),
        port("gate", 1.0, 0.0, 2.0, "scales all gate lengths"),
        port("chance", 1.0, 0.0, 1.0, "how likely each step is to play"),
        port(
            "slide",
            0.06,
            0.0,
            0.5,
            "seconds a tied step takes to reach its value",
        ),
    ],
    outputs: &["value", "gate", "trig", "step", "phase"],
    telemetry: "current step (−1 when stopped), its phase, value",
    make: |c, cfg| Box::new(Steps::new(c, cfg)),
};

struct Steps {
    sr: f32,
    /// Same for all lanes: a chord must drop its steps together.
    seed: u64,
    pts: Vec<[f32; 2]>,
    last_beats: f32,
    /// Frames since the song position last moved.
    still: u32,
    index: i64,
    playing: bool,
    gate: bool,
    value: f32,
    glide: bool,
    shown: [f32; 3],
    slide: (f32, f32),
}

const STOPPED: u32 = 2400;

impl Steps {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let mut pts: Vec<[f32; 2]> = cfg
            .points
            .iter()
            .take(64)
            .map(|p| [bi(p[0], 1e4), fin(p[1], 0.0, 1.0)])
            .collect();
        if pts.is_empty() {
            pts = vec![
                [0.0, 0.5],
                [0.0, 0.5],
                [12.0, 0.5],
                [0.0, 0.0],
                [7.0, 1.0],
                [10.0, 0.5],
                [0.0, 0.5],
                [3.0, 0.5],
            ];
        }
        Self {
            sr: c.sample_rate,
            seed: c.seed,
            value: pts[0][0],
            pts,
            last_beats: 0.0,
            still: STOPPED,
            index: i64::MIN,
            playing: false,
            gate: false,
            glide: false,
            shown: [-1.0, 0.0, 0.0],
            slide: (f32::NAN, 1.0),
        }
    }
}

impl Kernel for Steps {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            let beats = bi(inp[0][i], 1e7);
            if beats != self.last_beats {
                self.still = 0;
                self.last_beats = beats;
            } else {
                self.still = (self.still + 1).min(STOPPED);
            }
            let running = self.still < STOPPED;
            let pos = beats as f64 * fin(inp[1][i], 0.001, 256.0) as f64;
            let pair = (pos * 0.5).floor();
            let u = pos * 0.5 - pair;
            let mid = 0.5 + 0.25 * fin(inp[4][i], 0.0, 1.0) as f64;
            let (off, phase) = if u < mid {
                (0, u / mid)
            } else {
                (1, (u - mid) / (1.0 - mid))
            };
            let phase = phase as f32;
            let index = pair as i64 * 2 + off;
            let len = match fin(inp[2][i], 0.0, 64.0) as usize {
                0 => self.pts.len(),
                n => n.min(self.pts.len()),
            };
            let at = (index - bi(inp[3][i], 1e6).round() as i64).rem_euclid(len as i64) as usize;
            let [target, length] = self.pts[at];
            let length = (length * fin(inp[5][i], 0.0, 100.0)).min(1.0);
            let mut trig = 0.0;
            if running && index != self.index {
                let tied = self.gate && self.playing && self.index == index - 1;
                self.index = index;
                let roll = hash(self.seed ^ 0x57e9, index) * 0.5 + 0.5;
                self.playing = length > 0.0 && roll < fin(inp[6][i], 0.0, 1.0) + 1e-6;
                if self.playing {
                    self.glide = tied;
                    if !tied {
                        trig = 1.0;
                        self.value = target;
                    }
                }
            }
            if !running {
                self.index = i64::MIN;
                self.playing = false;
            }
            self.gate = self.playing && (phase < length || length >= 1.0);
            if self.playing && self.glide {
                let s = fin(inp[7][i], 0.0, 100.0);
                if self.slide.0 != s {
                    // Within 2% of the target after the slide time.
                    self.slide = (
                        s,
                        if s > 0.0 {
                            smooth_coef(s * 0.25, self.sr)
                        } else {
                            1.0
                        },
                    );
                }
                self.value += (target - self.value) * self.slide.1;
            } else if self.playing {
                self.value = target;
            }
            out[0][i] = self.value;
            out[1][i] = self.gate as u8 as f32;
            out[2][i] = trig;
            out[3][i] = at as f32;
            out[4][i] = phase;
            self.shown = [if running { at as f32 } else { -1.0 }, phase, self.value];
        }
    }
    fn reset(&mut self) {
        self.last_beats = 0.0;
        self.still = STOPPED;
        self.index = i64::MIN;
        self.playing = false;
        self.gate = false;
        self.glide = false;
        self.value = self.pts[0][0];
        self.shown = [-1.0, 0.0, 0.0];
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let n = out.len().min(3);
        out[..n].copy_from_slice(&self.shown[..n]);
        n
    }
}

pub const SAMPLE_HOLD: KernelDef = KernelDef {
    kind: "s&h",
    title: "Sample & hold",
    group: "modulation",
    doc: "Freezes its input at every trigger. `track` follows the input while the trigger is high instead.",
    inputs: &[
        port("in", 0.0, -1.0, 1.0, "signal to sample"),
        port("trig", 0.0, 0.0, 1.0, "takes a new sample on the way up"),
    ],
    outputs: &["held", "track"],
    telemetry: "",
    make: |_, _| Box::new(Hold::default()),
};

#[derive(Default)]
struct Hold {
    held: f32,
    track: f32,
    edge: Edge,
}

impl Kernel for Hold {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            let x = bi(inp[0][i], 1e9);
            if self.edge.rise(inp[1][i]) {
                self.held = x;
            }
            if inp[1][i] > 0.5 {
                self.track = x;
            }
            out[0][i] = self.held;
            out[1][i] = self.track;
        }
    }
    fn reset(&mut self) {
        *self = Self::default();
    }
}

pub const SLEW: KernelDef = KernelDef {
    kind: "slew",
    title: "Slew limiter",
    group: "modulation",
    doc: "Limits how fast a signal may move, separately up and down: glide, lag, envelope follower smoothing.",
    inputs: &[
        port("in", 0.0, -1.0, 1.0, "signal"),
        port(
            "up",
            0.05,
            0.0,
            5.0,
            "seconds to rise by 1 (straight), or to arrive (curved)",
        ),
        port("down", 0.05, 0.0, 5.0, "seconds to fall"),
        port(
            "curve",
            1.0,
            0.0,
            1.0,
            "0 constant speed, 1 eases into the target",
        ),
    ],
    outputs: &["out"],
    telemetry: "",
    make: |c, _| {
        Box::new(Slew {
            sr: c.sample_rate,
            y: 0.0,
            fresh: true,
            k: [(f32::NAN, 1.0); 2],
        })
    },
};

/// One step of a glide from `y` to `x`. In double precision, or a slow glide
/// stops where its steps get smaller than single precision can add, audibly
/// short of the note.
fn glide(y: f64, x: f32, step: impl Fn(f64) -> f64) -> f64 {
    let d = x as f64 - y;
    // Arrived: a glide that never rests costs time for ever.
    if d.abs() <= 1e-6 * (x.abs() as f64 + 1e-3) {
        return x as f64;
    }
    y + step(d.abs()).min(d.abs()).copysign(d)
}

struct Slew {
    sr: f32,
    y: f64,
    fresh: bool,
    /// Time and smoothing coefficient, up and down.
    k: [(f32, f32); 2],
}

impl Kernel for Slew {
    fn process_steady(&mut self, steady: u32, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        if steady & 0b1110 != 0b1110 {
            return self.process(inp, out);
        }
        // The first frame works out the coefficients of its direction.
        let curve = fin(inp[3][0], 0.0, 1.0);
        let times = [1, 2].map(|p| fin(inp[p][0], 0.0, 1000.0));
        let line = times.map(|t| 1.0 / (t * self.sr).max(1e-3) * (1.0 - curve));
        for i in 0..out[0].len() {
            let x = bi(inp[0][i], 1e9);
            let side = ((x as f64) < self.y) as usize;
            if self.fresh || self.k[side].0 != times[side] {
                let one = [0, 1, 2, 3].map(|p| &inp[p][i..i + 1]);
                self.process(&one, &mut [&mut out[0][i..i + 1]]);
                continue;
            }
            let before = self.y;
            let (line, bend) = (line[side] as f64, (self.k[side].1 * curve) as f64);
            self.y = glide(self.y, x, |d| line + d * bend);
            out[0][i] = self.y as f32;
            if self.y == before && steady & 1 == 1 {
                out[0][i..].fill(self.y as f32);
                break;
            }
        }
    }
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            let x = bi(inp[0][i], 1e9);
            if self.fresh {
                self.y = x as f64;
                self.fresh = false;
            }
            let side = ((x as f64) < self.y) as usize;
            let time = fin(inp[1 + side][i], 0.0, 1000.0);
            if self.k[side].0 != time {
                let k = if time > 0.0 {
                    smooth_coef(time * 0.25, self.sr)
                } else {
                    1.0
                };
                self.k[side] = (time, k);
            }
            let curve = fin(inp[3][i], 0.0, 1.0);
            let line = (1.0 / (time * self.sr).max(1e-3) * (1.0 - curve)) as f64;
            let bend = (self.k[side].1 * curve) as f64;
            self.y = glide(self.y, x, |d| line + d * bend);
            out[0][i] = self.y as f32;
        }
    }
    fn reset(&mut self) {
        self.y = 0.0;
        self.fresh = true;
    }
}

pub const QUANTIZE: KernelDef = KernelDef {
    kind: "quantize",
    title: "Quantize to scale",
    group: "modulation",
    doc: "Pulls a note number onto the nearest step of a scale. Config text is a scale name (major, minor, dorian, harmonic minor, minor pentatonic, blues, hirajoshi, …) or semitones like `0 3 5 7 10`.",
    inputs: &[
        port("note", 60.0, 0.0, 127.0, "note number, fractions welcome"),
        port("root", 0.0, 0.0, 11.0, "key: 0 = C"),
        port(
            "steps",
            0.0,
            -14.0,
            14.0,
            "moves the result by scale steps: 2 is a diatonic third",
        ),
        port(
            "hold",
            0.1,
            0.0,
            1.0,
            "resistance to flickering between neighbours, semitones",
        ),
        port("glide", 0.0, 0.0, 1.0, "seconds to slide to a new note"),
    ],
    outputs: &["note", "trig", "hz"],
    telemetry: "chosen note",
    make: |c, cfg| {
        Box::new(Quantize {
            sr: c.sample_rate,
            scale: parse_scale(cfg.text.as_deref().unwrap_or("major")),
            now: None,
            y: 60.0,
            seen: [f32::NAN; 4],
            hz: 0.0,
        })
    },
};

/// Named scales, in menu order.
pub const SCALES: &[(&str, &[u8])] = &[
    ("chromatic", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
    ("major", &[0, 2, 4, 5, 7, 9, 11]),
    ("minor", &[0, 2, 3, 5, 7, 8, 10]),
    ("harmonic minor", &[0, 2, 3, 5, 7, 8, 11]),
    ("melodic minor", &[0, 2, 3, 5, 7, 9, 11]),
    ("dorian", &[0, 2, 3, 5, 7, 9, 10]),
    ("phrygian", &[0, 1, 3, 5, 7, 8, 10]),
    ("lydian", &[0, 2, 4, 6, 7, 9, 11]),
    ("mixolydian", &[0, 2, 4, 5, 7, 9, 10]),
    ("locrian", &[0, 1, 3, 5, 6, 8, 10]),
    ("phrygian dominant", &[0, 1, 4, 5, 7, 8, 10]),
    ("double harmonic", &[0, 1, 4, 5, 7, 8, 11]),
    ("major pentatonic", &[0, 2, 4, 7, 9]),
    ("minor pentatonic", &[0, 3, 5, 7, 10]),
    ("blues", &[0, 3, 5, 6, 7, 10]),
    ("whole tone", &[0, 2, 4, 6, 8, 10]),
    ("diminished", &[0, 2, 3, 5, 6, 8, 9, 11]),
    ("hirajoshi", &[0, 2, 3, 7, 8]),
    ("in sen", &[0, 1, 5, 7, 10]),
    ("pelog", &[0, 1, 3, 7, 8]),
    ("fifths", &[0, 7]),
    ("octaves", &[0]),
];

fn parse_scale(text: &str) -> Vec<u8> {
    let name = text.trim().to_lowercase();
    if let Some((_, s)) = SCALES.iter().find(|(n, _)| *n == name) {
        return s.to_vec();
    }
    let mut v: Vec<u8> = text
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|t| t.parse::<u32>().ok())
        .map(|n| (n % 12) as u8)
        .collect();
    v.sort();
    v.dedup();
    if v.is_empty() {
        SCALES[1].1.to_vec()
    } else {
        v
    }
}

struct Quantize {
    sr: f32,
    scale: Vec<u8>,
    /// Scale step currently chosen, counted from the root in octave 0.
    now: Option<i32>,
    y: f64,
    /// The inputs `y` and `hz` were worked out from, if it wasn't gliding.
    seen: [f32; 4],
    hz: f32,
}

impl Quantize {
    fn pitch(&self, step: i32) -> f32 {
        let n = self.scale.len() as i32;
        (step.div_euclid(n) * 12 + self.scale[step.rem_euclid(n) as usize] as i32) as f32
    }
    fn nearest(&self, x: f32) -> i32 {
        let n = self.scale.len() as i32;
        let base = (x / 12.0).floor() as i32 * n;
        (base - 1..=base + n)
            .min_by(|a, b| {
                (self.pitch(*a) - x)
                    .abs()
                    .total_cmp(&(self.pitch(*b) - x).abs())
            })
            .unwrap_or(base)
    }
}

impl Kernel for Quantize {
    fn process(&mut self, inp: &[&[f32]], out: &mut [&mut [f32]]) {
        for i in 0..out[0].len() {
            // Most notes stand still most of the time.
            let ins = [inp[0][i], inp[1][i], inp[2][i], inp[3][i]];
            if ins == self.seen && inp[4][i] <= 0.0 {
                (out[0][i], out[1][i], out[2][i]) = (self.y as f32, 0.0, self.hz);
                continue;
            }
            let root = bi(inp[1][i], 128.0).round();
            let x = bi(inp[0][i], 1000.0) - root;
            let keep = fin(inp[3][i], 0.0, 12.0);
            let mut trig = 0.0;
            let step = match self.now {
                // Nothing within reach can be nearer: skip the search.
                Some(s) if (self.pitch(s) - x).abs() <= 0.5 + 0.5 * keep => s,
                was => {
                    let s = self.nearest(x);
                    let closer = |w: i32| (self.pitch(w) - x).abs() - (self.pitch(s) - x).abs();
                    match was {
                        Some(w) if closer(w) <= keep => w,
                        _ => {
                            trig = 1.0;
                            self.now = Some(s);
                            s
                        }
                    }
                }
            };
            let note = self.pitch(step + bi(inp[2][i], 200.0).round() as i32) + root;
            let time = fin(inp[4][i], 0.0, 100.0);
            if time > 0.0 {
                let k = 4.0 / (time as f64 * self.sr as f64);
                self.y = glide(self.y, note, |d| d * k);
                self.seen[0] = f32::NAN;
            } else {
                self.y = note as f64;
                self.seen = ins;
            }
            self.hz = note_to_hz(self.y as f32);
            out[0][i] = self.y as f32;
            out[1][i] = trig;
            out[2][i] = self.hz;
        }
    }
    fn reset(&mut self) {
        self.now = None;
        self.y = 60.0;
        self.seen = [f32::NAN; 4];
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        match out.first_mut() {
            Some(o) => {
                *o = self.y as f32;
                1
            }
            None => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SamplePool;
    use crate::osc::measure::*;
    use crate::testkit::*;
    const SR: f32 = 48_000.0;

    fn go(kind: &str, cfg: &Config, inputs: &[(&str, &[f32])], n: usize) -> Vec<Vec<f32>> {
        let mut k = make(kind, cfg, SR, &SamplePool::default());
        run(kind, k.as_mut(), inputs, n)
    }
    fn text(t: &str) -> Config {
        Config {
            text: Some(t.into()),
            ..Default::default()
        }
    }

    #[test]
    fn slow_glides_arrive_in_tune() {
        // (kernel, port, seconds, curve, note to begin with)
        let cases = [("slew", "up", 5.0f32, None, 60.0f32), ("slew", "up", 5.0, Some(0.0), 71.0), ("quantize", "glide", 1.0, None, 60.0)];
        for (kind, port, seconds, more, from) in cases {
            let up: Vec<f32> = [from].into_iter().chain(std::iter::repeat_n(72.0, 700_000)).collect();
            let sr = 96_000.0;
            let mut k = make(kind, &text("chromatic"), sr, &SamplePool::default());
            let name = if kind == "slew" { "in" } else { "note" };
            let time = [seconds];
            let mut ins: Vec<(&str, &[f32])> = vec![(name, &up), (port, &time)];
            let flat = [more.unwrap_or(1.0)];
            if kind == "slew" {
                ins.push(("curve", &flat));
            }
            let o = run(kind, k.as_mut(), &ins, 700_000);
            let cents = 100.0 * (72.0 - o[0][699_999]);
            println!("{kind} {seconds} s, curve {more:?}: {cents:.2} cents short");
            // The curved ones creep: e⁻²⁹ or e⁻⁵ of an octave is left.
            assert!(cents.abs() < 12.0 * 100.0 * 0.004, "{kind}: {cents}");
        }
    }

    #[test]
    fn pulses_count_and_stay_clean() {
        let o = go(
            "pulse.train",
            &Config::default(),
            &[("hz", &[10.0])],
            96_000,
        );
        assert_eq!(o[1].iter().sum::<f32>(), 20.0);
        assert!((peak(&o[0]) - 1.0).abs() < 0.05);
        let o = go(
            "pulse.train",
            &Config::default(),
            &[("hz", &[1234.5])],
            70_000,
        );
        let a = alias_db(&o[0][2000..], 1234.5, SR);
        println!("pulse train alias {a:.0}, dc {}", mean(&o[0]));
        assert!(a < -70.0 && mean(&o[0]).abs() < 1e-3);
        let o = go(
            "pulse.train",
            &Config::default(),
            &[("hz", &[100.0]), ("jitter", &[1.0])],
            480_000,
        );
        let n = o[1].iter().sum::<f32>();
        assert!((n - 1000.0).abs() < 120.0, "{n}");
        let mut t = vec![0.0; 4800];
        t[0] = 1.0;
        let o = go("click", &Config::default(), &[("trig", &t)], 4800);
        assert!(
            peak(&o[0]) > 0.4 && peak(&o[0]) < 1.2 && peak(&o[0][600..]) < 1e-3,
            "{}",
            peak(&o[0])
        );
    }

    #[test]
    fn steps_follow_the_song() {
        let cfg = Config {
            points: vec![[1.0, 0.5], [2.0, 1.0], [3.0, 0.5], [4.0, 0.0]],
            ..Default::default()
        };
        // 120 bpm, sixteenths of 6000 frames.
        let beats: Vec<f32> = (0..48_000).map(|i| i as f32 / 24_000.0).collect();
        let o = go("steps", &cfg, &[("beats", &beats)], 48_000);
        let trigs: Vec<usize> = (0..48_000).filter(|i| o[2][*i] > 0.0).collect();
        println!("{trigs:?}");
        // Step 3 is reached by a tie, step 4 rests.
        assert_eq!(trigs.len(), 4);
        assert!(
            trigs[0] < 3
                && (trigs[1] as i32 - 6000).abs() < 3
                && (trigs[2] as i32 - 24_000).abs() < 3
        );
        assert_eq!(o[1][4000], 0.0);
        assert!(o[1][11_990] == 1.0 && o[1][12_010] == 1.0);
        assert!((o[0][15_000] - 3.0).abs() < 0.05 && max_step(&o[0][11_000..14_000]) < 0.01);
        // Swing moves only the off steps.
        let o = go(
            "steps",
            &cfg,
            &[("beats", &beats), ("swing", &[1.0])],
            48_000,
        );
        let trigs: Vec<usize> = (0..48_000).filter(|i| o[2][*i] > 0.0).collect();
        assert!((trigs[1] as i32 - 9000).abs() < 3 && (trigs[2] as i32 - 24_000).abs() < 3);
        // A stopped song holds no notes.
        let o = go("steps", &cfg, &[("beats", &[3.0])], 48_000);
        assert!(o[1][10_000..].iter().all(|g| *g == 0.0));
    }

    #[test]
    fn scales() {
        let note: Vec<f32> = (0..1200).map(|i| 60.0 + i as f32 / 100.0).collect();
        let o = go(
            "quantize",
            &text("major"),
            &[("note", &note), ("hold", &[0.0])],
            1200,
        );
        let mut seen: Vec<i32> = o[0].iter().map(|n| *n as i32 - 60).collect();
        seen.dedup();
        assert_eq!(seen, [0, 2, 4, 5, 7, 9, 11, 12]);
        let o = go(
            "quantize",
            &text("0 3 7"),
            &[("note", &[66.0]), ("root", &[2.0])],
            10,
        );
        assert_eq!(o[0][5], 65.0);
        let o = go(
            "quantize",
            &text("major"),
            &[("note", &[60.0]), ("steps", &[2.0])],
            10,
        );
        assert_eq!(o[0][5], 64.0);
        assert!((o[2][5] - 329.63).abs() < 0.01);
        // Noise around a boundary doesn't flicker.
        let mut r = Rng::new(1);
        let n: Vec<f32> = (0..5000).map(|_| 61.0 + 0.04 * r.bipolar()).collect();
        let o = go("quantize", &text("major"), &[("note", &n)], 5000);
        assert_eq!(o[1].iter().sum::<f32>(), 1.0);
    }

    #[test]
    fn quantizer_wakes_from_rest() {
        // Standing inputs take a short cut; any of them moving must end it.
        let when = |from: usize, a: f32, b: f32| -> Vec<f32> { (0..400).map(|i| if i < from { a } else { b }).collect() };
        let (note, root, steps) = (when(100, 60.0, 64.2), when(200, 0.0, 2.0), when(300, 0.0, 1.0));
        let o = go("quantize", &text("major"), &[("note", &note), ("root", &root), ("steps", &steps)], 400);
        assert_eq!([o[0][99], o[0][100], o[0][199], o[0][299], o[0][300]], [60.0, 64.0, 64.0, 64.0, 66.0]);
        assert_eq!((o[1][50], o[1][100], o[1][150]), (0.0, 1.0, 0.0));
        assert!((o[2][199] - note_to_hz(64.0)).abs() < 1e-3 && (o[2][399] - note_to_hz(66.0)).abs() < 1e-3);
    }

    #[test]
    fn hold_and_slew() {
        let ramp: Vec<f32> = (0..1000).map(|i| i as f32 / 1000.0).collect();
        let t: Vec<f32> = (0..1000).map(|i| (i % 100 < 10) as u8 as f32).collect();
        let o = go(
            "s&h",
            &Config::default(),
            &[("in", &ramp), ("trig", &t)],
            1000,
        );
        assert_eq!(o[0][250], ramp[200]);
        assert_eq!(o[1][250], ramp[209]);
        let step: Vec<f32> = (0..48_000).map(|i| (i > 0) as u8 as f32).collect();
        for curve in [0.0, 1.0] {
            let o = go(
                "slew",
                &Config::default(),
                &[("in", &step), ("up", &[0.5]), ("curve", &[curve])],
                48_000,
            );
            assert!((0.45..0.99).contains(&o[0][12_000]) && (o[0][25_000] - 1.0).abs() < 0.03);
        }
    }

    /// The shortcut of a click that has rung out gives the same sound, also
    /// in the strikes after it.
    #[test]
    fn a_click_rests_unheard() {
        let build = || make("click", &Config::default(), SR, &SamplePool::default());
        let (mut plain, mut quick) = (build(), build());
        let (mut heard, mut rested) = (0, 0);
        for block in 0..1200 {
            let trig = [(block % 400 == 3) as u8 as f32; 64];
            let ports = [trig, [0.9; 64], [2500.0; 64], [0.02; 64], [0.5; 64]];
            let ins: Vec<&[f32]> = ports.iter().map(|p| &p[..]).collect();
            let (mut a, mut b) = ([1.0; 64], [1.0; 64]);
            plain.process(&ins, &mut [&mut a]);
            quick.process_steady(0b11111, &ins, &mut [&mut b]);
            assert!(a.iter().zip(&b).all(|(x, y)| x == y), "block {block}");
            if a.iter().all(|x| *x == 0.0) { rested += 1 } else { heard += 1 }
        }
        assert!(heard > 30 && rested > 600, "{heard} blocks heard, {rested} at rest");
    }
}
