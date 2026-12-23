//! Effects meant to be played: auto filter, stutter, mangle.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Patch, PatchBuilder, Sig, Unit, View};

use super::parts::*;
use crate::Preset;

// ---- filter --------------------------------------------------------------

/// Loudness of the sound (or side chain) as 0..1, in decibel steps so that
/// quiet and loud material move the filter alike.
fn follower() -> Arc<Patch> {
    let mut b = PatchBuilder::new("envelope follower");
    let x = b.stereo_in();
    let side = b.side_in();
    let listen = b.knob(sidechain());
    let (own, other) = (b.mono(x), b.mono(side));
    let heard = b.select(listen, other, own);
    let f = b.place("loudness", "follow", Config::default(), wires! {
        "in": heard,
        "attack": seconds("attack", 0.005, 0.0005, 0.3, "How fast the filter follows a hit."),
        "release": seconds("release", 0.16, 0.01, 2.0, "How slowly it falls back."),
    });
    let up = b.scale(f.out("db"), 1.0 / 36.0);
    let up = b.offset(up, 42.0 / 36.0);
    let (zero, one) = (b.konst(0.0), b.konst(1.0));
    let env = b.clamp(up, zero, one);
    let env = b.label(env, "−42 dB = 0, −6 dB = 1");
    b.output("envelope", env);
    finish(b)
}

/// Knob position plus octaves of movement, back to Hz.
fn cutoff() -> Arc<Patch> {
    let mut b = PatchBuilder::new("cutoff");
    let base = b.input("knob");
    let octaves = b.input("octaves");
    let ratio = b.exp2(octaves);
    let f = b.mul(base, ratio);
    let (low, high) = (b.konst(30.0), b.konst(18_000.0));
    let f = b.clamp(f, low, high);
    b.output("hz", f);
    finish(b)
}

/// Four filters side by side; `character` and `type` fade between them.
fn filter_side() -> Arc<Patch> {
    let mut b = PatchBuilder::new("filter side");
    let x = b.input("in");
    let (cut, res, drive) = (b.input("cutoff"), b.input("resonance"), b.input("drive"));
    let (character, kind) = (b.input("character"), b.input("type"));

    let ladder = b.place("warm ladder", "ladder", Config::default(), wires! {
        "in": x, "cutoff": cut, "resonance": res, "drive": drive, "bass": 0.6,
    });
    let clean = b.place("clean", "svf", Config::default(), wires! {
        "in": x, "cutoff": cut, "resonance": res, "drive": drive,
    });
    let ring = b.scale(res, 0.96);
    let comb = b.place("comb", "comb", Config::default(), wires! { "in": x, "freq": cut, "feedback": ring, "damp": 0.25 });
    // Sweeping the cutoff over five octaves walks through all vowels.
    let height = b.scale(cut, 1.0 / 150.0);
    let height = b.log2(height);
    let vowel = b.scale(height, 0.8);
    let (zero, four) = (b.konst(0.0), b.konst(4.0));
    let vowel = b.clamp(vowel, zero, four);
    let vowel = b.label(vowel, "a e i o u");
    let mouth = b.place("mouth", "formant", Config::default(), wires! { "in": x, "vowel": vowel, "focus": res });

    let types: Vec<Sig> = (0..4).map(|k| b.near(kind, k)).collect();
    let choose = |b: &mut PatchBuilder, outs: [Sig; 4], name: &str| {
        let parts: Vec<Sig> = outs.iter().zip(&types).map(|(o, t)| b.mul(*o, *t)).collect();
        let sum = b.sum(&parts);
        b.label(sum, name)
    };
    let hollow = b.sub(x, ladder.out("bp"));
    let hollow = b.label(hollow, "without the band");
    let warm = choose(&mut b, [ladder.out("lp4"), ladder.out("bp"), ladder.out("hp"), hollow], "ladder type");
    let clean = choose(&mut b, [clean.out("low"), clean.out("band"), clean.out("high"), clean.out("notch")], "clean type");

    let voices = [warm, clean, comb.out("out"), mouth.first()];
    let parts: Vec<Sig> = voices
        .iter()
        .enumerate()
        .map(|(k, v)| {
            let on = b.near(character, k);
            b.mul(*v, on)
        })
        .collect();
    let y = b.sum(&parts);
    b.output("out", y);
    finish(b)
}

