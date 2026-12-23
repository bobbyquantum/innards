//! celesta: small hammers on tuned metal, over a wooden box. The same patch
//! is a music box, a toy piano or a dream sequence.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, Unit, View, VoiceMode};

use super::amp;
use super::parts::{self, B, Craft, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "celesta", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("celesta");
    b.meta("keys", "Felt on steel plates: celesta, music box, toy piano and other small magic.", 0.55);
    b.voice_mode(VoiceMode::poly(16));

    let key = b.instance("key", &key(), &[]);
    let all = b.collect(&key);
    let wood = b.instance("grain", &parts::grain(300.0), &all);
    let case = b.instance("box", &wooden_box(), &wood);
    let wide = b.instance("chorus", &amp::chorus(0.0), &case);
    let room = b.instance("space", &parts::space(0.35, 0.6, 0.4), &wide);
    let out = b.instance("output", &parts::output(-11.5), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Plates", View::Spectrum, &["metal", "octave", "overtone", "detune"], Some("key/plate"));
    b.section("Hammers", View::Knobs, &["hammer", "mechanics", "dynamics"], None);
    b.section("Ring", View::Knobs, &["decay", "release", "width"], None);
    b.section("Box", View::Eq, &["box", "chorus"], Some("box/wood"));
    b.section("Room", View::Space, &["room", "room size", "level"], Some("space/room"));
    b.build()
}

/// Hammer, plate, and a second plate for the clang of toy instruments.
fn key() -> Arc<Patch> {
    let mut b = B::new("key");
    let (note, trig, gate, dice) = (b.voice_note(), b.voice_trigger(), b.voice_gate(), b.voice_random());
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let metal = b.knob(ParamSpec::new("metal", 2.55, 1.0, 4.0).doc("What is struck: 1 a plucked tine, 2 soft aluminium, 3 hard steel, 4 glass."));
    let octave = b.knob(ParamSpec::new("octave", 0.0, -1.0, 2.0).steps().doc("Real celestas and music boxes sound an octave or two above the played key."));
    let overtone = b.knob(pct("overtone", 0.12, "A second, badly tuned partial: the clang of toy pianos."));
    let detune = b.knob(pct("detune", 0.12, "How carelessly it was tuned: every key is off in its own way."));
    let hammer = b.knob(pct("hammer", 0.42, "Thick felt to bare plastic."));
    let mechanics = b.knob(pct("mechanics", 0.2, "Clicks and wood of the action, on the way down and back up."));
    let decay = b.knob(secs("decay", 3.2, 0.2, 15.0, "How long a plate rings in the middle of the keyboard."));
    let release = b.knob(secs("release", 0.5, 0.05, 4.0, "How long it keeps ringing after the key is released."));
    let width = b.knob(pct("width", 0.6, "Spreads the keys and overtones between the speakers."));

    let own = b.instance1("key lottery", &parts::key_lottery(), &[]);
    let wear = b.square(detune);
    let wear = b.mul(wear, own);
    let wear = b.scale(wear, 0.35);
    let up = b.scale(octave, 12.0);
    let note = b.sum(&[note, up, wear]);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);
    let from_middle = b.offset(note, -72.0);
    let shorter = b.ratio(from_middle, 1.0, 0.965);
    let decay = b.mul(decay, shorter);
    let uneven = b.scale(dice, 0.04);
    let felt = b.line(hammer, 0.12, 1.0);
    // Felt packs together under a hard blow and gets harder itself.
    let packed = b.offset(vel, -0.6);
    let packed = b.scale(packed, 0.35);
    let hammer = b.sum(&[felt, packed, uneven]);
    let hammer = b.limit(hammer, 0.0, 1.0);

    let plate = b.part(
        "plate",
        "modal",
        0,
        &[
            ("hz", hz),
            ("trig", trig),
            ("velocity", vel),
            ("gate", gate),
            ("model", metal),
            ("hardness", hammer),
            ("decay", decay),
            ("release", release),
            ("width", width),
        ],
        &[("damping", 0.12), ("position", 0.25)],
    );
    // 2.04 octaves up and 40 cents flat of the double octave.
    let clang_hz = b.scale(hz, 2.71);
    let hit = b.mul(vel, overtone);
    let short = b.scale(decay, 0.45);
    let clang = b.part(
        "clang",
        "modal",
        0,
        &[("hz", clang_hz), ("trig", trig), ("velocity", hit), ("gate", gate), ("decay", short), ("release", release), ("width", width)],
        &[("model", 1.0), ("hardness", 0.6)],
    );
    let loud = b.mul(mechanics, vel);
    let loud = b.scale(loud, 0.14);
    let tick = b.part("key down", "click", 0, &[("trig", trig), ("level", loud)], &[("tone", 1500.0), ("length", 0.012), ("noise", 0.5)]);
    let back = b.scale(mechanics, 0.05);
    let back = b.instance1("key up", &parts::let_go("key up", 700.0, 0.02, 0.4), &[back]);
    let noise = b.add(tick.first(), back);
    let gain = b.instance1("key balance", &parts::key_gain(-0.5, 1.5), &[]);
    let mut out = Vec::new();
    for side in ["left", "right"] {
        let y = b.sum(&[plate.out(side), clang.out(side), noise]);
        out.push(b.mul(y, gain));
    }
    let seat = b.instance("seat", &parts::seat(true), &[out[0], out[1], width]);
    b.stereo_out(seat[0], seat[1]);
    b.build()
}

