//! deck: a loop on a tape machine. Keys start the motor and set its speed;
//! let go and it runs down. The mod wheel drags the tape by hand.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, Unit, View, VoiceMode};

use super::parts::{self, P, hz, pct, secs};
use crate::Preset;

/// A tape loop from any sample in the pool. Key 60 plays it as recorded.
pub fn deck(name: &str, sample: &str) -> Arc<Patch> {
    let mut b = P::new(name);
    b.meta("sampler", "A loop on an old tape machine: keys set the speed, letting go stops the motor, the mod wheel scrubs.", 0.09);
    b.voice_mode(VoiceMode::mono(0.0, true));

    let motor = b.instance("motor", &motor(), &[]);
    let tape = b.instance("tape", &tape(sample), &motor);
    let env = b.instance1("fader", &fader(), &[]);
    let (l, r) = (b.mul(tape[0], env), b.mul(tape[1], env));
    let all = parts::collect(&mut b, l, r);
    let head = b.instance("playback head", &head(), &all);
    let wet = b.instance("space", &space(), &head);
    parts::finish(&mut b, [wet[0], wet[1]]);

    b.section("Tape", View::Sample, &["start", "length", "splice", "restart"], Some("tape/deck"));
    b.section("Motor", View::Scope, &["speed", "keyboard", "inertia", "wow"], Some("tape/deck"));
    b.section("Fader", View::Knobs, &["fade in", "fade out"], None);
    b.section("Head", View::Knobs, &["wear", "dust", "treble"], None);
    b.section("Space", View::Knobs, &["echo", "hall", "level"], None);
    b.build()
}

/// Speed of the tape: the knob, bent by the keys, zero once they are let go.
fn motor() -> Arc<Patch> {
    let mut b = P::new("motor");
    let speed = b.knob(ParamSpec::new("speed", 1.0, -2.0, 2.0).unit(Unit::Ratio).doc("1 is as recorded, ½ an octave down, below 0 runs backwards."));
    let follow = b.knob(ParamSpec::switch("keyboard", true).doc("On: keys play the tape at other speeds, 60 is normal. Off: every key plays the same."));
    let inertia = b.knob(secs("inertia", 0.25, 0.005, 3.0, "How long the motor takes to get going, change speed and stop."));
    let (gate, note) = (b.voice_gate(), b.voice_note());
    let from_c = b.offset(note, -60.0);
    let from_c = b.mul(from_c, follow);
    let octaves = b.scale(from_c, 1.0 / 12.0);
    let ratio = b.exp2(octaves);
    let run = b.mul(speed, ratio);
    let run = b.mul(run, gate);
    let (lo, hi) = (b.konst(-2.0), b.konst(2.0));
    let run = b.clamp(run, lo, hi);
    let run = b.label(run, "target speed");
    b.output("speed", run);
    b.output("inertia", inertia);
    b.build()
}

fn tape(sample: &str) -> Arc<Patch> {
    let mut b = P::new("tape");
    let (speed, inertia) = (b.input("speed"), b.input("inertia"));
    let start = b.knob(pct("start", 0.0, "Where the loop begins."));
    let length = b.knob(pct("length", 1.0, "How much of the tape goes round, down to a stutter."));
    let splice = b.knob(secs("splice", 0.02, 0.001, 0.5, "A hard cut, or a soft crossfade where the ends meet."));
    let wow = b.knob(pct("wow", 0.2, "The wobble of a machine that has seen better days."));
    let restart = b.knob(ParamSpec::switch("restart", true).doc("On: every new note starts at the beginning. Off: the tape goes on from where it stopped."));
    let trig = b.voice_trigger();
    let trig = b.mul(trig, restart);
    let start = b.scale(start, 0.95);
    let short = b.mul(length, length);
    let left = parts::rest(&mut b, start);
    let span = b.mul(short, left);
    let least = b.konst(0.004);
    let span = b.max(span, least);
    let end = b.add(start, span);
    // The wheel takes the reels in hand as soon as it leaves the bottom.
    let wheel = b.mod_wheel();
    let touched = b.konst(0.01);
    let hand = b.gt(wheel, touched);
    let there = b.mul(wheel, span);
    let there = b.add(start, there);
    let ins = [
        ("speed", speed),
        ("inertia", inertia),
        ("scrub", hand),
        ("place", there),
        ("trig", trig),
        ("start", start),
        ("end", end),
        ("loop fade", splice),
        ("wow", wow),
    ];
    let t = b.kernel("deck", "tapedeck", Config { sample: Some(sample.into()), ..Default::default() }, &ins);
    b.output("left", t.out("left"));
    b.output("right", t.out("right"));
    b.build()
}

