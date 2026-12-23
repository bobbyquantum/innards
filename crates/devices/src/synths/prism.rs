//! prism: the flagship polysynth. Two morphing oscillators that can sync,
//! modulate or ring each other, a filter with eight characters, and enough
//! movement to never sound twice the same.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Patch, Sig, View, VoiceMode};

use super::parts::{self, More, P, bipolar, cents, choice, hz, is, mode, pct, pick, semis};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef {
    id: "prism",
    build,
    presets,
};

const WAVES: [&str; 10] = [
    "analog", "pwm", "sweep", "vowels", "choir", "glass", "digital", "growl", "metal", "organ",
];
const FILTERS: [&str; 8] = [
    "clean 12", "clean 24", "ladder", "acid", "band", "high", "vowel", "comb",
];
const LINKS: [&str; 4] = ["mix", "sync", "fm", "ring"];

fn build() -> Arc<Patch> {
    let mut b = P::new("prism");
    b.meta("synth", "The all-rounder: pads, plucks, leads, keys, brass and basses from two morphing oscillators.", 0.74);
    b.voice_mode(VoiceMode::poly(8));

    let lfo1 = b.instance("lfo 1", &lfo_one(), &[]);
    let lfo2 = b.instance("lfo 2", &lfo_two(), &[]);
    let drift = b.instance("drift", &parts::drift(), &[]);
    let fenv = b.instance1(
        "filter envelope",
        &parts::envelope(
            "filter envelope",
            "the filter",
            [
                "filter attack",
                "filter decay",
                "filter sustain",
                "filter release",
            ],
            [0.004, 0.6, 0.35, 0.5],
        ),
        &[],
    );
    let aenv = b.instance1(
        "amp envelope",
        &parts::envelope(
            "amp envelope",
            "the sound",
            ["attack", "decay", "sustain", "release"],
            [0.004, 1.2, 0.7, 0.35],
        ),
        &[],
    );

    let note = b.voice_note();
    let pitch = b.instance("pitch", &pitch(), &[note, lfo1[0], drift[0], drift[1]]);
    let osc = b.instance1(
        "oscillators",
        &oscillators(),
        &[pitch[0], pitch[1], pitch[2], lfo1[1], fenv],
    );
    let cutoff = b.instance1("cutoff", &cutoff(), &[note, fenv, lfo2[0], drift[1]]);
    let toned = b.instance1("filter", &filter(), &[osc, cutoff]);
    let amp = b.instance("amp", &amp(), &[toned, aenv, lfo2[1]]);
    let (l, r) = parts::collect(&mut b, amp[0], amp[1]);
    let wide = b.instance("chorus", &parts::chorus(0.35), &[l, r]);
    let out = b.instance("output", &parts::output(), &wide);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section(
        "Oscillator A",
        View::Scope,
        &["wave A", "shape A"],
        Some("oscillators/oscillator A/wave"),
    );
    b.section(
        "Oscillator B",
        View::Scope,
        &["wave B", "shape B", "tune B", "fine B"],
        Some("oscillators/oscillator B/wave"),
    );
    b.section(
        "Mix",
        View::Knobs,
        &["balance", "sub", "noise", "link", "link amount"],
        None,
    );
    b.section(
        "Filter",
        View::Filter,
        &[
            "cutoff",
            "resonance",
            "filter",
            "drive",
            "env amount",
            "key track",
        ],
        Some("filter"),
    );
    b.section(
        "Filter envelope",
        View::Envelope,
        &[
            "filter attack",
            "filter decay",
            "filter sustain",
            "filter release",
        ],
        Some("filter envelope/shape"),
    );
    b.section(
        "Amp envelope",
        View::Envelope,
        &["attack", "decay", "sustain", "release"],
        Some("amp envelope/shape"),
    );
    b.section(
        "LFO 1",
        View::Scope,
        &["lfo 1 rate", "to pitch", "to shape"],
        Some("lfo 1/swing"),
    );
    b.section(
        "LFO 2",
        View::Scope,
        &[
            "lfo 2 rate",
            "lfo 2 cycle",
            "lfo 2 wave",
            "to filter",
            "to volume",
        ],
        Some("lfo 2/swing"),
    );
    b.section(
        "Character",
        View::Knobs,
        &["drift", "spread", "velocity", "chorus", "level"],
        None,
    );
    b.build()
}

