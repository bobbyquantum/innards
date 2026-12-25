//! Old Voltage: a mono synth in which everything the sound passes through is a
//! circuit. Two oscillators, a mixer, a ladder of transistors, two contours and
//! an amplifier, each on its own board (see `boards`).
//!
//! What is left to numbers is what a technician does with trimmers: the volts
//! for a pitch, and how far a pot has to be turned for so many seconds.

use std::sync::Arc;

use innards_circuit::Circuit;
use innards_devices::effects::parts::*;
use innards_devices::wires;
use innards_dsp::Config;
use innards_engine::{Chip, ParamSpec, Patch, PatchBuilder, Sig, Unit, View, VoiceMode};

use super::boards;

/// Volts for a pitch: a + b·o + c·o² + d·k + e·k² + f·k³ + g·k⁴, with o octaves from A4 and k kilohertz.
const TUNE: [f32; 7] = [9.618_075, 1.0442928, 0.005297253, 0.124725305, 0.011421071, -0.003281941, 0.0005804337];

fn named(name: &str, mut c: Circuit) -> Arc<Circuit> {
    c.name = name.into();
    Arc::new(c)
}

fn solder(b: &mut PatchBuilder, key: &str, c: &Arc<Circuit>, steps: u32, w: Wires) -> Chip {
    let v: Vec<(String, Sig)> = w.into_iter().map(|(p, w)| (p.clone(), b.wire(&p, w))).collect();
    let v: Vec<(&str, Sig)> = v.iter().map(|(p, s)| (p.as_str(), *s)).collect();
    b.circuit(key, c, steps, &v)
}

fn cents(name: &str, v: f32, lo: f32, hi: f32, doc: &str) -> ParamSpec {
    plain(name, v, lo, hi, doc).unit(Unit::Cents)
}

fn pitch() -> Arc<Patch> {
    let mut b = PatchBuilder::new("keyboard");
    let (note, trig) = (b.voice_note(), b.voice_trigger());
    let lfo = b.place("vibrato", "lfo", Config::default(), wires! { "hz": hz("vibrato rate", 5.4, 0.5, 9.0, "Speed of the vibrato."), "trig": trig, "fade": 0.25 });
    let depth = b.knob(plain("vibrato", 0.0, 0.0, 1.0, "Vibrato in semitones; the mod wheel adds more."));
    let wheel = b.mod_wheel();
    let more = b.scale(wheel, 0.4);
    let depth = b.add(depth, more);
    let bend = b.mul(lfo.first(), depth);
    let at = b.add(note, bend);
    b.output("note", at);
    finish(b)
}

/// Note to volts, with what a technician does to the trimmers built in.
fn volts() -> Arc<Patch> {
    let mut b = PatchBuilder::new("volts");
    let note = b.input("note");
    let (low, high) = (b.konst(0.0), b.konst(111.0));
    let note = b.clamp(note, low, high);
    // The core flips on a time step, and steps are longer at low sample rates:
    // 14 cents too sharp at 32 kHz, 10 too flat at 96.
    let rate = b.sample_rate();
    let ms = b.konst(1000.0);
    let step = b.div(ms, rate);
    let step = b.offset(step, -1.0 / 48.0);
    let bend = b.scale(step, 188.82);
    let bend = b.offset(bend, 11.08);
    let sharp = b.mul(bend, step);
    let sharp = b.label(sharp, "semitones too sharp");
    let note = b.sub(note, sharp);
    let from_a = b.offset(note, -69.0);
    let o = b.scale(from_a, 1.0 / 12.0);
    let r = b.exp2(o);
    let k = b.scale(r, 0.44);
    let mut y = b.konst(TUNE[6]);
    for i in [5, 4, 3] {
        let z = b.mul(y, k);
        y = b.offset(z, TUNE[i]);
    }
    let y = b.mul(y, k);
    let bend = b.scale(o, TUNE[2]);
    let slope = b.offset(bend, TUNE[1]);
    let line = b.mul(slope, o);
    let v = b.add(y, line);
    let v = b.offset(v, TUNE[0]);
    b.output("volts", v);
    finish(b)
}

