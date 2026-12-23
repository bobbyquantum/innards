//! The bass of the song: a reese whose movement is a small network of its
//! own instead of one wobble.
//!
//! `current` is the thing to open. A slow, song-locked wave pushes the phase
//! of a faster one, so the wobble speeds up, hesitates and turns back like
//! water behind a stone; the bass's own loudness pushes back at the same
//! place. Its five wires go to the detuning, the filter, the mouth, the
//! notches and the drive, each a different mix of the same few waves.

use std::sync::Arc;

use innards_devices::synths::parts::{self, P, hz, pct, pick};
use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, Sig, View, VoiceMode};

pub fn undertow() -> Arc<Patch> {
    let mut b = P::new("Undertow");
    b.meta("bass", "A reese with a river inside: one slow wave bends a faster one, and the bass pushes back.", 0.0);
    b.voice_mode(VoiceMode::mono(0.045, true));

    let note = b.voice_note();
    let (heard, back) = b.feedback("what it hears");
    let now = b.instance("current", &current(), &[heard]);
    let saws = b.instance1("three saws", &saws(), &[note, now[0]]);
    let toned = b.instance1("filter", &filter(), &[saws, note, now[1]]);
    let voiced = b.instance1("mouth", &mouth(), &[toned, now[2]]);
    let level = b.instance1("follow", &follow(), &[voiced]);
    b.close(back, level);
    let env = b.instance1("amp envelope", &parts::envelope("amp envelope", "the sound", ["attack", "decay", "sustain", "release"], [0.006, 1.0, 1.0, 0.09]), &[]);
    let vel = parts::eased_velocity(&mut b);
    let half = b.konst(0.6);
    let touch = parts::touch_of(&mut b, vel, half);
    let gain = b.mul(env, touch);
    let voice = b.mul(voiced, gain);
    let voice = b.voice_sum(voice);
    let voice = b.label(voice, "body");
    let (swirl, tear) = (b.voice_sum(now[3]), b.voice_sum(now[4]));
    let torn = b.instance("grit", &grit(), &[voice, tear]);
    let wet = b.instance("notches", &notches(), &[torn[0], torn[1], swirl]);
    let wide = b.instance("banks", &banks(), &wet);
    let out = b.instance("output", &parts::output(), &wide);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section("Current", View::Scope, &["talk", "flow", "eddies", "swell", "push back"], Some("current/fast"));
    b.section("Saws", View::Scope, &["beating", "stretch"], Some("three saws/middle"));
    b.section("Filter", View::Filter, &["cutoff", "resonance", "growl"], Some("filter/ladder"));
    b.section("Mouth", View::Knobs, &["mouth", "notch"], None);
    b.section("Grit", View::Scope, &["grit", "bite"], Some("grit/dirt"));
    b.section("Amp envelope", View::Envelope, &["attack", "decay", "sustain", "release"], Some("amp envelope/shape"));
    b.section("Output", View::Knobs, &["floor", "width", "level"], None);
    b.build()
}

