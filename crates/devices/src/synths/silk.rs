//! silk: a string machine. All octaves of a key come from one clock and never
//! drift apart; the life is in the ensemble behind them.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Patch, Sig, View, VoiceMode};

use super::parts::{self, P, hz, mode, pct};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef {
    id: "silk",
    build,
    presets,
};

fn build() -> Arc<Patch> {
    let mut b = P::new("silk");
    b.meta(
        "synth",
        "String machine: slow, shimmering chords through an ensemble and a phaser.",
        0.62,
    );
    b.voice_mode(VoiceMode::poly(12));

    let note = b.voice_note();
    let bend = b.instance1("vibrato", &parts::vibrato(0.0), &[]);
    let pitch = b.add(note, bend);
    let pitch = b.label(pitch, "pitch");
    let clock = b.instance1("master clock", &parts::to_hz(), &[pitch]);
    let ranks = b.instance("dividers", &dividers(), &[clock]);
    let env = b.instance1(
        "amp envelope",
        &parts::envelope(
            "amp envelope",
            "the strings",
            ["attack", "decay", "sustain", "release"],
            [0.35, 1.5, 0.9, 0.9],
        ),
        &[],
    );
    let keyed = b.instance("keys", &keys(), &[ranks[0], ranks[1], ranks[2], env]);
    // As in the original, all keys share one set of filters.
    let sums: Vec<Sig> = ["cellos", "violas", "violins"]
        .iter()
        .zip(&keyed)
        .map(|(name, x)| {
            let y = b.voice_sum(*x);
            b.label(y, name)
        })
        .collect();
    let voiced = b.instance1("registers", &registers(), &sums);
    let wide = b.instance("ensemble", &ensemble(), &[voiced]);
    let swept = b.instance("phaser", &phaser(), &wide);
    let out = b.instance("output", &parts::output(), &swept);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section(
        "Registers",
        View::Scope,
        &["cello", "viola", "violin", "bow"],
        Some("registers"),
    );
    b.section(
        "Tone",
        View::Filter,
        &["tone", "body", "warmth"],
        Some("registers/tone"),
    );
    b.section(
        "Envelope",
        View::Envelope,
        &["attack", "decay", "sustain", "release"],
        Some("amp envelope/shape"),
    );
    b.section(
        "Ensemble",
        View::Knobs,
        &["ensemble", "shimmer", "vibrato"],
        Some("ensemble/three lines"),
    );
    b.section(
        "Phaser",
        View::Knobs,
        &["phaser", "phaser rate", "phaser colour"],
        Some("phaser/stages"),
    );
    b.section("Output", View::Knobs, &["velocity", "level"], None);
    b.build()
}

/// Exact halves and doubles of one clock: octaves that stand perfectly still
/// against each other.
fn dividers() -> Arc<Patch> {
    let mut b = P::new("dividers");
    let hz = b.input("clock");
    let still = b.konst(0.0);
    for (name, times) in [("16'", 0.5), ("8'", 1.0), ("4'", 2.0)] {
        let f = b.scale(hz, times);
        let saw = b.kernel(
            name,
            "osc",
            Config::default(),
            &[("hz", f), ("drift", still)],
        );
        b.output(name, saw.first());
    }
    b.build()
}

fn keys() -> Arc<Patch> {
    let mut b = P::new("keys");
    let ranks = [b.input("16'"), b.input("8'"), b.input("4'")];
    let env = b.input("envelope");
    let vel = b.knob(pct("velocity", 0.3, "How much a harder touch is louder."));
    let hit = parts::touch(&mut b, vel);
    let gain = b.mul(env, hit);
    let gain = b.scale(gain, 0.32);
    let bow = b.knob(pct(
        "bow",
        0.12,
        "Rosin: a breath of noise that swells with each note.",
    ));
    let bow = b.mul(bow, bow);
    let noise = b.kernel("rosin", "noise", Config::default(), &[]);
    let rough = b.mul(noise.out("pink"), bow);
    for (name, x) in ["cellos", "violas", "violins"].into_iter().zip(ranks) {
        let x = b.add(x, rough);
        let y = b.mul(x, gain);
        b.output(name, y);
    }
    b.build()
}

