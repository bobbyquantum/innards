//! Modulation, tape and other wear and tear.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Patch, PatchBuilder, Sig, Unit, View};

use super::parts::*;
use crate::Preset;

pub fn chorus() -> Arc<Patch> {
    let mut b = device("Chorus", "movement", "Turns one player into several; width and shimmer for pads and guitars.", 0.52);
    let x = b.stereo_in();
    let y = b.effect("chorus", "chorus", x, wires! {
        "rate": hz("rate", 0.45, 0.02, 8.0, "How fast the copies drift."),
        "depth": percent("depth", 0.45, "How far the copies go out of tune."),
        "delay": plain("distance", 9.0, 1.0, 40.0, "Milliseconds between you and the copies: tight to loose.").log().unit(Unit::Millis),
        "voices": plain("voices", 4.0, 1.0, 8.0, "From a pedal to a crowd."),
        "spread": percent("spread", 0.85, "Stereo width of the copies."),
        "feedback": plain("feedback", 0.0, -0.9, 0.9, "Adds a metallic ring, hollow when negative.").unit(Unit::Percent),
        "warmth": percent("warmth", 0.3, "Colour of old bucket-brigade chips."),
        "tone": hz("tone", 9000.0, 1000.0, 20_000.0, "Brightness of the copies."),
        "low cut": hz("keep bass", 90.0, 20.0, 1000.0, "Everything below stays dry and solid."),
        "mix": mix(0.5),
    });
    b.stereo_out(y);
    b.section("movement", View::Scope, &["rate", "depth", "distance"], Some("chorus"));
    b.section("voices", View::Knobs, &["voices", "spread", "feedback"], None);
    b.section("tone", View::Knobs, &["warmth", "tone", "keep bass", "mix"], None);
    finish(b)
}

pub fn chorus_presets() -> Vec<Preset> {
    vec![
        Preset::new("Wide pad", &["wide", "pad"], &[("voices", 6.0), ("rate", 0.25), ("depth", 0.4), ("spread", 1.0), ("mix", 0.55)]),
        Preset::new("Two-voice pedal", &["guitar", "classic"], &[("voices", 2.0), ("rate", 0.8), ("depth", 0.5), ("distance", 6.0), ("spread", 0.6)]),
        Preset::new("Solid bass, moving top", &["bass"], &[("keep bass", 250.0), ("voices", 3.0), ("depth", 0.35), ("mix", 0.4)]),
        Preset::new("Choir of one", &["voice", "lush"], &[("voices", 8.0), ("rate", 0.6), ("depth", 0.7), ("distance", 18.0), ("tone", 7000.0)]),
        Preset::new("Seasick", &["special"], &[("rate", 1.6), ("depth", 0.95), ("voices", 1.0), ("mix", 0.9), ("warmth", 0.6)]),
        Preset::new("Glassy ring", &["metallic"], &[("distance", 2.0), ("feedback", 0.7), ("rate", 0.15), ("voices", 2.0), ("tone", 15_000.0), ("mix", 0.4)]),
    ]
}

pub fn ensemble() -> Arc<Patch> {
    let mut b = device("Ensemble", "movement", "The shimmer of old string machines on any sound.", 0.48);
    let x = b.stereo_in();
    let y = b.effect("ensemble", "ensemble", x, wires! {
        "slow rate": hz("drift rate", 0.6, 0.05, 3.0, "Speed of the wide, lazy movement."),
        "slow depth": percent("drift", 0.6, "Amount of the lazy movement."),
        "fast rate": hz("shimmer rate", 5.8, 2.0, 12.0, "Speed of the nervous vibrato."),
        "fast depth": percent("shimmer", 0.35, "Amount of the nervous vibrato."),
        "warmth": percent("warmth", 0.35, "Colour of old bucket-brigade chips."),
        "tone": hz("tone", 9000.0, 1000.0, 20_000.0, "Brightness of the three copies."),
        "width": percent("width", 0.9, "Stereo spread of the three copies."),
        "mix": mix(0.8),
    });
    b.stereo_out(y);
    b.section("movement", View::Scope, &["drift", "drift rate", "shimmer", "shimmer rate"], Some("ensemble"));
    b.section("tone", View::Knobs, &["warmth", "tone", "width", "mix"], None);
    finish(b)
}

