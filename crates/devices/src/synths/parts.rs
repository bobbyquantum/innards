//! Sub-patches and knob shorthands that several synths share. Small on
//! purpose: a user who opens an "amp envelope" in one synth finds the same
//! thing in the next.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, PatchBuilder, Sig, Unit};

pub type P = PatchBuilder;

// ---- knobs ---------------------------------------------------------------

pub fn pct(name: &str, default: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, 0.0, 1.0)
        .unit(Unit::Percent)
        .doc(doc)
}
/// −100 % … 100 %.
pub fn bipolar(name: &str, default: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, -1.0, 1.0)
        .unit(Unit::Percent)
        .doc(doc)
}
pub fn secs(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max)
        .log()
        .unit(Unit::Seconds)
        .doc(doc)
}
pub fn hz(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max)
        .log()
        .unit(Unit::Hz)
        .doc(doc)
}
pub fn semis(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max)
        .steps()
        .unit(Unit::Semitones)
        .doc(doc)
}
pub fn cents(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max)
        .unit(Unit::Cents)
        .doc(doc)
}
pub fn choice(name: &str, default: usize, names: &[&str], doc: &str) -> ParamSpec {
    ParamSpec::choice(name, default, names).doc(doc)
}
/// Attack knob shared by everything with an envelope.
pub fn attack(name: &str, default: f32, doc: &str) -> ParamSpec {
    secs(name, default, 0.001, 8.0, doc)
}

pub fn text(t: &str) -> Config {
    Config {
        text: Some(t.into()),
        ..Default::default()
    }
}
pub fn mode(m: u32) -> Config {
    Config {
        mode: m,
        ..Default::default()
    }
}

// ---- arithmetic that reads like a sentence --------------------------------

/// 1 when a `choice` knob stands on position `k`, else 0.
pub fn is(b: &mut P, choice: Sig, k: usize) -> Sig {
    let d = b.offset(choice, -(k as f32));
    let d = b.abs(d);
    let half = b.konst(0.5);
    b.gt(half, d)
}

/// The value a `choice` knob picks from a list.
pub fn pick(b: &mut P, choice: Sig, values: &[f32]) -> Sig {
    let mut out = b.konst(values[0]);
    for (k, v) in values.iter().enumerate().skip(1) {
        let from = b.konst(k as f32 - 0.5);
        let on = b.gt(choice, from);
        let v = b.konst(*v);
        out = b.select(on, v, out);
    }
    out
}

/// Velocity that takes a moment to arrive. A single voice is often struck
/// again while it sounds; a jump in loudness would click.
pub fn eased_velocity(b: &mut P) -> Sig {
    let (v, time) = (b.voice_velocity(), b.konst(0.004));
    b.kernel(
        "ease",
        "slew",
        Config::default(),
        &[("in", v), ("up", time), ("down", time)],
    )
    .first()
}

/// How hard the key was hit as a gain: 1 at velocity 0.8, following the
/// square of the velocity as far as `amount` asks for.
pub fn touch(b: &mut P, amount: Sig) -> Sig {
    let v = b.voice_velocity();
    touch_of(b, v, amount)
}

pub fn touch_of(b: &mut P, v: Sig, amount: Sig) -> Sig {
    let v = b.scale(v, 1.25);
    let v = b.mul(v, v);
    let one = b.konst(1.0);
    b.mix(one, v, amount)
}

/// Small additions to the builder.
pub trait More {
    /// 1 − x
    fn sub_from_one(&mut self, x: Sig) -> Sig;
}
impl More for PatchBuilder {
    fn sub_from_one(&mut self, x: Sig) -> Sig {
        let one = self.konst(1.0);
        self.sub(one, x)
    }
}

// ---- sub-patches ----------------------------------------------------------

/// Note number → Hz.
pub fn to_hz() -> Arc<Patch> {
    let mut b = P::new("note to hz");
    let note = b.input("note");
    let from_a = b.offset(note, -69.0);
    let octaves = b.scale(from_a, 1.0 / 12.0);
    let ratio = b.exp2(octaves);
    let hz = b.scale(ratio, 440.0);
    b.output("hz", hz);
    b.build()
}

/// Hz → a phase running from 0 to 1: a sum that remembers itself through a
/// z⁻¹ and wraps around.
pub fn phasor() -> Arc<Patch> {
    let mut b = P::new("phasor");
    let hz = b.input("hz");
    let sr = b.sample_rate();
    let step = b.div(hz, sr);
    let (last, back) = b.feedback("last");
    let next = b.add(last, step);
    let next = b.wrap(next);
    b.close(back, next);
    b.output("phase", next);
    b.build()
}

/// An ADSR with its four knobs, played by the keys. `knobs` are the names of
/// attack, decay, sustain and release. Look at it at `<instance>/shape`.
pub fn envelope(title: &str, what: &str, knobs: [&str; 4], at: [f32; 4]) -> Arc<Patch> {
    let mut b = P::new(title);
    let gate = b.voice_gate();
    let trig = b.voice_trigger();
    let a = b.knob(attack(
        knobs[0],
        at[0],
        &format!("How long {what} takes to rise after a key is struck."),
    ));
    let d = b.knob(secs(
        knobs[1],
        at[1],
        0.005,
        15.0,
        &format!("How long {what} takes to fall to the sustain level."),
    ));
    let s = b.knob(pct(
        knobs[2],
        at[2],
        &format!("Where {what} stays while the key is held."),
    ));
    let r = b.knob(secs(
        knobs[3],
        at[3],
        0.005,
        15.0,
        &format!("How long {what} takes to die away after the key is released."),
    ));
    let env = b.kernel(
        "shape",
        "adsr",
        Config::default(),
        &[
            ("gate", gate),
            ("trig", trig),
            ("attack", a),
            ("decay", d),
            ("sustain", s),
            ("release", r),
        ],
    );
    b.output("level", env.first());
    b.build()
}

