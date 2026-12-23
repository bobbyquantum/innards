//! Whole mixer strips in one device: channel, master bus, lead vocal.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Patch, PatchBuilder, Unit, View};

use super::parts::*;
use super::voice::tuner;
use crate::Preset;

// ---- channel -------------------------------------------------------------

fn channel_eq() -> Arc<Patch> {
    let mut b = PatchBuilder::new("low cut and tone");
    let x = b.stereo_in();
    let y = b.effect_with("eq", "eq8", mode(1), x, wires! {
        "low cut": hz("low cut", 10.0, 10.0, 600.0, "Removes rumble below; off when fully down."),
        "low freq": 110.0,
        "low gain": db("low", 0.0, -12.0, 12.0, "Bass."),
        "freq 2": hz("mid freq", 900.0, 200.0, 6000.0, "Where the middle control works."),
        "gain 2": db("mid", 0.0, -12.0, 12.0, "Lifts or scoops the middle."),
        "q 2": 0.8,
        "high freq": 7500.0,
        "high gain": db("high", 0.0, -12.0, 12.0, "Treble."),
    });
    b.stereo_out(y);
    finish(b)
}

/// One knob from open to firmly held, makeup included.
fn channel_comp() -> Arc<Patch> {
    let mut b = PatchBuilder::new("one-knob compressor");
    let x = b.stereo_in();
    let amount = b.knob(percent("compress", 0.3, "One knob from open to firmly held."));
    let punch = b.knob(percent("punch", 0.5, "How much of each hit gets through before the compressor grabs."));
    let threshold = b.span(amount, -10.0, -38.0);
    let threshold = b.label(threshold, "threshold");
    let ratio = b.sweep(amount, 1.2, 7.0);
    let ratio = b.label(ratio, "ratio");
    let attack = b.sweep(punch, 0.001, 0.05);
    let attack = b.label(attack, "attack");
    let up = b.instance1("automatic makeup", &automatic_makeup(), &[threshold, ratio]);
    let y = b.effect("comp", "comp", x, wires! {
        "threshold": threshold, "ratio": ratio, "attack": attack, "makeup": up,
        "knee": 8.0, "release": 0.11, "auto": 0.5, "side hp": 80.0,
    });
    b.stereo_out(y);
    finish(b)
}

fn channel_drive() -> Arc<Patch> {
    let mut b = PatchBuilder::new("drive");
    let x = b.stereo_in();
    let y = b.effect("sat", "sat", x, wires! {
        "drive": db("drive", 3.0, 0.0, 24.0, "Harmonics: a warm console to an angry one."),
        "curve": plain("character", 0.7, 0.0, 2.0, "Soft, tube, hard."),
        "bias": 0.15,
    });
    b.stereo_out(y);
    finish(b)
}

pub fn channel() -> Arc<Patch> {
    let mut b = device("Channel", "mixing", "Low cut, EQ, compressor and drive: a whole console strip.", 0.57);
    let x = b.stereo_in();
    let y = b.stage("tone", &channel_eq(), x, &[]);
    let y = b.stage("compressor", &channel_comp(), y, &[]);
    let y = b.stage("drive stage", &channel_drive(), y, &[]);
    let g = b.knob(db("output", 0.0, -24.0, 12.0, "Level into the mix."));
    let y = b.level("volume", y, g);
    b.stereo_out(y);
    b.section("tone", View::Eq, &["low cut", "low", "mid freq", "mid", "high"], Some("tone/eq"));
    b.section("compressor", View::Reduction, &["compress", "punch"], Some("compressor/comp"));
    b.section("drive", View::Knobs, &["drive", "character"], None);
    b.section("out", View::Knobs, &["output"], None);
    finish(b)
}

