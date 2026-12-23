//! mallets: bars of wood and metal over tubes, with a motor, a roll and a bow.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, Unit, View, VoiceMode};

use super::parts::{self, B, Craft, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "mallets", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("mallets");
    b.meta("mallets", "Marimba, kalimba, vibraphone, glockenspiel and all the bars in between, struck, rolled or bowed.", 0.48);
    b.voice_mode(VoiceMode::poly(16));

    let bar = b.instance("bar", &bar(), &[]);
    let all = b.collect(&bar);
    let tubes = b.instance("tubes", &tubes(), &all);
    let motor = b.instance("motor", &motor(), &tubes);
    let room = b.instance("space", &parts::space(0.25, 0.5, 0.4), &motor);
    let out = b.instance("output", &parts::output(-9.0), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Bars", View::Spectrum, &["material", "decay", "damping", "release"], Some("bar/bar"));
    b.section("Mallet", View::Knobs, &["mallet", "position", "wood", "dynamics"], None);
    b.section("Playing", View::Knobs, &["roll", "roll speed", "bow", "rattle"], None);
    b.section("Tubes and motor", View::Scope, &["tubes", "motor", "motor speed", "width"], Some("motor/fans"));
    b.section("Room", View::Space, &["room", "room size", "level"], Some("space/room"));
    b.build()
}

/// One bar and everything that can set it ringing.
fn bar() -> Arc<Patch> {
    let mut b = B::new("bar");
    let (note, gate, dice) = (b.voice_note(), b.voice_gate(), b.voice_random());
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let material = b.knob(ParamSpec::new("material", 0.0, 0.0, 3.0).doc("0 rosewood marimba, 1 kalimba tines, 2 vibraphone aluminium, 3 glockenspiel steel; alloys in between."));
    let mallet = b.knob(pct("mallet", 0.45, "Wrapped in yarn, bare rubber, plastic, brass."));
    let place = b.knob(pct("position", 0.25, "Struck off the edge with all its overtones, or dead centre."));
    let wood = b.knob(pct("wood", 0.3, "The knock of the mallet itself."));
    let decay = b.knob(secs("decay", 1.6, 0.15, 20.0, "How long middle C rings; low bars longer, high bars shorter."));
    let damping = b.knob(pct("damping", 0.3, "How much sooner the overtones die than the note itself."));
    let release = b.knob(secs("release", 1.0, 0.04, 8.0, "How long a bar rings on after the key is released: the damper pedal."));
    let bow = b.knob(pct("bow", 0.0, "Draws a cello bow over the edge of the bar while the key is held."));
    let rattle = b.knob(pct("rattle", 0.0, "A membrane or bottle caps buzzing along, as on African instruments."));
    let width = b.knob(pct("width", 0.55, "Low bars left, high bars right, overtones around them."));

    let strike = b.instance1("roll", &roll(), &[]);
    let cents = b.scale(dice, 0.012);
    let note = b.add(note, cents);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);
    let from_middle = b.offset(note, -60.0);
    let shorter = b.ratio(from_middle, 1.0, 0.968);
    let decay = b.mul(decay, shorter);
    let decay = b.limit(decay, 0.05, 30.0);
    // Yarn packs together on a hard blow; no two blows are alike.
    let tip = b.line(mallet, 0.1, 1.0);
    let packed = b.offset(vel, -0.6);
    let packed = b.scale(packed, 0.45);
    let uneven = b.scale(dice, 0.03);
    let hard = b.sum(&[tip, packed, uneven]);
    let hard = b.limit(hard, 0.0, 1.0);
    let struck = b.scale(bow, 0.85);
    let struck = b.flip(struck);
    let blow = b.mul(vel, struck);
    let hair = b.instance1("bow", &bow_on_edge(), &[hz, vel, bow]);
    let bar = b.part(
        "bar",
        "modal",
        0,
        &[
            ("hz", hz),
            ("trig", strike),
            ("velocity", blow),
            ("gate", gate),
            ("in", hair),
            ("model", material),
            ("position", place),
            ("hardness", hard),
            ("decay", decay),
            ("damping", damping),
            ("release", release),
            ("width", width),
        ],
        &[],
    );
    let knock = b.mul(blow, wood);
    let knock = b.scale(knock, 0.12);
    let tone = b.ratio(mallet, 350.0, 2600.0);
    let knock = b.part("knock", "click", 0, &[("trig", strike), ("level", knock), ("tone", tone)], &[("length", 0.018), ("noise", 0.45)]);
    let gain = b.instance1("key balance", &parts::key_gain(-0.5, 1.0), &[]);
    let mut out = Vec::new();
    for side in ["left", "right"] {
        let x = bar.out(side);
        // Only swings beyond the gap make the membrane speak.
        let full = b.scale(x, 9.0);
        let bent = b.abs(full);
        let bent = b.tanh(bent);
        let buzz = b.part(&format!("membrane {side}"), "svf", 0, &[("in", bent)], &[("cutoff", 1700.0), ("resonance", 0.4)]);
        let buzz = b.mul(buzz.out("high"), rattle);
        let buzz = b.scale(buzz, 0.25);
        let y = b.sum(&[x, buzz, knock.first()]);
        out.push(b.mul(y, gain));
    }
    let seat = b.instance("seat", &parts::seat(true), &[out[0], out[1], width]);
    b.stereo_out(seat[0], seat[1]);
    b.build()
}

