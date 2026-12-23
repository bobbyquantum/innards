//! strum: a guitar. Six or twelve strings, a body, a pickup, a palm, and a
//! pick that crosses the strings one after the other.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, Unit, View, VoiceMode};

use super::parts::{self, B, Craft, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "strum", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("strum");
    b.meta("guitar", "Guitar strings on wood or over a pickup: strummed, picked, palm-muted, doubled. Loves an amplifier behind it.", 0.09);
    b.voice_mode(VoiceMode::poly(12));

    let string = b.instance("string", &string(), &[]);
    let all = b.collect(&string);
    let body = b.instance("body", &body(), &all);
    let room = b.instance("space", &parts::space(0.18, 0.4, 0.45), &body);
    let out = b.instance("output", &parts::output(-6.5), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Picking", View::Scope, &["pick", "position", "strum", "scratch", "dynamics"], Some("string/first/string"));
    b.section("Strings", View::Knobs, &["decay", "age", "palm mute", "release"], None);
    b.section("Doubling", View::Knobs, &["twelve string", "double", "width"], None);
    b.section("Body", View::Eq, &["electric", "body", "tone"], Some("body/wood"));
    b.section("Hands", View::Knobs, &["vibrato", "vibrato rate", "vibrato delay"], None);
    b.section("Room", View::Space, &["room", "room size", "level"], Some("space/room"));
    b.build()
}

/// One fretted note: the string, perhaps its neighbour in the course or the
/// second guitarist, and what the pickup makes of them.
fn string() -> Arc<Patch> {
    let mut b = B::new("string");
    let (note, dice) = (b.voice_note(), b.voice_random());
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let bend = b.instance1("vibrato", &parts::vibrato(0.0, 5.2, 0.35), &[]);
    let cents = b.scale(dice, 0.03);
    let note = b.sum(&[note, bend, cents]);
    let pick = b.instance1("pick", &pick(), &[]);
    let twelve = b.knob(pct("twelve string", 0.0, "Adds the thin second string of every course: octaves below, unison on top."));
    let double = b.knob(pct("double", 0.0, "A second take by a second player: a little late, a little off, on the other side."));
    let width = b.knob(pct("width", 0.35, "Spreads the strings, and the two players if there are two."));

    let plucked = plucked();
    let first = b.instance1("first", &plucked, &[note, pick, vel]);

    // Courses: the lower four pairs are an octave apart, the upper two unison.
    let bass = b.konst(58.5);
    let low = b.gt(bass, note);
    let course = b.scale(low, 12.0);
    let twelve_on = b.konst(0.001);
    let is_course = b.gt(twelve, twelve_on);
    let up = b.mul(course, is_course);
    let off = b.line(dice, 0.055, 0.115);
    let partner = b.sum(&[note, up, off]);
    let late = b.line(dice, 0.013, 0.021);
    let late = b.mul(late, double);
    let late = b.offset(late, 0.0012);
    let echo = b.part("a little late", "delay", 0, &[("in", pick), ("time", late)], &[]);
    // Untouched, the second string sleeps and costs nothing.
    let level = b.max(twelve, double);
    let used = b.gt(level, twelve_on);
    let quieter = b.scale(vel, 0.88);
    let stroke = b.mul(echo.first(), used);
    let second = b.instance1("second", &plucked, &[partner, stroke, quieter]);
    let second = b.mul(second, level);

    // One player sits in the middle, two sit apart.
    let apart = b.mul(double, width);
    let near = b.line(apart, 1.0, 1.25);
    let far = b.line(apart, 1.0, 0.25);
    let (fl, fr) = (b.mul(first, near), b.mul(first, far));
    let (sl, sr) = (b.mul(second, far), b.mul(second, near));
    let scratch = b.instance1("scratch", &scratch(), &[pick, vel]);
    let (l, r) = (b.sum(&[fl, sl, scratch]), b.sum(&[fr, sr, scratch]));
    let gain = b.line(level, 1.0, 0.75);
    let even = b.instance1("key balance", &parts::key_gain(-0.5, 1.2), &[]);
    let gain = b.mul(gain, even);
    let (l, r) = (b.mul(l, gain), b.mul(r, gain));
    let seat = b.instance("seat", &parts::seat(true), &[l, r, width]);
    b.stereo_out(seat[0], seat[1]);
    b.build()
}

/// The pick crosses the strings from low to high, so notes struck together
/// come out as a strum. Its output is high for a millisecond per stroke.
fn pick() -> Arc<Patch> {
    let mut b = B::new("pick");
    let (note, trig) = (b.voice_note(), b.voice_trigger());
    let strum = b.knob(
        ParamSpec::new("strum", 0.018, 0.0, 0.15)
            .unit(Unit::Seconds)
            .doc("How long the pick takes across all strings; notes struck together turn into a strum, low to high."),
    );
    let across = b.offset(note, -40.0);
    let across = b.scale(across, 1.0 / 36.0);
    let across = b.limit(across, 0.0, 1.0);
    let time = b.mul(across, strum);
    let stroke = b.part("stroke", "ahd", 0, &[("trig", trig)], &[("attack", 0.0), ("hold", 0.001), ("decay", 0.001)]);
    let late = b.part("on its way", "delay", 0, &[("in", stroke.first()), ("time", time)], &[]);
    b.output("stroke", late.first());
    b.build()
}

fn scratch_knob() -> ParamSpec {
    pct("scratch", 0.25, "Pick and fingertip noise on the winding.")
}

/// The edge of the pick sliding off the winding.
fn scratch() -> Arc<Patch> {
    let mut b = B::new("scratch");
    let (stroke, vel) = (b.input("stroke"), b.input("velocity"));
    let amount = b.knob(scratch_knob());
    let loud = b.mul(vel, amount);
    let loud = b.scale(loud, 0.07);
    let tick = b.part("tick", "click", 0, &[("trig", stroke), ("level", loud)], &[("tone", 3800.0), ("length", 0.016), ("noise", 0.85)]);
    b.output("out", tick.first());
    b.build()
}

/// String, palm and pickup.
fn plucked() -> Arc<Patch> {
    let mut b = B::new("plucked string");
    let (note, stroke, vel) = (b.input("note"), b.input("stroke"), b.input("velocity"));
    let (gate, dice) = (b.voice_gate(), b.voice_random());
    let pick = b.knob(pct("pick", 0.6, "What touches the string: thumb, fingertip, nail, thin plectrum."));
    let place = b.knob(ParamSpec::new("position", 0.17, 0.04, 0.5).unit(Unit::Percent).doc("Where it is plucked: twangy at the bridge, round over the sound hole, hollow at 50 %."));
    let decay = b.knob(secs("decay", 4.5, 0.4, 14.0, "How long an open string rings."));
    let age = b.knob(pct("age", 0.32, "Fresh bronze to last year's strings: how soon the shine is gone."));
    let mute = b.knob(pct("palm mute", 0.0, "The side of the hand on the bridge: from full ring to a chug. The mod wheel does it too."));
    let release = b.knob(secs("release", 0.14, 0.02, 2.0, "How the ring ends when a finger is lifted."));
    let scratch = b.knob(scratch_knob());

    let wheel = b.mod_wheel();
    let palm = b.max(mute, wheel);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);
    let from_low = b.offset(note, -52.0);
    let shorter = b.ratio(from_low, 1.0, 0.978);
    let decay = b.mul(decay, shorter);
    let choke = b.ratio(palm, 1.0, 0.06);
    let decay = b.mul(decay, choke);
    let dull = b.line(palm, 0.0, 0.42);
    let damping = b.add(age, dull);
    let damping = b.limit(damping, 0.0, 1.0);
    let blunt = b.scale(palm, -0.12);
    // A harder stroke also turns the pick up.
    let dig = b.offset(vel, -0.7);
    let dig = b.scale(dig, 0.18);
    let hard = b.sum(&[pick, blunt, dig]);
    let hard = b.limit(hard, 0.0, 0.92);
    let wander = b.line(dice, 1.0, 1.12);
    let point = b.mul(place, wander);
    let rough = b.line(scratch, 0.05, 0.6);
    let string = b.part(
        "string",
        "string",
        0,
        &[
            ("hz", hz),
            ("trig", stroke),
            ("velocity", vel),
            ("gate", gate),
            ("position", point),
            ("hardness", hard),
            ("noise", rough),
            ("decay", decay),
            ("damping", damping),
            ("release", release),
        ],
        &[("stiffness", 0.05), ("body", 0.0)],
    );
    let heard = b.instance1("pickup", &pickup(), &[string.first(), hz]);
    b.output("out", heard);
    b.build()
}

