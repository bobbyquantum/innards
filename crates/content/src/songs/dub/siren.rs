//! The siren box: one oscillator, one wobble and one slide in a tin.
//! Foghorn, alarm, sonar or laser, depending on the hand that turns it.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, PatchBuilder, Sig, Unit, View, VoiceMode};

type P = PatchBuilder;

fn pct(name: &str, default: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, 0.0, 1.0).unit(Unit::Percent).doc(doc)
}
fn secs(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max).log().unit(Unit::Seconds).doc(doc)
}
fn hz(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max).log().unit(Unit::Hz).doc(doc)
}

pub fn patch() -> Arc<Patch> {
    let mut b = P::new("Siren box");
    b.meta("synth", "A dub siren in a tin: one tone, one wobble, one slide. Hold a key and turn “speed” by hand.", 0.98);
    b.voice_mode(VoiceMode::mono(0.0, false));
    let push = b.instance1("button", &button(), &[]);
    let wobble = b.instance1("wobble", &wobble(), &[]);
    let slide = b.instance1("slide", &slide(), &[]);
    let pitch = b.instance1("pitch", &pitch(), &[wobble, slide]);
    let horn = b.instance1("horn", &horn(), &[pitch]);
    let loud = b.mul(horn, push);
    let out = b.voice_sum(loud);
    let level = b.knob(ParamSpec::new("level", 0.0, -24.0, 12.0).unit(Unit::Db).doc("Overall loudness."));
    let octaves = b.scale(level, 1.0 / 6.0206);
    let gain = b.exp2(octaves);
    let out = b.mul(out, gain);
    let out = b.label(out, "speaker");
    b.output("left", out);
    b.output("right", out);
    b.section("Wobble", View::Knobs, &["speed", "reach", "shape"], None);
    b.section("Slide", View::Knobs, &["slide", "slide time"], None);
    b.section("Horn", View::Filter, &["throat", "tone", "scream"], Some("horn/filter"));
    b.section("Button", View::Envelope, &["press", "let go", "level"], Some("button/shape"));
    b.build()
}

/// Loudness: on while the button is down.
fn button() -> Arc<Patch> {
    let mut b = P::new("button");
    let (gate, trig, vel) = (b.voice_gate(), b.voice_trigger(), b.voice_velocity());
    let press = b.knob(secs("press", 0.004, 0.001, 2.0, "How gently the button goes down."));
    let let_go = b.knob(secs("let go", 0.09, 0.005, 4.0, "How long the tone hangs on afterwards."));
    let full = b.konst(1.0);
    let env = b.kernel("shape", "adsr", Config::default(), &[("gate", gate), ("trig", trig), ("attack", press), ("sustain", full), ("release", let_go)]);
    let level = b.mul(env.first(), vel);
    b.output("level", level);
    b.build()
}

/// Up and down, in semitones.
fn wobble() -> Arc<Patch> {
    let mut b = P::new("wobble");
    let speed = b.knob(hz("speed", 3.0, 0.05, 30.0, "How fast the tone runs up and down."));
    let reach = b.knob(ParamSpec::new("reach", 7.0, 0.0, 36.0).unit(Unit::Semitones).doc("How far it runs."));
    let shape = b.knob(ParamSpec::new("shape", 1.0, 0.0, 5.0).doc("0 wail, 1 straight up and down, 2 rising, 3 two tones, 4 falling, 5 broken robot."));
    let trig = b.voice_trigger();
    let lfo = b.kernel("motor", "lfo", Config::default(), &[("hz", speed), ("shape", shape), ("trig", trig)]);
    let semitones = b.mul(lfo.out("out"), reach);
    let semitones = b.scale(semitones, 0.5);
    b.output("semitones", semitones);
    b.build()
}

/// One long bend from wherever it starts to the key that is held.
fn slide() -> Arc<Patch> {
    let mut b = P::new("slide");
    let from = b.knob(ParamSpec::new("slide", 0.0, -48.0, 48.0).unit(Unit::Semitones).doc("Starts this far above or below the key and falls towards it."));
    let time = b.knob(secs("slide time", 0.4, 0.02, 6.0, "How long the fall takes."));
    let trig = b.voice_trigger();
    let env = b.kernel("fall", "ahd", Config::default(), &[("trig", trig), ("decay", time)]);
    let semitones = b.mul(env.first(), from);
    b.output("semitones", semitones);
    b.build()
}

fn pitch() -> Arc<Patch> {
    let mut b = P::new("pitch");
    let (wobble, slide, note) = (b.input("wobble"), b.input("slide"), b.voice_note());
    let note: Sig = b.sum(&[note, wobble, slide]);
    let from_a = b.offset(note, -69.0);
    let octaves = b.scale(from_a, 1.0 / 12.0);
    let ratio = b.exp2(octaves);
    let hz = b.scale(ratio, 440.0);
    b.output("hz", hz);
    b.build()
}

/// The oscillator and the cheap little loudspeaker in the lid.
fn horn() -> Arc<Patch> {
    let mut b = P::new("horn");
    let hz_in = b.input("hz");
    let throat = b.knob(ParamSpec::new("throat", 2.6, 0.0, 3.0).doc("0 whistle, 1 flute, 2 buzz, 3 hollow pulse."));
    let tone = b.knob(hz("tone", 1800.0, 120.0, 9000.0, "How bright the horn is."));
    let scream = b.knob(pct("scream", 0.25, "A whistle at the edge of the tone."));
    let drift = b.konst(0.3);
    let osc = b.kernel("tone", "osc", Config::default(), &[("hz", hz_in), ("shape", throat), ("drift", drift)]);
    let drive = b.konst(0.35);
    let filter = b.kernel("filter", "ladder", Config::default(), &[("in", osc.first()), ("cutoff", tone), ("resonance", scream), ("drive", drive)]);
    b.output("out", filter.out("lp4"));
    b.build()
}
