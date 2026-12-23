//! chip: the sound of early consoles. Crude waves, made musical by moving
//! them quickly: arpeggios for chords, pitch slides for drums, steps for
//! volume.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, Sig, Unit, View, VoiceMode};

use super::parts::{self, More, P, cents, choice, hz, is, pct, pick, secs, semis};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef {
    id: "chip",
    build,
    presets,
};

/// Name and the notes of one round.
const ARPS: [(&str, [f32; 4]); 9] = [
    ("off", [0.0, 0.0, 0.0, 0.0]),
    ("octave", [0.0, 12.0, 0.0, 12.0]),
    ("fifth", [0.0, 7.0, 12.0, 7.0]),
    ("major", [0.0, 4.0, 7.0, 12.0]),
    ("minor", [0.0, 3.0, 7.0, 12.0]),
    ("fourth", [0.0, 5.0, 7.0, 12.0]),
    ("major 7", [0.0, 4.0, 7.0, 11.0]),
    ("minor 7", [0.0, 3.0, 7.0, 10.0]),
    ("two octaves", [0.0, 12.0, 24.0, 12.0]),
];
const WAVES: [&str; 6] = [
    "pulse 12%",
    "pulse 25%",
    "square",
    "moving",
    "triangle",
    "noise",
];

fn build() -> Arc<Patch> {
    let mut b = P::new("chip");
    b.meta(
        "synth",
        "Early console sounds: pulses, stepped triangle, pitched noise, fast arpeggios.",
        0.42,
    );
    b.voice_mode(VoiceMode::poly(6));

    let note = b.voice_note();
    let bend = b.instance1("vibrato", &parts::vibrato(0.0), &[]);
    let run = b.instance1("arpeggio", &arpeggio(), &[]);
    let slide = b.instance1("slide", &slide(), &[]);
    let pitch = b.sum(&[note, bend, run, slide]);
    let pitch = b.label(pitch, "pitch");
    let first = b.instance1("channel 1", &channel(), &[pitch]);
    let second = b.instance1("channel 2", &second(), &[pitch]);
    let env = b.instance1("volume", &volume(), &[]);
    let amp = b.instance("amp", &amp(), &[first, second, env]);
    let (l, r) = parts::collect(&mut b, amp[0], amp[1]);
    let old = b.instance("converter", &converter(), &[l, r]);
    let echoed = b.instance("echo", &echo(), &old);
    let out = b.instance("output", &parts::output(), &echoed);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section(
        "Channel 1",
        View::Scope,
        &["wave", "vibrato"],
        Some("channel 1"),
    );
    b.section(
        "Channel 2",
        View::Scope,
        &["second", "second tune", "detune"],
        Some("channel 2/pulse"),
    );
    b.section(
        "Arpeggio",
        View::Knobs,
        &["arpeggio", "arpeggio speed"],
        Some("arpeggio"),
    );
    b.section(
        "Slide",
        View::Knobs,
        &["slide", "slide time"],
        Some("slide/fall"),
    );
    b.section(
        "Volume",
        View::Envelope,
        &["attack", "decay", "sustain", "release", "steps", "velocity"],
        Some("volume/envelope/shape"),
    );
    b.section(
        "Output",
        View::Knobs,
        &["crush", "spread", "echo", "level"],
        None,
    );
    b.build()
}

/// Four notes played round and round, faster than a hand could.
fn arpeggio() -> Arc<Patch> {
    let mut b = P::new("arpeggio");
    let names = ARPS.map(|a| a.0);
    let which = b.knob(choice(
        "arpeggio",
        0,
        &names,
        "Plays a chord on one channel by racing through its notes.",
    ));
    let speed = b.knob(hz(
        "arpeggio speed",
        30.0,
        2.0,
        60.0,
        "Notes per second: a melody, a shimmer, a buzz.",
    ));
    let trig = b.voice_trigger();
    let round = b.scale(speed, 0.25);
    let clock = b.kernel(
        "round",
        "lfo",
        Config::default(),
        &[("hz", round), ("trig", trig)],
    );
    let step = b.scale(clock.out("phase"), 4.0);
    let step = b.floor(step);
    let step = b.label(step, "step");
    let mut out = b.konst(0.0);
    for k in 1..4 {
        let note = pick(&mut b, which, &ARPS.map(|a| a.1[k]));
        let here = is(&mut b, step, k);
        let x = b.mul(note, here);
        out = b.add(out, x);
    }
    b.output("semitones", out);
    b.build()
}