/// One per voice, restarted and faded in by every note.
fn lfo_one() -> Arc<Patch> {
    let mut b = P::new("lfo 1");
    let trig = b.voice_trigger();
    let rate = b.knob(hz(
        "lfo 1 rate",
        4.8,
        0.05,
        20.0,
        "Speed of the vibrato and of the wave movement.",
    ));
    let to_pitch = b.knob(cents(
        "to pitch",
        0.0,
        0.0,
        100.0,
        "Vibrato depth; the mod wheel and pressure add up to 40 cents more.",
    ));
    let to_shape = b.knob(bipolar(
        "to shape",
        0.0,
        "How far the LFO sweeps both oscillators through their waves.",
    ));
    let fade = b.konst(0.35);
    let swing = b.kernel(
        "swing",
        "lfo",
        Config::default(),
        &[("hz", rate), ("trig", trig), ("fade", fade)],
    );
    let (wheel, press) = (b.mod_wheel(), b.voice_pressure());
    let hand = b.max(wheel, press);
    let hand = b.scale(hand, 40.0);
    let depth = b.add(to_pitch, hand);
    let depth = b.scale(depth, 0.01);
    let semitones = b.mul(swing.first(), depth);
    let reach = b.scale(to_shape, 0.5);
    let shape = b.mul(swing.first(), reach);
    b.output("semitones", semitones);
    b.output("shape", shape);
    b.build()
}

/// One for the whole instrument, free or locked to the song.
fn lfo_two() -> Arc<Patch> {
    let mut b = P::new("lfo 2");
    let rate = b.knob(hz(
        "lfo 2 rate",
        0.4,
        0.02,
        20.0,
        "Speed when the cycle is set to free.",
    ));
    let cycle = b.knob(choice(
        "lfo 2 cycle",
        0,
        &[
            "free",
            "4 bars",
            "2 bars",
            "1 bar",
            "1/2",
            "1/4",
            "1/8 dotted",
            "1/8",
            "1/8 triplet",
            "1/16",
        ],
        "Locks the LFO to the song: one swing per this length.",
    ));
    let wave = b.knob(choice(
        "lfo 2 wave",
        0,
        &[
            "sine",
            "triangle",
            "rising",
            "square",
            "falling",
            "random steps",
            "random curve",
        ],
        "The path the LFO takes.",
    ));
    let to_filter = b.knob(bipolar(
        "to filter",
        0.0,
        "How far the LFO opens and closes the filter.",
    ));
    let to_volume = b.knob(pct(
        "to volume",
        0.0,
        "How deep the LFO chops the volume: tremolo to gate.",
    ));
    let beats = pick(
        &mut b,
        cycle,
        &[0.0, 16.0, 8.0, 4.0, 2.0, 1.0, 0.75, 0.5, 1.0 / 3.0, 0.25],
    );
    let song = b.beat();
    let smooth = b.konst(0.006);
    let swing = b.kernel(
        "swing",
        "lfo",
        Config::default(),
        &[
            ("hz", rate),
            ("beats", song),
            ("cycle", beats),
            ("shape", wave),
            ("smooth", smooth),
        ],
    );
    let reach = b.scale(to_filter, 3.0);
    let octaves = b.mul(swing.first(), reach);
    // 1 at the top of the swing, 1 − depth at the bottom.
    let dip = b.sub_from_one(swing.out("unipolar"));
    let dip = b.mul(dip, to_volume);
    let gain = b.sub_from_one(dip);
    b.output("octaves", octaves);
    b.output("gain", gain);
    b.build()
}

fn pitch() -> Arc<Patch> {
    let mut b = P::new("pitch");
    let note = b.input("note");
    let vibrato = b.input("vibrato");
    let (d1, d2) = (b.input("drift 1"), b.input("drift 2"));
    let tune = b.knob(semis(
        "tune B",
        0.0,
        -24.0,
        24.0,
        "Pitch of oscillator B against A, in semitones.",
    ));
    let fine = b.knob(cents(
        "fine B",
        7.0,
        -50.0,
        50.0,
        "Slight detuning of oscillator B: slow beating to a wide shimmer.",
    ));
    let note = b.add(note, vibrato);
    let to_hz = parts::to_hz();
    let d1 = b.scale(d1, 0.09);
    let d2 = b.scale(d2, 0.09);
    let a = b.add(note, d1);
    let fine = b.scale(fine, 0.01);
    let up = b.add(tune, fine);
    let c = b.sum(&[note, up, d2]);
    let hz_a = b.instance1("A", &to_hz, &[a]);
    let hz_b = b.instance1("B", &to_hz, &[c]);
    let sub = b.scale(hz_a, 0.5);
    b.output("A", hz_a);
    b.output("B", hz_b);
    b.output("sub", sub);
    b.build()
}

