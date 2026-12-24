//! contrabass: a double bass and nothing else. Two fingers pull a heavy
//! string sideways and let it snap back; everything after that is wood.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, Unit, View, VoiceMode};

use super::parts::{self, B, Craft, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "contrabass", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("contrabass");
    b.meta("bass", "A double bass, plucked: a heavy string that gives way, a fingerboard it leans on, and a big box of thin wood around it.", 0.06);
    // A finger leaves one string while the next one is already on its way.
    b.voice_mode(VoiceMode { legato: true, ..VoiceMode::poly(3) });

    let string = b.instance("string", &string(), &[]);
    let (all, knock) = (b.voice_sum(string[0]), b.voice_sum(string[1]));
    let (all, knock) = (b.label(all, "all strings"), b.label(knock, "all knocks"));
    let box_ = b.instance("body", &body(), &[all, knock]);
    let even = b.instance("evenness", &evenness(), &box_);
    let room = b.instance("space", &parts::space(0.12, 0.35, 0.6), &even);
    let out = b.instance("output", &parts::output(-1.0), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Right hand", View::Scope, &["pull", "flesh", "position", "skin", "dynamics"], Some("string/string"));
    b.section("String", View::Knobs, &["decay", "gut", "aftersound", "tug", "release"], None);
    b.section("Fingerboard", View::Knobs, &["growl", "slap", "slides", "slide time", "vibrato", "vibrato rate", "vibrato delay"], None);
    b.section("Body", View::Spectrum, &["wood", "size", "thump", "bottom", "definition"], Some("body/box"));
    b.section("Mix", View::Space, &["evenness", "room", "room size", "level"], Some("space/room"));
    b.build()
}

/// One note: outputs the pull on the bridge and the knocks on the wood.
fn string() -> Arc<Patch> {
    let mut b = B::new("string");
    let (gate, dice) = (b.voice_gate(), b.voice_random());
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let hand = b.instance("left hand", &left_hand(), &[vel]);
    let [note, stroke, tap] = hand[..] else { unreachable!("three outputs") };
    let zero = b.konst(0.0);

    let pull = b.knob(pct("pull", 0.5, "How far the string is dragged before it gets away: a stroke, or the whole arm."));
    let flesh = b.knob(pct("flesh", 0.62, "The side of a finger, soft and wide, or only its tip."));
    let place = b.knob(ParamSpec::new("position", 0.19, 0.05, 0.5).unit(Unit::Percent).doc("Nasal near the bridge; bass players pluck over the end of the fingerboard, at a fifth or more."));
    let skin = b.knob(pct("skin", 0.3, "Skin on a wound string, just before it speaks."));
    let decay = b.knob(secs("decay", 7.0, 0.3, 14.0, "How long an open string sounds. Higher notes are shorter."));
    let gut = b.knob(pct("gut", 0.62, "Steel sings, gut thuds: how soon the overtones are gone."));
    let after = b.knob(pct("aftersound", 0.6, "The string swings two ways at once: towards the bridge, loud and soon used up, and across it, quiet and long. Together they bloom, beat and sing on."));
    let tug = b.knob(ParamSpec::new("tug", 0.28, 0.0, 1.0).unit(Unit::Semitones).doc("A string pulled hard is a tighter string: how far above its pitch it starts before it settles."));
    let release = b.knob(secs("release", 0.09, 0.02, 1.0, "How the note ends when the finger is lifted."));

    // Tension grows with the square of the swing.
    let settle = b.part("settle", "ahd", 0, &[("trig", stroke)], &[("attack", 0.0), ("hold", 0.0), ("decay", 0.22), ("curve", 0.7)]);
    let force = b.square(vel);
    let tight = b.line(pull, 0.6, 1.4);
    let force = b.mul(force, tight);
    let above = b.mul(settle.first(), force);
    let above = b.mul(above, tug);
    let bend = b.instance1("vibrato", &parts::vibrato(0.06, 4.6, 0.25), &[]);
    // There are no frets: no two notes are stopped at quite the same place.
    let cents = b.offset(dice, -0.5);
    let cents = b.scale(cents, 0.09);
    let note = b.sum(&[note, above, bend, cents]);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);

    let from_low = b.offset(note, -33.0);
    let shorter = b.ratio(from_low, 1.0, 0.972);
    let uneven = b.line(dice, 1.1, 0.9);
    let decay = b.mul(decay, shorter);
    let decay = b.mul(decay, uneven);
    let spent = b.line(after, 1.0, 0.55);
    let first = b.mul(decay, spent);
    let wander = b.line(dice, 0.9, 1.15);
    let point = b.mul(place, wander);
    let tip = b.line(flesh, 0.55, 0.0);
    let dig = b.offset(vel, -0.7);
    let dig = b.scale(dig, 0.35);
    let more = b.line(pull, -0.08, 0.08);
    let hard = b.sum(&[tip, dig, more]);
    let hard = b.limit(hard, 0.0, 0.8);
    // A finger of the left hand can sound the string, too.
    let tapped = b.gt(tap, zero);
    let struck = b.max(stroke, tapped);
    let (nut, blunt) = (b.konst(0.06), b.konst(0.2));
    let point = b.select(tapped, nut, point);
    let hard = b.select(tapped, blunt, hard);
    let softer = b.scale(tap, 0.6);
    let touch = b.select(tapped, softer, vel);
    let rough = b.scale(skin, 0.35);
    let common = [("velocity", touch), ("gate", gate), ("position", point), ("hardness", hard), ("noise", rough), ("damping", gut), ("release", release)];
    let fixed = [("body", 0.0), ("stiffness", 0.035)];
    let string = b.part("string", "string", 0, &[&common[..], &[("hz", hz), ("trig", struck), ("decay", first)]].concat(), &fixed);
    let used = b.gt(after, zero);
    let push = b.mul(struck, used);
    let sharp = b.line(dice, 1.000_9, 1.000_4);
    let beside = b.mul(hz, sharp);
    let longer = b.scale(decay, 1.7);
    let side = b.part("across", "string", 0, &[&common[..], &[("hz", beside), ("trig", push), ("decay", longer)]].concat(), &fixed);
    let quiet = b.scale(after, 0.42);
    let side = b.mul(side.first(), quiet);
    let both = b.add(string.first(), side);
    let sung = b.instance1("fingerboard", &fingerboard(), &[both, hz]);
    let knocks = b.instance1("knocks", &knocks(), &[vel, stroke, pull, skin]);
    b.output("bridge", sung);
    b.output("knocks", knocks);
    b.build()
}