pub fn filter() -> Arc<Patch> {
    let mut b = device("Filter", "filter", "Sweeps, wobbles and wahs: four filter characters moved by tempo and touch.", 0.30);
    let x = b.stereo_in();
    let side = b.side_in();
    let character = b.knob(choice("character", 0, &["warm ladder", "clean", "comb", "vowel"], "The kind of filter."));
    let kind = b.knob(choice("type", 0, &["low pass", "band pass", "high pass", "notch"], "What the ladder and the clean filter let through."));
    let character = b.soften("character fade", character, 0.015);
    let kind = b.soften("type fade", kind, 0.015);
    let base = b.knob(hz("cutoff", 1400.0, 40.0, 18_000.0, "Where the filter works, before any movement."));
    let res = b.knob(percent("resonance", 0.3, "Emphasis at the cutoff, up to a whistle."));
    let drive = b.knob(percent("drive", 0.15, "Pushes the sound into the filter."));

    let shape = b.knob(choice("shape", 0, &["sine", "triangle", "rise", "square", "fall", "steps", "drift"], "Path of the movement."));
    let apart = b.knob(percent("stereo", 0.15, "Left and right move apart."));
    let rate = hz("rate", 0.5, 0.02, 20.0, "Speed of the movement while sync is off.");
    let lfo = b.instance("LFO", &twin_lfo(rate, true, 2), &[shape, apart]);
    let depth = b.knob(plain("movement", 1.3, -4.0, 4.0, "Octaves the LFO moves the filter; negative turns it upside down."));
    let env = b.instance1("envelope follower", &follower(), &[x.l, x.r, side.l, side.r]);
    let touch = b.knob(plain("touch", 0.6, -5.0, 5.0, "Octaves that loud notes open (or close) the filter."));
    let push = b.mul(env, touch);
    let push = b.label(push, "octaves by touch");

    let half = filter_side();
    let mut side_of = |name: &str, x: Sig, lfo: Sig| {
        let swing = b.mul(lfo, depth);
        let octaves = b.add(swing, push);
        let octaves = b.label(octaves, &format!("{name} octaves"));
        let cut = b.instance1(&format!("{name} cutoff"), &cutoff(), &[base, octaves]);
        b.instance1(&format!("{name} filter"), &half, &[x, cut, res, drive, character, kind])
    };
    let y = Stereo { l: side_of("left", x.l, lfo[0]), r: side_of("right", x.r, lfo[1]) };
    let t = b.knob(mix(1.0));
    let y = b.blend("mix with dry", x, y, t);
    let g = b.knob(db("output", 1.5, -18.0, 18.0, "Makes up for what the filter takes away."));
    let y = b.level("volume", y, g);
    let y = b.guard(y);
    b.stereo_out(y);
    b.section("character", View::Selector, &["character", "type"], None);
    b.section("filter", View::Filter, &["cutoff", "resonance", "drive"], Some("left filter/warm ladder"));
    b.section("movement", View::Scope, &["movement", "shape", "sync", "cycle", "rate", "stereo"], Some("LFO"));
    b.section("touch", View::Scope, &["touch", "attack", "release", "sidechain"], Some("envelope follower"));
    b.section("out", View::Knobs, &["mix", "output"], None);
    finish(b)
}

