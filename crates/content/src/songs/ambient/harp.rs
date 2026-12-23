//! The wind harp: five strings that nobody plucks. Wind blows over them in
//! gusts; each gust brings one string to a new note of the harmony and, the
//! harder it blows, to a higher overtone. Hold one key for a chord that
//! never stops changing.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, View, VoiceMode};

use super::parts::{self, P, dice, pct, secs, semis};

/// Name, semitones above the key, length of its gusts in beats, place.
const STRINGS: [(&str, f32, f32, f32); 5] = [
    ("lowest", 0.0, 21.0, 0.05),
    ("low", 7.0, 13.0, -0.6),
    ("middle", 12.0, 17.0, 0.65),
    ("high", 19.0, 11.0, -1.0),
    ("highest", 24.0, 9.0, 1.0),
];

pub fn build() -> Arc<Patch> {
    let mut b = P::new("Wind Harp");
    b.meta("strings", "Nobody plays it: wind drives five strings, every gust finds them on another note of the harmony.", 0.44);
    b.voice_mode(VoiceMode::poly(2));
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for (name, up, gust, at) in STRINGS {
        let s = b.instance(&format!("{name} string"), &string(up, gust, at), &[]);
        left.push(s[0]);
        right.push(s[1]);
    }
    let (l, r) = (b.sum(&left), b.sum(&right));
    let held = b.instance1("held key", &parts::held(3.0, 6.0), &[]);
    let (l, r) = (b.mul(l, held), b.mul(r, held));
    let (l, r) = (b.voice_sum(l), b.voice_sum(r));
    let (l, r) = (b.label(l, "all voices left"), b.label(r, "all voices right"));
    let out = b.instance("tone and level", &parts::finish(9000.0), &[l, r]);
    b.output("left", out[0]);
    b.output("right", out[1]);
    b.section("Wind", View::Scope, &["wind", "calm", "hiss"], Some("middle string/gust/gust"));
    b.section("Strings", View::Knobs, &["whistle", "ring", "roam", "register", "spread"], None);
    b.section("Which", View::Selector, &["water"], None);
    b.section("Held key", View::Knobs, &["arrive", "leave"], None);
    b.section("Tone", View::Knobs, &["low cut", "brightness", "level"], None);
    b.build()
}

fn string(up: f32, length: f32, at: f32) -> Arc<Patch> {
    let mut b = P::new("string in the wind");
    let gust = b.instance("gust", &gust(length), &[]);
    let (blow, which) = (gust[0], gust[1]);

    let key = b.voice_note();
    let roam = b.knob(semis("roam", 5.0, 0.0, 12.0, "How far from its place a string may retune itself between gusts."));
    let away = b.mul(which, roam);
    let register = b.knob(semis("register", 0.0, -24.0, 24.0, "Moves the whole harp away from the held key."));
    let place = b.konst(up);
    let wish = b.sum(&[key, place, register, away]);
    let rocks_only = b.konst(if up < 10.0 { 1.0 } else { 0.0 });
    let note = b.instance1("shore: which note", &parts::shore(), &[wish, rocks_only]);
    let lag = b.konst(0.25);
    let note = b.kernel("retune", "slew", Config::default(), &[("in", note), ("up", lag), ("down", lag)]).first();
    let hz = b.instance1("pitch", &parts::to_hz(), &[note]);

    let air = b.instance("air", &air(), &[blow, hz]);
    let ring = b.knob(secs("ring", 6.0, 0.5, 20.0, "How long a string hums after the wind has left it."));
    let (still, stiff) = (b.konst(0.0), b.konst(0.02));
    let s = b.kernel("wire", "string", parts::mode(3), &[("hz", hz), ("trig", still), ("in", air[0]), ("decay", ring), ("stiffness", stiff)]).first();
    let hiss = b.knob(pct("hiss", 0.35, "The wind itself between the strings."));
    let hiss = b.mul(hiss, air[1]);
    let x = b.add(s, hiss);
    let x = b.tanh(x);
    let out = b.instance("seat", &parts::seat(at), &[x]);
    b.output("left", out[0]);
    b.output("right", out[1]);
    b.build()
}

/// A hump of wind every so many beats, each of another strength. The string
/// is given its next note while the air stands still.
fn gust(length: f32) -> Arc<Patch> {
    let mut b = P::new("gust");
    let beat = b.beat();
    let count = b.scale(beat, 1.0 / length);
    let which = dice(&mut b, "note dice", count, 5.0);
    let phase = b.scale(which.out("phase"), 0.5);
    let hump = b.sin2pi(phase);
    let hump = b.mul(hump, hump);
    let hump = b.label(hump, "rise and fall");
    let strength = dice(&mut b, "strength dice", count, 5.0).out("unipolar");
    let calm = b.knob(pct("calm", 0.3, "How many gusts never come."));
    let strength = b.sub(strength, calm);
    let none = b.konst(0.0);
    let strength = b.max(strength, none);
    let strength = b.sqrt(strength);
    let wind = b.knob(pct("wind", 0.5, "From a breath to a storm in the wires: louder, and higher overtones."));
    let blow = b.mul(strength, wind);
    let blow = b.mul(blow, hump);
    let blow = b.label(blow, "gust");
    b.output("blow", blow);
    b.output("which", which.first());
    b.build()
}

/// Wind makes a narrow noise whose pitch climbs with its speed; the string
/// only answers where one of its overtones lies.
fn air() -> Arc<Patch> {
    let mut b = P::new("air");
    let (blow, hz) = (b.input("blow"), b.input("hz"));
    let whistle = b.knob(ParamSpec::new("whistle", 3.0, 1.0, 12.0).doc("The overtone a strong gust reaches: hum, flute, whistle."));
    let climb = b.mul(blow, whistle);
    let climb = b.offset(climb, 1.0);
    let at = b.mul(hz, climb);
    let focus = b.konst(0.3);
    let noise = b.kernel("noise", "noise", Config::default(), &[]).out("pink");
    let band = b.kernel("eddies", "svf", Config::default(), &[("in", noise), ("cutoff", at), ("resonance", focus)]).out("band");
    let push = b.mul(band, blow);
    let push = b.label(push, "push");
    let hiss = b.scale(push, 0.5);
    let push = b.scale(push, 0.6);
    b.output("push", push);
    b.output("hiss", hiss);
    b.build()
}
