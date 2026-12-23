//! popvox: a modern pop voice. The singer goes through a real pitch
//! corrector, gets harmonies in key, a double and echoes on demand.

use std::sync::Arc;

use innards_dsp::Config;
use innards_dsp::singer::{LOOK_AHEAD, PRESETS, Preset as Person};
use innards_engine::{Patch, PatchBuilder, View, VoiceMode};

use super::parts::{self, *};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "popvox", build, presets };

fn build() -> Arc<Patch> {
    let mut b = device("Popvox", "voice", "Hard-tuned pop lead with harmonies in key, a double, airy top and echo throws.", 0.90);
    b.voice_mode(VoiceMode::mono(0.0, false));

    let names: Vec<&str> = PRESETS.iter().map(|p| p.name).collect();
    let who = b.knob(choice("voice", 2, &names, "Who sings: Wren is the airy pop soprano; Ada and Juno are altos, Milo a tenor, Rook rough, Bram a bass, Sprite a child."));
    let people: Vec<&'static Person> = PRESETS.iter().collect();
    let person = b.instance("who is singing", &parts::cast("who is singing", &people), &[who]);
    let take = take();
    // Levels and presets were settled with a lead this loose. (These two were
    // left open at first, and read 1 by accident; 0 would be a steadier lead.)
    let (cents, looser) = (b.konst(1.0), b.konst(1.0));
    let (cents, looser) = (b.label(cents, "cents off"), b.label(looser, "looser"));
    let other = b.konst(0.0);
    let other = b.label(other, "somebody else");
    let ins: Vec<_> = person.iter().copied().chain([cents, looser, other]).collect();
    let lead = b.instance1("singer", &take, &ins);
    let lead = b.voice_sum(lead);
    let lead = b.label(lead, "lead");

    let tuned = b.instance("tuning", &tuning(), &[lead]);
    let harmony = b.instance("harmonies", &harmonies(), &[tuned[0]]);
    let double = b.instance("double", &parts::double(&take), &person);
    // Tuner and harmonies take their time; everybody waits for the last.
    let double = b.instep("double in step", Stereo::of(&double), "autotune, harmony");
    let lead = b.instep("lead in step", Stereo::of(&tuned), "harmony");
    let sides = b.plus(Stereo::of(&harmony), double);
    let y = b.plus(lead, sides);

    let y = b.stage("body and presence", &parts::tone(Tone { low_cut: 110.0, body: -2.5, presence: 2.0, air: 5.0, gain: 9.0 }), y, &[]);
    let y = b.stage("evenness", &parts::evenness(0.6), y, &[]);
    let y = b.stage("de-esser", &parts::de_esser(0.5), y, &[]);
    let y = b.stage("echo", &echo_throw(), y, &[]);
    let y = b.stage("plate", &plate(), y, &[]);
    let y = b.stage("output", &parts::output(4.0), y, &[]);
    b.stereo_out(y);

    b.section("Singer", View::Voice, &["voice", "size", "breath", "effort", "human", "phrasing", "breaths", "word starts", "head voice", "diction", "touch"], Some("singer/throat"));
    b.section("Tuning", View::Pitch, &["key", "scale", "snap to", "retune", "throat"], Some("tuning/autotune"));
    b.section("Backing", View::Knobs, &["harmonies", "voice 1", "voice 2", "octave", "double"], Some("harmonies/singers"));
    b.section("Tone", View::Eq, &["body", "presence", "air", "de-ess", "compress"], Some("body and presence/eq"));
    b.section("Echo", View::Space, &["echo", "throw", "echo time", "repeats", "plate"], None);
    b.section("Output", View::Knobs, &["level"], None);
    finish(b)
}

