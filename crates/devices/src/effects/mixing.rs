//! Tools for balancing a mix: tone, dynamics, level and image.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Patch, PatchBuilder, Sig, Unit, View};

use super::parts::*;
use crate::Preset;

// ---- eq ------------------------------------------------------------------

pub fn eq() -> Arc<Patch> {
    let mut b = device("EQ", "eq", "Eight bands to carve, lift and clean anything.", 0.55);
    let x = b.stereo_in();
    let mut knobs = vec![
        hz("low cut", 10.0, 10.0, 1000.0, "Removes everything below; off when fully down."),
        hz("low freq", 100.0, 20.0, 1000.0, "Where the low shelf begins."),
        db("low gain", 0.0, -18.0, 18.0, "Lifts or lowers the bass."),
    ];
    let bells = [
        (200.0, "Warmth and mud live around here."),
        (600.0, "Body, and the boxy sound of small rooms."),
        (2000.0, "Attack and intelligibility."),
        (5000.0, "Presence, bite and harshness."),
    ];
    for (i, (f, doc)) in bells.iter().enumerate() {
        let k = i + 1;
        knobs.push(hz(&format!("freq {k}"), *f, 20.0, 20_000.0, doc));
        knobs.push(db(&format!("gain {k}"), 0.0, -18.0, 18.0, "Lifts or lowers the region around this bell."));
        knobs.push(plain(&format!("q {k}"), 0.7, 0.1, 18.0, "Wide and gentle to narrow and surgical.").log());
    }
    knobs.extend([
        hz("high freq", 8000.0, 1000.0, 20_000.0, "Where the high shelf begins."),
        db("high gain", 0.0, -18.0, 18.0, "Lifts or lowers the air on top."),
        hz("high cut", 22_000.0, 500.0, 22_000.0, "Removes everything above; off when fully up."),
        db("output", 0.0, -18.0, 18.0, "Makes up for level gained or lost."),
    ]);
    let y = b.effect_with("eq", "eq8", mode(1), x, direct(knobs));
    b.stereo_out(y);
    b.section("Low and high", View::Eq, &["low cut", "low freq", "low gain", "high freq", "high gain", "high cut"], Some("eq"));
    b.section("bell 1", View::Knobs, &["freq 1", "gain 1", "q 1"], None);
    b.section("bell 2", View::Knobs, &["freq 2", "gain 2", "q 2"], None);
    b.section("bell 3", View::Knobs, &["freq 3", "gain 3", "q 3"], None);
    b.section("bell 4", View::Knobs, &["freq 4", "gain 4", "q 4"], None);
    b.section("out", View::Knobs, &["output"], None);
    finish(b)
}

pub fn eq_presets() -> Vec<Preset> {
    vec![
        Preset::new("Vocal clarity", &["vocal", "bright"], &[
            ("low cut", 90.0), ("freq 1", 260.0), ("gain 1", -3.0), ("q 1", 1.1), ("freq 3", 3200.0),
            ("gain 3", 2.5), ("high freq", 10_000.0), ("high gain", 3.0),
        ]),
        Preset::new("Kick weight", &["drums", "bass"], &[
            ("low cut", 28.0), ("freq 1", 58.0), ("gain 1", 4.0), ("q 1", 1.4), ("freq 2", 330.0), ("gain 2", -5.0),
            ("q 2", 1.2), ("freq 4", 3800.0), ("gain 4", 3.5), ("output", -1.5),
        ]),
        Preset::new("Snare crack", &["drums"], &[
            ("low cut", 100.0), ("freq 1", 200.0), ("gain 1", 3.0), ("q 1", 1.6), ("freq 2", 480.0), ("gain 2", -3.0),
            ("freq 4", 4800.0), ("gain 4", 4.0), ("output", -1.0),
        ]),
        Preset::new("Make room for bass", &["cut"], &[
            ("low cut", 170.0), ("freq 1", 320.0), ("gain 1", -2.5), ("q 1", 0.9),
        ]),
        Preset::new("Open the ceiling", &["bright", "mix"], &[
            ("high freq", 9500.0), ("high gain", 4.0), ("freq 4", 3500.0), ("gain 4", -1.0),
        ]),
        Preset::new("Warm and round", &["warm", "dark"], &[
            ("low freq", 140.0), ("low gain", 2.5), ("freq 4", 3800.0), ("gain 4", -2.5), ("high gain", -3.0),
        ]),
        Preset::new("Smile", &["mix"], &[
            ("low freq", 85.0), ("low gain", 3.0), ("freq 2", 650.0), ("gain 2", -3.0), ("q 2", 0.5),
            ("high gain", 3.0),
        ]),
        Preset::new("Kitchen telephone", &["lofi", "special"], &[
            ("low cut", 420.0), ("high cut", 3300.0), ("freq 3", 1500.0), ("gain 3", 7.0), ("q 3", 1.2),
            ("output", 2.0),
        ]),
    ]
}

