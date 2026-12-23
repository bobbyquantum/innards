//! glass: four sine operators that bend each other's phase, wired in the
//! open. A switchboard decides who modulates whom.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, Sig, Unit, View, VoiceMode};

use super::parts::{self, P, choice, hz, is, mode, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef {
    id: "glass",
    build,
    presets,
};

/// Who modulates whom: 4›3, 4›2, 4›1, 3›2, 3›1, 2›1; who is heard: 1, 2, 3, 4.
struct Routing {
    name: &'static str,
    wires: [u8; 6],
    heard: [u8; 4],
}

const ROUTINGS: [Routing; 8] = [
    Routing {
        name: "two pairs",
        wires: [1, 0, 0, 0, 0, 1],
        heard: [1, 0, 1, 0],
    },
    Routing {
        name: "stack",
        wires: [1, 0, 0, 1, 0, 1],
        heard: [1, 0, 0, 0],
    },
    Routing {
        name: "three on one",
        wires: [0, 0, 1, 0, 1, 1],
        heard: [1, 0, 0, 0],
    },
    Routing {
        name: "one on three",
        wires: [1, 1, 1, 0, 0, 0],
        heard: [1, 1, 1, 0],
    },
    Routing {
        name: "diamond",
        wires: [1, 1, 0, 0, 1, 1],
        heard: [1, 0, 0, 0],
    },
    Routing {
        name: "pair and two",
        wires: [1, 0, 0, 0, 0, 0],
        heard: [1, 1, 1, 0],
    },
    Routing {
        name: "stack and one",
        wires: [1, 0, 0, 0, 1, 0],
        heard: [1, 1, 0, 0],
    },
    Routing {
        name: "all heard",
        wires: [0, 0, 0, 0, 0, 0],
        heard: [1, 1, 1, 1],
    },
];
const WIRES: [&str; 6] = ["4 to 3", "4 to 2", "4 to 1", "3 to 2", "3 to 1", "2 to 1"];

fn build() -> Arc<Patch> {
    let mut b = P::new("glass");
    b.meta(
        "keys",
        "Four operator FM: electric pianos, bells, mallets, metallic basses.",
        0.52,
    );
    b.voice_mode(VoiceMode::poly(10));

    let note = b.voice_note();
    let bend = b.instance1("vibrato", &parts::vibrato(0.0), &[]);
    let pitch = b.add(note, bend);
    let hz = b.instance1("pitch", &parts::to_hz(), &[pitch]);
    let bright = b.instance1("brightness", &brightness(), &[note]);
    let board = b.instance("routing", &routing(), &[]);
    let mut ins = vec![hz, bright];
    ins.extend(&board);
    let voice = b.instance1("operators", &operators(), &ins);
    let amp = b.instance("amp", &amp(), &[voice]);
    let (l, r) = parts::collect(&mut b, amp[0], amp[1]);
    let moved = b.instance("tremolo", &tremolo(), &[l, r]);
    let wide = b.instance("chorus", &parts::chorus(0.3), &moved);
    let out = b.instance("output", &parts::output(), &wide);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section(
        "Routing",
        View::Selector,
        &["routing", "brightness", "feedback", "detune"],
        Some("operators"),
    );
    b.section(
        "Operator 1",
        View::Scope,
        &["ratio 1", "decay 1", "level 1"],
        Some("operators/operator 1/sine"),
    );
    b.section(
        "Operator 2",
        View::Scope,
        &["ratio 2", "decay 2", "level 2"],
        Some("operators/operator 2/sine"),
    );
    b.section(
        "Operator 3",
        View::Scope,
        &["ratio 3", "decay 3", "level 3"],
        Some("operators/operator 3/sine"),
    );
    b.section(
        "Operator 4",
        View::Scope,
        &["ratio 4", "decay 4", "level 4"],
        Some("operators/operator 4/sine"),
    );
    b.section(
        "Shape",
        View::Knobs,
        &["attack", "sustain", "release", "velocity"],
        None,
    );
    b.section(
        "Output",
        View::Knobs,
        &[
            "tremolo",
            "tremolo rate",
            "vibrato",
            "spread",
            "chorus",
            "level",
        ],
        Some("tremolo/sway"),
    );
    b.build()
}

/// Scales every modulator at once: knob, touch, wheel and key.
fn brightness() -> Arc<Patch> {
    let mut b = P::new("brightness");
    let note = b.input("note");
    let base = b.knob(pct(
        "brightness",
        0.5,
        "How hard the operators bend each other: dull to clangorous.",
    ));
    let vel = b.knob(pct(
        "velocity",
        0.7,
        "How much a harder touch is louder and brighter.",
    ));
    let hit = b.voice_velocity();
    let hit = b.offset(hit, -0.8);
    let hit = b.mul(hit, vel);
    let hit = b.scale(hit, 3.0);
    let (wheel, press) = (b.mod_wheel(), b.voice_pressure());
    let hand = b.add(wheel, press);
    let hand = b.scale(hand, 0.8);
    // High notes get less, as on struck metal.
    let key = b.offset(note, -60.0);
    let key = b.scale(key, -0.35 / 12.0);
    let octaves = b.sum(&[hit, hand, key]);
    let ratio = b.exp2(octaves);
    let base = b.mul(base, base);
    let base = b.scale(base, 4.0);
    let index = b.mul(base, ratio);
    b.output("index", index);
    b.build()
}

/// The switchboard: which wires are closed and which operators are heard.
fn routing() -> Arc<Patch> {
    let mut b = P::new("routing");
    let names: Vec<&str> = ROUTINGS.iter().map(|r| r.name).collect();
    let knob = b.knob(choice(
        "routing",
        0,
        &names,
        "Which operators you hear, and which ones bend the others.",
    ));
    let on: Vec<Sig> = (0..ROUTINGS.len()).map(|k| is(&mut b, knob, k)).collect();
    let any = |b: &mut P, used: &dyn Fn(&Routing) -> bool| {
        let who: Vec<Sig> = ROUTINGS
            .iter()
            .zip(&on)
            .filter(|(r, _)| used(r))
            .map(|(_, s)| *s)
            .collect();
        b.sum(&who)
    };
    for (k, name) in WIRES.iter().enumerate() {
        let s = any(&mut b, &|r| r.wires[k] == 1);
        b.output(name, s);
    }
    // Several heard at once share the loudness of one.
    for k in 0..4 {
        let mut gain = b.konst(0.0);
        for (r, s) in ROUTINGS.iter().zip(&on).filter(|(r, _)| r.heard[k] == 1) {
            let n: u8 = r.heard.iter().sum();
            let g = b.scale(*s, 1.0 / (n as f32).sqrt());
            gain = b.add(gain, g);
        }
        b.output(&format!("hear {}", k + 1), gain);
    }
    b.build()
}

fn operators() -> Arc<Patch> {
    let mut b = P::new("operators");
    let (hz, index) = (b.input("hz"), b.input("index"));
    let wires: Vec<Sig> = WIRES.iter().map(|w| b.input(w)).collect();
    let heard: Vec<Sig> = (1..=4).map(|k| b.input(&format!("hear {k}"))).collect();
    // From 4 down to 1, each hears the ones above it.
    let feedback = b.knob(pct(
        "feedback",
        0.1,
        "Operator 4 bends itself: pure, then reedy, then noisy.",
    ));
    let zero = b.konst(0.0);
    let op4 = b.instance("operator 4", &operator(4), &[hz, zero, index, feedback]);
    let m43 = b.mul(op4[1], wires[0]);
    let op3 = b.instance("operator 3", &operator(3), &[hz, m43, index]);
    let m42 = b.mul(op4[1], wires[1]);
    let m32 = b.mul(op3[1], wires[3]);
    let into2 = b.add(m42, m32);
    let op2 = b.instance("operator 2", &operator(2), &[hz, into2, index]);
    let m41 = b.mul(op4[1], wires[2]);
    let m31 = b.mul(op3[1], wires[4]);
    let m21 = b.mul(op2[1], wires[5]);
    let into1 = b.sum(&[m41, m31, m21]);
    let op1 = b.instance("operator 1", &operator(1), &[hz, into1, index]);
    let parts: Vec<Sig> = [&op1, &op2, &op3, &op4]
        .iter()
        .zip(&heard)
        .map(|(o, h)| b.mul(o[0], *h))
        .collect();
    let out = b.sum(&parts);
    b.output("out", out);
    b.build()
}

/// A sine with its own ratio, level and decay. `heard` is it as sound,
/// `bend` as phase for others, held back where it would alias.
fn operator(k: usize) -> Arc<Patch> {
    const RATIO: [f32; 4] = [1.0, 1.0, 1.0, 14.0];
    const DECAY: [f32; 4] = [3.5, 2.0, 3.0, 0.35];
    const LEVEL: [f32; 4] = [0.85, 0.5, 0.75, 0.4];
    let mut b = P::new(format!("operator {k}"));
    let (hz, pm, index, feedback) = (
        b.input("hz"),
        b.input("pm"),
        b.input("index"),
        b.input("feedback"),
    );
    let ratio = b.knob(
        ParamSpec::new(&format!("ratio {k}"), RATIO[k - 1], 0.25, 16.0)
            .log()
            .unit(Unit::Ratio)
            .doc("Pitch against the played note; whole numbers are harmonic, others ring like metal."),
    );
    let decay = b.knob(secs(
        &format!("decay {k}"),
        DECAY[k - 1],
        0.02,
        15.0,
        "How fast this operator fades: the tone if heard, the brightness if it bends another.",
    ));
    let level = b.knob(pct(
        &format!("level {k}"),
        LEVEL[k - 1],
        "Loudness if heard, depth if it bends another.",
    ));
    let attack = b.knob(parts::attack(
        "attack",
        0.002,
        "How long the sound takes to rise.",
    ));
    let sustain = b.knob(pct(
        "sustain",
        0.0,
        "Where all operators stay while the key is held; 0 lets them ring out like a struck bar.",
    ));
    let release = b.knob(secs(
        "release",
        0.35,
        0.01,
        12.0,
        "How long the sound rings after the key is released.",
    ));
    let (gate, trig) = (b.voice_gate(), b.voice_trigger());
    let env = b.kernel(
        "envelope",
        "adsr",
        Config::default(),
        &[
            ("gate", gate),
            ("trig", trig),
            ("attack", attack),
            ("decay", decay),
            ("sustain", sustain),
            ("release", release),
        ],
    );
    // A few cents apart, alternately sharp and flat.
    let detune = b.knob(pct(
        "detune",
        0.15,
        "Pulls the operators slightly apart, so that the sound beats and breathes.",
    ));
    let off = b.scale(detune, [0.0, 0.004, -0.0035, 0.0055][k - 1]);
    let off = b.offset(off, 1.0);
    let f = b.mul(hz, ratio);
    let f = b.mul(f, off);
    // Fresh notes start in phase, so every attack sounds the same. A voice
    // taken over while it still rings keeps its phase, or it would click.
    let loud = b.konst(0.05);
    let quiet = b.gt(loud, env.first());
    let fresh = b.mul(trig, quiet);
    let sine = b.kernel(
        "sine",
        "op",
        Config::default(),
        &[
            ("hz", f),
            ("pm", pm),
            ("feedback", feedback),
            ("trig", fresh),
        ],
    );
    let amount = b.mul(level, env.first());
    let y = b.mul(sine.first(), amount);
    b.output("heard", y);

    // Bandwidth of FM is about 2·(depth + 1)·modulator: keep it in the band.
    let room = b.konst(16_000.0);
    let room = b.sub(room, hz);
    let deepest = b.div(room, f);
    let deepest = b.scale(deepest, 1.0 / std::f32::consts::TAU);
    let (lo, hi) = (b.konst(0.0), b.konst(3.0));
    let deepest = b.clamp(deepest, lo, hi);
    let depth = b.mul(amount, index);
    let depth = b.min(depth, deepest);
    let bend = b.mul(sine.first(), depth);
    b.output("bend", bend);
    b.build()
}

fn amp() -> Arc<Patch> {
    let mut b = P::new("amp");
    let x = b.input("in");
    let vel = b.knob(pct(
        "velocity",
        0.7,
        "How much a harder touch is louder and brighter.",
    ));
    let hit = parts::touch(&mut b, vel);
    let gain = b.scale(hit, 0.2);
    // Operators at the same pitch bend each other off centre.
    let centred = b.kernel("no dc", "dcblock", Config::default(), &[("in", x)]);
    let x = b.mul(centred.first(), gain);
    let at = b.instance1("place", &parts::place(), &[]);
    let out = b.instance("pan", &parts::pan(), &[x, at]);
    b.output("left", out[0]);
    b.output("right", out[1]);
    b.build()
}

/// The slow swing from side to side of old stage pianos.
fn tremolo() -> Arc<Patch> {
    let mut b = P::new("tremolo");
    let (l, r) = (b.input("left"), b.input("right"));
    let depth = b.knob(pct("tremolo", 0.0, "Swings the sound from side to side."));
    let rate = b.knob(hz("tremolo rate", 4.2, 0.1, 12.0, "Speed of the swing."));
    let opposite = b.konst(1.0);
    let t = b.kernel(
        "sway",
        "tremolo",
        mode(0),
        &[
            ("left", l),
            ("right", r),
            ("rate", rate),
            ("depth", depth),
            ("phase", opposite),
        ],
    );
    b.output("left", t.out("left"));
    b.output("right", t.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    vec![
        Preset::new(
            "stage piano",
            &["keys", "electric", "warm"],
            &[
                ("routing", 0.0),
                ("brightness", 0.42),
                ("feedback", 0.05),
                ("detune", 0.2),
                ("ratio 1", 1.0),
                ("decay 1", 4.0),
                ("level 1", 0.9),
                ("ratio 2", 1.0),
                ("decay 2", 2.2),
                ("level 2", 0.62),
                ("ratio 3", 1.0),
                ("decay 3", 3.0),
                ("level 3", 0.62),
                ("ratio 4", 14.0),
                ("decay 4", 0.3),
                ("level 4", 0.42),
                ("release", 0.3),
                ("velocity", 0.8),
                ("tremolo", 0.35),
                ("tremolo rate", 4.4),
                ("chorus", 0.35),
                ("level", 2.0),
            ],
        ),
        Preset::new(
            "bark and bite",
            &["keys", "electric", "funk"],
            &[
                ("routing", 0.0),
                ("brightness", 0.6),
                ("feedback", 0.2),
                ("detune", 0.12),
                ("ratio 1", 1.0),
                ("decay 1", 2.8),
                ("level 1", 0.9),
                ("ratio 2", 1.0),
                ("decay 2", 1.2),
                ("level 2", 0.85),
                ("ratio 3", 1.0),
                ("decay 3", 2.0),
                ("level 3", 0.5),
                ("ratio 4", 5.0),
                ("decay 4", 0.22),
                ("level 4", 0.6),
                ("release", 0.18),
                ("velocity", 0.9),
                ("tremolo", 0.0),
                ("chorus", 0.2),
                ("level", 1.5),
            ],
        ),
        Preset::new(
            "crystal bell",
            &["bell", "bright", "long"],
            &[
                ("routing", 0.0),
                ("brightness", 0.5),
                ("feedback", 0.0),
                ("detune", 0.35),
                ("ratio 1", 1.0),
                ("decay 1", 7.0),
                ("level 1", 0.8),
                ("ratio 2", 3.5),
                ("decay 2", 5.0),
                ("level 2", 0.5),
                ("ratio 3", 2.0),
                ("decay 3", 4.0),
                ("level 3", 0.4),
                ("ratio 4", 7.07),
                ("decay 4", 2.0),
                ("level 4", 0.4),
                ("release", 3.0),
                ("velocity", 0.6),
                ("chorus", 0.3),
                ("spread", 0.7),
                ("level", 1.5),
            ],
        ),
        Preset::new(
            "temple",
            &["bell", "deep", "metallic"],
            &[
                ("routing", 2.0),
                ("brightness", 0.55),
                ("feedback", 0.25),
                ("detune", 0.5),
                ("ratio 1", 0.5),
                ("decay 1", 11.0),
                ("level 1", 0.9),
                ("ratio 2", 0.7),
                ("decay 2", 9.0),
                ("level 2", 0.6),
                ("ratio 3", 1.41),
                ("decay 3", 5.0),
                ("level 3", 0.45),
                ("ratio 4", 2.76),
                ("decay 4", 1.6),
                ("level 4", 0.4),
                ("release", 5.0),
                ("velocity", 0.6),
                ("chorus", 0.2),
                ("spread", 0.5),
                ("level", -3.0),
            ],
        ),
        Preset::new(
            "marimba",
            &["mallet", "wood", "short"],
            &[
                ("routing", 5.0),
                ("brightness", 0.4),
                ("feedback", 0.0),
                ("detune", 0.0),
                ("ratio 1", 1.0),
                ("decay 1", 0.75),
                ("level 1", 1.0),
                ("ratio 2", 4.0),
                ("decay 2", 0.16),
                ("level 2", 0.35),
                ("ratio 3", 1.0),
                ("decay 3", 0.4),
                ("level 3", 0.3),
                ("ratio 4", 9.2),
                ("decay 4", 0.04),
                ("level 4", 0.8),
                ("release", 0.4),
                ("velocity", 0.8),
                ("chorus", 0.1),
                ("spread", 0.6),
                ("level", 3.0),
            ],
        ),
        Preset::new(
            "vibes",
            &["mallet", "soft", "tremolo"],
            &[
                ("routing", 7.0),
                ("brightness", 0.3),
                ("feedback", 0.0),
                ("detune", 0.1),
                ("ratio 1", 1.0),
                ("decay 1", 5.0),
                ("level 1", 1.0),
                ("ratio 2", 4.0),
                ("decay 2", 1.6),
                ("level 2", 0.22),
                ("ratio 3", 10.0),
                ("decay 3", 0.25),
                ("level 3", 0.12),
                ("ratio 4", 1.0),
                ("decay 4", 3.0),
                ("level 4", 0.3),
                ("attack", 0.003),
                ("release", 1.6),
                ("tremolo", 0.55),
                ("tremolo rate", 5.2),
                ("chorus", 0.15),
                ("spread", 0.4),
                ("level", 3.0),
            ],
        ),
        Preset::new(
            "iron bass",
            &["bass", "metallic", "punchy"],
            &[
                ("routing", 1.0),
                ("brightness", 0.5),
                ("feedback", 0.35),
                ("detune", 0.05),
                ("ratio 1", 1.0),
                ("decay 1", 1.6),
                ("level 1", 1.0),
                ("ratio 2", 1.0),
                ("decay 2", 0.5),
                ("level 2", 0.7),
                ("ratio 3", 2.0),
                ("decay 3", 0.22),
                ("level 3", 0.4),
                ("ratio 4", 1.0),
                ("decay 4", 0.35),
                ("level 4", 0.5),
                ("release", 0.08),
                ("velocity", 0.8),
                ("chorus", 0.05),
                ("spread", 0.0),
                ("level", 9.0),
            ],
        )
        .voice(VoiceMode::mono(0.0, false)),
        Preset::new(
            "slap line",
            &["bass", "funk", "bright"],
            &[
                ("routing", 2.0),
                ("brightness", 0.55),
                ("feedback", 0.1),
                ("detune", 0.03),
                ("ratio 1", 0.5),
                ("decay 1", 1.4),
                ("level 1", 1.0),
                ("ratio 2", 0.5),
                ("decay 2", 0.4),
                ("level 2", 0.75),
                ("ratio 3", 3.0),
                ("decay 3", 0.09),
                ("level 3", 0.5),
                ("ratio 4", 1.0),
                ("decay 4", 0.2),
                ("level 4", 0.3),
                ("release", 0.07),
                ("velocity", 0.95),
                ("chorus", 0.08),
                ("spread", 0.0),
                ("level", 9.5),
            ],
        )
        .voice(VoiceMode::mono(0.0, false)),
        Preset::new(
            "frost pad",
            &["pad", "glassy", "slow"],
            &[
                ("routing", 3.0),
                ("brightness", 0.36),
                ("feedback", 0.15),
                ("detune", 0.7),
                ("ratio 1", 1.0),
                ("decay 1", 9.0),
                ("level 1", 0.8),
                ("ratio 2", 2.0),
                ("decay 2", 9.0),
                ("level 2", 0.35),
                ("ratio 3", 1.0),
                ("decay 3", 9.0),
                ("level 3", 0.5),
                ("ratio 4", 1.0),
                ("decay 4", 8.0),
                ("level 4", 0.5),
                ("attack", 0.9),
                ("sustain", 0.8),
                ("release", 2.6),
                ("velocity", 0.4),
                ("chorus", 0.65),
                ("spread", 0.8),
                ("level", 6.0),
            ],
        ),
        Preset::new(
            "reed box",
            &["keys", "reedy", "sustained"],
            &[
                ("routing", 6.0),
                ("brightness", 0.42),
                ("feedback", 0.45),
                ("detune", 0.2),
                ("ratio 1", 1.0),
                ("decay 1", 5.0),
                ("level 1", 0.85),
                ("ratio 2", 2.0),
                ("decay 2", 5.0),
                ("level 2", 0.3),
                ("ratio 3", 1.0),
                ("decay 3", 5.0),
                ("level 3", 0.5),
                ("ratio 4", 2.0),
                ("decay 4", 5.0),
                ("level 4", 0.45),
                ("attack", 0.02),
                ("sustain", 0.85),
                ("release", 0.12),
                ("vibrato", 0.18),
                ("velocity", 0.5),
                ("chorus", 0.3),
                ("level", 0.0),
            ],
        ),
        Preset::new(
            "music box",
            &["bell", "toy", "high"],
            &[
                ("routing", 5.0),
                ("brightness", 0.3),
                ("feedback", 0.0),
                ("detune", 0.15),
                ("ratio 1", 2.0),
                ("decay 1", 2.2),
                ("level 1", 0.9),
                ("ratio 2", 4.0),
                ("decay 2", 1.2),
                ("level 2", 0.4),
                ("ratio 3", 8.0),
                ("decay 3", 0.5),
                ("level 3", 0.25),
                ("ratio 4", 11.0),
                ("decay 4", 0.05),
                ("level 4", 0.6),
                ("release", 1.8),
                ("velocity", 0.6),
                ("chorus", 0.12),
                ("spread", 0.7),
                ("level", 3.5),
            ],
        ),
        Preset::new(
            "bent steel",
            &["pluck", "metallic", "strange"],
            &[
                ("routing", 4.0),
                ("brightness", 0.6),
                ("feedback", 0.4),
                ("detune", 0.25),
                ("ratio 1", 1.0),
                ("decay 1", 2.4),
                ("level 1", 0.9),
                ("ratio 2", 1.5),
                ("decay 2", 0.9),
                ("level 2", 0.5),
                ("ratio 3", 2.33),
                ("decay 3", 1.3),
                ("level 3", 0.45),
                ("ratio 4", 5.4),
                ("decay 4", 0.5),
                ("level 4", 0.4),
                ("release", 0.9),
                ("velocity", 0.7),
                ("chorus", 0.3),
                ("spread", 0.8),
                ("level", 0.5),
            ],
        ),
        Preset::new(
            "glass horns",
            &["brass", "soft", "digital"],
            &[
                ("routing", 3.0),
                ("brightness", 0.45),
                ("feedback", 0.55),
                ("detune", 0.4),
                ("ratio 1", 1.0),
                ("decay 1", 4.0),
                ("level 1", 0.55),
                ("ratio 2", 1.0),
                ("decay 2", 4.0),
                ("level 2", 0.45),
                ("ratio 3", 1.0),
                ("decay 3", 4.0),
                ("level 3", 0.5),
                ("ratio 4", 1.0),
                ("decay 4", 4.0),
                ("level 4", 0.65),
                ("attack", 0.07),
                ("sustain", 0.75),
                ("release", 0.25),
                ("vibrato", 0.12),
                ("velocity", 0.8),
                ("chorus", 0.45),
                ("level", 2.0),
            ],
        ),
    ]
}
