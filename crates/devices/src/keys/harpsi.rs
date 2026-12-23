//! harpsi: two choirs of plucked strings an eighth of an inch apart, a third
//! an octave higher, and the clatter of the jacks.

use std::sync::Arc;

use innards_engine::{Patch, View, VoiceMode};

use super::parts::{self, B, Craft, db, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "harpsi", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("harpsi");
    b.meta("keys", "Plucked keyboard with three registers to pull: crisp, courtly, or spooky.", 0.08);
    b.voice_mode(VoiceMode::poly(12));

    let key = b.instance("key", &key(), &[]);
    let all = b.collect(&key);
    let wood = b.instance("grain", &parts::grain(500.0), &all);
    let case = b.instance("case", &case(), &wood);
    let room = b.instance("space", &parts::space(0.3, 0.5, 0.35), &case);
    let out = b.instance("output", &parts::output(-8.0), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Registers", View::Knobs, &["front 8'", "back 8'", "4'"], None);
    b.section("Plectra", View::Scope, &["quill", "dynamics", "jacks"], Some("key/front"));
    b.section("Strings", View::Knobs, &["decay", "release", "lute stop", "detune"], None);
    b.section("Case", View::Eq, &["case", "sparkle", "width"], Some("case/wood"));
    b.section("Room", View::Space, &["room", "room size", "level"], Some("space/room"));
    b.build()
}

/// One key lifts up to three jacks, each plucking its own string.
fn key() -> Arc<Patch> {
    let mut b = B::new("key");
    let (note, trig, gate, dice) = (b.voice_note(), b.voice_trigger(), b.voice_gate(), b.voice_random());
    // A plectrum plucks as hard as it plucks; the hand only changes a little.
    let vel = b.instance1("touch", &parts::touch(0.4), &[]);
    let quill = b.knob(pct("quill", 0.72, "Worn leather to freshly cut quill."));
    let decay = b.knob(secs("decay", 5.0, 0.6, 14.0, "How long the strings ring while a key is held."));
    let release = b.knob(secs("release", 0.09, 0.02, 1.5, "How quickly the cloth on the jacks silences them."));
    let lute = b.knob(pct("lute stop", 0.0, "Buff leather pressed against the strings: dry and lute-like."));
    let detune = b.knob(pct("detune", 0.25, "The choirs drift apart, and the keys with them."));
    let jacks = b.knob(pct("jacks", 0.35, "Wooden clatter as the jacks fall back."));
    let width = b.knob(pct("width", 0.5, "Seats bass strings left and treble strings right."));

    let leather = b.ratio(lute, 1.0, 0.09);
    let decay = b.mul(decay, leather);
    let from_middle = b.offset(note, -60.0);
    let shorter = b.ratio(from_middle, 1.0, 0.972);
    let decay = b.mul(decay, shorter);
    let damping = b.line(lute, 0.12, 0.75);
    let own = b.instance1("key lottery", &parts::key_lottery(), &[]);
    let wear = b.square(detune);
    let wear = b.mul(wear, own);
    let wear = b.scale(wear, 0.1);
    let note = b.add(note, wear);

    // Label, octave, cents against each other, plucking point, level.
    const CHOIRS: [(&str, &str, f32, f32, f32, f32, &str); 3] = [
        ("front", "front 8'", 0.0, -0.5, 0.085, 0.85, "The front choir, plucked close to the nut: nasal and clear."),
        ("back", "back 8'", 0.0, 0.5, 0.19, 0.6, "The back choir, plucked further in: rounder. Together with the front one it shimmers."),
        ("octave", "4'", 12.0, 0.2, 0.14, 0.25, "A choir of short strings an octave up, for glitter."),
    ];
    let mut sum = Vec::new();
    for (label, name, up, drift, point, start, doc) in CHOIRS {
        let level = b.knob(pct(name, start, doc));
        let apart = b.scale(detune, 0.12 * drift);
        let n = b.sum(&[note, apart]);
        let n = b.offset(n, up);
        let hz = b.instance1(&format!("{label} pitch"), &parts::pitch(), &[n]);
        let place = b.scale(dice, 0.004);
        let place = b.offset(place, point);
        // A choir that is pushed in is not plucked at all.
        let out = b.konst(0.001);
        let out = b.gt(level, out);
        let pluck = b.mul(trig, out);
        let string = b.part(
            label,
            "string",
            2,
            &[
                ("hz", hz),
                ("trig", pluck),
                ("velocity", vel),
                ("gate", gate),
                ("position", place),
                ("hardness", quill),
                ("decay", decay),
                ("damping", damping),
                ("release", release),
            ],
            &[("noise", 0.1), ("stiffness", 0.02), ("body", 0.25)],
        );
        sum.push(b.mul(string.first(), level));
    }
    let clatter = b.scale(jacks, 0.06);
    let fall = b.instance1("jacks", &parts::let_go("jacks", 900.0, 0.03, 0.55), &[clatter]);
    sum.push(fall);
    let y = b.sum(&sum);
    let y = b.instance1("key balance", &parts::key_balance(0.0, 1.0), &[y]);
    let seat = b.instance("seat", &parts::seat(true), &[y, y, width]);
    b.stereo_out(seat[0], seat[1]);
    b.build()
}

/// A light, thin-walled case.
fn case() -> Arc<Patch> {
    let mut b = B::new("case");
    let (l, r) = (b.input("left"), b.input("right"));
    let wood = b.knob(pct("case", 0.5, "How much the wooden case colours the strings: warm and nutty at the top."));
    let sparkle = b.knob(db("sparkle", 0.0, -12.0, 6.0, "The silver at the very top."));
    let warm = b.scale(wood, 4.0);
    let nut = b.scale(wood, 5.0);
    let dip = b.scale(wood, -5.0);
    let eq = b.part(
        "wood",
        "eq8",
        0,
        &[("left", l), ("right", r), ("gain 1", warm), ("gain 2", nut), ("gain 3", dip), ("high gain", sparkle)],
        &[("low cut", 45.0), ("freq 1", 190.0), ("q 1", 1.2), ("freq 2", 720.0), ("q 2", 1.0), ("freq 3", 1900.0), ("q 3", 0.9), ("high freq", 6000.0)],
    );
    b.stereo_out(eq.out("left"), eq.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("both choirs", &["classic", "full"], &[("front 8'", 0.8), ("back 8'", 0.8), ("4'", 0.0)]),
        p("full court", &["bright", "grand"], &[("front 8'", 0.8), ("back 8'", 0.75), ("4'", 0.75), ("room", 0.5), ("room size", 0.85), ("level", -5.0)]),
        p("lute stop", &["muted", "soft"], &[("lute stop", 0.7), ("front 8'", 0.0), ("back 8'", 1.0), ("4'", 0.0), ("quill", 0.55), ("level", 4.0)]),
        p("single quill", &["intimate", "dry"], &[("front 8'", 1.0), ("back 8'", 0.0), ("4'", 0.0), ("room", 0.12), ("room size", 0.3), ("detune", 0.1), ("jacks", 0.6), ("level", 3.0)]),
        p("haunted attic", &["detuned", "cinematic"], &[("detune", 1.0), ("release", 0.7), ("4'", 0.5), ("sparkle", -4.0), ("room", 0.7), ("room size", 0.9), ("jacks", 0.7), ("level", -2.0)]),
        p("leather and beat", &["pop", "percussive"], &[("quill", 0.35), ("lute stop", 0.35), ("dynamics", 1.0), ("case", 0.9), ("sparkle", 2.0), ("room", 0.08), ("level", -1.5)]),
        p("silver box", &["bright", "thin"], &[("front 8'", 0.3), ("back 8'", 0.0), ("4'", 1.0), ("case", 0.1), ("sparkle", 3.0), ("quill", 0.9), ("room", 0.4), ("level", -1.0)]),
    ]
}
