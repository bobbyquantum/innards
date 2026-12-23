//! bells: bronze, glass and gongs, from a wine glass to a cathedral.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, Unit, View, VoiceMode};

use super::parts::{self, B, Craft, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "bells", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("bells");
    b.meta("bells", "Glass, singing bowls, church bells and gongs, struck or rubbed, in a very large space.", 0.62);
    b.voice_mode(VoiceMode::poly(10));

    let bell = b.instance("bell", &bell(), &[]);
    let all = b.collect(&bell);
    let tone = b.instance("tone", &tone(), &all);
    let hall = b.instance("hall", &hall(), &tone);
    let out = b.instance("output", &parts::output(-12.0), &hall);
    b.stereo_out(out[0], out[1]);

    b.section("Metal", View::Spectrum, &["material", "size", "beating", "decay", "damping", "release"], Some("bell/bell"));
    b.section("Striker", View::Knobs, &["striker", "position", "clank", "dynamics"], None);
    b.section("Motion", View::Knobs, &["rub", "rub time", "bloom", "bloom time"], None);
    b.section("Tone", View::Eq, &["weight", "tone", "width"], Some("tone/colour"));
    b.section("Hall", View::Space, &["hall", "hall time", "level"], Some("hall/hall"));
    b.build()
}

/// Two castings of the same bell, never quite alike, and the three ways to
/// wake them.
fn bell() -> Arc<Patch> {
    let mut b = B::new("bell");
    let (note, trig, gate, dice) = (b.voice_note(), b.voice_trigger(), b.voice_gate(), b.voice_random());
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let material = b.knob(ParamSpec::new("material", 6.0, 3.0, 7.0).doc("3 steel plate, 4 glass, 5 singing bowl, 6 church bell, 7 gong, and castings in between."));
    let size = b.knob(ParamSpec::new("size", 0.0, -24.0, 12.0).steps().unit(Unit::Semitones).doc("Casts the bell bigger or smaller than the key asks for."));
    let beating = b.knob(pct("beating", 0.3, "Unevenness of the casting: slow beats between nearly equal tones."));
    let decay = b.knob(secs("decay", 9.0, 0.5, 30.0, "How long a bell on middle C rings; big ones much longer."));
    let damping = b.knob(pct("damping", 0.3, "How much sooner the high tones die."));
    let release = b.knob(secs("release", 4.0, 0.1, 20.0, "How long it rings on after the key is released; short is a hand on the metal."));
    let striker = b.knob(pct("striker", 0.45, "Padded gong mallet, wood, iron clapper."));
    let place = b.knob(pct("position", 0.2, "Struck on the rim, or towards the centre with fewer overtones."));
    let clank = b.knob(pct("clank", 0.2, "The iron-on-bronze noise of the first instant."));
    let width = b.knob(pct("width", 0.7, "Spreads the overtones around you."));

    let note = b.add(note, size);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);
    let from_middle = b.offset(note, -60.0);
    let shorter = b.ratio(from_middle, 1.0, 0.972);
    let decay = b.mul(decay, shorter);
    let decay = b.limit(decay, 0.2, 40.0);
    let packed = b.offset(vel, -0.6);
    let packed = b.scale(packed, 0.4);
    let uneven = b.scale(dice, 0.03);
    let hard = b.sum(&[striker, packed, uneven]);
    let hard = b.limit(hard, 0.0, 1.0);

    let rub = b.instance1("rub", &rub(), &[hz, vel]);
    let bloom = b.instance1("bloom", &bloom(), &[hz, vel]);
    let push = b.add(rub, bloom);
    let cast = |b: &mut B, name: &str, hz, vel, push| {
        b.part(
            name,
            "modal",
            0,
            &[
                ("hz", hz),
                ("trig", trig),
                ("velocity", vel),
                ("gate", gate),
                ("in", push),
                ("model", material),
                ("position", place),
                ("hardness", hard),
                ("decay", decay),
                ("damping", damping),
                ("release", release),
                ("width", width),
            ],
            &[],
        )
    };
    let first = cast(&mut b, "bell", hz, vel, push);
    // The other half of the casting is off by a slow beat, the same number of
    // beats per second high and low.
    let beats = b.square(beating);
    let beats = b.scale(beats, 2.6);
    let other = b.add(hz, beats);
    let softer = b.scale(vel, 0.7);
    let second = cast(&mut b, "other half", other, softer, push);

    let loud = b.mul(clank, vel);
    let loud = b.scale(loud, 0.16);
    let ting = b.scale(hz, 6.7);
    let ting = b.limit(ting, 900.0, 5200.0);
    let clapper = b.part("clapper", "click", 0, &[("trig", trig), ("level", loud), ("tone", ting)], &[("length", 0.035), ("noise", 0.5)]);
    let gain = b.instance1("key balance", &parts::key_gain(-1.0, 0.5), &[]);
    let mut out = Vec::new();
    for side in ["left", "right"] {
        let y = b.add(first.out(side), second.out(side));
        let y = b.scale(y, 0.7);
        let y = b.add(y, clapper.first());
        out.push(b.mul(y, gain));
    }
    b.stereo_out(out[0], out[1]);
    b.build()
}