pub fn ensemble_presets() -> Vec<Preset> {
    vec![
        Preset::new("String machine", &["strings", "classic"], &[("mix", 0.95), ("shimmer", 0.45), ("tone", 7000.0)]),
        Preset::new("Slow silk", &["pad", "gentle"], &[("drift rate", 0.25), ("shimmer", 0.1), ("drift", 0.7)]),
        Preset::new("Frosted window", &["bright"], &[("tone", 16_000.0), ("warmth", 0.0), ("shimmer", 0.6), ("mix", 0.6)]),
        Preset::new("Worn-out organ", &["lofi", "warm"], &[("shimmer rate", 6.8), ("shimmer", 0.75), ("warmth", 0.8), ("tone", 4500.0)]),
        Preset::new("Just wider", &["wide"], &[("drift", 0.3), ("shimmer", 0.05), ("mix", 0.4), ("width", 1.0)]),
    ]
}

pub fn flanger() -> Arc<Patch> {
    let mut b = device("Flanger", "movement", "Jet planes, tape tricks and metallic tubes.", 0.82);
    let x = b.stereo_in();
    let rate = hz("rate", 0.18, 0.01, 8.0, "Speed of the sweep.");
    let turns = b.instance1("speed", &speed(rate, false, 1), &[]);
    let y = b.effect("flanger", "flanger", x, wires! {
        "rate": turns,
        "depth": percent("depth", 0.8, "Range of the sweep."),
        "delay": plain("centre", 1.6, 0.1, 10.0, "Milliseconds in the middle of the sweep: short is whistling, long is chorus.").log().unit(Unit::Millis),
        "feedback": plain("feedback", 0.5, -0.95, 0.95, "Resonance; negative sounds hollow.").unit(Unit::Percent),
        "through zero": percent("through zero", 0.0, "Lets the sweep cross the point where everything cancels, like two tape machines."),
        "spread": percent("spread", 0.25, "Left and right sweep apart."),
        "tone": hz("tone", 12_000.0, 1000.0, 20_000.0, "Brightness of the sweep."),
        "mix": mix(0.5),
    });
    b.stereo_out(y);
    b.section("sweep", View::Scope, &["rate", "sync", "cycle", "depth", "centre"], Some("flanger"));
    b.section("colour", View::Knobs, &["feedback", "through zero", "spread", "tone", "mix"], None);
    finish(b)
}

pub fn flanger_presets() -> Vec<Preset> {
    vec![
        Preset::new("Jet over the stage", &["classic"], &[("rate", 0.08), ("feedback", 0.75), ("depth", 1.0)]),
        Preset::new("Two tape machines", &["classic", "smooth"], &[("through zero", 1.0), ("feedback", 0.0), ("rate", 0.1), ("centre", 2.5)]),
        Preset::new("Hollow tube", &["metallic"], &[("feedback", -0.8), ("depth", 0.35), ("rate", 0.12), ("centre", 3.0)]),
        Preset::new("Eight-beat rise", &["sync", "dance"], &[("sync", 1.0), ("cycle", 1.0), ("feedback", 0.6), ("depth", 1.0)]),
        Preset::new("Drum shine", &["drums"], &[("mix", 0.3), ("centre", 0.8), ("feedback", 0.35), ("rate", 0.3)]),
        Preset::new("Nervous robot", &["special"], &[("rate", 5.5), ("depth", 0.4), ("feedback", 0.8), ("centre", 4.0)]),
    ]
}

/// Loudness as a sweep signal, 0..1, so that playing harder opens up.
fn touch() -> Arc<Patch> {
    let mut b = PatchBuilder::new("touch");
    let x = b.stereo_in();
    let amount = b.knob(swing("touch", 0.0, "Loud notes push the sweep up or down."));
    let m = b.mono(x);
    let f = b.place("loudness", "follow", Config::default(), wires! { "in": m, "attack": 0.008, "release": 0.18 });
    let up = b.scale(f.out("env"), 3.0);
    let one = b.konst(1.0);
    let up = b.min(up, one);
    let push = b.mul(up, amount);
    b.output("push", push);
    finish(b)
}

