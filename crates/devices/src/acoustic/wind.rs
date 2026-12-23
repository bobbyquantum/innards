//! wind: breath over an edge or through a reed.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, Unit, View, VoiceMode};

use super::parts::{self, B, Craft, choice, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "wind", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("wind");
    b.meta("winds", "Flutes, clarinet, saxophone and things carved from bamboo, played with real breath.", 0.38);
    b.voice_mode(VoiceMode::mono(0.03, true));

    let player = b.instance("player", &player(), &[]);
    let all = b.collect(&player);
    let tone = b.instance("tone", &tone(), &all);
    let room = b.instance("space", &parts::space(0.32, 0.65, 0.4), &tone);
    let out = b.instance("output", &parts::output(-10.0), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Instrument", View::Selector, &["instrument", "bore", "mouth", "wood"], None);
    b.section("Breath", View::Envelope, &["attack", "tongue", "swell", "release"], Some("player/breath/lungs"));
    b.section("Air", View::Scope, &["air", "growl", "flutter", "dynamics"], Some("player/pipe"));
    b.section("Pitch", View::Knobs, &["vibrato", "vibrato rate", "vibrato delay", "scoop"], None);
    b.section("Room", View::Space, &["body", "brightness", "room", "room size", "level"], Some("space/room"));
    b.build()
}

/// Lungs, tongue, lips, and one of two instruments.
fn player() -> Arc<Patch> {
    let mut b = B::new("player");
    let (note, trig) = (b.voice_note(), b.voice_trigger());
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let which = b.knob(choice("instrument", 0, &["flute", "reed"], "Air split on an edge, or a reed beating against a mouthpiece."));
    let bore = b.knob(pct("bore", 0.25, "Reed only: a cone sounds full like a saxophone, a cylinder hollow like a clarinet."));
    let mouth = b.knob(pct("mouth", 0.4, "Flute: from focused lips to loose, breathy ones. Reed: from soft and buzzy to stiff and dark."));
    let wood = b.knob(pct("wood", 0.4, "What the tube is made of: silver, grenadilla, bamboo."));
    let air = b.knob(pct("air", 0.25, "How much of the breath you hear as breath."));
    let growl = b.knob(pct("growl", 0.0, "Humming into the instrument while playing. Leaning on the keys adds some."));
    let scoop = b.knob(ParamSpec::new("scoop", 0.25, 0.0, 3.0).unit(Unit::Semitones).doc("Slides into notes from below."));

    let breath = b.instance("breath", &breath(), &[vel]);
    let bend = b.instance1("vibrato", &parts::vibrato(0.2, 5.0, 0.4), &[]);
    let from = b.part("lips settle", "ahd", 0, &[("trig", trig)], &[("attack", 0.0), ("decay", 0.13), ("curve", 0.5)]);
    let below = b.mul(from.first(), scoop);
    let note = b.add(note, bend);
    let note = b.sub(note, below);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);

    // Breath that goes into one instrument leaves the other asleep.
    let to_reed = b.mul(breath[0], which);
    let not = b.flip(which);
    let to_flute = b.mul(breath[0], not);
    let press = b.voice_pressure();
    let lean = b.scale(press, 0.5);
    let growl = b.add(growl, lean);
    let growl = b.limit(growl, 0.0, 1.0);
    let flute = b.part("flute", "flute", 0, &[("hz", hz), ("breath", to_flute), ("jet", mouth), ("damping", wood), ("noise", air)], &[]);
    let hiss_in = b.scale(air, 0.5);
    let reed = b.part(
        "reed",
        "reed",
        0,
        &[("hz", hz), ("breath", to_reed), ("bore", bore), ("reed", mouth), ("damping", wood), ("noise", hiss_in), ("growl", growl)],
        &[],
    );
    let flute = b.scale(flute.first(), 1.25);
    let pipe = b.add(flute, reed.first());
    let pipe = b.label(pipe, "pipe");
    // More breath, more edge.
    let edge = b.line(breath[0], -12.0, 5.0);
    let bright = b.part("edge", "eqband", 2, &[("in", pipe), ("gain", edge)], &[("freq", 1900.0)]);
    // A flute has no buzz to growl with: the hum beats against its tone.
    let hum_hz = b.scale(hz, 0.498);
    let hum = b.part("hum", "osc", 0, &[("hz", hum_hz)], &[("shape", 0.0)]);
    let depth = b.mul(growl, not);
    let depth = b.scale(depth, 0.8);
    let hum = b.mul(hum.out("sine"), depth);
    let hum = b.offset(hum, 1.0);
    let voiced = b.mul(bright.first(), hum);

    let wind = b.instance1("breath noise", &breath_noise(), &[breath[0], breath[1], hz, air]);
    let y = b.add(voiced, wind);
    let y = b.instance1("key balance", &parts::key_balance(0.5, -0.5), &[y]);
    let width = b.konst(0.25);
    let seat = b.instance("seat", &parts::seat(true), &[y, y, width]);
    b.stereo_out(seat[0], seat[1]);
    b.build()
}

