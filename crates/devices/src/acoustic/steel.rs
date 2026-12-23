//! steel: strings nobody presses down. A polished bar slides over them, a foot
//! on the volume pedal hides the picking, and the notes sigh into each other.
//!
//! A chord whose notes touch the next one's, marked as slides, moves string by
//! string: each to its nearest neighbour, together but not in parallel. That is
//! what the pedals and knee levers of a pedal steel are for.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, Unit, View, VoiceMode};

use super::parts::{self, B, Craft, choice, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "steel", build, presets };

/// Every string keeps its voice from chord to chord.
const STRINGS: VoiceMode = VoiceMode { voices: 8, unison: 1, detune: 0.0, glide: 0.0, legato: true };

fn build() -> Arc<Patch> {
    let mut b = B::new("steel");
    b.meta("guitar", "Pedal steel, lap steel and a guitar with a metal cone: mark notes as slides and the bar carries them, each string its own way.", 0.105);
    b.voice_mode(STRINGS);

    let string = b.instance("string", &string(), &[]);
    let all = b.collect(&string);
    let horn = b.instance("instrument", &instrument(), &all);
    let amp = b.instance("amplifier", &amplifier(), &horn);
    let room = b.instance("space", &parts::space(0.12, 0.6, 0.4), &amp);
    let out = b.instance("output", &parts::output(-3.0), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Picking", View::Scope, &["picks", "position", "shine", "decay", "dynamics"], Some("string/string"));
    b.section("Bar", View::Knobs, &["slide time", "settle", "bar noise", "vibrato", "vibrato rate", "vibrato delay"], None);
    b.section("Foot", View::Envelope, &["swell", "sustain", "release"], Some("string/foot/pedal"));
    b.section("Instrument", View::Selector, &["instrument", "tone", "drive"], Some("instrument/pickups"));
    b.section("Space", View::Space, &["springs", "spring time", "room", "room size", "level"], Some("space/room"));
    b.build()
}

/// One string, the bar on it, and the foot that lets it out.
fn string() -> Arc<Patch> {
    let mut b = B::new("string");
    let dice = b.voice_random();
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let bar = b.instance("bar", &bar(), &[vel]);
    let [note, pluck, speed] = bar[..] else { unreachable!("three outputs") };
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);

    let picks = b.knob(pct("picks", 0.66, "Bare thumb to metal finger picks."));
    let place = b.knob(ParamSpec::new("position", 0.13, 0.04, 0.4).unit(Unit::Percent).doc("Where the string is picked: glassy near the bridge, sweet further up."));
    let shine = b.knob(pct("shine", 0.72, "How long the top end of a note lives: flat-wound and mellow to new steel."));
    let decay = b.knob(secs("decay", 11.0, 1.0, 20.0, "How long a string rings under the bar."));
    let dig = b.offset(vel, -0.7);
    let dig = b.scale(dig, 0.2);
    let hard = b.add(picks, dig);
    let hard = b.limit(hard, 0.0, 0.92);
    let wander = b.line(dice, 1.0, 1.1);
    let place = b.mul(place, wander);
    let damping = b.line(shine, 0.6, 0.0);
    let from_low = b.offset(note, -52.0);
    let shorter = b.ratio(from_low, 1.0, 0.982);
    let ring = b.mul(decay, shorter);
    let gate = b.voice_gate();
    let release = b.knob(secs("release", 0.3, 0.03, 3.0, "How the note ends: hand down on the strings, or left to fade."));
    let string = b.part(
        "string",
        "string",
        0,
        &[("hz", hz), ("trig", pluck), ("velocity", vel), ("gate", gate), ("position", place), ("hardness", hard), ("decay", ring), ("damping", damping), ("release", release)],
        &[("noise", 0.12), ("stiffness", 0.08), ("body", 0.0)],
    );
    let noise = b.instance1("bar noise", &bar_noise(), &[speed, vel]);
    let y = b.add(string.first(), noise);
    let y = b.instance1("foot", &foot(), &[y, pluck]);
    let y = b.instance1("key balance", &parts::key_balance(0.0, 1.0), &[y]);
    let width = b.konst(0.2);
    let seat = b.instance("seat", &parts::seat(true), &[y, y, width]);
    b.stereo_out(seat[0], seat[1]);
    b.build()
}

