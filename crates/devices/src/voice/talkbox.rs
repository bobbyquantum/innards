//! talkbox: a synth with somebody's mouth on it. The chord comes from the
//! oscillators, the words from a singer nobody hears.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Patch, PatchBuilder, Sig, View, VoiceMode};

use super::parts::{self, *};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "talkbox", build, presets };

fn build() -> Arc<Patch> {
    let mut b = device("Talkbox", "voice", "Synth notes and chords that speak the words written on them.", 0.08);
    b.voice_mode(VoiceMode::poly(10));

    let reed = b.instance("synth", &synth(), &[]);
    let synth = parts::collect(&mut b, Stereo::of(&reed));
    // The mouth knows its words a moment early; the synth waits for it.
    let synth = b.instep("synth in step", synth, "singer:1");
    let cue = b.instance("cue", &cue(), &[]);
    let words = b.instance1("mouth", &mouth(), &cue);
    let y = Stereo::of(&b.instance("tube", &tube(), &[words, synth.l, synth.r]));
    let y = b.stage("amp", &amp(), y, &[]);
    let y = b.stage("chorus", &chorus(), y, &[]);
    let y = b.stage("room", &parts::space(0.08, 0.3), y, &[]);
    let y = b.stage("output", &parts::output(6.0), y, &[]);
    b.stereo_out(y);

    b.section("Synth", View::Scope, &["wave", "stack", "sub", "vibrato"], Some("synth/first wave"));
    b.section("Envelope", View::Envelope, &["attack", "decay", "sustain", "release"], Some("synth/shape"));
    b.section("Mouth", View::Voice, &["vowel", "diction", "breath", "touch"], Some("mouth/throat"));
    b.section("Tube", View::Bands, &["throat", "smear", "hiss", "clean"], Some("tube/tube"));
    b.section("Amp", View::Knobs, &["thin", "bite", "drive", "chorus", "room", "room size"], None);
    b.section("Output", View::Knobs, &["level"], None);
    finish(b)
}

/// What is made to speak: two detuned waves and a sub, bright enough that
/// every vowel finds its overtones.
fn synth() -> Arc<Patch> {
    let mut b = PatchBuilder::new("synth");
    let note = b.voice_note();
    let trig = b.voice_trigger();
    let depth = b.knob(percent("vibrato", 0.0, "Pitch swing that comes in on long notes; the mod wheel adds more."));
    let wheel = b.mod_wheel();
    let depth = b.max(depth, wheel);
    let depth = b.scale(depth, 0.6);
    let lfo = b.place("swing", "lfo", Config::default(), wires! { "hz": 5.8, "trig": trig, "fade": 0.35 });
    let swing = b.mul(lfo.first(), depth);
    let pitch = b.add(note, swing);
    let pitch = b.label(pitch, "pitch");
    let octaves = b.offset(pitch, -69.0);
    let octaves = b.scale(octaves, 1.0 / 12.0);
    let ratio = b.exp2(octaves);
    let hz = b.scale(ratio, 440.0);
    let hz = b.label(hz, "note to Hz");

    let wave = b.knob(percent("wave", 0.0, "From a sawtooth to a hollow pulse."));
    let shape = b.offset(wave, 2.0);
    let stack = b.knob(percent("stack", 0.25, "Pulls the two oscillators apart: from one reed to a wide stack."));
    let apart = b.scale(stack, 0.009);
    let mut oscs = Vec::new();
    for (key, sign) in [("first wave", 1.0), ("second wave", -1.0)] {
        let off = b.scale(apart, sign);
        let off = b.offset(off, 1.0);
        let f = b.mul(hz, off);
        oscs.push(b.place(key, "osc", Config::default(), wires! { "hz": f, "shape": shape, "width": 0.3, "drift": 0.15 }).first());
    }
    let low = b.scale(hz, 0.5);
    let sub = b.place("sub wave", "osc", Config::default(), wires! { "hz": low, "shape": 2.6, "drift": 0.0 }).first();
    let sub_level = b.knob(percent("sub", 0.15, "An octave below, for chest."));
    let sub = b.mul(sub, sub_level);

    let gate = b.voice_gate();
    let env = b.place("shape", "adsr", Config::default(), wires! {
        "gate": gate, "trig": trig,
        "attack": seconds("attack", 0.004, 0.001, 2.0, "How fast the synth comes in."),
        "decay": seconds("decay", 0.4, 0.01, 8.0, "How long it takes to settle."),
        "sustain": percent("sustain", 0.85, "Level while a key is held."),
        "release": seconds("release", 0.28, 0.05, 4.0, "How long it rings; too short swallows the last consonant."),
    });
    let hard = parts::touch(&mut b, 0.7);
    let gain = b.mul(hard, hard);
    let gain = b.mul(env.first(), gain);
    let gain = b.scale(gain, 0.5);
    // Mostly in the middle, the way a tube would be, with a little width.
    let (near, far) = (b.span(stack, 0.5, 0.75), b.span(stack, 0.5, 0.25));
    let mut side = |near: Sig, far: Sig| {
        let (p, q) = (b.mul(oscs[0], near), b.mul(oscs[1], far));
        let y = b.sum(&[p, q, sub]);
        b.mul(y, gain)
    };
    let y = Stereo { l: side(near, far), r: side(far, near) };
    b.stereo_out(y);
    finish(b)
}

