//! grand: hammers, strings, soundboard, lid. Put bolts between the strings.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, View, VoiceMode};

use super::parts::{self, B, Craft, pct, secs, switch};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "grand", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("grand");
    b.meta("keys", "A grand piano with everything to unscrew: felt, tacks, lid, and bolts between the strings.", 0.10);
    b.voice_mode(VoiceMode::poly(20));

    let key = b.instance("key", &key(), &[]);
    let all = b.collect(&key);
    let grain = b.instance("grain", &parts::grain(400.0), &all);
    let board = b.instance("soundboard", &soundboard(), &grain);
    let ring = b.instance1("open strings", &open_strings(), &[]);
    let halo = b.instance(
        "sympathetic strings",
        &parts::sympathetic(&[41.0, 48.0, 50.0, 55.0, 57.0, 64.0, 65.0, 71.0]),
        &[board[0], board[1], ring],
    );
    let room = b.instance("space", &parts::space(0.22, 0.55, 0.45), &halo);
    let out = b.instance("output", &parts::output(-12.5), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Hammers", View::Scope, &["hardness", "dynamics", "tacks", "knock"], Some("key/strings"));
    b.section("Strings", View::Spectrum, &["decay", "detune", "wire", "prepared", "dampers", "pedal"], Some("key/strings"));
    b.section("Soundboard", View::Eq, &["lid", "weight", "resonance", "width"], Some("soundboard/board"));
    b.section("Room", View::Space, &["room", "room size", "level"], Some("space/room"));
    b.build()
}

fn width_knob() -> ParamSpec {
    pct("width", 0.65, "How wide the strings spread between the speakers.")
}

/// One key: hammer, up to three strings, and whatever was put between them.
fn key() -> Arc<Patch> {
    let mut b = B::new("key");
    let (note, trig, gate, dice) = (b.voice_note(), b.voice_trigger(), b.voice_gate(), b.voice_random());
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let hard = b.knob(pct("hardness", 0.55, "The felt of the hammers: thick and muffled, concert grand, down to the wood."));
    let decay = b.knob(secs("decay", 9.0, 1.0, 25.0, "How long the strings ring; the bass always outlasts the treble."));
    let detune = b.knob(pct("detune", 0.18, "Freshly tuned at 0, a neglected bar piano at the top: strings and keys drift apart."));
    let wire = b.knob(ParamSpec::new("wire", 1.0, 0.0, 6.0).doc("Stiffness of the wire: 0 is unnaturally pure, 1 a good grand, more gets clangorous like a small upright."));
    let release = b.knob(secs("dampers", 0.22, 0.04, 2.5, "How long the felt dampers need to stop a string after the key comes up."));
    let pedal = b.knob(switch("pedal", false, "Holds all dampers up. The mod wheel does the same."));
    let knock = b.knob(pct("knock", 0.3, "Wood and mechanics: how close the microphone is to the action."));
    let width = b.knob(width_knob());
    let prepared = b.knob(pct("prepared", 0.0, "Bolts and rubber wedged between the strings: gongs, clanks and dead notes."));

    // Every key is out of tune in its own way.
    let own = b.instance1("key lottery", &parts::key_lottery(), &[]);
    let off = b.square(detune);
    let off = b.scale(off, 0.16);
    let off = b.mul(off, own);
    let note = b.add(note, off);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);

    // No blow lands exactly like the one before.
    let uneven = b.scale(dice, 0.035);
    let felt = b.line(hard, 0.04, 1.2);
    let felt = b.add(felt, uneven);
    let felt = b.limit(felt, 0.0, 1.0);
    let wheel = b.mod_wheel();
    let pedal = b.max(pedal, wheel);
    // Rubber takes the length out of a string.
    let rubber = b.ratio(prepared, 1.0, 0.18);
    let decay = b.mul(decay, rubber);

    let strings = b.part(
        "strings",
        "piano",
        0,
        &[
            ("hz", hz),
            ("trig", trig),
            ("velocity", vel),
            ("gate", gate),
            ("pedal", pedal),
            ("hardness", felt),
            ("decay", decay),
            ("detune", detune),
            ("stretch", wire),
            ("release", release),
            ("knock", knock),
            ("width", width),
        ],
        &[],
    );
    let tacks = b.instance1("tacks", &tacks(), &[vel, hz]);
    let bolts = b.instance("bolts", &bolts(), &[strings.out("left"), strings.out("right"), hz, vel, prepared]);
    let (l, r) = (b.add(bolts[0], tacks), b.add(bolts[1], tacks));
    let even = b.instance1("key balance", &parts::key_gain(0.5, 1.6), &[]);
    let (l, r) = (b.mul(l, even), b.mul(r, even));
    let seat = b.instance("seat", &parts::seat(true), &[l, r, width]);
    b.stereo_out(seat[0], seat[1]);
    b.build()
}

