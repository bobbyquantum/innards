//! What the effects are assembled from: stereo wiring, knob shorthands and
//! the small sub-patches that many of them share.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Chip, Curve, ParamSpec, Patch, PatchBuilder, Sig, Unit};

/// Two cables that belong together.
#[derive(Clone, Copy)]
pub struct Stereo {
    pub l: Sig,
    pub r: Sig,
}

impl Stereo {
    pub fn both(x: Sig) -> Self {
        Self { l: x, r: x }
    }
    pub fn of(outs: &[Sig]) -> Self {
        Self { l: outs[0], r: outs[1] }
    }
}

/// What feeds a port: a cable, a fixed value or a knob.
#[derive(Clone)]
pub enum Wire {
    Cable(Sig),
    Fixed(f32),
    Knob(ParamSpec),
}

impl From<Sig> for Wire {
    fn from(s: Sig) -> Self {
        Wire::Cable(s)
    }
}
impl From<f32> for Wire {
    fn from(v: f32) -> Self {
        Wire::Fixed(v)
    }
}
impl From<ParamSpec> for Wire {
    fn from(p: ParamSpec) -> Self {
        Wire::Knob(p)
    }
}

pub type Wires = Vec<(String, Wire)>;

/// `wires! { "rate": hz, "mix": 1.0 }`
#[macro_export]
macro_rules! wires {
    ($($port:literal : $what:expr),* $(,)?) => {
        vec![$(($port.to_string(), $crate::effects::parts::Wire::from($what))),*]
    };
}
pub use wires;

/// Knobs that carry the name of the port they turn.
pub fn direct(knobs: impl IntoIterator<Item = ParamSpec>) -> Wires {
    knobs.into_iter().map(|k| (k.name.clone(), Wire::Knob(k))).collect()
}

// ---- knobs ---------------------------------------------------------------

pub fn plain(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max).doc(doc)
}
pub fn percent(name: &str, default: f32, doc: &str) -> ParamSpec {
    plain(name, default, 0.0, 1.0, doc).unit(Unit::Percent)
}
/// −100 % … 100 %
pub fn swing(name: &str, default: f32, doc: &str) -> ParamSpec {
    plain(name, default, -1.0, 1.0, doc).unit(Unit::Percent)
}
pub fn hz(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    plain(name, default, min, max, doc).log().unit(Unit::Hz)
}
pub fn seconds(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    plain(name, default, min, max, doc).log().unit(Unit::Seconds)
}
pub fn db(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    plain(name, default, min, max, doc).unit(Unit::Db)
}
pub fn semitones(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    plain(name, default, min, max, doc).unit(Unit::Semitones)
}
pub fn switch(name: &str, on: bool, doc: &str) -> ParamSpec {
    ParamSpec::switch(name, on).doc(doc)
}
pub fn choice(name: &str, default: usize, names: &[&str], doc: &str) -> ParamSpec {
    ParamSpec::choice(name, default, names).doc(doc)
}

/// The knobs that mean the same thing in many devices.
pub fn mix(default: f32) -> ParamSpec {
    percent("mix", default, "Balance between the untouched sound and the effect.")
}
pub fn low_cut(default: f32, max: f32) -> ParamSpec {
    hz("low cut", default, 20.0, max, "Keeps rumble and mud out of the effect.")
}
pub fn high_cut(default: f32, min: f32) -> ParamSpec {
    hz("high cut", default, min, 20_000.0, "Takes the edge off the effect so that it sits behind the dry sound.")
}
pub fn sidechain() -> ParamSpec {
    switch("sidechain", false, "Listens to the side-chain track instead of the sound itself.")
}
pub fn sync(on: bool) -> ParamSpec {
    switch("sync", on, "Locks the speed to the song tempo.")
}