pub fn channel_presets() -> Vec<Preset> {
    vec![
        Preset::new("Kick", &["drums"], &[
            ("low cut", 28.0), ("low", 3.0), ("mid freq", 380.0), ("mid", -5.0), ("high", 2.0), ("compress", 0.35),
            ("punch", 0.85), ("drive", 6.0),
        ]),
        Preset::new("Snare", &["drums"], &[
            ("low cut", 90.0), ("mid freq", 1100.0), ("mid", 1.5), ("high", 3.0), ("compress", 0.45), ("punch", 0.75),
            ("drive", 8.0),
        ]),
        Preset::new("Bass", &["bass"], &[
            ("low cut", 30.0), ("low", 1.5), ("mid freq", 700.0), ("mid", 2.0), ("compress", 0.6), ("punch", 0.5),
            ("drive", 9.0), ("character", 1.0),
        ]),
        Preset::new("Lead vocal", &["vocal"], &[
            ("low cut", 90.0), ("low", -1.5), ("mid freq", 3000.0), ("mid", 2.0), ("high", 3.0), ("compress", 0.55),
            ("punch", 0.3), ("drive", 4.0),
        ]),
        Preset::new("Keys in the pocket", &["keys"], &[
            ("low cut", 120.0), ("low", -2.0), ("mid freq", 450.0), ("mid", -2.5), ("high", 1.5), ("compress", 0.3),
        ]),
        Preset::new("Guitar edge", &["guitar"], &[
            ("low cut", 100.0), ("mid freq", 1800.0), ("mid", 3.0), ("compress", 0.4), ("drive", 14.0), ("character", 1.2),
        ]),
        Preset::new("Pushed console", &["hard", "loud"], &[
            ("compress", 0.6), ("punch", 0.7), ("drive", 18.0), ("character", 1.6), ("high", 1.5), ("output", -3.5),
        ]),
        Preset::new("Clean trim", &["neutral"], &[("low cut", 35.0), ("compress", 0.12), ("drive", 0.0)]),
    ]
}

// ---- master --------------------------------------------------------------

fn master_tone() -> Arc<Patch> {
    let mut b = PatchBuilder::new("tone");
    let x = b.stereo_in();
    let tilt = b.knob(db("tilt", 0.0, -6.0, 6.0, "Turns the whole balance darker or brighter."));
    let mut side = |key: &str, x| b.place(key, "tilt", Config::default(), wires! { "in": x, "tilt": tilt }).first();
    let x = Stereo { l: side("tilt left", x.l), r: side("tilt right", x.r) };
    let y = b.effect_with("eq", "eq8", mode(1), x, wires! {
        "low cut": 22.0,
        "low freq": 85.0,
        "low gain": db("weight", 0.0, -6.0, 6.0, "The foundation under 100 Hz."),
        "high freq": 9500.0,
        "high gain": db("air", 0.0, -6.0, 6.0, "The sheen on top."),
    });
    b.stereo_out(y);
    finish(b)
}

fn master_glue() -> Arc<Patch> {
    let mut b = PatchBuilder::new("glue");
    let x = b.stereo_in();
    let amount = b.knob(percent("glue", 0.35, "Pulls the mix together; high settings pump."));
    let threshold = b.span(amount, -8.0, -30.0);
    let threshold = b.label(threshold, "threshold");
    let ratio = b.konst(2.0);
    let ratio = b.label(ratio, "ratio");
    let up = b.instance1("automatic makeup", &automatic_makeup(), &[threshold, ratio]);
    let y = b.effect("comp", "glue", x, wires! {
        "threshold": threshold, "ratio": ratio, "makeup": up,
        "attack": 0.02, "release": 0.12, "side hp": 100.0, "color": amount,
    });
    b.stereo_out(y);
    finish(b)
}

fn master_density() -> Arc<Patch> {
    let mut b = PatchBuilder::new("density");
    let x = b.stereo_in();
    let depth = b.knob(percent("density", 0.12, "Evens out bass, middle and treble separately; a little goes far."));
    // The kernel's own range is far more than a master can take.
    let gentle = b.scale(depth, 0.6);
    let gentle = b.label(gentle, "gentler");
    let trim = b.scale(depth, -3.5);
    let trim = b.label(trim, "loudness it adds");
    let y = b.effect("bands", "multiband", x, wires! {
        "depth": gentle, "output": trim, "time": 1.6, "low split": 140.0, "high split": 3000.0,
    });
    b.stereo_out(y);
    finish(b)
}

/// The clipper works 18 dB further down than the knobs say: that leaves it
/// room above the ceiling, so that it can stand by without touching anything.
const SHAVE_ROOM: f32 = 18.0;

