//! kindred: strings that hear each other. What all voices play together goes
//! once through moving air and back into every string, so a chord slowly
//! wakes up overtones that nobody played, and a single key left ringing
//! answers whatever is played beside it. Only possible because the wiring
//! of the voices and the wiring after them are one patch.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Patch, Prim, View, VoiceMode};

use super::parts::{self, P, choice, mode, pct, pick, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "kindred", build, presets };

/// The second string of each voice, in semitones above the first.
const PARTNERS: [(&str, f32); 7] = [
    ("same", 0.05),
    ("octave below", -12.0),
    ("fourth", 4.98),
    ("fifth", 7.02),
    ("octave", 12.03),
    ("twelfth", 19.02),
    ("two octaves", 24.05),
];

fn build() -> Arc<Patch> {
    let mut b = P::new("kindred");
    b.meta("synth", "Strings that hear each other: chords wake up overtones nobody played.", 0.47);
    b.voice_mode(VoiceMode::poly(6));

    let note = b.voice_note();
    let bend = b.instance1("vibrato", &parts::vibrato(0.0), &[]);
    let pitch = b.add(note, bend);
    let pitch = b.label(pitch, "pitch");
    // What everybody played a moment ago.
    let (heard, back) = b.feedback("a moment ago");
    let touch = b.instance("touch", &touch(), &[]);
    let pair = b.instance("strings", &strings(), &[pitch, touch[0], touch[1], heard]);
    let (l, r) = parts::collect(&mut b, pair[0], pair[1]);
    // The way round goes sample by sample, so only what must be is on it.
    let all = b.voice_sum(pair[2]);
    let all = b.label(all, "all strings");
    let air = b.instance1("air", &air(), &[all]);
    b.close(back, air);
    let room = b.instance("room", &room(), &[l, r, air]);
    let out = b.instance("output", &parts::output(), &room);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section("Breath", View::Envelope, &["attack", "decay", "sustain", "release"], Some("touch/breath envelope"));
    b.section("Touch", View::Knobs, &["pluck", "breath", "velocity"], None);
    b.section("Strings", View::Scope, &["partner", "partner level", "ring", "softness", "metal"], Some("strings/string"));
    b.section("Air", View::Filter, &["kinship", "colour", "weather"], Some("air/window"));
    b.section("Output", View::Space, &["room", "width", "vibrato", "level"], Some("room/hall"));
    b.build()
}

/// Everything that sets a string moving: a pluck, and breath over it for as
/// long as the key is held.
fn touch() -> Arc<Patch> {
    let mut b = P::new("touch");
    let (gate, trig) = (b.voice_gate(), b.voice_trigger());
    let a = b.knob(parts::attack("attack", 0.6, "How long the breath takes to rise. The pluck doesn't wait for it."));
    let d = b.knob(secs("decay", 2.0, 0.005, 15.0, "How long the breath takes to settle."));
    let s = b.knob(pct("sustain", 0.6, "How much breath stays while the key is held."));
    let r = b.knob(secs("release", 1.2, 0.005, 15.0, "How long the strings go on after the key is released."));
    let env = b.kernel(
        "breath envelope",
        "adsr",
        Config::default(),
        &[("gate", gate), ("trig", trig), ("attack", a), ("decay", d), ("sustain", s), ("release", r)],
    );
    let breath = b.knob(pct("breath", 0.45, "Wind over the strings while the key is held; pressure and the mod wheel blow harder."));
    let (press, wheel) = (b.voice_pressure(), b.mod_wheel());
    let hand = b.max(press, wheel);
    let hand = b.scale(hand, 0.6);
    let breath = b.add(breath, hand);
    let how = b.knob(pct("velocity", 0.6, "How much harder keys are louder and brighter."));
    let hard = parts::touch(&mut b, how);
    let noise = b.kernel("wind", "noise", Config::default(), &[]).out("pink");
    let blow = b.mul(noise, env.first());
    let blow = b.mul(blow, breath);
    let blow = b.mul(blow, hard);
    let blow = b.scale(blow, 0.9);
    let pluck = b.knob(pct("pluck", 0.5, "How hard the string is plucked when a key is struck; at zero only the breath plays it."));
    let pluck = b.mul(pluck, hard);
    b.output("blow", blow);
    b.output("pluck", pluck);
    b.build()
}

