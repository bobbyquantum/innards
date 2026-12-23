//! tangle: two sines that bend each other through a loop, pushed around by a
//! strange attractor. Whatever the knot does, a leveller holds it in place.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, Unit, View, VoiceMode};

use super::parts::{self, More, P, choice, mode, pct, pick, semis};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef {
    id: "tangle",
    build,
    presets,
};

fn build() -> Arc<Patch> {
    let mut b = P::new("tangle");
    b.meta(
        "synth",
        "Two oscillators knotted into each other: drones, broken textures, rhythmic noise.",
        0.95,
    );
    b.voice_mode(VoiceMode::poly(6));

    let note = b.voice_note();
    let bend = b.instance1("vibrato", &parts::vibrato(0.0), &[]);
    let pitch = b.add(note, bend);
    let hz = b.instance1("pitch", &parts::to_hz(), &[pitch]);
    let weather = b.instance("weather", &weather(), &[hz]);
    let knot = b.instance1("knot", &knot(), &[hz, weather[0], weather[1]]);
    let shaped = b.instance1(
        "resonators",
        &resonators(),
        &[knot, hz, weather[0], weather[1]],
    );
    let level = b.instance1("leveller", &leveller(), &[shaped]);
    let env = b.instance1(
        "amp envelope",
        &parts::envelope(
            "amp envelope",
            "the sound",
            ["attack", "decay", "sustain", "release"],
            [0.05, 2.0, 0.8, 0.8],
        ),
        &[],
    );
    let amp = b.instance("amp", &amp(), &[level, env, weather[1]]);
    let (l, r) = parts::collect(&mut b, amp[0], amp[1]);
    let room = b.instance("space", &space(), &[l, r]);
    let out = b.instance("output", &parts::output(), &room);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section(
        "Knot",
        View::Scope,
        &["tangle", "feedback", "ratio", "sub"],
        Some("knot"),
    );
    b.section(
        "Weather",
        View::Scope,
        &["chaos", "speed", "turbulence"],
        Some("weather/attractor"),
    );
    b.section(
        "Resonators",
        View::Filter,
        &["cutoff", "resonance", "comb", "comb tune", "mouth"],
        Some("resonators"),
    );
    b.section(
        "Rhythm",
        View::Knobs,
        &["rhythm", "rhythm every", "density"],
        Some("amp/rhythm"),
    );
    b.section(
        "Envelope",
        View::Envelope,
        &["attack", "decay", "sustain", "release"],
        Some("amp envelope/shape"),
    );
    b.section(
        "Output",
        View::Space,
        &["space", "size", "spread", "vibrato", "velocity", "level"],
        Some("space/room"),
    );
    b.build()
}

/// A strange attractor instead of LFOs: never repeats, never rests.
fn weather() -> Arc<Patch> {
    let mut b = P::new("weather");
    let hz = b.input("hz");
    let speed = b.knob(parts::hz(
        "speed",
        0.8,
        0.05,
        2000.0,
        "From slow weather to storms so fast they become a tone.",
    ));
    let wild = b.knob(pct(
        "turbulence",
        0.6,
        "Regular cycles at zero, storms at the top.",
    ));
    let amount = b.knob(pct(
        "chaos",
        0.3,
        "How far the weather pushes everything around.",
    ));
    let (wheel, press) = (b.mod_wheel(), b.voice_pressure());
    let hand = b.max(wheel, press);
    let one = b.konst(1.0);
    let amount = b.mix(amount, one, hand);
    // Leans on the played pitch, so fast weather follows the keys.
    let key = b.scale(hz, 1.0 / 261.6);
    let key = b.sqrt(key);
    let rate = b.mul(speed, key);
    let a = b.kernel(
        "attractor",
        "chaos",
        mode(1),
        &[("hz", rate), ("chaos", wild)],
    );
    for name in ["x", "y"] {
        let y = b.scale(a.out(name), 2.5);
        let y = b.tanh(y);
        let y = b.mul(y, amount);
        b.output(name, y);
    }
    b.build()
}

