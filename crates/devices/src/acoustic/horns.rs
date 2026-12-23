//! horns: lips buzzing into brass. The one thing that makes brass brass is
//! that its overtones grow with loudness; everything here serves that.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, Unit, View, VoiceMode};

use super::parts::{self, B, Craft, choice, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "horns", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("horns");
    b.meta("brass", "Brass section from a lone French horn to blaring trumpets: the harder you play, the more it shines.", 0.11);
    b.voice_mode(VoiceMode::poly(8));

    let desk = b.instance("players", &desk(), &[]);
    let all = b.collect(&desk);
    let bell = b.instance("bell", &bell(), &all);
    let room = b.instance("space", &parts::space(0.28, 0.65, 0.45), &bell);
    let out = b.instance("output", &parts::output(-15.0), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Section", View::Selector, &["instrument", "players", "width"], None);
    b.section("Blowing", View::Envelope, &["attack", "punch", "swell", "release"], Some("players/lungs/pressure"));
    b.section("Lips", View::Spectrum, &["brass", "crackle", "air", "dynamics"], Some("players/lips/left"));
    b.section("Pitch", View::Knobs, &["scoop", "fall", "vibrato", "vibrato rate", "vibrato delay"], None);
    b.section("Bell", View::Eq, &["mute", "brightness", "growl"], Some("bell/metal"));
    b.section("Room", View::Space, &["room", "room size", "level"], Some("space/room"));
    b.build()
}

/// One written note: up to three players who share a breath mark.
fn desk() -> Arc<Patch> {
    let mut b = B::new("players");
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let lungs = b.instance("lungs", &lungs(), &[vel]);
    let note = b.instance1("lips and slide", &embouchure(), &[]);
    let count = b.knob(pct("players", 0.5, "A soloist at 0, a pair in the middle, three desks at the top."));
    let width = b.knob(pct("width", 0.5, "How far apart the players stand."));

    let blower = player();
    // Everybody watches the first player, and follows a moment later.
    let follow = b.part("the others follow", "slew", 0, &[("in", lungs[0])], &[("up", 0.02), ("down", 0.02), ("curve", 1.0)]);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);
    // How far into the cycle they start, how often they sway around that per
    // second, and where they stand. Constant detuning would let the section
    // swell and fade as the players meet and part; starting a quarter and a
    // third of a cycle apart and never straying far, they add up to the same
    // loudness all the time, while the high overtones shimmer.
    const PEOPLE: [(&str, f32, f32, f32); 3] =
        [("first", 0.0, 0.0, 0.0), ("second", 0.25, 1.05, -0.8), ("third", 0.35, 1.42, 0.8)];
    let sway = sway();
    let mut sides = [Vec::new(), Vec::new()];
    for (k, (name, start, pace, place)) in PEOPLE.into_iter().enumerate() {
        let (loud, hz) = if k == 0 {
            (lungs[0], hz)
        } else {
            let pace = b.konst(pace);
            (follow.first(), b.instance1(&format!("{name} sways"), &sway, &[hz, pace]))
        };
        let start = b.konst(start);
        let y = b.instance1(name, &blower, &[hz, loud, start]);
        let y = if k == 0 {
            y
        } else {
            // The second joins over the first half of the knob, the third over the rest.
            let here = b.scale(count, 2.0);
            let here = b.offset(here, 1.0 - k as f32);
            let here = b.limit(here, 0.0, 1.0);
            b.mul(y, here)
        };
        let place = b.scale(width, place * 0.6);
        let (r, l) = (b.offset(place, 1.0), b.flip(place));
        sides[0].push(b.mul(y, l));
        sides[1].push(b.mul(y, r));
    }
    let (l, r) = (b.sum(&sides[0]), b.sum(&sides[1]));
    let lips = b.instance("lips", &lips(), &[l, r, note, lungs[1]]);
    let more = b.ratio(count, 1.0, 0.68);
    let even = b.instance1("key balance", &parts::key_gain(1.3, -0.6), &[]);
    let gain = b.mul(more, even);
    let (l, r) = (b.mul(lips[0], gain), b.mul(lips[1], gain));
    let seat = b.instance("seat", &parts::seat(false), &[l, r, width]);
    b.stereo_out(seat[0], seat[1]);
    b.build()
}