pub fn phaser() -> Arc<Patch> {
    let mut b = device("Phaser", "movement", "Liquid swirl for keys, guitars and pads.", 0.78);
    let x = b.stereo_in();
    let rate = hz("rate", 0.35, 0.01, 10.0, "Speed of the swirl.");
    let turns = b.instance1("speed", &speed(rate, false, 2), &[]);
    let push = b.instance1("touch", &touch(), &[x.l, x.r]);
    let y = b.effect("phaser", "phaser", x, wires! {
        "rate": turns, "mod": push,
        "depth": percent("depth", 0.7, "Range of the swirl."),
        "centre": hz("centre", 700.0, 80.0, 6000.0, "Middle of the sweep."),
        "feedback": plain("feedback", 0.45, -0.95, 0.95, "Sharpens the peaks until they whistle.").unit(Unit::Percent),
        "stages": plain("stages", 6.0, 2.0, 12.0, "Two stages per notch: simple to intricate."),
        "spread": percent("spread", 0.35, "Left and right swirl apart."),
        "mix": mix(0.5),
    });
    b.stereo_out(y);
    b.section("sweep", View::Scope, &["rate", "sync", "cycle", "depth", "centre", "touch"], Some("phaser"));
    b.section("colour", View::Knobs, &["feedback", "stages", "spread", "mix"], None);
    finish(b)
}

pub fn phaser_presets() -> Vec<Preset> {
    vec![
        Preset::new("Electric piano swirl", &["keys", "classic"], &[("rate", 0.5), ("stages", 4.0), ("feedback", 0.25)]),
        Preset::new("Slow planet", &["pad"], &[("rate", 0.05), ("stages", 10.0), ("feedback", 0.6), ("depth", 0.9), ("spread", 0.5)]),
        Preset::new("Talking touch", &["funk", "dynamic"], &[("rate", 0.01), ("depth", 0.0), ("touch", 0.9), ("centre", 350.0), ("feedback", 0.7)]),
        Preset::new("One bar round", &["sync"], &[("sync", 1.0), ("cycle", 2.0), ("depth", 0.85)]),
        Preset::new("Underwater vibrato", &["special"], &[("mix", 1.0), ("rate", 3.5), ("depth", 0.35), ("feedback", 0.0)]),
        Preset::new("Sharp and hollow", &["metallic"], &[("feedback", -0.85), ("stages", 8.0), ("rate", 0.15), ("mix", 0.45)]),
    ]
}

pub fn rotary() -> Arc<Patch> {
    let mut b = device("Rotary", "movement", "An organ cabinet with spinning horn and drum.", 0.08);
    let x = b.stereo_in();
    let t = b.knob(mix(1.0));
    let y = b.effect("cabinet", "rotary", x, wires! {
        "speed": switch("fast", false, "Slow chorale or fast tremolo; the rotors take their time to change."),
        "brake": switch("brake", false, "Stops the rotors."),
        "inertia": plain("inertia", 1.0, 0.1, 4.0, "How long speed changes take.").log(),
        "drive": percent("drive", 0.3, "Tube amplifier from clean to growling."),
        "horn": percent("horn", 0.5, "Balance from bass drum to treble horn."),
        "distance": percent("distance", 0.35, "Microphones close and choppy, or far and smooth."),
        "width": percent("width", 0.8, "Angle between the microphones."),
        "mix": t,
    });
    let back = b.scale(t, 3.0);
    let back = b.label(back, "loudness the cabinet eats");
    let y = b.level("make up", y, back);
    b.stereo_out(y);
    b.section("rotors", View::Scope, &["fast", "brake", "inertia"], Some("cabinet"));
    b.section("cabinet", View::Knobs, &["drive", "horn"], None);
    b.section("microphones", View::Knobs, &["distance", "width", "mix"], None);
    finish(b)
}

pub fn rotary_presets() -> Vec<Preset> {
    vec![
        Preset::new("Sunday chorale", &["organ", "slow"], &[("drive", 0.15)]),
        Preset::new("Full spin", &["organ", "fast"], &[("fast", 1.0), ("drive", 0.35)]),
        Preset::new("Smoky club", &["dirty"], &[("fast", 1.0), ("drive", 0.8), ("horn", 0.6), ("distance", 0.2)]),
        Preset::new("Guitar in the corner", &["guitar"], &[("mix", 0.65), ("horn", 0.4), ("distance", 0.6)]),
        Preset::new("Parked", &["cabinet"], &[("brake", 1.0), ("drive", 0.45)]),
    ]
}

