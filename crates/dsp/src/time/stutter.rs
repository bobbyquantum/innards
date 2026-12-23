//! Beat repeat.

use super::parts::*;
use crate::kernel::{Config, MakeCtx};
use crate::math::{exp2, sin2pi};

effect! { Stutter, "stutter", "Stutter", "time",
    "While the gate is up, the first `length` seconds after it opened repeat over and over. Pitch, level and length can change with every repeat for falls, risers and rolls. New settings take effect at the next repeat.",
    "active 0/1, position in the slice 0..1, repeat number, slice length (s)";
    GATE = "gate", 0.0, 0.0, 1.0, "above 0.5: repeat; the sound passes when it falls";
    LENGTH = "length", 0.125, 0.005, 4.0, "slice length in seconds";
    PITCH = "pitch", 0.0, -12.0, 12.0, "semitones added with every repeat";
    DECAY = "decay", 0.0, 0.0, 1.0, "level lost with every repeat";
    SHRINK = "shrink", 0.0, 0.0, 0.5, "how much shorter every repeat gets";
    REVERSE = "reverse", 0.0, 0.0, 1.0, "above 0.5 repeats play backwards";
}

/// Longest slice, in seconds.
const LONGEST: f32 = 4.0;
/// Crossfade between repeats, in seconds.
const FADE: f32 = 0.003;
/// Shortest repeat that still leaves room for the fades.
const SHORTEST: f32 = 0.006;

/// One pass over the slice.
#[derive(Clone, Copy, Default)]
struct Repeat {
    /// Source position in samples from the start of the slice.
    at: f64,
    /// Source samples per frame, negative when reversed.
    rate: f64,
    /// Source samples left before it must fade out.
    left: f64,
    gain: f32,
    /// Envelope 0..1 and whether it is still opening.
    env: f32,
    open: bool,
}

struct Stutter {
    sr: f32,
    rings: [Ring; 2],
    /// Frames recorded since the gate rose.
    recorded: usize,
    room: usize,
    active: bool,
    /// Frames into the current pass, and its length.
    at: f32,
    len: f32,
    count: u32,
    live: f32,
    repeats: [Repeat; 2],
}

impl Stutter {
    fn start(&mut self, length: f32) {
        self.active = true;
        self.recorded = 0;
        self.at = 0.0;
        self.len = length;
        self.count = 0;
        self.repeats.iter_mut().for_each(|r| r.open = false);
    }

    fn next(&mut self, c: &Ctl<N>) {
        self.count += 1;
        let k = self.count as f32;
        let source = (c.target(LENGTH) * self.sr).min(self.recorded as f32);
        let len = source * (1.0 - c.target(SHRINK)).powf(k - 1.0);
        self.len = len.max(SHORTEST * self.sr);
        self.at = 0.0;
        let rate = exp2((c.target(PITCH) * k / 12.0).clamp(-3.0, 3.0)) as f64;
        let back = c.on(REVERSE);
        self.repeats.swap(0, 1);
        self.repeats[1].open = false;
        self.repeats[0] = Repeat {
            at: if back { source as f64 - 1.0 } else { 0.0 },
            rate: if back { -rate } else { rate },
            left: source as f64 - FADE as f64 * self.sr as f64 * rate,
            gain: (1.0 - c.target(DECAY)).powf(k),
            env: 0.0,
            open: true,
        };
    }
}

impl Fx<N> for Stutter {
    const RAW: &'static [usize] = &[GATE];

    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        let room = ((LONGEST + 0.05) * sr) as usize;
        Self {
            sr,
            rings: [Ring::new(room), Ring::new(room)],
            recorded: 0,
            room,
            active: false,
            at: 0.0,
            len: 0.0,
            count: 0,
            live: 1.0,
            repeats: Default::default(),
        }
    }

    fn update(&mut self, _: &Ctl<N>) {}

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        let step = 1.0 / (FADE * self.sr);
        for (x, y) in x.iter().zip(y) {
            c.tick();
            let gate = c.v[GATE] > 0.5;
            if gate && !self.active {
                self.start(c.target(LENGTH) * self.sr);
            } else if !gate {
                self.active = false;
                self.repeats.iter_mut().for_each(|r| r.open = false);
            }
            // The slice must survive for as long as the gate is up.
            if !self.active || self.recorded < self.room {
                self.rings[0].push(x[0]);
                self.rings[1].push(x[1]);
                self.recorded += 1;
            }
            if self.active {
                // A length turned down mid-pass cuts the pass short.
                let len = if self.count == 0 { c.target(LENGTH) * self.sr } else { self.len };
                if self.at >= len {
                    self.next(c);
                }
                self.at += 1.0;
            }

            let live = !self.active || self.count == 0;
            self.live = (self.live + if live { step } else { -step }).clamp(0.0, 1.0);
            let g = sin2pi(0.25 * self.live);
            let mut out = [x[0] * g, x[1] * g];
            for r in &mut self.repeats {
                r.env = (r.env + if r.open { step } else { -step }).clamp(0.0, 1.0);
                if r.env == 0.0 {
                    continue;
                }
                let delay = self.recorded as f64 - 1.0 - r.at;
                let g = r.gain * sin2pi(0.25 * r.env);
                out[0] += g * self.rings[0].read(delay);
                out[1] += g * self.rings[1].read(delay);
                r.at += r.rate;
                r.left -= r.rate.abs();
                // Pitched-up passes run out of slice early.
                if r.left <= 0.0 && r.rate.abs() > 1.0 {
                    r.open = false;
                }
            }
            *y = out;
        }
    }

    fn reset(&mut self) {
        self.rings.iter_mut().for_each(Ring::clear);
        self.active = false;
        self.recorded = 0;
        self.live = 1.0;
        self.at = 0.0;
        self.len = 0.0;
        self.count = 0;
        self.repeats = Default::default();
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let on = self.active as u32 as f32;
        let at = if self.active { (self.at / self.len.max(1.0)).min(1.0) } else { 0.0 };
        fill(out, &[on, at, self.count as f32, self.len / self.sr])
    }
}