/// A bank of waves to morph through. Phase starts somewhere new for every
/// note, so stacked voices never line up into a flanger.
fn oscillator(which: &str, wave: usize, shape: f32) -> Arc<Patch> {
    let mut b = P::new(format!("oscillator {which}"));
    let (freq, moved, pm, sync) = (
        b.input("hz"),
        b.input("shape"),
        b.input("pm"),
        b.input("sync"),
    );
    let bank = b.knob(choice(
        &format!("wave {which}"),
        wave,
        &WAVES,
        "The family of waves this oscillator moves through.",
    ));
    let at = b.knob(pct(
        &format!("shape {which}"),
        shape,
        "Where in the family it is: analog goes sine, triangle, saw, square, pulse.",
    ));
    let at = b.add(at, moved);
    let dice = b.voice_random();
    let pm = b.add(pm, dice);
    let osc = b.kernel(
        "wave",
        "wavetable",
        parts::text(&WAVES.join(",")),
        &[
            ("hz", freq),
            ("position", at),
            ("bank", bank),
            ("pm", pm),
            ("warp", sync),
        ],
    );
    b.output("out", osc.first());
    b.build()
}

/// Both oscillators, how B acts on A, sub and noise.
fn oscillators() -> Arc<Patch> {
    let mut b = P::new("oscillators");
    let (hz_a, hz_b, hz_sub) = (b.input("A"), b.input("B"), b.input("sub"));
    let (moved, env) = (b.input("shape"), b.input("envelope"));
    let link = b.knob(choice("link", 0, &LINKS, "What B does to A: just mix, restart its cycle (sync), bend its phase (fm) or multiply it (ring)."));
    let amount = b.knob(pct(
        "link amount",
        0.4,
        "How strongly B acts on A; the filter envelope sweeps it.",
    ));
    // The envelope moves two thirds of the amount: links sound best in motion.
    let one = b.konst(1.0);
    let share = b.konst(0.65);
    let sweep = b.mix(one, env, share);
    let amount = b.mul(amount, sweep);
    let sync = is(&mut b, link, 1);
    let fm = is(&mut b, link, 2);
    let ring = is(&mut b, link, 3);

    let osc_b = b.instance1("oscillator B", &oscillator("B", 0, 0.5), &[hz_b, moved]);
    // Synced, A repeats once per cycle of B and squeezes its wave inside.
    let hz_a = b.select(sync, hz_b, hz_a);
    let squeeze = b.mul(amount, sync);
    let depth = b.mul(amount, amount);
    let depth = b.mul(depth, fm);
    let depth = b.scale(depth, 2.5);
    let pm = b.mul(osc_b, depth);
    let osc_a = b.instance1(
        "oscillator A",
        &oscillator("A", 0, 0.5),
        &[hz_a, moved, pm, squeeze],
    );
    let product = b.mul(osc_a, osc_b);
    let product = b.scale(product, 4.0);
    let ringing = b.mul(ring, amount);
    let osc_a = b.mix(osc_a, product, ringing);

    let balance = b.knob(pct("balance", 0.45, "From oscillator A alone to B alone."));
    let rest = b.sub_from_one(balance);
    let (ga, gb) = (b.sqrt(rest), b.sqrt(balance));
    let a = b.mul(osc_a, ga);
    let c = b.mul(osc_b, gb);

    let sub_level = b.knob(pct(
        "sub",
        0.0,
        "A round oscillator one octave below, for weight.",
    ));
    let turn = b.instance1("sub phase", &parts::phasor(), &[hz_sub]);
    let sub = b.sin2pi(turn);
    // Leaning on the curve adds the few overtones small speakers need.
    let sub = b.scale(sub, 1.3);
    let sub = b.tanh(sub);
    let sub = b.scale(sub, 0.42);
    let sub = b.mul(sub, sub_level);
    let noise_level = b.knob(pct(
        "noise",
        0.0,
        "Breath and air mixed in before the filter.",
    ));
    let noise = b.kernel("air", "noise", Config::default(), &[]);
    let quiet = b.mul(noise_level, noise_level);
    let noise = b.mul(noise.out("white"), quiet);
    let noise = b.scale(noise, 0.5);
    let out = b.sum(&[a, c, sub, noise]);
    b.output("out", out);
    b.build()
}

