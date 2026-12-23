//! A mono synthesizer whose filter is a ladder of transistors.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Patch, PatchBuilder, Sig, View, VoiceMode};

use super::filter::{LADDER, tuned};
use super::parts::*;
use crate::Preset;

fn to_hz(b: &mut PatchBuilder, note: Sig) -> Sig {
    let from_a = b.offset(note, -69.0);
    let octaves = b.scale(from_a, 1.0 / 12.0);
    let ratio = b.exp2(octaves);
    b.scale(ratio, 440.0)
}

/// Note plus vibrato from the wheel.
fn pitch() -> Arc<Patch> {
    let mut b = PatchBuilder::new("pitch");
    let note = b.voice_note();
    let trig = b.voice_trigger();
    let lfo = b.place("vibrato", "lfo", Config::default(), wires! {
        "hz": hz("vibrato rate", 5.4, 0.5, 9.0, "Speed of the vibrato."), "trig": trig, "fade": 0.25,
    });
    let depth = b.knob(plain("vibrato", 0.0, 0.0, 1.0, "Vibrato in semitones; the mod wheel adds more."));
    let wheel = b.mod_wheel();
    let more = b.scale(wheel, 0.4);
    let depth = b.add(depth, more);
    let bend = b.mul(lfo.first(), depth);
    let at = b.add(note, bend);
    b.output("note", at);
    finish(b)
}

/// Two waves, a square below them, and noise.
fn oscillators() -> Arc<Patch> {
    let mut b = PatchBuilder::new("oscillators");
    let note = b.input("note");
    let osc = |b: &mut PatchBuilder, key: &str, note: Sig, shape: Sig, width: Sig| {
        let hertz = to_hz(b, note);
        b.place(key, "osc", Config::default(), wires! { "hz": hertz, "shape": shape, "width": width, "drift": 0.25 }).first()
    };
    let width = b.knob(plain("width", 0.5, 0.05, 0.95, "Width of the pulse waves: ½ is hollow, narrow is nasal.").unit(innards_engine::Unit::Percent));
    let one = b.knob(plain("wave 1", 2.0, 0.0, 3.0, "Sine, triangle, saw, pulse, and everything between."));
    let two = b.knob(plain("wave 2", 2.0, 0.0, 3.0, "The same for the second oscillator."));
    let first = osc(&mut b, "wave 1", note, one, width);
    let apart = b.knob(semitones("interval", 0.0, -24.0, 24.0, "How far the second oscillator stands from the first."));
    let fine = b.knob(plain("detune", 7.0, -50.0, 50.0, "Cents between the oscillators: a few make them beat and swell.").unit(innards_engine::Unit::Cents));
    let fine = b.scale(fine, 0.01);
    let other = b.sum(&[note, apart, fine]);
    let second = osc(&mut b, "wave 2", other, two, width);
    let level = b.knob(percent("level 2", 0.8, "Level of the second oscillator."));
    let second = b.mul(second, level);
    let low = b.offset(note, -12.0);
    let square = b.konst(3.0);
    let half = b.konst(0.5);
    let sub = osc(&mut b, "sub", low, square, half);
    let level = b.knob(percent("sub", 0.3, "A square one octave below."));
    let sub = b.mul(sub, level);
    let hiss = b.place("noise", "noise", Config::default(), vec![]).out("white");
    let level = b.knob(percent("noise", 0.0, "Breath, wind, spray."));
    let hiss = b.mul(hiss, level);
    let all = b.sum(&[first, second, sub, hiss]);
    let out = b.scale(all, 0.35);
    b.output("out", out);
    finish(b)
}

/// ADSR with knobs of its own.
fn envelope(names: [&str; 4], at: [f32; 4], what: &str) -> Arc<Patch> {
    let mut b = PatchBuilder::new("envelope");
    let (gate, trig) = (b.voice_gate(), b.voice_trigger());
    let env = b.place("envelope", "adsr", Config::default(), wires! {
        "gate": gate, "trig": trig,
        "attack": seconds(names[0], at[0], 0.001, 4.0, &format!("How long {what} takes to rise.")),
        "decay": seconds(names[1], at[1], 0.01, 8.0, &format!("How long {what} takes to fall to where it stays.")),
        "sustain": percent(names[2], at[2], &format!("Where {what} stays while the key is held.")),
        "release": seconds(names[3], at[3], 0.005, 8.0, &format!("How long {what} takes to end after the key.")),
    });
    b.output("out", env.first());
    finish(b)
}

