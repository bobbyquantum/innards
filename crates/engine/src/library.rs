//! Stock devices — every one built from primitives, nothing native.
//!
//! This is the dogfooding rule: if the stock synth can't be made out of the
//! same parts a user has, the parts aren't good enough.

use std::f32::consts::{LOG2_E, TAU};
use std::sync::Arc;

use crate::builder::PatchBuilder;
use crate::graph::Patch;

/// Shared macro definitions (one `Arc` each, instanced many times).
pub struct Library {
    pub mtof: Arc<Patch>,
    pub phasor: Arc<Patch>,
    pub sine: Arc<Patch>,
    pub time_to_coef: Arc<Patch>,
    pub adsr: Arc<Patch>,
    pub onepole_lp: Arc<Patch>,
}

impl Default for Library {
    fn default() -> Self {
        Self::new()
    }
}

impl Library {
    pub fn new() -> Self {
        let mtof = mtof();
        let phasor = phasor();
        let sine = sine(&phasor);
        let time_to_coef = time_to_coef();
        let adsr = adsr(&time_to_coef);
        let onepole_lp = onepole_lp();
        Self {
            mtof,
            phasor,
            sine,
            time_to_coef,
            adsr,
            onepole_lp,
        }
    }
}

/// note → Hz:  440 · 2^((note − 69) / 12)
fn mtof() -> Arc<Patch> {
    let mut b = PatchBuilder::new("mtof");
    let note = b.input("note");
    let k69 = b.konst(69.0);
    let rel = b.sub(note, k69);
    let k12 = b.konst(1.0 / 12.0);
    let oct = b.mul(rel, k12);
    let ratio = b.exp2(oct);
    let k440 = b.konst(440.0);
    let hz = b.mul(ratio, k440);
    b.output("hz", hz);
    b.build()
}

/// Hz → phase in [0, 1). The accumulator is a z⁻¹ feedback loop.
fn phasor() -> Arc<Patch> {
    let mut b = PatchBuilder::new("phasor");
    let hz = b.input("hz");
    let sr = b.sample_rate();
    let inc = b.div(hz, sr);
    let (prev, fb) = b.feedback("phase");
    let sum = b.add(prev, inc);
    let next = b.wrap(sum);
    b.close(fb, next);
    b.output("phase", next);
    b.build()
}

/// Sine oscillator with phase-modulation input (in cycles).
fn sine(phasor: &Arc<Patch>) -> Arc<Patch> {
    let mut b = PatchBuilder::new("sine");
    let hz = b.input("hz");
    let pm = b.input("pm");
    let ph = b.instance1("phasor", phasor, &[hz]);
    let x = b.add(ph, pm);
    let y = b.sin2pi(x);
    b.output("out", y);
    b.build()
}

/// Time constant (seconds) → one-pole coefficient:  1 − e^(−1 / (t·sr))
fn time_to_coef() -> Arc<Patch> {
    let mut b = PatchBuilder::new("time→coef");
    let t = b.input("seconds");
    let floor = b.konst(1e-4);
    let t = b.max(t, floor);
    let sr = b.sample_rate();
    let samples = b.mul(t, sr);
    let neg_log2e = b.konst(-LOG2_E);
    let x = b.div(neg_log2e, samples);
    let e = b.exp2(x);
    let one = b.konst(1.0);
    let c = b.sub(one, e);
    b.output("coef", c);
    b.build()
}

/// Exponential ADSR, from two feedback loops: the level itself and an
/// "attacking" latch that is set on trigger and cleared at the peak.
fn adsr(t2c: &Arc<Patch>) -> Arc<Patch> {
    let mut b = PatchBuilder::new("adsr");
    let gate = b.input("gate");
    let trig = b.input("trig");
    let attack = b.input("attack");
    let decay = b.input("decay");
    let sustain = b.input("sustain");
    let release = b.input("release");

    let ca = b.instance1("attack_coef", t2c, &[attack]);
    let cd = b.instance1("decay_coef", t2c, &[decay]);
    let cr = b.instance1("release_coef", t2c, &[release]);

    let (prev, fb_env) = b.feedback("level");
    let (was_attacking, fb_att) = b.feedback("attacking");

    // attacking = trig ? 1 : gate ? (prev ≥ peak ? 0 : was) : 0
    let one = b.konst(1.0);
    let zero = b.konst(0.0);
    let peak = b.konst(0.999);
    let reached = b.gt(prev, peak);
    let keep = b.select(reached, zero, was_attacking);
    let held = b.select(gate, keep, zero);
    let attacking = b.select(trig, one, held);

    // Aim past 1 while attacking so the exponential actually gets there.
    let overshoot = b.konst(1.3);
    let sustain_target = b.mul(gate, sustain);
    let target = b.select(attacking, overshoot, sustain_target);
    let dr = b.select(gate, cd, cr);
    let coef = b.select(attacking, ca, dr);

    let diff = b.sub(target, prev);
    let step = b.mul(diff, coef);
    let raw = b.add(prev, step);
    let level = b.min(raw, one);

    b.close(fb_env, level);
    b.close(fb_att, attacking);
    b.output("env", level);
    b.build()
}