fn level_of(i: usize) -> ParamSpec {
    match i {
        0 => percent("level 1", 0.8, "Level of the first oscillator. High levels push the ladder until it growls."),
        _ => percent("level 2", 0.75, "Level of the second oscillator."),
    }
}

/// One oscillator: the core, and the shaper if its wave asks for it.
fn oscillator(i: usize) -> Arc<Patch> {
    let name = ["oscillator one", "oscillator two"][i];
    let mut b = PatchBuilder::new(name);
    let note = b.input("note");
    let drift = b.place("drift", "lfo", Config::default(), wires! { "hz": [0.31, 0.43][i], "shape": 6.0 }).first();
    let far = b.knob(cents("drift", 3.0, 0.0, 20.0, "How far each oscillator wanders by itself, like old ones do."));
    let far = b.scale(far, 0.01);
    let drift = b.mul(drift, far);
    let at = b.add(note, drift);
    let v = b.instance1("volts", &volts(), &[at]);
    // Turned down in the mixer it gets no volts either, and the board sleeps.
    let level = b.knob(level_of(i));
    let heard = b.konst(0.001);
    let heard = b.gt(level, heard);
    let v = b.mul(v, heard);
    let v = b.label(v, "volts, if it is heard");
    let core = solder(&mut b, "core", &named("Sawtooth Oscillator", boards::saw_core()), 4, wires! { "Pitch": v });
    let saw = core.first();
    let wave = b.knob(plain(&format!("wave {}", i + 1), 1.0, 0.0, 2.0, "0 triangle, 1 sawtooth, 2 pulse, and everything between."));
    let one = b.konst(1.0);
    let zero = b.konst(0.0);
    let off = b.sub(wave, one);
    let off = b.abs(off);
    let still = b.konst(0.004);
    let used = b.gt(off, still);
    let used = b.label(used, "is the shaper used?");
    let into = b.mul(saw, used);
    let width = b.knob(plain("width", 0.5, 0.05, 0.95, "How wide the pulse waves are: ½ is hollow, narrow is nasal.").unit(Unit::Percent));
    // Where the pot has to stand for that.
    let turned = b.scale(width, -1.0);
    let pot = b.offset(turned, 0.92);
    let shaped = solder(&mut b, "shaper", &named("Wave Shaper", boards::shaper()), 2, wires! { "Saw": into, "Width": pot });
    let near_saw = b.min(off, one);
    let dry = b.sub(one, near_saw);
    let low = b.sub(one, wave);
    let low = b.max(low, zero);
    let high = b.sub(wave, one);
    let high = b.max(high, zero);
    let a = b.mul(shaped.out("Triangle"), low);
    let a = b.scale(a, 1.25);
    let c = b.mul(shaped.out("Pulse"), high);
    let s = b.mul(saw, dry);
    let y = b.sum(&[a, s, c]);
    b.output("out", y);
    finish(b)
}

/// A knob in seconds onto a logarithmic pot whose whole travel is `most`.
fn time_pot(b: &mut PatchBuilder, k: ParamSpec, most: f32) -> Sig {
    let name = format!("{} pot", k.name);
    let k = b.knob(k);
    let x = b.scale(k, 99.0 / most);
    let x = b.offset(x, 1.0);
    let x = b.log2(x);
    let x = b.scale(x, 1.0 / 100f32.log2());
    b.label(x, &name)
}