/// Each register gets the resonances of its instrument.
fn registers() -> Arc<Patch> {
    let mut b = P::new("registers");
    let sums = [b.input("cellos"), b.input("violas"), b.input("violins")];
    let body = b.knob(pct(
        "body",
        0.5,
        "How much wood is around the strings: resonances of cello, viola and violin.",
    ));
    let gain = b.scale(body, 9.0);
    let q = b.konst(1.3);
    let mut mixed = Vec::new();
    for ((name, level, lows, wood), x) in [
        ("cello", 0.45, 45.0, 230.0),
        ("viola", 0.8, 160.0, 480.0),
        ("violin", 0.55, 380.0, 1150.0),
    ]
    .into_iter()
    .zip(sums)
    {
        let doc = format!("Loudness of the {name}s.");
        let level = b.knob(pct(name, level, &doc));
        let (lows, wood) = (b.konst(lows), b.konst(wood));
        let cut = b.kernel(
            &format!("{name} strings"),
            "eqband",
            mode(3),
            &[("in", x), ("freq", lows)],
        );
        let wood_box = b.kernel(
            &format!("{name} body"),
            "eqband",
            mode(0),
            &[
                ("in", cut.first()),
                ("freq", wood),
                ("gain", gain),
                ("q", q),
            ],
        );
        mixed.push(b.mul(wood_box.first(), level));
    }
    let all = b.sum(&mixed);
    let tone = b.knob(hz(
        "tone",
        3800.0,
        200.0,
        16_000.0,
        "From muted to bright; the mod wheel opens it further.",
    ));
    let wheel = b.mod_wheel();
    let open = b.scale(wheel, 1.5);
    let open = b.exp2(open);
    let fc = b.mul(tone, open);
    let soft = b.konst(0.08);
    let y = b.kernel(
        "tone",
        "svf",
        mode(0),
        &[("in", all), ("cutoff", fc), ("resonance", soft)],
    );
    b.output("out", y.out("low"));
    b.build()
}

fn ensemble() -> Arc<Patch> {
    let mut b = P::new("ensemble");
    let x = b.input("in");
    let amount = b.knob(pct(
        "ensemble",
        0.85,
        "Three moving copies that turn organ-like saws into strings.",
    ));
    let shimmer = b.knob(pct(
        "shimmer",
        0.45,
        "The fast, nervous part of the movement.",
    ));
    let warmth = b.knob(pct("warmth", 0.4, "Saturation of the old delay chips."));
    let e = b.kernel(
        "three lines",
        "ensemble",
        Config::default(),
        &[
            ("left", x),
            ("right", x),
            ("fast depth", shimmer),
            ("warmth", warmth),
            ("mix", amount),
        ],
    );
    b.output("left", e.out("left"));
    b.output("right", e.out("right"));
    b.build()
}

