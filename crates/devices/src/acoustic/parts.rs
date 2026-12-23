//! Sub-patches and shorthands shared by the played instruments (this module
//! and `keys`). Someone who has understood the "vibrato" or the "room" of one
//! instrument finds the same thing in the next.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Chip, ParamSpec, Patch, PatchBuilder, Sig, Unit};

pub type B = PatchBuilder;

// ---- knobs ----------------------------------------------------------------

pub fn pct(name: &str, default: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, 0.0, 1.0).unit(Unit::Percent).doc(doc)
}
pub fn secs(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max).log().unit(Unit::Seconds).doc(doc)
}
pub fn db(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max).unit(Unit::Db).doc(doc)
}
pub fn choice(name: &str, default: usize, names: &[&str], doc: &str) -> ParamSpec {
    ParamSpec::choice(name, default, names).doc(doc)
}
pub fn switch(name: &str, on: bool, doc: &str) -> ParamSpec {
    ParamSpec::switch(name, on).doc(doc)
}

// ---- builder shorthands ----------------------------------------------------

/// What instrument patches say over and over.
pub trait Craft {
    /// A native node with some ports wired and others set to fixed values.
    fn part(&mut self, key: &str, kind: &str, mode: u32, wires: &[(&str, Sig)], set: &[(&str, f32)]) -> Chip;
    /// `from` where x is 0, `to` where it is 1, a line in between and beyond.
    fn line(&mut self, x: Sig, from: f32, to: f32) -> Sig;
    /// Like [`line`](Self::line) in equal ratios: for times and frequencies.
    fn ratio(&mut self, x: Sig, from: f32, to: f32) -> Sig;
    /// 1 − x
    fn flip(&mut self, x: Sig) -> Sig;
    fn limit(&mut self, x: Sig, lo: f32, hi: f32) -> Sig;
    /// The value a `choice` knob picks from a list.
    fn pick(&mut self, choice: Sig, values: &[f32]) -> Sig;
    /// x² for x ≥ 0: gives a knob more room at the quiet end.
    fn square(&mut self, x: Sig) -> Sig;
    fn stereo_out(&mut self, l: Sig, r: Sig);
    /// Add up all voices, both sides.
    fn collect(&mut self, voice: &[Sig]) -> [Sig; 2];
}

impl Craft for PatchBuilder {
    fn part(&mut self, key: &str, kind: &str, mode: u32, wires: &[(&str, Sig)], set: &[(&str, f32)]) -> Chip {
        let mut all = wires.to_vec();
        for (port, v) in set {
            all.push((port, self.konst(*v)));
        }
        self.kernel(key, kind, Config { mode, ..Default::default() }, &all)
    }
    fn line(&mut self, x: Sig, from: f32, to: f32) -> Sig {
        let x = self.scale(x, to - from);
        if from == 0.0 { x } else { self.offset(x, from) }
    }
    fn ratio(&mut self, x: Sig, from: f32, to: f32) -> Sig {
        let octaves = self.scale(x, (to / from).log2());
        let r = self.exp2(octaves);
        self.scale(r, from)
    }
    fn flip(&mut self, x: Sig) -> Sig {
        let one = self.konst(1.0);
        self.sub(one, x)
    }
    fn limit(&mut self, x: Sig, lo: f32, hi: f32) -> Sig {
        let (lo, hi) = (self.konst(lo), self.konst(hi));
        self.clamp(x, lo, hi)
    }
    fn pick(&mut self, choice: Sig, values: &[f32]) -> Sig {
        let mut out = self.konst(values[0]);
        for (k, v) in values.iter().enumerate().skip(1) {
            let from = self.konst(k as f32 - 0.5);
            let on = self.gt(choice, from);
            let v = self.konst(*v);
            out = self.select(on, v, out);
        }
        out
    }
    fn square(&mut self, x: Sig) -> Sig {
        self.mul(x, x)
    }
    fn stereo_out(&mut self, l: Sig, r: Sig) {
        self.output("left", l);
        self.output("right", r);
    }
    fn collect(&mut self, voice: &[Sig]) -> [Sig; 2] {
        let (l, r) = (self.voice_sum(voice[0]), self.voice_sum(voice[1]));
        [self.label(l, "all notes left"), self.label(r, "all notes right")]
    }
}

// ---- sub-patches ------------------------------------------------------------

/// Note number → Hz.
pub fn pitch() -> Arc<Patch> {
    let mut b = B::new("pitch");
    let note = b.input("note");
    let from_a = b.offset(note, -69.0);
    let hz = b.ratio(from_a, 440.0, 440.0 * 2f32.powf(1.0 / 12.0));
    b.output("hz", hz);
    b.build()
}

