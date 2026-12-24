//! What sleeps under the stairs: a bass with two lungs.
//!
//! `breathing` is the whole trick. One slow wave runs in time with the song
//! and starts over with every note; everything else hangs on it. The lungs
//! open and close with it, the vocal cords rattle more when there is more
//! air, the jaw drops, and in the quiet half of every breath one hears the
//! air go back in. The wobble of the song is nothing but this breath, and the
//! knob `breath` says how fast it goes: a whole bar, or a sixteenth.

use std::sync::Arc;

use innards_devices::synths::parts::{self, P, hz, pct, pick};
use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, Sig, View, VoiceMode};

/// The places on the knob `breath`, and how many beats each one lasts.
pub const PACES: [&str; 8] = ["1 bar", "1/2", "1/4", "1/4 triplet", "1/8", "1/8 triplet", "1/16", "held"];
const BEATS: [f32; 8] = [4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 1.0 / 3.0, 0.25, 4.0];

pub fn patch() -> Arc<Patch> {
    let mut b = P::new("Sleeper");
    b.meta("bass", "A wobble bass that breathes: two lungs, a set of cords and a jaw, all hanging on one slow wave. Turn “breath” while it holds a note.", 0.78);
    b.voice_mode(VoiceMode::mono(0.05, true));

    let note = b.voice_note();
    let breathing = b.instance("breathing", &breathing(), &[]);
    let (air, other) = (breathing[0], breathing[1]);
    let cords = b.instance1("cords", &cords(), &[note, air]);
    let lungs = b.instance("lungs", &lungs(), &[cords, note, air, other]);
    let env = b.instance1("amp envelope", &parts::envelope("amp envelope", "the sound", ["attack", "decay", "sustain", "release"], [0.003, 1.0, 1.0, 0.03]), &[]);
    let vel = parts::eased_velocity(&mut b);
    let half = b.konst(0.5);
    let touch = parts::touch_of(&mut b, vel, half);
    let gain = b.mul(env, touch);
    let (l, r) = (b.mul(lungs[0], gain), b.mul(lungs[1], gain));
    let (l, r) = (b.voice_sum(l), b.voice_sum(r));
    let air = b.voice_sum(air);
    let jaw = b.instance("jaw", &jaw(), &[l, r, air]);
    let teeth = b.instance("teeth", &teeth(), &[jaw[0], jaw[1], air]);
    let out = b.instance("output", &parts::output(), &teeth);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section("Breathing", View::Scope, &["breath", "gasp", "hold"], Some("breathing/air"));
    b.section("Cords", View::Scope, &["apart", "rasp", "ratio", "snore"], Some("cords/cords"));
    b.section("Lungs", View::Filter, &["cutoff", "depth", "resonance", "turns", "wheeze"], Some("lungs/left lung"));
    b.section("Jaw", View::Knobs, &["mouth", "vowel", "yawn", "head"], None);
    b.section("Teeth", View::Scope, &["bite", "grind", "press", "gap", "floor", "width"], Some("teeth/grind"));
    b.section("Amp envelope", View::Envelope, &["attack", "decay", "sustain", "release"], Some("amp envelope/shape"));
    b.section("Output", View::Knobs, &["level"], None);
    b.build()
}

/// One breath after the other. `air` is how much of it is in the lungs, from
/// 0 to 1; `other` is the same half a breath later.
fn breathing() -> Arc<Patch> {
    let mut b = P::new("breathing");
    let breath = b.knob(ParamSpec::choice("breath", 4, &PACES).doc("How long one breath takes. Made to be changed on every note."));
    let gasp = b.knob(ParamSpec::new("gasp", 0.35, -1.0, 1.0).doc("Right: in with a gasp and slowly out. Left: a long pull and a cough."));
    let hold = b.knob(pct("hold", 0.25, "Holds the breath at both ends, until it is only open and shut."));

    let beats = pick(&mut b, breath, &BEATS);
    let (tempo, sr) = (b.tempo(), b.sample_rate());
    let per_second = b.scale(tempo, 1.0 / 60.0);
    let step = b.div(per_second, sr);
    let step = b.div(step, beats);
    let trig = b.voice_trigger();
    let (last, back) = b.feedback("how far along");
    let next = b.add(last, step);
    let next = b.wrap(next);
    let (half, zero) = (b.konst(0.5), b.konst(0.0));
    let struck = b.gt(trig, half);
    // Every note begins with a breath that is already on its way.
    let begin = b.konst(0.12);
    let next = b.select(struck, begin, next);
    b.close(back, next);

    let own = b.sin2pi(next);
    let bend = b.mul(own, gasp);
    let bend = b.scale(bend, 0.13);
    let at = b.add(next, bend);
    // "Held" doesn't move at all.
    let held = b.konst(6.5);
    let held = b.gt(breath, held);
    let easy = b.konst(0.004);
    let full = b.konst(0.8);
    let one = b.konst(1.0);
    let curve = |b: &mut P, key: &str, late: f32| {
        let turned = b.offset(at, 0.75 + late);
        let turned = b.wrap(turned);
        let y = b.sin2pi(turned);
        // Squeezed against both ends.
        let more = b.scale(hold, 7.0);
        let more = b.offset(more, 1.0);
        let y = b.mul(y, more);
        let low = b.konst(-1.0);
        let y = b.clamp(y, low, one);
        let y = b.scale(y, 0.5);
        let y = b.offset(y, 0.5);
        let y = b.select(held, full, y);
        let y = b.max(y, zero);
        b.kernel(key, "slew", Config::default(), &[("in", y), ("up", easy), ("down", easy)]).first()
    };
    let air = curve(&mut b, "muscle", 0.0);
    let air = b.label(air, "air");
    let other = curve(&mut b, "other muscle", 0.5);
    b.output("air", air);
    b.output("other", other);
    b.build()
}