/// All keys share one mouth: works out when it opens, closes and starts a
/// new syllable. Keys struck within a few hundredths of a second are one
/// chord and one syllable.
fn cue() -> Arc<Patch> {
    let mut b = PatchBuilder::new("cue");
    let (gate, trig, word, hard) = (b.voice_gate(), b.voice_trigger(), b.voice_syllable(), b.voice_velocity());
    let held = b.voice_sum(gate);
    let held = b.label(held, "keys down");
    let struck = b.voice_sum(trig);
    let struck = b.label(struck, "keys struck now");

    // Seconds since the last syllable.
    let (since, back) = b.feedback("time since");
    let sr = b.sample_rate();
    let one = b.konst(1.0);
    let step = b.div(one, sr);
    let (still, zero) = (b.konst(0.045), b.konst(0.0));
    let rested = b.gt(since, still);
    let go = b.min(rested, struck);
    let go = b.label(go, "new syllable");
    let next = b.add(since, step);
    let most = b.konst(10.0);
    let next = b.min(next, most);
    let next = b.select(go, zero, next);
    b.close(back, next);

    let mut latest = |x: Sig, name: &str| {
        let x = b.mul(x, trig);
        let sum = b.voice_sum(x);
        let many = b.max(struck, one);
        let mean = b.div(sum, many);
        b.place(name, "s&h", Config::default(), wires! { "in": mean, "trig": go }).out("held")
    };
    let word = latest(word, "word");
    let hard = latest(hard, "strength");
    b.output("gate", held);
    b.output("trig", go);
    b.output("word", word);
    b.output("strength", hard);
    finish(b)
}

/// The singer behind the synth. Always on the same low note, whose close
/// overtones show the vowels best; only the shape of its mouth is heard.
fn mouth() -> Arc<Patch> {
    let mut b = PatchBuilder::new("mouth");
    let (gate, trig, word, hard) = (b.input("gate"), b.input("trig"), b.input("word"), b.input("strength"));
    let quick = parts::diction(&mut b, 0.3);
    let k = b.place("throat", "singer", Timing::Ahead.config(), wires! {
        "note": 45.0, "gate": gate, "trig": trig, "syllable": word, "velocity": hard, "consonants": quick,
        "breath": percent("breath", 0.06, "Air blown through the tube along with the tone."),
        "vibrato": 0.0, "drift": 0.0, "scoop": 0.0, "tension": 0.6, "gender": -0.3, "ring": 0.2, "brightness": 0.2,
        "mouth": plain("vowel", 3.0, 0.0, 5.0, "What notes without words say: 0 mm, 1 ooh, 2 oh, 3 ah, 4 eh, 5 ee; sweep it for a wah."),
    });
    b.output("voice", k.out("out"));
    finish(b)
}

