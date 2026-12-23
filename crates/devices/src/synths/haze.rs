//! haze: a wall of detuned saws with its own ensemble, hall and pump.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Patch, View, VoiceMode};

use super::parts::{self, P, bipolar, choice, hz, is, mode, pct, pick, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef {
    id: "haze",
    build,
    presets,
};

fn build() -> Arc<Patch> {
    let mut b = P::new("haze");
    b.meta(
        "synth",
        "Seven saws per note in a big room: trance leads, wide chords, soft pads.",
        0.83,
    );
    b.voice_mode(VoiceMode::poly(8));

    let note = b.voice_note();
    let bend = b.instance1("vibrato", &parts::vibrato(0.0), &[]);
    let pitch = b.add(note, bend);
    let pitch = b.label(pitch, "pitch");
    let saws = b.instance("saws", &saws(), &[pitch]);
    let env = b.instance1(
        "amp envelope",
        &parts::envelope(
            "amp envelope",
            "the sound",
            ["attack", "decay", "sustain", "release"],
            [0.01, 1.0, 0.8, 0.5],
        ),
        &[],
    );
    let cutoff = b.instance1("brightness", &brightness(), &[note]);
    let toned = b.instance("filter", &filter(), &[saws[0], saws[1], cutoff]);
    let amp = b.instance("amp", &amp(), &[toned[0], toned[1], env]);
    let (l, r) = parts::collect(&mut b, amp[0], amp[1]);
    let light = b.instance("low cut", &low_cut(), &[l, r]);
    let wide = b.instance("ensemble", &ensemble(), &light);
    let room = b.instance("hall", &hall(), &wide);
    let pumped = b.instance("pump", &pump(), &room);
    let out = b.instance("output", &parts::output(), &pumped);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section(
        "Saws",
        View::Scope,
        &["detune", "blend", "width", "layer", "layer level", "air"],
        Some("saws/stack"),
    );
    b.section(
        "Filter",
        View::Filter,
        &["cutoff", "resonance", "thin"],
        Some("filter/left"),
    );
    b.section(
        "Sweep",
        View::Knobs,
        &["sweep", "sweep attack", "sweep decay", "motion"],
        Some("brightness/sweep"),
    );
    b.section(
        "Envelope",
        View::Envelope,
        &["attack", "decay", "sustain", "release"],
        Some("amp envelope/shape"),
    );
    b.section(
        "Space",
        View::Space,
        &["space", "size", "ensemble"],
        Some("hall/room"),
    );
    b.section(
        "Play",
        View::Knobs,
        &["vibrato", "velocity", "pump", "pump every", "level"],
        Some("pump/duck"),
    );
    b.build()
}

fn saws() -> Arc<Patch> {
    let mut b = P::new("saws");
    let note = b.input("note");
    let detune = b.knob(pct(
        "detune",
        0.35,
        "Spreads the saws apart in pitch: from one clean saw to a swarm.",
    ));
    let blend = b.knob(pct(
        "blend",
        0.75,
        "Level of the six outer saws against the one in the middle.",
    ));
    let width = b.knob(pct(
        "width",
        0.85,
        "How far the saws reach out to the sides.",
    ));
    let to_hz = parts::to_hz();
    let hz = b.instance1("hz", &to_hz, &[note]);
    let stack = b.kernel(
        "stack",
        "supersaw",
        Config::default(),
        &[
            ("hz", hz),
            ("detune", detune),
            ("mix", blend),
            ("spread", width),
        ],
    );

    let layer = b.knob(choice(
        "layer",
        0,
        &["octave down", "fifth up", "octave up", "two octaves up"],
        "What the second stack plays along.",
    ));
    let amount = b.knob(pct("layer level", 0.0, "Loudness of the second stack."));
    let up = pick(&mut b, layer, &[-12.0, 7.0, 12.0, 24.0]);
    let note2 = b.add(note, up);
    let hz2 = b.instance1("layer hz", &to_hz, &[note2]);
    let second = b.kernel(
        "layer stack",
        "supersaw",
        mode(5),
        &[
            ("hz", hz2),
            ("detune", detune),
            ("mix", blend),
            ("spread", width),
        ],
    );

    let air = b.knob(pct("air", 0.05, "Breathy noise that rides on top."));
    let air = b.mul(air, air);
    for name in ["left", "right"] {
        let hiss = b.kernel(&format!("noise {name}"), "noise", Config::default(), &[]);
        let x = b.mul(hiss.out("white"), air);
        let y = b.mul(second.out(name), amount);
        let out = b.sum(&[stack.out(name), y, x]);
        b.output(name, out);
    }
    b.build()
}

/// Where the filter opens: knob, one-shot sweep, touch and a slow swell.
fn brightness() -> Arc<Patch> {
    let mut b = P::new("brightness");
    let note = b.input("note");
    let base = b.knob(hz(
        "cutoff",
        5000.0,
        60.0,
        18_000.0,
        "Brightness of the whole stack.",
    ));
    let sweep = b.knob(bipolar(
        "sweep",
        0.15,
        "How far every note opens the filter as it starts, or closes it when negative.",
    ));
    let up = b.knob(parts::attack(
        "sweep attack",
        0.002,
        "How long the filter takes to open.",
    ));
    let down = b.knob(secs(
        "sweep decay",
        0.5,
        0.02,
        12.0,
        "How long the filter takes to settle again.",
    ));
    let motion = b.knob(pct(
        "motion",
        0.2,
        "Slow, uneven swells of brightness, different for each note.",
    ));
    let vel = b.knob(pct(
        "velocity",
        0.5,
        "How much a harder touch is louder and brighter.",
    ));
    let trig = b.voice_trigger();
    let env = b.kernel(
        "sweep",
        "ahd",
        Config::default(),
        &[("trig", trig), ("attack", up), ("decay", down)],
    );
    let reach = b.scale(sweep, 6.0);
    let env = b.mul(env.first(), reach);
    let (slow, curve) = (b.konst(0.23), b.konst(6.0));
    let swell = b.kernel(
        "swell",
        "lfo",
        Config::default(),
        &[("hz", slow), ("shape", curve)],
    );
    let swell = b.mul(swell.first(), motion);
    let swell = b.scale(swell, 1.2);
    let key = b.offset(note, -60.0);
    let key = b.scale(key, 0.5 / 12.0);
    let hit = b.voice_velocity();
    let hit = b.offset(hit, -0.8);
    let hit = b.mul(hit, vel);
    let hit = b.scale(hit, 2.5);
    let (wheel, press) = (b.mod_wheel(), b.voice_pressure());
    let hand = b.add(wheel, press);
    let hand = b.scale(hand, 1.5);
    let octaves = b.sum(&[env, swell, key, hit, hand]);
    let ratio = b.exp2(octaves);
    let hz = b.mul(base, ratio);
    let (lo, hi) = (b.konst(30.0), b.konst(19_000.0));
    let hz = b.clamp(hz, lo, hi);
    b.output("hz", hz);
    b.build()
}

/// 24 dB per octave in stereo.
fn filter() -> Arc<Patch> {
    let mut b = P::new("filter");
    let x = [b.input("left"), b.input("right")];
    let fc = b.input("cutoff");
    let res = b.knob(pct("resonance", 0.12, "Emphasis where the filter cuts."));
    let soft = b.konst(0.1);
    for (side, x) in ["left", "right"].into_iter().zip(x) {
        let a = b.kernel(
            side,
            "svf",
            mode(0),
            &[("in", x), ("cutoff", fc), ("resonance", res)],
        );
        let c = b.kernel(
            &format!("{side} again"),
            "svf",
            mode(0),
            &[("in", a.out("low")), ("cutoff", fc), ("resonance", soft)],
        );
        b.output(side, c.out("low"));
    }
    b.build()
}

/// A low cut that leaves room for a bass.
fn low_cut() -> Arc<Patch> {
    let mut b = P::new("low cut");
    let x = [b.input("left"), b.input("right")];
    let thin = b.knob(hz(
        "thin",
        90.0,
        20.0,
        1200.0,
        "Takes the lows away, so the stack floats above bass and drums.",
    ));
    for (side, x) in ["left", "right"].into_iter().zip(x) {
        let y = b.kernel(side, "eqband", mode(3), &[("in", x), ("freq", thin)]);
        b.output(side, y.first());
    }
    b.build()
}

fn amp() -> Arc<Patch> {
    let mut b = P::new("amp");
    let (l, r, env) = (b.input("left"), b.input("right"), b.input("envelope"));
    let vel = b.knob(pct(
        "velocity",
        0.5,
        "How much a harder touch is louder and brighter.",
    ));
    let hit = parts::touch(&mut b, vel);
    let gain = b.mul(env, hit);
    let gain = b.scale(gain, 0.42);
    let (l, r) = (b.mul(l, gain), b.mul(r, gain));
    b.output("left", l);
    b.output("right", r);
    b.build()
}

fn ensemble() -> Arc<Patch> {
    let mut b = P::new("ensemble");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct(
        "ensemble",
        0.25,
        "Three moving copies melt the saws into one soft body.",
    ));
    let mix = b.scale(amount, 0.7);
    let fast = b.konst(0.25);
    let c = b.kernel(
        "copies",
        "ensemble",
        Config::default(),
        &[
            ("left", l),
            ("right", r),
            ("fast depth", fast),
            ("mix", mix),
        ],
    );
    b.output("left", c.out("left"));
    b.output("right", c.out("right"));
    b.build()
}