/// Two strings a voice. The first is plucked, both feel the wind, and each
/// hears what the others play: the second sounds only because of that.
fn strings() -> Arc<Patch> {
    let mut b = P::new("strings");
    let (note, blow, pluck, heard) = (b.input("pitch"), b.input("blow"), b.input("pluck"), b.input("heard"));
    let (gate, trig) = (b.voice_gate(), b.voice_trigger());
    let ring = b.knob(secs("ring", 6.0, 0.3, 20.0, "How long the strings ring by themselves."));
    let soft = b.knob(pct("softness", 0.45, "From steel to felt: how soon the highs die."));
    let metal = b.knob(pct("metal", 0.0, "Bends the overtones apart, towards bars and bells."));
    let fade = b.knob(secs("release", 0.8, 0.005, 15.0, "How long the strings go on after the key is released."));

    let hz = b.instance1("string pitch", &parts::to_hz(), &[note]);
    let two = b.konst(2.0);
    let mute = b.min(fade, two);
    let (body, thumb) = (b.konst(0.2), b.konst(0.4));
    let ease = b.instance("fair share", &fair_share(), &[hz, ring]);
    let wind = b.mul(blow, ease[1]);
    let others = b.mul(heard, ease[0]);
    let drive = b.add(wind, others);
    let first = b
        .kernel(
            "string",
            "string",
            mode(0),
            &[
                ("hz", hz),
                ("trig", trig),
                ("velocity", pluck),
                ("gate", gate),
                ("in", drive),
                ("decay", ring),
                ("damping", soft),
                ("stiffness", metal),
                ("release", mute),
                ("body", body),
                ("hardness", thumb),
            ],
        )
        .first();

    let which = b.knob(choice("partner", 3, &PARTNERS.map(|p| p.0), "The second string of every key. Nobody plucks it: it only answers."));
    let above = pick(&mut b, which, &PARTNERS.map(|p| p.1));
    let second = b.add(note, above);
    let second = b.instance1("partner pitch", &parts::to_hz(), &[second]);
    let (zero, full, snap) = (b.konst(0.0), b.konst(1.0), b.konst(0.002));
    let held = b.kernel("damper", "adsr", Config::default(), &[("gate", gate), ("attack", zero), ("decay", snap), ("sustain", full), ("release", fade)]);
    let answer = b.knob(pct("partner level", 0.6, "How loud the second string is."));
    let loud = b.mul(held.first(), answer);
    let second = b.instance1("partner string", &partner(), &[first, blow, heard, second, ring, soft, loud]);
    let both = b.add(first, second);

    let width = b.knob(pct("width", 0.6, "Puts each string and its partner on opposite sides."));
    let dice = b.voice_random();
    let side = b.mul(dice, width);
    let away = b.scale(side, -1.0);
    let place = parts::pan();
    let one = b.instance("first place", &place, &[first, side]);
    let two = b.instance("second place", &place, &[second, away]);
    let (l, r) = (b.add(one[0], two[0]), b.add(one[1], two[1]));
    b.output("left", l);
    b.output("right", r);
    b.output("both", both);
    b.build()
}

/// A string gathers what drives it for as long as it rings: `sound` and
/// `wind` are how much to give for the same loudness at every pitch and ring.
fn fair_share() -> Arc<Patch> {
    let mut b = P::new("fair share");
    let (hz, ring) = (b.input("hz"), b.input("ring"));
    let rounds = b.mul(hz, ring);
    let seven = b.konst(6.9);
    let share = b.div(seven, rounds);
    let one = b.konst(1.0);
    let share = b.min(share, one);
    let wind = b.sqrt(share);
    b.output("sound", share);
    b.output("wind", wind);
    b.build()
}

/// The string that is never touched: a loop as long as one of its waves,
/// built for exactly as long a ring as its neighbour's.
fn partner() -> Arc<Patch> {
    let mut b = P::new("partner string");
    let (near, blow, far) = (b.input("neighbour"), b.input("blow"), b.input("heard"));
    let (hz, ring, soft, loud) = (b.input("hz"), b.input("ring"), b.input("softness"), b.input("level"));
    let ease = b.instance("fair share", &fair_share(), &[hz, ring]);
    // What comes out of the loop is levelled, noise too much so.
    let one = b.konst(1.0);
    let more = b.div(one, ease[1]);
    let wind = b.mul(blow, more);
    let sum = b.add(wind, far);
    let sum = b.add(sum, near);
    let lost = b.scale(ease[0], -1.0);
    let lost = b.scale(lost, std::f32::consts::LOG2_E);
    let again = b.exp2(lost);
    let damp = b.scale(soft, 0.6);
    let c = b.kernel("loop", "comb", Config::default(), &[("in", sum), ("freq", hz), ("feedback", again), ("damp", damp)]);
    let out = b.mul(c.out("out"), loud);
    b.output("out", out);
    b.build()
}