/// The singer, with one knob between machine and person.
fn take() -> Arc<Patch> {
    let mut b = PatchBuilder::new("singer");
    let mut t = Traits::inputs(&mut b);
    let cents = b.input("cents off");
    let looser = b.input("looser");
    let other = b.input("somebody else");
    let k = b.knob(swing("size", 0.0, "Build of the singer: up is bigger and older, down smaller and younger."));
    t.lean(&mut b, "gender", k, -0.4);
    let k = b.knob(swing("breath", 0.0, "More or less air in the voice."));
    t.lean(&mut b, "breath", k, 0.6);
    let k = b.knob(swing("effort", 0.0, "Down is soft and close, up is belted."));
    t.lean(&mut b, "tension", k, 0.5);
    let press = b.voice_pressure();
    t.lean(&mut b, "tension", press, 0.3);
    let human = b.knob(percent("human", 0.15, "Slides, vibrato and drift the singer brings along; the tuner makes steps out of them."));
    for name in ["vibrato", "drift", "scoop"] {
        t.times(&mut b, name, human);
    }
    t.lean(&mut b, "scoop", human, 0.5);
    t.lean(&mut b, "drift", looser, 0.5);
    parts::habits(&mut b, &mut t, None);
    let wheel = b.mod_wheel();
    t.lean(&mut b, "vibrato", wheel, 0.7);
    let throat = parts::throat(&mut b, Timing::Ahead, &t, cents, 0.3, wires! { "other": other });
    b.output("voice", throat.out("out"));
    finish(b)
}

/// The pitch corrector. It is told the note being played, or left to find
/// the nearest one in the scale.
fn tuning() -> Arc<Patch> {
    let mut b = PatchBuilder::new("tuning");
    let x = b.input("voice");
    let note = b.voice_note();
    let note = b.voice_sum(note);
    // The singer is this much behind the keys.
    let late = b.konst(LOOK_AHEAD);
    let late = b.label(late, "singer's look-ahead");
    let note = b.place("note in step", "delay", Config::default(), wires! { "in": note, "time": late }).first();
    let snap = b.knob(choice("snap to", 0, &["played notes", "scale"], "Tunes to the notes you play, or lets slides and bends jump along the scale."));
    let off = b.konst(0.0);
    let target = b.select(snap, off, note);
    let target = b.label(target, "target note");
    let speed = b.knob(from_zero(seconds("retune", 0.0, 0.001, 0.3, "Time to reach the note: zero is the hard robotic step.")));
    let ms = b.scale(speed, 1000.0);
    let ms = b.label(ms, "milliseconds");
    let k = b.place("autotune", "autotune", Config::default(), wires! {
        "left": x, "right": x, "key": key(), "scale": scale(1), "note": target, "speed": ms, "humanize": 0.0,
        "sensitivity": 0.6,
        "formant": semitones("throat", 0.0, -7.0, 7.0, "Changes the size of the head after tuning: down is a giant, up a cartoon."),
    });
    b.output("left", k.out("left"));
    b.output("right", k.out("right"));
    finish(b)
}

const INTERVALS: [&str; 15] = [
    "octave below", "seventh below", "sixth below", "fifth below", "fourth below", "third below", "second below",
    "unison", "second above", "third above", "fourth above", "fifth above", "sixth above", "seventh above",
    "octave above",
];

fn interval(name: &str, steps: f32) -> innards_engine::ParamSpec {
    let mut p = choice(name, 0, &INTERVALS, "Interval to the lead, counted in steps of the scale.");
    (p.min, p.max, p.default) = (-7.0, 7.0, steps);
    p
}

/// Backing voices made from the tuned lead, always inside the scale.
fn harmonies() -> Arc<Patch> {
    let mut b = PatchBuilder::new("harmonies");
    let x = b.input("lead");
    let amount = b.knob(percent("harmonies", 0.0, "Level of the two harmony voices; set key and scale first."));
    let octave = b.knob(percent("octave", 0.0, "A quiet voice an octave below."));
    let k = b.place("singers", "harmony", Config::default(), wires! {
        "in": x, "key": key(), "scale": scale(1),
        "steps 1": interval("voice 1", 2.0), "steps 2": interval("voice 2", -3.0), "steps 3": -7.0,
        "level 1": amount, "level 2": amount, "level 3": octave,
        "tight": 1.0, "humanize": 0.15, "spread": 0.85, "dry": 0.0,
    });
    b.stereo_out(Stereo { l: k.out("left"), r: k.out("right") });
    finish(b)
}