fn cutoff() -> Arc<Patch> {
    let mut b = P::new("cutoff");
    let (note, env, lfo, drift) = (
        b.input("note"),
        b.input("envelope"),
        b.input("lfo"),
        b.input("drift"),
    );
    let base = b.knob(hz(
        "cutoff",
        2200.0,
        30.0,
        18_000.0,
        "Brightness: where the filter starts to take the highs away.",
    ));
    let amount = b.knob(bipolar(
        "env amount",
        0.35,
        "How far the filter envelope opens the filter, or closes it when negative.",
    ));
    let track = b.knob(pct(
        "key track",
        0.4,
        "Higher notes open the filter more; 100% keeps the same timbre on every key.",
    ));
    let vel = b.knob(pct(
        "velocity",
        0.6,
        "How much a harder touch is louder and brighter.",
    ));
    let hit = b.voice_velocity();
    let hit = b.offset(hit, -0.8);
    let hit = b.mul(hit, vel);
    let hit = b.scale(hit, 2.5);
    let reach = b.scale(amount, 7.0);
    let swept = b.mul(env, reach);
    let key = b.offset(note, -60.0);
    let key = b.scale(key, 1.0 / 12.0);
    let key = b.mul(key, track);
    let (wheel, press) = (b.mod_wheel(), b.voice_pressure());
    let hand = b.add(wheel, press);
    let hand = b.scale(hand, 1.2);
    let wander = b.scale(drift, 0.2);
    let octaves = b.sum(&[swept, key, hit, lfo, hand, wander]);
    let ratio = b.exp2(octaves);
    let hz = b.mul(base, ratio);
    let (lo, hi) = (b.konst(20.0), b.konst(19_000.0));
    let hz = b.clamp(hz, lo, hi);
    b.output("hz", hz);
    b.build()
}

/// Eight filters side by side; the choice decides which one gets the signal.
fn filter() -> Arc<Patch> {
    let mut b = P::new("filter");
    let (x, fc) = (b.input("in"), b.input("cutoff"));
    let kind = b.knob(choice(
        "filter",
        1,
        &FILTERS,
        "The character of the filter, from clean to rubbery, plus vowels and a tuned comb.",
    ));
    let res = b.knob(pct(
        "resonance",
        0.15,
        "Emphasis at the cutoff: a gentle edge, then a whistle.",
    ));
    let drive = b.knob(pct(
        "drive",
        0.1,
        "Pushes the filter into saturation: warmth, then growl.",
    ));
    let on: Vec<Sig> = (0..FILTERS.len()).map(|k| is(&mut b, kind, k)).collect();
    let mut outs = Vec::new();

    // One state variable filter gives low, band and high; a second in
    // series makes the steep one.
    let first = b.kernel(
        "two pole",
        "svf",
        mode(0),
        &[
            ("in", x),
            ("cutoff", fc),
            ("resonance", res),
            ("drive", drive),
        ],
    );
    let soft = b.konst(0.15);
    let second = b.kernel(
        "two more",
        "svf",
        mode(0),
        &[
            ("in", first.out("low")),
            ("cutoff", fc),
            ("resonance", soft),
        ],
    );
    for (gate, out, gain) in [
        (on[0], first.out("low"), 1.0),
        (on[1], second.out("low"), 1.0),
        (on[4], first.out("band"), 1.4),
        (on[5], first.out("high"), 1.0),
    ] {
        let y = b.mul(out, gate);
        outs.push(b.scale(y, gain));
    }
    // These sleep while their input is muted.
    let (x2, r2) = (b.mul(x, on[2]), b.mul(res, on[2]));
    let ladder = b.kernel(
        "ladder",
        "ladder",
        mode(0),
        &[
            ("in", x2),
            ("cutoff", fc),
            ("resonance", r2),
            ("drive", drive),
        ],
    );
    outs.push(ladder.first());
    let (x3, r3) = (b.mul(x, on[3]), b.mul(res, on[3]));
    let acid = b.kernel(
        "acid",
        "acid",
        mode(0),
        &[
            ("in", x3),
            ("cutoff", fc),
            ("resonance", r3),
            ("drive", drive),
        ],
    );
    outs.push(acid.first());
    // The cutoff walks the mouth from a to u over five octaves.
    let oct = b.log2(fc);
    let oct = b.offset(oct, -7.6);
    let vowel = b.scale(oct, 4.0 / 5.0);
    let x6 = b.mul(x, on[6]);
    let mouth = b.kernel(
        "mouth",
        "formant",
        mode(0),
        &[("in", x6), ("vowel", vowel), ("focus", res)],
    );
    outs.push(mouth.first());
    let x7 = b.mul(x, on[7]);
    let ring = b.scale(res, 0.97);
    let comb = b.kernel(
        "comb",
        "comb",
        mode(0),
        &[("in", x7), ("freq", fc), ("feedback", ring)],
    );
    outs.push(comb.first());
    let out = b.sum(&outs);
    b.output("out", out);
    b.build()
}

