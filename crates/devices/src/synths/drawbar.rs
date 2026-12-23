//! drawbar: nine sines per key, a percussion, the click of dirty contacts,
//! and a rotating speaker. Every sine is there to be rewired.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Patch, Sig, View, VoiceMode};

use super::parts::{self, P, choice, is, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef {
    id: "drawbar",
    build,
    presets,
};

/// Name, family (which phase it is geared to), multiple of that phase, what
/// it adds.
const BARS: [(&str, usize, f32, f32, &str); 9] = [
    ("16'", 0, 1.0, 8.0, "one octave below: weight"),
    ("5⅓'", 1, 1.0, 8.0, "a fifth above: the growl of gospel"),
    ("8'", 0, 2.0, 8.0, "the note itself"),
    ("4'", 0, 4.0, 0.0, "one octave up: clarity"),
    (
        "2⅔'",
        1,
        2.0,
        0.0,
        "an octave and a fifth up: a nasal colour",
    ),
    ("2'", 0, 8.0, 0.0, "two octaves up: brightness"),
    (
        "1⅗'",
        2,
        4.0,
        0.0,
        "two octaves and a third up: a reedy tang",
    ),
    ("1⅓'", 1, 4.0, 0.0, "two octaves and a fifth up: a whistle"),
    ("1'", 0, 16.0, 0.0, "three octaves up: sparkle"),
];
/// Speeds of the three gear families against the played note. Fifths and
/// thirds are tempered, as the gears of the real thing are: slow beating.
const GEARS: [(&str, f32); 3] = [
    ("octaves", 0.5),
    ("fifths", 1.498_307),
    ("thirds", 1.259_921),
];

fn build() -> Arc<Patch> {
    let mut b = P::new("drawbar");
    b.meta(
        "keys",
        "Tonewheel organ with percussion, key click and a rotating speaker.",
        0.09,
    );
    b.voice_mode(VoiceMode::poly(10));

    let note = b.voice_note();
    let hz = b.instance1("pitch", &parts::to_hz(), &[note]);
    let wheels = b.instance("tonewheels", &tonewheels(), &[hz]);
    let bars = b.instance1("drawbars", &drawbars(), &wheels);
    let strike = b.instance1("percussion", &percussion(), &[wheels[3], wheels[4]]);
    let click = b.instance1("key click", &click(), &[hz]);
    let voice = b.instance1("key", &key(), &[bars, strike, click]);
    let all = b.voice_sum(voice);
    let all = b.label(all, "all keys");
    let scanned = b.instance("scanner", &scanner(), &[all]);
    let spun = b.instance("rotary", &rotary(), &scanned);
    let out = b.instance("output", &parts::output(), &spun);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section(
        "Drawbars",
        View::Knobs,
        &BARS.map(|x| x.0),
        Some("drawbars"),
    );
    b.section(
        "Percussion",
        View::Knobs,
        &["percussion", "percussion level", "percussion decay"],
        Some("percussion/fall"),
    );
    b.section(
        "Keys",
        View::Knobs,
        &["click", "attack", "release"],
        Some("key/contact"),
    );
    b.section("Scanner", View::Knobs, &["scanner"], Some("scanner/line"));
    b.section(
        "Rotary",
        View::Scope,
        &["fast", "drive", "horn", "distance", "level"],
        Some("rotary/cabinet"),
    );
    b.build()
}

/// Three shafts turn, nine wheels are geared to them.
fn tonewheels() -> Arc<Patch> {
    let mut b = P::new("tonewheels");
    let hz = b.input("hz");
    let phasor = parts::phasor();
    let shafts: Vec<(Sig, Sig)> = GEARS
        .iter()
        .map(|(name, speed)| {
            let f = b.scale(hz, *speed);
            (b.instance1(name, &phasor, &[f]), f)
        })
        .collect();
    let wheel = wheel();
    for (name, gear, teeth, _, _) in BARS {
        let (phase, f) = shafts[gear];
        let teeth = b.konst(teeth);
        let y = b.instance1(name, &wheel, &[phase, f, teeth]);
        b.output(name, y);
    }
    b.build()
}

/// One sine. There are no wheels above 6 kHz: higher ones fold back an
/// octave, which is why the top of an organ never gets shrill.
fn wheel() -> Arc<Patch> {
    let mut b = P::new("wheel");
    let (phase, hz, teeth) = (b.input("shaft"), b.input("shaft hz"), b.input("teeth"));
    let f = b.mul(hz, teeth);
    let (top, higher) = (b.konst(6000.0), b.konst(12_000.0));
    let (half, one) = (b.konst(0.5), b.konst(1.0));
    let a = b.gt(f, top);
    let c = b.gt(f, higher);
    let fold = b.select(a, half, one);
    let again = b.select(c, half, one);
    let teeth = b.mul(teeth, fold);
    let teeth = b.mul(teeth, again);
    let turn = b.mul(phase, teeth);
    let y = b.sin2pi(turn);
    b.output("sine", y);
    b.build()
}

/// Nine levels in steps of 3 dB, 0 is silent.
fn drawbars() -> Arc<Patch> {
    let mut b = P::new("drawbars");
    let wheels: Vec<Sig> = BARS.iter().map(|x| b.input(x.0)).collect();
    let mut mix = Vec::new();
    for ((name, _, _, start, what), x) in BARS.iter().zip(wheels) {
        let bar = b.knob(
            innards_engine::ParamSpec::new(name, *start, 0.0, 8.0)
                .steps()
                .doc(&format!("Pull it out for {what}.")),
        );
        let steps = b.offset(bar, -8.0);
        let gain = b.scale(steps, 0.5);
        let gain = b.exp2(gain);
        let half = b.konst(0.5);
        let out = b.gt(bar, half);
        let gain = b.mul(gain, out);
        mix.push(b.mul(x, gain));
    }
    let y = b.sum(&mix);
    b.output("out", y);
    b.build()
}

/// A second or third harmonic that pings at the start of a note.
fn percussion() -> Arc<Patch> {
    let mut b = P::new("percussion");
    let (second, third) = (b.input("second"), b.input("third"));
    let which = b.knob(choice(
        "percussion",
        0,
        &["off", "second", "third"],
        "A harmonic that pings when a key goes down.",
    ));
    let level = b.knob(pct(
        "percussion level",
        0.6,
        "How loud the ping is; a harder touch adds to it.",
    ));
    let decay = b.knob(secs(
        "percussion decay",
        0.35,
        0.08,
        2.0,
        "How long the ping lasts.",
    ));
    let (s, t) = (is(&mut b, which, 1), is(&mut b, which, 2));
    let (s, t) = (b.mul(second, s), b.mul(third, t));
    let x = b.add(s, t);
    let (trig, vel) = (b.voice_trigger(), b.voice_velocity());
    let env = b.kernel(
        "fall",
        "ahd",
        Config::default(),
        &[("trig", trig), ("decay", decay), ("level", vel)],
    );
    let gain = b.mul(env.first(), level);
    let gain = b.scale(gain, 1.7);
    let y = b.mul(x, gain);
    b.output("out", y);
    b.build()
}

/// The spark of nine contacts closing.
fn click() -> Arc<Patch> {
    let mut b = P::new("key click");
    let hz = b.input("hz");
    let amount = b.knob(pct(
        "click",
        0.3,
        "Dirt on the key contacts: a tick at the start of every note.",
    ));
    let (trig, vel) = (b.voice_trigger(), b.voice_velocity());
    let tone = b.scale(hz, 5.0);
    let (lo, hi) = (b.konst(1200.0), b.konst(4500.0));
    let tone = b.clamp(tone, lo, hi);
    let (length, noise) = (b.konst(0.009), b.konst(0.55));
    let level = b.mul(amount, vel);
    let c = b.kernel(
        "spark",
        "click",
        Config::default(),
        &[
            ("trig", trig),
            ("level", level),
            ("tone", tone),
            ("length", length),
            ("noise", noise),
        ],
    );
    let y = b.scale(c.first(), 1.6);
    b.output("out", y);
    b.build()
}

fn key() -> Arc<Patch> {
    let mut b = P::new("key");
    let (bars, strike, click) = (b.input("drawbars"), b.input("percussion"), b.input("click"));
    let attack = b.knob(parts::attack(
        "attack",
        0.003,
        "How fast the contact closes; long values swell like a pipe organ.",
    ));
    let release = b.knob(secs(
        "release",
        0.012,
        0.005,
        5.0,
        "How fast it opens again.",
    ));
    let (gate, trig) = (b.voice_gate(), b.voice_trigger());
    let full = b.konst(1.0);
    let env = b.kernel(
        "contact",
        "adsr",
        Config::default(),
        &[
            ("gate", gate),
            ("trig", trig),
            ("attack", attack),
            ("sustain", full),
            ("release", release),
        ],
    );
    let tones = b.add(bars, strike);
    let tones = b.mul(tones, env.first());
    let y = b.add(tones, click);
    let y = b.scale(y, 0.085);
    b.output("out", y);
    b.build()
}

/// Delay line vibrato mixed with the straight tone.
fn scanner() -> Arc<Patch> {
    let mut b = P::new("scanner");
    let x = b.input("in");
    let amount = b.knob(pct(
        "scanner",
        0.35,
        "Vibrato and chorus of the organ itself, before the speaker.",
    ));
    let (rate, voices, delay, low, spread) = (
        b.konst(6.9),
        b.konst(1.0),
        b.konst(2.0),
        b.konst(20.0),
        b.konst(0.0),
    );
    let depth = b.scale(amount, 0.5);
    let mix = b.scale(amount, 0.6);
    let c = b.kernel(
        "line",
        "chorus",
        Config::default(),
        &[
            ("left", x),
            ("right", x),
            ("rate", rate),
            ("depth", depth),
            ("delay", delay),
            ("voices", voices),
            ("low cut", low),
            ("spread", spread),
            ("mix", mix),
        ],
    );
    b.output("left", c.out("left"));
    b.output("right", c.out("right"));
    b.build()
}

fn rotary() -> Arc<Patch> {
    let mut b = P::new("rotary");
    let (l, r) = (b.input("left"), b.input("right"));
    let fast = b.knob(
        innards_engine::ParamSpec::switch("fast", false)
            .doc("Spins the speaker up; the mod wheel does it too."),
    );
    let drive = b.knob(pct("drive", 0.25, "Tube amplifier: clean to a bark."));
    let horn = b.knob(pct(
        "horn",
        0.5,
        "Balance from the bass drum to the treble horn.",
    ));
    let distance = b.knob(pct(
        "distance",
        0.4,
        "How far away the microphones stand: near is choppy, far is smooth.",
    ));
    let wheel = b.mod_wheel();
    let speed = b.max(fast, wheel);
    let c = b.kernel(
        "cabinet",
        "rotary",
        Config::default(),
        &[
            ("left", l),
            ("right", r),
            ("speed", speed),
            ("drive", drive),
            ("horn", horn),
            ("distance", distance),
        ],
    );
    b.output("left", c.out("left"));
    b.output("right", c.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    vec![
        Preset::new(
            "sunday",
            &["organ", "gospel", "full"],
            &[
                ("16'", 8.0),
                ("5⅓'", 8.0),
                ("8'", 8.0),
                ("4'", 6.0),
                ("2⅔'", 0.0),
                ("2'", 0.0),
                ("1⅗'", 0.0),
                ("1⅓'", 0.0),
                ("1'", 6.0),
                ("scanner", 0.4),
                ("drive", 0.3),
                ("fast", 1.0),
                ("level", -1.0),
            ],
        ),
        Preset::new(
            "jazz corner",
            &["organ", "jazz", "percussion"],
            &[
                ("16'", 8.0),
                ("5⅓'", 8.0),
                ("8'", 8.0),
                ("4'", 0.0),
                ("percussion", 2.0),
                ("percussion level", 0.7),
                ("percussion decay", 0.3),
                ("click", 0.45),
                ("scanner", 0.5),
                ("drive", 0.2),
                ("level", 0.5),
            ],
        ),
        Preset::new(
            "late candle",
            &["organ", "ballad", "mellow"],
            &[
                ("16'", 6.0),
                ("5⅓'", 8.0),
                ("8'", 8.0),
                ("4'", 6.0),
                ("2⅔'", 0.0),
                ("2'", 0.0),
                ("1⅗'", 0.0),
                ("1⅓'", 0.0),
                ("1'", 0.0),
                ("percussion", 1.0),
                ("percussion level", 0.4),
                ("percussion decay", 0.6),
                ("scanner", 0.45),
                ("drive", 0.15),
                ("level", 1.5),
            ],
        ),
        Preset::new(
            "full pull",
            &["organ", "rock", "everything"],
            &[
                ("16'", 8.0),
                ("5⅓'", 8.0),
                ("8'", 8.0),
                ("4'", 8.0),
                ("2⅔'", 8.0),
                ("2'", 8.0),
                ("1⅗'", 8.0),
                ("1⅓'", 8.0),
                ("1'", 8.0),
                ("click", 0.4),
                ("drive", 0.65),
                ("fast", 1.0),
                ("scanner", 0.2),
                ("level", -4.0),
            ],
        ),
        Preset::new(
            "growler",
            &["organ", "rock", "dirty"],
            &[
                ("16'", 8.0),
                ("5⅓'", 8.0),
                ("8'", 8.0),
                ("4'", 3.0),
                ("2⅔'", 2.0),
                ("drive", 0.95),
                ("click", 0.5),
                ("horn", 0.6),
                ("distance", 0.2),
                ("scanner", 0.3),
                ("level", 2.0),
            ],
        ),
        Preset::new(
            "house stab",
            &["organ", "house", "short"],
            &[
                ("16'", 8.0),
                ("5⅓'", 0.0),
                ("8'", 8.0),
                ("4'", 5.0),
                ("2⅔'", 0.0),
                ("2'", 4.0),
                ("percussion", 2.0),
                ("percussion level", 0.9),
                ("percussion decay", 0.18),
                ("click", 0.5),
                ("release", 0.03),
                ("scanner", 0.25),
                ("drive", 0.35),
                ("distance", 0.7),
                ("level", 0.0),
            ],
        ),
        Preset::new(
            "deep organ",
            &["bass", "organ", "round"],
            &[
                ("16'", 8.0),
                ("5⅓'", 0.0),
                ("8'", 6.0),
                ("4'", 2.0),
                ("2⅔'", 1.0),
                ("percussion", 1.0),
                ("percussion level", 0.5),
                ("percussion decay", 0.2),
                ("click", 0.35),
                ("scanner", 0.1),
                ("drive", 0.3),
                ("distance", 0.8),
                ("level", 10.5),
            ],
        )
        .voice(VoiceMode::mono(0.0, false)),
        Preset::new(
            "little chapel",
            &["organ", "soft", "pipe"],
            &[
                ("16'", 3.0),
                ("5⅓'", 0.0),
                ("8'", 8.0),
                ("4'", 5.0),
                ("2⅔'", 0.0),
                ("2'", 4.0),
                ("1'", 1.0),
                ("click", 0.0),
                ("attack", 0.06),
                ("release", 0.25),
                ("scanner", 0.15),
                ("drive", 0.05),
                ("distance", 1.0),
                ("level", 4.0),
            ],
        ),
        Preset::new(
            "flute stop",
            &["organ", "gentle", "pure"],
            &[
                ("16'", 0.0),
                ("5⅓'", 0.0),
                ("8'", 8.0),
                ("4'", 3.0),
                ("click", 0.05),
                ("attack", 0.03),
                ("release", 0.12),
                ("scanner", 0.6),
                ("drive", 0.05),
                ("distance", 0.8),
                ("level", 8.0),
            ],
        ),
        Preset::new(
            "squabble",
            &["organ", "bright", "vintage"],
            &[
                ("16'", 8.0),
                ("5⅓'", 8.0),
                ("8'", 6.0),
                ("4'", 0.0),
                ("2⅔'", 0.0),
                ("2'", 0.0),
                ("1⅗'", 0.0),
                ("1⅓'", 6.0),
                ("1'", 8.0),
                ("percussion", 0.0),
                ("click", 0.35),
                ("fast", 1.0),
                ("drive", 0.35),
                ("scanner", 0.35),
                ("level", -1.0),
            ],
        ),
        Preset::new(
            "theatre ghost",
            &["organ", "eerie", "tremolo"],
            &[
                ("16'", 5.0),
                ("5⅓'", 0.0),
                ("8'", 8.0),
                ("4'", 0.0),
                ("2⅔'", 6.0),
                ("2'", 0.0),
                ("1⅗'", 5.0),
                ("1⅓'", 0.0),
                ("1'", 3.0),
                ("attack", 0.12),
                ("release", 0.6),
                ("click", 0.0),
                ("fast", 1.0),
                ("distance", 0.6),
                ("scanner", 0.7),
                ("drive", 0.1),
                ("level", 5.0),
            ],
        ),
        Preset::new(
            "slow tide",
            &["pad", "ambient", "swell"],
            &[
                ("16'", 6.0),
                ("5⅓'", 4.0),
                ("8'", 8.0),
                ("4'", 4.0),
                ("2⅔'", 2.0),
                ("2'", 3.0),
                ("attack", 1.2),
                ("release", 2.2),
                ("click", 0.0),
                ("scanner", 0.5),
                ("drive", 0.15),
                ("distance", 0.9),
                ("level", 6.0),
            ],
        ),
    ]
}
