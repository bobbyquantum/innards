//! upright: a bass, with or without frets and wood. Fingers, thumb, pick.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, Unit, View, VoiceMode};

use super::parts::{self, B, Craft, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "upright", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("upright");
    b.meta("bass", "Double bass, fretless and electric bass: woody pluck, singing slides, slap and pick.", 0.07);
    b.voice_mode(VoiceMode::mono(0.0, false));

    let string = b.instance1("string", &string(), &[]);
    let all = b.voice_sum(string);
    let all = b.label(all, "all notes");
    let body = b.instance1("body", &body(), &[all]);
    let even = b.instance1("evenness", &evenness(), &[body]);
    let room = b.instance("space", &parts::space(0.12, 0.35, 0.6), &[even, even]);
    let out = b.instance("output", &parts::output(2.5), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Fingers", View::Scope, &["pluck", "position", "slap", "finger noise", "dynamics"], Some("string/string"));
    b.section("Strings", View::Knobs, &["decay", "age", "release", "mwah", "scoop"], None);
    b.section("Hand", View::Knobs, &["vibrato", "vibrato rate", "vibrato delay"], None);
    b.section("Body", View::Eq, &["wood", "bottom", "definition"], Some("body/wood"));
    b.section("Mix", View::Space, &["evenness", "room", "room size", "level"], Some("space/room"));
    b.build()
}

/// A long, heavy string under one finger.
fn string() -> Arc<Patch> {
    let mut b = B::new("string");
    let (note, trig, gate, dice) = (b.voice_note(), b.voice_trigger(), b.voice_gate(), b.voice_random());
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let pluck = b.knob(pct("pluck", 0.42, "Flesh of the thumb, fingertip, or a stiff pick."));
    let place = b.knob(ParamSpec::new("position", 0.2, 0.05, 0.5).unit(Unit::Percent).doc("Nasal near the bridge, big and round towards the neck."));
    let decay = b.knob(secs("decay", 3.6, 0.3, 14.0, "How long a note sustains: short on an upright, long on an electric."));
    let age = b.knob(pct("age", 0.45, "New round-wound steel to old flat-wounds and gut."));
    let release = b.knob(secs("release", 0.11, 0.02, 1.0, "How the note ends when the finger is lifted."));
    let noise = b.knob(pct("finger noise", 0.25, "Skin on the string before it speaks."));
    let scoop = b.knob(ParamSpec::new("scoop", 0.15, 0.0, 3.0).unit(Unit::Semitones).doc("How far below a note starts before the finger settles, as on a fretless neck."));

    let settle = b.part("settle", "ahd", 0, &[("trig", trig)], &[("attack", 0.0), ("decay", 0.14), ("curve", 0.6)]);
    let below = b.mul(settle.first(), scoop);
    let bend = b.instance1("vibrato", &parts::vibrato(0.08, 4.8, 0.3), &[]);
    let cents = b.scale(dice, 0.025);
    let note = b.sum(&[note, bend, cents]);
    let note = b.sub(note, below);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);

    let wander = b.line(dice, 1.0, 1.1);
    let point = b.mul(place, wander);
    let dig = b.offset(vel, -0.7);
    let dig = b.scale(dig, 0.3);
    let hard = b.add(pluck, dig);
    let hard = b.limit(hard, 0.0, 0.95);
    let from_low = b.offset(note, -36.0);
    let shorter = b.ratio(from_low, 1.0, 0.978);
    let decay = b.mul(decay, shorter);
    let string = b.part(
        "string",
        "string",
        1,
        &[
            ("hz", hz),
            ("trig", trig),
            ("velocity", vel),
            ("gate", gate),
            ("position", point),
            ("hardness", hard),
            ("noise", noise),
            ("decay", decay),
            ("damping", age),
            ("release", release),
        ],
        &[("stiffness", 0.04), ("body", 0.0)],
    );
    let sung = b.instance1("fingerboard", &fingerboard(), &[string.first(), hz]);
    let slap = b.instance1("slap", &slap(), &[vel]);
    let y = b.add(sung, slap);
    b.output("out", y);
    b.build()
}

/// Without frets the string lies along the wood and buzzes against it. The
/// buzz blooms after the pluck: the "mwah".
fn fingerboard() -> Arc<Patch> {
    let mut b = B::new("fingerboard");
    let (x, hz) = (b.input("string"), b.input("hz"));
    let trig = b.voice_trigger();
    let mwah = b.knob(pct("mwah", 0.2, "The singing growl of a string lying on a fretless fingerboard."));
    let bloom = b.part("bloom", "ahd", 0, &[("trig", trig)], &[("attack", 0.16), ("hold", 0.12), ("decay", 1.6), ("curve", 0.5)]);
    // Contact clips one side of the swing.
    let pressed = b.scale(x, 5.0);
    let pressed = b.offset(pressed, 0.35);
    let buzz = b.tanh(pressed);
    let from = b.scale(hz, 3.0);
    let reach = b.scale(hz, 6.0);
    let open = b.mul(bloom.first(), reach);
    let vowel = b.add(from, open);
    let vowel = b.limit(vowel, 120.0, 2200.0);
    let voice = b.part("vowel", "svf", 0, &[("in", buzz), ("cutoff", vowel)], &[("resonance", 0.55)]);
    let amount = b.mul(mwah, bloom.first());
    let amount = b.scale(amount, 0.32);
    let sung = b.mul(voice.out("band"), amount);
    let y = b.add(x, sung);
    b.output("out", y);
    b.build()
}