// ---- compressors ---------------------------------------------------------

/// Shared level knobs of the compressors.
fn makeup(b: &mut PatchBuilder, threshold: Sig, ratio: Sig, default_on: bool) -> Sig {
    let auto = b.instance1("automatic makeup", &automatic_makeup(), &[threshold, ratio]);
    let on = b.knob(switch("auto gain", default_on, "Adds back the loudness that compression takes away."));
    let auto = b.mul(auto, on);
    let auto = b.label(auto, "if on");
    let hand = b.knob(db("gain", 0.0, -12.0, 18.0, "Level after compression."));
    let sum = b.add(auto, hand);
    b.label(sum, "makeup dB")
}

pub fn comp() -> Arc<Patch> {
    let mut b = device("Compressor", "dynamics", "Evens out a performance, or makes it breathe.", 0.60);
    let x = b.stereo_in();
    let side = b.side_in();
    let threshold = b.knob(db("threshold", -20.0, -60.0, 0.0, "Louder than this gets turned down."));
    let ratio = b.knob(plain("ratio", 3.0, 1.0, 20.0, "How firmly: 2 is gentle, 10 is a wall.").log().unit(Unit::Ratio));
    let up = makeup(&mut b, threshold, ratio, true);
    let listen = b.knob(sidechain());
    let y = b.effect("comp", "comp", x, wires! {
        "side l": side.l, "side r": side.r, "use side": listen, "threshold": threshold, "ratio": ratio,
        "makeup": up,
        "knee": db("knee", 8.0, 0.0, 24.0, "Hard corner or gradual onset."),
        "attack": seconds("attack", 0.012, 0.0001, 0.2, "Slow lets the hit through, fast flattens it."),
        "release": seconds("release", 0.12, 0.01, 2.0, "Short pumps and adds density, long stays invisible."),
        "side hp": hz("ignore below", 60.0, 20.0, 500.0, "Bass under this does not trigger the compressor."),
        "mix": percent("mix", 1.0, "Below 100% the untouched sound is blended in: parallel compression."),
    });
    let y = b.guard(y);
    b.stereo_out(y);
    b.section("reduction", View::Reduction, &["threshold", "ratio", "knee"], Some("comp"));
    b.section("timing", View::Knobs, &["attack", "release"], None);
    b.section("detector", View::Knobs, &["ignore below", "sidechain"], None);
    b.section("level", View::Knobs, &["auto gain", "gain", "mix"], None);
    finish(b)
}