/// The movement network. In: how loud the bass is right now.
fn current() -> Arc<Patch> {
    let mut b = P::new("current");
    let heard = b.input("heard");
    let talk = b.knob(pct("talk", 0.35, "The one to automate: opens the filter, the mouth and the drive together."));
    let flow = b.knob(ParamSpec::choice("flow", 3, &["4 bars", "2 bars", "1 bar", "1/2", "1/4", "1/4 triplet", "1/8"]).doc("Length of one turn of the fast wave."));
    let eddies = b.knob(pct("eddies", 0.5, "How far the slow wave drags the fast one: it hurries, stops and runs backwards."));
    let swell = b.knob(pct("swell", 0.5, "How far the waves move everything."));
    let push = b.knob(pct("push back", 0.3, "The louder the bass, the further it turns its own wave."));

    let song = b.beat();
    let cycle = pick(&mut b, flow, &[16.0, 8.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5]);
    let long = b.scale(cycle, 3.0);
    // Three against one, so that the pattern takes a while to come round.
    let slow = b.kernel("slow", "lfo", Config::default(), &[("beats", song), ("cycle", long)]);
    let wander = b.konst(6.0);
    let deep = b.konst(16.0);
    let deep = b.kernel("deep", "lfo", Config::default(), &[("beats", song), ("cycle", deep), ("shape", wander)]);
    let drag = b.mul(slow.first(), eddies);
    let drag = b.scale(drag, 0.75);
    let own = b.mul(heard, push);
    // Starts closed on the beat and swings open.
    let own = b.offset(own, 0.75);
    let place = b.add(drag, own);
    let place = b.wrap(place);
    // Reading a sine at a moving place never jumps, whatever moves it.
    let turn = b.div(song, cycle);
    let turn = b.add(turn, place);
    let turn = b.wrap(turn);
    let wave = b.sin2pi(turn);
    let wave = b.label(wave, "fast");
    let quarter = b.offset(turn, 0.25);
    let quarter = b.wrap(quarter);
    let aside = b.sin2pi(quarter);
    let aside = b.label(aside, "a quarter behind");

    let up = b.scale(wave, 0.5);
    let up = b.offset(up, 0.5);
    let up = b.mul(up, swell);

    // Cents between the saws.
    let cents = b.mul(slow.first(), swell);
    let cents = b.scale(cents, 0.6);
    let cents = b.offset(cents, 1.0);
    // Octaves on top of the cutoff.
    let by_hand = b.scale(talk, 4.0);
    let by_wave = b.scale(up, 2.8);
    let by_deep = b.mul(deep.first(), swell);
    let by_deep = b.scale(by_deep, 0.5);
    let open = b.sum(&[by_hand, by_wave, by_deep]);
    // How far the lips are from "oo".
    let shut = b.scale(talk, 0.55);
    let lips = b.scale(up, 0.45);
    let lips = b.add(shut, lips);
    let swirl = b.scale(deep.first(), 0.5);
    let turned = b.scale(aside, 0.5);
    let swirl = b.add(swirl, turned);
    let swirl = b.mul(swirl, swell);
    let tear = b.mul(up, talk);
    b.output("beating", cents);
    b.output("octaves", open);
    b.output("lips", lips);
    b.output("swirl", swirl);
    b.output("tear", tear);
    b.build()
}

/// One in the middle, two that beat against it from both sides.
fn saws() -> Arc<Patch> {
    let mut b = P::new("three saws");
    let (note, moved) = (b.input("note"), b.input("beating"));
    let cents = b.knob(parts::cents("beating", 16.0, 0.0, 60.0, "How far apart the saws are: slow rolling to sour."));
    let stretch = b.knob(pct("stretch", 0.25, "Bends the waves from saw towards pulse: more hollow."));
    let shape = b.offset(stretch, 2.0);
    let apart = b.mul(cents, moved);
    let apart = b.scale(apart, 0.01);
    let to_hz = parts::to_hz();
    let calm = b.konst(0.1);
    let saw = |b: &mut P, key: &str, off: f32| {
        let off = b.scale(apart, off);
        let n = b.add(note, off);
        let f = b.instance1(&format!("{key} hz"), &to_hz, &[n]);
        b.kernel(key, "osc", Config::default(), &[("hz", f), ("shape", shape), ("drift", calm)]).first()
    };
    let (mid, low, high) = (saw(&mut b, "middle", 0.0), saw(&mut b, "below", -1.0), saw(&mut b, "above", 0.8));
    let sides = b.add(low, high);
    let sides = b.scale(sides, 0.8);
    let mid = b.scale(mid, 0.5);
    let all = b.add(mid, sides);
    let out = b.scale(all, 0.6);
    b.output("out", out);
    b.build()
}

fn filter() -> Arc<Patch> {
    let mut b = P::new("filter");
    let (x, note, moved) = (b.input("in"), b.input("note"), b.input("octaves"));
    let cutoff = b.knob(hz("cutoff", 300.0, 60.0, 8000.0, "Where the filter rests before the current moves it."));
    let res = b.knob(pct("resonance", 0.3, "Emphasis at the edge."));
    let growl = b.knob(pct("growl", 0.5, "Pushes the ladder until it snarls."));
    let key = b.offset(note, -33.0);
    let key = b.scale(key, 0.5 / 12.0);
    let octaves = b.add(moved, key);
    let ratio = b.exp2(octaves);
    let fc = b.mul(cutoff, ratio);
    let (lo, hi) = (b.konst(40.0), b.konst(12_000.0));
    let fc = b.clamp(fc, lo, hi);
    let bass = b.konst(0.5);
    let y = b.kernel("ladder", "ladder", Config::default(), &[("in", x), ("cutoff", fc), ("resonance", res), ("drive", growl), ("bass", bass)]);
    b.output("out", y.first());
    b.build()
}