pub const KEYS: [&str; 12] = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
pub fn key() -> ParamSpec {
    choice("key", 0, &KEYS, "Root note of the song.")
}
pub fn scale(default: usize) -> ParamSpec {
    const SCALES: [&str; 13] = [
        "chromatic",
        "major",
        "minor",
        "harmonic minor",
        "melodic minor",
        "dorian",
        "phrygian",
        "lydian",
        "mixolydian",
        "major pentatonic",
        "minor pentatonic",
        "blues",
        "whole tone",
    ];
    choice("scale", default, &SCALES, "Notes the voice may land on.")
}

/// Note lengths from a sixteenth-note triplet feel up to a bar, each step
/// longer than the one before. See [`note_length`] for the arithmetic.
const LENGTHS: [&str; 16] = [
    "1/32",
    "1/16 triplet",
    "1/32 dotted",
    "1/16",
    "1/8 triplet",
    "1/16 dotted",
    "1/8",
    "1/4 triplet",
    "1/8 dotted",
    "1/4",
    "1/2 triplet",
    "1/4 dotted",
    "1/2",
    "1 triplet",
    "1/2 dotted",
    "1 bar",
];
/// Positions in the list of [`note`].
pub const N32: usize = 0;
pub const N16: usize = 3;
pub const N8: usize = 6;
pub const N8D: usize = 8;
pub const N4: usize = 9;
pub const N2: usize = 12;
pub const BAR: usize = 15;

/// A length in note values, up to the `last` one.
pub fn note(name: &str, default: usize, last: usize, doc: &str) -> ParamSpec {
    choice(name, default, &LENGTHS[..=last], doc)
}

/// Loop lengths of slow movement, slowest first: 16 beats, halved each step.
pub fn cycle(default: usize) -> ParamSpec {
    const CYCLES: [&str; 7] = ["4 bars", "2 bars", "1 bar", "1/2", "1/4", "1/8", "1/16"];
    choice("cycle", default, &CYCLES, "Length of one movement while sync is on.")
}

// ---- wiring --------------------------------------------------------------

/// Start a device.
pub fn device(name: &str, category: &str, blurb: &str, hue: f32) -> PatchBuilder {
    let mut b = PatchBuilder::new(name);
    b.meta(category, blurb, hue);
    b
}

/// Finish a patch. Boxes that were not named read as what they do (`mul`),
/// without the running number.
pub fn finish(b: PatchBuilder) -> Arc<Patch> {
    let mut p = b.build();
    for n in &mut Arc::make_mut(&mut p).nodes {
        if let Some(at) = n.label.find('#') {
            n.label.truncate(at);
        }
    }
    p
}

pub trait Wiring {
    fn stereo_in(&mut self) -> Stereo;
    /// The side-chain inputs. Call right after [`Wiring::stereo_in`].
    fn side_in(&mut self) -> Stereo;
    fn stereo_out(&mut self, x: Stereo);
    fn wire(&mut self, port: &str, w: Wire) -> Sig;
    fn place(&mut self, key: &str, kind: &str, config: Config, wires: Wires) -> Chip;
    /// A kernel with `left` and `right` on both ends.
    fn effect(&mut self, key: &str, kind: &str, x: Stereo, wires: Wires) -> Stereo;
    fn effect_with(&mut self, key: &str, kind: &str, config: Config, x: Stereo, wires: Wires) -> Stereo;
    /// A sub-patch that takes left, right (and maybe more) and returns left, right.
    fn stage(&mut self, key: &str, p: &Arc<Patch>, x: Stereo, more: &[Sig]) -> Stereo;
    fn blend(&mut self, key: &str, dry: Stereo, wet: Stereo, mix: Sig) -> Stereo;
    /// The same for signals that have nothing in common any more (reverbs,
    /// shifted pitch): equal power, so the middle isn't quieter.
    fn blend_apart(&mut self, key: &str, dry: Stereo, wet: Stereo, mix: Sig) -> Stereo;
    /// Rounds off what goes over full scale and leaves the rest alone.
    fn guard(&mut self, x: Stereo) -> Stereo;
    /// Turn up or down by decibels.
    fn level(&mut self, key: &str, x: Stereo, db: Sig) -> Stereo;
    fn times(&mut self, x: Stereo, gain: Sig) -> Stereo;
    fn plus(&mut self, a: Stereo, b: Stereo) -> Stereo;
    /// (left + right) / 2
    fn mono(&mut self, x: Stereo) -> Sig;
    /// Dry signal held back as long as the listed chips take.
    fn instep(&mut self, key: &str, x: Stereo, chips: &str) -> Stereo;
    /// `low` at 0, `high` at 1.
    fn span(&mut self, t: Sig, low: f32, high: f32) -> Sig;
    /// `low` at 0, `high` at 1, equal ratios in between.
    fn sweep(&mut self, t: Sig, low: f32, high: f32) -> Sig;
    /// 1 where `x` is `k`, falling to 0 at the neighbours `k ± 1`.
    fn near(&mut self, x: Sig, k: usize) -> Sig;
    /// The entry of `values` that a choice points at.
    fn pick(&mut self, choice: Sig, values: &[f32]) -> Sig;
    /// Rounds off the jumps of a switch or choice.
    fn soften(&mut self, key: &str, x: Sig, seconds: f32) -> Sig;
}