/// The loop. Each sine is pushed by the other's last sample and by its own.
fn knot() -> Arc<Patch> {
    let mut b = P::new("knot");
    let (hz, wx, wy) = (b.input("hz"), b.input("weather x"), b.input("weather y"));
    let ratio = b.knob(
        ParamSpec::new("ratio", 1.5, 0.125, 9.0)
            .log()
            .unit(Unit::Ratio)
            .doc("Pitch of the second sine against the first: simple ratios hum, odd ones clang."),
    );
    let cross = b.knob(pct(
        "tangle",
        0.35,
        "How hard the two sines bend each other: pure, reedy, roaring.",
    ));
    let own = b.knob(pct(
        "feedback",
        0.2,
        "How hard each sine bends itself: adds edge, then grit.",
    ));
    let sub = b.knob(pct(
        "sub",
        0.2,
        "A plain sine an octave below that holds the pitch while the rest falls apart.",
    ));

    let swing = b.scale(wx, 0.6);
    let swing = b.exp2(swing);
    let hz_b = b.mul(hz, ratio);
    let hz_b = b.mul(hz_b, swing);
    let limit = b.konst(9000.0);
    let hz_b = b.min(hz_b, limit);
    // Deep bending of high notes would only fold into hiss.
    let calm = b.konst(500.0);
    let ease = b.div(calm, hz);
    let one = b.konst(1.0);
    let ease = b.min(ease, one);
    let gust = b.scale(wy, 0.8);
    let gust = b.offset(gust, 1.0);
    let depth = b.mul(cross, cross);
    let depth = b.mul(depth, gust);
    let depth = b.mul(depth, ease);
    let depth = b.scale(depth, 0.9);
    let own = b.mul(own, ease);
    let own = b.scale(own, 0.11);

    let phasor = parts::phasor();
    let pa = b.instance1("phase 1", &phasor, &[hz]);
    let pb = b.instance1("phase 2", &phasor, &[hz_b]);
    // Two samples of memory averaged keep strong feedback from ringing at
    // half the sample rate.
    let (a1, fa) = b.feedback("sine 1 before");
    let (a2, fa2) = b.feedback("sine 1 before that");
    let (b1, fb) = b.feedback("sine 2 before");
    let (b2, fb2) = b.feedback("sine 2 before that");
    let (a_mean, b_mean) = (b.add(a1, a2), b.add(b1, b2));
    let from_b = b.mul(b_mean, depth);
    let from_self = b.mul(a_mean, own);
    let bent = b.sum(&[pa, from_b, from_self]);
    let sine_a = b.sin2pi(bent);
    let sine_a = b.label(sine_a, "sine 1");
    let from_a = b.mul(a_mean, depth);
    let from_self = b.mul(b_mean, own);
    let bent = b.sum(&[pb, from_a, from_self]);
    let sine_b = b.sin2pi(bent);
    let sine_b = b.label(sine_b, "sine 2");
    b.close(fa, sine_a);
    b.close(fa2, a1);
    b.close(fb, sine_b);
    b.close(fb2, b1);

    let half = b.scale(hz, 0.5);
    let ps = b.instance1("phase below", &phasor, &[half]);
    let low = b.sin2pi(ps);
    let low = b.mul(low, sub);
    let second = b.scale(sine_b, 0.7);
    let out = b.sum(&[sine_a, second, low]);
    b.output("out", out);
    b.build()
}

/// Comb, mouth and low-pass, all leaning into the weather.
fn resonators() -> Arc<Patch> {
    let mut b = P::new("resonators");
    let (x, hz, wx, wy) = (
        b.input("in"),
        b.input("hz"),
        b.input("weather x"),
        b.input("weather y"),
    );
    let comb = b.knob(pct(
        "comb",
        0.2,
        "Rings like a wire or a pipe tuned to the key.",
    ));
    let tune = b.knob(semis(
        "comb tune",
        0.0,
        -24.0,
        36.0,
        "Pitch of the ringing against the key.",
    ));
    let mouth = b.knob(pct(
        "mouth",
        0.0,
        "Lets the knot speak in wandering vowels.",
    ));
    let cut = b.knob(parts::hz(
        "cutoff",
        6000.0,
        60.0,
        18_000.0,
        "Brightness at the end of the chain.",
    ));
    let res = b.knob(pct("resonance", 0.15, "Emphasis at the cutoff."));
    let oct = b.scale(tune, 1.0 / 12.0);
    let ratio = b.exp2(oct);
    let f = b.mul(hz, ratio);
    let hold = b.sqrt(comb);
    let hold = b.scale(hold, 0.975);
    let c = b.kernel(
        "wire",
        "comb",
        Config::default(),
        &[("in", x), ("freq", f), ("feedback", hold)],
    );
    let share = b.scale(comb, 0.9);
    let y = b.mix(x, c.first(), share);
    let vowel = b.scale(wx, 2.0);
    let vowel = b.offset(vowel, 2.0);
    let focus = b.konst(0.45);
    // Muted, the mouth sleeps and costs nothing.
    let shut = b.konst(0.001);
    let awake = b.gt(mouth, shut);
    let voice = b.mul(y, awake);
    let m = b.kernel(
        "mouth",
        "formant",
        Config::default(),
        &[("in", voice), ("vowel", vowel), ("focus", focus)],
    );
    let spoken = b.scale(m.first(), 1.6);
    let y = b.mix(y, spoken, mouth);
    let open = b.scale(wy, 2.0);
    let open = b.exp2(open);
    let vel = b.voice_velocity();
    let vel = b.offset(vel, -0.8);
    let vel = b.scale(vel, 1.5);
    let vel = b.exp2(vel);
    let fc = b.mul(cut, open);
    let fc = b.mul(fc, vel);
    let low = b.kernel(
        "tone",
        "svf",
        mode(0),
        &[("in", y), ("cutoff", fc), ("resonance", res)],
    );
    let clean = b.kernel(
        "no dc",
        "dcblock",
        Config::default(),
        &[("in", low.out("low"))],
    );
    b.output("out", clean.first());
    b.build()
}

