//! Casting, performance and finishing: the boxes between a lyric and a
//! finished vocal.

use std::sync::Arc;

use innards_dsp::Config;
use innards_dsp::singer::Preset as Person;
use innards_engine::{Chip, Patch, PatchBuilder, Sig, Unit};

pub use crate::effects::parts::*;

/// Ports of the singer kernel that make one person sound different from
/// another, in the order they travel between the boxes.
pub const TRAITS: [&str; 15] = [
    "breath", "vibrato", "vibrato rate", "vibrato delay", "tension", "gender", "brightness", "growl", "drift", "ring",
    "scoop", "phrasing", "attack", "register", "breaths",
];

/// All traits of whoever `who` points at.
pub fn cast(title: &str, people: &[&'static Person]) -> Arc<Patch> {
    let mut b = PatchBuilder::new(title);
    let who = b.input("who");
    for name in TRAITS {
        let values: Vec<f32> = people.iter().map(|p| p.get(name).unwrap_or(0.0)).collect();
        let v = b.instance1(name, &table(name, &values), &[who]);
        b.output(name, v);
    }
    finish(b)
}

/// One row of the table: a value for each person.
fn table(name: &str, values: &[f32]) -> Arc<Patch> {
    let mut b = PatchBuilder::new(name);
    let who = b.input("who");
    let v = b.pick(who, values);
    b.output("value", v);
    finish(b)
}

/// Everything the singer kernel needs except note, gate and words.
pub struct Traits(Vec<Sig>);

impl Traits {
    pub fn inputs(b: &mut PatchBuilder) -> Self {
        Self(TRAITS.iter().map(|n| b.input(n)).collect())
    }
    pub fn sigs(&self) -> &[Sig] {
        &self.0
    }
    fn at(name: &str) -> usize {
        TRAITS.iter().position(|t| *t == name).unwrap_or_else(|| panic!("no trait `{name}`"))
    }
    pub fn get(&self, name: &str) -> Sig {
        self.0[Self::at(name)]
    }
    /// trait + amount · by
    pub fn lean(&mut self, b: &mut PatchBuilder, name: &str, by: Sig, amount: f32) {
        let more = b.scale(by, amount);
        let v = b.add(self.get(name), more);
        self.0[Self::at(name)] = b.label(v, name);
    }
    /// trait · by
    pub fn times(&mut self, b: &mut PatchBuilder, name: &str, by: Sig) {
        let v = b.mul(self.get(name), by);
        self.0[Self::at(name)] = b.label(v, name);
    }
    pub fn wires(&self) -> Wires {
        TRAITS.iter().zip(&self.0).map(|(n, s)| (n.to_string(), Wire::Cable(*s))).collect()
    }
}

/// How the kernel is asked to sing: `Ahead` puts vowels on the beat at the
/// price of a delay that the mixer hides, `Live` answers at once.
#[derive(Clone, Copy, PartialEq)]
pub enum Timing {
    Live,
    Ahead,
}

impl Timing {
    pub fn config(self) -> Config {
        mode(match self {
            Timing::Live => 0,
            Timing::Ahead => 1,
        })
    }
}

/// Velocity between "always the same" and "as played".
pub fn touch(b: &mut PatchBuilder, default: f32) -> Sig {
    let amount = b.knob(percent("touch", default, "How much a harder key is louder and sung with more effort."));
    let v = b.voice_velocity();
    let even = b.konst(0.8);
    let v = b.mix(even, v, amount);
    b.label(v, "how hard")
}

/// Speed of the consonants from the knob `diction`.
pub fn diction(b: &mut PatchBuilder, default: f32) -> Sig {
    let d = b.knob(swing("diction", default, "Down swallows the consonants, up takes time to pronounce them."));
    let hurry = b.scale(d, -0.55);
    let v = b.exp2(hurry);
    b.label(v, "speed of consonants")
}

/// What a singer does unasked, as knobs around the singer's own habit.
/// `own` scales all of it: at 0 the voice does only what is written.
pub fn habits(b: &mut PatchBuilder, t: &mut Traits, own: Option<Sig>) {
    let hundred = |name: &str, most: f32, doc: &str| plain(name, 1.0, 0.0, most, doc).unit(Unit::Percent);
    let k = b.knob(hundred("phrasing", 1.4, "What this singer does unasked: lines that swell and sink, small words in passing, held notes that open up and let go. At 0% every note is sung alike."));
    t.times(b, "phrasing", k);
    let k = b.knob(hundred("word starts", 1.0, "How firmly the cords set off words that begin with a vowel: 100% is clear, 0% melts them into the word before."));
    t.times(b, "attack", k);
    let k = b.knob(hundred("breaths", 2.0, "Breath drawn before a line, where the notes leave time for it."));
    t.times(b, "breaths", k);
    let k = b.knob(swing("head voice", 0.0, "Where high notes are sung: down belts them from the chest, up lightens early."));
    t.lean(b, "register", k, 0.8);
    if let Some(own) = own {
        t.times(b, "phrasing", own);
        t.times(b, "attack", own);
    }
}

/// The singer kernel, played by the keys and the words on them. `clear` is
/// where the `diction` knob starts.
pub fn throat(b: &mut PatchBuilder, timing: Timing, t: &Traits, cents_off: Sig, clear: f32, more: Wires) -> Chip {
    let off = b.scale(cents_off, 0.01);
    let note = b.voice_note();
    let note = b.add(note, off);
    let note = b.label(note, "note");
    let (gate, trig, words) = (b.voice_gate(), b.voice_trigger(), b.voice_syllable());
    let hard = touch(b, 0.7);
    let quick = diction(b, clear);
    let mut w = wires! {
        "note": note, "gate": gate, "trig": trig, "syllable": words, "velocity": hard, "consonants": quick,
    };
    w.extend(t.wires());
    w.extend(more);
    b.place("throat", "singer", timing.config(), w)
}

/// The same line sung once more, a little looser, and spread to both sides:
/// how records make a voice wide.
pub fn double(take: &Arc<Patch>) -> Arc<Patch> {
    let mut b = PatchBuilder::new("double");
    let person = Traits::inputs(&mut b);
    let cents = b.konst(6.0);
    let cents = b.label(cents, "cents off");
    let looser = b.konst(0.2);
    let looser = b.label(looser, "looser");
    // The same person never opens the mouth twice in quite the same way.
    let other = b.konst(0.35);
    let other = b.label(other, "somebody else");
    let ins: Vec<Sig> = person.sigs().iter().copied().chain([cents, looser, other]).collect();
    let y = b.instance1("second take", take, &ins);
    let y = b.voice_sum(y);
    let y = b.place("without lows", "eqband", mode(3), wires! { "in": y, "freq": 200.0 }).first();
    let amount = b.knob(percent("double", 0.0, "The line sung a second time, left and right behind the lead."));
    let y = b.mul(y, amount);
    let y = b.instance("both sides", &both_sides(), &[y]);
    b.output("left", y[0]);
    b.output("right", y[1]);
    finish(b)
}

// ---- finishing -------------------------------------------------------------

/// Starting points of the channel-strip knobs.
pub struct Tone {
    pub low_cut: f32,
    pub body: f32,
    pub presence: f32,
    pub air: f32,
    /// dB up to where the compressors work.
    pub gain: f32,
}

/// Low cut, chest, words and shine.
pub fn tone(t: Tone) -> Arc<Patch> {
    let mut b = PatchBuilder::new("body and presence");
    let x = b.stereo_in();
    let y = b.effect_with("eq", "eq8", mode(1), x, wires! {
        "low cut": t.low_cut,
        "freq 1": 260.0, "q 1": 0.8,
        "gain 1": db("body", t.body, -9.0, 9.0, "Chest and warmth of the voice, or mud."),
        "freq 3": 3100.0, "q 3": 0.7,
        "gain 3": db("presence", t.presence, -9.0, 9.0, "Brings the words forward so they cut through a band."),
        "high freq": 9500.0,
        "high gain": db("air", t.air, -9.0, 12.0, "Breath and shine at the very top."),
        "output": t.gain,
    });
    b.stereo_out(y);
    finish(b)
}

/// Holds down the hiss of s, sh and t when it jumps out.
pub fn de_esser(default: f32) -> Arc<Patch> {
    let mut b = PatchBuilder::new("de-esser");
    let x = b.stereo_in();
    let amount = b.knob(percent("de-ess", default, "Tames sharp s, sh and t."));
    let split = b.place("split at 4.8 kHz", "crossover", Config::default(), wires! {
        "left": x.l, "right": x.r, "low split": 700.0, "high split": 4800.0,
    });
    let threshold = b.span(amount, -18.0, -48.0);
    let threshold = b.label(threshold, "threshold");
    let ratio = b.span(amount, 1.5, 7.0);
    let ratio = b.label(ratio, "ratio");
    let hiss = Stereo { l: split.out("high l"), r: split.out("high r") };
    let hiss = b.effect("hold the hiss", "comp", hiss, wires! {
        "threshold": threshold, "ratio": ratio, "knee": 6.0, "attack": 0.0008, "release": 0.04, "auto": 0.0, "rms": 0.2,
    });
    let low = Stereo { l: split.out("low l"), r: split.out("low r") };
    let mid = Stereo { l: split.out("mid l"), r: split.out("mid r") };
    let rest = b.plus(low, mid);
    let y = b.plus(rest, hiss);
    b.stereo_out(y);
    finish(b)
}

/// A fast compressor for peaks into a slow one for phrases, with the
/// loudness they take given back.
pub fn evenness(default: f32) -> Arc<Patch> {
    let mut b = PatchBuilder::new("evenness");
    let x = b.stereo_in();
    let amount = b.knob(percent("compress", default, "Keeps every word equally close; high is dense and up front."));
    let peaks = b.span(amount, -6.0, -20.0);
    let peaks = b.label(peaks, "peak threshold");
    let y = b.effect("catch peaks", "comp", x, wires! {
        "threshold": peaks, "ratio": 4.0, "attack": 0.002, "release": 0.05, "auto": 0.0, "side hp": 120.0,
    });
    let threshold = b.span(amount, -12.0, -34.0);
    let threshold = b.label(threshold, "phrase threshold");
    let ratio = b.konst(2.5);
    let ratio = b.label(ratio, "ratio");
    // What a phrase loses in both, so that this knob is not a fader.
    let typical = b.konst(-13.0);
    let typical = b.label(typical, "where work begins");
    let zero = b.konst(0.0);
    let over = b.sub(typical, threshold);
    let over = b.max(over, zero);
    let up = b.scale(over, 1.0 - 1.0 / 2.5);
    let up = b.label(up, "makeup");
    let y = b.effect("ride phrases", "comp", y, wires! {
        "threshold": threshold, "ratio": ratio, "makeup": up, "attack": 0.015, "release": 0.2, "knee": 12.0,
        "side hp": 120.0,
    });
    b.stereo_out(y);
    finish(b)
}

/// The place the singer stands in, from a booth to a church.
pub fn space(mix: f32, size: f32) -> Arc<Patch> {
    let mut b = PatchBuilder::new("room");
    let x = b.stereo_in();
    let size = b.knob(percent("room size", size, "From a small booth through a stage to a church."));
    let metres = b.sweep(size, 2.2, 19.0);
    let metres = b.label(metres, "metres");
    let decay = b.sweep(size, 0.18, 3.6);
    let decay = b.label(decay, "decay");
    let y = b.effect("walls", "room", x, wires! {
        "size": metres, "decay": decay, "distance": 0.5, "low cut": 200.0, "high cut": 9000.0,
        "mix": percent("room", mix, "How much of the place around the singer is heard."),
    });
    b.stereo_out(y);
    finish(b)
}

/// One voice as two: slightly late and slowly drifting, differently on the
/// left and on the right.
pub fn both_sides() -> Arc<Patch> {
    let mut b = PatchBuilder::new("both sides");
    let x = b.input("in");
    for (side, ms, rate) in [("left", 7.0, 0.31), ("right", 19.0, 0.43)] {
        let drift = b.place(&format!("{side} drift"), "lfo", Config::default(), wires! { "hz": rate, "shape": 6.0, "smooth": 0.05 });
        let wander = b.scale(drift.first(), 0.0025);
        let time = b.offset(wander, ms * 0.001);
        let time = b.label(time, "seconds late");
        let y = b.place(side, "delay", Config::default(), wires! { "in": x, "time": time }).first();
        b.output(side, y);
    }
    finish(b)
}

/// The last box: loudness and a soft ceiling. `gain` brings the chain to
/// the level that suits a mix.
pub fn output(gain: f32) -> Arc<Patch> {
    let mut b = PatchBuilder::new("output");
    let x = b.stereo_in();
    let k = b.knob(db("level", 0.0, -24.0, 12.0, "Overall loudness."));
    let k = b.offset(k, gain);
    let y = b.level("volume", x, k);
    let y = b.guard(y);
    b.stereo_out(y);
    finish(b)
}

/// Equal-power placement of a mono voice, −1 left … 1 right.
pub fn placed() -> Arc<Patch> {
    let mut b = PatchBuilder::new("place on stage");
    let x = b.input("in");
    let at = b.input("position");
    let (lo, hi) = (b.konst(-1.0), b.konst(1.0));
    let at = b.clamp(at, lo, hi);
    let one = b.konst(1.0);
    let (l, r) = (b.sub(one, at), b.add(one, at));
    let (l, r) = (b.sqrt(l), b.sqrt(r));
    let y = Stereo { l: b.mul(x, l), r: b.mul(x, r) };
    b.stereo_out(y);
    finish(b)
}

/// Sum the voices of both sides.
pub fn collect(b: &mut PatchBuilder, x: Stereo) -> Stereo {
    let (l, r) = (b.voice_sum(x.l), b.voice_sum(x.r));
    Stereo { l: b.label(l, "all voices left"), r: b.label(r, "all voices right") }
}