/// Starts the note somewhere else and falls (or rises) into place.
fn slide() -> Arc<Patch> {
    let mut b = P::new("slide");
    let far = b.knob(
        ParamSpec::new("slide", 0.0, -48.0, 48.0)
            .unit(Unit::Semitones)
            .doc("Starts every note this far away and races into place: zaps, jumps, drums."),
    );
    let time = b.knob(secs(
        "slide time",
        0.08,
        0.01,
        2.0,
        "How long the race takes.",
    ));
    let trig = b.voice_trigger();
    let none = b.konst(0.0);
    let env = b.kernel(
        "fall",
        "ahd",
        Config::default(),
        &[("trig", trig), ("attack", none), ("decay", time)],
    );
    let out = b.mul(env.first(), far);
    b.output("semitones", out);
    b.build()
}

/// One channel with every wave the hardware had.
fn channel() -> Arc<Patch> {
    let mut b = P::new("channel 1");
    let note = b.input("note");
    let wave = b.knob(choice("wave", 1, &WAVES, "Thin to hollow pulses, one that keeps moving, a rough triangle, or noise that follows the keys."));
    let hz = b.instance1("hz", &parts::to_hz(), &[note]);
    let pulse_on: Vec<Sig> = (0..4).map(|k| is(&mut b, wave, k)).collect();
    let is_pulse = b.sum(&pulse_on);

    let width = pick(&mut b, wave, &[0.125, 0.25, 0.5, 0.3]);
    let (slow, up) = (b.konst(1.1), b.konst(1.0));
    let trig = b.voice_trigger();
    let sway = b.kernel(
        "sway",
        "lfo",
        Config::default(),
        &[("hz", slow), ("shape", up), ("trig", trig)],
    );
    let sway = b.mul(sway.first(), pulse_on[3]);
    let sway = b.scale(sway, 0.19);
    let width = b.add(width, sway);
    let (three, still) = (b.konst(3.0), b.konst(0.0));
    let pulse = b.kernel(
        "pulse",
        "osc",
        Config::default(),
        &[
            ("hz", hz),
            ("shape", three),
            ("width", width),
            ("drift", still),
        ],
    );
    let pulse = b.mul(pulse.first(), is_pulse);

    // Sixteen levels up, sixteen down.
    let tri_on = is(&mut b, wave, 4);
    let tri = b.kernel("stepped triangle", "wavetable", stairs(), &[("hz", hz)]);
    let tri = b.mul(tri.first(), tri_on);
    let tri = b.scale(tri, 1.25);

    // Noise held for a moment: the shorter, the higher.
    let noise_on = is(&mut b, wave, 5);
    let rate = b.scale(hz, 16.0);
    let top = b.konst(20_000.0);
    let rate = b.min(rate, top);
    let clock = b.instance1("noise clock", &parts::phasor(), &[rate]);
    let white = b.kernel("white", "noise", Config::default(), &[]);
    let held = b.kernel(
        "held noise",
        "s&h",
        Config::default(),
        &[("in", white.out("white")), ("trig", clock)],
    );
    let noise = b.mul(held.first(), noise_on);
    let out = b.sum(&[pulse, tri, noise]);
    b.output("out", out);
    b.build()
}

/// A triangle drawn with 32 steps, as a 4-bit converter plays it.
fn stairs() -> Config {
    let mut points = Vec::new();
    for k in 0..32 {
        let level = if k < 16 { k } else { 31 - k };
        let y = level as f32 / 7.5 - 1.0;
        points.push([k as f32 / 32.0, y]);
        points.push([(k as f32 + 0.98) / 32.0, y]);
    }
    Config {
        points,
        ..Default::default()
    }
}

fn second() -> Arc<Patch> {
    let mut b = P::new("channel 2");
    let note = b.input("note");
    let level = b.knob(pct("second", 0.0, "Loudness of a second pulse channel."));
    let tune = b.knob(semis(
        "second tune",
        0.0,
        -24.0,
        24.0,
        "Pitch of the second channel against the first.",
    ));
    let detune = b.knob(cents(
        "detune",
        10.0,
        -50.0,
        50.0,
        "Slightly off is fat, further off is a broken arcade.",
    ));
    let detune = b.scale(detune, 0.01);
    let note = b.sum(&[note, tune, detune]);
    let hz = b.instance1("hz", &parts::to_hz(), &[note]);
    let (three, still, width) = (b.konst(3.0), b.konst(0.0), b.konst(0.25));
    let pulse = b.kernel(
        "pulse",
        "osc",
        Config::default(),
        &[
            ("hz", hz),
            ("shape", three),
            ("width", width),
            ("drift", still),
        ],
    );
    let out = b.mul(pulse.first(), level);
    b.output("out", out);
    b.build()
}

