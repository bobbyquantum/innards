//! What songs of today rely on tomorrow: names of parts, sounds and scales,
//! the order of sockets, and what a song sounds like. `examples/keep.rs`
//! writes it down for a version, and `tests/old.rs` holds all later ones to it.

use std::fmt::Write;
use std::sync::Arc;

use innards_circuit::model::{BjtKind, Circuit, DiodeKind, Part, PartKind, Taper, TriodeKind, Wire};
use innards_dsp::registry;
use innards_engine::graph::{Meta, Section};
use innards_engine::{NodeKind, Patch, Prim, View, VoiceMode};
use innards_song::model::SCALES;
use innards_song::{Project, RenderOptions, render};

use crate::factory;
use crate::report::{bands, lufs};

/// One line for everything that files know by its name or number.
pub fn names() -> String {
    let mut out = String::new();
    let mut line = |words: &[String]| _ = writeln!(out, "{}", words.join("\t"));
    for k in registry() {
        // Cables go by the number of a socket, and what has no cable reads the
        // socket's own value.
        let ins = k.inputs.iter().map(|p| format!("{}={}", p.name, p.default));
        let words = ["kernel".to_string(), k.kind.into()].into_iter().chain(ins).chain(["->".into()]);
        line(&words.chain(k.outputs.iter().map(|o| o.to_string())).collect::<Vec<_>>());
    }
    for (name, steps) in SCALES {
        line(&["scale".into(), name.to_string(), format!("{steps:?}")]);
    }
    for r in factory::recipes() {
        let s = (r.make)();
        let power = s.channels.iter().flatten().map(|x| (x * x) as f64).sum::<f64>() / (s.len() * s.channels.len()).max(1) as f64;
        let db = 10.0 * power.max(1e-12).log10();
        line(&["sound".into(), r.name.into(), format!("{:.3}", s.seconds()), format!("{db:.1}"), format!("{}", s.root)]);
    }
    out
}

/// Loudness and balance of a song at three places, a bar each.
pub fn sound(p: &Project) -> Vec<[f32; 8]> {
    let bar = p.bar();
    let bars = p.end() / bar;
    let place = |quarter: i64| {
        let from = bars * quarter / 4 * bar;
        let o = RenderOptions { range: Some((from, from + bar)), tail: 0.0, ..Default::default() };
        let r = render(p, &o, |_| true);
        let mid: Vec<f32> = r.left.iter().zip(&r.right).map(|(a, b)| (a + b) * 0.5).collect();
        let b = bands(&mid, r.sample_rate);
        std::array::from_fn(|i| if i == 0 { lufs(&r.left, &r.right, r.sample_rate) } else { b[i - 1] })
    };
    (1..4).map(place).collect()
}

/// A device with one of every part there is, wired to nothing.
pub fn everything() -> Arc<Patch> {
    let mut p = Patch { name: "Everything".into(), inputs: vec!["left".into()], outputs: vec!["left".into()], ..Default::default() };
    let circuits = innards_circuit::stock::all().into_iter().map(|c| c.circuit).chain([every_component()]);
    let circuits = circuits.map(|c| Prim::Circuit { circuit: Arc::new(c), oversample: 2 });
    let more = [Prim::SampleRate, Prim::Tempo, Prim::Beat, Prim::Playing, Prim::ModWheel];
    for prim in Prim::palette().into_iter().chain(more).chain(registry().map(|k| Prim::kernel(k.kind))).chain(circuits) {
        p.add_node(prim.input_names().join(" "), NodeKind::Prim(prim), [0.0; 2]);
    }
    let views = [
        View::Knobs, View::Envelope, View::Filter, View::Scope, View::Spectrum, View::Eq, View::Reduction, View::Pitch, View::Sample,
        View::Pads, View::Grains, View::Steps, View::Bands, View::Circuit, View::Space, View::Voice, View::Selector,
    ];
    let section = |view| Section { title: format!("{view:?}"), view, params: vec!["knob".into()], source: Some("a/b".into()) };
    p.meta = Meta { sections: views.map(section).into(), voice: Some(VoiceMode::default()), ..Default::default() };
    Arc::new(p)
}

fn every_component() -> Circuit {
    use PartKind::*;
    let diodes = [DiodeKind::Silicon, DiodeKind::Germanium, DiodeKind::Schottky, DiodeKind::RedLed, DiodeKind::Zener5V1].map(Diode);
    let transistors = [BjtKind::Silicon, BjtKind::HighGain, BjtKind::Germanium].into_iter().flat_map(|k| [Npn(k), Pnp(k)]);
    let pots = [Taper::Linear, Taper::Log, Taper::ReverseLog]
        .into_iter()
        .flat_map(|taper| [Pot { ohms: 1e4, taper, set: 0.5 }, Rheostat { ohms: 1e4, taper, set: 0.5 }]);
    let others = [
        Resistor(1e3), Capacitor(1e-6), Inductor(0.1), Njf, Nmos, Pmos, Triode(TriodeKind::HighMu), Triode(TriodeKind::MediumMu),
        OpAmp { rail: 9.0 }, Transformer { ratio: 2.0 }, Battery(9.0), Rail(9.0), Ground, Input { volts: 1.0, ohms: 1e3 },
        Output { gain: 1.0, ac: true }, Ota { gm: 1e-3, imax: 1e-3 },
        Opto { dark: 1e7, lit: 1e3, fall: 0.2 },
    ];
    let all = others.into_iter().chain(diodes).chain(transistors).chain(pots);
    let part = |(i, kind)| Part { id: i as u32, label: format!("X{i}"), kind, at: [i as i32 * 10, 0], rot: (i % 4) as u8, flip: i % 2 == 1 };
    Circuit { name: "every component".into(), blurb: "one of each".into(), parts: all.enumerate().map(part).collect(), wires: vec![Wire { points: vec![[0, 5], [9, 5]] }] }
}