/// Slide notes are not plucked again: hammered on, or slid up the neck.
fn left_hand() -> Arc<Patch> {
    let mut b = B::new("left hand");
    let vel = b.input("velocity");
    let (note, slide, trig) = (b.voice_note(), b.voice_slide(), b.voice_trigger());
    let how = b.knob(parts::choice("slides", 1, &["glide", "fingers", "smear"], "What a slide note does. Fingers: a step or two is hammered on or pulled off, further is a run along the neck. Smear: one finger slides all the way."));
    let time = b.knob(secs("slide time", 0.09, 0.03, 0.6, "How long the hand takes along the neck."));
    let hand = b.part("fingers", "fingers", 0, &[("note", note), ("slide", slide), ("trig", trig), ("velocity", vel), ("how", how), ("time", time)], &[]);
    for out in ["note", "pluck", "tap"] {
        b.output(out, hand.out(out));
    }
    b.build()
}

/// No frets: while the string swings wide it leans on the wood and buzzes.
/// The buzz follows the swing, so loud notes growl and then clear up.
fn fingerboard() -> Arc<Patch> {
    let mut b = B::new("fingerboard");
    let (x, hz) = (b.input("string"), b.input("hz"));
    let growl = b.knob(pct("growl", 0.35, "The string leaning on the fingerboard: loud notes growl, then clear up."));
    // One side of the swing is in the way.
    let near = b.scale(x, 4.5);
    let near = b.offset(near, -0.35);
    let zero = b.konst(0.0);
    let touch = b.max(near, zero);
    let touch = b.tanh(touch);
    let low = b.scale(hz, 4.0);
    let low = b.limit(low, 160.0, 900.0);
    let buzz = b.part("buzz", "svf", 0, &[("in", touch), ("cutoff", low)], &[("resonance", 0.3)]);
    let much = b.scale(growl, 0.35);
    let y = b.mul(buzz.out("band"), much);
    let y = b.add(x, y);
    b.output("out", y);
    b.build()
}

/// What is heard of the hands: skin leaving the string, the pull going
/// through the box, and on hard notes the string hitting the fingerboard.
fn knocks() -> Arc<Patch> {
    let mut b = B::new("knocks");
    let (vel, trig, pull, skin) = (b.input("velocity"), b.input("pluck"), b.input("pull"), b.input("skin"));
    let slap = b.knob(pct("slap", 0.08, "The string snapping back onto the fingerboard, on hard notes above all."));
    let thump = b.knob(pct("thump", 0.45, "The pull of the fingers going straight through the box."));
    let hard = b.square(vel);
    let arm = b.line(pull, 0.6, 1.4);
    let push = b.mul(hard, arm);
    let push = b.mul(push, thump);
    let push = b.scale(push, 0.5);
    let thud = b.part("thud", "click", 0, &[("trig", trig), ("level", push)], &[("tone", 95.0), ("length", 0.05), ("noise", 0.12)]);
    let rub = b.mul(vel, skin);
    let rub = b.scale(rub, 0.10);
    let rub = b.part("rub", "click", 0, &[("trig", trig), ("level", rub)], &[("tone", 900.0), ("length", 0.018), ("noise", 0.9)]);
    let snap = b.mul(hard, slap);
    let snap = b.scale(snap, 0.9);
    let snap = b.part("snap", "click", 0, &[("trig", trig), ("level", snap)], &[("tone", 1250.0), ("length", 0.02), ("noise", 0.5)]);
    let y = b.sum(&[thud.first(), rub.first(), snap.first()]);
    b.output("out", y);
    b.build()
}