// ---- tremolo -------------------------------------------------------------

/// Bends a sine towards a square and turns it into a gain that swings
/// between 1 − depth and 1.
fn wobble() -> Arc<Patch> {
    let mut b = PatchBuilder::new("wobble");
    let lfo = b.input("lfo");
    let hard = b.input("hardness");
    let depth = b.input("depth");
    let push = b.span(hard, 0.3, 8.0);
    let bent = b.mul(lfo, push);
    let bent = b.tanh(bent);
    let top = b.tanh(push);
    let wave = b.div(bent, top);
    let wave = b.label(wave, "sine to square");
    let half = b.scale(wave, 0.5);
    let half = b.konst_minus(0.5, half);
    let dip = b.mul(half, depth);
    let gain = b.konst_minus(1.0, dip);
    b.output("gain", gain);
    finish(b)
}

trait Minus {
    fn konst_minus(&mut self, k: f32, x: Sig) -> Sig;
}
impl Minus for PatchBuilder {
    fn konst_minus(&mut self, k: f32, x: Sig) -> Sig {
        let k = self.konst(k);
        self.sub(k, x)
    }
}

/// One side: lows and highs wobble together, or against each other.
fn tremolo_side(wobble: &Arc<Patch>) -> Arc<Patch> {
    let mut b = PatchBuilder::new("tremolo side");
    let x = b.input("in");
    let (lfo, hard, depth) = (b.input("lfo"), b.input("hardness"), b.input("depth"));
    let (harmonic, split) = (b.input("harmonic"), b.input("split"));
    let low = b.place("lows", "svf", Config::default(), wires! { "in": x, "cutoff": split, "resonance": 0.0 }).out("low");
    let high = b.sub(x, low);
    let high = b.label(high, "the rest");
    let turn = b.span(harmonic, 1.0, -1.0);
    let against = b.mul(lfo, turn);
    let against = b.label(against, "turned around");
    let gl = b.instance1("low wobble", wobble, &[lfo, hard, depth]);
    let gh = b.instance1("high wobble", wobble, &[against, hard, depth]);
    let (low, high) = (b.mul(low, gl), b.mul(high, gh));
    let y = b.add(low, high);
    b.output("out", y);
    finish(b)
}

pub fn tremolo() -> Arc<Patch> {
    let mut b = device("Tremolo", "movement", "Volume that sways, chops or walks from side to side.", 0.86);
    let x = b.stereo_in();
    let depth = b.knob(percent("depth", 0.6, "How deep the volume drops."));
    let hard = b.knob(percent("hardness", 0.15, "Soft swell to hard chopping."));
    let apart = b.knob(percent("pan", 0.0, "Both sides together, or opposite: auto-pan."));
    let harmonic = b.knob(percent("harmonic", 0.0, "Lows and highs move against each other, like old amplifiers."));
    let split = b.knob(hz("split", 750.0, 200.0, 3000.0, "Border between lows and highs for the harmonic setting."));
    let zero = b.konst(0.0);
    let sine = b.label(zero, "sine");
    let rate = hz("rate", 4.5, 0.05, 20.0, "Speed of the movement.");
    let lfo = b.instance("LFO", &twin_lfo(rate, false, 5), &[sine, apart]);
    let side = tremolo_side(&wobble());
    let l = b.instance1("left side", &side, &[x.l, lfo[0], hard, depth, harmonic, split]);
    let r = b.instance1("right side", &side, &[x.r, lfo[1], hard, depth, harmonic, split]);
    // Give back about half of what the dips take away.
    let back = b.scale(depth, 2.2);
    let back = b.label(back, "loudness it costs");
    let y = b.level("make up", Stereo { l, r }, back);
    b.stereo_out(y);
    b.section("movement", View::Scope, &["rate", "sync", "cycle", "depth", "hardness", "pan"], Some("left side"));
    b.section("harmonic", View::Knobs, &["harmonic", "split"], None);
    finish(b)
}

