//! ensemble.strings: a string section. A bowed string moves in a sawtooth, so
//! a desk of players is a flock of slightly different saws in front of wooden
//! bodies; one physically modelled player per note sits in front of them.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, View, VoiceMode};

use super::parts::{self, B, Craft, choice, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "ensemble.strings", build, presets };

const PLAYING: [&str; 4] = ["bowed", "short", "tremolo", "plucked"];

fn build() -> Arc<Patch> {
    let mut b = B::new("ensemble strings");
    b.meta("strings", "Orchestral string section: swelling chords, short bows, tremolo and pizzicato. The mod wheel conducts.", 0.03);
    b.voice_mode(VoiceMode::poly(12));

    let desk = b.instance("desk", &desk(), &[]);
    let all = b.collect(&desk);
    let wood = b.instance("wood", &wood(), &all);
    let hall = b.instance("hall", &hall(), &wood);
    let out = b.instance("output", &parts::output(-6.0), &hall);
    b.stereo_out(out[0], out[1]);

    b.section("Playing", View::Selector, &["playing"], None);
    b.section("Bows", View::Envelope, &["attack", "swell", "bite", "release"], Some("desk/bows/stroke"));
    b.section("Players", View::Scope, &["players", "front desk", "basses", "rosin"], Some("desk/section/players"));
    b.section("Expression", View::Knobs, &["dynamics", "vibrato", "vibrato rate", "vibrato delay"], None);
    b.section("Sound", View::Eq, &["warmth", "brightness", "width"], Some("wood/bodies"));
    b.section("Hall", View::Space, &["hall", "hall time", "level"], Some("hall/hall"));
    b.build()
}

/// Everybody who plays one written note.
fn desk() -> Arc<Patch> {
    let mut b = B::new("desk");
    let (note, dice) = (b.voice_note(), b.voice_random());
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let bows = b.instance("bows", &bows(), &[vel]);
    let bend = b.instance1("vibrato", &parts::vibrato(0.16, 5.4, 0.4), &[]);
    let cents = b.scale(dice, 0.015);
    let note = b.sum(&[note, bend, cents]);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);

    let front = b.instance1("front desk", &front_desk(), &[hz, bows[0]]);
    let section = b.instance("section", &section(), &[hz, bows[0], bows[1], note, front]);
    let pizz = b.instance1("pizzicato", &pizzicato(), &[hz, vel, note]);
    let out = [b.add(section[0], pizz), b.add(section[1], pizz)];
    let width = b.knob(width_knob());
    // Violins sit on the left, cellos and basses on the right.
    let seat = b.instance("seat", &parts::seat(false), &[out[0], out[1], width]);
    b.stereo_out(seat[0], seat[1]);
    b.build()
}

fn width_knob() -> ParamSpec {
    pct("width", 0.6, "Violins to the left, basses to the right, as on stage.")
}
fn playing_knob() -> ParamSpec {
    choice("playing", 0, &PLAYING, "Long bows, short bows, fast tremolo, or fingers.")
}

/// All bow arms together. Outputs: loudness, and brightness in octaves.
fn bows() -> Arc<Patch> {
    let mut b = B::new("bows");
    let vel = b.input("velocity");
    let (trig, gate, dice) = (b.voice_trigger(), b.voice_gate(), b.voice_random());
    let playing = b.knob(playing_knob());
    let attack = b.knob(secs("attack", 0.16, 0.01, 4.0, "How gently the section enters. Played harder, it enters faster."));
    let release = b.knob(secs("release", 0.45, 0.04, 5.0, "How the chord leaves the room."));
    let swell = b.knob(pct("swell", 0.35, "Held chords keep growing."));
    let bite = b.knob(pct("bite", 0.2, "An accent at the front of each stroke."));

    let short = b.pick(playing, &[0.0, 1.0, 0.0, 0.0]);
    let long = b.pick(playing, &[1.0, 1.0, 1.0, 0.0]);
    let quick = b.ratio(vel, 1.8, 0.55);
    let rise = b.mul(attack, quick);
    let brisk = b.konst(0.018);
    let rise = b.mix(rise, brisk, short);
    let sustain = b.flip(short);
    let stop = b.ratio(short, 1.0, 0.35);
    let release = b.mul(release, stop);
    let stroke = b.part(
        "stroke",
        "adsr",
        0,
        &[("gate", gate), ("trig", trig), ("attack", rise), ("sustain", sustain), ("release", release)],
        &[("decay", 0.24), ("curve", 0.4)],
    );
    let accent = b.part("accent", "ahd", 0, &[("trig", trig), ("attack", rise)], &[("hold", 0.03), ("decay", 0.35)]);
    let grow = parts::growth(&mut b, [2.2, 2.0, 8.0]);
    let lean = b.mul(accent.first(), bite);
    let lean = b.scale(lean, 0.8);
    let later = b.mul(grow, swell);
    let later = b.scale(later, 0.7);
    // The conductor's hand.
    let wheel = b.mod_wheel();
    let press = b.voice_pressure();
    let hand = b.max(wheel, press);
    let hand = b.scale(hand, 0.8);
    let shape = b.sum(&[lean, later, hand]);
    let shape = b.offset(shape, 0.62);

    let speed = b.line(dice, 13.0, 15.5);
    let wrist = b.part("wrists", "lfo", 0, &[("hz", speed), ("trig", trig)], &[("smooth", 0.003)]);
    let tremolo = b.pick(playing, &[0.0, 0.0, 0.7, 0.0]);
    let turn = b.abs(wrist.first());
    let turn = b.offset(turn, -1.0);
    let turn = b.mul(turn, tremolo);
    let turn = b.offset(turn, 1.0);

    let force = b.square(vel);
    let force = b.line(force, 0.12, 1.0);
    let level = b.mul(stroke.first(), shape);
    let level = b.mul(level, force);
    let level = b.mul(level, turn);
    let level = b.mul(level, long);
    b.output("loudness", level);
    // Louder is brighter, and the start of a note is darkest.
    let opened = b.line(stroke.first(), -1.4, 0.0);
    let harder = b.line(vel, -2.1, 1.1);
    let shine = b.scale(shape, 0.9);
    let bright = b.sum(&[opened, harder, shine]);
    b.output("brightness", bright);
    b.build()
}