/// The box: 48 resonances, the lowest of them the air inside. Below it the
/// string has to speak for itself, as it does to a microphone at the bridge.
fn body() -> Arc<Patch> {
    let mut b = B::new("body");
    let (bridge, knocks) = (b.input("bridge"), b.input("knocks"));
    let wood = b.knob(pct("wood", 0.7, "From a pickup under the bridge to a microphone in front of the whole instrument."));
    let size = b.knob(ParamSpec::new("size", 1.0, 0.75, 1.3).log().unit(Unit::Ratio).doc("A smaller or a larger box."));
    let bottom = b.knob(parts::db("bottom", 0.0, -9.0, 9.0, "The weight below 90 Hz."));
    let clear = b.knob(parts::db("definition", 0.0, -15.0, 12.0, "Fingers and overtones above 700 Hz: what small speakers need."));
    let force = b.add(bridge, knocks);
    let model = b.konst(4.0);
    let boxed = b.part("box", "soundbox", 0, &[("in", force), ("model", model), ("size", size)], &[("width", 0.35)]);
    let hint = b.scale(knocks, 0.25);
    let close = b.add(bridge, hint);
    // What a pickup hears has no shine to speak of.
    let close = b.part("bridge", "svf", 0, &[("in", close)], &[("cutoff", 800.0), ("resonance", 0.0)]);
    let close = close.out("low");
    let (near, far) = (b.line(wood, 1.5, 0.95), b.line(wood, 0.0, 1.0));
    let close = b.mul(close, near);
    let mut sides = Vec::new();
    for side in ["left", "right"] {
        let y = b.mul(boxed.out(side), far);
        sides.push(b.add(close, y));
    }
    let eq = b.part(
        "tone",
        "eq8",
        0,
        &[("left", sides[0]), ("right", sides[1]), ("low gain", bottom), ("high gain", clear)],
        &[("low cut", 30.0), ("low freq", 90.0), ("high freq", 700.0)],
    );
    b.stereo_out(eq.out("left"), eq.out("right"));
    b.build()
}

/// A slow compressor: it lets the pluck through and holds up the tail.
fn evenness() -> Arc<Patch> {
    let mut b = B::new("evenness");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct("evenness", 0.3, "Compression: lets the pluck through and brings up the tail."));
    let threshold = b.line(amount, -4.0, -28.0);
    let makeup = b.line(amount, 0.0, 8.0);
    let c = b.part("compressor", "comp", 0, &[("left", l), ("right", r), ("threshold", threshold), ("makeup", makeup)], &[("ratio", 2.5), ("attack", 0.022), ("release", 0.22), ("rms", 0.4)]);
    // A preamp that rounds off what still got past.
    for side in ["left", "right"] {
        let hot = b.scale(c.out(side), 1.25);
        let round = b.tanh(hot);
        let y = b.scale(round, 0.8);
        b.output(side, y);
    }
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("corner of the stage", &["acoustic", "jazz", "walking"], &[]),
        p("up on two fingers", &["acoustic", "ska", "swing", "lively"], &[("pull", 0.75), ("flesh", 0.5), ("growl", 0.45), ("slap", 0.18), ("skin", 0.45), ("decay", 5.5), ("gut", 0.52), ("definition", 4.5), ("evenness", 0.45), ("room", 0.08)]),
        p("gut and candle wax", &["acoustic", "old", "dark"], &[("gut", 0.88), ("flesh", 0.8), ("decay", 3.2), ("aftersound", 0.35), ("tug", 0.4), ("thump", 0.65), ("wood", 0.9), ("room", 0.2)]),
        p("late set ballad", &["acoustic", "singing", "slow"], &[("gut", 0.35), ("decay", 12.0), ("aftersound", 0.85), ("growl", 0.55), ("vibrato", 0.25), ("pull", 0.35), ("release", 0.16), ("room", 0.22)]),
        p("slapping the barn door", &["acoustic", "slap", "rockabilly"], &[("slap", 0.85), ("pull", 0.9), ("thump", 0.7), ("flesh", 0.4), ("decay", 3.5), ("dynamics", 1.2), ("definition", 3.0), ("position", 0.24)]),
        p("pickup and a small amp", &["acoustic", "dry", "even"], &[("wood", 0.12), ("skin", 0.15), ("evenness", 0.65), ("aftersound", 0.75), ("decay", 9.0), ("room", 0.0)]),
    ]
}
