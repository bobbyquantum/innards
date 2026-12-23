//! harp: forty-seven strings that nobody damps.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, Unit, View, VoiceMode};

use super::parts::{self, B, Craft, db, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "harp", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("harp");
    b.meta("strings", "Concert harp and its cousins: round plucks that ring into each other.", 0.45);
    b.voice_mode(VoiceMode::poly(20));

    let string = b.instance("string", &string(), &[]);
    let all = b.collect(&string);
    let board = b.instance("soundboard", &soundboard(), &all);
    let amount = b.knob(pct("resonance", 0.35, "The other strings humming along with the ones that were plucked."));
    let halo = b.instance(
        "sympathetic strings",
        &parts::sympathetic(&[43.0, 47.0, 50.0, 55.0, 59.0, 62.0, 67.0, 72.0]),
        &[board[0], board[1], amount],
    );
    let room = b.instance("space", &parts::space(0.35, 0.75, 0.4), &halo);
    let out = b.instance("output", &parts::output(-9.0), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Fingers", View::Scope, &["fingers", "position", "softness", "dynamics"], Some("string/string"));
    b.section("Strings", View::Knobs, &["decay", "ring on", "age", "resonance"], None);
    b.section("Soundboard", View::Eq, &["body", "tone", "width"], Some("soundboard/wood"));
    b.section("Room", View::Space, &["room", "room size", "level"], Some("space/room"));
    b.build()
}

fn string() -> Arc<Patch> {
    let mut b = B::new("string");
    let (note, trig, gate, dice) = (b.voice_note(), b.voice_trigger(), b.voice_gate(), b.voice_random());
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let fingers = b.knob(pct("fingers", 0.36, "Fleshy fingertips to nails."));
    let place = b.knob(ParamSpec::new("position", 0.36, 0.06, 0.5).unit(Unit::Percent).doc("Middle of the string: round and hollow. Near the soundboard: guitar-like, \"près de la table\"."));
    let soft = b.knob(pct("softness", 0.2, "Rounds off the start of each note, towards a dream."));
    let decay = b.knob(secs("decay", 5.5, 0.5, 18.0, "How long middle C rings; bass wires outlast the short gut on top."));
    let ring = b.knob(secs("ring on", 1.4, 0.05, 8.0, "How long a string goes on after its key is released."));
    let age = b.knob(pct("age", 0.5, "Bright wire to old gut: how soon the overtones are gone."));
    let width = b.knob(pct("width", 0.55, "Seats the bass strings on one side and the treble on the other."));

    let cents = b.scale(dice, 0.025);
    let note = b.add(note, cents);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);
    let from_middle = b.offset(note, -60.0);
    let shorter = b.ratio(from_middle, 1.0, 0.97);
    let time = b.mul(decay, shorter);
    let time = b.limit(time, 0.2, 20.0);
    let dig = b.offset(vel, -0.65);
    let dig = b.scale(dig, 0.4);
    let hard = b.add(fingers, dig);
    let hard = b.limit(hard, 0.0, 0.95);
    let wander = b.line(dice, 1.0, 1.08);
    let point = b.mul(place, wander);
    let string = b.part(
        "string",
        "string",
        0,
        &[
            ("hz", hz),
            ("trig", trig),
            ("velocity", vel),
            ("gate", gate),
            ("position", point),
            ("hardness", hard),
            ("decay", time),
            ("damping", age),
            ("release", ring),
        ],
        &[("noise", 0.08), ("stiffness", 0.02), ("body", 0.0)],
    );
    let attack = b.ratio(soft, 0.001, 0.12);
    let open = b.part("soft start", "ahd", 0, &[("trig", trig), ("attack", attack)], &[("hold", 5.0), ("decay", 20.0), ("curve", 0.0)]);
    // The veil only covers the start: later the string is simply there.
    let veil = b.square(soft);
    let one = b.konst(1.0);
    let gain = b.mix(one, open.first(), veil);
    let y = b.mul(string.first(), gain);
    let y = b.instance1("key balance", &parts::key_balance(-0.5, 0.4), &[y]);
    let seat = b.instance("seat", &parts::seat(true), &[y, y, width]);
    b.stereo_out(seat[0], seat[1]);
    b.build()
}

/// A tapering spruce board: warm below, a little nasal, soft on top.
fn soundboard() -> Arc<Patch> {
    let mut b = B::new("soundboard");
    let (l, r) = (b.input("left"), b.input("right"));
    let body = b.knob(pct("body", 0.5, "How much the board colours the strings."));
    let tone = b.knob(db("tone", 0.0, -12.0, 9.0, "Dark to glittering."));
    let warm = b.scale(body, 5.0);
    let nose = b.scale(body, 5.0);
    let dip = b.scale(body, -5.0);
    let grain = b.instance("grain", &parts::grain(500.0), &[l, r]);
    let eq = b.part(
        "wood",
        "eq8",
        0,
        &[("left", grain[0]), ("right", grain[1]), ("gain 1", warm), ("gain 2", dip), ("gain 3", nose), ("high gain", tone)],
        &[("low cut", 38.0), ("freq 1", 175.0), ("q 1", 1.2), ("freq 2", 380.0), ("q 2", 1.0), ("freq 3", 1050.0), ("q 3", 1.1), ("high freq", 3000.0)],
    );
    b.stereo_out(eq.out("left"), eq.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("orchestra pit", &["classic", "wide"], &[("room", 0.5), ("room size", 0.9), ("level", -1.0)]),
        p("wire and nail", &["bright", "folk"], &[("fingers", 0.85), ("age", 0.15), ("position", 0.2), ("tone", 1.0), ("decay", 9.0), ("ring on", 4.0), ("level", -3.0)]),
        p("close to the board", &["dry", "plucky"], &[("position", 0.08), ("fingers", 0.55), ("room", 0.12), ("room size", 0.35), ("ring on", 0.35), ("level", -1.0)]),
        p("underwater palace", &["ambient", "soft", "cinematic"], &[("softness", 0.85), ("age", 0.8), ("decay", 15.0), ("ring on", 7.0), ("resonance", 1.0), ("room", 0.85), ("room size", 1.0), ("tone", -5.0), ("level", -6.0)]),
        p("lap harp", &["small", "intimate"], &[("decay", 2.2), ("ring on", 0.6), ("body", 0.95), ("age", 0.6), ("width", 0.25), ("room", 0.2), ("room size", 0.3), ("level", 2.0)]),
        p("silver cascade", &["bright", "shimmer"], &[("fingers", 0.62), ("tone", 6.0), ("resonance", 0.85), ("age", 0.25), ("width", 0.95), ("room", 0.55), ("room size", 0.85), ("level", -4.5)]),
        p("damped koto", &["percussive", "short"], &[("position", 0.12), ("fingers", 0.9), ("decay", 1.6), ("ring on", 0.15), ("age", 0.55), ("body", 0.8), ("resonance", 0.1), ("room", 0.18), ("level", 3.5)]),
    ]
}