/// A leather stick or a wet finger going round the rim.
fn rub() -> Arc<Patch> {
    let mut b = B::new("rub");
    let (hz, vel) = (b.input("hz"), b.input("velocity"));
    let (trig, gate) = (b.voice_trigger(), b.voice_gate());
    let amount = b.knob(pct("rub", 0.0, "Rubs the rim while the key is held, instead of only striking it."));
    let time = b.knob(secs("rub time", 1.4, 0.05, 8.0, "How long the rubbing needs to bring the metal up."));
    let stick = b.part("stick", "adsr", 0, &[("gate", gate), ("trig", trig), ("attack", time)], &[("decay", 1.0), ("sustain", 1.0), ("release", 0.8), ("curve", 0.2)]);
    let skin = b.part("skin", "noise", 0, &[], &[]);
    let grip = b.part("grip", "svf", 0, &[("in", skin.out("white")), ("cutoff", hz)], &[("resonance", 0.95)]);
    let round = b.part("round and round", "lfo", 0, &[("trig", trig)], &[("hz", 1.1)]);
    let uneven = b.line(round.first(), 0.8, 1.0);
    let force = b.mul(stick.first(), vel);
    let force = b.mul(force, uneven);
    let force = b.mul(force, amount);
    let y = b.mul(grip.out("band"), force);
    let y = b.scale(y, 0.7);
    b.output("out", y);
    b.build()
}

/// After a heavy blow the energy of a gong climbs from the low modes into the
/// high ones: the roar comes late.
fn bloom() -> Arc<Patch> {
    let mut b = B::new("bloom");
    let (hz, vel) = (b.input("hz"), b.input("velocity"));
    let trig = b.voice_trigger();
    let amount = b.knob(pct("bloom", 0.0, "The late roar of gongs and big plates, on hard blows above all."));
    let time = b.knob(secs("bloom time", 0.6, 0.05, 4.0, "How long the roar takes to arrive."));
    let fall = b.scale(time, 3.5);
    let swell = b.part("swell", "ahd", 0, &[("trig", trig), ("attack", time), ("decay", fall)], &[("curve", 0.4)]);
    let metal = b.part("metal", "noise", 0, &[], &[]);
    let from = b.scale(hz, 5.0);
    let climb = b.scale(hz, 14.0);
    let climb = b.mul(climb, swell.first());
    let at = b.add(from, climb);
    let at = b.limit(at, 200.0, 7000.0);
    let roar = b.part("roar", "svf", 0, &[("in", metal.out("white")), ("cutoff", at)], &[("resonance", 0.3)]);
    let hard = b.square(vel);
    let force = b.mul(swell.first(), hard);
    let force = b.mul(force, amount);
    let y = b.mul(roar.out("band"), force);
    let y = b.scale(y, 2.2);
    b.output("out", y);
    b.build()
}

