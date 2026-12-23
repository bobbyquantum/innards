//! slices: a loop cut at its hits and laid out on the keys, first slice on
//! 36. Slices cut each other, as if one hand moved the needle.

use std::sync::Arc;

use innards_dsp::{Config, Zone};
use innards_engine::{ParamSpec, Patch, Unit, View, VoiceMode};

use super::parts::{self, P, bipolar, hz, pct, semis};
use crate::Preset;

/// Lay the slices of a loop from the pool on the keys from 36 up. Uses the
/// slice marks of the sample, or finds the hits itself.
pub fn slices(name: &str, sample: &str) -> Arc<Patch> {
    let mut b = P::new(name);
    b.meta("sampler", "A loop cut into its hits, one per key from 36 up. Play them in a new order, swap them, bend them.", 0.8);
    b.voice_mode(VoiceMode::poly(4));

    let (note, trig, vel) = (b.voice_note(), b.voice_trigger(), b.voice_velocity());
    let play = b.instance("play", &play(), &[]);
    // One choke group over all keys: a new slice ends the one before.
    let one_hand = vec![Zone { lo: 0, hi: 127, choke: 1, ..Default::default() }];
    let config = Config { sample: Some(sample.into()), mode: 1, zones: one_hand, ..Default::default() };
    let ins = [("trig", trig), ("note", note), ("velocity", vel), ("gate", play[0]), ("shift", play[1]), ("start", play[2]), ("pitch", play[3])];
    let cut = b.kernel("slices", "slicer", config, &ins);
    let env = b.instance1("decay", &decay(), &[]);
    let env = b.scale(env, 1.65);
    let (l, r) = (b.mul(cut.out("left"), env), b.mul(cut.out("right"), env));
    let tone = b.instance("filter", &filter(), &[l, r]);
    let all = parts::collect(&mut b, tone[0], tone[1]);
    let dirt = b.instance("dirt", &dirt(), &all);
    let again = b.instance("repeat", &repeat(), &dirt);
    let wet = b.instance("room", &room(), &again);
    parts::finish(&mut b, [wet[0], wet[1]]);

    b.section("Loop", View::Sample, &["tune", "start", "hold", "decay"], Some("slices"));
    b.section("Shuffle", View::Knobs, &["swap", "chance"], None);
    b.section("Filter", View::Filter, &["cutoff", "resonance", "snap", "touch"], Some("filter/filter left"));
    b.section("Dirt", View::Knobs, &["drive", "crush", "press"], None);
    b.section("Repeat", View::Knobs, &["repeat", "repeat length", "repeat pitch"], None);
    b.section("Output", View::Knobs, &["room", "level"], None);
    b.build()
}

fn play() -> Arc<Patch> {
    let mut b = P::new("play");
    let hold = b.knob(ParamSpec::switch("hold", false).doc("Off: a tap plays the whole slice. On: it sounds only while the key is down."));
    let gate = b.voice_gate();
    let free = parts::rest(&mut b, hold);
    let gate = b.max(gate, free);
    let swap = b.knob(ParamSpec::new("swap", 0.0, -16.0, 16.0).steps().doc("Moves every key on to another slice: a new beat from the same part."));
    let chance = b.knob(pct("chance", 0.0, "How often a hit lands on some other slice."));
    // One roll of the dice per hit, used twice: whether, and where to.
    let dice = b.voice_random();
    let far = b.abs(dice);
    let hit = b.gt(chance, far);
    let many = b.scale(dice, 997.0);
    let many = b.wrap(many);
    let many = b.scale(many, 16.0);
    let some = b.floor(many);
    let away = b.mul(some, hit);
    let shift = b.add(swap, away);
    let start = b.knob(pct("start", 0.0, "Skips the front of every slice: softer, then ghostly."));
    let start = b.scale(start, 0.9);
    let tune = b.knob(semis("tune", 0.0, 24.0, "Slower and lower, or faster and higher, like a turntable."));
    b.output("gate", gate);
    b.output("shift", shift);
    b.output("start", start);
    b.output("semitones", tune);
    b.build()
}

/// 25 ms to 3 s; at the top slices ring for their whole length.
fn decay() -> Arc<Patch> {
    let mut b = P::new("decay");
    let knob = b.knob(pct("decay", 1.0, "Cuts slices short, down to ticks."));
    let trig = b.voice_trigger();
    let octaves = b.scale(knob, 7.0);
    let ratio = b.exp2(octaves);
    let time = b.scale(ratio, 0.025);
    let hold = b.scale(time, 0.2);
    let none = b.konst(0.0);
    let env = b.kernel("shape", "ahd", Config::default(), &[("trig", trig), ("attack", none), ("hold", hold), ("decay", time)]);
    let top = b.konst(0.995);
    let open = b.gt(knob, top);
    let level = b.max(env.first(), open);
    b.output("level", level);
    b.build()
}