/// Air pressure over time. Outputs: loudness and pressure; the second drives
/// the overtones and leads the first a little, as lips do.
fn lungs() -> Arc<Patch> {
    let mut b = B::new("lungs");
    let vel = b.input("velocity");
    let (trig, gate) = (b.voice_trigger(), b.voice_gate());
    let attack = b.knob(secs("attack", 0.045, 0.008, 2.5, "A clean stab or a slow swell. Harder notes speak faster."));
    let punch = b.knob(pct("punch", 0.4, "An accent that falls back, as in \"bah\"."));
    let swell = b.knob(pct("swell", 0.2, "Held notes grow louder and brighter."));
    let release = b.knob(secs("release", 0.13, 0.03, 2.5, "How the note is let go."));
    let quick = b.ratio(vel, 1.7, 0.6);
    let rise = b.mul(attack, quick);
    let hold = b.line(punch, 1.0, 0.72);
    let env = b.part(
        "pressure",
        "adsr",
        0,
        &[("gate", gate), ("trig", trig), ("attack", rise), ("sustain", hold), ("release", release)],
        &[("decay", 0.22), ("curve", 0.35)],
    );
    let grow = parts::growth(&mut b, [1.8, 1.0, 5.0]);
    let later = b.mul(grow, swell);
    let later = b.scale(later, 0.55);
    let wheel = b.mod_wheel();
    let hand = b.scale(wheel, 0.4);
    let force = b.line(vel, 0.22, 0.85);
    let force = b.sum(&[force, later, hand]);
    let pressure = b.mul(env.first(), force);
    let pressure = b.limit(pressure, 0.0, 1.35);
    let loud = b.square(pressure);
    // Not all the way to silence in the exponent: soft notes must carry.
    let half = b.konst(0.5);
    let loud = b.mix(pressure, loud, half);
    b.output("loudness", loud);
    b.output("pressure", pressure);
    b.build()
}

/// Where the pitch comes from: the valve, the lips searching for it, and the
/// slide falling off at the end.
fn embouchure() -> Arc<Patch> {
    let mut b = B::new("lips and slide");
    let (note, trig, gate) = (b.voice_note(), b.voice_trigger(), b.voice_gate());
    let scoop = b.knob(ParamSpec::new("scoop", 0.35, 0.0, 4.0).unit(Unit::Semitones).doc("How far below the note the lips start."));
    let fall = b.knob(ParamSpec::new("fall", 0.0, 0.0, 12.0).unit(Unit::Semitones).doc("Falls off the note when the key is released; give it some release to be heard."));
    let bend = b.instance1("vibrato", &parts::vibrato(0.1, 5.2, 0.5), &[]);
    let find = b.part("finding it", "ahd", 0, &[("trig", trig)], &[("attack", 0.0), ("decay", 0.1), ("curve", 0.5)]);
    let below = b.mul(find.first(), scoop);
    let gone = b.flip(gate);
    let drop = b.part("dropping off", "slew", 0, &[("in", gone)], &[("up", 0.7), ("down", 0.0), ("curve", 0.0)]);
    let drop = b.mul(drop.first(), fall);
    // Lips wobble before they lock on to the note, and never stand still.
    let search = b.part("search", "lfo", 0, &[], &[("hz", 17.0), ("shape", 6.0)]);
    let unsure = b.line(find.first(), 0.02, 0.35);
    let wobble = b.mul(search.first(), unsure);
    let note = b.sum(&[note, bend, wobble]);
    let note = b.sub(note, below);
    let note = b.sub(note, drop);
    b.output("note", note);
    b.build()
}

/// A player's ear: now a little ahead of the others, now behind, never by
/// more than a twelfth of a cycle. No two notes sway alike.
fn sway() -> Arc<Patch> {
    const REACH: f32 = 0.04;
    let mut b = B::new("sway");
    let (hz, pace) = (b.input("hz"), b.input("pace"));
    let (trig, dice) = (b.voice_trigger(), b.voice_random());
    let uneven = b.line(dice, 0.8, 1.25);
    let pace = b.mul(pace, uneven);
    let lean = b.part("leaning", "lfo", 0, &[("hz", pace), ("trig", trig)], &[]);
    // Speed is the slope of the way: a sway of so many cycles takes this
    // many Hz. Low notes are easier to throw off, so they sway less.
    let speed = b.scale(pace, REACH * std::f32::consts::TAU);
    let low = b.scale(hz, 1.0 / 165.0);
    let low = b.limit(low, 0.0, 1.0);
    let speed = b.mul(speed, low);
    let off = b.mul(lean.first(), speed);
    let hz = b.add(hz, off);
    b.output("hz", hz);
    b.build()
}