/// The envelope, optionally climbing down a sixteen-step ladder.
fn volume() -> Arc<Patch> {
    let mut b = P::new("volume");
    let env = b.instance1(
        "envelope",
        &parts::envelope(
            "envelope",
            "the volume",
            ["attack", "decay", "sustain", "release"],
            [0.001, 0.4, 0.6, 0.06],
        ),
        &[],
    );
    let steps = b.knob(
        ParamSpec::switch("steps", true)
            .doc("Moves the volume in sixteen coarse steps, as the hardware did."),
    );
    let x = b.scale(env, 15.0);
    let x = b.offset(x, 0.5);
    let x = b.floor(x);
    let coarse = b.scale(x, 1.0 / 15.0);
    let out = b.select(steps, coarse, env);
    b.output("level", out);
    b.build()
}

/// Channel 1 leans to one side, channel 2 to the other.
fn amp() -> Arc<Patch> {
    let mut b = P::new("amp");
    let (first, second, env) = (
        b.input("channel 1"),
        b.input("channel 2"),
        b.input("volume"),
    );
    let vel = b.knob(pct("velocity", 0.4, "How much a harder touch is louder."));
    let hit = parts::touch(&mut b, vel);
    let gain = b.mul(env, hit);
    let gain = b.scale(gain, 0.55);
    let spread = b.knob(pct(
        "spread",
        0.35,
        "Pushes the two channels to opposite sides.",
    ));
    let (unison, fixed) = (b.voice_unison(), b.konst(0.6));
    let side = b.add(unison, fixed);
    let side = b.mul(side, spread);
    let other = b.scale(side, -1.0);
    let pan = parts::pan();
    let a = b.instance("place 1", &pan, &[first, side]);
    let c = b.instance("place 2", &pan, &[second, other]);
    let (l, r) = (b.add(a[0], c[0]), b.add(a[1], c[1]));
    let (l, r) = (b.mul(l, gain), b.mul(r, gain));
    b.output("left", l);
    b.output("right", r);
    b.build()
}

fn converter() -> Arc<Patch> {
    let mut b = P::new("converter");
    let (l, r) = (b.input("left"), b.input("right"));
    let crush = b.knob(pct(
        "crush",
        0.0,
        "A worse and worse converter: fewer bits, fewer samples.",
    ));
    let less = b.sub_from_one(crush);
    let bits = b.scale(less, 9.0);
    let bits = b.offset(bits, 3.0);
    let octaves = b.scale(crush, -3.6);
    let rate = b.exp2(octaves);
    let rate = b.scale(rate, 40_000.0);
    let mix = b.scale(crush, 12.0);
    let (lo, hi) = (b.konst(0.0), b.konst(1.0));
    let mix = b.clamp(mix, lo, hi);
    let c = b.kernel(
        "bits",
        "lofi",
        Config::default(),
        &[
            ("left", l),
            ("right", r),
            ("rate", rate),
            ("bits", bits),
            ("mix", mix),
        ],
    );
    b.output("left", c.out("left"));
    b.output("right", c.out("right"));
    b.build()
}