/// The left hand holds a steel bar. It never presses a string onto a fret, so
/// every note in between is there too.
fn bar() -> Arc<Patch> {
    let mut b = B::new("bar");
    let vel = b.input("velocity");
    let (note, slide, trig, dice) = (b.voice_note(), b.voice_slide(), b.voice_trigger(), b.voice_random());
    let time = b.knob(secs("slide time", 0.2, 0.03, 0.9, "How long the bar or the pedal takes to the next note, when it is marked as a slide."));
    // Pedals and bar never quite move as one.
    let uneven = b.line(dice, 1.0, 1.12);
    let time = b.mul(time, uneven);
    let how = b.konst(2.0);
    let hand = b.part("hand", "fingers", 0, &[("note", note), ("slide", slide), ("trig", trig), ("velocity", vel), ("how", how), ("time", time)], &[]);
    // A new position is found by ear, from just below.
    let settle = b.knob(ParamSpec::new("settle", 0.18, 0.0, 1.0).unit(Unit::Semitones).doc("How far below a picked note the bar lands before the ear corrects it."));
    let find = b.part("finding it", "ahd", 0, &[("trig", hand.out("pluck"))], &[("attack", 0.0), ("decay", 0.16), ("curve", 0.3)]);
    let below = b.mul(find.first(), settle);
    let shake = b.instance1("vibrato", &parts::vibrato(0.3, 5.7, 0.4), &[]);
    let y = b.add(hand.out("note"), shake);
    let y = b.sub(y, below);
    b.output("note", y);
    b.output("pluck", hand.out("pluck"));
    b.output("speed", hand.out("speed"));
    b.build()
}

/// Steel on wound steel.
fn bar_noise() -> Arc<Patch> {
    let mut b = B::new("bar noise");
    let (speed, vel) = (b.input("speed"), b.input("velocity"));
    let amount = b.knob(pct("bar noise", 0.2, "The whisper of the bar on the windings while it moves."));
    let noise = b.part("windings", "noise", 0, &[], &[]);
    let hz = b.ratio(speed, 700.0, 2800.0);
    let band = b.part("rubbed", "svf", 0, &[("in", noise.out("white")), ("cutoff", hz)], &[("resonance", 0.55)]);
    let loud = b.mul(speed, amount);
    let loud = b.mul(loud, vel);
    let y = b.mul(band.out("band"), loud);
    let y = b.scale(y, 0.09);
    b.output("out", y);
    b.build()
}

/// The volume pedal. It is nearly closed when the string is picked and opens
/// afterwards; then it goes on opening while the string dies away.
fn foot() -> Arc<Patch> {
    let mut b = B::new("foot");
    let (x, pluck) = (b.input("in"), b.input("pluck"));
    let gate = b.voice_gate();
    let swell = b.knob(secs("swell", 0.05, 0.002, 1.5, "How slowly the pedal opens after the pick: right away, or so late that nobody hears a pick at all."));
    let sustain = b.knob(pct("sustain", 0.5, "How far the pedal follows a dying note to hold it up."));
    let open = b.part("pedal", "adsr", 0, &[("gate", gate), ("trig", pluck), ("attack", swell)], &[("decay", 0.1), ("sustain", 1.0), ("release", 2.5), ("curve", 0.2)]);
    // Starting anew on every note would be a step: a foot is slower than that.
    let push = b.kernel(
        "follow",
        "env.points",
        innards_dsp::Config { points: vec![[0.0, 0.0], [0.3, 0.0], [3.0, 0.55], [7.0, 1.0]], mode: 4, ..Default::default() },
        &[("gate", gate), ("trig", pluck)],
    );
    let push = b.part("ankle", "slew", 0, &[("in", push.first())], &[("up", 0.05), ("down", 0.05)]);
    let more = b.mul(push.first(), sustain);
    let gain = b.ratio(more, 1.0, 16.0);
    let y = b.mul(x, open.first());
    let y = b.mul(y, gain);
    b.output("out", y);
    b.build()
}

/// What the strings are stretched over: two kinds of pickup on solid wood, or
/// a spun cone under the bridge.
fn instrument() -> Arc<Patch> {
    let mut b = B::new("instrument");
    let (l, r) = (b.input("left"), b.input("right"));
    let which = b.knob(choice("instrument", 0, &["pedal steel", "lap steel", "cone"], "Two fine pickups, one fat one, or no electricity at all: a metal cone under the bridge."));
    let half = b.konst(1.5);
    let cone = b.gt(which, half);
    let gain = b.pick(which, &[0.5, 0.9, 0.0]);
    let (el, er) = (b.mul(l, gain), b.mul(r, gain));
    let (scoop, nose) = (b.pick(which, &[-5.0, -1.0, 0.0]), b.pick(which, &[4.5, 6.0, 0.0]));
    let coil = b.pick(which, &[3300.0, 1900.0, 3000.0]);
    let end = b.pick(which, &[6500.0, 4300.0, 9000.0]);
    let pickups = b.part(
        "pickups",
        "eq8",
        0,
        &[("left", el), ("right", er), ("gain 1", scoop), ("freq 4", coil), ("gain 4", nose), ("high cut", end)],
        &[("low cut", 95.0), ("freq 1", 420.0), ("q 1", 0.7), ("q 4", 0.9)],
    );
    let both = b.add(l, r);
    let push = b.scale(cone, 0.5);
    let force = b.mul(both, push);
    let plate = b.part("cone", "soundbox", 0, &[("in", force)], &[("model", 3.0), ("width", 0.5), ("ring", 1.1)]);
    let (cl, cr) = (b.scale(plate.out("left"), 1.3), b.scale(plate.out("right"), 1.3));
    let (l, r) = (b.add(pickups.out("left"), cl), b.add(pickups.out("right"), cr));
    b.stereo_out(l, r);
    b.build()
}