/// The players in the back, left and right.
fn section() -> Arc<Patch> {
    let mut b = B::new("section");
    let (hz, level, bright, note) = (b.input("hz"), b.input("loudness"), b.input("brightness"), b.input("note"));
    let front = b.input("front desk");
    let players = b.knob(pct("players", 0.5, "A tight chamber group to a hundred people who nearly agree."));
    let basses = b.knob(pct("basses", 0.0, "Double basses join an octave below on the lower notes."));
    let rosin = b.knob(pct("rosin", 0.25, "Bow noise of the whole section."));
    let detune = b.ratio(players, 0.04, 0.34);
    let mix = b.line(players, 0.55, 0.9);
    // A fresh start for every note, or chance would make some much louder.
    let trig = b.voice_trigger();
    let flock = b.part("players", "supersaw", 7, &[("hz", hz), ("detune", detune), ("mix", mix), ("trig", trig)], &[("spread", 0.85)]);
    let low_hz = b.scale(hz, 0.5);
    let low = b.part("basses", "supersaw", 3, &[("hz", low_hz), ("trig", trig)], &[("detune", 0.12), ("mix", 0.6), ("spread", 0.3)]);
    // Only notes below the G over middle C have basses under them.
    let reach = b.scale(note, -1.0 / 12.0);
    let reach = b.offset(reach, 67.0 / 12.0);
    let reach = b.limit(reach, 0.0, 1.0);
    let under = b.mul(basses, reach);
    let hiss = b.part("rosin", "noise", 0, &[], &[]);
    let hiss_level = b.scale(rosin, 0.16);
    let hiss = b.mul(hiss.out("pink"), hiss_level);
    // Wood lets highs through as the bow presses.
    let open = b.ratio(bright, 2300.0, 4600.0);
    let track = b.scale(hz, 1.5);
    let cut = b.add(open, track);
    let cut = b.limit(cut, 300.0, 15_000.0);
    let mut out = Vec::new();
    for side in ["left", "right"] {
        let deep = b.mul(low.out(side), under);
        let x = b.sum(&[flock.out(side), deep, hiss]);
        let x = b.mul(x, level);
        let x = b.add(x, front);
        let f = b.part(&format!("bows {side}"), "svf", 0, &[("in", x), ("cutoff", cut)], &[("resonance", 0.05)]);
        out.push(f.out("low"));
    }
    b.stereo_out(out[0], out[1]);
    b.build()
}

/// The one player you can pick out.
fn front_desk() -> Arc<Patch> {
    let mut b = B::new("front desk");
    let (hz, level) = (b.input("hz"), b.input("loudness"));
    let amount = b.knob(pct("front desk", 0.35, "One real bow close to the microphone, for grain and edge."));
    let speed = b.limit(level, 0.0, 0.9);
    let bow = b.part("bow", "bow", 0, &[("hz", hz), ("bow", speed)], &[("pressure", 0.4), ("position", 0.45), ("damping", 0.35), ("noise", 0.35), ("body", 0.0)]);
    // Its deepest tone would now add to that of the section, now cancel it,
    // and no two notes would be equally loud; the section has plenty of it.
    let above = b.scale(hz, 1.4);
    let edge = b.part("edge", "svf", 0, &[("in", bow.first()), ("cutoff", above)], &[("resonance", 0.1)]);
    let y = b.mul(edge.out("high"), amount);
    let y = b.scale(y, 0.8);
    b.output("out", y);
    b.build()
}

