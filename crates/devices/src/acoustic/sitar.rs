//! sitar: a string over a wide, flat bridge that shortens and frees it on
//! every swing, and a rack of thin strings below that answer.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, Sig, Unit, View, VoiceMode};

use super::parts::{self, B, Craft, choice, db, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "sitar", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("sitar");
    b.meta("strings", "Buzzing bridge, sliding frets and sympathetic strings tuned to your key: sitar, tanpura, and stranger drones.", 0.12);
    b.voice_mode(VoiceMode::poly(8));

    let string = b.instance1("string", &string(), &[]);
    let all = b.voice_sum(string);
    let all = b.label(all, "all notes");
    let below = b.instance("sympathetic strings", &taraf(), &[all]);
    let gourd = b.instance("gourd", &gourd(), &below);
    let room = b.instance("space", &parts::space(0.22, 0.5, 0.45), &gourd);
    let out = b.instance("output", &parts::output(-9.0), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Plectrum", View::Scope, &["pluck", "position", "dynamics"], Some("string/string"));
    b.section("Bridge", View::Knobs, &["buzz", "curve", "decay", "release"], None);
    b.section("Left hand", View::Knobs, &["slide", "slide time", "vibrato", "vibrato rate", "vibrato delay"], None);
    b.section("Sympathetic strings", View::Spectrum, &["sympathy", "key", "mode", "sympathy decay"], Some("sympathetic strings/string 1"));
    b.section("Gourd", View::Space, &["gourd", "tone", "room", "room size", "level"], Some("space/room"));
    b.build()
}

/// The played string, pulled across the fret from below.
fn string() -> Arc<Patch> {
    let mut b = B::new("string");
    let (note, trig, gate, dice) = (b.voice_note(), b.voice_trigger(), b.voice_gate(), b.voice_random());
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let pluck = b.knob(pct("pluck", 0.74, "Bare finger to the wire plectrum worn on it."));
    let place = b.knob(ParamSpec::new("position", 0.13, 0.04, 0.5).unit(Unit::Percent).doc("Plucked near the bridge it bites, further up it sings."));
    let decay = b.knob(secs("decay", 5.5, 0.5, 15.0, "How long the string rings."));
    let release = b.knob(secs("release", 0.6, 0.03, 5.0, "How long it rings on after the key is released."));
    let slide = b.knob(ParamSpec::new("slide", 0.0, 0.0, 5.0).unit(Unit::Semitones).doc("Starts notes this far below and pulls the string up to pitch."));
    let slide_time = b.knob(secs("slide time", 0.14, 0.03, 1.2, "How long the pull takes."));

    let pull = b.part("pull", "ahd", 0, &[("trig", trig), ("decay", slide_time)], &[("attack", 0.0), ("hold", 0.02), ("curve", 0.25)]);
    let below = b.mul(pull.first(), slide);
    let bend = b.instance1("vibrato", &parts::vibrato(0.1, 5.0, 0.4), &[]);
    let cents = b.scale(dice, 0.03);
    let note = b.sum(&[note, bend, cents]);
    let note = b.sub(note, below);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);
    let from_middle = b.offset(note, -55.0);
    let shorter = b.ratio(from_middle, 1.0, 0.975);
    let decay = b.mul(decay, shorter);
    let dig = b.offset(vel, -0.7);
    let dig = b.scale(dig, 0.2);
    let hard = b.add(pluck, dig);
    let hard = b.limit(hard, 0.0, 0.9);
    let string = b.part(
        "string",
        "string",
        0,
        &[
            ("hz", hz),
            ("trig", trig),
            ("velocity", vel),
            ("gate", gate),
            ("position", place),
            ("hardness", hard),
            ("decay", decay),
            ("release", release),
        ],
        &[("noise", 0.2), ("damping", 0.2), ("stiffness", 0.03), ("body", 0.0)],
    );
    let y = b.instance1("bridge", &jawari(), &[string.first(), hz]);
    let y = b.instance1("key balance", &parts::key_balance(0.0, 1.0), &[y]);
    b.output("out", y);
    b.build()
}

/// The bridge is a gently curved plate. As the string swings down it wraps
/// around the curve and gets shorter, swinging up it gets longer: its own
/// movement shifts it in time, which folds energy up into a shimmering row of
/// overtones that climbs down as the note fades.
fn jawari() -> Arc<Patch> {
    let mut b = B::new("bridge");
    let (x, hz) = (b.input("string"), b.input("hz"));
    let buzz = b.knob(pct("buzz", 0.6, "How much the bridge talks back."));
    let curve = b.knob(pct("curve", 0.5, "The filing of the bridge: a short bright rattle or a long, slowly sinking whine."));
    // The effect depends on shape more than on loudness: compress first.
    let push = b.ratio(curve, 2.0, 10.0);
    let swing = b.mul(x, push);
    let swing = b.tanh(swing);
    let down = b.offset(swing, 1.0);
    let reach = b.konst(0.021);
    let reach = b.div(reach, hz);
    let time = b.mul(down, reach);
    let time = b.offset(time, 0.0002);
    let wrapped = b.part("wrapped string", "delay", 0, &[("in", x), ("time", time)], &[]);
    // What touches the plate is lost to the string and heard as rattle.
    let corner = b.scale(hz, 4.0);
    let corner = b.limit(corner, 700.0, 3500.0);
    let rattle = b.part("rattle", "svf", 0, &[("in", wrapped.first()), ("cutoff", corner)], &[("resonance", 0.35), ("drive", 0.0)]);
    let bright = b.scale(rattle.out("high"), 1.1);
    let buzzing = b.add(wrapped.first(), bright);
    let y = b.mix(x, buzzing, buzz);
    b.output("out", y);
    b.build()
}