fn envelope(name: &str, names: [&str; 4], at: [f32; 4], what: &str) -> Arc<Patch> {
    let mut b = PatchBuilder::new(name);
    let (gate, trig) = (b.voice_gate(), b.voice_trigger());
    let pulse = b.place("trigger pulse", "ahd", Config::default(), wires! { "trig": trig, "attack": 0.0, "hold": 0.0003, "decay": 0.0002 }).first();
    let a = time_pot(&mut b, seconds(names[0], at[0], 0.001, 3.0, &format!("How long {what} takes to rise.")), 3.1);
    let d = time_pot(&mut b, seconds(names[1], at[1], 0.01, 10.0, &format!("How long {what} takes to fall to where it stays.")), 10.8);
    let s = percent(names[2], at[2], &format!("Where {what} stays while the key is held."));
    let r = time_pot(&mut b, seconds(names[3], at[3], 0.01, 10.0, &format!("How long {what} takes to end after the key.")), 10.8);
    let c = solder(&mut b, "contour", &named("Contour", boards::contour()), 1, wires! { "Gate": gate, "Trigger": pulse, "Attack": a, "Decay": d, "Sustain": s, "Release": r });
    // The diodes keep the last bit for themselves.
    let y = b.offset(c.first(), -0.16);
    let y = b.scale(y, 1.2);
    let zero = b.konst(0.0);
    let y = b.max(y, zero);
    b.output("out", y);
    finish(b)
}

fn touched(b: &mut PatchBuilder, x: Sig) -> Sig {
    let v = b.voice_velocity();
    let touch = b.knob(percent("touch", 0.4, "How much harder notes are brighter and louder."));
    let one = b.konst(1.0);
    let v = b.mix(one, v, touch);
    b.mul(x, v)
}

fn filter() -> Arc<Patch> {
    let mut b = PatchBuilder::new("filter");
    let (x, note) = (b.input("in"), b.input("note"));
    let env = b.instance1("filter contour", &envelope("filter contour", ["f attack", "f decay", "f sustain", "f release"], [0.003, 0.7, 0.2, 0.4], "the filter"), &[]);
    let env = touched(&mut b, env);
    let cut = b.knob(hz("cutoff", 420.0, 24.0, 9000.0, "Where the ladder stands before the contour opens it."));
    let o = b.log2(cut);
    let o = b.offset(o, -(639.8f32.log2()));
    let o = b.scale(o, 1.0 / 9.69);
    let cut = b.offset(o, 0.5);
    let cut = b.label(cut, "cutoff pot");
    let amount = b.knob(plain("contour", 3.0, 0.0, 8.0, "Octaves the contour throws the ladder open."));
    let amount = b.scale(amount, 0.1);
    let amount = b.label(amount, "contour pot");
    let keys = b.knob(percent("key follow", 0.5, "How far the ladder follows the keyboard: at 100 % every note is equally bright."));
    let from_c = b.offset(note, -48.0);
    let key = b.scale(from_c, 1.035 / 12.0);
    let key = b.mul(key, keys);
    let on = b.knob(sync(true));
    let cycle = b.knob(cycle(4));
    let beats = cycle_beats(&mut b, cycle);
    let locked = b.mul(on, beats);
    let locked = b.label(locked, "0 = free");
    let song = b.beat();
    let lfo = b.place("filter LFO", "lfo", Config::default(), wires! { "hz": hz("LFO rate", 2.0, 0.05, 16.0, "Speed of the LFO when sync is off."), "beats": song, "cycle": locked, "smooth": 0.003 }).first();
    let sway = b.knob(plain("LFO", 0.0, 0.0, 3.0, "Octaves the LFO moves the ladder."));
    let swung = b.mul(lfo, sway);
    let press = b.voice_pressure();
    let press = b.scale(press, 2.0);
    let v = b.sum(&[key, swung, press]);
    // More than this and the current source has nothing left to give.
    let stands = b.offset(cut, -0.5);
    let opened = b.mul(env, amount);
    let others = b.add(stands, opened);
    let others = b.scale(others, 10.0);
    let most = b.konst(5.0);
    let room = b.sub(most, others);
    let v = b.min(v, room);
    let v = b.label(v, "volts, not too many");
    let q = b.knob(plain("resonance", 2.5, 0.0, 10.0, "Sharpens the edge; near the top the ladder whistles by itself."));
    let q = b.scale(q, 0.1);
    let y = solder(&mut b, "ladder", &named("Transistor Ladder in Volts", boards::ladder()), 1, wires! { "In": x, "Contour in": env, "Volts": v, "Cutoff": cut, "Contour": amount, "Resonance": q }).first();
    b.output("out", y);
    finish(b)
}