fn tone() -> Arc<Patch> {
    let mut b = B::new("tone");
    let (l, r) = (b.input("left"), b.input("right"));
    let weight = b.knob(parts::db("weight", 0.0, -12.0, 9.0, "The hum below the note."));
    let tone = b.knob(parts::db("tone", 0.0, -15.0, 9.0, "Dark to icy."));
    let grain = b.instance("grain", &parts::grain(350.0), &[l, r]);
    let eq = b.part(
        "colour",
        "eq8",
        0,
        &[("left", grain[0]), ("right", grain[1]), ("low gain", weight), ("high gain", tone)],
        &[("low cut", 28.0), ("low freq", 170.0), ("freq 2", 330.0), ("gain 2", -2.0), ("high freq", 2400.0)],
    );
    b.stereo_out(eq.out("left"), eq.out("right"));
    b.build()
}

fn hall() -> Arc<Patch> {
    let mut b = B::new("hall");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct("hall", 0.35, "How far away the tower stands."));
    let time = b.knob(secs("hall time", 4.0, 0.6, 15.0, "How long the space takes to fall silent."));
    let mix = b.scale(amount, 0.7);
    let h = b.part("hall", "hall", 0, &[("left", l), ("right", r), ("decay", time), ("mix", mix)], &[]);
    let makeup = b.line(amount, 1.0, 1.5);
    let (l, r) = (b.mul(h.out("left"), makeup), b.mul(h.out("right"), makeup));
    b.stereo_out(l, r);
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("village tower", &["church", "solemn"], &[("size", -12.0), ("clank", 0.35), ("hall", 0.5), ("decay", 14.0), ("level", -4.0)]),
        p("rubbed bowl", &["bowl", "meditative"], &[("material", 5.0), ("rub", 0.8), ("striker", 0.15), ("clank", 0.0), ("decay", 20.0), ("beating", 0.5), ("hall", 0.4), ("level", 1.0)]),
        p("temple gong", &["gong", "cinematic"], &[("material", 7.0), ("size", -12.0), ("striker", 0.12), ("bloom", 0.7), ("bloom time", 0.5), ("decay", 18.0), ("clank", 0.0), ("hall", 0.4), ("weight", 3.0), ("level", -2.5)]),
        p("rim of a glass", &["glass", "soft", "pad"], &[("material", 4.0), ("rub", 1.0), ("rub time", 0.6), ("striker", 0.0), ("dynamics", 0.6), ("clank", 0.0), ("beating", 0.45), ("release", 1.5), ("hall", 0.55), ("level", -4.5)]),
        p("shattered chapel", &["dark", "ominous"], &[("material", 6.5), ("size", -19.0), ("beating", 1.0), ("clank", 0.6), ("striker", 0.7), ("bloom", 0.35), ("hall", 0.7), ("hall time", 9.0), ("level", -1.5)]),
        p("tiny crystals", &["glass", "bright", "sparkle"], &[("material", 4.0), ("size", 12.0), ("decay", 5.0), ("striker", 0.7), ("clank", 0.1), ("weight", -6.0), ("hall", 0.5), ("hall time", 6.0), ("level", 2.0)]),
        p("tubular morning", &["chimes", "clear"], &[("material", 5.6), ("striker", 0.55), ("clank", 0.3), ("decay", 11.0), ("beating", 0.15), ("tone", 2.0), ("hall", 0.35), ("level", 1.5)]),
        p("metal sky", &["ambient", "drone", "cinematic"], &[("material", 7.0), ("rub", 0.7), ("rub time", 3.5), ("bloom", 0.5), ("bloom time", 2.5), ("striker", 0.0), ("size", -12.0), ("decay", 25.0), ("release", 10.0), ("hall", 0.8), ("hall time", 12.0), ("clank", 0.0), ("level", -5.5)]),
        p("hand bell", &["dry", "small"], &[("size", 0.0), ("decay", 4.0), ("release", 0.3), ("beating", 0.1), ("striker", 0.6), ("hall", 0.12), ("hall time", 1.5), ("level", 2.5)]),
    ]
}