/// One player: a buzz of all overtones.
fn player() -> Arc<Patch> {
    let mut b = B::new("player");
    let (hz, loud, start) = (b.input("hz"), b.input("loudness"), b.input("start"));
    let trig = b.voice_trigger();
    let buzz = b.part("buzz", "osc", 0, &[("hz", hz), ("sync", trig), ("pm", start)], &[("drift", 0.0)]);
    let y = b.mul(buzz.out("saw"), loud);
    b.output("out", y);
    b.build()
}

/// What pressure does to the buzz: soft lips let only the lowest overtones
/// through, hard ones all of them. The limit lies at a frequency, not at a
/// number of overtones, so low notes are rich and high ones pure.
fn lips() -> Arc<Patch> {
    let mut b = B::new("lips");
    let (l, r) = (b.input("left"), b.input("right"));
    let (note, pressure) = (b.input("note"), b.input("pressure"));
    let brass = b.knob(pct("brass", 0.5, "How easily the metal starts to blaze: mellow flugelhorn to screaming trumpet."));
    let soft = b.ratio(brass, 130.0, 300.0);
    let blaze = b.line(brass, 3.3, 5.7);
    let octaves = b.mul(pressure, blaze);
    let above = b.offset(note, -48.0);
    let track = b.scale(above, 0.45 / 12.0);
    let octaves = b.add(octaves, track);
    let open = b.exp2(octaves);
    let cut = b.mul(soft, open);
    let cut = b.limit(cut, 80.0, 15_000.0);
    let l = b.part("left", "svf", 0, &[("in", l), ("cutoff", cut)], &[("resonance", 0.12)]);
    let r = b.part("right", "svf", 0, &[("in", r), ("cutoff", cut)], &[("resonance", 0.12)]);
    b.stereo_out(l.out("low"), r.out("low"));
    b.build()
}

/// The shape of tube and bell, the cup in it, and metal that starts to tear
/// when everybody blows.
fn bell() -> Arc<Patch> {
    let mut b = B::new("bell");
    let (l, r) = (b.input("left"), b.input("right"));
    let which = b.knob(choice("instrument", 1, &["trumpet", "trombone", "french horn", "tuba"], "The size of the bell, and with it where the metal resonates."));
    let mute = b.knob(pct("mute", 0.0, "A cup in the bell: thin, nasal, far away."));
    let bright = b.knob(parts::db("brightness", 0.0, -12.0, 9.0, "Dark to dazzling."));
    let crackle = b.knob(pct("crackle", 0.25, "The tearing edge of very loud brass."));

    let air = b.instance("air", &air(), &[l, r]);
    let growl = b.instance("growl", &growl(), &air);
    let push = b.line(crackle, 0.0, 20.0);
    let torn = b.part("tearing metal", "sat", 0, &[("left", growl[0]), ("right", growl[1]), ("drive", push), ("mix", crackle)], &[("curve", 1.2), ("bias", 0.35)]);

    // Where the bell sings: a wide one lower than a narrow one.
    let first = b.pick(which, &[1150.0, 560.0, 380.0, 230.0]);
    let second = b.pick(which, &[2500.0, 1500.0, 850.0, 480.0]);
    let round = b.pick(which, &[9000.0, 7000.0, 2600.0, 1900.0]);
    let floor = b.pick(which, &[130.0, 65.0, 60.0, 32.0]);
    // The cup swallows the body of the sound and rings by itself.
    let thin = b.konst(500.0);
    let floor = b.mix(floor, thin, mute);
    let cup = b.scale(mute, 9.0);
    let shut = b.scale(mute, -7.0);
    let top = b.add(bright, shut);
    let metal = b.part(
        "metal",
        "eq8",
        0,
        &[
            ("left", torn.out("left")),
            ("right", torn.out("right")),
            ("low cut", floor),
            ("freq 1", first),
            ("freq 2", second),
            ("gain 3", cup),
            ("high freq", round),
            ("high gain", top),
        ],
        &[("gain 1", 5.0), ("q 1", 1.0), ("gain 2", 3.0), ("q 2", 1.2), ("freq 3", 1750.0), ("q 3", 2.2), ("high cut", 14_000.0)],
    );
    b.stereo_out(metal.out("left"), metal.out("right"));
    b.build()
}