/// Loudness and place of the voice.
fn amp() -> Arc<Patch> {
    let mut b = P::new("amp");
    let (x, env, lfo) = (b.input("in"), b.input("envelope"), b.input("lfo"));
    let vel = b.knob(pct(
        "velocity",
        0.6,
        "How much a harder touch is louder and brighter.",
    ));
    let hit = parts::touch(&mut b, vel);
    let gain = b.mul(env, hit);
    let gain = b.mul(gain, lfo);
    let gain = b.scale(gain, 0.45);
    let x = b.mul(x, gain);
    let at = b.instance1("place", &parts::place(), &[]);
    let out = b.instance("pan", &parts::pan(), &[x, at]);
    b.output("left", out[0]);
    b.output("right", out[1]);
    b.build()
}

fn presets() -> Vec<Preset> {
    vec![
        Preset::new(
            "first light",
            &["pad", "warm"],
            &[
                ("wave A", 0.0),
                ("shape A", 0.5),
                ("wave B", 1.0),
                ("shape B", 0.35),
                ("fine B", 9.0),
                ("balance", 0.5),
                ("sub", 0.2),
                ("noise", 0.06),
                ("filter", 1.0),
                ("cutoff", 900.0),
                ("resonance", 0.12),
                ("env amount", 0.22),
                ("filter attack", 1.2),
                ("filter decay", 3.0),
                ("filter sustain", 0.6),
                ("filter release", 2.0),
                ("attack", 0.6),
                ("decay", 2.0),
                ("sustain", 0.85),
                ("release", 1.8),
                ("lfo 1 rate", 0.3),
                ("to shape", 0.25),
                ("lfo 2 rate", 0.13),
                ("to filter", 0.12),
                ("drift", 0.5),
                ("spread", 0.6),
                ("chorus", 0.6),
                ("level", 0.0),
            ],
        ),
        Preset::new(
            "hollow moon",
            &["pad", "dark", "hollow"],
            &[
                ("wave A", 0.0),
                ("shape A", 0.75),
                ("wave B", 0.0),
                ("shape B", 0.3),
                ("tune B", -12.0),
                ("fine B", -6.0),
                ("balance", 0.4),
                ("sub", 0.3),
                ("filter", 2.0),
                ("cutoff", 420.0),
                ("resonance", 0.35),
                ("env amount", 0.2),
                ("filter attack", 2.2),
                ("filter decay", 4.0),
                ("filter sustain", 0.5),
                ("filter release", 2.5),
                ("attack", 0.9),
                ("decay", 2.0),
                ("sustain", 0.9),
                ("release", 2.4),
                ("lfo 2 rate", 0.09),
                ("to filter", 0.2),
                ("drift", 0.6),
                ("spread", 0.7),
                ("chorus", 0.5),
                ("level", 1.5),
            ],
        ),
        Preset::new(
            "paper lantern",
            &["pluck", "soft", "keys"],
            &[
                ("wave A", 0.0),
                ("shape A", 0.28),
                ("wave B", 5.0),
                ("shape B", 0.3),
                ("tune B", 12.0),
                ("fine B", 4.0),
                ("balance", 0.3),
                ("filter", 1.0),
                ("cutoff", 600.0),
                ("resonance", 0.1),
                ("env amount", 0.45),
                ("filter decay", 0.45),
                ("filter sustain", 0.0),
                ("filter release", 0.4),
                ("attack", 0.002),
                ("decay", 0.9),
                ("sustain", 0.0),
                ("release", 0.5),
                ("drift", 0.2),
                ("spread", 0.5),
                ("chorus", 0.45),
                ("velocity", 0.8),
                ("level", 1.0),
            ],
        ),
        Preset::new(
            "copper brass",
            &["brass", "bright", "stab"],
            &[
                ("wave A", 0.0),
                ("shape A", 0.5),
                ("wave B", 0.0),
                ("shape B", 0.5),
                ("fine B", 8.0),
                ("balance", 0.5),
                ("sub", 0.15),
                ("noise", 0.05),
                ("filter", 2.0),
                ("cutoff", 380.0),
                ("resonance", 0.18),
                ("drive", 0.35),
                ("env amount", 0.52),
                ("filter attack", 0.055),
                ("filter decay", 0.7),
                ("filter sustain", 0.55),
                ("filter release", 0.25),
                ("attack", 0.025),
                ("decay", 0.8),
                ("sustain", 0.8),
                ("release", 0.2),
                ("to pitch", 4.0),
                ("lfo 1 rate", 5.1),
                ("drift", 0.45),
                ("spread", 0.35),
                ("chorus", 0.35),
                ("velocity", 0.8),
                ("level", 1.5),
            ],
        ),
        Preset::new(
            "torn silk",
            &["lead", "sync", "bright"],
            &[
                ("wave A", 0.0),
                ("shape A", 0.5),
                ("wave B", 0.0),
                ("shape B", 0.5),
                ("link", 1.0),
                ("link amount", 0.62),
                ("balance", 0.25),
                ("sub", 0.2),
                ("filter", 0.0),
                ("cutoff", 6500.0),
                ("resonance", 0.1),
                ("env amount", 0.1),
                ("filter attack", 0.004),
                ("filter decay", 1.1),
                ("filter sustain", 0.35),
                ("filter release", 0.4),
                ("attack", 0.003),
                ("decay", 1.0),
                ("sustain", 0.85),
                ("release", 0.25),
                ("to pitch", 9.0),
                ("lfo 1 rate", 5.4),
                ("drift", 0.2),
                ("spread", 0.6),
                ("chorus", 0.45),
                ("level", 0.5),
            ],
        )
        .voice(VoiceMode::mono(0.05, true).unison(3, 10.0)),
        Preset::new(
            "solar flare",
            &["lead", "wide", "bright"],
            &[
                ("wave A", 0.0),
                ("shape A", 0.5),
                ("wave B", 1.0),
                ("shape B", 0.5),
                ("tune B", 12.0),
                ("fine B", 6.0),
                ("balance", 0.4),
                ("sub", 0.25),
                ("filter", 1.0),
                ("cutoff", 5200.0),
                ("resonance", 0.15),
                ("env amount", 0.12),
                ("attack", 0.004),
                ("decay", 1.0),
                ("sustain", 0.9),
                ("release", 0.3),
                ("to pitch", 7.0),
                ("lfo 1 rate", 5.2),
                ("drift", 0.35),
                ("spread", 0.9),
                ("chorus", 0.5),
                ("level", 0.5),
            ],
        )
        .voice(VoiceMode::mono(0.04, true).unison(4, 22.0)),
        Preset::new(
            "velvet keys",
            &["keys", "warm", "electric"],
            &[
                ("wave A", 0.0),
                ("shape A", 0.05),
                ("wave B", 0.0),
                ("shape B", 0.0),
                ("tune B", 0.0),
                ("fine B", 2.0),
                ("link", 2.0),
                ("link amount", 0.42),
                ("balance", 0.12),
                ("filter", 0.0),
                ("cutoff", 3800.0),
                ("resonance", 0.05),
                ("env amount", 0.12),
                ("filter decay", 1.1),
                ("filter sustain", 0.1),
                ("filter release", 0.4),
                ("attack", 0.002),
                ("decay", 2.6),
                ("sustain", 0.12),
                ("release", 0.4),
                ("lfo 2 rate", 4.4),
                ("to volume", 0.18),
                ("drift", 0.25),
                ("spread", 0.45),
                ("chorus", 0.55),
                ("velocity", 0.9),
                ("level", 1.5),
            ],
        ),
        Preset::new(
            "glass stairs",
            &["pluck", "bell", "digital"],
            &[
                ("wave A", 5.0),
                ("shape A", 0.2),
                ("wave B", 0.0),
                ("shape B", 0.0),
                ("tune B", 19.0),
                ("fine B", 3.0),
                ("link", 2.0),
                ("link amount", 0.55),
                ("balance", 0.18),
                ("filter", 1.0),
                ("cutoff", 3000.0),
                ("env amount", 0.3),
                ("filter decay", 0.5),
                ("filter sustain", 0.0),
                ("filter release", 0.6),
                ("attack", 0.001),
                ("decay", 1.3),
                ("sustain", 0.0),
                ("release", 0.9),
                ("drift", 0.15),
                ("spread", 0.7),
                ("chorus", 0.4),
                ("velocity", 0.8),
                ("level", 1.5),
            ],
        ),
        Preset::new(
            "slow aurora",
            &["pad", "evolving", "vocal"],
            &[
                ("wave A", 3.0),
                ("shape A", 0.35),
                ("wave B", 4.0),
                ("shape B", 0.5),
                ("tune B", 12.0),
                ("fine B", -7.0),
                ("balance", 0.45),
                ("sub", 0.25),
                ("noise", 0.1),
                ("filter", 0.0),
                ("cutoff", 2600.0),
                ("resonance", 0.2),
                ("env amount", 0.1),
                ("filter attack", 2.5),
                ("filter sustain", 0.8),
                ("filter release", 3.0),
                ("attack", 1.4),
                ("decay", 3.0),
                ("sustain", 0.9),
                ("release", 3.0),
                ("lfo 1 rate", 0.11),
                ("to shape", 0.7),
                ("lfo 2 rate", 0.07),
                ("to filter", 0.25),
                ("drift", 0.6),
                ("spread", 0.8),
                ("chorus", 0.6),
                ("level", 1.0),
            ],
        ),
        Preset::new(
            "stone choir",
            &["pad", "choir", "dark"],
            &[
                ("wave A", 4.0),
                ("shape A", 0.65),
                ("wave B", 4.0),
                ("shape B", 0.3),
                ("tune B", -12.0),
                ("fine B", 5.0),
                ("balance", 0.35),
                ("noise", 0.16),
                ("filter", 6.0),
                ("cutoff", 900.0),
                ("resonance", 0.35),
                ("env amount", 0.12),
                ("key track", 0.1),
                ("filter attack", 0.8),
                ("filter decay", 3.0),
                ("filter sustain", 0.5),
                ("filter release", 2.0),
                ("attack", 0.5),
                ("decay", 2.0),
                ("sustain", 0.9),
                ("release", 1.6),
                ("to pitch", 6.0),
                ("lfo 1 rate", 4.7),
                ("drift", 0.7),
                ("spread", 0.8),
                ("chorus", 0.6),
                ("level", 2.0),
            ],
        ),
        Preset::new(
            "neon gate",
            &["rhythmic", "trance", "synced"],
            &[
                ("wave A", 0.0),
                ("shape A", 0.5),
                ("wave B", 0.0),
                ("shape B", 0.5),
                ("tune B", -12.0),
                ("fine B", 11.0),
                ("balance", 0.5),
                ("filter", 1.0),
                ("cutoff", 2400.0),
                ("resonance", 0.3),
                ("env amount", 0.1),
                ("attack", 0.01),
                ("decay", 1.0),
                ("sustain", 1.0),
                ("release", 0.4),
                ("lfo 2 cycle", 7.0),
                ("lfo 2 wave", 3.0),
                ("to volume", 0.95),
                ("to filter", 0.12),
                ("drift", 0.35),
                ("spread", 0.6),
                ("chorus", 0.5),
                ("level", -0.5),
            ],
        ),
        Preset::new(
            "wire and wood",
            &["pluck", "string", "organic"],
            &[
                ("wave A", 8.0),
                ("shape A", 0.3),
                ("wave B", 0.0),
                ("shape B", 0.5),
                ("fine B", 5.0),
                ("balance", 0.35),
                ("noise", 0.35),
                ("filter", 7.0),
                ("cutoff", 261.6),
                ("key track", 1.0),
                ("resonance", 0.93),
                ("env amount", 0.0),
                ("filter sustain", 0.0),
                ("attack", 0.001),
                ("decay", 0.9),
                ("sustain", 0.0),
                ("release", 0.6),
                ("drift", 0.05),
                ("spread", 0.6),
                ("chorus", 0.3),
                ("velocity", 0.3),
                ("level", -6.0),
            ],
        ),
        Preset::new(
            "round bass",
            &["bass", "deep", "clean"],
            &[
                ("wave A", 0.0),
                ("shape A", 0.3),
                ("wave B", 0.0),
                ("shape B", 0.5),
                ("fine B", 3.0),
                ("balance", 0.3),
                ("sub", 0.7),
                ("filter", 2.0),
                ("cutoff", 260.0),
                ("resonance", 0.12),
                ("drive", 0.25),
                ("env amount", 0.3),
                ("filter decay", 0.3),
                ("filter sustain", 0.15),
                ("filter release", 0.15),
                ("attack", 0.003),
                ("decay", 1.0),
                ("sustain", 0.75),
                ("release", 0.1),
                ("drift", 0.1),
                ("spread", 0.0),
                ("chorus", 0.08),
                ("level", 4.5),
            ],
        )
        .voice(VoiceMode::mono(0.0, false)),
        Preset::new(
            "rubber heel",
            &["bass", "funk", "resonant"],
            &[
                ("wave A", 1.0),
                ("shape A", 0.25),
                ("wave B", 0.0),
                ("shape B", 0.75),
                ("tune B", -12.0),
                ("fine B", 4.0),
                ("balance", 0.45),
                ("filter", 3.0),
                ("cutoff", 210.0),
                ("resonance", 0.68),
                ("drive", 0.4),
                ("env amount", 0.52),
                ("filter decay", 0.24),
                ("filter sustain", 0.05),
                ("filter release", 0.12),
                ("attack", 0.002),
                ("decay", 0.7),
                ("sustain", 0.5),
                ("release", 0.09),
                ("drift", 0.1),
                ("spread", 0.0),
                ("chorus", 0.1),
                ("velocity", 0.9),
                ("level", 11.0),
            ],
        )
        .voice(VoiceMode::mono(0.0, false)),
        Preset::new(
            "tin parade",
            &["bell", "digital", "toy"],
            &[
                ("wave A", 6.0),
                ("shape A", 0.55),
                ("wave B", 8.0),
                ("shape B", 0.4),
                ("tune B", 7.0),
                ("fine B", 0.0),
                ("link", 3.0),
                ("link amount", 0.55),
                ("balance", 0.3),
                ("filter", 0.0),
                ("cutoff", 5200.0),
                ("env amount", 0.15),
                ("filter decay", 0.4),
                ("filter sustain", 0.0),
                ("attack", 0.001),
                ("decay", 1.1),
                ("sustain", 0.0),
                ("release", 0.8),
                ("drift", 0.1),
                ("spread", 0.8),
                ("chorus", 0.35),
                ("level", 1.5),
            ],
        ),
        Preset::new(
            "growl engine",
            &["bass", "growl", "moving"],
            &[
                ("wave A", 7.0),
                ("shape A", 0.35),
                ("wave B", 0.0),
                ("shape B", 0.5),
                ("tune B", 0.0),
                ("fine B", -8.0),
                ("balance", 0.35),
                ("sub", 0.5),
                ("filter", 0.0),
                ("cutoff", 900.0),
                ("resonance", 0.45),
                ("drive", 0.5),
                ("env amount", 0.1),
                ("attack", 0.004),
                ("decay", 1.0),
                ("sustain", 1.0),
                ("release", 0.12),
                ("lfo 2 cycle", 5.0),
                ("lfo 2 wave", 0.0),
                ("to filter", 0.45),
                ("lfo 1 rate", 0.9),
                ("to shape", 0.5),
                ("drift", 0.15),
                ("spread", 0.1),
                ("chorus", 0.2),
                ("level", 4.0),
            ],
        )
        .voice(VoiceMode::mono(0.05, true)),
    ]
}
