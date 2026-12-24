//! Loop pedal.

use super::parts::*;
use crate::kernel::{Config, MakeCtx};
use crate::math::clean;

effect! { Looper, "looper", "Looper", "time",
    "Loop pedal, up to 30 s. Hold `record` to capture a phrase; it plays from the moment you let go. Hold it again to layer on top. The seam is crossfaded. Layers can only be added at speed 1.",
    "0 empty, 1 recording, 2 playing, 3 layering; position 0..1; loop length (s)";
    RECORD = "record", 0.0, 0.0, 1.0, "above 0.5: record, or layer onto a finished loop";
    PLAY = "play", 1.0, 0.0, 1.0, "above 0.5 the loop is heard";
    CLEAR = "clear", 0.0, 0.0, 1.0, "rising past 0.5 forgets the loop";
    SPEED = "speed", 1.0, -2.0, 2.0, "playback speed; negative runs backwards";
    KEEP = "keep", 1.0, 0.0, 1.0, "how much of the old layers survives while layering";
    LEVEL = "level", 1.0, 0.0, 1.5, "loudness of the loop";
}

const LONGEST: f32 = 30.0;
/// Fades at the seam and around layers, in seconds.
const FADE: f32 = 0.006;

#[derive(Clone, Copy, PartialEq)]
enum State {
    Empty,
    Recording,
    Playing,
}

struct Looper {
    sr: f32,
    tape: [Vec<f32>; 2],
    state: State,
    len: usize,
    at: f64,
    /// Frames of input still to be blended into the start of the loop.
    seam: usize,
    fade: usize,
    /// 0..1 envelopes of layering and playback.
    layer: f32,
    heard: f32,
    armed: bool,
    clearing: bool,
}

impl Looper {
    fn close(&mut self) {
        self.len = self.len.max(2 * self.fade);
        self.at = 0.0;
        self.seam = self.fade;
        self.state = State::Playing;
        self.armed = false;
    }

    /// Input goes on for a moment after the end; it fades out while the
    /// start of the loop fades in, so the end runs into the start. A
    /// straight blend: a held note must not swell at the seam.
    fn blend_seam(&mut self, x: Frame) {
        let i = self.fade - self.seam;
        let t = (i as f32 + 0.5) / self.fade as f32;
        for (tape, x) in self.tape.iter_mut().zip(x) {
            tape[i] = tape[i] * t + x * (1.0 - t);
        }
        self.seam -= 1;
    }

    fn read(&self) -> Frame {
        let k = self.at as usize % self.len;
        let t = (self.at - self.at.floor()) as f32;
        let n = self.len;
        let at = |c: usize, i: usize| self.tape[c][i % n];
        [0, 1].map(|c| crate::math::hermite(at(c, k + n - 1), at(c, k), at(c, k + 1), at(c, k + 2), t))
    }
}

impl Fx<N> for Looper {
    const RAW: &'static [usize] = &[RECORD, PLAY, CLEAR];

    fn new(c: &MakeCtx, _: &Config) -> Self {
        let sr = c.sample_rate;
        let room = (LONGEST * sr) as usize;
        Self {
            sr,
            tape: [vec![0.0; room], vec![0.0; room]],
            state: State::Empty,
            len: 0,
            at: 0.0,
            seam: 0,
            fade: (FADE * sr) as usize,
            layer: 0.0,
            heard: 0.0,
            armed: false,
            clearing: false,
        }
    }

    fn update(&mut self, _: &Ctl<N>) {}

    fn run(&mut self, c: &mut Ctl<N>, x: &[Frame], y: &mut [Frame]) {
        let step = 1.0 / self.fade as f32;
        for (x, y) in x.iter().zip(y) {
            c.tick();
            let record = c.v[RECORD] > 0.5;
            self.clearing |= c.v[CLEAR] > 0.5 && self.state != State::Empty;
            // Let go once before layering, or the end of the first take
            // would already be the start of the next.
            self.armed |= !record;

            let mut out = [0.0; 2];
            match self.state {
                State::Empty if record && self.armed && c.v[CLEAR] <= 0.5 => {
                    self.state = State::Recording;
                    self.len = 0;
                    self.heard = 0.0;
                }
                State::Recording if !record || self.clearing || self.len == self.tape[0].len() => self.close(),
                _ => {}
            }
            match self.state {
                State::Empty => {}
                State::Recording => {
                    self.tape[0][self.len] = x[0];
                    self.tape[1][self.len] = x[1];
                    self.len += 1;
                }
                State::Playing => {
                    if self.seam > 0 {
                        self.blend_seam(*x);
                    }
                    let layering = record && self.armed && c.v[SPEED] == 1.0 && self.seam == 0;
                    self.layer = (self.layer + if layering { step } else { -step }).clamp(0.0, 1.0);
                    // Another speed waits until the layer has faded out on the
                    // tape, or its hard end would click for good.
                    let speed = if self.layer > 0.0 { 1.0 } else { c.v[SPEED] };
                    if speed == 1.0 {
                        self.at = self.at.round() % self.len as f64;
                    }
                    let audible = c.v[PLAY] > 0.5 && !self.clearing;
                    self.heard = (self.heard + if audible { step } else { -step }).clamp(0.0, 1.0);

                    let g = self.heard * c.v[LEVEL];
                    out = self.read().map(|v| v * g);
                    if self.layer > 0.0 {
                        let i = self.at as usize % self.len;
                        let keep = 1.0 - self.layer * (1.0 - c.v[KEEP]);
                        for (tape, x) in self.tape.iter_mut().zip(x) {
                            tape[i] = clean(tape[i] * keep + x * self.layer);
                        }
                    }
                    self.at = (self.at + speed as f64).rem_euclid(self.len as f64);
                    if self.clearing && self.heard == 0.0 {
                        self.state = State::Empty;
                        self.clearing = false;
                        self.layer = 0.0;
                        self.armed = false;
                    }
                }
            }
            *y = [x[0] + out[0], x[1] + out[1]];
        }
    }

    fn reset(&mut self) {
        // The tape is only ever read where it was recorded since.
        self.state = State::Empty;
        self.len = 0;
        self.at = 0.0;
        self.seam = 0;
        self.layer = 0.0;
        self.heard = 0.0;
        self.armed = false;
        self.clearing = false;
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let state = match self.state {
            State::Empty => 0.0,
            State::Recording => 1.0,
            State::Playing if self.layer > 0.0 => 3.0,
            State::Playing => 2.0,
        };
        fill(out, &[state, (self.at / self.len.max(1) as f64) as f32, self.len as f32 / self.sr])
    }
}