impl Wiring for PatchBuilder {
    fn stereo_in(&mut self) -> Stereo {
        Stereo { l: self.input("left"), r: self.input("right") }
    }
    fn side_in(&mut self) -> Stereo {
        Stereo { l: self.input("side l"), r: self.input("side r") }
    }
    fn stereo_out(&mut self, x: Stereo) {
        self.output("left", x.l);
        self.output("right", x.r);
    }
    fn wire(&mut self, port: &str, w: Wire) -> Sig {
        match w {
            Wire::Cable(s) => s,
            Wire::Knob(k) => self.knob(k),
            Wire::Fixed(v) => {
                let s = self.konst(v);
                self.label(s, port)
            }
        }
    }
    fn place(&mut self, key: &str, kind: &str, config: Config, wires: Wires) -> Chip {
        let cables: Vec<(String, Sig)> = wires.into_iter().map(|(p, w)| (p.clone(), self.wire(&p, w))).collect();
        let cables: Vec<(&str, Sig)> = cables.iter().map(|(p, s)| (p.as_str(), *s)).collect();
        self.kernel(key, kind, config, &cables)
    }
    fn effect(&mut self, key: &str, kind: &str, x: Stereo, wires: Wires) -> Stereo {
        self.effect_with(key, kind, Config::default(), x, wires)
    }
    fn effect_with(&mut self, key: &str, kind: &str, config: Config, x: Stereo, wires: Wires) -> Stereo {
        let mut all = wires! { "left": x.l, "right": x.r };
        all.extend(wires);
        let c = self.place(key, kind, config, all);
        Stereo { l: c.out("left"), r: c.out("right") }
    }
    fn stage(&mut self, key: &str, p: &Arc<Patch>, x: Stereo, more: &[Sig]) -> Stereo {
        let mut ins = vec![x.l, x.r];
        ins.extend(more);
        Stereo::of(&self.instance(key, p, &ins))
    }
    fn blend(&mut self, key: &str, dry: Stereo, wet: Stereo, mix: Sig) -> Stereo {
        Stereo::of(&self.instance(key, &dry_wet(), &[dry.l, dry.r, wet.l, wet.r, mix]))
    }
    fn blend_apart(&mut self, key: &str, dry: Stereo, wet: Stereo, mix: Sig) -> Stereo {
        Stereo::of(&self.instance(key, &equal_power(), &[dry.l, dry.r, wet.l, wet.r, mix]))
    }
    fn guard(&mut self, x: Stereo) -> Stereo {
        self.stage("peak guard", &peak_guard(), x, &[])
    }
    fn level(&mut self, key: &str, x: Stereo, db: Sig) -> Stereo {
        self.stage(key, &gain(), x, &[db])
    }
    fn times(&mut self, x: Stereo, gain: Sig) -> Stereo {
        Stereo { l: self.mul(x.l, gain), r: self.mul(x.r, gain) }
    }
    fn plus(&mut self, a: Stereo, b: Stereo) -> Stereo {
        Stereo { l: self.add(a.l, b.l), r: self.add(a.r, b.r) }
    }
    fn mono(&mut self, x: Stereo) -> Sig {
        let both = self.add(x.l, x.r);
        let half = self.scale(both, 0.5);
        self.label(half, "mono")
    }
    fn instep(&mut self, key: &str, x: Stereo, chips: &str) -> Stereo {
        self.effect_with(key, "instep", Config { text: Some(chips.into()), ..Default::default() }, x, vec![])
    }
    fn span(&mut self, t: Sig, low: f32, high: f32) -> Sig {
        let wide = self.scale(t, high - low);
        self.offset(wide, low)
    }
    fn sweep(&mut self, t: Sig, low: f32, high: f32) -> Sig {
        let octaves = self.scale(t, (high / low).log2());
        let ratio = self.exp2(octaves);
        self.scale(ratio, low)
    }
    fn near(&mut self, x: Sig, k: usize) -> Sig {
        let away = self.offset(x, -(k as f32));
        let away = self.abs(away);
        let one = self.konst(1.0);
        let close = self.sub(one, away);
        let zero = self.konst(0.0);
        self.max(close, zero)
    }
    fn pick(&mut self, choice: Sig, values: &[f32]) -> Sig {
        let mut out = self.konst(values[0]);
        for (k, v) in values.iter().enumerate().skip(1) {
            let border = self.konst(k as f32 - 0.5);
            let past = self.gt(choice, border);
            let v = self.konst(*v);
            out = self.select(past, v, out);
        }
        out
    }
    fn soften(&mut self, key: &str, x: Sig, seconds: f32) -> Sig {
        self.place(key, "slew", Config::default(), wires! { "in": x, "up": seconds, "down": seconds, "curve": 0.0 })
            .first()
    }
}