pub fn filter_presets() -> Vec<Preset> {
    vec![
        Preset::new("Slow opening", &["pad", "sync"], &[("cutoff", 900.0), ("movement", 2.2), ("cycle", 0.0), ("touch", 0.0), ("stereo", 0.3)]),
        Preset::new("Quarter wobble", &["bass", "sync"], &[("cutoff", 500.0), ("movement", 2.2), ("cycle", 4.0), ("resonance", 0.45), ("drive", 0.4), ("touch", 0.0), ("stereo", 0.0), ("output", 3.0)]),
        Preset::new("Finger wah", &["funk", "touch"], &[("type", 1.0), ("character", 1.0), ("cutoff", 350.0), ("movement", 0.0), ("touch", 3.0), ("resonance", 0.6), ("output", 9.0)]),
        Preset::new("Talking synth", &["vowel"], &[("character", 3.0), ("cutoff", 900.0), ("movement", 2.0), ("cycle", 3.0), ("resonance", 0.6), ("touch", 0.0)]),
        Preset::new("Random steps", &["rhythmic", "sync"], &[("character", 1.0), ("cutoff", 1200.0), ("shape", 5.0), ("movement", 2.0), ("cycle", 6.0), ("resonance", 0.6), ("touch", 0.0), ("stereo", 1.0)]),
        Preset::new("Rising comb", &["transition"], &[("character", 2.0), ("cutoff", 500.0), ("shape", 2.0), ("movement", 2.0), ("cycle", 1.0), ("resonance", 0.8), ("touch", 0.0), ("mix", 0.7)]),
        Preset::new("Thin out the lows", &["transition", "dj"], &[("type", 2.0), ("character", 1.0), ("cutoff", 350.0), ("resonance", 0.35), ("movement", 0.0), ("touch", 0.0)]),
        Preset::new("Ducked by the drums", &["sidechain"], &[("sidechain", 1.0), ("cutoff", 6000.0), ("touch", -4.0), ("movement", 0.0), ("release", 0.25), ("resonance", 0.2)]),
        Preset::new("Notch drift", &["pad", "subtle"], &[("type", 3.0), ("character", 1.0), ("shape", 6.0), ("sync", 0.0), ("rate", 0.25), ("movement", 1.8), ("cutoff", 1200.0), ("stereo", 0.7), ("touch", 0.0), ("output", 0.0)]),
        Preset::new("Closed door", &["dark", "static"], &[("cutoff", 260.0), ("movement", 0.0), ("touch", 0.4), ("resonance", 0.1), ("output", 4.0)]),
    ]
}

// ---- stutter -------------------------------------------------------------

/// Is the song in the last beats of the chosen number of bars?
fn fill_clock() -> Arc<Patch> {
    let mut b = PatchBuilder::new("when to act");
    let every = b.knob(choice("every", 2, &["only by hand", "1 bar", "2 bars", "4 bars", "8 bars"], "How often the effect comes in by itself."));
    let last = b.knob(choice("for the last", 1, &["1/8", "1/4", "1/2", "1 bar"], "How long before the next downbeat."));
    let song = b.beat();
    let bars = b.exp2(every);
    let beats = b.scale(bars, 2.0);
    let beats = b.label(beats, "beats per round");
    let len = b.exp2(last);
    let len = b.scale(len, 0.5);
    let len = b.label(len, "beats of action");
    // Counting from the start of the action makes it the start of the cycle.
    let ahead = b.add(song, len);
    let round = b.div(ahead, beats);
    let place = b.wrap(round);
    let place = b.mul(place, beats);
    let place = b.label(place, "beats into the action");
    let acting = b.gt(len, place);
    let half = b.konst(0.5);
    let auto = b.gt(every, half);
    let acting = b.mul(acting, auto);
    b.output("act", acting);
    finish(b)
}

fn beat_repeat() -> Arc<Patch> {
    let mut b = PatchBuilder::new("beat repeat");
    let x = b.stereo_in();
    let act = b.input("act");
    let hold = b.knob(switch("repeat", false, "Hold to repeat the last moment; let go to carry on."));
    let gate = b.max(hold, act);
    let gate = b.label(gate, "either one");
    let slice = b.knob(note("slice", N16, N4, "Length of the piece that repeats."));
    let len = b.instance("note length", &note_length(), &[slice])[1];
    let y = b.effect("slicer", "stutter", x, wires! {
        "gate": gate, "length": len,
        "pitch": semitones("climb", 0.0, -12.0, 12.0, "Every repeat is this much higher or lower."),
        "decay": percent("fade", 0.0, "Every repeat is quieter."),
        "shrink": plain("rush", 0.0, 0.0, 0.5, "Every repeat is shorter, like a bouncing ball.").unit(Unit::Percent),
        "reverse": switch("reverse", false, "Repeats play backwards."),
    });
    b.stereo_out(y);
    finish(b)
}