/// A magnetic pickup under the string: it misses the overtones that stand
/// still above it. (Its coil, which all strings share, is in the body.)
fn pickup() -> Arc<Patch> {
    let mut b = B::new("pickup");
    let (x, hz) = (b.input("string"), b.input("hz"));
    let electric = b.knob(pct("electric", 0.0, "From a microphone in front of the wood to the bare pickup of a solid body."));
    let place = b.konst(0.16);
    let time = b.div(place, hz);
    let back = b.part("way back", "delay", 0, &[("in", x), ("time", time)], &[]);
    let y = b.sub(x, back.first());
    let y = b.mix(x, y, electric);
    b.output("out", y);
    b.build()
}

/// Top, back and air of the instrument. It fades out as the pickup fades in.
fn body() -> Arc<Patch> {
    let mut b = B::new("body");
    let (l, r) = (b.input("left"), b.input("right"));
    let electric = b.knob(pct("electric", 0.0, "From a microphone in front of the wood to the bare pickup of a solid body."));
    let body = b.knob(pct("body", 0.5, "How strongly wood and air resonate."));
    let tone = b.knob(parts::db("tone", 0.0, -15.0, 9.0, "Dark to sparkling."));
    let wood = b.flip(electric);
    let wood = b.mul(wood, body);
    let air = b.scale(wood, 5.0);
    let top = b.scale(wood, 6.0);
    let box_ = b.scale(wood, -5.0);
    let grain = b.instance("grain", &parts::grain(600.0), &[l, r]);
    // The coil of a pickup rings a little above 3 kHz and hears nothing beyond.
    let coil = b.scale(electric, 3.0);
    let shine = b.scale(wood, 4.0);
    let presence = b.add(coil, shine);
    let end = b.ratio(electric, 20_000.0, 4200.0);
    let eq = b.part(
        "wood",
        "eq8",
        0,
        &[("left", grain[0]), ("right", grain[1]), ("gain 1", air), ("gain 2", top), ("gain 3", box_), ("gain 4", presence), ("high gain", tone), ("high cut", end)],
        &[
            ("low cut", 70.0),
            ("freq 1", 105.0),
            ("q 1", 2.2),
            ("freq 2", 205.0),
            ("q 2", 2.4),
            ("freq 3", 430.0),
            ("q 3", 1.0),
            ("freq 4", 3900.0),
            ("q 4", 0.7),
            ("high freq", 3200.0),
        ],
    );
    b.stereo_out(eq.out("left"), eq.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("campfire", &["acoustic", "strummed"], &[("strum", 0.035), ("pick", 0.68), ("body", 0.6), ("level", -1.0)]),
        p("fingers on nylon", &["acoustic", "soft"], &[("pick", 0.3), ("position", 0.24), ("age", 0.62), ("decay", 3.2), ("scratch", 0.12), ("strum", 0.03), ("tone", -3.0), ("body", 0.75), ("room", 0.28), ("level", 4.5)]),
        p("twelve in open air", &["acoustic", "twelve string", "bright"], &[("twelve string", 0.85), ("pick", 0.7), ("age", 0.18), ("strum", 0.045), ("width", 0.6), ("tone", 1.5), ("room", 0.25)]),
        p("two takes", &["acoustic", "wide"], &[("double", 0.95), ("width", 1.0), ("strum", 0.03), ("pick", 0.7), ("body", 0.35), ("room", 0.12), ("level", 1.5)]),
        p("clean single coil", &["electric", "clean"], &[("electric", 1.0), ("pick", 0.62), ("position", 0.12), ("age", 0.35), ("tone", 2.0), ("strum", 0.012), ("scratch", 0.12), ("decay", 7.0), ("width", 0.0), ("room", 0.1), ("level", -3.0)]),
        p("ready for the amp", &["electric", "dry", "mono"], &[("electric", 1.0), ("pick", 0.75), ("position", 0.09), ("decay", 9.0), ("strum", 0.006), ("scratch", 0.3), ("width", 0.0), ("room", 0.0), ("level", -1.5)]),
        p("chug", &["electric", "muted", "rhythmic"], &[("electric", 1.0), ("palm mute", 0.72), ("pick", 0.85), ("position", 0.07), ("strum", 0.0), ("level", 4.5), ("scratch", 0.4), ("width", 0.0), ("room", 0.0)]),
        p("muted arpeggio", &["muted", "pop"], &[("palm mute", 0.45), ("electric", 0.55), ("double", 0.7), ("width", 0.9), ("strum", 0.004), ("pick", 0.7), ("room", 0.22), ("tone", 2.0), ("level", -1.0)]),
        p("smoky archtop", &["electric", "jazz", "dark"], &[("electric", 0.75), ("pick", 0.35), ("position", 0.3), ("age", 0.6), ("tone", -8.0), ("body", 0.6), ("strum", 0.022), ("scratch", 0.08), ("width", 0.1)]),
        p("small and old", &["acoustic", "lofi", "folk"], &[("age", 0.8), ("decay", 1.8), ("body", 1.0), ("position", 0.1), ("pick", 0.5), ("tone", -4.0), ("strum", 0.05), ("room", 0.3), ("room size", 0.2), ("level", 5.5)]),
    ]
}
