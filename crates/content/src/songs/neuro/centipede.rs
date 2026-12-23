//! The bass of the song: one animal, four ways of moving.
//!
//! `legs` is the thing to open. Six notches stand in a row along the spectrum
//! and every one of them takes the same step a little later than the one
//! before, the way a centipede walks: a wave runs through the body while each
//! leg only goes up and down. `nerve` says when to step. It starts over with
//! every note, so that the same note always speaks the same syllable.
//!
//! `creature` picks what kind of animal is on duty, and is made to be automated
//! note by note: that is how the song gets its questions and answers.

use std::sync::Arc;

use innards_devices::synths::parts::{self, P, hz, pct, pick};
use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, Sig, View, VoiceMode};

/// The order of the `creature` knob.
pub const CREATURES: [&str; 4] = ["crawl", "talk", "screech", "bore"];

/// Notches, and how far apart they stand, in octaves.
const LEGS: usize = 6;
const APART: f32 = 0.85;

pub fn centipede() -> Arc<Patch> {
    let mut b = P::new("Centipede");
    b.meta("bass", "A bass with six legs: a row of notches takes the same step one after another, and four creatures walk with them.", 0.27);
    b.voice_mode(VoiceMode::mono(0.035, true));

    let note = b.voice_note();
    let instinct = b.instance("instinct", &instinct(), &[]);
    let [walk, bite, venom, open] = [0, 1, 2, 3].map(|i| instinct[i]);
    let nerve = b.instance("nerve", &nerve(), &[]);
    let (gait, flex) = (nerve[0], nerve[1]);
    let spine = b.instance1("spine", &spine(), &[note, venom, flex]);
    let hot = b.instance1("gullet", &gullet(), &[spine, note, open, flex]);
    let walked = b.instance1("legs", &legs(), &[hot, gait, walk]);
    let spoken = b.instance1("jaws", &jaws(), &[walked, gait, bite]);
    let env = b.instance1("amp envelope", &parts::envelope("amp envelope", "the sound", ["attack", "decay", "sustain", "release"], [0.002, 1.0, 1.0, 0.025]), &[]);
    let vel = parts::eased_velocity(&mut b);
    let half = b.konst(0.5);
    let touch = parts::touch_of(&mut b, vel, half);
    let gain = b.mul(env, touch);
    let voice = b.mul(spoken, gain);
    let voice = b.voice_sum(voice);
    let voice = b.label(voice, "whole animal");
    let (flex, venom) = (b.voice_sum(flex), b.voice_sum(venom));
    let shell = b.instance("shell", &shell(), &[voice, flex, venom]);
    let hide = b.instance("hide", &hide(), &shell);
    let out = b.instance("output", &parts::output(), &hide);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section("Creature", View::Knobs, &["creature", "temper"], None);
    b.section("Nerve", View::Scope, &["gait", "limp", "twitch"], Some("nerve/flex"));
    b.section("Legs", View::Scope, &["stride", "ripple", "stance", "grip"], Some("legs/leg 1"));
    b.section("Jaws", View::Knobs, &["jaws", "throat"], None);
    b.section("Spine", View::Scope, &["apart", "venom", "ratio"], Some("spine/vertebrae"));
    b.section("Gullet", View::Filter, &["cutoff", "resonance", "bile"], Some("gullet/ladder"));
    b.section("Shell", View::Knobs, &["shell", "ring"], None);
    b.section("Hide", View::Scope, &["rust", "scrape", "crush it", "floor", "width"], Some("hide/scrape"));
    b.section("Amp envelope", View::Envelope, &["attack", "decay", "sustain", "release"], Some("amp envelope/shape"));
    b.section("Output", View::Knobs, &["level"], None);
    b.build()
}

/// One knob that turns four others: which animal is on duty.
fn instinct() -> Arc<Patch> {
    let mut b = P::new("instinct");
    let creature = b.knob(ParamSpec::choice("creature", 0, &CREATURES).doc("Who is on duty: crawl walks on all legs, talk opens its jaws, screech is mostly poison, bore keeps its head down and drills."));
    let temper = b.knob(pct("temper", 0.5, "How much further everything opens."));
    let easy = b.konst(0.004);
    //                      crawl talk screech bore
    let table = [
        ("walk", [1.0, 0.55, 0.7, 0.2]),
        ("bite", [0.15, 1.0, 0.45, 0.0]),
        ("venom", [0.1, 0.3, 1.0, 0.45]),
        ("open", [2.0, 2.5, 4.4, 1.5]),
    ];
    for (name, values) in table {
        let v = pick(&mut b, creature, &values);
        // One animal gives way to the next without a click.
        let v = b.kernel(&format!("{name} eased"), "slew", Config::default(), &[("in", v), ("up", easy), ("down", easy)]).first();
        let v = if name == "open" {
            let more = b.scale(temper, 2.0);
            b.add(v, more)
        } else {
            v
        };
        b.output(name, v);
    }
    b.build()
}

