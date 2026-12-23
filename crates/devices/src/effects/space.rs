//! Echoes and rooms.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, PatchBuilder, Sig, Unit, View};

use super::parts::*;
use crate::Preset;

// ---- echo ----------------------------------------------------------------

/// Seconds for both sides, from notes or free.
fn echo_time() -> Arc<Patch> {
    let mut b = PatchBuilder::new("echo time");
    let on = b.knob(switch("sync", true, "Counts in notes instead of seconds."));
    let n = b.knob(note("note", N8D, N2, "Time between repeats in notes."));
    let locked = b.instance("note length", &note_length(), &[n])[1];
    let free = b.knob(seconds("time", 0.35, 0.02, 2.0, "Time between repeats while sync is off."));
    let secs = b.select(on, locked, free);
    let secs = b.label(secs, "seconds");
    let off = b.knob(plain("offset", 0.0, -0.1, 0.1, "Right side late or early, for a looser, wider echo.").unit(Unit::Percent));
    let ratio = b.offset(off, 1.0);
    let right = b.mul(secs, ratio);
    b.output("left", secs);
    b.output("right", right);
    finish(b)
}

pub fn echo() -> Arc<Patch> {
    let mut b = device("Echo", "delay", "Tempo echo with worn-tape repeats that make room for the music.", 0.44);
    let x = b.stereo_in();
    let t = b.instance("echo time", &echo_time(), &[]);
    let wobble = b.knob(percent("wobble", 0.15, "Unsteady pitch, like old tape."));
    let shiver = b.scale(wobble, 0.6);
    let shiver = b.label(shiver, "flutter");
    let y = b.effect("echo", "echo", x, wires! {
        "time l": t[0], "time r": t[1], "wow": wobble, "flutter": shiver,
        "feedback": plain("feedback", 0.42, 0.0, 1.1, "How long the echoes go on; above 100% they build up and sing.").unit(Unit::Percent),
        "cross": percent("ping-pong", 1.0, "Repeats jump from side to side."),
        "low cut": low_cut(160.0, 2000.0),
        "high cut": high_cut(5500.0, 300.0),
        "drive": percent("drive", 0.25, "Repeats saturate and get thicker."),
        "duck": percent("duck", 0.35, "Holds the echoes back while you play and lets them bloom in the gaps."),
        "digital": switch("clean jumps", false, "Changing the time crossfades instead of bending the pitch."),
        "mix": mix(0.27),
    });
    b.stereo_out(y);
    b.section("time", View::Scope, &["sync", "note", "time", "offset", "ping-pong"], Some("echo"));
    b.section("repeats", View::Knobs, &["feedback", "low cut", "high cut", "drive", "wobble"], None);
    b.section("mix", View::Knobs, &["duck", "clean jumps", "mix"], None);
    finish(b)
}

pub fn echo_presets() -> Vec<Preset> {
    vec![
        Preset::new("Dotted ping-pong", &["sync", "wide"], &[]),
        Preset::new("Slap", &["short", "vocal"], &[("sync", 0.0), ("time", 0.11), ("feedback", 0.08), ("ping-pong", 0.0), ("duck", 0.0), ("mix", 0.25)]),
        Preset::new("Quarter note throw", &["vocal"], &[("note", N4 as f32), ("feedback", 0.5), ("low cut", 350.0), ("high cut", 3800.0), ("duck", 0.7), ("mix", 0.32)]),
        Preset::new("Dark river", &["ambient", "dark"], &[("note", N4 as f32), ("feedback", 0.75), ("high cut", 1500.0), ("wobble", 0.4), ("mix", 0.4)]),
        Preset::new("Clear digital", &["clean"], &[("note", N8 as f32), ("wobble", 0.0), ("drive", 0.0), ("high cut", 16_000.0), ("low cut", 40.0), ("clean jumps", 1.0), ("feedback", 0.35)]),
        Preset::new("Endless drone", &["special"], &[("feedback", 1.04), ("note", N8D as f32), ("drive", 0.6), ("high cut", 2500.0), ("wobble", 0.35), ("mix", 0.35)]),
        Preset::new("Loose double", &["wide", "short"], &[("sync", 0.0), ("time", 0.032), ("offset", 0.1), ("feedback", 0.0), ("ping-pong", 0.0), ("duck", 0.0), ("high cut", 9000.0), ("mix", 0.4)]),
    ]
}

// ---- taps ----------------------------------------------------------------

const TAPS: usize = 8;

