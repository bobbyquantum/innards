//! Knob shorthands and sub-patches shared by drums and samplers.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, PatchBuilder, Sig, Unit};

pub type P = PatchBuilder;

/// What factory samples are called in the pool.
pub const FACTORY: &str = "factory/";

pub fn pct(name: &str, default: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, 0.0, 1.0).unit(Unit::Percent).doc(doc)
}
/// −100 % … 100 %.
pub fn bipolar(name: &str, default: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, -1.0, 1.0).unit(Unit::Percent).doc(doc)
}
pub fn secs(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max).log().unit(Unit::Seconds).doc(doc)
}
pub fn hz(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max).log().unit(Unit::Hz).doc(doc)
}
pub fn semis(name: &str, default: f32, range: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, -range, range).unit(Unit::Semitones).doc(doc)
}
pub fn db(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max).unit(Unit::Db).doc(doc)
}

/// 1 when a stepped knob, or a key, stands on `k`, else 0.
pub fn is(b: &mut P, x: Sig, k: f32) -> Sig {
    let d = b.offset(x, -k);
    let d = b.abs(d);
    let half = b.konst(0.5);
    b.gt(half, d)
}

/// 1 − x
pub fn rest(b: &mut P, x: Sig) -> Sig {
    let one = b.konst(1.0);
    b.sub(one, x)
}

/// dB → factor.
pub fn gain(b: &mut P, db: Sig) -> Sig {
    let octaves = b.scale(db, 1.0 / 6.0206);
    b.exp2(octaves)
}

/// Sum the voices, both sides.
pub fn collect(b: &mut P, l: Sig, r: Sig) -> [Sig; 2] {
    let (l, r) = (b.voice_sum(l), b.voice_sum(r));
    [b.label(l, "all voices left"), b.label(r, "all voices right")]
}

/// Both sides through one stereo kernel.
pub fn stereo(b: &mut P, key: &str, kind: &str, x: [Sig; 2], knobs: &[(&str, Sig)]) -> [Sig; 2] {
    let mut ins = vec![("left", x[0]), ("right", x[1])];
    ins.extend_from_slice(knobs);
    let c = b.kernel(key, kind, Config::default(), &ins);
    [c.out("left"), c.out("right")]
}

/// Both sides through the low output of a clean filter.
pub fn low_pass(b: &mut P, x: [Sig; 2], cutoff: Sig, resonance: Sig, drive: Sig) -> [Sig; 2] {
    [("filter left", x[0]), ("filter right", x[1])].map(|(key, x)| {
        b.kernel(key, "svf", Config::default(), &[("in", x), ("cutoff", cutoff), ("resonance", resonance), ("drive", drive)])
            .out("low")
    })
}

/// One knob of saturation, from a warm channel to a broken one. Out of the
/// way at 0.
pub fn drive(b: &mut P, x: [Sig; 2], knob: Sig, most_db: f32) -> [Sig; 2] {
    let push = b.scale(knob, most_db);
    let mix = fade_in(b, knob);
    let tube = b.konst(1.0);
    stereo(b, "drive", "sat", x, &[("drive", push), ("curve", tube), ("mix", mix)])
}

/// One knob of bus compression, fast enough for drums. Out of the way at 0.
pub fn press(b: &mut P, key: &str, x: [Sig; 2], knob: Sig) -> [Sig; 2] {
    let threshold = b.scale(knob, -26.0);
    let threshold = b.offset(threshold, -6.0);
    let makeup = b.scale(knob, 13.0);
    let mix = fade_in(b, knob);
    let (ratio, attack, release) = (b.konst(4.0), b.konst(0.008), b.konst(0.12));
    let knobs = [("threshold", threshold), ("makeup", makeup), ("ratio", ratio), ("attack", attack), ("release", release), ("mix", mix)];
    stereo(b, key, "glue", x, &knobs)
}

/// One knob of early sampler, then wreckage. Out of the way at 0.
pub fn crush(b: &mut P, x: [Sig; 2], knob: Sig) -> [Sig; 2] {
    let octaves = b.scale(knob, -4.0);
    let rate = b.exp2(octaves);
    let rate = b.scale(rate, 32_000.0);
    let bits = b.scale(knob, -9.0);
    let bits = b.offset(bits, 13.0);
    let mix = fade_in(b, knob);
    stereo(b, "crush", "lofi", x, &[("rate", rate), ("bits", bits), ("mix", mix)])
}

/// 0 at 0, and all the way in from a tenth of the knob's travel.
fn fade_in(b: &mut P, knob: Sig) -> Sig {
    let (mix, one) = (b.scale(knob, 10.0), b.konst(1.0));
    b.min(mix, one)
}

/// The last box of every instrument: overall level.
pub fn output() -> Arc<Patch> {
    let mut b = P::new("output");
    let (l, r) = (b.input("left"), b.input("right"));
    let level = b.knob(db("level", 0.0, -24.0, 12.0, "Overall loudness."));
    let g = gain(&mut b, level);
    let (l, r) = (b.mul(l, g), b.mul(r, g));
    b.output("left", l);
    b.output("right", r);
    b.build()
}

pub fn finish(b: &mut P, x: [Sig; 2]) {
    let out = b.instance("output", &output(), &x);
    b.output("left", out[0]);
    b.output("right", out[1]);
}

/// An ADSR with its four knobs, played by the keys. `knobs` are the names of
/// attack, decay, sustain and release. Look at it at `<instance>/shape`.
pub fn envelope(title: &str, what: &str, knobs: [&str; 4], at: [f32; 4]) -> Arc<Patch> {
    let mut b = P::new(title);
    let (gate, trig) = (b.voice_gate(), b.voice_trigger());
    let a = b.knob(secs(knobs[0], at[0], 0.001, 8.0, &format!("How long {what} takes to rise after a key is struck.")));
    let d = b.knob(secs(knobs[1], at[1], 0.005, 15.0, &format!("How long {what} takes to fall to the sustain level.")));
    let s = b.knob(pct(knobs[2], at[2], &format!("Where {what} stays while the key is held.")));
    let r = b.knob(secs(knobs[3], at[3], 0.005, 15.0, &format!("How long {what} takes to die away after the key is released.")));
    let ins = [("gate", gate), ("trig", trig), ("attack", a), ("decay", d), ("sustain", s), ("release", r)];
    let env = b.kernel("shape", "adsr", Config::default(), &ins);
    b.output("level", env.first());
    b.build()
}