pub fn comp_presets() -> Vec<Preset> {
    vec![
        Preset::new("Steady vocal", &["vocal"], &[
            ("threshold", -24.0), ("ratio", 3.5), ("attack", 0.006), ("release", 0.09), ("ignore below", 110.0),
        ]),
        Preset::new("Drum punch", &["drums", "punch"], &[
            ("threshold", -22.0), ("ratio", 4.0), ("attack", 0.03), ("release", 0.08), ("knee", 4.0),
        ]),
        Preset::new("Bass on rails", &["bass"], &[
            ("threshold", -26.0), ("ratio", 5.0), ("attack", 0.018), ("release", 0.2), ("ignore below", 20.0),
        ]),
        Preset::new("New York parallel", &["drums", "dense"], &[
            ("threshold", -36.0), ("ratio", 9.0), ("attack", 0.002), ("release", 0.09), ("mix", 0.35), ("gain", -2.0),
        ]),
        Preset::new("Barely there", &["mix", "gentle"], &[
            ("threshold", -19.0), ("ratio", 1.6), ("knee", 18.0), ("attack", 0.03), ("release", 0.25),
        ]),
        Preset::new("Squeezed flat", &["dense", "special"], &[
            ("threshold", -34.0), ("ratio", 14.0), ("knee", 3.0), ("attack", 0.0008), ("release", 0.05), ("gain", -2.0),
        ]),
        Preset::new("Duck under the kick", &["sidechain", "pump"], &[
            ("sidechain", 1.0), ("threshold", -24.0), ("ratio", 4.0), ("attack", 0.002), ("release", 0.16),
            ("ignore below", 20.0), ("auto gain", 0.0),
        ]),
    ]
}

pub fn glue() -> Arc<Patch> {
    let mut b = device("Glue", "dynamics", "Bus compressor that makes separate tracks sound like one record.", 0.63);
    let x = b.stereo_in();
    let side = b.side_in();
    let threshold = b.knob(db("threshold", -20.0, -40.0, 0.0, "Lower holds the mix tighter."));
    let ratio = b.knob(plain("ratio", 2.0, 1.5, 10.0, "2 for a mix, 4 for drums, 10 to flatten.").log().unit(Unit::Ratio));
    let up = makeup(&mut b, threshold, ratio, true);
    let listen = b.knob(sidechain());
    let y = b.effect("glue", "glue", x, wires! {
        "side l": side.l, "side r": side.r, "use side": listen, "threshold": threshold, "ratio": ratio,
        "makeup": up,
        "attack": seconds("attack", 0.01, 0.0001, 0.05, "Slower lets more punch through."),
        "release": seconds("release", 0.1, 0.02, 1.2, "How quickly it lets go."),
        "auto": percent("auto release", 1.0, "Lets long loud passages recover slowly, so nothing pumps."),
        "side hp": hz("ignore below", 80.0, 20.0, 500.0, "Bass under this does not push the whole mix down."),
        "color": percent("colour", 0.25, "Warmth of the output stage."),
        "mix": percent("mix", 1.0, "Below 100% the untouched mix is blended in."),
    });
    let y = b.guard(y);
    b.stereo_out(y);
    b.section("reduction", View::Reduction, &["threshold", "ratio"], Some("glue"));
    b.section("timing", View::Knobs, &["attack", "release", "auto release"], None);
    b.section("detector", View::Knobs, &["ignore below", "sidechain"], None);
    b.section("level", View::Knobs, &["colour", "auto gain", "gain", "mix"], None);
    finish(b)
}

pub fn glue_presets() -> Vec<Preset> {
    vec![
        Preset::new("Mix bus", &["mix", "gentle"], &[("threshold", -18.0), ("attack", 0.03), ("release", 0.1)]),
        Preset::new("Drum room", &["drums"], &[
            ("threshold", -24.0), ("ratio", 4.0), ("attack", 0.01), ("release", 0.1), ("auto release", 0.0),
        ]),
        Preset::new("Tight synths", &["synth"], &[
            ("threshold", -24.0), ("ratio", 4.0), ("attack", 0.001), ("release", 0.2), ("colour", 0.4),
        ]),
        Preset::new("Warm tape bus", &["warm", "mix"], &[("threshold", -20.0), ("ratio", 1.6), ("colour", 0.8)]),
        Preset::new("Pumping loop", &["pump", "drums"], &[
            ("threshold", -30.0), ("ratio", 10.0), ("attack", 0.003), ("release", 0.13), ("auto release", 0.0),
        ]),
        Preset::new("Parallel smash", &["dense"], &[
            ("threshold", -36.0), ("ratio", 10.0), ("attack", 0.0003), ("release", 0.06), ("auto release", 0.2),
            ("mix", 0.4), ("gain", -3.0),
        ]),
    ]
}

