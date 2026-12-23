//! strum: a guitar. Six or twelve strings, a body, a pickup, a palm, and a
//! pick that crosses the strings one after the other.
//!
//! Two instruments in one. At the factory settings it is the light one that
//! bands and amplifiers want. "wood", "aftersound", "wire", "open strings",
//! "slides" and "fingering" add what is only heard when a guitar sits alone
//! in a room. At zero none of them changes a single sample.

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
    let ring = b.instance("open strings", &open_strings(), &all);
    let body = b.instance("body", &body(), &ring);
    let room = b.instance("space", &parts::space(0.18, 0.4, 0.45), &body);
    let out = b.instance("output", &parts::output(-6.5), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Picking", View::Scope, &["pick", "position", "strum", "scratch", "dynamics"], Some("string/first/string"));
    b.section("Strings", View::Knobs, &["decay", "age", "aftersound", "wire", "palm mute", "release"], None);
    b.section("Doubling", View::Knobs, &["twelve string", "double", "width"], None);
    b.section("Body", View::Eq, &["electric", "body", "tone"], Some("body/wood"));
    b.section("Soundbox", View::Spectrum, &["wood", "box", "box size", "open strings", "tuning"], Some("body/soundbox/box"));
    b.section("Left hand", View::Knobs, &["slides", "slide time", "fingering", "vibrato", "vibrato rate", "vibrato delay"], None);
    b.section("Room", View::Space, &["room", "room size", "level"], Some("space/room"));
    b.build()
}