fn tape_stop() -> Arc<Patch> {
    let mut b = PatchBuilder::new("tape stop");
    let x = b.stereo_in();
    let act = b.input("act");
    let hold = b.knob(switch("stop", false, "Hold to pull the plug; let go and the tape spins up again."));
    let gate = b.max(hold, act);
    let gate = b.label(gate, "either one");
    let time = b.knob(note("stop time", N4, BAR, "How long the tape takes to stand still."));
    let time = b.instance("note length", &note_length(), &[time])[1];
    let y = b.effect("tape", "tapestop", x, wires! { "stop": gate, "stop time": time, "start time": 0.08, "curve": 0.3 });
    // A tape that slows down drags everything into the cellar, where it only
    // eats headroom. The floor rises while it stops and is not there before.
    let sinking = b.place("sinking", "slew", Config::default(), wires! { "in": gate, "up": time, "down": 0.05, "curve": 0.0 }).first();
    let floor = b.sweep(sinking, 10.0, 110.0);
    let floor = b.label(floor, "floor in Hz");
    let y = b.effect_with("no cellar", "eq8", mode(0), y, wires! { "low cut": floor });
    b.stereo_out(y);
    finish(b)
}

/// Five rhythms side by side; one of them opens and shuts the sound.
fn chopper() -> Arc<Patch> {
    let mut b = PatchBuilder::new("chopper");
    let x = b.stereo_in();
    let names = ["steady", "offbeat", "three-three-two", "gallop", "broken"];
    let which = b.knob(choice("rhythm", 0, &names, "Pattern of the chopping."));
    let amount = b.knob(percent("chop", 0.0, "How far the sound is cut away between the steps."));
    let tight = b.knob(plain("step length", 0.6, 0.1, 1.0, "Short and dry to nearly connected.").unit(Unit::Percent));
    let song = b.beat();
    const RHYTHMS: [[u8; 16]; 5] = [
        *b"x.x.x.x.x.x.x.x.",
        *b"..x...x...x...x.",
        *b"x..x..x.x..x..x.",
        *b"x.xxx.xxx.xxx.xx",
        *b"x..x.x..xx.x..xx",
    ];
    let open: Vec<Sig> = names
        .iter()
        .zip(RHYTHMS)
        .enumerate()
        .map(|(k, (name, steps))| {
            let points = steps.iter().map(|s| [0.0, if *s == b'x' { 0.99 } else { 0.0 }]).collect();
            let cfg = Config { points, ..Default::default() };
            let gate = b.place(name, "steps", cfg, wires! { "beats": song, "rate": 4.0, "gate": tight }).out("gate");
            let on = b.near(which, k);
            b.mul(gate, on)
        })
        .collect();
    let open = b.sum(&open);
    let open = b.label(open, "chosen rhythm");
    let smooth = b.place("without clicks", "slew", Config::default(), wires! { "in": open, "up": 0.003, "down": 0.008, "curve": 0.0 });
    let one = b.konst(1.0);
    let gain = b.mix(one, smooth.first(), amount);
    let y = b.times(x, gain);
    b.stereo_out(y);
    finish(b)
}

pub fn stutter() -> Arc<Patch> {
    let mut b = device("Stutter", "performance", "Beat repeats, tape stops and chopping for fills and transitions.", 0.97);
    let x = b.stereo_in();
    let act = b.instance1("when to act", &fill_clock(), &[]);
    let what = b.knob(choice("does", 0, &["repeat", "tape stop"], "What happens by itself at the end of the round."));
    let half = b.konst(0.5);
    let stops = b.gt(what, half);
    let stop = b.mul(act, stops);
    let stop = b.label(stop, "stop now");
    let repeat = b.sub(act, stop);
    let repeat = b.label(repeat, "repeat now");
    let y = b.stage("beat repeat", &beat_repeat(), x, &[repeat]);
    let y = b.stage("tape stop", &tape_stop(), y, &[stop]);
    let y = b.stage("chopper", &chopper(), y, &[]);
    let t = b.knob(mix(1.0));
    let y = b.blend("mix with dry", x, y, t);
    b.stereo_out(y);
    b.section("by hand", View::Knobs, &["repeat", "stop"], None);
    b.section("by itself", View::Selector, &["does", "every", "for the last"], None);
    b.section("repeat", View::Scope, &["slice", "climb", "fade", "rush", "reverse"], Some("beat repeat/slicer"));
    b.section("tape", View::Knobs, &["stop time"], None);
    b.section("chop", View::Scope, &["chop", "rhythm", "step length"], Some("chopper/without clicks"));
    b.section("out", View::Knobs, &["mix"], None);
    finish(b)
}