// ---- peaks ---------------------------------------------------------------

/// Turns the output down by what was pushed in, so that only the character
/// of the effect remains audible.
fn level_match(b: &mut PatchBuilder, x: Stereo, push: Sig, on: bool) -> Stereo {
    let on = b.knob(switch("level match", on, "Takes the added loudness off again, so you judge the sound and not the level."));
    let back = b.mul(push, on);
    let back = b.scale(back, -1.0);
    let back = b.label(back, "undo the push");
    b.level("matched", x, back)
}

pub fn limiter() -> Arc<Patch> {
    let mut b = device("Limiter", "dynamics", "Louder without ever going over; invisible until pushed hard.", 0.66);
    let x = b.stereo_in();
    let push = b.knob(db("push", 0.0, 0.0, 24.0, "Drives the sound against the ceiling: louder and denser."));
    let y = b.effect("limiter", "limiter", x, wires! {
        "gain": push,
        "ceiling": db("ceiling", -1.0, -12.0, 0.0, "Nothing gets louder than this."),
        "release": seconds("release", 0.08, 0.005, 1.0, "Short is loud and gritty, long is smooth."),
    });
    let y = level_match(&mut b, y, push, false);
    b.stereo_out(y);
    b.section("limit", View::Reduction, &["push", "ceiling", "release", "level match"], Some("limiter"));
    finish(b)
}

pub fn limiter_presets() -> Vec<Preset> {
    vec![
        Preset::new("Safety net", &["mix"], &[("ceiling", -0.5)]),
        Preset::new("Streaming master", &["master"], &[("push", 4.0), ("ceiling", -1.0), ("release", 0.12)]),
        Preset::new("Loud club", &["master", "loud"], &[("push", 8.0), ("ceiling", -0.3), ("release", 0.05)]),
        Preset::new("Drum brick", &["drums", "dense"], &[("push", 10.0), ("ceiling", -4.0), ("release", 0.02)]),
        Preset::new("Smooth pad hold", &["gentle"], &[("push", 6.0), ("ceiling", -3.0), ("release", 0.6)]),
    ]
}

pub fn clip() -> Arc<Patch> {
    let mut b = device("Clipper", "dynamics", "Shaves peaks clean off: louder drums without pumping.", 0.03);
    let x = b.stereo_in();
    let drive = b.knob(db("drive", 6.0, 0.0, 24.0, "How far the peaks are pushed into the blade."));
    let t = b.knob(mix(1.0));
    let y = b.effect("clipper", "clipper", x, wires! {
        "drive": drive,
        "ceiling": db("ceiling", -1.0, -12.0, 0.0, "Where peaks are cut."),
        "soft": percent("softness", 0.4, "Hard edge to rounded shoulder."),
        "tone": swing("focus", 0.0, "Clips more of the bass or more of the treble."),
        "mix": t,
    });
    // Only the clipped part was pushed.
    let push = b.mul(drive, t);
    let push = b.label(push, "push that is heard");
    let y = level_match(&mut b, y, push, true);
    b.stereo_out(y);
    b.section("clip", View::Reduction, &["drive", "ceiling", "softness", "focus"], Some("clipper"));
    b.section("level", View::Knobs, &["mix", "level match"], None);
    finish(b)
}

pub fn clip_presets() -> Vec<Preset> {
    vec![
        Preset::new("Drum shaver", &["drums"], &[("drive", 8.0), ("softness", 0.2)]),
        Preset::new("Round shoulders", &["warm"], &[("drive", 7.0), ("softness", 1.0)]),
        Preset::new("Kick into the red", &["drums", "hard"], &[("drive", 14.0), ("softness", 0.1), ("focus", -0.5)]),
        Preset::new("Bright bite", &["bright"], &[("drive", 10.0), ("softness", 0.3), ("focus", 0.7)]),
        Preset::new("Loud and proud", &["loud", "master"], &[
            ("drive", 6.0), ("softness", 0.5), ("ceiling", -0.5), ("level match", 0.0),
        ]),
    ]
}