/// A dotted echo in time with the song, the trick that made three channels
/// sound like six.
fn echo() -> Arc<Patch> {
    let mut b = P::new("echo");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct(
        "echo",
        0.15,
        "Repeats in time with the song, three sixteenths apart.",
    ));
    let tempo = b.tempo();
    let beat = b.konst(60.0 * 0.75);
    let time = b.div(beat, tempo);
    let feedback = b.scale(amount, 0.6);
    let mix = b.scale(amount, 0.6);
    let (clean, on) = (b.konst(0.0), b.konst(1.0));
    let e = b.kernel(
        "repeats",
        "echo",
        Config::default(),
        &[
            ("left", l),
            ("right", r),
            ("time l", time),
            ("time r", time),
            ("feedback", feedback),
            ("drive", clean),
            ("wow", clean),
            ("flutter", clean),
            ("digital", on),
            ("mix", mix),
        ],
    );
    b.output("left", e.out("left"));
    b.output("right", e.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    vec![
        Preset::new(
            "player one",
            &["lead", "pulse", "classic"],
            &[
                ("wave", 1.0),
                ("second", 0.45),
                ("detune", 9.0),
                ("vibrato", 0.3),
                ("attack", 0.001),
                ("decay", 0.5),
                ("sustain", 0.7),
                ("release", 0.05),
                ("echo", 0.3),
                ("level", -0.5),
            ],
        ),
        Preset::new(
            "boss door",
            &["lead", "dark", "aggressive"],
            &[
                ("wave", 0.0),
                ("second", 0.8),
                ("second tune", -12.0),
                ("detune", -14.0),
                ("decay", 0.8),
                ("sustain", 0.8),
                ("vibrato", 0.2),
                ("crush", 0.25),
                ("echo", 0.15),
                ("level", 4.0),
            ],
        )
        .voice(VoiceMode::mono(0.03, true)),
        Preset::new(
            "coin shower",
            &["arpeggio", "bright", "happy"],
            &[
                ("wave", 2.0),
                ("arpeggio", 3.0),
                ("arpeggio speed", 30.0),
                ("second", 0.0),
                ("decay", 0.7),
                ("sustain", 0.3),
                ("release", 0.12),
                ("echo", 0.4),
                ("level", 2.5),
            ],
        ),
        Preset::new(
            "minor quest",
            &["arpeggio", "minor", "sad"],
            &[
                ("wave", 1.0),
                ("arpeggio", 4.0),
                ("arpeggio speed", 16.0),
                ("second", 0.3),
                ("second tune", -12.0),
                ("decay", 0.9),
                ("sustain", 0.4),
                ("release", 0.15),
                ("echo", 0.45),
                ("level", -2.0),
            ],
        ),
        Preset::new(
            "triangle floor",
            &["bass", "triangle", "round"],
            &[
                ("wave", 4.0),
                ("decay", 1.0),
                ("sustain", 0.9),
                ("release", 0.04),
                ("steps", 0.0),
                ("echo", 0.0),
                ("spread", 0.0),
                ("velocity", 0.2),
                ("level", 1.0),
            ],
        )
        .voice(VoiceMode::mono(0.0, false)),
        Preset::new(
            "pulse floor",
            &["bass", "pulse", "punchy"],
            &[
                ("wave", 1.0),
                ("second", 0.5),
                ("second tune", -12.0),
                ("detune", 3.0),
                ("slide", 12.0),
                ("slide time", 0.03),
                ("decay", 0.35),
                ("sustain", 0.45),
                ("release", 0.05),
                ("echo", 0.0),
                ("spread", 0.1),
                ("level", 7.0),
            ],
        )
        .voice(VoiceMode::mono(0.0, false)),
        Preset::new(
            "dream level",
            &["pad", "soft", "moving"],
            &[
                ("wave", 3.0),
                ("second", 0.7),
                ("second tune", 12.0),
                ("detune", 13.0),
                ("attack", 0.25),
                ("decay", 1.5),
                ("sustain", 0.8),
                ("release", 0.6),
                ("steps", 0.0),
                ("vibrato", 0.18),
                ("echo", 0.4),
                ("spread", 0.8),
                ("level", -3.0),
            ],
        ),
        Preset::new(
            "zap",
            &["effect", "laser", "falling"],
            &[
                ("wave", 2.0),
                ("slide", 36.0),
                ("slide time", 0.28),
                ("decay", 0.4),
                ("sustain", 0.0),
                ("release", 0.2),
                ("echo", 0.35),
                ("second", 0.0),
                ("level", 2.5),
            ],
        ),
        Preset::new(
            "tin kick",
            &["drum", "kick", "tom"],
            &[
                ("wave", 4.0),
                ("slide", 40.0),
                ("slide time", 0.09),
                ("decay", 0.28),
                ("sustain", 0.0),
                ("release", 0.1),
                ("echo", 0.0),
                ("spread", 0.0),
                ("velocity", 0.6),
                ("steps", 0.0),
                ("level", -2.5),
            ],
        ),
        Preset::new(
            "static snare",
            &["drum", "noise", "snare"],
            &[
                ("wave", 5.0),
                ("slide", 10.0),
                ("slide time", 0.05),
                ("decay", 0.22),
                ("sustain", 0.0),
                ("release", 0.1),
                ("second", 0.0),
                ("echo", 0.08),
                ("level", -8.5),
            ],
        ),
        Preset::new(
            "overworld",
            &["lead", "square", "cheerful"],
            &[
                ("wave", 2.0),
                ("second", 0.5),
                ("second tune", 7.0),
                ("detune", 0.0),
                ("decay", 0.3),
                ("sustain", 0.55),
                ("release", 0.06),
                ("vibrato", 0.15),
                ("echo", 0.25),
                ("spread", 0.6),
                ("level", -0.5),
            ],
        ),
        Preset::new(
            "last battery",
            &["broken", "lofi", "wobbly"],
            &[
                ("wave", 3.0),
                ("second", 0.6),
                ("detune", 38.0),
                ("crush", 0.62),
                ("vibrato", 0.45),
                ("decay", 1.2),
                ("sustain", 0.6),
                ("release", 0.3),
                ("echo", 0.3),
                ("level", -2.0),
            ],
        ),
        Preset::new(
            "rain on the cartridge",
            &["arpeggio", "ambient", "octave"],
            &[
                ("wave", 0.0),
                ("arpeggio", 8.0),
                ("arpeggio speed", 8.0),
                ("second", 0.35),
                ("second tune", 12.0),
                ("attack", 0.01),
                ("decay", 1.5),
                ("sustain", 0.3),
                ("release", 0.9),
                ("steps", 0.0),
                ("echo", 0.7),
                ("spread", 0.8),
                ("level", 1.5),
            ],
        ),
    ]
}