/// Fingers instead of bows.
fn pizzicato() -> Arc<Patch> {
    let mut b = B::new("pizzicato");
    let (hz, vel, note) = (b.input("hz"), b.input("velocity"), b.input("note"));
    let (trig, gate, dice) = (b.voice_trigger(), b.voice_gate(), b.voice_random());
    let playing = b.knob(playing_knob());
    let on = b.pick(playing, &[0.0, 0.0, 0.0, 1.0]);
    let strike = b.mul(trig, on);
    let from_low = b.offset(note, -48.0);
    let decay = b.ratio(from_low, 1.3, 1.3 * 0.972);
    let decay = b.limit(decay, 0.25, 2.5);
    let point = b.line(dice, 0.3, 0.36);
    let s = b.part(
        "string",
        "string",
        0,
        &[("hz", hz), ("trig", strike), ("velocity", vel), ("gate", gate), ("decay", decay), ("position", point)],
        &[("hardness", 0.3), ("noise", 0.35), ("damping", 0.6), ("release", 0.35), ("body", 0.0)],
    );
    let y = b.mul(s.first(), on);
    let y = b.scale(y, 0.8);
    b.output("out", y);
    b.build()
}

/// Many wooden boxes blur into one gentle curve.
fn wood() -> Arc<Patch> {
    let mut b = B::new("wood");
    let (l, r) = (b.input("left"), b.input("right"));
    let warm = b.knob(parts::db("warmth", 0.0, -9.0, 9.0, "The lower middle: chamber to Hollywood."));
    let bright = b.knob(parts::db("brightness", 0.0, -12.0, 9.0, "Silk on top."));
    let grain = b.instance("grain", &parts::grain(450.0), &[l, r]);
    let eq = b.part(
        "bodies",
        "eq8",
        0,
        &[("left", grain[0]), ("right", grain[1]), ("gain 1", warm), ("high gain", bright)],
        &[
            ("low cut", 40.0),
            ("freq 1", 290.0),
            ("q 1", 0.7),
            ("freq 2", 480.0),
            ("gain 2", 2.0),
            ("q 2", 2.0),
            ("freq 3", 1400.0),
            ("gain 3", -4.0),
            ("q 3", 0.9),
            ("freq 4", 2900.0),
            ("gain 4", 3.0),
            ("q 4", 1.0),
            ("high freq", 5500.0),
        ],
    );
    b.stereo_out(eq.out("left"), eq.out("right"));
    b.build()
}

fn hall() -> Arc<Patch> {
    let mut b = B::new("hall");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct("hall", 0.35, "How far back you sit."));
    let time = b.knob(secs("hall time", 2.2, 0.5, 8.0, "How long the hall sings on."));
    let mix = b.scale(amount, 0.65);
    let h = b.part("hall", "hall", 0, &[("left", l), ("right", r), ("decay", time), ("mix", mix)], &[("low cut", 110.0), ("high cut", 9000.0)]);
    let makeup = b.line(amount, 1.0, 1.5);
    let (l, r) = (b.mul(h.out("left"), makeup), b.mul(h.out("right"), makeup));
    b.stereo_out(l, r);
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("velvet curtain", &["warm", "pad", "classic"], &[("attack", 0.35), ("warmth", 3.0), ("brightness", -3.0), ("release", 0.8), ("level", -2.5)]),
        p("rising action", &["swell", "cinematic"], &[("attack", 1.4), ("swell", 1.0), ("basses", 0.6), ("players", 0.75), ("hall", 0.55), ("release", 1.2), ("level", -2.5)]),
        p("sharp corners", &["staccato", "rhythmic"], &[("playing", 1.0), ("bite", 0.7), ("front desk", 0.6), ("hall", 0.3), ("level", 1.0)]),
        p("tiptoe", &["pizzicato", "playful"], &[("playing", 3.0), ("hall", 0.4), ("level", 6.0)]),
        p("held breath", &["tremolo", "tense"], &[("playing", 2.0), ("attack", 0.5), ("brightness", 2.0), ("rosin", 0.5), ("hall", 0.45), ("level", 3.0)]),
        p("four players", &["chamber", "intimate"], &[("players", 0.0), ("front desk", 0.9), ("rosin", 0.45), ("attack", 0.09), ("hall", 0.2), ("hall time", 1.2), ("width", 0.8)]),
        p("low tide", &["dark", "deep"], &[("basses", 1.0), ("brightness", -7.0), ("warmth", 2.0), ("attack", 0.5), ("hall", 0.45), ("release", 1.0), ("level", -4.5)]),
        p("disco section", &["pop", "bright"], &[("attack", 0.04), ("bite", 0.55), ("release", 0.18), ("brightness", 4.0), ("warmth", -4.0), ("players", 0.65), ("hall", 0.2), ("hall time", 1.0), ("level", 3.5)]),
        p("aurora", &["ambient", "pad", "soft"], &[("attack", 2.5), ("release", 4.0), ("players", 0.95), ("vibrato", 0.05), ("brightness", -2.0), ("hall", 0.85), ("hall time", 6.0), ("front desk", 0.1), ("level", 1.0)]),
    ]
}