/// The string snapping back onto the wood, only on harder notes.
fn slap() -> Arc<Patch> {
    let mut b = B::new("slap");
    let vel = b.input("velocity");
    let trig = b.voice_trigger();
    let amount = b.knob(pct("slap", 0.12, "The string snapping onto the fingerboard, on hard notes above all."));
    let hard = b.square(vel);
    let hit = b.mul(hard, amount);
    let knock = b.scale(hit, 0.35);
    let snap = b.scale(hit, 0.3);
    let knock = b.part("wood", "click", 0, &[("trig", trig), ("level", knock)], &[("tone", 420.0), ("length", 0.03), ("noise", 0.25)]);
    let snap = b.part("snap", "click", 0, &[("trig", trig), ("level", snap)], &[("tone", 2700.0), ("length", 0.022), ("noise", 0.7)]);
    let y = b.add(knock.first(), snap.first());
    b.output("out", y);
    b.build()
}

/// Spruce and air, or just the tone controls of a bass guitar.
fn body() -> Arc<Patch> {
    let mut b = B::new("body");
    let x = b.input("in");
    let wood = b.knob(pct("wood", 0.7, "A solid plank at 0, a big hollow body with air moving in it at the top."));
    let bottom = b.knob(parts::db("bottom", 0.0, -9.0, 9.0, "The weight below 90 Hz."));
    let clear = b.knob(parts::db("definition", 0.0, -15.0, 9.0, "Attack and string noise above 900 Hz: what a bass needs to be heard on small speakers."));
    // Heavy strings smear a pluck: the longest waves reach the bridge last.
    let grain = b.part("grain", "allpass", 11, &[("in", x)], &[("freq", 260.0)]);
    let x = grain.first();
    let air = b.scale(wood, 3.5);
    let top = b.scale(wood, 4.5);
    let mud = b.scale(wood, -4.0);
    let bark = b.scale(wood, 5.0);
    let eq = b.part(
        "wood",
        "eq8",
        0,
        &[("left", x), ("right", x), ("low gain", bottom), ("gain 1", air), ("gain 2", mud), ("gain 3", top), ("gain 4", bark), ("high gain", clear)],
        &[
            ("low cut", 28.0),
            ("low freq", 85.0),
            ("freq 1", 104.0),
            ("q 1", 1.6),
            ("freq 2", 260.0),
            ("q 2", 1.0),
            ("freq 3", 620.0),
            ("q 3", 1.4),
            ("freq 4", 1500.0),
            ("q 4", 1.0),
            ("high freq", 1300.0),
        ],
    );
    b.output("out", eq.out("left"));
    b.build()
}

/// A compressor, because basses are never recorded without one.
fn evenness() -> Arc<Patch> {
    let mut b = B::new("evenness");
    let x = b.input("in");
    let amount = b.knob(pct("evenness", 0.35, "Compression: holds loud notes down and lets the tail bloom."));
    let threshold = b.line(amount, -6.0, -30.0);
    let makeup = b.line(amount, 0.0, 9.0);
    let c = b.part(
        "compressor",
        "comp",
        0,
        &[("left", x), ("right", x), ("threshold", threshold), ("makeup", makeup)],
        &[("ratio", 3.0), ("attack", 0.003), ("release", 0.16), ("rms", 0.1)],
    );
    // The last word belongs to a tube that rounds off what got past.
    let hot = b.scale(c.out("left"), 1.6);
    let round = b.tanh(hot);
    let y = b.scale(round, 1.0 / 1.6);
    b.output("out", y);
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    let fretless = VoiceMode::mono(0.07, true);
    vec![
        p("walking home", &["acoustic", "jazz"], &[("pluck", 0.4), ("wood", 0.85), ("decay", 2.6), ("finger noise", 0.35), ("room", 0.2)]),
        p("slap that wood", &["acoustic", "slap", "percussive"], &[("slap", 0.85), ("pluck", 0.62), ("wood", 0.9), ("decay", 1.8), ("dynamics", 1.2), ("definition", 2.0)]),
        p("fretless ballad", &["fretless", "singing"], &[("mwah", 0.85), ("wood", 0.15), ("decay", 9.0), ("scoop", 0.5), ("vibrato", 0.3), ("age", 0.35), ("position", 0.1), ("slap", 0.0), ("evenness", 0.55), ("room", 0.25), ("level", -2.5)]).voice(fretless),
        p("flat-wound thumb", &["electric", "round", "soul"], &[("pluck", 0.18), ("wood", 0.1), ("age", 0.85), ("position", 0.28), ("decay", 3.0), ("mwah", 0.0), ("scoop", 0.0), ("slap", 0.0), ("evenness", 0.5), ("definition", -3.0), ("room", 0.0), ("level", 2.5)]),
        p("picked and driven", &["electric", "rock", "bright"], &[("pluck", 0.88), ("wood", 0.0), ("age", 0.12), ("position", 0.12), ("decay", 8.0), ("mwah", 0.0), ("scoop", 0.0), ("definition", 3.0), ("evenness", 0.75), ("room", 0.0)]),
        p("gut strings", &["acoustic", "old", "dark"], &[("age", 0.95), ("decay", 1.2), ("pluck", 0.3), ("wood", 1.0), ("scoop", 0.35), ("definition", -5.0), ("room", 0.3), ("level", 5.0)]),
        p("round-wound pop", &["electric", "modern"], &[("pluck", 0.55), ("wood", 0.05), ("age", 0.22), ("position", 0.16), ("decay", 7.0), ("mwah", 0.1), ("scoop", 0.0), ("bottom", 2.0), ("evenness", 0.7), ("room", 0.03), ("level", 1.0)]),
        p("deep cave", &["cinematic", "ambient"], &[("decay", 13.0), ("age", 0.6), ("pluck", 0.25), ("bottom", 4.0), ("wood", 0.6), ("mwah", 0.4), ("room", 0.75), ("room size", 1.0), ("release", 0.8), ("level", -7.5)]),
    ]
}