pub fn stutter_presets() -> Vec<Preset> {
    vec![
        Preset::new("Sixteenth fill", &["fill"], &[("every", 3.0), ("slice", N16 as f32)]),
        Preset::new("Snare-roll riser", &["riser", "fill"], &[
            ("every", 3.0), ("for the last", 3.0), ("slice", N8 as f32), ("rush", 0.14), ("climb", 1.0),
        ]),
        Preset::new("Tape stop into the drop", &["transition"], &[("does", 1.0), ("every", 4.0), ("for the last", 2.0), ("stop time", N2 as f32)]),
        Preset::new("Falling apart", &["glitch"], &[("every", 2.0), ("for the last", 2.0), ("slice", N32 as f32 + 1.0), ("climb", -1.5), ("fade", 0.12)]),
        Preset::new("Backwards answer", &["reverse"], &[("every", 2.0), ("for the last", 1.0), ("slice", N8 as f32), ("reverse", 1.0)]),
        Preset::new("Trance chopper", &["rhythmic", "pad"], &[("every", 0.0), ("chop", 0.95), ("rhythm", 3.0)]),
        Preset::new("Three-three-two", &["rhythmic", "pad"], &[("every", 0.0), ("chop", 0.85), ("rhythm", 2.0), ("step length", 0.9)]),
        Preset::new("Hands only", &["live"], &[("every", 0.0)]),
        Preset::new("Bouncing ball", &["special"], &[("every", 1.0), ("for the last", 2.0), ("slice", N8 as f32), ("rush", 0.3), ("fade", 0.1)]),
    ]
}

// ---- mangle --------------------------------------------------------------

/// The macro knob times one stage's own knob.
fn amount(b: &mut PatchBuilder, all: Sig, own: Sig, label: &str) -> Sig {
    let x = b.mul(all, own);
    b.label(x, label)
}

/// Frequency shifter, comb and soft clipping in a ring: every trip around
/// moves the sound further away from where it began.
fn ring() -> Arc<Patch> {
    let mut b = PatchBuilder::new("feedback ring");
    let x = b.stereo_in();
    let (shift, comb, tune, feedback) = (b.input("shift Hz"), b.input("comb"), b.input("comb Hz"), b.input("feedback"));
    let other = b.scale(shift, -1.0);
    let other = b.label(other, "the other way");
    let mut side = |name: &str, x: Sig, shift: Sig, detune: f32| {
        let (back, fb) = b.feedback(&format!("{name} z⁻¹"));
        let again = b.mul(back, feedback);
        let y = b.add(x, again);
        let y = b.place(&format!("{name} shifter"), "freqshift", Config::default(), wires! { "in": y, "shift": shift }).out("up");
        let hz = b.scale(tune, detune);
        let ring = b.scale(comb, 0.93);
        let rung = b.place(&format!("{name} comb"), "comb", Config::default(), wires! {
            "in": y, "freq": hz, "feedback": ring, "damp": 0.35,
        });
        let y = b.mix(y, rung.out("out"), comb);
        // The clipper bounds the ring whatever the knobs say.
        let y = b.tanh(y);
        let y = b.label(y, "soft clip");
        let clean = b.place(&format!("{name} lows out"), "dcblock", Config::default(), wires! { "in": y, "freq": 45.0 }).first();
        b.close(fb, clean);
        clean
    };
    let l = side("left", x.l, shift, 1.0);
    let r = side("right", x.r, other, 1.007);
    b.stereo_out(Stereo { l, r });
    finish(b)
}