pub fn gate() -> Arc<Patch> {
    let mut b = device("Gate", "dynamics", "Silences what lies between the notes; tight drums, clean guitars.", 0.58);
    let x = b.stereo_in();
    let side = b.side_in();
    let listen = b.knob(sidechain());
    let y = b.effect("gate", "gate", x, wires! {
        "side l": side.l, "side r": side.r, "use side": listen,
        "threshold": db("threshold", -40.0, -80.0, 0.0, "Opens when the sound gets louder than this."),
        "hysteresis": db("stay open", 4.0, 0.0, 12.0, "How much quieter it may get before the gate shuts; stops chatter."),
        "ratio": plain("hardness", 20.0, 1.0, 50.0, "Gentle expander to on-off gate.").log().unit(Unit::Ratio),
        "range": db("depth", 60.0, 0.0, 80.0, "How far down the closed gate turns the sound."),
        "attack": seconds("attack", 0.0005, 0.0001, 0.05, "How fast it opens."),
        "hold": seconds("hold", 0.03, 0.001, 1.0, "Stays open at least this long."),
        "release": seconds("release", 0.1, 0.005, 2.0, "How gradually it closes."),
        "side hp": hz("ignore below", 20.0, 20.0, 2000.0, "Bass under this does not open the gate."),
    });
    b.stereo_out(y);
    b.section("gate", View::Reduction, &["threshold", "stay open", "hardness", "depth"], Some("gate"));
    b.section("timing", View::Knobs, &["attack", "hold", "release"], None);
    b.section("detector", View::Knobs, &["ignore below", "sidechain"], None);
    finish(b)
}

pub fn gate_presets() -> Vec<Preset> {
    vec![
        Preset::new("Tight drums", &["drums"], &[("threshold", -30.0), ("hold", 0.04), ("release", 0.06)]),
        Preset::new("Clean up the noise", &["gentle"], &[
            ("threshold", -52.0), ("hardness", 3.0), ("depth", 24.0), ("attack", 0.002), ("release", 0.3),
        ]),
        Preset::new("Snare only", &["drums"], &[
            ("threshold", -26.0), ("ignore below", 400.0), ("hold", 0.08), ("release", 0.12),
        ]),
        Preset::new("Shorten the room", &["drums", "dry"], &[
            ("threshold", -24.0), ("hardness", 6.0), ("depth", 30.0), ("hold", 0.02), ("release", 0.05),
        ]),
        Preset::new("Pad played by the beat", &["sidechain", "rhythmic"], &[
            ("sidechain", 1.0), ("threshold", -30.0), ("attack", 0.002), ("hold", 0.05), ("release", 0.15),
        ]),
    ]
}

pub fn transient() -> Arc<Patch> {
    let mut b = device("Transient", "dynamics", "More snap or more room on any drum, whatever its level.", 0.07);
    let x = b.stereo_in();
    let y = b.effect("shaper", "transient", x, wires! {
        "attack": swing("attack", 0.3, "Softens or sharpens the hit."),
        "sustain": swing("sustain", 0.0, "Dries up or lengthens what comes after it."),
        "speed": seconds("length", 0.02, 0.005, 0.1, "How much of the start counts as the hit."),
        "output": db("output", 0.0, -12.0, 12.0, "Level afterwards."),
    });
    let t = b.knob(mix(1.0));
    let y = b.blend("mix with dry", x, y, t);
    let y = b.guard(y);
    b.stereo_out(y);
    b.section("shape", View::Reduction, &["attack", "sustain", "length"], Some("shaper"));
    b.section("level", View::Knobs, &["output", "mix"], None);
    finish(b)
}