/// The synth leaves the singer's mouth.
fn tube() -> Arc<Patch> {
    let mut b = PatchBuilder::new("tube");
    let voice = b.input("voice");
    let x = Stereo { l: b.input("synth l"), r: b.input("synth r") };
    let smear = b.knob(percent("smear", 0.15, "Short speaks clearly, long lets the vowels melt into the chord."));
    let release = b.sweep(smear, 10.0, 350.0);
    let release = b.label(release, "release in ms");
    let k = b.place("tube", "vocoder", mode(40), wires! {
        "voice": voice, "carrier l": x.l, "carrier r": x.r, "attack": 1.5, "release": release, "tilt": 1.0,
        "flatten": 0.6, "noise": 0.35,
        "sibilance": percent("hiss", 0.25, "The mouth's own s, t and f, for clear words."),
        "formant": semitones("throat", 0.0, -9.0, 9.0, "Size of the mouth: down is a giant, up a toy."),
    });
    let clean = b.knob(percent("clean", 0.0, "The synth itself, past the mouth."));
    let clean = b.times(x, clean);
    let wet = Stereo { l: k.out("left"), r: k.out("right") };
    let y = b.plus(wet, clean);
    b.stereo_out(y);
    finish(b)
}

/// A small guitar amp, where such a tube usually ends up.
fn amp() -> Arc<Patch> {
    let mut b = PatchBuilder::new("amp");
    let x = b.stereo_in();
    let y = b.effect_with("eq", "eq8", mode(0), x, wires! {
        "output": 14.0, "low cut": hz("thin", 90.0, 40.0, 800.0, "Takes the bottom out, down to the size of a doorbell."), "freq 2": 450.0, "gain 2": -1.5,
        "freq 3": 2400.0, "q 3": 0.8,
        "gain 3": db("bite", 2.0, -9.0, 9.0, "The nasal edge that cuts through a band."),
    });
    let y = b.effect("speaker", "sat", y, wires! {
        "drive": db("drive", 6.0, 0.0, 30.0, "Warmth to growl from the amp.") , "curve": 0.8, "bias": 0.15,
    });
    b.stereo_out(y);
    finish(b)
}

fn chorus() -> Arc<Patch> {
    let mut b = PatchBuilder::new("chorus");
    let x = b.stereo_in();
    let amount = b.knob(percent("chorus", 0.2, "Doubles and widens the talking synth."));
    let mix = b.scale(amount, 0.55);
    let y = b.effect("copies", "chorus", x, wires! { "rate": 0.6, "depth": 0.3, "voices": 3.0, "low cut": 180.0, "mix": mix });
    b.stereo_out(y);
    finish(b)
}

#[rustfmt::skip]
fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("tube in the teeth", &["funk", "lead", "classic"], &[("wave", 0.0), ("stack", 0.1), ("drive", 12.0), ("bite", 4.0), ("vibrato", 0.25)]),
        p("robot parade", &["robot", "chords", "vocoder"], &[("wave", 0.5), ("stack", 0.3), ("smear", 0.05), ("hiss", 0.4), ("chorus", 0.1)]),
        p("satin machine", &["soft", "chords", "smooth"], &[("attack", 0.02), ("stack", 0.5), ("smear", 0.35), ("drive", 3.0), ("bite", 0.0), ("chorus", 0.45), ("room", 0.18), ("room size", 0.5), ("level", -1.5)]),
        p("giant at the door", &["low", "monster", "dark"], &[("throat", -6.0), ("sub", 0.7), ("drive", 14.0), ("bite", 0.0), ("breath", 0.3)]),
        p("toy astronaut", &["small", "high", "toy"], &[("throat", 5.0), ("wave", 0.8), ("sub", 0.0), ("drive", 4.0), ("room", 0.12)]),
        p("melting choir", &["pad", "smear", "wide"], &[("attack", 0.25), ("release", 1.2), ("smear", 0.8), ("stack", 0.9), ("chorus", 0.6), ("room", 0.35), ("room size", 0.75), ("drive", 2.0), ("level", -3.0)]),
        p("wah without words", &["wah", "funk", "short"], &[("vowel", 4.0), ("decay", 0.18), ("sustain", 0.25), ("drive", 10.0), ("bite", 3.0), ("clean", 0.1)]),
        p("broken intercom", &["dirty", "lofi", "growl"], &[("drive", 26.0), ("wave", 1.0), ("thin", 420.0), ("breath", 0.2), ("bite", 7.0), ("sub", 0.0), ("smear", 0.0), ("level", -4.0)]),
        p("talking strings", &["ensemble", "wide", "warm"], &[("attack", 0.08), ("release", 0.6), ("stack", 1.0), ("vibrato", 0.2), ("chorus", 0.7), ("smear", 0.2), ("room", 0.25), ("room size", 0.6), ("level", -2.0)]),
    ]
}