/// Measures how loud the knot is and turns it to the same level, always.
fn leveller() -> Arc<Patch> {
    let mut b = P::new("leveller");
    let x = b.input("in");
    let (up, down, rms) = (b.konst(0.012), b.konst(0.18), b.konst(1.0));
    let ear = b.kernel(
        "ear",
        "follow",
        Config::default(),
        &[("in", x), ("attack", up), ("release", down), ("rms", rms)],
    );
    let floor = b.konst(0.16);
    let loud = b.max(ear.out("env"), floor);
    let target = b.konst(0.36);
    let gain = b.div(target, loud);
    let y = b.mul(x, gain);
    let y = b.tanh(y);
    b.output("out", y);
    b.build()
}

fn amp() -> Arc<Patch> {
    let mut b = P::new("amp");
    let (x, env, wander) = (b.input("in"), b.input("envelope"), b.input("weather"));
    let vel = b.knob(pct(
        "velocity",
        0.5,
        "How much a harder touch is louder; it always gets brighter.",
    ));
    let hit = parts::touch(&mut b, vel);
    let chop = b.instance1("rhythm", &rhythm(), &[]);
    let gain = b.mul(env, hit);
    let gain = b.mul(gain, chop);
    let gain = b.scale(gain, 0.4);
    let x = b.mul(x, gain);
    let at = b.instance1("place", &parts::place(), &[]);
    let at = b.add(at, wander);
    let edge = b.konst(0.85);
    let back = b.konst(-0.85);
    let at = b.clamp(at, back, edge);
    let out = b.instance("pan", &parts::pan(), &[x, at]);
    b.output("left", out[0]);
    b.output("right", out[1]);
    b.build()
}

/// Random steps locked to the song open and close the voice. Every voice has
/// its own pattern, and it is the same each time the song plays.
fn rhythm() -> Arc<Patch> {
    let mut b = P::new("rhythm");
    let depth = b.knob(pct(
        "rhythm",
        0.0,
        "Chops the sound into a broken pattern in time with the song.",
    ));
    let every = b.knob(choice(
        "rhythm every",
        1,
        &["1/8", "1/16", "1/16 triplet", "1/32", "1/4"],
        "Length of a step.",
    ));
    let density = b.knob(pct("density", 0.5, "How many of the steps sound."));
    let beats = pick(&mut b, every, &[0.5, 0.25, 1.0 / 6.0, 0.125, 1.0]);
    let (song, steps) = (b.beat(), b.konst(5.0));
    // Each voice reads another stretch of the random sequence.
    let dice = b.voice_random();
    let shift = b.scale(dice, 64.0);
    let shift = b.floor(shift);
    let snap = b.konst(0.0);
    let roll = b.kernel(
        "dice",
        "lfo",
        Config::default(),
        &[
            ("beats", song),
            ("cycle", beats),
            ("shape", steps),
            ("phase", shift),
            ("smooth", snap),
        ],
    );
    let miss = b.sub_from_one(density);
    let open = b.gt(roll.out("unipolar"), miss);
    let (up, down) = (b.konst(0.003), b.konst(0.03));
    let soft = b.kernel(
        "soft edges",
        "slew",
        Config::default(),
        &[("in", open), ("up", up), ("down", down)],
    );
    let one = b.konst(1.0);
    let out = b.mix(one, soft.first(), depth);
    b.output("gain", out);
    b.build()
}