/// One stop on the line: wait a step, let some out at one place in the
/// stereo field, pass the rest on.
fn tap() -> Arc<Patch> {
    let mut b = PatchBuilder::new("tap");
    let x = b.input("in");
    let sum = Stereo { l: b.input("sum l"), r: b.input("sum r") };
    let (step, level) = (b.input("step"), b.input("level"));
    let (far, spread) = (b.input("place"), b.input("spread"));
    let place = b.mul(far, spread);
    let next = b.place("wait", "delay", Config::default(), wires! { "in": x, "time": step }).first();
    let out = b.mul(next, level);
    // Equal power: cos and sin of an eighth of a turn at the centre.
    let angle = b.span(place, 0.125, 0.25);
    let right = b.sin2pi(angle);
    let turned = b.offset(angle, 0.25);
    let left = b.sin2pi(turned);
    let y = Stereo { l: b.mul(out, left), r: b.mul(out, right) };
    let y = b.plus(sum, y);
    b.stereo_out(y);
    b.output("next", next);
    finish(b)
}

/// Seconds to wait before the odd and the even taps, and for all eight.
fn steps() -> Arc<Patch> {
    let mut b = PatchBuilder::new("steps");
    // A bucket line longer than the delays' memory would drift off the beat,
    // so the step stops at an eighth note.
    let n = b.knob(note("step", N16, N8, "Time from tap to tap."));
    let secs = b.instance("note length", &note_length(), &[n])[1];
    let secs = b.soften("tape speed", secs, 0.12);
    let groove = b.knob(percent("swing", 0.0, "Every other tap comes late."));
    let lean = b.scale(groove, 0.34);
    let late = b.offset(lean, 1.0);
    let late = b.mul(secs, late);
    let early = b.scale(secs, 2.0);
    let early = b.sub(early, late);
    let round = b.scale(secs, TAPS as f32);
    b.output("odd", late);
    b.output("even", early);
    b.output("whole pattern", round);
    finish(b)
}

pub fn taps() -> Arc<Patch> {
    let mut b = device("Taps", "delay", "Eight echoes with a level each: draw a rhythm behind the note.", 0.38);
    let x = b.stereo_in();
    let time = b.instance("steps", &steps(), &[]);
    let spread = b.knob(percent("spread", 0.8, "How far the taps jump from side to side."));

    let one = tap();
    let mut line = b.mono(x);
    let silence = b.konst(0.0);
    let mut wet = Stereo::both(silence);
    for (k, level) in [0.0, 0.0, 0.8, 0.0, 0.0, 0.6, 0.0, 0.45].into_iter().enumerate() {
        let level = b.knob(percent(&format!("tap {}", k + 1), level, "Level of this echo."));
        // Outwards, alternating, never twice at the same spot.
        let far = b.konst([-0.45, 0.6, -0.85, 1.0, -0.6, 0.45, -1.0, 0.85][k]);
        let o = b.instance(&format!("stop {}", k + 1), &one, &[line, wet.l, wet.r, time[k % 2], level, far, spread]);
        wet = Stereo::of(&o);
        line = o[2];
    }
    let wet = b.stage("pattern again", &pattern_again(), wet, &[time[2]]);
    let t = b.knob(percent("mix", 0.5, "Level of the taps next to the dry sound."));
    let wet = b.times(wet, t);
    let y = b.plus(x, wet);
    b.stereo_out(y);
    let names: Vec<String> = (1..=TAPS).map(|k| format!("tap {k}")).collect();
    b.section("rhythm", View::Knobs, &names.iter().map(String::as_str).collect::<Vec<_>>(), None);
    b.section("time", View::Knobs, &["step", "swing", "spread"], None);
    b.section("tone", View::Knobs, &["repeat", "low cut", "high cut", "drive", "mix"], None);
    finish(b)
}

/// Tone of the taps, and the whole pattern once more at the end of itself.
fn pattern_again() -> Arc<Patch> {
    let mut b = PatchBuilder::new("pattern again");
    let x = b.stereo_in();
    let round = b.input("round");
    let low = b.knob(low_cut(150.0, 2000.0));
    let high = b.knob(high_cut(7000.0, 300.0));
    let x = b.effect("tone", "eq8", x, wires! { "low cut": low, "high cut": high });
    let again = b.effect("again", "echo", x, wires! {
        "time l": round, "time r": round, "cross": 0.0, "low cut": 60.0, "high cut": 9000.0, "wow": 0.0, "flutter": 0.0,
        "drive": percent("drive", 0.2, "Repeats of the pattern get thicker."),
        "feedback": 0.55, "mix": 1.0,
    });
    let back = b.knob(percent("repeat", 0.35, "Plays the whole pattern again, quieter each time."));
    let again = b.times(again, back);
    let y = b.plus(x, again);
    b.stereo_out(y);
    finish(b)
}