fn filter() -> Arc<Patch> {
    let mut b = P::new("filter");
    let x = [b.input("left"), b.input("right")];
    let cutoff = b.knob(hz("cutoff", 18_000.0, 60.0, 20_000.0, "How much of the treble gets through."));
    let resonance = b.knob(pct("resonance", 0.15, "Emphasises the edge, up to a whistle."));
    let snap = b.knob(bipolar("snap", 0.0, "Right: every slice starts bright and closes. Left: it opens up."));
    let touch = b.knob(pct("touch", 0.5, "How much duller soft hits are."));
    let (trig, vel) = (b.voice_trigger(), b.voice_velocity());
    let (none, time) = (b.konst(0.001), b.konst(0.18));
    let env = b.kernel("snap shape", "ahd", Config::default(), &[("trig", trig), ("attack", none), ("decay", time)]);
    let by_env = b.mul(env.first(), snap);
    let by_env = b.scale(by_env, 5.0);
    let soft = b.offset(vel, -1.0);
    let by_touch = b.mul(soft, touch);
    let by_touch = b.scale(by_touch, 6.0);
    let octaves = b.add(by_env, by_touch);
    let ratio = b.exp2(octaves);
    let hz = b.mul(cutoff, ratio);
    let (lo, hi) = (b.konst(30.0), b.konst(20_000.0));
    let hz = b.clamp(hz, lo, hi);
    let clean = b.konst(0.0);
    let x = parts::low_pass(&mut b, x, hz, resonance, clean);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

fn dirt() -> Arc<Patch> {
    let mut b = P::new("dirt");
    let x = [b.input("left"), b.input("right")];
    let crush = b.knob(pct("crush", 0.0, "Fewer bits and samples: early sampler, then wreckage."));
    let x = parts::crush(&mut b, x, crush);
    let drive = b.knob(pct("drive", 0.1, "Pushes the loop into a hot channel."));
    let x = parts::drive(&mut b, x, drive, 30.0);
    let press = b.knob(pct("press", 0.2, "Squeezes the loop until the room between the hits pumps."));
    let x = parts::press(&mut b, "press", x, press);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

/// The mod wheel, or the switch, holds the last moment and repeats it in time.
fn repeat() -> Arc<Patch> {
    let mut b = P::new("repeat");
    let x = [b.input("left"), b.input("right")];
    let on = b.knob(ParamSpec::switch("repeat", false).doc("Grabs what plays right now and repeats it. The mod wheel does the same."));
    let wheel = b.mod_wheel();
    let gate = b.max(on, wheel);
    let beats = b.knob(ParamSpec::new("repeat length", 0.25, 0.0625, 2.0).log().unit(Unit::Beats).doc("Length of the piece that repeats."));
    let tempo = b.tempo();
    let sixty = b.konst(60.0);
    let beat = b.div(sixty, tempo);
    let length = b.mul(beats, beat);
    let pitch = b.knob(semis("repeat pitch", 0.0, 12.0, "Every repeat climbs or falls by this much."));
    let x = parts::stereo(&mut b, "grab", "stutter", x, &[("gate", gate), ("length", length), ("pitch", pitch)]);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

fn room() -> Arc<Patch> {
    let mut b = P::new("room");
    let x = [b.input("left"), b.input("right")];
    let amount = b.knob(pct("room", 0.0, "Puts the loop into a live room."));
    let mix = b.scale(amount, 0.7);
    let (size, decay, low) = (b.konst(9.0), b.konst(1.0), b.konst(150.0));
    let x = parts::stereo(&mut b, "room", "room", x, &[("size", size), ("decay", decay), ("low cut", low), ("mix", mix)]);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

pub fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("dusty fingers", &["hip hop", "lo-fi"], &[("tune", -3.0), ("crush", 0.35), ("cutoff", 7000.0), ("drive", 0.25), ("press", 0.4)]),
        p("tight chops", &["dry", "short"], &[("decay", 0.42), ("snap", 0.2), ("press", 0.3), ("drive", 0.15), ("level", 0.0)]),
        p("double time", &["fast", "jungle"], &[("tune", 5.0), ("press", 0.55), ("drive", 0.3), ("room", 0.12), ("level", -1.0)]),
        p("dice", &["random", "glitch"], &[("chance", 0.6), ("decay", 0.7), ("room", 0.1)]),
        p("submerged", &["dark", "filter"], &[("cutoff", 480.0), ("resonance", 0.35), ("snap", 0.35), ("touch", 0.8), ("press", 0.75), ("drive", 0.3), ("level", -3.5)]),
        p("backbone", &["heavy", "slow"], &[("tune", -7.0), ("press", 0.75), ("drive", 0.5), ("room", 0.25), ("level", -2.0)]),
        p("blown fuse", &["distorted", "hard"], &[("drive", 0.95), ("crush", 0.5), ("press", 0.4), ("level", -1.0)]),
        p("other side", &["dub", "wet"], &[("swap", 4.0), ("snap", -0.4), ("cutoff", 3000.0), ("room", 0.8), ("start", 0.1), ("level", 2.0)]),
        p("stuck needle", &["repeat", "glitch"], &[("repeat", 1.0), ("repeat length", 0.125), ("press", 0.4), ("level", -2.0)]),
        p("tin can", &["thin", "small"], &[("tune", 12.0), ("crush", 0.6), ("decay", 0.5), ("cutoff", 9000.0), ("press", 0.45), ("level", -1.5)]),
    ]
}