fn loudness() -> Arc<Patch> {
    let mut b = PatchBuilder::new("loudness");
    let x = b.input("in");
    let env = b.instance1("loudness contour", &envelope("loudness contour", ["attack", "decay", "sustain", "release"], [0.002, 1.2, 0.8, 0.15], "the note"), &[]);
    let env = touched(&mut b, env);
    // A little below nothing, so that Q3 is really shut and the voice can go to sleep.
    let env = b.scale(env, 1.06);
    let env = b.offset(env, -0.06);
    let env = b.label(env, "shut in between");
    let y = solder(&mut b, "amplifier", &named("Voltage-Controlled Amplifier", boards::amplifier()), 1, wires! { "In": x, "Loudness": env }).first();
    b.output("out", y);
    finish(b)
}

pub fn old_voltage() -> Arc<Patch> {
    let mut b = device(
        "Old Voltage",
        "synth",
        "A mono synth made of electronics all the way down: oscillators, mixer, transistor ladder, contours and amplifier are circuits you can open and re-solder.",
        0.09,
    );
    b.voice_mode(VoiceMode::mono(0.03, true));
    let note = b.instance1("keyboard", &pitch(), &[]);
    let octave = b.knob(choice("range", 2, &["32′", "16′", "8′", "4′", "2′"], "The octave of both oscillators, in feet, as on an organ: 8′ is what the keyboard says."));
    let up = b.scale(octave, 12.0);
    let up = b.offset(up, -24.0);
    let base = b.add(note, up);
    let one = b.instance1("oscillator one", &oscillator(0), &[base]);
    let apart = b.knob(semitones("interval", 0.0, -24.0, 24.0, "How far the second oscillator stands from the first."));
    let fine = b.knob(cents("detune", 6.0, -50.0, 50.0, "Cents between the oscillators: a few make them beat and swell."));
    let fine = b.scale(fine, 0.01);
    let other = b.sum(&[base, apart, fine]);
    let two = b.instance1("oscillator two", &oscillator(1), &[other]);
    let hiss = b.place("noise", "noise", Config::default(), vec![]).out("white");
    let x = solder(&mut b, "mixer", &named("Mixer", boards::mixer()), 1, wires! {
        "One in": one, "Two in": two, "Noise in": hiss,
        "One": level_of(0),
        "Two": level_of(1),
        "Noise": percent("noise", 0.0, "Breath, wind, spray."),
    }).first();
    let y = b.instance1("filter", &filter(), &[x, note]);
    let y = b.instance1("loudness", &loudness(), &[y]);
    let y = b.voice_sum(y);
    let y = b.label(y, "the voice");
    let k = b.knob(db("level", 0.0, -24.0, 12.0, "Level into the mix."));
    let y = b.level("level", Stereo::both(y), k);
    b.stereo_out(y);
    b.section("oscillators", View::Circuit, &["range", "wave 1", "wave 2", "interval", "detune"], Some("oscillator one/core"));
    b.section("mixer", View::Knobs, &["level 1", "level 2", "noise", "width", "drift"], None);
    b.section("ladder", View::Circuit, &["cutoff", "resonance", "contour", "key follow"], Some("filter/ladder"));
    b.section("filter contour", View::Envelope, &["f attack", "f decay", "f sustain", "f release"], None);
    b.section("loudness", View::Envelope, &["attack", "decay", "sustain", "release"], None);
    b.section("movement", View::Scope, &["LFO", "sync", "cycle", "LFO rate", "vibrato", "vibrato rate"], Some("filter/filter LFO"));
    b.section("out", View::Knobs, &["touch", "level"], None);
    finish(b)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_synth_is_well_built() {
        let faults = innards_devices::check::structure(&super::old_voltage(), &[]);
        assert!(faults.is_empty(), "{faults:#?}");
    }
}