/// An echo that hears only what is thrown at it.
fn echo_throw() -> Arc<Patch> {
    let mut b = PatchBuilder::new("echo");
    let x = b.stereo_in();
    let always = b.knob(percent("echo", 0.08, "Echo that is always there, in the gaps between words."));
    let throw = b.knob(percent("throw", 0.0, "Turn up on a word and it flies off into the echo: made for automation."));
    let feed = b.max(always, throw);
    let feed = b.soften("no clicks", feed, 0.015);
    let feed = b.times(x, feed);
    let time = b.knob(note("echo time", N4, N2, "Length of the echo in notes."));
    let time = b.instance("note length", &note_length(), &[time])[1];
    let wet = b.effect("echoes", "echo", feed, wires! {
        "time l": time, "time r": time, "cross": 1.0, "low cut": 300.0, "high cut": 4500.0, "drive": 0.15,
        "wow": 0.05, "flutter": 0.0, "mix": 1.0,
        "feedback": percent("repeats", 0.35, "How often the echo comes back."),
    });
    let y = b.plus(x, wet);
    b.stereo_out(y);
    finish(b)
}

fn plate() -> Arc<Patch> {
    let mut b = PatchBuilder::new("plate");
    let x = b.stereo_in();
    let y = b.effect("plate reverb", "plate", x, wires! {
        "predelay": 0.03, "decay": 1.7, "low cut": 260.0, "high cut": 12_000.0,
        "mix": percent("plate", 0.12, "Bright space behind the voice."),
    });
    b.stereo_out(y);
    finish(b)
}

/// Position of a voice in the `voice` knob.
fn voice(name: &str) -> f32 {
    PRESETS.iter().position(|p| p.name == name).unwrap_or_else(|| panic!("no voice called {name}")) as f32
}

#[rustfmt::skip]
fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("neon wren", &["pop", "tuned", "airy"], &[("voice", voice("Wren")), ("double", 0.3), ("plate", 0.14), ("level", -2.0)]),
        p("hard steps", &["robot", "hard", "tuned"], &[("voice", voice("Milo")), ("human", 0.6), ("retune", 0.0), ("snap to", 1.0), ("double", 0.15), ("compress", 0.8), ("echo", 0.12), ("level", -3.5)]),
        p("glue and glass", &["natural", "polished", "pop"], &[("voice", voice("Juno")), ("retune", 0.06), ("human", 0.7), ("double", 0.25), ("presence", 1.0), ("level", -4.0)]),
        p("three part chorus", &["harmony", "chorus", "wide"], &[("voice", voice("Juno")), ("harmonies", 0.6), ("voice 1", 2.0), ("voice 2", 4.0), ("double", 0.5), ("plate", 0.2), ("level", -1.5)]),
        p("octave shadow", &["low", "dark", "octave"], &[("voice", voice("Ada")), ("octave", 0.7), ("throat", -1.0), ("breath", 0.2), ("double", 0.2), ("echo", 0.15), ("presence", 3.0), ("level", -3.5)]),
        p("cartoon star", &["high", "toy", "bright"], &[("voice", voice("Wren")), ("size", -0.3), ("throat", 3.0), ("double", 0.35), ("body", -4.0), ("level", -3.5)]),
        p("late night trap", &["dark", "tuned", "echo"], &[("voice", voice("Rook")), ("effort", -0.3), ("human", 0.5), ("snap to", 1.0), ("scale", 2.0), ("echo", 0.22), ("repeats", 0.5), ("octave", 0.25), ("compress", 0.8), ("plate", 0.2), ("level", -4.0)]),
        p("stacked to the sky", &["anthem", "wide", "harmony"], &[("voice", voice("Wren")), ("harmonies", 0.75), ("voice 1", 2.0), ("voice 2", -3.0), ("octave", 0.35), ("double", 0.8), ("plate", 0.28), ("echo", 0.12), ("level", -1.0)]),
        p("whisper hook", &["soft", "close", "airy"], &[("voice", voice("Ada")), ("breath", 0.5), ("effort", -0.4), ("compress", 0.9), ("double", 0.6), ("presence", 4.0), ("plate", 0.08), ("level", -3.0)]),
    ]
}