/// What the lungs and the tongue do. Outputs: pressure, and the puff at the
/// start.
fn breath() -> Arc<Patch> {
    let mut b = B::new("breath");
    let vel = b.input("velocity");
    let (trig, gate, dice) = (b.voice_trigger(), b.voice_gate(), b.voice_random());
    let attack = b.knob(secs("attack", 0.045, 0.005, 2.0, "How quickly the breath builds up."));
    let tongue = b.knob(pct("tongue", 0.35, "The \"t\" in front of the note."));
    let swell = b.knob(pct("swell", 0.3, "Long notes open up towards the middle."));
    let release = b.knob(secs("release", 0.12, 0.02, 2.0, "How the breath runs out."));
    let flutter = b.knob(pct("flutter", 0.0, "Rolling the tongue: a fast purr."));

    let quick = b.ratio(vel, 1.5, 0.7);
    let rise = b.mul(attack, quick);
    let lungs = b.part("lungs", "adsr", 0, &[("gate", gate), ("trig", trig), ("attack", rise), ("release", release)], &[("decay", 0.3), ("sustain", 1.0), ("curve", 0.3)]);
    let puff = b.part("tongue", "ahd", 0, &[("trig", trig)], &[("attack", 0.003), ("hold", 0.008), ("decay", 0.05)]);
    let puff = b.mul(puff.first(), tongue);
    let arc = b.part("arc", "ahd", 0, &[("trig", trig)], &[("attack", 0.9), ("hold", 0.6), ("decay", 4.0), ("curve", 0.1)]);
    let open = b.mul(arc.first(), swell);
    let open = b.scale(open, 0.35);
    let wheel = b.mod_wheel();
    let more = b.scale(wheel, 0.25);
    let kick = b.scale(puff, 0.3);
    let less = b.scale(swell, -0.15);
    let shape = b.sum(&[open, more, kick, less]);
    let shape = b.offset(shape, 1.0);
    let force = b.line(vel, 0.2, 0.88);
    // Lungs are not a compressor.
    let uneven = b.line(dice, 1.0, 1.05);
    let purr = b.part("purr", "lfo", 0, &[("trig", trig)], &[("hz", 24.0), ("shape", 1.0)]);
    let drop = b.line(purr.first(), -0.5, 0.0);
    let drop = b.mul(drop, flutter);
    let drop = b.scale(drop, 0.8);
    let purr = b.offset(drop, 1.0);
    let y = b.mul(lungs.first(), force);
    let y = b.mul(y, shape);
    let y = b.mul(y, uneven);
    let y = b.mul(y, purr);
    let y = b.limit(y, 0.0, 1.0);
    b.output("pressure", y);
    b.output("puff", puff);
    b.build()
}

/// Air that misses the hole.
fn breath_noise() -> Arc<Patch> {
    let mut b = B::new("breath noise");
    let (breath, puff, hz, air) = (b.input("breath"), b.input("puff"), b.input("hz"), b.input("air"));
    let noise = b.part("air", "noise", 0, &[], &[]);
    let mouth = b.scale(hz, 2.0);
    let mouth = b.offset(mouth, 900.0);
    let shaped = b.part("lips", "svf", 0, &[("in", noise.out("white")), ("cutoff", mouth)], &[("resonance", 0.3)]);
    let steady = b.scale(breath, 0.35);
    let level = b.add(steady, puff);
    let level = b.mul(level, breath);
    let amount = b.scale(air, 0.16);
    let level = b.mul(level, amount);
    let y = b.mul(shaped.out("band"), level);
    b.output("out", y);
    b.build()
}