/// A clean amplifier with a tank of springs in the bottom of the cabinet.
fn amplifier() -> Arc<Patch> {
    let mut b = B::new("amplifier");
    let (l, r) = (b.input("left"), b.input("right"));
    let tone = b.knob(parts::db("tone", 0.0, -15.0, 9.0, "Dark to sparkling."));
    let drive = b.knob(pct("drive", 0.12, "From clean to a small amplifier that has had enough."));
    let springs = b.knob(pct("springs", 0.3, "The spring reverb in the cabinet."));
    let time = b.knob(secs("spring time", 2.4, 0.6, 6.0, "How long the springs go on."));
    let push = b.ratio(drive, 0.8, 14.0);
    let back = b.ratio(drive, 1.25, 0.18);
    let mut warm = Vec::new();
    for (name, x) in [("left", l), ("right", r)] {
        let hot = b.mul(x, push);
        // Valves clip one side before the other.
        let lean = b.offset(hot, 0.12);
        let bent = b.tanh(lean);
        let y = b.mul(bent, back);
        let clean = b.part(&format!("no offset {name}"), "dcblock", 0, &[("in", y)], &[]);
        warm.push(b.part(&format!("tone {name}"), "eqband", 2, &[("in", clean.first()), ("gain", tone)], &[("freq", 2600.0)]).first());
    }
    let wet = b.scale(springs, 0.55);
    let tank = b.part("springs", "spring", 0, &[("left", warm[0]), ("right", warm[1]), ("decay", time), ("mix", wet)], &[("drip", 0.35), ("tone", 3400.0), ("low cut", 220.0), ("width", 0.8)]);
    b.stereo_out(tank.out("left"), tank.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("last light on the wires", &["pedal steel", "swells", "slow", "lead"], &[("swell", 0.28), ("sustain", 0.8), ("slide time", 0.26), ("vibrato", 0.34), ("springs", 0.42), ("spring time", 3.2), ("room", 0.25), ("room size", 0.8), ("level", -1.0), ("decay", 20.0)]),
        p("honest picking", &["pedal steel", "bright", "country"], &[("swell", 0.004), ("sustain", 0.3), ("slide time", 0.13), ("picks", 0.8), ("position", 0.09), ("shine", 0.85), ("release", 0.12), ("vibrato", 0.18), ("springs", 0.2)]),
        p("breath without a start", &["pedal steel", "pad", "ambient"], &[("swell", 0.9), ("sustain", 1.0), ("slide time", 0.6), ("release", 1.6), ("picks", 0.4), ("shine", 0.6), ("vibrato", 0.22), ("springs", 0.6), ("spring time", 5.0), ("room", 0.55), ("room size", 1.0), ("level", 1.0), ("decay", 20.0)]),
        p("one string, one amplifier", &["lap steel", "gritty", "blues"], &[("instrument", 1.0), ("drive", 0.62), ("swell", 0.004), ("sustain", 0.55), ("slide time", 0.16), ("settle", 0.5), ("vibrato", 0.5), ("vibrato rate", 6.1), ("springs", 0.22), ("level", -2.0)]),
        p("sunday radio", &["lap steel", "mellow", "old"], &[("instrument", 1.0), ("picks", 0.4), ("shine", 0.45), ("tone", -5.0), ("swell", 0.03), ("slide time", 0.3), ("vibrato", 0.55), ("vibrato rate", 6.4), ("vibrato delay", 0.15), ("springs", 0.35), ("room size", 0.4), ("level", -3.0), ("decay", 15.0)]),
        p("hubcap", &["dobro", "acoustic", "folk"], &[("instrument", 2.0), ("drive", 0.0), ("picks", 0.78), ("position", 0.1), ("shine", 0.6), ("decay", 5.0), ("swell", 0.002), ("sustain", 0.0), ("release", 0.09), ("slide time", 0.14), ("settle", 0.35), ("bar noise", 0.45), ("vibrato", 0.3), ("springs", 0.0), ("room", 0.2), ("level", -1.0)]),
        p("bottleneck at dusk", &["dobro", "slide", "slow"], &[("instrument", 2.0), ("drive", 0.0), ("picks", 0.45), ("position", 0.17), ("shine", 0.4), ("decay", 6.5), ("swell", 0.002), ("sustain", 0.2), ("release", 0.2), ("slide time", 0.3), ("settle", 0.7), ("bar noise", 0.6), ("vibrato", 0.6), ("vibrato rate", 5.0), ("vibrato delay", 0.25), ("springs", 0.0), ("room", 0.35), ("room size", 0.7), ("level", -3.5)]),
        p("rust and static", &["lap steel", "dark", "cinematic"], &[("instrument", 1.0), ("drive", 1.0), ("tone", -7.0), ("swell", 0.5), ("sustain", 1.0), ("slide time", 0.8), ("vibrato", 0.15), ("vibrato rate", 3.6), ("springs", 0.7), ("spring time", 5.5), ("room", 0.5), ("room size", 1.0), ("level", -3.0)]),
    ]
}