pub fn taps_presets() -> Vec<Preset> {
    let rhythm = |name, tags, levels: [f32; TAPS], more: &[(&'static str, f32)]| {
        const NAMES: [&str; TAPS] = ["tap 1", "tap 2", "tap 3", "tap 4", "tap 5", "tap 6", "tap 7", "tap 8"];
        let mut p: Vec<(&'static str, f32)> = NAMES.into_iter().zip(levels).collect();
        p.extend(more);
        Preset::new(name, tags, &p)
    };
    vec![
        rhythm("Three-three-two", &["sync", "rhythmic"], [0.0, 0.0, 0.8, 0.0, 0.0, 0.6, 0.0, 0.45], &[]),
        rhythm("Running down the stairs", &["fading"], [0.8, 0.68, 0.57, 0.47, 0.38, 0.3, 0.23, 0.17], &[("mix", 0.45), ("repeat", 0.0)]),
        rhythm("Swell towards the beat", &["rising"], [0.08, 0.14, 0.22, 0.32, 0.42, 0.54, 0.68, 0.85], &[("repeat", 0.0), ("mix", 0.45)]),
        rhythm("Gallop", &["rhythmic"], [0.0, 0.7, 0.6, 0.0, 0.0, 0.5, 0.42, 0.0], &[("spread", 1.0)]),
        rhythm("Swung hats", &["groove"], [0.6, 0.0, 0.5, 0.4, 0.0, 0.35, 0.3, 0.0], &[("swing", 0.6), ("low cut", 500.0)]),
        rhythm("Wide eighths", &["slow", "wide"], [0.6, 0.0, 0.5, 0.0, 0.42, 0.0, 0.35, 0.0], &[("step", N8 as f32), ("spread", 1.0), ("high cut", 3500.0), ("repeat", 0.6)]),
        rhythm("Dusty cluster", &["short", "texture"], [0.5, 0.45, 0.4, 0.36, 0.32, 0.29, 0.26, 0.23], &[("step", N32 as f32), ("high cut", 4500.0), ("drive", 0.6), ("spread", 1.0)]),
        rhythm("Answer on four", &["sparse"], [0.0, 0.0, 0.0, 0.9, 0.0, 0.0, 0.0, 0.65], &[("step", N8 as f32), ("repeat", 0.5), ("mix", 0.45)]),
    ]
}

// ---- dub -----------------------------------------------------------------

/// One knob: down closes a low-pass, up opens a high-pass, middle is out of
/// the way.
fn sweeper() -> Arc<Patch> {
    let mut b = PatchBuilder::new("sweep filter");
    let x = b.stereo_in();
    let s = b.knob(swing("sweep", 0.0, "Left drowns the echoes, right leaves only their edges."));
    let zero = b.konst(0.0);
    let down = b.min(s, zero);
    let up = b.max(s, zero);
    let one = b.konst(1.0);
    let open = b.add(one, down);
    let low = b.sweep(open, 180.0, 18_000.0);
    let low = b.label(low, "low-pass Hz");
    let high = b.sweep(up, 20.0, 3200.0);
    let high = b.label(high, "high-pass Hz");
    let mut side = |name: &str, x: Sig| {
        let y = b.place(&format!("{name} low-pass"), "svf", Config::default(), wires! { "in": x, "cutoff": low, "resonance": 0.35 });
        b.place(&format!("{name} high-pass"), "svf", Config::default(), wires! { "in": y.out("low"), "cutoff": high, "resonance": 0.35 })
            .out("high")
    };
    let y = Stereo { l: side("left", x.l), r: side("right", x.r) };
    b.stereo_out(y);
    finish(b)
}

/// How much of the input reaches the echo.
fn send() -> Arc<Patch> {
    let mut b = PatchBuilder::new("send");
    let x = b.stereo_in();
    let level = b.knob(percent("send", 0.35, "How much always goes into the echo."));
    let throw = b.knob(switch("throw", false, "Hold to throw a word or a snare into the echo at full level."));
    let g = b.max(level, throw);
    let g = b.soften("by hand", g, 0.02);
    let y = b.times(x, g);
    b.stereo_out(y);
    finish(b)
}

pub fn dub() -> Arc<Patch> {
    let mut b = device("Dub", "delay", "Tape echo into a spring tank, with throw, feedback and sweep made for playing.", 0.34);
    let x = b.stereo_in();
    let y = b.stage("send stage", &send(), x, &[]);
    let n = b.knob(note("note", N8D, N2, "Time between repeats."));
    let secs = b.instance("note length", &note_length(), &[n])[1];
    let echo = b.effect("tape echo", "echo", y, wires! {
        "time l": secs, "time r": secs, "cross": 0.35, "glide": 0.3, "mix": 1.0,
        "feedback": plain("feedback", 0.55, 0.0, 1.1, "Ride it: past 100% the echo feeds itself and howls, safely.").unit(Unit::Percent),
        "low cut": hz("low cut", 180.0, 20.0, 1500.0, "Bass lost with every repeat."),
        "high cut": hz("high cut", 3200.0, 400.0, 12_000.0, "Treble lost with every repeat."),
        "drive": percent("drive", 0.5, "How hot the tape is recorded."),
        "wow": percent("wobble", 0.3, "Unsteady motor."),
        "flutter": 0.2,
    });
    let echo = b.stage("sweep filter", &sweeper(), echo, &[]);
    let echo = b.effect("spring tank", "spring", echo, wires! {
        "decay": 2.4, "drip": 0.7, "drive": 0.3, "width": 0.9,
        "shake": switch("kick", false, "Kicks the tank: thunder on demand."),
        "mix": percent("spring", 0.3, "Echoes splash through the spring."),
    });
    let back = b.knob(db("return", 0.0, -30.0, 12.0, "Level of echo and spring."));
    let wet = b.level("return level", echo, back);
    let through = b.knob(percent("dry", 1.0, "Level of the untouched sound; zero for use on a send."));
    let dry = b.times(x, through);
    let y = b.plus(dry, wet);
    b.stereo_out(y);
    b.section("play", View::Knobs, &["throw", "send", "feedback", "sweep", "kick"], None);
    b.section("tape", View::Scope, &["note", "drive", "wobble", "low cut", "high cut"], Some("tape echo"));
    b.section("spring", View::Space, &["spring"], Some("spring tank"));
    b.section("out", View::Knobs, &["return", "dry"], None);
    finish(b)
}

pub fn dub_presets() -> Vec<Preset> {
    vec![
        Preset::new("Siren alley", &["dub", "classic"], &[("feedback", 0.68), ("spring", 0.4)]),
        Preset::new("Throw only", &["live"], &[("send", 0.0), ("feedback", 0.72), ("return", 1.0)]),
        Preset::new("Snare splash", &["drums", "spring"], &[("note", N16 as f32), ("feedback", 0.3), ("spring", 0.8), ("send", 0.3)]),
        Preset::new("On the edge", &["feedback", "special"], &[("feedback", 1.0), ("send", 0.18), ("high cut", 2200.0), ("drive", 0.7), ("return", -4.0)]),
        Preset::new("Deep below", &["dark"], &[("sweep", -0.55), ("note", N4 as f32), ("feedback", 0.75), ("send", 0.5)]),
        Preset::new("Only the edges", &["thin"], &[("sweep", 0.55), ("feedback", 0.65), ("send", 0.55), ("return", 2.0)]),
        Preset::new("Return track", &["send"], &[("dry", 0.0), ("send", 1.0), ("feedback", 0.6), ("return", -2.0)]),
        Preset::new("Drunken motor", &["wobbly"], &[("wobble", 0.9), ("feedback", 0.6), ("drive", 0.65), ("note", N8 as f32)]),
    ]
}

// ---- rooms ---------------------------------------------------------------

fn predelay(default: f32) -> ParamSpec {
    from_zero(seconds("predelay", default, 0.001, 0.25, "Gap before the space answers; keeps words and hits clear."))
}
fn decay(default: f32, min: f32, max: f32) -> ParamSpec {
    seconds("decay", default, min, max, "Seconds until the space falls silent.")
}
fn width() -> ParamSpec {
    plain("width", 1.0, 0.0, 1.5, "Mono to wider than life.").unit(Unit::Percent)
}
fn damping(default: f32) -> ParamSpec {
    percent("damping", default, "Soft walls: the treble dies sooner.")
}
fn hold() -> ParamSpec {
    switch("freeze", false, "Holds the tail forever and lets nothing in.")
}

pub fn plate() -> Arc<Patch> {
    let mut b = device("Plate", "reverb", "Instant, dense and bright: the classic wash for vocals and snares.", 0.50);
    let x = b.stereo_in();
    let y = b.effect("plate", "plate", x, direct([
        predelay(0.012),
        decay(1.8, 0.2, 20.0),
        percent("size", 0.5, "Tight sheet to huge one."),
        damping(0.32),
        plain("bass", 0.85, 0.25, 2.0, "How long the lows ring compared to the rest.").unit(Unit::Percent),
        percent("zing", 0.5, "Highs run ahead of the lows, as in real steel."),
        plain("motion", 0.4, 0.1, 1.0, "Slow drift that keeps the tail from ringing.").unit(Unit::Percent),
        low_cut(130.0, 1000.0),
        high_cut(14_000.0, 1000.0),
        width(),
        hold(),
        mix(0.25),
    ]));
    b.stereo_out(y);
    b.section("space", View::Space, &["decay", "size", "predelay", "damping", "bass"], Some("plate"));
    b.section("character", View::Knobs, &["zing", "motion", "width", "freeze"], None);
    b.section("mix", View::Knobs, &["low cut", "high cut", "mix"], None);
    finish(b)
}

pub fn plate_presets() -> Vec<Preset> {
    vec![
        Preset::new("Vocal sheen", &["vocal"], &[("predelay", 0.03), ("decay", 1.6), ("low cut", 250.0), ("mix", 0.2)]),
        Preset::new("Snare plate", &["drums", "short"], &[("decay", 0.9), ("size", 0.3), ("predelay", 0.0), ("zing", 0.8), ("mix", 0.25)]),
        Preset::new("Dark steel", &["dark"], &[("decay", 2.6), ("damping", 0.75), ("high cut", 4500.0), ("mix", 0.3)]),
        Preset::new("Long and silver", &["long", "bright"], &[("decay", 6.0), ("size", 0.8), ("damping", 0.15), ("low cut", 300.0), ("mix", 0.32)]),
        Preset::new("Tight shine", &["short", "mix"], &[("decay", 0.45), ("size", 0.15), ("mix", 0.18), ("low cut", 200.0)]),
        Preset::new("Held chord", &["freeze", "special"], &[("decay", 15.0), ("motion", 0.8), ("mix", 0.45), ("low cut", 200.0)]),
    ]
}

pub fn hall() -> Arc<Patch> {
    let mut b = device("Hall", "reverb", "A concert hall around the sound: lush, deep, slow.", 0.58);
    let x = b.stereo_in();
    let y = b.effect("hall", "hall", x, direct([
        predelay(0.022),
        decay(2.6, 0.4, 40.0),
        percent("size", 0.6, "Chapel to arena."),
        damping(0.55),
        plain("bass", 1.15, 0.25, 2.5, "How long the lows ring compared to the rest.").unit(Unit::Percent),
        percent("early", 0.4, "First reflections from stage and walls."),
        percent("diffusion", 0.8, "Separate echoes at first, or instantly smooth."),
        plain("motion", 0.4, 0.05, 1.0, "Slow drift inside the tail.").unit(Unit::Percent),
        low_cut(90.0, 1000.0),
        high_cut(11_000.0, 1000.0),
        width(),
        hold(),
        mix(0.25),
    ]));
    b.stereo_out(y);
    b.section("space", View::Space, &["decay", "size", "predelay", "damping", "bass"], Some("hall"));
    b.section("character", View::Knobs, &["early", "diffusion", "motion", "width", "freeze"], None);
    b.section("mix", View::Knobs, &["low cut", "high cut", "mix"], None);
    finish(b)
}

pub fn hall_presets() -> Vec<Preset> {
    vec![
        Preset::new("Front row", &["orchestral"], &[("decay", 2.0), ("early", 0.7), ("mix", 0.2)]),
        Preset::new("Last row", &["distant"], &[("decay", 3.4), ("early", 0.2), ("predelay", 0.045), ("damping", 0.7), ("mix", 0.45)]),
        Preset::new("Stone vault", &["long"], &[("decay", 7.5), ("size", 0.95), ("bass", 1.5), ("damping", 0.35), ("low cut", 140.0), ("mix", 0.33)]),
        Preset::new("Pad halo", &["pad", "ambient"], &[("decay", 11.0), ("motion", 0.8), ("early", 0.0), ("low cut", 250.0), ("mix", 0.42)]),
        Preset::new("Small chapel", &["short"], &[("decay", 1.3), ("size", 0.1), ("early", 0.55), ("mix", 0.25)]),
        Preset::new("Night fog", &["dark"], &[("decay", 5.0), ("high cut", 2500.0), ("damping", 0.85), ("bass", 1.3), ("low cut", 120.0), ("mix", 0.38)]),
    ]
}

pub fn room() -> Arc<Patch> {
    let mut b = device("Room", "reverb", "A real place with walls: puts dry sounds in the same air.", 0.61);
    let x = b.stereo_in();
    let y = b.effect("room", "room", x, direct([
        plain("size", 6.0, 1.5, 20.0, "Longest wall in metres.").log().unit(Unit::Metres),
        decay(0.55, 0.1, 4.0),
        percent("distance", 0.45, "Close to the player, or far down the room."),
        damping(0.45),
        plain("bass", 1.0, 0.25, 2.5, "How long the lows ring compared to the rest.").unit(Unit::Percent),
        plain("motion", 0.2, 0.0, 1.0, "Slow drift inside the tail.").unit(Unit::Percent),
        low_cut(90.0, 1000.0),
        high_cut(11_000.0, 1000.0),
        width(),
        mix(0.27),
    ]));
    b.stereo_out(y);
    b.section("space", View::Space, &["size", "decay", "distance", "damping", "bass"], Some("room"));
    b.section("character", View::Knobs, &["motion", "width"], None);
    b.section("mix", View::Knobs, &["low cut", "high cut", "mix"], None);
    finish(b)
}

pub fn room_presets() -> Vec<Preset> {
    vec![
        Preset::new("Drum booth", &["drums", "short"], &[("size", 3.5), ("decay", 0.28), ("damping", 0.6), ("mix", 0.25)]),
        Preset::new("Live room", &["drums", "band"], &[("size", 9.0), ("decay", 0.9), ("distance", 0.6), ("mix", 0.33)]),
        Preset::new("Tiled bathroom", &["bright"], &[("size", 2.6), ("decay", 1.1), ("damping", 0.05), ("low cut", 200.0), ("mix", 0.35)]),
        Preset::new("Living room", &["warm", "natural"], &[("size", 5.0), ("decay", 0.4), ("damping", 0.8), ("high cut", 5000.0), ("mix", 0.3)]),
        Preset::new("Empty warehouse", &["large"], &[("size", 20.0), ("decay", 2.8), ("distance", 0.75), ("damping", 0.3), ("mix", 0.33)]),
        Preset::new("One step back", &["mix", "subtle"], &[("size", 5.0), ("decay", 0.35), ("distance", 0.2), ("mix", 0.18)]),
    ]
}

pub fn spring() -> Arc<Patch> {
    let mut b = device("Spring", "reverb", "The boing of a guitar amp: drippy, trashy, lovely.", 0.32);
    let x = b.stereo_in();
    let y = b.effect("tank", "spring", x, wires! {
        "decay": decay(2.0, 0.3, 8.0),
        "tension": percent("tension", 0.5, "Slack and slow to tight and quick."),
        "drip": percent("drip", 0.6, "Plain echo to full boing."),
        "drive": percent("drive", 0.25, "Transformer and tube in front of the tank."),
        "tone": hz("tone", 3800.0, 800.0, 4500.0, "Brightness; springs carry nothing above 4.5 kHz."),
        "low cut": low_cut(150.0, 800.0),
        "width": percent("width", 0.7, "Spread of the four springs."),
        "shake": switch("kick", false, "Kicks the amplifier."),
        "mix": mix(0.28),
    });
    b.stereo_out(y);
    b.section("tank", View::Space, &["decay", "tension", "drip", "kick"], Some("tank"));
    b.section("tone", View::Knobs, &["drive", "tone", "low cut", "width", "mix"], None);
    finish(b)
}

pub fn spring_presets() -> Vec<Preset> {
    vec![
        Preset::new("Surf's up", &["guitar", "wet"], &[("drip", 0.9), ("mix", 0.42), ("tension", 0.6)]),
        Preset::new("Small combo", &["guitar", "subtle"], &[("decay", 1.2), ("tension", 0.75), ("mix", 0.2)]),
        Preset::new("Rocksteady snare", &["drums", "dub"], &[("decay", 1.6), ("drip", 0.7), ("low cut", 350.0), ("mix", 0.35), ("drive", 0.5)]),
        Preset::new("Rusty coil", &["dark", "dirty"], &[("tension", 0.1), ("drive", 0.8), ("tone", 2200.0), ("decay", 3.5)]),
        Preset::new("Long wire", &["long", "special"], &[("decay", 7.0), ("tension", 0.0), ("drip", 1.0), ("mix", 0.38)]),
    ]
}

pub fn gated() -> Arc<Patch> {
    let mut b = device("Gated", "reverb", "Big drums that stop dead, or a reverb that runs backwards.", 0.70);
    let x = b.stereo_in();
    let y = b.effect("burst", "nonlin", x, wires! {
        "length": seconds("length", 0.3, 0.04, 1.5, "How long the burst lasts."),
        "shape": swing("shape", 0.12, "Rising like tape played backwards, flat, or falling."),
        "release": plain("tail", 0.08, 0.005, 0.5, "How abruptly it ends.").unit(Unit::Percent),
        "predelay": predelay(0.0),
        "diffusion": percent("diffusion", 0.75, "Grainy to smooth."),
        "low cut": low_cut(100.0, 1000.0),
        "high cut": high_cut(8500.0, 1000.0),
        "width": width(),
        "mix": mix(0.3),
    });
    b.stereo_out(y);
    b.section("burst", View::Space, &["length", "shape", "tail", "predelay"], Some("burst"));
    b.section("tone", View::Knobs, &["diffusion", "low cut", "high cut", "width", "mix"], None);
    finish(b)
}

pub fn gated_presets() -> Vec<Preset> {
    vec![
        Preset::new("Stadium snare", &["drums", "eighties"], &[("length", 0.38), ("mix", 0.4), ("diffusion", 0.85)]),
        Preset::new("Backwards breath", &["reverse"], &[("shape", -1.0), ("length", 0.6), ("mix", 0.42)]),
        Preset::new("Tight box", &["short", "drums"], &[("length", 0.12), ("mix", 0.32), ("diffusion", 0.5)]),
        Preset::new("Wide clap", &["wide"], &[("length", 0.22), ("width", 1.5), ("low cut", 400.0), ("shape", 0.4)]),
        Preset::new("Slow inhale", &["reverse", "special"], &[("shape", -0.8), ("length", 1.4), ("mix", 0.5), ("high cut", 5000.0)]),
    ]
}

pub fn shimmer() -> Arc<Patch> {
    let mut b = device("Shimmer", "reverb", "Every chord grows a glowing halo of octaves.", 0.80);
    let x = b.stereo_in();
    let y = b.effect("halo", "shimmer", x, wires! {
        "predelay": predelay(0.03),
        "decay": decay(5.0, 0.8, 40.0),
        "size": percent("size", 0.65, "Size of the hall."),
        "shimmer": percent("shimmer", 0.5, "How much of the tail keeps climbing."),
        "pitch": semitones("pitch", 12.0, -12.0, 24.0, "Interval of the halo.").steps(),
        "fifth": percent("fifth", 0.2, "A second halo a fifth up, organ-like."),
        "tone": hz("tone", 5500.0, 1000.0, 14_000.0, "Silky to glassy halo."),
        "damping": damping(0.4),
        "motion": plain("motion", 0.6, 0.1, 1.0, "Slow drift inside the tail.").unit(Unit::Percent),
        "low cut": low_cut(160.0, 1000.0),
        "freeze": hold(),
        "mix": mix(0.28),
    });
    b.stereo_out(y);
    b.section("halo", View::Space, &["shimmer", "pitch", "fifth", "tone"], Some("halo"));
    b.section("hall", View::Knobs, &["decay", "size", "predelay", "damping", "motion", "freeze"], None);
    b.section("mix", View::Knobs, &["low cut", "mix"], None);
    finish(b)
}

pub fn shimmer_presets() -> Vec<Preset> {
    vec![
        Preset::new("Northern lights", &["pad", "ambient"], &[("decay", 9.0), ("shimmer", 0.7), ("mix", 0.38)]),
        Preset::new("Halo on the vocal", &["vocal", "subtle"], &[("decay", 3.0), ("shimmer", 0.35), ("low cut", 350.0), ("mix", 0.18)]),
        Preset::new("Organ loft", &["organ"], &[("fifth", 0.75), ("shimmer", 0.55), ("tone", 3500.0), ("mix", 0.33)]),
        Preset::new("Sinking bells", &["dark", "special"], &[("pitch", -12.0), ("fifth", 0.0), ("shimmer", 0.6), ("low cut", 60.0), ("decay", 6.0)]),
        Preset::new("Glass cathedral", &["bright", "long"], &[("tone", 13_000.0), ("damping", 0.1), ("decay", 14.0), ("shimmer", 0.8), ("mix", 0.38)]),
        Preset::new("Two octaves away", &["thin", "special"], &[("pitch", 24.0), ("shimmer", 0.4), ("decay", 4.0)]),
    ]
}

/// Places the convolution device can be in. Only the chosen one computes:
/// the others get no input and sleep.
const PLACES: [(&str, &str); 6] = [
    ("cathedral", "cathedral 5s"),
    ("stairwell", "stairwell"),
    ("tunnel", "tunnel"),
    ("forest", "forest"),
    ("tin can", "tin can"),
    ("cave", "dark cave"),
];

fn places() -> Arc<Patch> {
    let mut b = PatchBuilder::new("places");
    let x = b.stereo_in();
    let which = b.knob(choice("place", 0, &PLACES.map(|p| p.0), "Where the sound is."));
    let which = b.soften("walk over", which, 0.03);
    let pre = b.knob(predelay(0.0));
    let decay = b.knob(plain("length", 1.0, 0.2, 1.0, "Shortens the echo of the place.").unit(Unit::Percent));
    let wide = b.knob(width());
    let (low, high) = (b.knob(low_cut(100.0, 1000.0)), b.knob(high_cut(12_000.0, 1000.0)));
    let mut sum: Option<Stereo> = None;
    for (k, (name, words)) in PLACES.iter().enumerate() {
        let on = b.near(which, k);
        let on = b.label(on, "here?");
        let into = b.times(x, on);
        let cfg = Config { text: Some(words.to_string()), ..Default::default() };
        let y = b.effect_with(name, "convolve", cfg, into, wires! {
            "predelay": pre, "decay": decay, "width": wide, "low cut": low, "high cut": high, "mix": 1.0,
        });
        sum = Some(match sum {
            Some(s) => b.plus(s, y),
            None => y,
        });
    }
    b.stereo_out(sum.unwrap_or(x));
    finish(b)
}

pub fn convolve() -> Arc<Patch> {
    let mut b = device("Places", "reverb", "Impulse responses of six places, from a cathedral to a tin can.", 0.64);
    let x = b.stereo_in();
    let wet = b.stage("places", &places(), x, &[]);
    let t = b.knob(mix(0.25));
    let y = b.blend_apart("mix with dry", x, wet, t);
    b.stereo_out(y);
    b.section("place", View::Selector, &["place"], None);
    b.section("space", View::Space, &["length", "predelay", "width"], Some("places/cathedral"));
    b.section("mix", View::Knobs, &["low cut", "high cut", "mix"], None);
    finish(b)
}

pub fn convolve_presets() -> Vec<Preset> {
    vec![
        Preset::new("High mass", &["long"], &[("mix", 0.33), ("predelay", 0.03)]),
        Preset::new("Footsteps on the stairs", &["concrete"], &[("place", 1.0), ("mix", 0.3)]),
        Preset::new("Under the river", &["dark"], &[("place", 2.0), ("mix", 0.33), ("high cut", 5000.0)]),
        Preset::new("Clearing in the woods", &["outdoor", "subtle"], &[("place", 3.0), ("mix", 0.4)]),
        Preset::new("Soup can speaker", &["small", "special"], &[("place", 4.0), ("mix", 0.6), ("low cut", 300.0)]),
        Preset::new("Deep cave", &["dark", "long"], &[("place", 5.0), ("mix", 0.35)]),
    ]
}

pub fn cloud() -> Arc<Patch> {
    let mut b = device("Cloud", "reverb", "Scatters the sound into grains and melts them into weather.", 0.74);
    let x = b.stereo_in();
    let y = b.effect("weather", "cloud", x, wires! {
        "grain": seconds("grain", 0.22, 0.02, 1.0, "Dust to long streaks."),
        "density": percent("density", 0.6, "Single drops to a solid wash."),
        "scatter": from_zero(seconds("memory", 0.4, 0.001, 3.0, "How far back the grains reach.")),
        "pitch": semitones("pitch", 0.0, -24.0, 24.0, "Transposes the grains.").steps(),
        "sparkle": percent("sparkle", 0.2, "Some grains jump an octave up."),
        "feedback": plain("feedback", 0.35, 0.0, 0.95, "Grains of grains of grains.").unit(Unit::Percent),
        "decay": decay(3.5, 0.3, 40.0),
        "blur": percent("blur", 0.7, "Bare grains to pure reverb."),
        "low cut": low_cut(120.0, 1000.0),
        "high cut": high_cut(11_000.0, 1000.0),
        "freeze": switch("freeze", false, "Keeps harvesting the same moment forever."),
        "mix": mix(0.33),
    });
    b.stereo_out(y);
    b.section("grains", View::Grains, &["grain", "density", "memory", "pitch", "sparkle"], Some("weather"));
    b.section("space", View::Space, &["decay", "blur", "feedback", "freeze"], Some("weather"));
    b.section("mix", View::Knobs, &["low cut", "high cut", "mix"], None);
    finish(b)
}

pub fn cloud_presets() -> Vec<Preset> {
    vec![
        Preset::new("Soft weather", &["ambient", "pad"], &[("grain", 0.35), ("blur", 0.85), ("mix", 0.4)]),
        Preset::new("Rain on glass", &["bright", "texture"], &[("grain", 0.04), ("density", 0.35), ("blur", 0.25), ("sparkle", 0.6), ("mix", 0.4)]),
        Preset::new("Low storm", &["dark"], &[("pitch", -12.0), ("grain", 0.5), ("feedback", 0.6), ("high cut", 3000.0), ("low cut", 60.0), ("mix", 0.4)]),
        Preset::new("Memory of a minute ago", &["long"], &[("memory", 3.0), ("density", 0.5), ("decay", 8.0), ("mix", 0.42)]),
        Preset::new("Rising steam", &["special"], &[("pitch", 7.0), ("feedback", 0.75), ("sparkle", 0.4), ("grain", 0.18), ("mix", 0.38)]),
        Preset::new("Broken mirror", &["glitch"], &[("blur", 0.0), ("grain", 0.08), ("density", 0.45), ("memory", 1.2), ("mix", 0.5)]),
    ]
}