fn tone() -> Arc<Patch> {
    let mut b = B::new("tone");
    let (l, r) = (b.input("left"), b.input("right"));
    let body = b.knob(pct("body", 0.4, "Warmth of the low register."));
    let bright = b.knob(parts::db("brightness", 0.0, -12.0, 9.0, "Dark to sparkling."));
    let warm = b.line(body, -3.0, 5.0);
    let eq = b.part(
        "microphone",
        "eq8",
        0,
        &[("left", l), ("right", r), ("gain 1", warm), ("high gain", bright)],
        &[("low cut", 60.0), ("freq 1", 320.0), ("q 1", 0.7), ("freq 3", 1150.0), ("gain 3", 2.0), ("q 3", 1.2), ("high freq", 3000.0)],
    );
    b.stereo_out(eq.out("left"), eq.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("silver morning", &["flute", "classic"], &[("wood", 0.2), ("mouth", 0.3), ("vibrato", 0.28), ("room", 0.4)]),
        p("bamboo and fog", &["flute", "breathy", "ethnic"], &[("mouth", 0.9), ("wood", 0.85), ("air", 0.85), ("scoop", 1.4), ("vibrato", 0.35), ("vibrato rate", 4.2), ("vibrato delay", 0.8), ("tongue", 0.6), ("room", 0.55), ("room size", 0.9), ("level", 2.5)]),
        p("pan pipes", &["flute", "airy", "chords"], &[("mouth", 0.7), ("air", 0.95), ("tongue", 1.0), ("wood", 0.7), ("vibrato", 0.05), ("scoop", 0.0), ("attack", 0.015), ("room", 0.45), ("level", -4.0)]).voice(VoiceMode::poly(8)),
        p("black clarinet", &["reed", "woody", "soft"], &[("instrument", 1.0), ("bore", 1.0), ("mouth", 0.6), ("wood", 0.6), ("vibrato", 0.05), ("air", 0.12), ("room", 0.35), ("level", 3.5)]),
        p("back alley sax", &["reed", "jazz", "gritty"], &[("instrument", 1.0), ("bore", 0.05), ("mouth", 0.2), ("wood", 0.2), ("growl", 0.35), ("scoop", 0.9), ("vibrato", 0.4), ("air", 0.4), ("dynamics", 1.2), ("room", 0.25), ("room size", 0.4), ("level", 3.0)]),
        p("late night tenor", &["reed", "breathy", "warm"], &[("instrument", 1.0), ("bore", 0.1), ("mouth", 0.65), ("wood", 0.75), ("air", 0.75), ("scoop", 0.6), ("vibrato", 0.35), ("vibrato rate", 4.4), ("swell", 0.6), ("body", 0.7), ("room", 0.35), ("level", 2.0)]),
        p("woodwind choir", &["reed", "chords", "pad"], &[("instrument", 1.0), ("bore", 0.55), ("mouth", 0.7), ("attack", 0.15), ("release", 0.3), ("scoop", 0.0), ("vibrato", 0.08), ("room", 0.45), ("level", -2.0)]).voice(VoiceMode::poly(8)),
        p("snake charm", &["reed", "nasal", "ethnic"], &[("instrument", 1.0), ("bore", 0.3), ("mouth", 0.0), ("wood", 0.0), ("scoop", 1.0), ("vibrato", 0.5), ("vibrato rate", 6.2), ("tongue", 0.1), ("brightness", 3.0), ("body", 0.1), ("room", 0.3), ("level", 4.0)]),
        p("steam organ", &["flutter", "strange"], &[("flutter", 0.7), ("growl", 0.6), ("air", 1.0), ("mouth", 0.8), ("vibrato", 0.0), ("room", 0.3), ("level", -1.5)]).voice(VoiceMode::poly(8)),
    ]
}