/// One-pole low-pass:  y += (x − y) · (1 − e^(−2π·fc/sr))
fn onepole_lp() -> Arc<Patch> {
    let mut b = PatchBuilder::new("onepole_lp");
    let x = b.input("in");
    let fc = b.input("cutoff");
    let sr = b.sample_rate();
    let norm = b.div(fc, sr);
    let k = b.konst(-TAU * LOG2_E);
    let e_arg = b.mul(norm, k);
    let e = b.exp2(e_arg);
    let one = b.konst(1.0);
    let coef = b.sub(one, e);
    let (prev, fb) = b.feedback("y");
    let diff = b.sub(x, prev);
    let step = b.mul(diff, coef);
    let y = b.add(prev, step);
    b.close(fb, y);
    b.output("out", y);
    b.build()
}

/// Two-operator FM voice. With `self_feedback`, the modulator also
/// phase-modulates itself (the classic DX "feedback" operator).
pub fn fm_voice(lib: &Library, self_feedback: bool) -> Arc<Patch> {
    let mut b = PatchBuilder::new(if self_feedback {
        "fm_voice (feedback)"
    } else {
        "fm_voice"
    });
    let note = b.input("note");
    let gate = b.input("gate");
    let trig = b.input("trig");
    let vel = b.input("velocity");
    let ratio = b.input("ratio");
    let index = b.input("index");
    let vibrato = b.input("vibrato");
    let fb_amount = b.input("feedback");

    let n = b.add(note, vibrato);
    let hz = b.instance1("pitch", &lib.mtof, &[n]);
    let mod_hz = b.mul(hz, ratio);

    let env = |b: &mut PatchBuilder, key: &str, a: f32, d: f32, s: f32, r: f32| {
        let (a, d, s, r) = (b.konst(a), b.konst(d), b.konst(s), b.konst(r));
        b.instance1(key, &lib.adsr, &[gate, trig, a, d, s, r])
    };
    let mod_env = env(&mut b, "mod_env", 0.002, 0.6, 0.25, 0.4);

    let modulator = if self_feedback {
        let (prev, fb) = b.feedback("mod_fb");
        let self_pm = b.mul(prev, fb_amount);
        let m = b.instance1("modulator", &lib.sine, &[mod_hz, self_pm]);
        b.close(fb, m);
        m
    } else {
        b.instance1("modulator", &lib.sine, &[mod_hz])
    };

    let depth = b.mul(index, mod_env);
    let pm = b.mul(modulator, depth);
    let carrier = b.instance1("carrier", &lib.sine, &[hz, pm]);

    let amp_env = env(&mut b, "amp_env", 0.004, 1.2, 0.45, 0.5);
    let gain = b.mul(amp_env, vel);
    let out = b.mul(carrier, gain);
    b.output("out", out);
    b.build()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// Modulator at a 2:1 ratio — bell/e-piano territory.
    Classic,
    /// Rewired: 1:1 ratio, modulator feeding back into itself — brassy.
    Feedback,
}

/// The demo instrument: a poly FM voice, a mono vibrato LFO broadcast into
/// every voice, then a mono tone filter and soft clip after the voice sum.
pub fn demo_instrument(lib: &Library, variant: Variant) -> Arc<Patch> {
    let mut b = PatchBuilder::new("demo FM synth");

    // poly region sources
    let note = b.voice_note();
    let gate = b.voice_gate();
    let trig = b.voice_trigger();
    let vel = b.voice_velocity();

    // mono: one LFO shared by all voices
    let lfo_hz = b.konst(5.0);
    let lfo = b.instance1("vibrato_lfo", &lib.sine, &[lfo_hz]);
    let vib_depth = b.param("vibrato", 0.06, 0.0, 1.0);
    let vibrato = b.mul(lfo, vib_depth);

    let index = b.param("index", 0.3, 0.0, 2.0);
    let (voice_patch, ratio, fb) = match variant {
        Variant::Classic => (fm_voice(lib, false), b.param("ratio", 2.0, 0.25, 8.0), None),
        Variant::Feedback => (
            fm_voice(lib, true),
            b.konst(1.0),
            Some(b.param("feedback", 0.2, 0.0, 0.6)),
        ),
    };
    let mut ins = vec![note, gate, trig, vel, ratio, index, vibrato];
    ins.extend(fb);
    let voice = b.instance1("voice", &voice_patch, &ins);

    // poly → mono boundary
    let mix = b.voice_sum(voice);

    // mono "insert" chain
    let level = b.param("level", 0.3, 0.0, 1.0);
    let mix = b.mul(mix, level);
    let cutoff = b.param("cutoff", 5000.0, 40.0, 18000.0);
    let toned = b.instance1("tone", &lib.onepole_lp, &[mix, cutoff]);
    let out = b.tanh(toned);
    b.output("left", out);
    b.output("right", out);
    b.build()
}