/// The box under the plates.
fn wooden_box() -> Arc<Patch> {
    let mut b = B::new("wooden box");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(ParamSpec::new("box", 0.3, 0.0, 1.0).unit(Unit::Percent).doc("Bare metal at 0, a resonant little wooden box at the top."));
    let hollow = b.scale(amount, 7.0);
    let knock = b.scale(amount, 5.0);
    let top = b.scale(amount, -7.0);
    let floor = b.ratio(amount, 60.0, 170.0);
    let eq = b.part(
        "wood",
        "eq8",
        0,
        &[("left", l), ("right", r), ("low cut", floor), ("gain 1", hollow), ("gain 2", knock), ("high gain", top)],
        &[("freq 1", 340.0), ("q 1", 1.6), ("freq 2", 910.0), ("q 2", 1.8), ("high freq", 5000.0)],
    );
    b.stereo_out(eq.out("left"), eq.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("sugar and felt", &["classic", "soft"], &[("octave", 1.0), ("metal", 2.4), ("hammer", 0.28), ("room", 0.45), ("room size", 0.8), ("level", -1.0)]),
        p("wind-up box", &["music box", "nostalgic"], &[("octave", 1.0), ("metal", 1.2), ("hammer", 0.75), ("decay", 4.0), ("release", 3.0), ("detune", 0.4), ("mechanics", 0.55), ("box", 0.6), ("dynamics", 0.4), ("room", 0.2), ("room size", 0.35), ("level", -1.0)]),
        p("toy piano", &["toy", "percussive"], &[("metal", 1.4), ("overtone", 0.75), ("hammer", 0.85), ("decay", 1.1), ("release", 0.15), ("detune", 0.6), ("mechanics", 0.8), ("box", 0.7), ("room", 0.15), ("room size", 0.25), ("level", -1.5)]),
        p("glass slippers", &["glass", "bright"], &[("metal", 4.0), ("hammer", 0.5), ("decay", 6.0), ("release", 1.5), ("box", 0.0), ("chorus", 0.4), ("room", 0.5), ("room size", 0.9), ("level", -1.0)]),
        p("sleepy vibes", &["dark", "ambient"], &[("metal", 2.0), ("octave", 0.0), ("hammer", 0.08), ("overtone", 0.0), ("decay", 9.0), ("release", 2.5), ("chorus", 0.6), ("mechanics", 0.0), ("room", 0.6), ("room size", 1.0), ("level", -5.5)]),
        p("ice on wires", &["cinematic", "cold"], &[("metal", 3.4), ("octave", 2.0), ("overtone", 0.35), ("hammer", 0.6), ("decay", 10.0), ("release", 4.0), ("room", 0.8), ("room size", 1.0), ("level", -3.0)]),
        p("pocket plates", &["dry", "pop"], &[("metal", 2.8), ("hammer", 0.55), ("decay", 0.8), ("release", 0.2), ("box", 0.45), ("room", 0.05), ("chorus", 0.2), ("level", 1.5)]),
    ]
}