pub fn mode(m: u32) -> Config {
    Config { mode: m, ..Default::default() }
}

// ---- shared sub-patches --------------------------------------------------

/// Linear crossfade. Right for signals that are in step with each other.
fn dry_wet() -> Arc<Patch> {
    let mut b = PatchBuilder::new("dry / wet");
    let dry = Stereo { l: b.input("dry l"), r: b.input("dry r") };
    let wet = Stereo { l: b.input("wet l"), r: b.input("wet r") };
    let t = b.input("mix");
    let out = Stereo { l: b.mix(dry.l, wet.l, t), r: b.mix(dry.r, wet.r, t) };
    b.stereo_out(out);
    finish(b)
}

/// Dry falls along a cosine while wet rises along a sine.
fn equal_power() -> Arc<Patch> {
    let mut b = PatchBuilder::new("dry / wet, equal power");
    let dry = Stereo { l: b.input("dry l"), r: b.input("dry r") };
    let wet = Stereo { l: b.input("wet l"), r: b.input("wet r") };
    let t = b.input("mix");
    let rise = b.scale(t, 0.25);
    let up = b.sin2pi(rise);
    let quarter = b.konst(0.25);
    let fall = b.sub(quarter, rise);
    let down = b.sin2pi(fall);
    let (dry, wet) = (b.times(dry, down), b.times(wet, up));
    let out = b.plus(dry, wet);
    b.stereo_out(out);
    finish(b)
}