pub fn tremolo_presets() -> Vec<Preset> {
    vec![
        Preset::new("Old amplifier", &["guitar", "classic"], &[("rate", 5.2), ("depth", 0.55), ("harmonic", 0.8)]),
        Preset::new("Walk around the room", &["pan", "slow"], &[("rate", 0.35), ("pan", 1.0), ("depth", 0.8)]),
        Preset::new("Eighth-note chop", &["sync", "rhythmic"], &[("sync", 1.0), ("cycle", 5.0), ("hardness", 0.9), ("depth", 0.95)]),
        Preset::new("Sixteenth ping", &["sync", "pan"], &[("sync", 1.0), ("cycle", 6.0), ("pan", 1.0), ("hardness", 0.5), ("depth", 0.8)]),
        Preset::new("Electric piano", &["keys", "pan"], &[("rate", 3.8), ("pan", 1.0), ("depth", 0.5)]),
        Preset::new("Slow breathing", &["pad", "sync"], &[("sync", 1.0), ("cycle", 2.0), ("depth", 0.75), ("hardness", 0.0)]),
    ]
}

// ---- wear and tear -------------------------------------------------------

pub fn tape() -> Arc<Patch> {
    let mut b = device("Tape", "colour", "Reel-to-reel warmth, wobble and age.", 0.09);
    let x = b.stereo_in();
    let t = b.knob(mix(1.0));
    let y = b.effect("machine", "tape", x, wires! {
        "speed": plain("speed", 15.0, 1.875, 30.0, "Inches per second: fast is clean, slow is dark and fat.").log().unit(Unit::Ips),
        "drive": percent("drive", 0.32, "Recording level into the tape."),
        "wow": percent("wow", 0.12, "Slow drift of the pitch."),
        "flutter": percent("flutter", 0.12, "Fast shimmer of the pitch."),
        "bump": percent("bump", 0.5, "Extra bass from the playback head."),
        "hiss": percent("hiss", 0.05, "Tape noise."),
        "age": percent("age", 0.12, "Lost treble and dropouts."),
        "mix": t,
    });
    let back = b.scale(t, -2.6);
    let back = b.label(back, "loudness the tape adds");
    let y = b.level("take back", y, back);
    b.stereo_out(y);
    b.section("machine", View::Scope, &["speed", "drive", "bump"], Some("machine"));
    b.section("wear", View::Knobs, &["wow", "flutter", "hiss", "age", "mix"], None);
    finish(b)
}

pub fn tape_presets() -> Vec<Preset> {
    vec![
        Preset::new("Studio machine", &["clean", "mix"], &[("speed", 30.0), ("drive", 0.3), ("wow", 0.03), ("flutter", 0.03), ("hiss", 0.0), ("age", 0.0)]),
        Preset::new("Fat drums", &["drums", "warm"], &[("speed", 7.5), ("drive", 0.65), ("bump", 0.8), ("wow", 0.0), ("hiss", 0.0)]),
        Preset::new("Old cassette", &["lofi"], &[("speed", 1.9), ("drive", 0.45), ("wow", 0.4), ("flutter", 0.4), ("hiss", 0.3), ("age", 0.45)]),
        Preset::new("Memory of a piano", &["lofi", "soft"], &[("speed", 3.75), ("wow", 0.55), ("flutter", 0.2), ("age", 0.6), ("hiss", 0.2)]),
        Preset::new("Pushed to the limit", &["hard"], &[("drive", 0.95), ("speed", 15.0), ("bump", 0.4)]),
        Preset::new("Seasick reel", &["special"], &[("wow", 1.0), ("flutter", 0.5), ("speed", 7.5), ("mix", 1.0)]),
    ]
}