fn space() -> Arc<Patch> {
    let mut b = P::new("space");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct("space", 0.3, "How much room there is around it."));
    let size = b.knob(pct("size", 0.6, "From a tank to a cathedral."));
    let grow = b.scale(size, 3.6);
    let decay = b.exp2(grow);
    let (motion, low) = (b.konst(0.7), b.konst(120.0));
    let mix = b.scale(amount, 0.75);
    let h = b.kernel(
        "room",
        "hall",
        Config::default(),
        &[
            ("left", l),
            ("right", r),
            ("size", size),
            ("decay", decay),
            ("motion", motion),
            ("low cut", low),
            ("mix", mix),
        ],
    );
    b.output("left", h.out("left"));
    b.output("right", h.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    vec![
        Preset::new(
            "harbour",
            &["drone", "deep", "slow"],
            &[
                ("tangle", 0.35),
                ("feedback", 0.2),
                ("ratio", 1.003),
                ("sub", 0.45),
                ("chaos", 0.35),
                ("speed", 0.12),
                ("turbulence", 0.7),
                ("comb", 0.35),
                ("comb tune", 0.0),
                ("cutoff", 1800.0),
                ("attack", 1.5),
                ("sustain", 1.0),
                ("release", 2.5),
                ("space", 0.5),
                ("size", 0.8),
                ("level", 3.0),
            ],
        ),
        Preset::new(
            "rust choir",
            &["drone", "vocal", "eerie"],
            &[
                ("tangle", 0.3),
                ("feedback", 0.35),
                ("ratio", 2.01),
                ("sub", 0.3),
                ("chaos", 0.5),
                ("speed", 0.25),
                ("turbulence", 0.5),
                ("comb", 0.1),
                ("mouth", 0.85),
                ("cutoff", 5000.0),
                ("attack", 0.6),
                ("sustain", 0.95),
                ("release", 1.6),
                ("space", 0.5),
                ("size", 0.7),
                ("level", 0.5),
            ],
        ),
        Preset::new(
            "broken radio",
            &["texture", "noise", "rhythmic"],
            &[
                ("tangle", 0.75),
                ("feedback", 0.7),
                ("ratio", 5.3),
                ("sub", 0.0),
                ("chaos", 0.8),
                ("speed", 14.0),
                ("turbulence", 0.9),
                ("comb", 0.3),
                ("comb tune", 12.0),
                ("cutoff", 7000.0),
                ("rhythm", 1.0),
                ("rhythm every", 1.0),
                ("density", 0.45),
                ("attack", 0.002),
                ("release", 0.2),
                ("space", 0.25),
                ("size", 0.35),
                ("level", -2.0),
            ],
        ),
        Preset::new(
            "ant city",
            &["texture", "clicking", "fast"],
            &[
                ("tangle", 0.55),
                ("feedback", 0.5),
                ("ratio", 7.1),
                ("sub", 0.0),
                ("chaos", 0.7),
                ("speed", 6.0),
                ("turbulence", 1.0),
                ("comb", 0.55),
                ("comb tune", 24.0),
                ("cutoff", 9000.0),
                ("rhythm", 1.0),
                ("rhythm every", 3.0),
                ("density", 0.4),
                ("attack", 0.001),
                ("release", 0.3),
                ("space", 0.35),
                ("size", 0.4),
                ("level", -2.0),
            ],
        ),
        Preset::new(
            "bowed wire",
            &["drone", "string", "metallic"],
            &[
                ("tangle", 0.2),
                ("feedback", 0.45),
                ("ratio", 1.0),
                ("sub", 0.1),
                ("chaos", 0.2),
                ("speed", 0.6),
                ("turbulence", 0.4),
                ("comb", 0.9),
                ("comb tune", 0.0),
                ("cutoff", 6500.0),
                ("attack", 0.4),
                ("sustain", 1.0),
                ("release", 1.4),
                ("space", 0.4),
                ("size", 0.6),
                ("vibrato", 0.15),
                ("level", -0.5),
            ],
        ),
        Preset::new(
            "furnace",
            &["bass", "roaring", "heavy"],
            &[
                ("tangle", 0.6),
                ("feedback", 0.6),
                ("ratio", 0.5),
                ("sub", 0.8),
                ("chaos", 0.3),
                ("speed", 2.0),
                ("turbulence", 0.7),
                ("comb", 0.15),
                ("comb tune", -12.0),
                ("cutoff", 1400.0),
                ("resonance", 0.3),
                ("attack", 0.004),
                ("sustain", 1.0),
                ("release", 0.15),
                ("space", 0.08),
                ("size", 0.3),
                ("spread", 0.1),
                ("level", 6.0),
            ],
        )
        .voice(VoiceMode::mono(0.05, true)),
        Preset::new(
            "clockwork moth",
            &["rhythmic", "pluck", "odd"],
            &[
                ("tangle", 0.4),
                ("feedback", 0.15),
                ("ratio", 3.03),
                ("sub", 0.2),
                ("chaos", 0.45),
                ("speed", 3.0),
                ("turbulence", 0.6),
                ("comb", 0.6),
                ("comb tune", 12.0),
                ("cutoff", 4500.0),
                ("rhythm", 0.9),
                ("rhythm every", 1.0),
                ("density", 0.6),
                ("attack", 0.002),
                ("decay", 1.5),
                ("sustain", 0.7),
                ("release", 0.4),
                ("space", 0.35),
                ("size", 0.5),
                ("level", -2.5),
            ],
        ),
        Preset::new(
            "storm glass",
            &["texture", "chaotic", "loud"],
            &[
                ("tangle", 0.9),
                ("feedback", 0.85),
                ("ratio", 2.7),
                ("sub", 0.1),
                ("chaos", 1.0),
                ("speed", 40.0),
                ("turbulence", 1.0),
                ("comb", 0.2),
                ("cutoff", 9000.0),
                ("attack", 0.2),
                ("sustain", 1.0),
                ("release", 1.0),
                ("space", 0.45),
                ("size", 0.7),
                ("level", -1.5),
            ],
        ),
        Preset::new(
            "struck pipe",
            &["pluck", "metallic", "tuned"],
            &[
                ("tangle", 0.28),
                ("feedback", 0.1),
                ("ratio", 2.76),
                ("sub", 0.35),
                ("chaos", 0.08),
                ("speed", 0.4),
                ("comb", 0.8),
                ("comb tune", 12.0),
                ("cutoff", 5500.0),
                ("attack", 0.001),
                ("decay", 1.2),
                ("sustain", 0.0),
                ("release", 0.9),
                ("space", 0.4),
                ("size", 0.55),
                ("level", -3.5),
            ],
        ),
        Preset::new(
            "night insects",
            &["texture", "high", "ambient"],
            &[
                ("tangle", 0.5),
                ("feedback", 0.3),
                ("ratio", 8.6),
                ("sub", 0.0),
                ("chaos", 0.6),
                ("speed", 9.0),
                ("turbulence", 0.85),
                ("comb", 0.4),
                ("comb tune", 36.0),
                ("mouth", 0.3),
                ("cutoff", 12000.0),
                ("rhythm", 0.7),
                ("rhythm every", 2.0),
                ("density", 0.35),
                ("attack", 0.4),
                ("release", 2.0),
                ("space", 0.6),
                ("size", 0.8),
                ("spread", 1.0),
                ("level", 3.5),
            ],
        ),
        Preset::new(
            "talking pipe",
            &["lead", "vocal", "strange"],
            &[
                ("tangle", 0.32),
                ("feedback", 0.4),
                ("ratio", 1.0),
                ("sub", 0.2),
                ("chaos", 0.4),
                ("speed", 1.4),
                ("turbulence", 0.3),
                ("comb", 0.1),
                ("mouth", 0.9),
                ("cutoff", 7000.0),
                ("attack", 0.02),
                ("sustain", 0.9),
                ("release", 0.25),
                ("space", 0.25),
                ("size", 0.4),
                ("vibrato", 0.2),
                ("level", 7.0),
            ],
        )
        .voice(VoiceMode::mono(0.07, true)),
        Preset::new(
            "tide pool",
            &["pad", "evolving", "gentle"],
            &[
                ("tangle", 0.16),
                ("feedback", 0.08),
                ("ratio", 2.0),
                ("sub", 0.4),
                ("chaos", 0.3),
                ("speed", 0.3),
                ("turbulence", 0.5),
                ("comb", 0.25),
                ("comb tune", 7.0),
                ("cutoff", 2600.0),
                ("attack", 1.0),
                ("sustain", 0.9),
                ("release", 2.4),
                ("space", 0.6),
                ("size", 0.8),
                ("spread", 0.8),
                ("level", 0.0),
            ],
        ),
    ]
}