/// Straight up to full scale, then a soft shoulder that ends 3 dB higher.
/// Catches the hits that slip through a compressor before it reacts.
fn peak_guard() -> Arc<Patch> {
    const ROOM: f32 = 0.4;
    let mut b = PatchBuilder::new("peak guard");
    let x = b.stereo_in();
    let (low, high) = (b.konst(-1.0), b.konst(1.0));
    let mut side = |x: Sig| {
        let inside = b.clamp(x, low, high);
        let over = b.sub(x, inside);
        let over = b.scale(over, 1.0 / ROOM);
        let round = b.tanh(over);
        let round = b.scale(round, ROOM);
        b.add(inside, round)
    };
    let y = Stereo { l: side(x.l), r: side(x.r) };
    b.stereo_out(y);
    finish(b)
}

/// dB → factor: 2^(dB / 6.02)
pub fn factor(b: &mut PatchBuilder, db: Sig) -> Sig {
    let octaves = b.scale(db, 1.0 / 6.020_6);
    b.exp2(octaves)
}

fn gain() -> Arc<Patch> {
    let mut b = PatchBuilder::new("gain");
    let x = b.stereo_in();
    let d = b.input("dB");
    let g = factor(&mut b, d);
    let y = b.times(x, g);
    b.stereo_out(y);
    finish(b)
}

/// Position in the list of [`note`] → length in beats and in seconds.
///
/// The list climbs in groups of three per doubling: a note, then the triplet
/// of the next longer one (4/3), then the dotted note (3/2).
pub fn note_length() -> Arc<Patch> {
    let mut b = PatchBuilder::new("note length");
    let choice = b.input("choice");
    let third = b.scale(choice, 1.0 / 3.0);
    let nudge = b.offset(third, 0.01);
    let doublings = b.floor(nudge);
    let straight = b.exp2(doublings);
    let straight = b.scale(straight, 0.125);
    let straight = b.label(straight, "straight note");
    let whole = b.scale(doublings, 3.0);
    let rest = b.sub(choice, whole);
    let feel = b.pick(rest, &[1.0, 4.0 / 3.0, 1.5]);
    let feel = b.label(feel, "triplet or dotted");
    let beats = b.mul(straight, feel);
    let beats = b.label(beats, "beats");
    b.output("beats", beats);
    let secs = beats_to_seconds(&mut b, beats);
    b.output("seconds", secs);
    finish(b)
}

pub fn beats_to_seconds(b: &mut PatchBuilder, beats: Sig) -> Sig {
    let bpm = b.tempo();
    let minute = b.konst(60.0);
    let beat = b.div(minute, bpm);
    let beat = b.label(beat, "seconds per beat");
    b.mul(beats, beat)
}

/// Position in the list of [`cycle`] → beats.
pub fn cycle_beats(b: &mut PatchBuilder, choice: Sig) -> Sig {
    let sixteen = b.konst(16.0);
    let halvings = b.exp2(choice);
    let beats = b.div(sixteen, halvings);
    b.label(beats, "beats per cycle")
}

/// Knobs `sync`, `rate` and `cycle` → one speed in Hz, for kernels with an
/// LFO of their own.
pub fn speed(rate: ParamSpec, synced: bool, default_cycle: usize) -> Arc<Patch> {
    let mut b = PatchBuilder::new("speed");
    let on = b.knob(sync(synced));
    let free = b.knob(rate);
    let c = b.knob(cycle(default_cycle));
    let beats = cycle_beats(&mut b, c);
    let secs = beats_to_seconds(&mut b, beats);
    let one = b.konst(1.0);
    let locked = b.div(one, secs);
    let hz = b.select(on, locked, free);
    b.output("hz", hz);
    finish(b)
}