/// One fretted note: the string, perhaps its neighbour in the course or the
/// second guitarist, and what the pickup makes of them.
fn string() -> Arc<Patch> {
    let mut b = B::new("string");
    let dice = b.voice_random();
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let hand = b.instance("left hand", &left_hand(), &[vel]);
    let [note, stroke, tap, slip] = hand[..] else { unreachable!("four outputs") };
    let bend = b.instance1("vibrato", &parts::vibrato(0.0, 5.2, 0.35), &[]);
    let cents = b.scale(dice, 0.03);
    let note = b.sum(&[note, bend, cents]);
    let pick = b.instance1("pick", &pick(), &[stroke]);
    let twelve = b.knob(pct("twelve string", 0.0, "Adds the thin second string of every course: octaves below, unison on top."));
    let double = b.knob(pct("double", 0.0, "A second take by a second player: a little late, a little off, on the other side."));
    let width = b.knob(pct("width", 0.35, "Spreads the strings, and the two players if there are two."));

    let plucked = plucked();
    let first = b.instance1("first", &plucked, &[note, pick, vel, tap]);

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
    let second = b.instance1("second", &plucked, &[partner, stroke, quieter, tap]);
    let second = b.mul(second, level);

    // One player sits in the middle, two sit apart.
    let apart = b.mul(double, width);
    let near = b.line(apart, 1.0, 1.25);
    let far = b.line(apart, 1.0, 0.25);
    let (fl, fr) = (b.mul(first, near), b.mul(first, far));
    let (sl, sr) = (b.mul(second, far), b.mul(second, near));
    let scratch = b.instance1("scratch", &scratch(), &[pick, vel]);
    let skin = b.instance1("fingering", &fingering(), &[slip, vel]);
    let scratch = b.add(scratch, skin);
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
    let (trig, note) = (b.input("pluck"), b.voice_note());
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

/// Slide notes are not plucked: what the fingers on the neck do instead.
/// Outputs the note being fretted, the plucks that are left, how hard a finger
/// comes down, and how fast the hand moves.
fn left_hand() -> Arc<Patch> {
    let mut b = B::new("left hand");
    let vel = b.input("velocity");
    let (note, slide, trig) = (b.voice_note(), b.voice_slide(), b.voice_trigger());
    let how = b.knob(parts::choice(
        "slides",
        0,
        &["glide", "frets", "bends"],
        "What a slide note does. Glide: straight there. Frets: a step or two is hammered on or pulled off, further is a slide from fret to fret. Bends: the finger pushes the string up to the note.",
    ));
    let time = b.knob(secs("slide time", 0.12, 0.03, 0.6, "How long the hand takes for a slide along the frets, or the finger for a bend."));
    let hand = b.part("fingers", "fingers", 0, &[("note", note), ("slide", slide), ("trig", trig), ("velocity", vel), ("how", how), ("time", time)], &[]);
    for out in ["note", "pluck", "tap", "speed"] {
        b.output(out, hand.out(out));
    }
    b.build()
}

/// Skin on wound strings: a squeak while the hand moves, a small tick when a
/// finger is lifted.
fn fingering() -> Arc<Patch> {
    let mut b = B::new("fingering");
    let (speed, vel) = (b.input("speed"), b.input("velocity"));
    let (note, gate) = (b.voice_note(), b.voice_gate());
    let amount = b.knob(pct("fingering", 0.0, "The left hand itself: squeaks on wound strings, fingers leaving the frets."));
    // Only the lower four strings are wound; the plain ones hardly squeak.
    let plain = b.konst(58.5);
    let wound = b.gt(plain, note);
    let wound = b.line(wound, 0.12, 1.0);
    let much = b.mul(amount, wound);
    let noise = b.part("skin", "noise", 0, &[], &[]);
    let hz = b.ratio(speed, 900.0, 3600.0);
    let squeak = b.part("squeak", "svf", 0, &[("in", noise.out("white")), ("cutoff", hz)], &[("resonance", 0.72)]);
    let loud = b.mul(speed, much);
    let squeak = b.mul(squeak.out("band"), loud);
    let squeak = b.scale(squeak, 0.10);
    let up = b.flip(gate);
    let level = b.mul(vel, much);
    let level = b.scale(level, 0.045);
    let lift = b.part("lift", "click", 0, &[("trig", up), ("level", level)], &[("tone", 1500.0), ("length", 0.02), ("noise", 0.6)]);
    let y = b.add(squeak, lift.first());
    b.output("out", y);
    b.build()
}

/// Strings nobody plays. They ring along with whatever shares an overtone
/// with them: the reason why open tunings sound larger than they are.
fn open_strings() -> Arc<Patch> {
    let mut b = B::new("open strings");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct("open strings", 0.0, "How much the strings nobody plays ring along."));
    let tuning = b.knob(parts::choice(
        "tuning",
        0,
        &["standard", "drop D", "open G", "open D", "D A D G A D"],
        "What the open strings are tuned to: E A D G B E, D A D G B E, D G D G B D, D A D F# A D or D A D G A D.",
    ));
    let zero = b.konst(0.0);
    let on = b.gt(amount, zero);
    let both = b.add(l, r);
    let both = b.mul(both, on);
    let mut sides = [Vec::new(), Vec::new()];
    for (k, notes) in [
        [40.0, 38.0, 38.0, 38.0, 38.0],
        [45.0, 45.0, 43.0, 45.0, 45.0],
        [50.0, 50.0, 50.0, 50.0, 50.0],
        [55.0, 55.0, 55.0, 54.0, 55.0],
        [59.0, 59.0, 59.0, 57.0, 57.0],
        [64.0, 64.0, 62.0, 62.0, 62.0],
    ]
    .iter()
    .enumerate()
    {
        let hz = b.pick(tuning, &notes.map(|n: f32| 440.0 * ((n - 69.0) / 12.0).exp2()));
        let string = b.part(&format!("string {}", 6 - k), "comb", 0, &[("in", both), ("freq", hz)], &[("feedback", 0.988), ("damp", 0.35)]);
        sides[k % 2].push(string.out("tap"));
    }
    let gain = b.scale(amount, 0.022);
    let mut heard = Vec::new();
    for (name, strings) in ["left", "right"].iter().zip(&sides) {
        let sum = b.sum(strings);
        let clear = b.part(&format!("no mud {name}"), "eqband", 3, &[("in", sum)], &[("freq", 90.0)]);
        heard.push(b.mul(clear.first(), gain));
    }
    let (cl, cr) = (b.scale(heard[1], 0.4), b.scale(heard[0], 0.4));
    let (sl, sr) = (b.add(heard[0], cl), b.add(heard[1], cr));
    let (l, r) = (b.add(l, sl), b.add(r, sr));
    b.stereo_out(l, r);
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
    let (note, stroke, vel, tap) = (b.input("note"), b.input("stroke"), b.input("velocity"), b.input("tap"));
    let (gate, dice) = (b.voice_gate(), b.voice_random());
    let pick = b.knob(pct("pick", 0.6, "What touches the string: thumb, fingertip, nail, thin plectrum."));
    let place = b.knob(ParamSpec::new("position", 0.17, 0.04, 0.5).unit(Unit::Percent).doc("Where it is plucked: twangy at the bridge, round over the sound hole, hollow at 50 %."));
    let decay = b.knob(secs("decay", 4.5, 0.4, 14.0, "How long an open string rings."));
    let age = b.knob(pct("age", 0.32, "Fresh bronze to last year's strings: how soon the shine is gone."));
    let mute = b.knob(pct("palm mute", 0.0, "The side of the hand on the bridge: from full ring to a chug. The mod wheel does it too."));
    let after = b.knob(pct("aftersound", 0.0, "The string swings two ways at once: up and down, loud and soon used up, and side to side, quiet and long. Together they bloom, beat and sing on."));
    let wire = b.knob(pct("wire", 0.0, "The stiffness of real steel: overtones a little sharp, the lowest strings most of all."));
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
    // What goes into the wood is gone from the string.
    let spent = b.line(after, 1.0, 0.6);
    let first = b.mul(decay, spent);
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
    // A finger coming down on a fret strikes the string there, from the other
    // end and with flesh instead of a pick.
    let zero = b.konst(0.0);
    let tapped = b.gt(tap, zero);
    let stroke = b.max(stroke, tapped);
    let (nut, flesh, clean) = (b.konst(0.06), b.konst(0.34), b.konst(0.08));
    let point = b.select(tapped, nut, point);
    let hard = b.select(tapped, flesh, hard);
    let rough = b.select(tapped, clean, rough);
    let softer = b.scale(tap, 0.55);
    let force = b.select(tapped, softer, vel);
    // Thick strings are stiffer: 1 on the low E, a seventh of it on the high.
    let thin = b.scale(from_low, 1.0 / 24.0);
    let thin = b.offset(thin, 0.5);
    let thin = b.limit(thin, 0.0, 1.2);
    let steel = b.ratio(thin, 0.88, 0.13);
    let steel = b.offset(steel, -0.05);
    let steel = b.mul(steel, wire);
    let stiff = b.offset(steel, 0.05);
    let common = [
        ("velocity", force),
        ("gate", gate),
        ("position", point),
        ("hardness", hard),
        ("noise", rough),
        ("damping", damping),
        ("release", release),
        ("stiffness", stiff),
    ];
    let body = [("body", 0.0)];
    let string = b.part("string", "string", 0, &[&common[..], &[("hz", hz), ("trig", stroke), ("decay", first)]].concat(), &body);
    // Side to side: hardly any pull on the bridge, so it lasts, and as the
    // bridge is stiffer that way the pitch is a hair higher.
    let used = b.gt(after, zero);
    let push = b.mul(stroke, used);
    let sharp = b.line(dice, 1.000_6, 1.000_25);
    let beside = b.mul(hz, sharp);
    let longer = b.scale(decay, 1.35);
    let side = b.part("side to side", "string", 0, &[&common[..], &[("hz", beside), ("trig", push), ("decay", longer)]].concat(), &body);
    let quiet = b.scale(after, 0.36);
    let side = b.mul(side.first(), quiet);
    let y = b.add(string.first(), side);
    let heard = b.instance1("pickup", &pickup(), &[y, hz]);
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
    let wood = b.instance("soundbox", &soundbox(), &[l, r, eq.out("left"), eq.out("right")]);
    b.stereo_out(wood[0], wood[1]);
    b.build()
}