fn phaser() -> Arc<Patch> {
    let mut b = P::new("phaser");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct(
        "phaser",
        0.0,
        "Swirling notches that carry the strings away.",
    ));
    let rate = b.knob(hz("phaser rate", 0.18, 0.02, 4.0, "Speed of the swirl."));
    let colour = b.knob(pct(
        "phaser colour",
        0.4,
        "Sharpens the swirl until it whistles.",
    ));
    let mix = b.scale(amount, 0.5);
    let feedback = b.scale(colour, 0.85);
    let stages = b.konst(4.0);
    let p = b.kernel(
        "stages",
        "phaser",
        Config::default(),
        &[
            ("left", l),
            ("right", r),
            ("rate", rate),
            ("feedback", feedback),
            ("stages", stages),
            ("mix", mix),
        ],
    );
    b.output("left", p.out("left"));
    b.output("right", p.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    vec![
        Preset::new(
            "winter strings",
            &["strings", "classic", "full"],
            &[
                ("cello", 0.45),
                ("viola", 0.8),
                ("violin", 0.6),
                ("tone", 4200.0),
                ("attack", 0.35),
                ("release", 0.9),
                ("ensemble", 0.9),
                ("level", -0.5),
            ],
        ),
        Preset::new(
            "low procession",
            &["strings", "dark", "cello"],
            &[
                ("cello", 0.95),
                ("viola", 0.35),
                ("violin", 0.0),
                ("body", 0.7),
                ("tone", 1500.0),
                ("attack", 0.6),
                ("release", 1.4),
                ("ensemble", 0.8),
                ("shimmer", 0.3),
                ("bow", 0.2),
                ("level", -0.5),
            ],
        ),
        Preset::new(
            "silver thread",
            &["strings", "bright", "high"],
            &[
                ("cello", 0.0),
                ("viola", 0.35),
                ("violin", 1.0),
                ("tone", 9500.0),
                ("attack", 0.25),
                ("release", 0.8),
                ("ensemble", 0.95),
                ("shimmer", 0.65),
                ("body", 0.35),
                ("level", 1.0),
            ],
        ),
        Preset::new(
            "orbit",
            &["strings", "phaser", "space"],
            &[
                ("cello", 0.4),
                ("viola", 0.85),
                ("violin", 0.5),
                ("tone", 5200.0),
                ("attack", 0.7),
                ("release", 2.4),
                ("ensemble", 0.85),
                ("phaser", 0.9),
                ("phaser rate", 0.1),
                ("phaser colour", 0.55),
                ("level", 0.0),
            ],
        ),
        Preset::new(
            "disco strings",
            &["strings", "short", "stab"],
            &[
                ("cello", 0.2),
                ("viola", 0.8),
                ("violin", 0.85),
                ("tone", 7000.0),
                ("attack", 0.03),
                ("decay", 0.8),
                ("sustain", 0.8),
                ("release", 0.3),
                ("ensemble", 0.9),
                ("shimmer", 0.5),
                ("bow", 0.05),
                ("velocity", 0.6),
                ("level", -0.5),
            ],
        ),
        Preset::new(
            "foghorns",
            &["pad", "deep", "warm"],
            &[
                ("cello", 1.0),
                ("viola", 0.1),
                ("violin", 0.0),
                ("body", 0.8),
                ("tone", 650.0),
                ("warmth", 0.8),
                ("attack", 0.9),
                ("release", 1.8),
                ("ensemble", 0.7),
                ("shimmer", 0.15),
                ("bow", 0.1),
                ("level", 2.0),
            ],
        ),
        Preset::new(
            "paper violins",
            &["strings", "thin", "fragile"],
            &[
                ("cello", 0.0),
                ("viola", 0.2),
                ("violin", 0.75),
                ("bow", 0.45),
                ("body", 0.15),
                ("tone", 6000.0),
                ("attack", 0.5),
                ("release", 1.2),
                ("ensemble", 0.6),
                ("shimmer", 0.8),
                ("vibrato", 0.12),
                ("level", 3.0),
            ],
        ),
        Preset::new(
            "slow comet",
            &["pad", "phaser", "evolving"],
            &[
                ("cello", 0.6),
                ("viola", 0.6),
                ("violin", 0.6),
                ("tone", 2600.0),
                ("attack", 2.0),
                ("release", 4.0),
                ("ensemble", 0.8),
                ("phaser", 1.0),
                ("phaser rate", 0.05),
                ("phaser colour", 0.75),
                ("warmth", 0.6),
                ("level", 4.0),
            ],
        ),
        Preset::new(
            "reed cabinet",
            &["organ", "dry", "plain"],
            &[
                ("cello", 0.3),
                ("viola", 0.9),
                ("violin", 0.4),
                ("body", 0.85),
                ("tone", 3000.0),
                ("attack", 0.02),
                ("release", 0.15),
                ("ensemble", 0.35),
                ("shimmer", 0.2),
                ("bow", 0.0),
                ("level", -1.5),
            ],
        ),
        Preset::new(
            "cold cathedral",
            &["strings", "wide", "dramatic"],
            &[
                ("cello", 0.75),
                ("viola", 0.75),
                ("violin", 0.75),
                ("tone", 3600.0),
                ("attack", 1.1),
                ("decay", 3.0),
                ("release", 3.0),
                ("ensemble", 1.0),
                ("shimmer", 0.4),
                ("bow", 0.25),
                ("phaser", 0.3),
                ("phaser rate", 0.07),
                ("level", -1.0),
            ],
        ),
        Preset::new(
            "velour",
            &["pad", "soft", "muted"],
            &[
                ("cello", 0.35),
                ("viola", 0.9),
                ("violin", 0.15),
                ("tone", 1100.0),
                ("warmth", 0.6),
                ("attack", 0.5),
                ("release", 1.5),
                ("ensemble", 0.9),
                ("shimmer", 0.25),
                ("bow", 0.18),
                ("body", 0.4),
                ("level", 1.5),
            ],
        ),
        Preset::new(
            "carousel",
            &["strings", "fast", "phaser", "retro"],
            &[
                ("cello", 0.2),
                ("viola", 0.7),
                ("violin", 0.7),
                ("tone", 5500.0),
                ("attack", 0.12),
                ("release", 0.5),
                ("ensemble", 0.75),
                ("phaser", 0.8),
                ("phaser rate", 1.1),
                ("phaser colour", 0.3),
                ("vibrato", 0.1),
                ("level", 1.5),
            ],
        ),
    ]
}