/// Everything that moves the cutoff, in octaves.
fn sweep() -> Arc<Patch> {
    let mut b = PatchBuilder::new("sweep");
    let note = b.input("note");
    let env = b.instance1("filter envelope", &envelope(["f attack", "f decay", "f sustain", "f release"], [0.003, 0.45, 0.25, 0.25], "the filter"), &[]);
    let base = b.knob(hz("cutoff", 700.0, 40.0, 9000.0, "Where the filter stands before the envelope opens it."));
    let base = b.log2(base);
    let depth = b.knob(plain("env", 3.0, -5.0, 7.0, "Octaves the envelope throws the filter open, or shut if negative."));
    let v = b.voice_velocity();
    let touch = b.knob(percent("touch", 0.4, "How much harder notes are brighter and louder."));
    let one = b.konst(1.0);
    let v = b.mix(one, v, touch);
    let opened = b.mul(env, depth);
    let opened = b.mul(opened, v);
    let keys = b.knob(percent("key follow", 0.5, "How far the filter follows the keyboard: at 100 % every note is equally bright."));
    let from_c = b.offset(note, -48.0);
    let key = b.scale(from_c, 1.0 / 12.0);
    let key = b.mul(key, keys);
    let rate = b.instance1("speed", &speed(hz("LFO rate", 2.0, 0.05, 16.0, "Speed of the LFO when sync is off."), true, 4), &[]);
    let lfo = b.place("filter LFO", "lfo", Config::default(), wires! { "hz": rate, "smooth": 0.003 }).first();
    let sway = b.knob(plain("LFO", 0.0, 0.0, 3.0, "Octaves the LFO moves the filter."));
    let swung = b.mul(lfo, sway);
    let press = b.voice_pressure();
    let press = b.scale(press, 2.0);
    let octaves = b.sum(&[base, opened, key, swung, press]);
    b.output("octaves", octaves);
    finish(b)
}

fn filter() -> Arc<Patch> {
    let mut b = PatchBuilder::new("filter");
    let (x, octaves) = (b.input("in"), b.input("octaves"));
    let cutoff = b.instance1("cutoff scale", &tuned(&LADDER), &[octaves]);
    let push = b.knob(db("push", 0.0, -18.0, 18.0, "Level into the first transistors: clean and deep, or thick and growling."));
    let hot = b.gain_db(x, push);
    let knob = dial("resonance", 3.0, "Sharpens the edge; above 9 the ladder whistles by itself.");
    let ring = b.turn(knob.clone(), 0.0, 1.0);
    let y = b.solder("ladder", &schematic("transistor-ladder"), COARSE, wires! { "In": hot, "Drive": 0.4, "Cutoff": cutoff, "Resonance": ring }).first();
    let back = b.scale(push, -0.85);
    // Resonance thins out the bass of every ladder, until it drowns the
    // rest in a whistle.
    let knob = b.knob(knob);
    let fill = b.curve(knob, &[(0.0, 4.0), (8.0, 8.5), (9.0, 4.0), (10.0, -6.0)]);
    let level = b.add(back, fill);
    let y = b.gain_db(y, level);
    b.output("out", y);
    finish(b)
}

fn amp() -> Arc<Patch> {
    let mut b = PatchBuilder::new("amp");
    let x = b.input("in");
    let env = b.instance1("loudness", &envelope(["attack", "decay", "sustain", "release"], [0.003, 0.6, 0.75, 0.12], "the note"), &[]);
    let v = b.voice_velocity();
    let touch = b.knob(percent("touch", 0.4, "How much harder notes are brighter and louder."));
    let one = b.konst(1.0);
    let v = b.mix(one, v, touch);
    let gain = b.mul(env, v);
    let y = b.mul(x, gain);
    b.output("out", y);
    finish(b)
}

pub fn laddermono() -> Arc<Patch> {
    let mut b = device("Ladder Mono", "synth", "One voice, two oscillators and a real ladder of transistors: basses that lean and leads that sing.", 0.1);
    b.voice_mode(VoiceMode::mono(0.03, true));
    let note = b.instance1("pitch", &pitch(), &[]);
    let x = b.instance1("oscillators", &oscillators(), &[note]);
    let octaves = b.instance1("sweep", &sweep(), &[note]);
    let y = b.instance1("filter", &filter(), &[x, octaves]);
    let y = b.instance1("amp", &amp(), &[y]);
    let y = b.voice_sum(y);
    let y = b.label(y, "the voice");
    let y = b.effect("drive", "sat", Stereo::both(y), wires! {
        "drive": db("drive", 0.0, 0.0, 30.0, "Overdrive behind the synth."), "curve": 0.7, "bias": 0.1,
    });
    let y = b.gain_both(y, db("level", 0.0, -24.0, 12.0, "Level into the mix."));
    b.stereo_out(y);
    b.section("oscillators", View::Scope, &["wave 1", "wave 2", "interval", "detune", "level 2"], Some("oscillators/wave 1"));
    b.section("mixer", View::Knobs, &["width", "sub", "noise"], None);
    b.section("ladder", View::Circuit, &["cutoff", "resonance", "push", "env", "key follow"], Some("filter/ladder"));
    b.section("filter envelope", View::Envelope, &["f attack", "f decay", "f sustain", "f release"], Some("sweep/filter envelope/envelope"));
    b.section("loudness", View::Envelope, &["attack", "decay", "sustain", "release"], Some("amp/loudness/envelope"));
    b.section("movement", View::Scope, &["LFO", "sync", "cycle", "LFO rate", "vibrato", "vibrato rate"], Some("sweep/filter LFO"));
    b.section("out", View::Knobs, &["touch", "drive", "level"], None);
    finish(b)
}