/// The hand: velocity bent towards an even level as `dynamics` goes down.
pub fn touch(dynamics: f32) -> Arc<Patch> {
    let mut b = B::new("touch");
    let vel = b.voice_velocity();
    let amount = b.knob(
        ParamSpec::new("dynamics", dynamics, 0.0, 1.5)
            .unit(Unit::Percent)
            .doc("How strongly the touch shapes loudness and tone; at 0 every note is played alike."),
    );
    let off = b.offset(vel, -0.75);
    let off = b.mul(off, amount);
    let v = b.offset(off, 0.75);
    let v = b.limit(v, 0.03, 1.0);
    b.output("velocity", v);
    b.build()
}

/// How a maker balances the compass: decibels per octave below and above
/// middle C, as a gain.
pub fn key_gain(below: f32, above: f32) -> Arc<Patch> {
    let mut b = B::new("key balance");
    let note = b.voice_note();
    let away = b.offset(note, -60.0);
    let zero = b.konst(0.0);
    let (up, down) = (b.max(away, zero), b.min(away, zero));
    let up = b.scale(up, above / 12.0);
    let down = b.scale(down, -below / 12.0);
    let level = b.add(up, down);
    let gain = b.ratio(level, 1.0, 10f32.powf(0.05));
    b.output("gain", gain);
    b.build()
}

/// [`key_gain`] applied to a mono signal.
pub fn key_balance(below: f32, above: f32) -> Arc<Patch> {
    let mut b = B::new("key balance");
    let x = b.input("in");
    let gain = b.instance1("gain", &key_gain(below, above), &[]);
    let y = b.mul(x, gain);
    b.output("out", y);
    b.build()
}

/// A number between −1 and 1 that belongs to the key, not to the strike: the
/// same key is always off in the same way, like in a real instrument.
pub fn key_lottery() -> Arc<Patch> {
    let mut b = B::new("key lottery");
    let note = b.voice_note();
    let half = b.offset(note, 0.5);
    let key = b.floor(half);
    let turn = b.scale(key, 0.381_966);
    let x = b.sin2pi(turn);
    b.output("dice", x);
    b.build()
}

/// Vibrato that sets in once a note has settled. Output in semitones. The mod
/// wheel and aftertouch deepen it.
pub fn vibrato(depth: f32, rate: f32, delay: f32) -> Arc<Patch> {
    let mut b = B::new("vibrato");
    let (trig, dice) = (b.voice_trigger(), b.voice_random());
    let depth = b.knob(pct("vibrato", depth, "How far the pitch swings; the mod wheel and pressure add more."));
    let rate = b.knob(ParamSpec::new("vibrato rate", rate, 3.0, 8.0).unit(Unit::Hz).doc("How fast the hand moves."));
    let delay = b.knob(ParamSpec::new("vibrato delay", delay, 0.0, 2.0).unit(Unit::Seconds).doc("How long a note stays straight before the vibrato has grown in."));
    // No two notes swing at quite the same speed.
    let uneven = b.line(dice, 1.0, 1.06);
    let rate = b.mul(rate, uneven);
    let swing = b.part("swing", "lfo", 0, &[("hz", rate), ("trig", trig), ("fade", delay)], &[]);
    let (wheel, press) = (b.mod_wheel(), b.voice_pressure());
    let hand = b.max(wheel, press);
    let hand = b.label(hand, "hand");
    let more = b.scale(hand, 0.7);
    let depth = b.add(depth, more);
    let depth = b.scale(depth, 0.45);
    let bend = b.mul(swing.first(), depth);
    b.output("semitones", bend);
    b.build()
}

/// A slow swell that every note begins anew: up, stay, down, in seconds.
/// One that went on from where the last note left it would make repeated
/// notes louder and louder.
pub fn growth(b: &mut B, [up, stay, down]: [f32; 3]) -> Sig {
    let points = vec![[0.0, 0.0], [up, 1.0], [up + stay, 1.0], [up + stay + down, 0.0]];
    let trig = b.voice_trigger();
    b.kernel("growth", "env.points", Config { points, ..Default::default() }, &[("trig", trig)]).first()
}

/// Seats a voice on stage: low notes to one side, high ones to the other, as
/// far as `width` goes. Mono voices are wired to both inputs.
pub fn seat(low_left: bool) -> Arc<Patch> {
    let mut b = B::new("seat");
    let (l, r) = (b.input("left"), b.input("right"));
    let width = b.input("width");
    let note = b.voice_note();
    let from_middle = b.offset(note, -60.0);
    let side = b.scale(from_middle, if low_left { 1.0 / 28.0 } else { -1.0 / 28.0 });
    let side = b.limit(side, -1.0, 1.0);
    let side = b.mul(side, width);
    let side = b.scale(side, 0.85);
    let (right, left) = (b.offset(side, 1.0), b.flip(side));
    let (left, right) = (b.sqrt(left), b.sqrt(right));
    let (l, r) = (b.mul(l, left), b.mul(r, right));
    b.stereo_out(l, r);
    b.build()
}