/// The way from every string to every other: a window that lets some
/// overtones through and wanders, and a limit that keeps the peace.
fn air() -> Arc<Patch> {
    let mut b = P::new("air");
    let sum = b.input("strings");
    let kin = b.knob(pct("kinship", 0.6, "How much every string hears of all the others. High up, chords begin to sing by themselves."));
    let colour = b.knob(parts::hz("colour", 900.0, 150.0, 5000.0, "Which overtones pass from string to string."));
    let wild = b.knob(pct("weather", 0.4, "How far that wanders. It never takes the same way twice."));
    let (slow, storm) = (b.konst(0.35), b.konst(0.5));
    let wind = b.kernel("wind", "chaos", mode(1), &[("hz", slow), ("chaos", storm)]);
    let sway = b.mul(wind.out("x"), wild);
    let sway = b.scale(sway, 1.6);
    let ratio = b.exp2(sway);
    let at = b.mul(colour, ratio);
    let (lo, hi) = (b.konst(100.0), b.konst(8000.0));
    let at = b.clamp(at, lo, hi);
    let sharp = b.konst(0.35);
    let seen = b.kernel("window", "svf", Config::default(), &[("in", sum), ("cutoff", at), ("resonance", sharp)]).out("band");
    let strength = b.mul(kin, kin);
    let strength = b.scale(strength, 5.0);
    let y = b.mul(seen, strength);
    // However loud it gets, no more than this comes back.
    let y = b.tanh(y);
    let y = b.scale(y, 0.2);
    b.output("back", y);
    b.build()
}

fn room() -> Arc<Patch> {
    let mut b = P::new("room");
    let (l, r, air) = (b.input("left"), b.input("right"), b.input("air"));
    let amount = b.knob(pct("room", 0.35, "How much hall there is around the strings."));
    let faint = b.scale(air, 0.5);
    let (l, r) = (b.add(l, faint), b.sub(r, faint));
    let (gain, low) = (b.konst(0.24), b.konst(110.0));
    // Strings keep whatever pushes them to one side, which nobody hears.
    let [l, r] = [("level left", l), ("level right", r)].map(|(name, x)| {
        let x = b.mul(x, gain);
        b.kernel(name, "dcblock", Config::default(), &[("in", x)]).first()
    });
    let (size, decay, motion) = (b.konst(0.65), b.konst(4.5), b.konst(0.6));
    let mix = b.scale(amount, 0.8);
    let h = b.kernel(
        "hall",
        "hall",
        Config::default(),
        &[("left", l), ("right", r), ("size", size), ("decay", decay), ("motion", motion), ("low cut", low), ("mix", mix)],
    );
    // A whole choir of strings can pile up.
    for side in ["left", "right"] {
        let x = b.prim(Prim::Tanh, &[h.out(side)]);
        b.output(side, x);
    }
    b.build()
}

fn presets() -> Vec<Preset> {
    vec![
        Preset::new("first frost", &["pluck", "bright", "keys"], &[("breath", 0.1), ("pluck", 0.9), ("partner", 4.0), ("softness", 0.2), ("metal", 0.3), ("kinship", 0.45), ("colour", 2600.0), ("ring", 9.0)]),
        Preset::new("slow tide", &["pad", "warm", "slow"], &[("attack", 2.8), ("pluck", 0.0), ("breath", 0.9), ("sustain", 0.9), ("partner", 1.0), ("softness", 0.75), ("kinship", 0.6), ("colour", 420.0), ("weather", 0.6), ("release", 3.0), ("room", 0.55), ("level", -2.0)]),
        Preset::new("wires in the wind", &["drone", "eerie", "texture"], &[("attack", 1.5), ("pluck", 0.1), ("breath", 0.6), ("partner", 5.0), ("softness", 0.1), ("metal", 0.05), ("kinship", 0.9), ("colour", 1700.0), ("weather", 1.0), ("ring", 16.0), ("release", 4.0), ("width", 1.0), ("level", -3.0)]),
        Preset::new("felt letters", &["keys", "soft", "intimate"], &[("breath", 0.05), ("pluck", 0.75), ("partner", 0.0), ("partner level", 0.45), ("softness", 0.85), ("metal", 0.0), ("ring", 3.5), ("kinship", 0.35), ("colour", 600.0), ("release", 0.35), ("room", 0.2), ("level", 1.0)]),
        Preset::new("temple of coins", &["bell", "metal", "exotic"], &[("breath", 0.0), ("pluck", 1.0), ("partner", 3.0), ("softness", 0.3), ("metal", 0.85), ("ring", 12.0), ("kinship", 0.7), ("colour", 1300.0), ("weather", 0.7), ("room", 0.45)]),
        Preset::new("they answer", &["pad", "evolving", "cinematic"], &[("attack", 0.2), ("decay", 0.6), ("sustain", 0.25), ("pluck", 0.4), ("breath", 0.7), ("partner", 6.0), ("partner level", 1.0), ("softness", 0.35), ("kinship", 1.0), ("colour", 1000.0), ("weather", 0.8), ("ring", 14.0), ("release", 2.5), ("level", -6.0)]),
    ]
}