/// Two saws and a square an octave down. A fourth tone shakes their phase:
/// that is the growl, and it grows with the breath.
fn cords() -> Arc<Patch> {
    let mut b = P::new("cords");
    let (note, air) = (b.input("note"), b.input("air"));
    let cents = b.knob(parts::cents("apart", 11.0, 0.0, 60.0, "How far apart the cords are tuned."));
    let rasp = b.knob(pct("rasp", 0.3, "Phase modulation: a growl, then a roar, then metal."));
    let ratio = b.knob(ParamSpec::choice("ratio", 1, &["half", "same", "2", "3", "4", "7.02"]).doc("Pitch of the growl against the note."));
    let snore = b.knob(pct("snore", 0.45, "The square an octave down that everything rattles on."));
    let to_hz = parts::to_hz();
    let at = b.instance1("hz", &to_hz, &[note]);
    let ratio = pick(&mut b, ratio, &[0.5, 1.0, 2.0, 3.0, 4.0, 7.02]);
    let shake = b.mul(at, ratio);
    let own = b.konst(0.2);
    let growl = b.kernel("growl", "op", Config::default(), &[("hz", shake), ("feedback", own)]).first();
    let squeeze = b.scale(air, 0.85);
    let squeeze = b.offset(squeeze, 0.15);
    let amount = b.mul(rasp, squeeze);
    let amount = b.scale(amount, 1.3);
    let pm = b.mul(growl, amount);
    let calm = b.konst(0.06);
    let off = b.scale(cents, 0.005);
    let cord = |b: &mut P, key: &str, detune: Option<f32>, octave: f32, pm: Sig, shape: f32| {
        let n = match detune {
            Some(side) => {
                let d = b.scale(off, side);
                b.add(note, d)
            }
            None => b.offset(note, octave),
        };
        let f = b.instance1(&format!("{key} hz"), &to_hz, &[n]);
        let shape = b.konst(shape);
        b.kernel(key, "osc", Config::default(), &[("hz", f), ("shape", shape), ("drift", calm), ("pm", pm)]).first()
    };
    let left = cord(&mut b, "left cord", Some(-1.0), 0.0, pm, 2.0);
    let turned = b.scale(pm, -0.7);
    let right = cord(&mut b, "right cord", Some(1.0), 0.0, turned, 2.2);
    let below = cord(&mut b, "false cord", None, -12.0, pm, 3.0);
    let below = b.mul(below, snore);
    let all = b.sum(&[left, right, below]);
    let all = b.scale(all, 0.42);
    let all = b.label(all, "cords");
    b.output("out", all);
    b.build()
}

/// One lung for each ear. They breathe together, or in turns.
fn lungs() -> Arc<Patch> {
    let mut b = P::new("lungs");
    let (x, note, air, other) = (b.input("in"), b.input("note"), b.input("air"), b.input("other"));
    let cutoff = b.knob(hz("cutoff", 120.0, 40.0, 2000.0, "How much sound escapes when the lungs are empty."));
    let depth = b.knob(ParamSpec::new("depth", 5.0, 0.0, 7.0).doc("How many octaves a full breath opens them."));
    let res = b.knob(pct("resonance", 0.32, "A whistle at the edge of the breath."));
    let turns = b.knob(pct("turns", 0.15, "At 0 both lungs breathe together, further up they take turns."));
    let wheeze = b.knob(pct("wheeze", 0.15, "The air itself, heard on its way back in."));
    let white = b.kernel("wind", "noise", Config::default(), &[]).first();
    let one = b.konst(1.0);
    let back = b.sub(one, air);
    let wind = b.mul(white, back);
    let wind = b.mul(wind, wheeze);
    let wind = b.scale(wind, 0.35);
    let (at, q) = (b.konst(1100.0), b.konst(0.35));
    let wind = b.kernel("windpipe", "svf", Config::default(), &[("in", wind), ("cutoff", at), ("resonance", q)]).out("band");
    let key = b.offset(note, -30.0);
    let key = b.scale(key, 0.6 / 12.0);
    let drive = b.konst(0.55);
    let lung = |b: &mut P, name: &str, air: Sig| {
        let open = b.mul(air, depth);
        let octaves = b.add(open, key);
        let ratio = b.exp2(octaves);
        let fc = b.mul(cutoff, ratio);
        let (lo, hi) = (b.konst(40.0), b.konst(13_000.0));
        let fc = b.clamp(fc, lo, hi);
        let y = b.kernel(name, "ladder", Config::default(), &[("in", x), ("cutoff", fc), ("resonance", res), ("drive", drive)]).first();
        b.add(y, wind)
    };
    let second = b.mix(air, other, turns);
    let l = lung(&mut b, "left lung", air);
    let r = lung(&mut b, "right lung", second);
    b.output("left", l);
    b.output("right", r);
    b.build()
}