fn hall() -> Arc<Patch> {
    let mut b = P::new("hall");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct("space", 0.25, "How much hall surrounds the sound."));
    let size = b.knob(pct(
        "size",
        0.5,
        "From a chapel to an arena; bigger rooms ring longer.",
    ));
    let grow = b.scale(size, 3.2);
    let decay = b.exp2(grow);
    let low = b.konst(180.0);
    let mix = b.scale(amount, 0.7);
    let h = b.kernel(
        "room",
        "hall",
        Config::default(),
        &[
            ("left", l),
            ("right", r),
            ("size", size),
            ("decay", decay),
            ("low cut", low),
            ("mix", mix),
        ],
    );
    b.output("left", h.out("left"));
    b.output("right", h.out("right"));
    b.build()
}

/// Volume that dips on the beat, as if a kick drum pushed it away.
fn pump() -> Arc<Patch> {
    let mut b = P::new("pump");
    let (l, r) = (b.input("left"), b.input("right"));
    let depth = b.knob(pct(
        "pump",
        0.0,
        "How deep the volume dips on the beat, as if ducking under a kick.",
    ));
    let every = b.knob(choice(
        "pump every",
        0,
        &["1/4", "1/8", "1/2"],
        "How often it dips.",
    ));
    let eighth = is(&mut b, every, 1);
    let half = is(&mut b, every, 2);
    let fast = b.scale(eighth, -0.5);
    let beats = b.add(fast, half);
    let beats = b.offset(beats, 1.0);
    let song = b.beat();
    let d = b.kernel(
        "duck",
        "duck",
        Config::default(),
        &[
            ("left", l),
            ("right", r),
            ("beat", song),
            ("every", beats),
            ("depth", depth),
        ],
    );
    b.output("left", d.out("left"));
    b.output("right", d.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    vec![
        Preset::new(
            "sunrise stack",
            &["lead", "trance", "bright"],
            &[
                ("detune", 0.42),
                ("blend", 0.85),
                ("width", 1.0),
                ("layer", 2.0),
                ("layer level", 0.35),
                ("cutoff", 9000.0),
                ("sweep", 0.08),
                ("sweep decay", 0.4),
                ("thin", 160.0),
                ("attack", 0.003),
                ("decay", 1.0),
                ("sustain", 0.85),
                ("release", 0.5),
                ("space", 0.4),
                ("size", 0.55),
                ("ensemble", 0.15),
                ("level", -1.0),
            ],
        ),
        Preset::new(
            "soft horizon",
            &["pad", "soft", "wide"],
            &[
                ("detune", 0.3),
                ("blend", 0.8),
                ("width", 1.0),
                ("air", 0.22),
                ("layer", 0.0),
                ("layer level", 0.35),
                ("cutoff", 1400.0),
                ("resonance", 0.08),
                ("sweep", 0.2),
                ("sweep attack", 1.5),
                ("sweep decay", 4.0),
                ("motion", 0.5),
                ("thin", 70.0),
                ("attack", 0.8),
                ("decay", 2.0),
                ("sustain", 0.9),
                ("release", 2.2),
                ("space", 0.5),
                ("size", 0.7),
                ("ensemble", 0.6),
                ("level", -1.0),
            ],
        ),
        Preset::new(
            "hands up",
            &["chords", "trance", "pumping"],
            &[
                ("detune", 0.5),
                ("blend", 0.9),
                ("width", 1.0),
                ("layer", 0.0),
                ("layer level", 0.5),
                ("cutoff", 7000.0),
                ("sweep", 0.1),
                ("thin", 110.0),
                ("attack", 0.004),
                ("decay", 1.2),
                ("sustain", 0.8),
                ("release", 0.35),
                ("pump", 0.75),
                ("space", 0.35),
                ("size", 0.45),
                ("ensemble", 0.2),
                ("level", 0.0),
            ],
        ),
        Preset::new(
            "candle pluck",
            &["pluck", "short", "bright"],
            &[
                ("detune", 0.35),
                ("blend", 0.75),
                ("width", 0.9),
                ("layer", 2.0),
                ("layer level", 0.25),
                ("cutoff", 700.0),
                ("resonance", 0.2),
                ("sweep", 0.6),
                ("sweep decay", 0.35),
                ("thin", 180.0),
                ("attack", 0.002),
                ("decay", 0.45),
                ("sustain", 0.0),
                ("release", 0.4),
                ("space", 0.4),
                ("size", 0.5),
                ("ensemble", 0.1),
                ("velocity", 0.7),
                ("level", 3.5),
            ],
        ),
        Preset::new(
            "long shadow",
            &["pad", "dark", "deep"],
            &[
                ("detune", 0.22),
                ("blend", 0.7),
                ("width", 0.9),
                ("layer", 0.0),
                ("layer level", 0.7),
                ("air", 0.1),
                ("cutoff", 480.0),
                ("resonance", 0.2),
                ("sweep", 0.12),
                ("sweep attack", 2.5),
                ("sweep decay", 6.0),
                ("motion", 0.7),
                ("thin", 40.0),
                ("attack", 1.4),
                ("decay", 3.0),
                ("sustain", 0.9),
                ("release", 3.0),
                ("space", 0.55),
                ("size", 0.8),
                ("ensemble", 0.5),
                ("level", 3.0),
            ],
        ),
        Preset::new(
            "paper planes",
            &["chords", "pop", "stab"],
            &[
                ("detune", 0.28),
                ("blend", 0.7),
                ("width", 0.85),
                ("layer", 1.0),
                ("layer level", 0.0),
                ("cutoff", 3200.0),
                ("sweep", 0.3),
                ("sweep decay", 0.25),
                ("thin", 200.0),
                ("attack", 0.002),
                ("decay", 0.7),
                ("sustain", 0.35),
                ("release", 0.22),
                ("space", 0.22),
                ("size", 0.35),
                ("ensemble", 0.3),
                ("level", 0.5),
            ],
        ),
        Preset::new(
            "swarm",
            &["lead", "wild", "wide"],
            &[
                ("detune", 0.95),
                ("blend", 1.0),
                ("width", 1.0),
                ("layer", 2.0),
                ("layer level", 0.6),
                ("cutoff", 11000.0),
                ("resonance", 0.05),
                ("sweep", 0.0),
                ("thin", 220.0),
                ("attack", 0.005),
                ("decay", 1.0),
                ("sustain", 1.0),
                ("release", 0.4),
                ("vibrato", 0.2),
                ("space", 0.3),
                ("size", 0.5),
                ("ensemble", 0.0),
                ("level", -2.0),
            ],
        ),
        Preset::new(
            "one saw",
            &["lead", "clean", "mono"],
            &[
                ("detune", 0.12),
                ("blend", 0.35),
                ("width", 0.6),
                ("layer", 0.0),
                ("layer level", 0.25),
                ("cutoff", 6000.0),
                ("sweep", 0.12),
                ("sweep decay", 0.5),
                ("thin", 120.0),
                ("attack", 0.003),
                ("decay", 1.0),
                ("sustain", 0.9),
                ("release", 0.3),
                ("vibrato", 0.25),
                ("space", 0.3),
                ("size", 0.5),
                ("ensemble", 0.15),
                ("level", 10.0),
            ],
        )
        .voice(VoiceMode::mono(0.05, true)),
        Preset::new(
            "silver cloud",
            &["pad", "airy", "high"],
            &[
                ("detune", 0.4),
                ("blend", 0.85),
                ("width", 1.0),
                ("layer", 2.0),
                ("layer level", 0.6),
                ("air", 0.42),
                ("cutoff", 3800.0),
                ("sweep", -0.12),
                ("sweep attack", 0.8),
                ("sweep decay", 5.0),
                ("motion", 0.6),
                ("thin", 420.0),
                ("attack", 0.9),
                ("decay", 2.0),
                ("sustain", 0.85),
                ("release", 2.6),
                ("space", 0.6),
                ("size", 0.8),
                ("ensemble", 0.55),
                ("level", 2.0),
            ],
        ),
        Preset::new(
            "dusk brass",
            &["brass", "warm", "chords"],
            &[
                ("detune", 0.24),
                ("blend", 0.65),
                ("width", 0.8),
                ("layer", 0.0),
                ("layer level", 0.3),
                ("cutoff", 650.0),
                ("resonance", 0.1),
                ("sweep", 0.42),
                ("sweep attack", 0.07),
                ("sweep decay", 1.6),
                ("thin", 60.0),
                ("attack", 0.03),
                ("decay", 1.0),
                ("sustain", 0.8),
                ("release", 0.35),
                ("space", 0.25),
                ("size", 0.45),
                ("ensemble", 0.35),
                ("velocity", 0.8),
                ("level", -0.5),
            ],
        ),
        Preset::new(
            "fifth avenue",
            &["chords", "power", "wide"],
            &[
                ("detune", 0.38),
                ("blend", 0.8),
                ("width", 1.0),
                ("layer", 1.0),
                ("layer level", 0.6),
                ("cutoff", 5000.0),
                ("sweep", 0.15),
                ("thin", 80.0),
                ("attack", 0.004),
                ("decay", 1.0),
                ("sustain", 0.85),
                ("release", 0.4),
                ("space", 0.3),
                ("size", 0.5),
                ("ensemble", 0.25),
                ("level", -1.5),
            ],
        ),
        Preset::new(
            "breathing room",
            &["pad", "pumping", "ambient"],
            &[
                ("detune", 0.33),
                ("blend", 0.85),
                ("width", 1.0),
                ("air", 0.3),
                ("layer", 2.0),
                ("layer level", 0.3),
                ("cutoff", 2100.0),
                ("motion", 0.4),
                ("thin", 150.0),
                ("attack", 0.3),
                ("decay", 2.0),
                ("sustain", 1.0),
                ("release", 1.5),
                ("pump", 0.9),
                ("pump every", 2.0),
                ("space", 0.65),
                ("size", 0.75),
                ("ensemble", 0.4),
                ("level", 0.5),
            ],
        ),
    ]
}