/// First a blade, then a limiter, both after everything that filters: a filter
/// behind a clipper turns its flat tops into new peaks, and the limiter would
/// have to turn the whole mix down for them.
fn master_loudness() -> Arc<Patch> {
    let mut b = PatchBuilder::new("loudness");
    let x = b.stereo_in();
    let push = b.knob(db("loudness", 3.0, 0.0, 15.0, "Pushes the finished mix towards the ceiling."));
    let ceiling = b.knob(db("ceiling", -1.0, -6.0, 0.0, "The loudest any peak may get."));
    let shave = b.knob(percent("shave", 0.0, "Who makes it loud: at 0 the limiter alone, smooth but softer on drums; up, peaks are shaved off first and hits stay hard."));
    let down = b.offset(push, -SHAVE_ROOM);
    let x = b.level("into the blade", x, down);
    let above = b.span(shave, 0.0, -SHAVE_ROOM);
    let edge = b.add(ceiling, above);
    let edge = b.label(edge, "where the blade sits");
    let y = b.effect("clipper", "clipper", x, wires! { "drive": 0.0, "ceiling": edge, "soft": 0.35 });
    let y = b.effect("limiter", "limiter", y, wires! { "gain": SHAVE_ROOM, "ceiling": ceiling, "release": 0.09 });
    b.stereo_out(y);
    finish(b)
}

pub fn master() -> Arc<Patch> {
    let mut b = device("Master", "mixing", "The last stop: tone, glue, density, width and loudness.", 0.13);
    let x = b.stereo_in();
    let y = b.stage("tone", &master_tone(), x, &[]);
    let y = b.stage("glue stage", &master_glue(), y, &[]);
    let y = b.stage("density stage", &master_density(), y, &[]);
    let width = b.knob(plain("width", 1.05, 0.0, 1.6, "Narrow to wide.").unit(Unit::Percent));
    let below = b.knob(hz("mono below", 90.0, 20.0, 400.0, "Keeps the bass in the middle, where club systems want it."));
    let y = b.stage("image", &image(), y, &[width, below]);
    let y = b.stage("loudness stage", &master_loudness(), y, &[]);
    b.stereo_out(y);
    b.section("tone", View::Eq, &["tilt", "weight", "air"], Some("tone/eq"));
    b.section("glue", View::Reduction, &["glue"], Some("glue stage/comp"));
    b.section("density", View::Bands, &["density"], Some("density stage/bands"));
    b.section("image", View::Knobs, &["width", "mono below"], None);
    b.section("loudness", View::Reduction, &["loudness", "ceiling", "shave"], Some("loudness stage/limiter"));
    finish(b)
}

pub fn master_presets() -> Vec<Preset> {
    vec![
        Preset::new("Gentle finish", &["gentle"], &[("glue", 0.25), ("density", 0.05), ("loudness", 2.0), ("air", 0.7)]),
        Preset::new("Pop, ready to go", &["loud", "bright"], &[
            ("tilt", 0.5), ("weight", 1.0), ("air", 1.5), ("glue", 0.45), ("density", 0.3), ("width", 1.15), ("loudness", 6.0),
        ]),
        Preset::new("Club system", &["loud", "dance"], &[
            ("weight", 2.0), ("air", 1.0), ("glue", 0.5), ("density", 0.35), ("mono below", 130.0), ("loudness", 7.5),
            ("ceiling", -0.5),
        ]),
        Preset::new("Warm vinyl cut", &["warm"], &[
            ("tilt", -1.5), ("weight", 1.0), ("glue", 0.5), ("density", 0.1), ("width", 0.95), ("mono below", 180.0),
            ("loudness", 3.0),
        ]),
        Preset::new("Wide screen", &["wide"], &[("air", 2.0), ("width", 1.35), ("glue", 0.2), ("loudness", 2.0)]),
        Preset::new("Quiet and open", &["dynamic"], &[("glue", 0.1), ("density", 0.0), ("loudness", 0.0), ("ceiling", -2.0)]),
        Preset::new("Hit the red", &["loud", "special"], &[
            ("glue", 0.7), ("density", 0.6), ("loudness", 11.0), ("ceiling", -0.3),
        ]),
    ]
}

// ---- vocal ---------------------------------------------------------------