/// When to step. `gait` runs from 0 to 1 and starts over with every note;
/// `flex` is the pull of the muscles: a sine of it, with a twitch in it.
fn nerve() -> Arc<Patch> {
    let mut b = P::new("nerve");
    let gait = b.knob(ParamSpec::choice("gait", 3, &["1 bar", "1/2", "1/4 dotted", "1/4", "1/8 dotted", "1/8", "1/8 triplet", "1/16"]).doc("Length of one step."));
    let limp = b.knob(pct("limp", 0.35, "Hurries through the first half of a step and drags the second."));
    let twitch = b.knob(pct("twitch", 0.25, "A new random jerk every sixteenth, the same every time the song plays."));

    let beats = pick(&mut b, gait, &[4.0, 2.0, 1.5, 1.0, 0.75, 0.5, 1.0 / 3.0, 0.25]);
    let (tempo, sr) = (b.tempo(), b.sample_rate());
    let per_second = b.scale(tempo, 1.0 / 60.0);
    let step = b.div(per_second, sr);
    let step = b.div(step, beats);
    let trig = b.voice_trigger();
    let (last, back) = b.feedback("where it stood");
    let next = b.add(last, step);
    let next = b.wrap(next);
    let (half, zero) = (b.konst(0.5), b.konst(0.0));
    let struck = b.gt(trig, half);
    let next = b.select(struck, zero, next);
    b.close(back, next);
    // Bending the phase with its own sine: fast, then slow.
    let own = b.sin2pi(next);
    let bend = b.mul(own, limp);
    let bend = b.scale(bend, 0.14);
    let walked = b.add(next, bend);
    let walked = b.label(walked, "gait, limping");

    let song = b.beat();
    let (cycle, dice, soft) = (b.konst(0.25), b.konst(5.0), b.konst(0.006));
    let jerk = b.kernel("twitches", "lfo", Config::default(), &[("beats", song), ("cycle", cycle), ("shape", dice), ("smooth", soft)]).first();
    let jerk = b.mul(jerk, twitch);
    // Starts at rest, opens in the middle of the step.
    let turned = b.offset(walked, 0.75);
    let turned = b.wrap(turned);
    let flex = b.sin2pi(turned);
    let flex = b.add(flex, jerk);
    let flex = b.label(flex, "flex");
    let nudged = b.scale(jerk, 0.12);
    let walked = b.add(walked, nudged);
    b.output("gait", walked);
    b.output("flex", flex);
    b.build()
}

/// Two saws and an octave, and a sine that shakes their phase: the poison.
fn spine() -> Arc<Patch> {
    let mut b = P::new("spine");
    let (note, dose, flex) = (b.input("note"), b.input("venom"), b.input("flex"));
    let cents = b.knob(parts::cents("apart", 14.0, 0.0, 60.0, "How far apart the two saws are."));
    let venom = b.knob(pct("venom", 0.5, "Phase modulation: a growl, then a scream."));
    let ratio = b.knob(ParamSpec::choice("ratio", 2, &["half", "same", "1.5", "2", "3", "5.03"]).doc("Pitch of the poison against the note."));
    let to_hz = parts::to_hz();
    let at = b.instance1("hz", &to_hz, &[note]);
    let ratio = pick(&mut b, ratio, &[0.5, 1.0, 1.5, 2.0, 3.0, 5.03]);
    let shake = b.mul(at, ratio);
    let own = b.konst(0.15);
    let sting = b.kernel("sting", "op", Config::default(), &[("hz", shake), ("feedback", own)]).first();
    // The muscles squeeze the gland.
    let squeeze = b.scale(flex, 0.35);
    let squeeze = b.offset(squeeze, 0.65);
    let amount = b.mul(dose, venom);
    let amount = b.mul(amount, squeeze);
    let pm = b.mul(sting, amount);
    let calm = b.konst(0.05);
    let off = b.scale(cents, 0.005);
    let saw = |b: &mut P, key: &str, side: f32, pm: Sig, shape: f32| {
        let d = b.scale(off, side);
        let n = b.add(note, d);
        let f = b.instance1(&format!("{key} hz"), &to_hz, &[n]);
        let shape = b.konst(shape);
        b.kernel(key, "osc", Config::default(), &[("hz", f), ("shape", shape), ("drift", calm), ("pm", pm)]).first()
    };
    let one = saw(&mut b, "left saw", -1.0, pm, 2.0);
    let pm_two = b.scale(pm, -0.8);
    let two = saw(&mut b, "right saw", 1.0, pm_two, 2.4);
    let all = b.add(one, two);
    let all = b.scale(all, 0.5);
    let all = b.label(all, "vertebrae");
    b.output("out", all);
    b.build()
}