/// Microphones closer together or further apart: 0 is mono, about 40 % leaves
/// the picture alone, more widens it. What a mono speaker plays never changes.
pub fn spread() -> Arc<Patch> {
    let mut b = B::new("spread");
    let (l, r) = (b.input("left"), b.input("right"));
    let width = b.input("width");
    let mid = b.add(l, r);
    let mid = b.scale(mid, 0.5);
    let side = b.sub(l, r);
    let far = b.scale(width, 1.6 * 1.6);
    let side = b.mul(side, far);
    let side = b.scale(side, 0.5);
    let (l, r) = (b.add(mid, side), b.sub(mid, side));
    b.stereo_out(l, r);
    b.build()
}

/// Wood, felt and bridges carry high tones faster than low ones, so a pluck
/// leaves the instrument as a tiny chirp instead of a needle. Level and tone
/// stay the same, the peaks come down.
pub fn grain(hz: f32) -> Arc<Patch> {
    let mut b = B::new("grain of the wood");
    let (l, r) = (b.input("left"), b.input("right"));
    let l = b.part("left", "allpass", 11, &[("in", l)], &[("freq", hz)]);
    let r = b.part("right", "allpass", 11, &[("in", r)], &[("freq", hz)]);
    b.stereo_out(l.first(), r.first());
    b.build()
}

/// The room everybody sits in. `decay` is the time of the default size.
pub fn space(amount: f32, size: f32, damping: f32) -> Arc<Patch> {
    let mut b = B::new("space");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct("room", amount, "How much of the room you hear around the instrument."));
    let size = b.knob(ParamSpec::new("room size", size, 0.0, 1.0).unit(Unit::Percent).doc("From a booth through a studio to a stage."));
    let metres = b.ratio(size, 2.5, 18.0);
    let decay = b.ratio(size, 0.25, 2.2);
    let mix = b.scale(amount, 0.6);
    let room = b.part(
        "room",
        "room",
        0,
        &[("left", l), ("right", r), ("size", metres), ("decay", decay), ("mix", mix)],
        &[("distance", 0.5), ("damping", damping), ("low cut", 140.0), ("high cut", 9000.0)],
    );
    // Turning up the room should not turn down the instrument.
    let makeup = b.line(amount, 1.0, 1.5);
    let (l, r) = (b.mul(room.out("left"), makeup), b.mul(room.out("right"), makeup));
    b.stereo_out(l, r);
    b.build()
}

/// The last box: overall level. `trim` brings the instrument to house level.
pub fn output(trim: f32) -> Arc<Patch> {
    let mut b = B::new("output");
    let (l, r) = (b.input("left"), b.input("right"));
    let level = b.knob(db("level", 0.0, -24.0, 12.0, "Overall loudness."));
    let trimmed = b.offset(level, trim);
    let gain = b.ratio(trimmed, 1.0, 10f32.powf(0.05));
    let (l, r) = (b.mul(l, gain), b.mul(r, gain));
    b.stereo_out(l, r);
    b.build()
}

/// The small noise of a key coming back up: jack, damper, plectrum.
pub fn let_go(name: &str, tone: f32, length: f32, noise: f32) -> Arc<Patch> {
    let mut b = B::new(name);
    let level = b.input("level");
    let gate = b.voice_gate();
    let up = b.flip(gate);
    let tick = b.part("tick", "click", 0, &[("trig", up), ("level", level)], &[("tone", tone), ("length", length), ("noise", noise)]);
    b.output("out", tick.first());
    b.build()
}

/// Open strings that nobody plays: tuned combs that only answer when
/// something near their own overtones sounds.
pub fn sympathetic(notes: &[f32]) -> Arc<Patch> {
    let mut b = B::new("sympathetic strings");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.input("amount");
    let both = b.add(l, r);
    let mut sides = [Vec::new(), Vec::new()];
    for (k, note) in notes.iter().enumerate() {
        let string = b.part(
            &format!("open string {}", k + 1),
            "comb",
            0,
            &[("in", both)],
            &[("freq", 440.0 * ((note - 69.0) / 12.0).exp2()), ("feedback", 0.985), ("damp", 0.5)],
        );
        sides[k % 2].push(string.out("tap"));
    }
    let gain = b.scale(amount, 0.09);
    let mut heard = Vec::new();
    for (name, strings) in ["left", "right"].iter().zip(&sides) {
        let sum = b.sum(strings);
        // Nothing below the lowest string, or the bank turns to mud.
        let clear = b.part(&format!("no mud {name}"), "eqband", 3, &[("in", sum)], &[("freq", 170.0)]);
        heard.push(b.mul(clear.first(), gain));
    }
    // Each side also hears a little of the other's strings.
    let (cl, cr) = (b.scale(heard[1], 0.35), b.scale(heard[0], 0.35));
    let (sl, sr) = (b.add(heard[0], cl), b.add(heard[1], cr));
    let (l, r) = (b.add(l, sl), b.add(r, sr));
    b.stereo_out(l, r);
    b.build()
}