/// One stroke per key, or two hands rolling for as long as it is held.
fn roll() -> Arc<Patch> {
    let mut b = B::new("roll");
    let (trig, gate) = (b.voice_trigger(), b.voice_gate());
    let on = b.knob(parts::switch("roll", false, "Two mallets keep striking while a key is held, the only way a marimba can hold a note."));
    let speed = b.knob(ParamSpec::new("roll speed", 11.0, 3.0, 22.0).unit(Unit::Hz).doc("Strokes per second."));
    let hands = b.part("hands", "pulse.train", 0, &[("hz", speed), ("reset", trig)], &[("jitter", 0.12)]);
    let more = b.mul(hands.out("trig"), gate);
    let more = b.mul(more, on);
    let strokes = b.max(trig, more);
    b.output("strokes", strokes);
    b.build()
}

/// Rosin noise, tuned to the bar so that it finds the note at once.
fn bow_on_edge() -> Arc<Patch> {
    let mut b = B::new("bow");
    let (hz, vel, amount) = (b.input("hz"), b.input("velocity"), b.input("amount"));
    let (trig, gate) = (b.voice_trigger(), b.voice_gate());
    let arm = b.part("arm", "adsr", 0, &[("gate", gate), ("trig", trig)], &[("attack", 0.45), ("decay", 1.0), ("sustain", 0.9), ("release", 0.35), ("curve", 0.3)]);
    let hair = b.part("hair", "noise", 0, &[], &[]);
    let near = b.part("grip", "svf", 0, &[("in", hair.out("white")), ("cutoff", hz)], &[("resonance", 0.93)]);
    let speed = b.mul(arm.first(), vel);
    let speed = b.mul(speed, amount);
    let y = b.mul(near.out("band"), speed);
    let y = b.scale(y, 1.3);
    b.output("out", y);
    b.build()
}

/// Resonator tubes under the bars strengthen the fundamentals.
fn tubes() -> Arc<Patch> {
    let mut b = B::new("tubes");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct("tubes", 0.4, "Resonators below the bars: dry bars or a deep, warm bloom."));
    let warm = b.line(amount, -5.0, 6.0);
    let hollow = b.scale(amount, 3.0);
    let top = b.line(amount, 3.0, -4.0);
    let grain = b.instance("grain", &parts::grain(420.0), &[l, r]);
    let eq = b.part(
        "air",
        "eq8",
        0,
        &[("left", grain[0]), ("right", grain[1]), ("low gain", warm), ("gain 1", hollow), ("high gain", top)],
        &[("low cut", 45.0), ("low freq", 210.0), ("freq 1", 480.0), ("q 1", 1.0), ("high freq", 3000.0)],
    );
    b.stereo_out(eq.out("left"), eq.out("right"));
    b.build()
}

/// Fans turning in the mouths of the tubes. The mod wheel opens them.
fn motor() -> Arc<Patch> {
    let mut b = B::new("motor");
    let (l, r) = (b.input("left"), b.input("right"));
    let depth = b.knob(pct("motor", 0.0, "Turning fans open and close the tubes: the vibraphone's tremolo. The mod wheel adds more."));
    let speed = b.knob(ParamSpec::new("motor speed", 4.6, 0.4, 10.0).log().unit(Unit::Hz).doc("How fast the fans turn."));
    let wheel = b.mod_wheel();
    let depth = b.add(depth, wheel);
    let depth = b.limit(depth, 0.0, 1.0);
    let depth = b.scale(depth, 0.85);
    let fans = b.part("fans", "tremolo", 0, &[("left", l), ("right", r), ("rate", speed), ("depth", depth)], &[("shape", 0.0), ("phase", 0.25)]);
    b.stereo_out(fans.out("left"), fans.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("rosewood", &["marimba", "warm"], &[("mallet", 0.36), ("tubes", 0.55), ("room", 0.3), ("level", -1.5)]),
        p("rainforest roll", &["marimba", "rolled"], &[("roll", 1.0), ("mallet", 0.18), ("tubes", 0.7), ("dynamics", 0.7), ("room", 0.4), ("room size", 0.7), ("level", -10.5)]),
        p("thumbs and tines", &["kalimba", "intimate"], &[("material", 1.0), ("mallet", 0.55), ("decay", 2.4), ("rattle", 0.25), ("wood", 0.5), ("tubes", 0.6), ("room", 0.15), ("room size", 0.25), ("level", -1.5)]),
        p("blue lounge", &["vibraphone", "jazz"], &[("material", 2.0), ("decay", 7.0), ("release", 0.6), ("mallet", 0.4), ("motor", 0.6), ("tubes", 0.45), ("room", 0.35), ("level", -3.0)]),
        p("bowed metal", &["bowed", "ambient", "cinematic"], &[("material", 2.0), ("bow", 1.0), ("decay", 9.0), ("release", 3.5), ("room", 0.7), ("room size", 1.0), ("wood", 0.0), ("level", -13.5)]),
        p("bright steel", &["glockenspiel", "bright"], &[("material", 3.0), ("mallet", 0.75), ("decay", 5.0), ("release", 3.0), ("tubes", 0.0), ("room", 0.35), ("wood", 0.15), ("level", -1.0)]),
        p("gourd xylophone", &["african", "buzzy"], &[("rattle", 0.9), ("mallet", 0.6), ("decay", 0.7), ("wood", 0.7), ("material", 0.15), ("tubes", 0.75), ("room", 0.15), ("level", -1.0)]),
        p("hollow logs", &["dark", "percussive"], &[("decay", 0.35), ("mallet", 0.15), ("wood", 1.0), ("damping", 0.7), ("tubes", 1.0), ("room", 0.3), ("room size", 0.7), ("level", -2.0)]),
        p("brushed alloy", &["soft", "pop"], &[("material", 1.6), ("mallet", 0.25), ("decay", 3.0), ("motor", 0.25), ("motor speed", 2.2), ("tubes", 0.5), ("wood", 0.1), ("room", 0.3), ("level", -1.5)]),
    ]
}