pub fn mangle() -> Arc<Patch> {
    let mut b = device("Mangle", "performance", "One knob from slightly wrong to utterly wrecked.", 0.0);
    let x = b.stereo_in();
    let all = b.knob(percent("mangle", 0.4, "The big knob: brings in everything below at once."));

    let shift = b.knob(plain("shift", 35.0, -600.0, 600.0, "Hertz added on every trip around the ring: phasing, then metal.").unit(Unit::Hz));
    let shift = amount(&mut b, all, shift, "shift Hz");
    let comb = b.knob(percent("comb", 0.4, "A tuned pipe that the sound rings in."));
    let comb = amount(&mut b, all, comb, "comb amount");
    let tune = b.knob(hz("comb tune", 220.0, 40.0, 2000.0, "Note of the pipe."));
    let back = b.knob(percent("feedback", 0.55, "How much of the output goes round again."));
    let back = amount(&mut b, all, back, "ring amount");
    let y = b.stage("ring", &ring(), x, &[shift, comb, tune, back]);

    let drive = b.knob(percent("crush", 0.5, "Distortion after the ring."));
    let drive = amount(&mut b, all, drive, "crush amount");
    let push = b.scale(drive, 30.0);
    let push = b.label(push, "drive dB");
    let curve = b.scale(drive, 2.6);
    let curve = b.label(curve, "soft to folded");
    let y = b.effect("distortion", "sat", y, wires! {
        "drive": push, "curve": curve,
        "tone": swing("tone", -0.15, "Dark to bright."),
    });

    let dust = b.knob(percent("dust", 0.45, "Scatters the sound into grains and lets them ring."));
    let dust = amount(&mut b, all, dust, "dust amount");
    let y = b.effect("grains", "cloud", y, wires! {
        "mix": dust, "density": 0.7, "decay": 1.6, "blur": 0.35, "feedback": 0.3, "scatter": 0.35,
        "grain": seconds("grain", 0.09, 0.02, 0.6, "Dust to long streaks."),
        "pitch": semitones("grain pitch", 0.0, -24.0, 24.0, "Transposes the grains.").steps(),
    });
    let t = b.knob(mix(0.8));
    let dry = b.instep("dry in step", x, "sat");
    let y = b.blend("mix with dry", dry, y, t);
    let g = b.knob(db("output", 0.0, -24.0, 12.0, "Level afterwards."));
    let y = b.level("volume", y, g);
    b.stereo_out(y);
    b.section("mangle", View::Scope, &["mangle"], Some("ring"));
    b.section("ring", View::Knobs, &["shift", "comb", "comb tune", "feedback"], None);
    b.section("crush", View::Knobs, &["crush", "tone"], None);
    b.section("dust", View::Grains, &["dust", "grain", "grain pitch"], Some("grains"));
    b.section("out", View::Knobs, &["mix", "output"], None);
    finish(b)
}

pub fn mangle_presets() -> Vec<Preset> {
    vec![
        Preset::new("Slightly wrong", &["subtle"], &[("mangle", 0.2), ("shift", 12.0), ("mix", 0.6)]),
        Preset::new("Rusty pipe", &["metallic"], &[("mangle", 0.7), ("shift", 0.0), ("comb", 1.0), ("comb tune", 146.8), ("dust", 0.2), ("crush", 0.4)]),
        Preset::new("Spiral staircase", &["special"], &[("mangle", 0.8), ("shift", 90.0), ("feedback", 0.95), ("comb", 0.15), ("crush", 0.1), ("dust", 0.25)]),
        Preset::new("Burnt speaker", &["hard"], &[("mangle", 0.85), ("shift", 0.0), ("comb", 0.1), ("crush", 1.0), ("tone", -0.5), ("dust", 0.0), ("feedback", 0.2), ("output", -6.0)]),
        Preset::new("Sandstorm", &["texture"], &[("mangle", 0.9), ("dust", 1.0), ("grain", 0.03), ("shift", 25.0), ("crush", 0.35), ("comb", 0.2)]),
        Preset::new("Octave ghosts", &["pad", "texture"], &[("mangle", 0.7), ("dust", 1.0), ("grain", 0.3), ("grain pitch", 12.0), ("crush", 0.05), ("shift", 4.0), ("comb", 0.0), ("feedback", 0.4)]),
        Preset::new("Demolition", &["extreme"], &[("mangle", 1.0), ("shift", -240.0), ("comb", 0.8), ("comb tune", 90.0), ("feedback", 1.0), ("crush", 1.0), ("dust", 0.6), ("mix", 1.0), ("output", -3.0)]),
    ]
}