pub fn laddermono_presets() -> Vec<Preset> {
    vec![
        Preset::new("leaning bass", &["bass", "warm", "classic"], &[("cutoff", 300.0), ("env", 2.5), ("f decay", 0.35), ("sub", 0.5), ("resonance", 2.5)]),
        Preset::new("round sub", &["bass", "deep", "soft"], &[("wave 1", 1.0), ("wave 2", 0.0), ("interval", -12.0), ("cutoff", 220.0), ("env", 1.5), ("resonance", 0.0), ("sub", 0.4), ("touch", 0.3), ("level", 1.0)]),
        Preset::new("rubber step", &["bass", "funk", "resonant"], &[("cutoff", 220.0), ("resonance", 6.5), ("env", 3.5), ("f decay", 0.18), ("f sustain", 0.05), ("sustain", 0.5), ("wave 2", 3.0), ("level", 2.0)]),
        Preset::new("growler", &["bass", "dirty", "thick"], &[("detune", 14.0), ("cutoff", 260.0), ("env", 3.0), ("push", 12.0), ("drive", 8.0), ("sub", 0.4), ("resonance", 4.0), ("level", -1.0)]),
        Preset::new("singing lead", &["lead", "smooth", "glide"], &[("cutoff", 1400.0), ("env", 1.5), ("resonance", 3.5), ("vibrato", 0.15), ("f sustain", 0.7), ("sustain", 0.9), ("detune", 5.0), ("sub", 0.0)]),
        Preset::new("fifth avenue", &["lead", "fifth", "seventies"], &[("interval", 7.0), ("detune", 4.0), ("cutoff", 900.0), ("env", 2.5), ("resonance", 4.0), ("sub", 0.1), ("push", 6.0)]),
        Preset::new("whistling kettle", &["lead", "sine", "whistle"], &[("wave 1", 0.0), ("level 2", 0.0), ("sub", 0.0), ("noise", 0.03), ("cutoff", 700.0), ("resonance", 10.0), ("env", 0.0), ("key follow", 1.0), ("vibrato", 0.2), ("level", 0.0)]),
        Preset::new("brass section of one", &["brass", "swell", "bright"], &[("f attack", 0.06), ("cutoff", 380.0), ("env", 3.6), ("f decay", 0.7), ("f sustain", 0.6), ("attack", 0.02), ("resonance", 1.5), ("sub", 0.1)]),
        Preset::new("square hero", &["lead", "hollow", "chiptune"], &[("wave 1", 3.0), ("wave 2", 3.0), ("width", 0.5), ("interval", 12.0), ("level 2", 0.4), ("sub", 0.0), ("cutoff", 2500.0), ("env", 1.5), ("resonance", 2.0)]),
        Preset::new("nasal reed", &["lead", "pulse", "thin"], &[("wave 1", 3.0), ("level 2", 0.0), ("width", 0.14), ("sub", 0.0), ("cutoff", 1500.0), ("env", 1.5), ("resonance", 5.0), ("key follow", 0.8), ("level", 4.0)]),
        Preset::new("wobble floor", &["bass", "lfo", "dubstep"], &[("wave 1", 2.5), ("wave 2", 3.0), ("interval", -12.0), ("cutoff", 260.0), ("env", 0.0), ("LFO", 2.2), ("cycle", 5.0), ("resonance", 5.5), ("push", 8.0), ("f sustain", 1.0), ("sustain", 1.0), ("level", 1.0)]),
        Preset::new("short pluck", &["pluck", "short", "sequence"], &[("cutoff", 350.0), ("env", 4.0), ("f decay", 0.12), ("f sustain", 0.0), ("decay", 0.25), ("sustain", 0.0), ("release", 0.1), ("resonance", 4.5), ("sub", 0.1), ("level", 7.0)]),
        Preset::new("wind machine", &["noise", "effect", "sweep"], &[("wave 1", 0.0), ("level 2", 0.0), ("sub", 0.0), ("noise", 0.8), ("cutoff", 600.0), ("LFO", 1.5), ("cycle", 1.0), ("resonance", 7.0), ("push", -15.0), ("env", 0.0), ("attack", 0.5), ("release", 1.2), ("sustain", 1.0), ("level", 3.0)]),
        Preset::new("detuned giant", &["lead", "wide", "trance"], &[("detune", 24.0), ("level 2", 1.0), ("sub", 0.5), ("cutoff", 1800.0), ("env", 2.0), ("resonance", 2.0), ("push", 4.0), ("f sustain", 0.5)]),
    ]
}