/// A slow random curve per voice, and its mirror image for a second
/// oscillator: nothing analog stands still.
pub fn drift() -> Arc<Patch> {
    let mut b = P::new("drift");
    let amount = b.knob(pct(
        "drift",
        0.3,
        "How much every voice wanders in pitch and tone, like circuits warming up.",
    ));
    let (rate, curve) = (b.konst(0.41), b.konst(6.0));
    let wander = b.kernel(
        "wander",
        "lfo",
        Config::default(),
        &[("hz", rate), ("shape", curve)],
    );
    let one = b.mul(wander.first(), amount);
    let two = b.scale(one, -0.7);
    b.output("one", one);
    b.output("two", two);
    b.build()
}

/// Vibrato in semitones that fades in after each note; the mod wheel and
/// pressure deepen it.
pub fn vibrato(default: f32) -> Arc<Patch> {
    let mut b = P::new("vibrato");
    let trig = b.voice_trigger();
    let depth = b.knob(pct(
        "vibrato",
        default,
        "How far the pitch swings once a note has settled; the mod wheel and pressure add more.",
    ));
    let (rate, fade) = (b.konst(5.3), b.konst(0.45));
    let lfo = b.kernel(
        "swing",
        "lfo",
        Config::default(),
        &[("hz", rate), ("trig", trig), ("fade", fade)],
    );
    let (wheel, press) = (b.mod_wheel(), b.voice_pressure());
    let hand = b.max(wheel, press);
    let hand = b.scale(hand, 0.6);
    let depth = b.add(depth, hand);
    let depth = b.mul(depth, depth);
    let depth = b.scale(depth, 0.9);
    let out = b.mul(lfo.first(), depth);
    b.output("semitones", out);
    b.build()
}

/// Equal-power placement of a mono voice; `position` −1 left … 1 right.
pub fn pan() -> Arc<Patch> {
    let mut b = P::new("pan");
    let x = b.input("in");
    let pos = b.input("position");
    let (lo, hi) = (b.konst(-1.0), b.konst(1.0));
    let pos = b.clamp(pos, lo, hi);
    let one = b.konst(1.0);
    let l = b.sub(one, pos);
    let r = b.add(one, pos);
    let (l, r) = (b.sqrt(l), b.sqrt(r));
    let (l, r) = (b.mul(x, l), b.mul(x, r));
    b.output("left", l);
    b.output("right", r);
    b.build()
}

/// Where a voice stands in the stereo field: unison voices fan out, single
/// ones land somewhere new with every note.
pub fn place() -> Arc<Patch> {
    let mut b = P::new("place");
    let spread = b.knob(pct(
        "spread",
        0.4,
        "How far voices are scattered between the speakers; unison fans out over the full width.",
    ));
    let (unison, dice) = (b.voice_unison(), b.voice_random());
    let dice = b.scale(dice, 0.7);
    let at = b.add(unison, dice);
    let at = b.mul(at, spread);
    b.output("position", at);
    b.build()
}

/// The last box of every synth: overall level.
pub fn output() -> Arc<Patch> {
    let mut b = P::new("output");
    let (l, r) = (b.input("left"), b.input("right"));
    let db = b.knob(
        ParamSpec::new("level", 0.0, -24.0, 12.0)
            .unit(Unit::Db)
            .doc("Overall loudness."),
    );
    let db = b.scale(db, 1.0 / 6.0206);
    let gain = b.exp2(db);
    let (l, r) = (b.mul(l, gain), b.mul(r, gain));
    b.output("left", l);
    b.output("right", r);
    b.build()
}

/// Sum the voices, both sides.
pub fn collect(b: &mut P, l: Sig, r: Sig) -> (Sig, Sig) {
    let (l, r) = (b.voice_sum(l), b.voice_sum(r));
    (
        b.label(l, "all voices left"),
        b.label(r, "all voices right"),
    )
}

/// Chorus with a single knob, bass kept in the middle.
pub fn chorus(default: f32) -> Arc<Patch> {
    let mut b = P::new("chorus");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct(
        "chorus",
        default,
        "Thickens and widens the sound with slowly moving copies; the bass stays centred.",
    ));
    let mix = b.scale(amount, 0.55);
    let (rate, low) = (b.konst(0.55), b.konst(160.0));
    let depth = b.scale(amount, 0.35);
    let depth = b.offset(depth, 0.2);
    let c = b.kernel(
        "copies",
        "chorus",
        Config::default(),
        &[
            ("left", l),
            ("right", r),
            ("rate", rate),
            ("depth", depth),
            ("low cut", low),
            ("mix", mix),
        ],
    );
    b.output("left", c.out("left"));
    b.output("right", c.out("right"));
    b.build()
}