/// Low cut and voicing EQ, with a fast compressor on the hiss alone.
fn vocal_clean() -> Arc<Patch> {
    let mut b = PatchBuilder::new("clean and bright");
    let x = b.stereo_in();
    let y = b.effect_with("eq", "eq8", mode(1), x, wires! {
        "low cut": hz("low cut", 85.0, 20.0, 400.0, "Removes rumble and breath thumps."),
        "freq 1": 300.0,
        "gain 1": db("body", -1.0, -8.0, 8.0, "Chest and warmth, or mud."),
        "freq 3": 3400.0,
        "gain 3": db("presence", 1.5, -8.0, 8.0, "Brings the words forward."),
        "high freq": 10_000.0,
        "high gain": db("air", 2.5, -8.0, 10.0, "Breath and shine."),
    });
    let y = b.stage("de-esser", &de_esser(), y, &[]);
    b.stereo_out(y);
    finish(b)
}

/// Splits off everything above 5 kHz and holds it down when it jumps out.
fn de_esser() -> Arc<Patch> {
    let mut b = PatchBuilder::new("de-esser");
    let x = b.stereo_in();
    let amount = b.knob(percent("de-ess", 0.45, "Tames sharp s and t sounds."));
    let split = b.place("split at 5 kHz", "crossover", Config::default(), wires! {
        "left": x.l, "right": x.r, "low split": 700.0, "high split": 5000.0,
    });
    let threshold = b.span(amount, -14.0, -46.0);
    let threshold = b.label(threshold, "threshold");
    let ratio = b.span(amount, 1.0, 7.0);
    let ratio = b.label(ratio, "ratio");
    let hiss = Stereo { l: split.out("high l"), r: split.out("high r") };
    let hiss = b.effect("hold the hiss", "comp", hiss, wires! {
        "threshold": threshold, "ratio": ratio, "knee": 6.0, "attack": 0.0006, "release": 0.05, "auto": 0.0, "rms": 0.0,
    });
    let rest = Stereo { l: b.add(split.out("low l"), split.out("mid l")), r: b.add(split.out("low r"), split.out("mid r")) };
    let y = b.plus(rest, hiss);
    b.stereo_out(y);
    finish(b)
}

/// A fast compressor for the peaks into a slow one for the phrases.
fn vocal_comp() -> Arc<Patch> {
    let mut b = PatchBuilder::new("two compressors");
    let x = b.stereo_in();
    let amount = b.knob(percent("compress", 0.45, "Keeps every word equally close."));
    let peaks = b.span(amount, -8.0, -24.0);
    let peaks = b.label(peaks, "peak threshold");
    let y = b.effect("catch peaks", "comp", x, wires! {
        "threshold": peaks, "ratio": 4.0, "attack": 0.002, "release": 0.05, "auto": 0.0, "side hp": 120.0,
    });
    let threshold = b.span(amount, -12.0, -36.0);
    let threshold = b.label(threshold, "phrase threshold");
    let ratio = b.konst(2.5);
    let ratio = b.label(ratio, "ratio");
    let up = b.instance1("automatic makeup", &automatic_makeup(), &[threshold, ratio]);
    let y = b.effect("ride phrases", "comp", y, wires! {
        "threshold": threshold, "ratio": ratio, "makeup": up, "attack": 0.02, "release": 0.25, "knee": 12.0,
        "side hp": 120.0,
    });
    b.stereo_out(y);
    finish(b)
}

fn vocal_delay() -> Arc<Patch> {
    let mut b = PatchBuilder::new("delay");
    let x = b.stereo_in();
    let time = b.knob(note("delay time", N4, N2, "Length of the echo in notes."));
    let time = b.instance("note length", &note_length(), &[time])[1];
    let y = b.effect("echo", "echo", x, wires! {
        "time l": time, "time r": time, "cross": 1.0, "low cut": 280.0, "high cut": 4200.0, "drive": 0.2,
        "feedback": percent("delay repeats", 0.3, "How long the echoes go on."),
        "duck": 0.6,
        "mix": percent("delay", 0.1, "Echo in the gaps between the words."),
    });
    b.stereo_out(y);
    finish(b)
}

fn vocal_plate() -> Arc<Patch> {
    let mut b = PatchBuilder::new("plate");
    let x = b.stereo_in();
    let y = b.effect("plate reverb", "plate", x, wires! {
        "predelay": 0.025, "low cut": 220.0, "high cut": 11_000.0,
        "decay": seconds("plate decay", 1.6, 0.3, 8.0, "How long the plate rings."),
        "mix": percent("plate", 0.14, "Space behind the voice."),
    });
    b.stereo_out(y);
    finish(b)
}