pub fn transient_presets() -> Vec<Preset> {
    vec![
        Preset::new("Snap", &["drums", "punch"], &[("attack", 0.6), ("length", 0.012), ("output", -1.0)]),
        Preset::new("Dry and close", &["drums", "dry"], &[("attack", 0.2), ("sustain", -0.6)]),
        Preset::new("Bigger room", &["drums", "long"], &[("attack", 0.0), ("sustain", 0.55), ("output", -2.0)]),
        Preset::new("Pluck to pad", &["soft"], &[("attack", -0.8), ("sustain", 0.4), ("length", 0.05)]),
        Preset::new("Push it back", &["soft", "mix"], &[("attack", -0.45), ("length", 0.03)]),
        Preset::new("Clicky", &["special"], &[("attack", 1.0), ("sustain", -0.8), ("length", 0.006), ("output", -2.0)]),
    ]
}

pub fn squash() -> Arc<Patch> {
    let mut b = device("Squash", "dynamics", "Three bands pressed from above and lifted from below: dense, shiny, in your face.", 0.10);
    let x = b.stereo_in();
    let depth = b.knob(percent("depth", 0.35, "From a little polish to completely hyped."));
    let out = b.knob(db("output", 0.0, -18.0, 12.0, "Level afterwards."));
    // On most material more is pressed down than lifted up.
    let lost = b.scale(depth, 2.0);
    let lost = b.label(lost, "loudness it takes");
    let trim = b.add(lost, out);
    let trim = b.label(trim, "output dB");
    let y = b.effect("three bands", "multiband", x, wires! {
        "depth": depth,
        "up": percent("lift", 1.0, "How much quiet details are raised."),
        "down": percent("press", 1.0, "How much loud parts are held down."),
        "time": plain("speed", 1.0, 0.1, 10.0, "Short is dense and nervous, long is smooth.").log(),
        "low": db("low", 0.0, -12.0, 12.0, "Level of the bass band."),
        "mid": db("mid", 0.0, -12.0, 12.0, "Level of the middle band."),
        "high": db("high", 0.0, -12.0, 12.0, "Level of the treble band."),
        "low split": hz("low split", 120.0, 40.0, 1000.0, "Border between bass and middle."),
        "high split": hz("high split", 2500.0, 500.0, 12_000.0, "Border between middle and treble."),
        "output": trim,
    });
    let y = b.guard(y);
    b.stereo_out(y);
    b.section("squash", View::Bands, &["depth", "lift", "press", "speed"], Some("three bands"));
    b.section("bands", View::Knobs, &["low", "low split", "mid", "high split", "high"], None);
    b.section("level", View::Knobs, &["output"], None);
    finish(b)
}

pub fn squash_presets() -> Vec<Preset> {
    vec![
        Preset::new("Polish", &["mix", "gentle"], &[("depth", 0.18), ("speed", 1.5)]),
        Preset::new("Hyped", &["dense", "bright"], &[("depth", 0.75), ("high", 1.0)]),
        Preset::new("Bass wall", &["bass"], &[("depth", 0.6), ("low", 2.0), ("high", -2.0), ("low split", 180.0)]),
        Preset::new("Bring out the details", &["gentle"], &[("depth", 0.5), ("press", 0.1), ("lift", 0.8), ("speed", 2.0)]),
        Preset::new("Hold it down", &["dense"], &[("depth", 0.8), ("lift", 0.0), ("output", 1.0)]),
        Preset::new("Everything, always", &["special", "loud"], &[("depth", 1.0), ("speed", 0.4), ("output", -2.0)]),
    ]
}

pub fn sat() -> Arc<Patch> {
    let mut b = device("Saturator", "colour", "From a breath of warmth to torn metal, at constant loudness.", 0.05);
    let x = b.stereo_in();
    let y = b.effect("saturator", "sat", x, wires! {
        "drive": db("drive", 10.0, 0.0, 30.0, "How hard the sound is pushed into the curve."),
        "curve": plain("character", 0.6, 0.0, 4.0, "Soft, tube, hard, folded, octave; everything between is a blend."),
        "bias": swing("lean", 0.0, "Pushes the wave to one side for thicker, even harmonics."),
        "tone": swing("tone", 0.0, "Dark to bright after the distortion."),
        "mix": mix(1.0),
        "output": db("output", 0.0, -18.0, 18.0, "Level afterwards."),
    });
    b.stereo_out(y);
    b.section("drive", View::Scope, &["drive", "character", "lean"], Some("saturator"));
    b.section("out", View::Knobs, &["tone", "mix", "output"], None);
    finish(b)
}