/// Eleven thin strings under the frets, tuned to the scale of the piece. They
/// are never plucked; whatever they have in common with the melody sets them
/// ringing, and they have a little buzz of their own.
fn taraf() -> Arc<Patch> {
    let mut b = B::new("sympathetic strings");
    let x = b.input("in");
    let amount = b.knob(pct("sympathy", 0.45, "How loudly the thin strings below answer."));
    let key = b.knob(choice(
        "key",
        0,
        &["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"],
        "Tune the sympathetic strings to the key of the song.",
    ));
    let mode = b.knob(choice("mode", 0, &["major", "minor", "fifths"], "The scale the sympathetic strings are tuned to."));
    let decay = b.knob(pct("sympathy decay", 0.6, "How long they go on by themselves."));
    // Loss per turn, not per second: high strings die sooner by themselves.
    let feedback = b.scale(decay, 0.03);
    let feedback = b.offset(feedback, 0.965);
    const DEGREES: [[f32; 3]; 9] =
        [[0.0, 0.0, 0.0], [2.0, 2.0, 0.0], [4.0, 3.0, 7.0], [5.0, 5.0, 7.0], [7.0, 7.0, 12.0], [9.0, 8.0, 12.0], [11.0, 10.0, 19.0], [12.0, 12.0, 19.0], [16.0, 15.0, 24.0]];
    let mut sides: [Vec<Sig>; 2] = [Vec::new(), Vec::new()];
    for (k, steps) in DEGREES.iter().enumerate() {
        let degree = b.pick(mode, steps);
        let note = b.add(degree, key);
        // Never quite in tune with each other.
        let note = b.offset(note, 60.0 + [0.02, -0.03, 0.01, 0.04, -0.02, 0.03, -0.04, 0.0, 0.02][k]);
        let hz = b.instance1(&format!("pitch {}", k + 1), &parts::pitch(), &[note]);
        let s = b.part(&format!("string {}", k + 1), "comb", 0, &[("in", x), ("freq", hz), ("feedback", feedback)], &[("damp", 0.25)]);
        sides[k % 2].push(s.out("tap"));
    }
    let gain = b.square(amount);
    let gain = b.scale(gain, 0.22);
    let mut out = Vec::new();
    for (name, strings) in ["left", "right"].iter().zip(&sides) {
        let sum = b.sum(strings);
        let clear = b.part(&format!("bridge {name}"), "eqband", 3, &[("in", sum)], &[("freq", 420.0)]);
        out.push(b.mul(clear.first(), gain));
    }
    let (cl, cr) = (b.scale(out[1], 0.3), b.scale(out[0], 0.3));
    let (l, r) = (b.sum(&[x, out[0], cl]), b.sum(&[x, out[1], cr]));
    b.stereo_out(l, r);
    b.build()
}

/// A dried pumpkin with a wooden lid.
fn gourd() -> Arc<Patch> {
    let mut b = B::new("gourd");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct("gourd", 0.5, "How much the hollow gourd colours the strings."));
    let tone = b.knob(db("tone", 0.0, -12.0, 9.0, "Dark to piercing."));
    let round = b.scale(amount, 7.0);
    let nose = b.scale(amount, 6.0);
    let dip = b.scale(amount, -6.0);
    let grain = b.instance("grain", &parts::grain(700.0), &[l, r]);
    let eq = b.part(
        "wood",
        "eq8",
        0,
        &[("left", grain[0]), ("right", grain[1]), ("gain 1", round), ("gain 2", dip), ("gain 3", nose), ("high gain", tone)],
        &[("low cut", 75.0), ("freq 1", 235.0), ("q 1", 2.0), ("freq 2", 560.0), ("q 2", 1.0), ("freq 3", 1250.0), ("q 3", 1.6), ("high freq", 3500.0), ("high cut", 8500.0)],
    );
    b.stereo_out(eq.out("left"), eq.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    let lead = VoiceMode::mono(0.09, false);
    vec![
        p("evening melody", &["sitar", "lead"], &[("slide", 1.0), ("vibrato", 0.25), ("sympathy", 0.55), ("level", 4.0)]).voice(lead),
        p("four string drone", &["tanpura", "drone"], &[("pluck", 0.2), ("position", 0.45), ("buzz", 0.95), ("curve", 0.85), ("decay", 13.0), ("release", 4.0), ("mode", 2.0), ("sympathy", 0.5), ("room", 0.35), ("level", -4.0)]),
        p("bright rattle", &["bright", "percussive"], &[("buzz", 1.0), ("curve", 0.12), ("pluck", 0.9), ("tone", 3.0), ("decay", 3.0), ("release", 0.2), ("sympathy", 0.25), ("level", -4.5)]),
        p("electric sixties", &["pop", "electric"], &[("gourd", 0.0), ("buzz", 0.75), ("curve", 0.4), ("release", 0.12), ("decay", 3.5), ("sympathy", 0.15), ("room", 0.1), ("tone", 2.0)]),
        p("hall of wires", &["ambient", "cinematic"], &[("sympathy", 0.95), ("sympathy decay", 1.0), ("buzz", 0.35), ("release", 3.0), ("room", 0.7), ("room size", 1.0), ("level", -6.5)]),
        p("minor ghosts", &["dark", "slide"], &[("mode", 1.0), ("slide", 3.0), ("slide time", 0.5), ("pluck", 0.4), ("tone", -5.0), ("sympathy", 0.7), ("room", 0.45), ("room size", 0.8), ("level", -1.0)]),
        p("clean bridge", &["soft", "round"], &[("buzz", 0.12), ("pluck", 0.45), ("position", 0.25), ("sympathy", 0.4), ("gourd", 0.8), ("level", 1.5)]),
    ]
}