/// Thumbtacks in the felt: a metallic tick on every blow.
fn tacks() -> Arc<Patch> {
    let mut b = B::new("tacks");
    let (vel, hz) = (b.input("velocity"), b.input("hz"));
    let trig = b.voice_trigger();
    let amount = b.knob(pct("tacks", 0.0, "Thumbtacks in the hammers: a bright metallic tick on every note."));
    let hit = b.mul(vel, amount);
    let hit = b.scale(hit, 0.35);
    // The tick is the string's own high partials, so it follows the key.
    let tone = b.scale(hz, 9.0);
    let tone = b.limit(tone, 2600.0, 7000.0);
    let tick = b.part("tick", "click", 0, &[("trig", trig), ("level", hit), ("tone", tone)], &[("length", 0.028), ("noise", 0.25)]);
    b.output("out", tick.first());
    b.build()
}

/// A bolt between the strings rings with its own, wrong pitch and rattles
/// against them while they swing widely.
fn bolts() -> Arc<Patch> {
    let mut b = B::new("bolts");
    let (l, r) = (b.input("left"), b.input("right"));
    let (hz, vel, amount) = (b.input("hz"), b.input("velocity"), b.input("amount"));
    let trig = b.voice_trigger();
    // Where the bolt sits differs from key to key, not from blow to blow.
    let own = b.instance1("where it sits", &parts::key_lottery(), &[]);
    let place = b.ratio(own, 1.62, 2.71);
    let bolt_hz = b.mul(hz, place);
    let hit = b.mul(vel, amount);
    let ring = b.part(
        "bolt",
        "modal",
        0,
        &[("hz", bolt_hz), ("trig", trig), ("velocity", hit)],
        &[("model", 6.4), ("hardness", 0.55), ("decay", 1.3), ("damping", 0.35), ("width", 0.5)],
    );
    // Contact only when the string swings further than the gap.
    let mut out = Vec::new();
    for (side, x, bolt) in [("left", l, ring.out("left")), ("right", r, ring.out("right"))] {
        let gap = b.konst(0.035);
        let over = b.sub(x, gap);
        let zero = b.konst(0.0);
        let touch = b.max(over, zero);
        let rattle = b.part(&format!("rattle {side}"), "svf", 0, &[("in", touch)], &[("cutoff", 2400.0), ("resonance", 0.45)]);
        let rattle = b.mul(rattle.out("high"), amount);
        let rattle = b.scale(rattle, 1.4);
        let y = b.add(x, rattle);
        let bolt = b.scale(bolt, 0.7);
        out.push(b.add(y, bolt));
    }
    b.stereo_out(out[0], out[1]);
    b.build()
}