/// The mouth opens with the breath and says something while it does.
fn jaw() -> Arc<Patch> {
    let mut b = P::new("jaw");
    let (l, r, air) = (b.input("left"), b.input("right"), b.input("air"));
    let mouth = b.knob(pct("mouth", 0.35, "How much of the sound goes through the mouth."));
    let vowel = b.knob(ParamSpec::new("vowel", 3.6, 0.0, 4.0).doc("What it says with empty lungs: 0 a, 1 e, 2 i, 3 o, 4 u."));
    let yawn = b.knob(ParamSpec::new("yawn", -2.6, -4.0, 4.0).doc("How far the vowel moves with a full breath."));
    let head = b.knob(ParamSpec::new("head", 1.35, 0.6, 2.0).doc("Size of whatever it is."));
    let moved = b.mul(air, yawn);
    let at = b.add(vowel, moved);
    let (lo, hi) = (b.konst(0.0), b.konst(4.0));
    let at = b.clamp(at, lo, hi);
    let focus = b.konst(0.6);
    let side = |b: &mut P, key: &str, x: Sig| {
        let y = b.kernel(key, "formant", Config::default(), &[("in", x), ("vowel", at), ("size", head), ("focus", focus)]).first();
        let y = b.scale(y, 2.0);
        b.mix(x, y, mouth)
    };
    let (l, r) = (side(&mut b, "left cheek", l), side(&mut b, "right cheek", r));
    b.output("left", l);
    b.output("right", r);
    b.build()
}

/// Everything that makes it ugly, and a floor that belongs to the sub.
fn teeth() -> Arc<Patch> {
    let mut b = P::new("teeth");
    let (l, r, air) = (b.input("left"), b.input("right"), b.input("air"));
    let bite = b.knob(pct("bite", 0.7, "Treble that is added before the distortion."));
    let grind = b.knob(pct("grind", 0.45, "Distortion on the way out, folding over when it gets too much."));
    let press = b.knob(pct("press", 0.4, "Presses bass, middle and treble flat, each for itself."));
    let gap = b.knob(pct("gap", 0.8, "How quiet it gets between two breaths. Distortion and pressing iron the wobble flat; this puts it back."));
    let floor = b.knob(hz("floor", 95.0, 20.0, 400.0, "Everything below is left to the sub."));
    let width = b.knob(pct("width", 0.7, "Stereo above 250 Hz; below it stays in the middle."));
    let lift = b.scale(bite, 18.0);
    let hinge = b.konst(900.0);
    let bright = |b: &mut P, key: &str, x: Sig| b.kernel(key, "eqband", parts::mode(2), &[("in", x), ("freq", hinge), ("gain", lift)]).first();
    let (l, r) = (bright(&mut b, "bite left", l), bright(&mut b, "bite right", r));
    let db = b.scale(grind, 26.0);
    let kind = b.konst(2.4);
    let d = b.kernel("grind", "sat", Config::default(), &[("left", l), ("right", r), ("drive", db), ("curve", kind)]);
    let (low, high) = (b.konst(200.0), b.konst(2400.0));
    let m = b.kernel("press", "multiband", Config::default(), &[("left", d.out("left")), ("right", d.out("right")), ("depth", press), ("low split", low), ("high split", high)]);
    let one = b.konst(1.0);
    let empty = b.sub(one, air);
    let empty = b.mul(empty, empty);
    let less = b.mul(empty, gap);
    let open = b.sub(one, less);
    let (l, r) = (b.mul(m.out("left"), open), b.mul(m.out("right"), open));
    let mid = b.add(l, r);
    let mid = b.scale(mid, 0.5);
    let side = b.sub(l, r);
    let side = b.mul(side, width);
    let side = b.scale(side, 0.5);
    let cut = |b: &mut P, key: &str, x: Sig, f: Sig| b.kernel(key, "eqband", parts::mode(3), &[("in", x), ("freq", f)]).first();
    let mid = cut(&mut b, "floor middle", mid, floor);
    let wide = b.konst(250.0);
    let side = cut(&mut b, "floor sides", side, wide);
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
        let p = patch();
        let knobs = innards_song::Device::new(1, p.clone()).param_specs();
        let shown: Vec<&String> = p.meta.sections.iter().flat_map(|s| &s.params).collect();
        for k in &shown {
            assert!(knobs.iter().any(|s| s.name == **k), "no knob `{k}`");
        }
        for k in &knobs {
            assert!(shown.iter().any(|n| k.name == **n), "`{}` is on no panel", k.name);
        }
        assert_eq!(PACES.len(), BEATS.len());
    }
}