/// Breath and spit, as loud as the playing.
fn air() -> Arc<Patch> {
    let mut b = B::new("air");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct("air", 0.15, "Breath and spit in the tubing."));
    let both = b.add(l, r);
    let level = b.part("blowing", "follow", 0, &[("in", both)], &[("attack", 0.004), ("release", 0.05)]);
    let hiss = b.part("hiss", "noise", 0, &[], &[]);
    let lips = b.part("through the lips", "svf", 0, &[("in", hiss.out("white"))], &[("cutoff", 2400.0), ("resonance", 0.2)]);
    let level = b.mul(level.out("env"), amount);
    let y = b.mul(lips.out("band"), level);
    let y = b.scale(y, 0.08);
    let (l, r) = (b.add(l, y), b.add(r, y));
    b.stereo_out(l, r);
    b.build()
}

/// Rolling the tongue while blowing; pressing into the keys does it too.
fn growl() -> Arc<Patch> {
    let mut b = B::new("growl");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct("growl", 0.0, "Flutter tongue: a snarl through every held note."));
    let tongue = b.part("tongue", "lfo", 0, &[], &[("hz", 26.0), ("shape", 1.0), ("smooth", 0.002)]);
    let shut = b.line(tongue.first(), -0.5, 0.0);
    let shut = b.mul(shut, amount);
    let shut = b.scale(shut, 0.85);
    let open = b.offset(shut, 1.0);
    let (l, r) = (b.mul(l, open), b.mul(r, open));
    b.stereo_out(l, r);
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("city stabs", &["section", "funk", "bright"], &[("attack", 0.014), ("punch", 0.8), ("players", 1.0), ("brass", 0.7), ("release", 0.07), ("scoop", 0.5), ("room", 0.2), ("room size", 0.4), ("level", 1.0)]),
        p("slow sunrise", &["swell", "cinematic", "warm"], &[("instrument", 2.0), ("attack", 0.9), ("release", 0.8), ("swell", 0.9), ("punch", 0.0), ("players", 1.0), ("scoop", 0.0), ("room", 0.55), ("room size", 1.0), ("level", -6.5)]),
        p("hunting call", &["french horn", "solo", "noble"], &[("instrument", 2.0), ("players", 0.0), ("brass", 0.35), ("attack", 0.06), ("vibrato", 0.03), ("room", 0.6), ("room size", 1.0), ("level", 2.5)]).voice(VoiceMode::poly(4)),
        p("smoke-filled cup", &["muted", "jazz", "solo"], &[("instrument", 0.0), ("players", 0.0), ("mute", 0.85), ("scoop", 1.0), ("vibrato", 0.25), ("brass", 0.55), ("air", 0.35), ("room", 0.3), ("level", 6.5)]).voice(VoiceMode::mono(0.05, true)),
        p("impending", &["low", "cinematic", "aggressive"], &[("instrument", 3.0), ("players", 1.0), ("brass", 0.95), ("crackle", 0.8), ("punch", 0.6), ("growl", 0.2), ("room", 0.45), ("room size", 1.0), ("level", 2.0)]),
        p("falling off", &["section", "swing"], &[("instrument", 0.0), ("players", 1.0), ("fall", 9.0), ("release", 0.7), ("scoop", 1.2), ("punch", 0.6), ("brass", 0.75), ("vibrato", 0.2), ("level", 1.5)]),
        p("sunday bandstand", &["tuba", "round"], &[("instrument", 3.0), ("players", 0.0), ("brass", 0.25), ("attack", 0.03), ("punch", 0.6), ("crackle", 0.0), ("room", 0.25)]),
        p("tongue twister", &["growl", "dirty"], &[("growl", 0.9), ("crackle", 0.6), ("players", 0.5), ("brass", 0.7), ("scoop", 1.5), ("air", 0.4), ("level", 3.5)]),
        p("polished chrome", &["pop", "bright", "chords"], &[("instrument", 0.0), ("players", 0.7), ("attack", 0.03), ("brass", 0.6), ("vibrato", 0.05), ("brightness", 3.0), ("width", 0.9), ("room", 0.3), ("level", 1.0)]),
    ]
}