/// Velocity sets how far the fader goes up.
fn fader() -> Arc<Patch> {
    let mut b = P::new("fader");
    let up = b.knob(secs("fade in", 0.01, 0.002, 8.0, "How long the fader takes to come up."));
    let down = b.knob(secs("fade out", 0.5, 0.01, 10.0, "How long it takes to go down after the key is released."));
    let (gate, trig, vel) = (b.voice_gate(), b.voice_trigger(), b.voice_velocity());
    let one = b.konst(1.0);
    let env = b.kernel("shape", "adsr", Config::default(), &[("gate", gate), ("trig", trig), ("attack", up), ("sustain", one), ("release", down)]);
    let time = b.konst(0.01);
    let vel = b.kernel("ease", "slew", Config::default(), &[("in", vel), ("up", time), ("down", time)]);
    let level = b.mul(env.first(), vel.first());
    b.output("level", level);
    b.build()
}

fn head() -> Arc<Patch> {
    let mut b = P::new("playback head");
    let x = [b.input("left"), b.input("right")];
    let wear = b.knob(pct("wear", 0.3, "How often this tape has been played: warm, then dull and crumbling."));
    let octaves = b.scale(wear, -2.6);
    let ips = b.exp2(octaves);
    let ips = b.scale(ips, 15.0);
    let drive = b.scale(wear, 0.6);
    let drive = b.offset(drive, 0.15);
    let hiss = b.scale(wear, 0.4);
    let age = b.scale(wear, 0.7);
    let none = b.konst(0.0);
    let x = parts::stereo(&mut b, "tape", "tape", x, &[("speed", ips), ("drive", drive), ("hiss", hiss), ("age", age), ("wow", none)]);
    let dust = b.knob(pct("dust", 0.0, "Crackle and rumble, as if it had been copied from a record."));
    let half = b.scale(dust, 0.4);
    let mix = b.scale(dust, 20.0);
    let one = b.konst(1.0);
    let mix = b.min(mix, one);
    let x = parts::stereo(&mut b, "dust", "vinyl", x, &[("crackle", dust), ("noise", half), ("rumble", half), ("scratch", half), ("warp", none), ("wear", half), ("mix", mix)]);
    let treble = b.knob(hz("treble", 12_000.0, 150.0, 20_000.0, "Closes the sound down to a murmur from the next room."));
    let flat = b.konst(0.1);
    let x = parts::low_pass(&mut b, x, treble, flat, none);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

fn space() -> Arc<Patch> {
    let mut b = P::new("space");
    let x = [b.input("left"), b.input("right")];
    let echo = b.knob(pct("echo", 0.0, "A second machine that answers in time with the song."));
    let tempo = b.tempo();
    let sixty = b.konst(60.0);
    let beat = b.div(sixty, tempo);
    let (l, r) = (b.scale(beat, 0.75), b.scale(beat, 1.0));
    let mix = b.scale(echo, 0.55);
    let back = b.scale(echo, 0.65);
    let back = b.offset(back, 0.15);
    let x = parts::stereo(&mut b, "echo", "echo", x, &[("time l", l), ("time r", r), ("feedback", back), ("mix", mix)]);
    let hall = b.knob(pct("hall", 0.15, "From a dry room to a place without walls."));
    let octaves = b.scale(hall, 3.0);
    let decay = b.exp2(octaves);
    let decay = b.scale(decay, 1.5);
    let mix = b.scale(hall, 0.85);
    let x = parts::stereo(&mut b, "hall", "hall", x, &[("decay", decay), ("mix", mix)]);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

pub fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("half speed", &["slow", "ambient"], &[("speed", 0.5), ("wear", 0.45), ("hall", 0.45), ("fade in", 0.4), ("fade out", 2.5), ("level", 1.0)]),
        p("backwards", &["reverse", "dreamy"], &[("speed", -1.0), ("hall", 0.5), ("fade in", 0.2), ("echo", 0.3), ("level", 3.0)]),
        p("dying batteries", &["slow", "broken"], &[("inertia", 2.2), ("wow", 0.8), ("wear", 0.75), ("fade out", 2.5), ("level", 2.0)]),
        p("found in the attic", &["lo-fi", "dusty"], &[("wear", 0.8), ("dust", 0.7), ("wow", 0.45), ("treble", 4500.0), ("hall", 0.1), ("level", 2.0)]),
        p("locked groove", &["loop", "rhythmic"], &[("length", 0.3), ("splice", 0.004), ("start", 0.12), ("inertia", 0.02), ("hall", 0.08), ("wow", 0.1)]),
        p("murmur", &["dark", "drone"], &[("speed", 0.25), ("keyboard", 0.0), ("treble", 900.0), ("splice", 0.4), ("hall", 0.9), ("fade in", 2.5), ("fade out", 6.0), ("wear", 0.5), ("level", 2.0)]),
        p("double speed", &["bright", "playful"], &[("speed", 2.0), ("keyboard", 0.0), ("wear", 0.1), ("hall", 0.2), ("inertia", 0.05)]),
        p("two machines", &["dub", "echo"], &[("echo", 0.85), ("wear", 0.4), ("hall", 0.25), ("restart", 0.0), ("treble", 7000.0)]),
        p("crumbs", &["stutter", "glitch"], &[("length", 0.1), ("start", 0.4), ("splice", 0.002), ("inertia", 0.01), ("echo", 0.4), ("wear", 0.05), ("hall", 0.3)]),
    ]
}