/// Two resonances, like a throat and a tongue: together they walk from "oo"
/// through "oh" to a wide open "ah".
fn mouth() -> Arc<Patch> {
    let mut b = P::new("mouth");
    let (x, lips) = (b.input("in"), b.input("lips"));
    let amount = b.knob(pct("mouth", 0.55, "How much of the sound goes through the vowels."));
    let (zero, one) = (b.konst(0.0), b.konst(1.0));
    let lips = b.clamp(lips, zero, one);
    let narrow = b.konst(0.8);
    let formant = |b: &mut P, key: &str, from: f32, octaves: f32| {
        let up = b.scale(lips, octaves);
        let up = b.exp2(up);
        let hz = b.scale(up, from);
        b.kernel(key, "svf", Config::default(), &[("in", x), ("cutoff", hz), ("resonance", narrow)]).out("band")
    };
    let throat = formant(&mut b, "throat", 280.0, 1.5);
    let tongue = formant(&mut b, "tongue", 720.0, 1.4);
    let tongue = b.scale(tongue, 1.6);
    let sung = b.add(throat, tongue);
    let y = b.mix(x, sung, amount);
    b.output("out", y);
    b.build()
}

/// How loud the bass is, 0 … 1, slowly enough to steer with.
fn follow() -> Arc<Patch> {
    let mut b = P::new("follow");
    let x = b.input("in");
    let (up, down) = (b.konst(0.03), b.konst(0.2));
    let env = b.kernel("ear", "follow", Config::default(), &[("in", x), ("attack", up), ("release", down)]);
    let env = b.tanh(env.first());
    b.output("level", env);
    b.build()
}

fn grit() -> Arc<Patch> {
    let mut b = P::new("grit");
    let (x, tear) = (b.input("in"), b.input("tear"));
    let amount = b.knob(pct("grit", 0.6, "Distortion after the filter; the current adds more."));
    let kind = b.knob(ParamSpec::new("bite", 1.3, 0.0, 4.0).doc("Kind of distortion: 0 soft, 1 tube, 2 hard, 3 folded, 4 octave up."));
    let db = b.scale(amount, 26.0);
    let more = b.scale(tear, 10.0);
    let db = b.add(db, more);
    let d = b.kernel("dirt", "sat", Config::default(), &[("left", x), ("right", x), ("drive", db), ("curve", kind)]);
    b.output("left", d.out("left"));
    b.output("right", d.out("right"));
    b.build()
}

/// A phaser without a motor: the current moves it.
fn notches() -> Arc<Patch> {
    let mut b = P::new("notches");
    let (l, r, swirl) = (b.input("left"), b.input("right"), b.input("swirl"));
    let amount = b.knob(pct("notch", 0.6, "Depth of the holes that travel through the sound."));
    let mix = b.scale(amount, 0.5);
    let (still, stages, centre, back, spread) = (b.konst(0.0), b.konst(8.0), b.konst(620.0), b.konst(0.35), b.konst(0.5));
    let y = b.kernel(
        "swirl",
        "phaser",
        Config::default(),
        &[("left", l), ("right", r), ("rate", still), ("stages", stages), ("centre", centre), ("feedback", back), ("spread", spread), ("mod", swirl), ("mix", mix)],
    );
    b.output("left", y.out("left"));
    b.output("right", y.out("right"));
    b.build()
}

/// Leaves the bottom to the sub, and spreads what is above it.
fn banks() -> Arc<Patch> {
    let mut b = P::new("banks");
    let x = [b.input("left"), b.input("right")];
    let floor = b.knob(hz("floor", 78.0, 20.0, 400.0, "Everything below is left to another instrument."));
    let width = b.knob(pct("width", 0.5, "Spreads the overtones; below 220 Hz it stays in the middle."));
    let cut = |b: &mut P, key: &str, x: Sig| b.kernel(key, "eqband", parts::mode(3), &[("in", x), ("freq", floor)]).first();
    let (l, r) = (cut(&mut b, "cut left", x[0]), cut(&mut b, "cut right", x[1]));
    let mix = b.scale(width, 0.6);
    let (rate, low, voices) = (b.konst(0.27), b.konst(220.0), b.konst(4.0));
    let c = b.kernel("copies", "chorus", Config::default(), &[("left", l), ("right", r), ("rate", rate), ("voices", voices), ("low cut", low), ("mix", mix)]);
    b.output("left", c.out("left"));
    b.output("right", c.out("right"));
    b.build()
}