pub fn sat_presets() -> Vec<Preset> {
    vec![
        Preset::new("Warm the bus", &["warm", "mix"], &[("drive", 5.0), ("character", 0.3)]),
        Preset::new("Glowing tubes", &["warm"], &[("drive", 16.0), ("character", 1.0), ("lean", 0.35), ("tone", -0.15)]),
        Preset::new("Bass you hear on a phone", &["bass"], &[("drive", 20.0), ("character", 0.8), ("lean", 0.3), ("mix", 0.5)]),
        Preset::new("Fuzz", &["hard"], &[("drive", 28.0), ("character", 2.0), ("tone", -0.3), ("output", -8.0)]),
        Preset::new("Folded steel", &["special"], &[("drive", 15.0), ("character", 3.0), ("tone", -0.2), ("mix", 0.7), ("output", -4.0)]),
        Preset::new("Octave scream", &["special", "lead"], &[("drive", 18.0), ("character", 4.0), ("mix", 0.6)]),
    ]
}

// ---- level and image -----------------------------------------------------

/// Flip either side upside down, without a click.
fn polarity() -> Arc<Patch> {
    let mut b = PatchBuilder::new("polarity");
    let x = b.stereo_in();
    let mut flip = |name: &str, x: Sig, doc: &str| {
        let on = b.knob(switch(name, false, doc));
        let on = b.soften(&format!("{name} smoothly"), on, 0.01);
        let sign = b.span(on, 1.0, -1.0);
        b.mul(x, sign)
    };
    let l = flip("flip left", x.l, "Turns the left side upside down; fixes cables wired backwards.");
    let r = flip("flip right", x.r, "Turns the right side upside down.");
    b.stereo_out(Stereo { l, r });
    finish(b)
}

/// Balance: unity in the middle, one side fades towards the ends.
fn pan() -> Arc<Patch> {
    let mut b = PatchBuilder::new("pan");
    let x = b.stereo_in();
    let p = b.input("pan");
    let (zero, one) = (b.konst(0.0), b.konst(1.0));
    let left = b.sub(one, p);
    let right = b.add(one, p);
    let (gl, gr) = (b.clamp(left, zero, one), b.clamp(right, zero, one));
    let y = Stereo { l: b.mul(x.l, gl), r: b.mul(x.r, gr) };
    b.stereo_out(y);
    finish(b)
}

pub fn utility() -> Arc<Patch> {
    let mut b = device("Utility", "utility", "Level, width, phase and pan: the small jobs.", 0.50);
    let x = b.stereo_in();
    let y = b.stage("polarity", &polarity(), x, &[]);
    let width = b.knob(plain("width", 1.0, 0.0, 2.0, "Mono to twice as wide.").unit(Unit::Percent));
    let below = b.knob(hz("mono below", 20.0, 20.0, 500.0, "Keeps the bass in the middle; off when fully down."));
    let y = b.stage("image", &image(), y, &[width, below]);
    let p = b.knob(swing("pan", 0.0, "Left to right."));
    let y = b.stage("pan stage", &pan(), y, &[p]);
    let g = b.knob(db("gain", 0.0, -60.0, 24.0, "Plain volume."));
    let y = b.level("volume", y, g);
    b.stereo_out(y);
    b.section("level", View::Knobs, &["gain", "pan"], None);
    b.section("image", View::Knobs, &["width", "mono below"], None);
    b.section("phase", View::Knobs, &["flip left", "flip right"], None);
    finish(b)
}