/// Two LFOs in step with the song (or free), the second one shifted by up to
/// half a cycle. Knobs `sync`, `rate`, `cycle`.
pub fn twin_lfo(rate: ParamSpec, synced: bool, default_cycle: usize) -> Arc<Patch> {
    let mut b = PatchBuilder::new("twin LFO");
    let shape = b.input("shape");
    let apart = b.input("apart");
    let on = b.knob(sync(synced));
    let free = b.knob(rate);
    let c = b.knob(cycle(default_cycle));
    let beats = cycle_beats(&mut b, c);
    let locked = b.mul(on, beats);
    let locked = b.label(locked, "0 = free");
    let song = b.beat();
    let half = b.scale(apart, 0.5);
    let mut lfo = |key: &str, phase: Wire| {
        let w = wires! { "hz": free, "beats": song, "cycle": locked, "shape": shape, "smooth": 0.002 };
        b.place(key, "lfo", Config::default(), [w, vec![("phase".into(), phase)]].concat()).out("out")
    };
    let (l, r) = (lfo("LFO left", 0.0.into()), lfo("LFO right", half.into()));
    b.output("left", l);
    b.output("right", r);
    finish(b)
}

/// How many dB to add back after a compressor, judged from its settings and
/// a typical programme that peaks around −11 dBFS between the hits.
pub fn automatic_makeup() -> Arc<Patch> {
    let mut b = PatchBuilder::new("automatic makeup");
    let threshold = b.input("threshold");
    let ratio = b.input("ratio");
    let typical = b.konst(-11.0);
    let typical = b.label(typical, "typical level");
    let over = b.sub(typical, threshold);
    let zero = b.konst(0.0);
    let over = b.max(over, zero);
    let one = b.konst(1.0);
    let kept = b.div(one, ratio);
    let taken = b.sub(one, kept);
    let gr = b.mul(over, taken);
    b.output("dB", gr);
    finish(b)
}

/// Stereo width by mid and side, with the bass optionally in the middle.
pub fn image() -> Arc<Patch> {
    let mut b = PatchBuilder::new("image");
    let x = b.stereo_in();
    let width = b.input("width");
    let below = b.input("mono below");
    let mid = b.mono(x);
    let mid = b.label(mid, "mid");
    let side = b.sub(x.l, x.r);
    let side = b.scale(side, 0.5);
    let side = b.mul(side, width);
    let side = b.label(side, "side");
    // At its lowest position the filter is out of circuit.
    let high = b.place("bass out of the side", "eqband", mode(3), wires! { "in": side, "freq": below }).first();
    let on = b.offset(below, -20.0);
    let on = b.scale(on, 0.1);
    let (zero, one) = (b.konst(0.0), b.konst(1.0));
    let on = b.clamp(on, zero, one);
    let side = b.mix(side, high, on);
    let out = Stereo { l: b.add(mid, side), r: b.sub(mid, side) };
    b.stereo_out(out);
    finish(b)
}

/// Two copies, a few cents and milliseconds off, to the far left and right:
/// the sound of a part sung twice.
pub fn doubler() -> Arc<Patch> {
    let mut b = PatchBuilder::new("doubler");
    let x = b.stereo_in();
    let amount = b.input("amount");
    let m = b.mono(x);
    let mut copy = |key: &str, ms: f32, rate: f32| {
        let drift = b.place(
            &format!("{key} drift"),
            "lfo",
            Config::default(),
            wires! { "hz": rate, "shape": 6.0, "smooth": 0.05 },
        );
        let wander = b.scale(drift.out("out"), 0.0022);
        let time = b.offset(wander, ms * 0.001);
        let time = b.label(time, "seconds late");
        let y = b.place(key, "delay", Config::default(), wires! { "in": m, "time": time }).first();
        let cut = b.place(&format!("{key} without lows"), "eqband", mode(3), wires! { "in": y, "freq": 180.0 });
        let y = b.scale(cut.first(), 0.7);
        b.mul(y, amount)
    };
    let twin = Stereo { l: copy("left copy", 13.0, 0.9), r: copy("right copy", 21.0, 1.15) };
    let out = b.plus(x, twin);
    b.stereo_out(out);
    finish(b)
}

/// The curve of a logarithmic knob that also reaches zero.
pub fn from_zero(spec: ParamSpec) -> ParamSpec {
    ParamSpec { min: 0.0, curve: Curve::Log, ..spec }
}