/// Spruce, rim and lid as an equaliser: less mud around 200 Hz, some
/// presence, and a lid that takes the top away as it closes.
fn soundboard() -> Arc<Patch> {
    let mut b = B::new("soundboard");
    let (l, r) = (b.input("left"), b.input("right"));
    let lid = b.knob(pct("lid", 0.8, "Closed at 0: dark and boxed in. Fully open: clear and present."));
    let weight = b.knob(parts::db("weight", 0.0, -9.0, 6.0, "The bottom octaves: slim enough for a dense mix or full for a solo."));
    let box_db = b.line(lid, 3.0, -2.0);
    let presence = b.line(lid, -4.0, 6.0);
    let top = b.line(lid, -12.0, 9.5);
    let board = b.part(
        "board",
        "eq8",
        0,
        &[("left", l), ("right", r), ("low gain", weight), ("gain 2", box_db), ("gain 3", presence), ("high gain", top)],
        &[
            ("low cut", 30.0),
            ("low freq", 130.0),
            ("freq 1", 210.0),
            ("gain 1", -2.5),
            ("q 1", 0.8),
            ("freq 2", 480.0),
            ("q 2", 0.7),
            ("freq 3", 2200.0),
            ("q 3", 0.5),
            ("high freq", 3200.0),
        ],
    );
    let width = b.knob(width_knob());
    let wide = b.instance("microphones", &parts::spread(), &[board.out("left"), board.out("right"), width]);
    b.stereo_out(wide[0], wide[1]);
    b.build()
}

/// How far the undamped strings are free to answer: a little always, fully
/// with the pedal down.
fn open_strings() -> Arc<Patch> {
    let mut b = B::new("open strings");
    let amount = b.knob(pct("resonance", 0.3, "Strings that were not played ring along, much more so with the pedal down."));
    let pedal = b.knob(switch("pedal", false, "Holds all dampers up. The mod wheel does the same."));
    let wheel = b.mod_wheel();
    let down = b.max(pedal, wheel);
    let free = b.line(down, 0.35, 1.0);
    let y = b.mul(amount, free);
    b.output("amount", y);
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("open lid", &["concert", "bright"], &[("lid", 1.0), ("hardness", 0.45), ("room", 0.35), ("room size", 0.85), ("resonance", 0.45), ("level", 1.5)]),
        p("felt at midnight", &["soft", "intimate", "dark"], &[("hardness", 0.04), ("knock", 0.75), ("lid", 0.35), ("decay", 6.0), ("dampers", 0.45), ("room", 0.18), ("room size", 0.35), ("width", 0.85), ("detune", 0.24), ("level", 1.0)]),
        p("cuts through", &["pop", "bright"], &[("hardness", 0.66), ("lid", 1.0), ("weight", -4.5), ("dynamics", 0.6), ("knock", 0.1), ("room", 0.12), ("room size", 0.4), ("level", 2.0)]),
        p("tack room", &["old", "percussive"], &[("hardness", 0.8), ("tacks", 0.8), ("detune", 0.42), ("decay", 5.0), ("wire", 2.2), ("lid", 0.75), ("weight", -4.0), ("room", 0.2), ("room size", 0.3), ("level", 1.5)]),
        p("corner saloon", &["detuned", "old"], &[("hardness", 0.5), ("detune", 0.85), ("wire", 2.8), ("decay", 5.5), ("lid", 0.55), ("knock", 0.6), ("weight", -3.0), ("width", 0.35), ("room", 0.3), ("room size", 0.35)]),
        p("bolts and rubber", &["prepared", "percussive", "strange"], &[("prepared", 0.75), ("hardness", 0.55), ("knock", 0.5), ("resonance", 0.6), ("room", 0.3), ("room size", 0.6)]),
        p("one bolt loose", &["prepared", "cinematic"], &[("prepared", 0.28), ("hardness", 0.2), ("pedal", 1.0), ("resonance", 0.8), ("level", -0.5), ("room", 0.4), ("room size", 0.9)]),
        p("practice upright", &["small", "honest"], &[("hardness", 0.3), ("detune", 0.4), ("wire", 2.0), ("lid", 0.3), ("weight", -5.0), ("knock", 0.7), ("width", 0.4), ("decay", 6.0), ("room", 0.25), ("room size", 0.2), ("level", 3.0)]),
        p("far balcony", &["cinematic", "wide", "ambient"], &[("hardness", 0.18), ("pedal", 1.0), ("decay", 16.0), ("resonance", 1.0), ("room", 0.85), ("room size", 1.0), ("width", 1.0), ("weight", -2.0), ("level", -5.0)]),
        p("late set trio", &["jazz", "warm"], &[("hardness", 0.28), ("lid", 0.6), ("dynamics", 1.2), ("weight", -1.5), ("room", 0.25), ("room size", 0.45), ("level", 1.5)]),
    ]
}