pub fn utility_presets() -> Vec<Preset> {
    vec![
        Preset::new("Mono check", &["mix"], &[("width", 0.0)]),
        Preset::new("Solid bass", &["bass"], &[("mono below", 140.0)]),
        Preset::new("A little wider", &["wide"], &[("width", 1.35), ("mono below", 120.0)]),
        Preset::new("Only the sides", &["special"], &[("flip right", 1.0), ("width", 0.0), ("gain", 6.0)]),
        Preset::new("Minus six", &["level"], &[("gain", -6.0)]),
    ]
}

// ---- duck ----------------------------------------------------------------

/// Fires when the side chain gets loud.
fn trigger() -> Arc<Patch> {
    let mut b = PatchBuilder::new("side-chain trigger");
    let side = Stereo { l: b.input("side l"), r: b.input("side r") };
    let m = b.mono(side);
    let loud = b.place("loudness", "follow", Config::default(), wires! { "in": m, "attack": 0.001, "release": 0.06 });
    let limit = b.knob(db("sensitivity", -24.0, -60.0, 0.0, "Side-chain hits louder than this make it duck."));
    let hit = b.gt(loud.out("db"), limit);
    b.output("hit", hit);
    finish(b)
}

pub fn duck() -> Arc<Patch> {
    let mut b = device("Duck", "dynamics", "The pump of dance music, locked to the beat or to a side chain.", 0.72);
    let x = b.stereo_in();
    let side = b.side_in();
    let every = b.knob(choice("every", 1, &["1/8", "1/4", "1/2", "1 bar"], "How often it ducks."));
    let beats = b.exp2(every);
    let beats = b.scale(beats, 0.5);
    let beats = b.label(beats, "beats between ducks");
    let hit = b.instance1("side-chain trigger", &trigger(), &[side.l, side.r]);
    let listen = b.knob(switch("sidechain", false, "Ducks when the side-chain track hits instead of on the beat."));
    let hit = b.mul(hit, listen);
    let hit = b.label(hit, "hit, if listening");
    let song = b.beat();
    let zero = b.konst(0.0);
    let clock = b.select(listen, zero, song);
    let clock = b.label(clock, "beat, unless listening");
    let y = b.effect("duck", "duck", x, wires! {
        "beat": clock, "every": beats, "trigger": hit,
        "offset": plain("late", 0.0, 0.0, 1.0, "Moves the dip behind the beat.").unit(Unit::Beats),
        "depth": percent("depth", 0.7, "How far the sound dips."),
        "length": plain("length", 0.55, 0.05, 1.0, "Part of the interval until the sound is back.").unit(Unit::Percent),
        "curve": swing("curve", 0.0, "Comes back early or late."),
        "release": seconds("release", 0.25, 0.02, 2.0, "Time to come back after a side-chain hit."),
    });
    b.stereo_out(y);
    b.section("pump", View::Scope, &["depth", "every", "length", "curve", "late"], Some("duck"));
    b.section("side chain", View::Knobs, &["sidechain", "sensitivity", "release"], None);
    finish(b)
}

pub fn duck_presets() -> Vec<Preset> {
    vec![
        Preset::new("House pump", &["pump", "dance"], &[("depth", 0.85), ("length", 0.7), ("curve", 0.15)]),
        Preset::new("Just a nod", &["gentle"], &[("depth", 0.35), ("length", 0.5)]),
        Preset::new("Room for the kick", &["mix", "bass"], &[("depth", 0.95), ("length", 0.3), ("curve", -0.4)]),
        Preset::new("Offbeat swell", &["pump", "pad"], &[("depth", 1.0), ("length", 1.0), ("curve", 0.6)]),
        Preset::new("Eighth-note chop", &["rhythmic"], &[("every", 0.0), ("depth", 0.9), ("length", 0.8)]),
        Preset::new("Once a bar", &["slow"], &[("every", 3.0), ("depth", 0.8), ("length", 0.6)]),
        Preset::new("Follow the kick track", &["sidechain"], &[("sidechain", 1.0), ("depth", 0.85), ("release", 0.22)]),
    ]
}