pub fn vinyl() -> Arc<Patch> {
    let mut b = device("Vinyl", "colour", "A well-loved record: crackle, warp and a dull, warm groove.", 0.11);
    let x = b.stereo_in();
    let y = b.effect("record", "vinyl", x, wires! {
        "crackle": percent("crackle", 0.3, "Dust in the groove."),
        "scratch": percent("scratch", 0.1, "Clicks that come back with every turn."),
        "noise": percent("noise", 0.2, "Hiss of the surface."),
        "rumble": percent("rumble", 0.15, "Motor and bearing."),
        "warp": percent("warp", 0.2, "Pitch bends with every turn."),
        "wear": percent("wear", 0.25, "Dull, distorted groove."),
        "mono bass": hz("mono below", 150.0, 20.0, 500.0, "Bass is cut in the middle, as on a real record."),
        "rpm": plain("rpm", 33.3, 16.0, 78.0, "Turns per minute."),
        "mix": mix(1.0),
    });
    b.stereo_out(y);
    b.section("dirt", View::Scope, &["crackle", "scratch", "noise", "rumble"], Some("record"));
    b.section("record", View::Knobs, &["warp", "wear", "mono below", "rpm", "mix"], None);
    finish(b)
}

pub fn vinyl_presets() -> Vec<Preset> {
    vec![
        Preset::new("Sunday morning", &["warm", "gentle"], &[("crackle", 0.18), ("scratch", 0.0), ("warp", 0.12), ("noise", 0.1)]),
        Preset::new("Dusty crate", &["lofi", "hiphop"], &[("crackle", 0.55), ("scratch", 0.3), ("wear", 0.45), ("warp", 0.25)]),
        Preset::new("Grandfather's shellac", &["old", "special"], &[("rpm", 78.0), ("crackle", 0.8), ("noise", 0.55), ("wear", 0.85), ("mono below", 500.0)]),
        Preset::new("Left in the sun", &["wobbly"], &[("warp", 0.9), ("crackle", 0.2), ("wear", 0.3)]),
        Preset::new("Only the dust", &["texture"], &[("crackle", 0.5), ("noise", 0.35), ("warp", 0.0), ("wear", 0.0), ("rumble", 0.3), ("mono below", 20.0)]),
    ]
}

pub fn lofi() -> Arc<Patch> {
    let mut b = device("Lo-fi", "colour", "Fewer samples, fewer bits: early samplers, toys and broken phones.", 0.88);
    let x = b.stereo_in();
    let y = b.effect("converter", "lofi", x, wires! {
        "rate": hz("rate", 11_000.0, 500.0, 48_000.0, "Sample rate: low is dull or full of ghosts."),
        "bits": plain("bits", 8.0, 1.5, 16.0, "Resolution: low is grainy."),
        "compand": percent("compand", 0.4, "Spends the bits on quiet sounds, as phones and old samplers do."),
        "jitter": percent("jitter", 0.05, "Unsteady clock."),
        "anti-alias": percent("clean in", 0.3, "Filters before sampling; at zero everything folds down as ghosts."),
        "smooth": percent("smooth out", 0.4, "Filters after sampling; at zero the steps stay audible."),
        "mix": mix(1.0),
    });
    b.stereo_out(y);
    b.section("converter", View::Scope, &["rate", "bits", "compand", "jitter"], Some("converter"));
    b.section("filters", View::Knobs, &["clean in", "smooth out", "mix"], None);
    finish(b)
}

pub fn lofi_presets() -> Vec<Preset> {
    vec![
        Preset::new("Twelve-bit sampler", &["hiphop", "drums"], &[("rate", 26_000.0), ("bits", 12.0), ("compand", 0.6), ("smooth out", 0.2)]),
        Preset::new("Pocket toy", &["toy"], &[("rate", 8000.0), ("bits", 6.0), ("clean in", 0.0), ("smooth out", 0.1)]),
        Preset::new("Long-distance call", &["voice"], &[("rate", 7000.0), ("bits", 8.0), ("compand", 1.0), ("clean in", 1.0), ("smooth out", 1.0)]),
        Preset::new("Broken game", &["harsh", "special"], &[("rate", 3500.0), ("bits", 3.0), ("clean in", 0.0), ("smooth out", 0.0), ("mix", 0.7)]),
        Preset::new("Soft dust", &["gentle"], &[("rate", 16_000.0), ("bits", 9.0), ("smooth out", 0.8), ("jitter", 0.2)]),
        Preset::new("Ghost notes", &["special"], &[("rate", 2200.0), ("bits", 12.0), ("clean in", 0.0), ("smooth out", 0.6), ("mix", 0.45)]),
    ]
}