/// The first filter and the first distortion.
fn gullet() -> Arc<Patch> {
    let mut b = P::new("gullet");
    let (x, note, open, flex) = (b.input("in"), b.input("note"), b.input("open"), b.input("flex"));
    let cutoff = b.knob(hz("cutoff", 340.0, 60.0, 8000.0, "Where the filter rests before the animal wakes up."));
    let res = b.knob(pct("resonance", 0.3, "Emphasis at the edge."));
    let bile = b.knob(pct("bile", 0.55, "Distortion right behind the filter: the legs need something to walk on."));
    let key = b.offset(note, -30.0);
    let key = b.scale(key, 0.5 / 12.0);
    let pull = b.scale(flex, 0.8);
    let octaves = b.sum(&[open, key, pull]);
    let ratio = b.exp2(octaves);
    let fc = b.mul(cutoff, ratio);
    let (lo, hi) = (b.konst(50.0), b.konst(14_000.0));
    let fc = b.clamp(fc, lo, hi);
    let y = b.kernel("ladder", "ladder", Config::default(), &[("in", x), ("cutoff", fc), ("resonance", res), ("drive", bile)]).first();
    let db = b.scale(bile, 28.0);
    let kind = b.konst(1.6);
    let d = b.kernel("burn", "sat", Config::default(), &[("left", y), ("right", y), ("drive", db), ("curve", kind)]);
    b.output("out", d.out("left"));
    b.build()
}

/// Six notches in a row. Each does what the one before it did, a moment ago.
fn legs() -> Arc<Patch> {
    let mut b = P::new("legs");
    let (x, gait, walk) = (b.input("in"), b.input("gait"), b.input("walk"));
    let stride = b.knob(pct("stride", 0.6, "How far a leg swings."));
    let ripple = b.knob(ParamSpec::new("ripple", 0.17, -0.5, 0.5).doc("How much later each leg steps than the one before: at 0 they all jump together, below 0 the animal walks backwards."));
    let stance = b.knob(hz("stance", 210.0, 80.0, 1200.0, "Where the first leg stands; the others follow upwards."));
    let grip = b.knob(pct("grip", 0.45, "Narrow notches or wide ones."));
    let swing = b.mul(stride, walk);
    let swing = b.scale(swing, 1.5);
    let q = b.scale(grip, 0.55);
    let easy = b.konst(0.003);
    let mut y = x;
    for i in 0..LEGS {
        let late = b.scale(ripple, -(i as f32));
        let at = b.add(gait, late);
        // `wrap` keeps the phase in one turn, whichever way the animal walks.
        let at = b.wrap(at);
        let up = b.sin2pi(at);
        let up = b.label(up, &format!("leg {}", i + 1));
        let up = b.mul(up, swing);
        let up = b.kernel(&format!("tendon {}", i + 1), "slew", Config::default(), &[("in", up), ("up", easy), ("down", easy)]).first();
        let up = b.offset(up, i as f32 * APART);
        let ratio = b.exp2(up);
        let foot = b.mul(stance, ratio);
        let (lo, hi) = (b.konst(40.0), b.konst(15_000.0));
        let foot = b.clamp(foot, lo, hi);
        y = b.kernel(&format!("notch {}", i + 1), "svf", Config::default(), &[("in", y), ("cutoff", foot), ("resonance", q)]).out("notch");
    }
    // An animal that keeps still leaves its legs where they are.
    let more = b.scale(walk, 0.45);
    let more = b.offset(more, 0.5);
    let y = b.mix(x, y, more);
    b.output("out", y);
    b.build()
}

/// A mouth that chews in step.
fn jaws() -> Arc<Patch> {
    let mut b = P::new("jaws");
    let (x, gait, bite) = (b.input("in"), b.input("gait"), b.input("bite"));
    let jaws = b.knob(pct("jaws", 0.75, "How much of the sound goes through the mouth."));
    let throat = b.knob(ParamSpec::new("throat", 1.25, 0.6, 2.0).doc("Size of the head: a rat, a dog, a cow."));
    // From "oh" through "ah" to "ee" and back.
    let at = b.offset(gait, 0.75);
    let at = b.wrap(at);
    let chew = b.sin2pi(at);
    let vowel = b.scale(chew, -1.45);
    let vowel = b.offset(vowel, 1.55);
    let easy = b.konst(0.006);
    let vowel = b.kernel("tongue", "slew", Config::default(), &[("in", vowel), ("up", easy), ("down", easy)]).first();
    let focus = b.konst(0.55);
    let sung = b.kernel("mouth", "formant", Config::default(), &[("in", x), ("vowel", vowel), ("size", throat), ("focus", focus)]).first();
    let sung = b.scale(sung, 1.8);
    let amount = b.mul(jaws, bite);
    let y = b.mix(x, sung, amount);
    b.output("out", y);
    b.build()
}