/// A real box instead of an equaliser that hints at one: 48 resonances, most
/// of them too close together to have a name. The strings reach the ear
/// through it, so every note has its own colour and length.
fn soundbox() -> Arc<Patch> {
    let mut b = B::new("soundbox");
    let (l, r) = (b.input("bridge left"), b.input("bridge right"));
    let (el, er) = (b.input("left"), b.input("right"));
    let wood = b.knob(pct("wood", 0.0, "From strings with a hint of guitar around them to the whole instrument: every note coloured by the box it shakes."));
    let model = b.knob(parts::choice("box", 0, &["dreadnought", "parlour", "banjo", "cone"], "What the strings are stretched over: a big flat-top, a small old guitar, a banjo's skin, or a metal cone."));
    let size = b.knob(ParamSpec::new("box size", 1.0, 0.7, 1.4).log().unit(Unit::Ratio).doc("Larger boxes speak lower."));
    let tone = b.knob(parts::db("tone", 0.0, -15.0, 9.0, "Dark to sparkling."));
    let zero = b.konst(0.0);
    let on = b.gt(wood, zero);
    let both = b.add(l, r);
    let both = b.mul(both, on);
    let force = b.scale(both, 0.5);
    let boxed = b.part("box", "soundbox", 0, &[("in", force), ("model", model), ("size", size)], &[("width", 0.55)]);
    // The strings themselves are heard too, from their place on the neck, and
    // only the top of them: that is where the pick is.
    let gain = b.konst(2.4);
    let mut out = Vec::new();
    for (name, plain, string, eq) in [("left", boxed.out("left"), l, el), ("right", boxed.out("right"), r, er)] {
        let air = b.part(&format!("string itself {name}"), "eqband", 3, &[("in", string)], &[("freq", 3200.0)]);
        let air = b.scale(air.first(), 0.3);
        let y = b.add(plain, air);
        let y = b.mul(y, gain);
        let y = b.part(&format!("tone {name}"), "eqband", 2, &[("in", y), ("gain", tone)], &[("freq", 3200.0)]);
        out.push(b.mix(eq, y.first(), wood));
    }
    b.stereo_out(out[0], out[1]);
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    // A note that begins as another ends is played on the same string.
    let ring = VoiceMode { legato: true, ..VoiceMode::poly(10) };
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
        p("porch dreadnought", &["acoustic", "steel", "solo"], &[("wood", 1.0), ("aftersound", 0.7), ("wire", 1.0), ("open strings", 0.35), ("slides", 1.0), ("fingering", 0.35), ("pick", 0.78), ("position", 0.15), ("age", 0.1), ("decay", 6.5), ("release", 0.09), ("strum", 0.016), ("scratch", 0.3), ("room", 0.14), ("tone", -0.5)]).voice(ring),
        p("bare fingertips", &["acoustic", "steel", "fingerpicked", "soft"], &[("wood", 1.0), ("aftersound", 0.8), ("wire", 1.0), ("open strings", 0.45), ("slides", 1.0), ("fingering", 0.45), ("pick", 0.72), ("position", 0.2), ("age", 0.12), ("decay", 7.0), ("release", 0.1), ("strum", 0.02), ("scratch", 0.18), ("room", 0.18), ("level", -1.5), ("tone", 1.0)]).voice(ring),
        p("attic parlour", &["acoustic", "folk", "blues", "old"], &[("wood", 1.0), ("box", 1.0), ("aftersound", 0.5), ("wire", 0.8), ("open strings", 0.3), ("slides", 1.0), ("fingering", 0.4), ("pick", 0.72), ("position", 0.12), ("age", 0.4), ("decay", 3.4), ("release", 0.07), ("strum", 0.02), ("scratch", 0.35), ("room", 0.16), ("room size", 0.25), ("level", -3.5)]).voice(ring),
        p("five strings and a skin", &["banjo", "bright", "folk"], &[("wood", 1.0), ("box", 2.0), ("aftersound", 0.25), ("wire", 0.5), ("open strings", 0.25), ("tuning", 2.0), ("slides", 1.0), ("fingering", 0.1), ("pick", 0.78), ("position", 0.08), ("age", 0.18), ("decay", 1.5), ("release", 0.06), ("strum", 0.018), ("scratch", 0.3), ("width", 0.1), ("room", 0.12), ("room size", 0.25), ("level", -6.5)]).voice(ring),
        p("eight small strings", &["mandolin", "bright", "folk"], &[("wood", 1.0), ("box", 1.0), ("box size", 0.72), ("twelve string", 0.9), ("aftersound", 0.2), ("wire", 0.6), ("slides", 1.0), ("pick", 0.72), ("position", 0.11), ("age", 0.2), ("decay", 2.0), ("release", 0.06), ("strum", 0.014), ("scratch", 0.35), ("width", 0.2), ("room", 0.15)]).voice(ring),
        p("dust and chrome", &["electric", "twang", "dry", "mono"], &[("electric", 1.0), ("aftersound", 0.4), ("wire", 0.8), ("slides", 2.0), ("slide time", 0.11), ("fingering", 0.15), ("pick", 0.72), ("position", 0.07), ("age", 0.2), ("decay", 8.0), ("release", 0.08), ("strum", 0.012), ("scratch", 0.25), ("width", 0.0), ("room", 0.0), ("level", -3.5)]).voice(ring),
        p("small and old", &["acoustic", "lofi", "folk"], &[("age", 0.8), ("decay", 1.8), ("body", 1.0), ("position", 0.1), ("pick", 0.5), ("tone", -4.0), ("strum", 0.05), ("room", 0.3), ("room size", 0.2), ("level", 5.5)]),
    ]
}