pub fn vocal() -> Arc<Patch> {
    let mut b = device("Vocal", "voice", "A finished lead vocal: tuned, polished, held in place and set in a space.", 0.93);
    let x = b.stereo_in();
    let y = b.stage("tuning", &tuner(0.03, 0.25, false), x, &[]);
    let y = b.stage("clean and bright", &vocal_clean(), y, &[]);
    let y = b.stage("compression", &vocal_comp(), y, &[]);
    let double = b.knob(percent("double", 0.25, "Two quiet copies left and right, as if sung again."));
    let y = b.stage("doubler", &doubler(), y, &[double]);
    let y = b.stage("delay stage", &vocal_delay(), y, &[]);
    let y = b.stage("plate stage", &vocal_plate(), y, &[]);
    let g = b.knob(db("output", 0.0, -24.0, 12.0, "Level into the mix."));
    let y = b.level("volume", y, g);
    b.stereo_out(y);
    b.section("tuning", View::Pitch, &["key", "scale", "speed", "humanise", "tuning amount"], Some("tuning/autotune"));
    b.section("clean", View::Eq, &["low cut", "body", "presence", "air", "de-ess"], Some("clean and bright/eq"));
    b.section("compression", View::Reduction, &["compress"], Some("compression/ride phrases"));
    b.section("space", View::Space, &["double", "delay", "delay time", "delay repeats", "plate", "plate decay"], None);
    b.section("out", View::Knobs, &["output"], None);
    finish(b)
}

pub fn vocal_presets() -> Vec<Preset> {
    vec![
        Preset::new("Modern pop lead", &["pop", "bright"], &[
            ("speed", 0.015), ("humanise", 0.15), ("air", 5.0), ("presence", 2.5), ("compress", 0.6), ("double", 0.35),
            ("delay", 0.12), ("plate", 0.12),
        ]),
        Preset::new("Hard tuned", &["trap", "robotic"], &[
            ("speed", 0.0), ("humanise", 0.0), ("air", 4.0), ("compress", 0.7), ("double", 0.45), ("delay", 0.16),
            ("delay time", N8D as f32), ("delay repeats", 0.4), ("plate", 0.16),
        ]),
        Preset::new("Close and honest", &["dry", "natural"], &[
            ("tuning amount", 0.5), ("speed", 0.12), ("humanise", 0.6), ("body", 1.0), ("air", 1.5), ("compress", 0.35),
            ("double", 0.0), ("delay", 0.0), ("plate", 0.07), ("plate decay", 0.8),
        ]),
        Preset::new("Ballad", &["long", "warm"], &[
            ("speed", 0.07), ("humanise", 0.5), ("compress", 0.5), ("double", 0.15), ("delay", 0.1), ("delay time", N2 as f32),
            ("plate", 0.26), ("plate decay", 3.2),
        ]),
        Preset::new("Backing group", &["wide", "backing"], &[
            ("low cut", 180.0), ("body", -3.0), ("presence", -1.0), ("air", 4.0), ("de-ess", 0.7), ("compress", 0.75),
            ("double", 1.0), ("plate", 0.24), ("output", -2.0),
        ]),
        Preset::new("Late-night radio", &["dark", "lofi"], &[
            ("low cut", 200.0), ("body", 2.5), ("presence", 3.0), ("air", -5.0), ("compress", 0.85), ("double", 0.1),
            ("delay", 0.14), ("delay time", N8 as f32), ("plate", 0.1),
        ]),
        Preset::new("Washed away", &["ambient"], &[
            ("speed", 0.05), ("double", 0.6), ("delay", 0.32), ("delay time", N4 as f32), ("delay repeats", 0.6),
            ("plate", 0.42), ("plate decay", 5.5),
        ]),
        Preset::new("Spoken word", &["speech"], &[
            ("tuning amount", 0.0), ("low cut", 95.0), ("body", 0.5), ("presence", 2.5), ("de-ess", 0.6), ("compress", 0.6),
            ("double", 0.0), ("delay", 0.0), ("plate", 0.0),
        ]),
    ]
}