/// A short comb around everything: chitin.
fn shell() -> Arc<Patch> {
    let mut b = P::new("shell");
    let (x, flex, venom) = (b.input("in"), b.input("flex"), b.input("venom"));
    let shell = b.knob(pct("shell", 0.35, "A hollow body around the animal; louder when it is poisonous."));
    let ring = b.knob(hz("ring", 230.0, 60.0, 2000.0, "Size of the hollow: big and dull, or small and glassy."));
    let sway = b.scale(flex, 0.5);
    let aside = b.scale(flex, -0.4);
    let back = b.konst(0.62);
    let damp = b.konst(0.25);
    let wall = |b: &mut P, key: &str, sway: Sig| {
        let r = b.exp2(sway);
        let f = b.mul(ring, r);
        b.kernel(key, "comb", Config::default(), &[("in", x), ("freq", f), ("feedback", back), ("damp", damp)]).first()
    };
    let (l, r) = (wall(&mut b, "left wall", sway), wall(&mut b, "right wall", aside));
    let amount = b.scale(venom, 0.6);
    let amount = b.offset(amount, 0.4);
    let amount = b.mul(amount, shell);
    let (l, r) = (b.mix(x, l, amount), b.mix(x, r, amount));
    b.output("left", l);
    b.output("right", r);
    b.build()
}

/// The last distortion, three bands pressed flat, and nothing at the bottom,
/// where another instrument lives.
fn hide() -> Arc<Patch> {
    let mut b = P::new("hide");
    let (l, r) = (b.input("left"), b.input("right"));
    let rust = b.knob(pct("rust", 0.6, "Treble that is added before the distortion: it comes out as teeth."));
    let scrape = b.knob(pct("scrape", 0.5, "Distortion on the way out."));
    let crush = b.knob(pct("crush it", 0.6, "Presses bass, middle and treble flat, each for itself."));
    let floor = b.knob(hz("floor", 120.0, 20.0, 400.0, "Everything below is left to another instrument."));
    let width = b.knob(pct("width", 0.6, "Stereo above 250 Hz; below it stays in the middle."));
    // The treble goes in louder than the bass, so that the tear is up where
    // the legs are and not down where the note is.
    let lift = b.scale(rust, 20.0);
    let hinge = b.konst(750.0);
    let bright = |b: &mut P, key: &str, x: Sig| b.kernel(key, "eqband", parts::mode(2), &[("in", x), ("freq", hinge), ("gain", lift)]).first();
    let (l, r) = (bright(&mut b, "rust left", l), bright(&mut b, "rust right", r));
    let db = b.scale(scrape, 24.0);
    let kind = b.konst(1.9);
    let d = b.kernel("scrape", "sat", Config::default(), &[("left", l), ("right", r), ("drive", db), ("curve", kind)]);
    let (low, high) = (b.konst(220.0), b.konst(2600.0));
    let m = b.kernel("press", "multiband", Config::default(), &[("left", d.out("left")), ("right", d.out("right")), ("depth", crush), ("low split", low), ("high split", high)]);
    let (l, r) = (m.out("left"), m.out("right"));
    let mid = b.add(l, r);
    let mid = b.scale(mid, 0.5);
    let side = b.sub(l, r);
    let side = b.mul(side, width);
    let cut = |b: &mut P, key: &str, x: Sig, f: Sig| b.kernel(key, "eqband", parts::mode(3), &[("in", x), ("freq", f)]).first();
    let mid = cut(&mut b, "cut middle", mid, floor);
    let wide = b.konst(250.0);
    let side = cut(&mut b, "cut sides", side, wide);
    let (l, r) = (b.add(mid, side), b.sub(mid, side));
    b.output("left", l);
    b.output("right", r);
    b.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faceplate_and_wiring_fit() {
        let p = centipede();
        let knobs = innards_song::Device::new(1, p.clone()).param_specs();
        for k in p.meta.sections.iter().flat_map(|s| &s.params) {
            assert!(knobs.iter().any(|s| s.name == *k), "no knob `{k}`");
        }
        for k in &knobs {
            assert!(p.meta.sections.iter().flat_map(|s| &s.params).any(|n| k.name == *n), "`{}` is on no panel", k.name);
        }
    }
}
