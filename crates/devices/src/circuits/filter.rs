//! Four analogue filter circuits behind one set of knobs.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, PatchBuilder, Sig, View};

use super::parts::*;
use crate::Preset;

/// Pot positions 0, 0.1 … 1 against the pitch at which the circuit rings,
/// measured with full resonance.
pub type Tuning = [f32; 11];

pub const LADDER: Tuning = [34.0, 65.0, 113.0, 201.0, 365.0, 666.0, 1206.0, 2150.0, 3723.0, 6155.0, 9544.0];
const DIODES: Tuning = [53.0, 106.0, 207.0, 376.0, 677.0, 1226.0, 2205.0, 3893.0, 6633.0, 10_680.0, 16_000.0];
const SCREAMING: Tuning = [40.0, 64.0, 103.0, 165.0, 265.0, 431.0, 710.0, 1205.0, 2145.0, 4217.0, 10_621.0];
const STATE: Tuning = [41.0, 64.0, 103.0, 166.0, 266.0, 433.0, 716.0, 1217.0, 2180.0, 4346.0, 11_360.0];

/// Octaves (log2 of Hz) → where the cutoff pot has to stand for them.
pub fn tuned(tuning: &Tuning) -> Arc<Patch> {
    let mut b = PatchBuilder::new("cutoff scale");
    let octaves = b.input("octaves");
    let points: Vec<(f32, f32)> = tuning.iter().enumerate().step_by(2).map(|(k, hz)| (hz.log2(), k as f32 / 10.0)).collect();
    let pot = b.curve(octaves, &points);
    b.output("pot", pot);
    finish(b)
}

/// What the names on the selector stand for.
struct Kind {
    name: &'static str,
    circuit: &'static str,
    out: &'static str,
    tuning: Tuning,
    /// Volts per unit into the circuit, and the gain behind it.
    volts: f32,
    back: f32,
    /// Level against the resonance knob: some circuits lose the bass, some
    /// shout, and all of them drown the rest once they sing.
    evens: &'static [(f32, f32)],
}

const KINDS: [Kind; 4] = [
    Kind { name: "transistor ladder", circuit: "transistor-ladder", out: "Out", tuning: LADDER, volts: 0.5, back: 3.2, evens: &[(0.0, -4.5), (2.5, -1.7), (4.0, 0.0), (7.5, 1.0), (9.0, -5.0), (10.0, -24.0)] },
    Kind { name: "diode ladder", circuit: "diode-ladder", out: "Out", tuning: DIODES, volts: 0.5, back: 4.5, evens: &[(0.0, -6.7), (2.5, -1.0), (4.0, 0.0), (7.5, 2.0), (9.0, -4.0), (10.0, -17.0)] },
    Kind { name: "screaming", circuit: "screaming-filter", out: "Out", tuning: SCREAMING, volts: 0.8, back: 1.17, evens: &[(0.0, 4.0), (2.5, 1.0), (5.0, -1.5), (7.5, -6.0), (10.0, -17.0)] },
    Kind { name: "state-variable", circuit: "state-variable", out: "Low", tuning: STATE, volts: 0.8, back: 1.23, evens: &[(0.0, 0.0), (7.5, -2.5), (9.0, -7.0), (10.0, -21.0)] },
];

fn resonance_knob() -> ParamSpec {
    dial("resonance", 4.0, "Rings at the cutoff; near the top the circuits sing on their own.")
}

/// Two channels of one kind. While another one is chosen its signal is
/// silent and its pots stand still: a circuit at rest costs nothing.
fn pair(k: &Kind) -> Arc<Patch> {
    let mut b = PatchBuilder::new(k.name);
    let x = b.stereo_in();
    let (octaves, resonance, chosen, stereo) = (b.input("octaves"), b.input("resonance"), b.input("chosen"), b.input("stereo"));
    let zero = b.konst(0.0);
    let on = b.gt(chosen, zero);
    let still = b.konst(10.0);
    let octaves = b.select(on, octaves, still);
    let resonance = b.select(on, resonance, zero);
    let cutoff = b.instance1("cutoff scale", &tuned(&k.tuning), &[octaves]);
    let circuit = schematic(k.circuit);
    let into = b.scale(chosen, k.volts);
    let back = b.scale(chosen, k.back);
    let ring = b.knob(resonance_knob());
    let even = b.curve(ring, k.evens);
    let back = b.gain_db(back, even);
    let back = b.label(back, "even level");
    // Ladders are smooth enough for one step per sample, and dear.
    let steps = if k.circuit.ends_with("ladder") { COARSE } else { FINE };
    let morph = (k.circuit == "state-variable").then(|| b.knob(plain("morph", 0.0, 0.0, 2.0, "State-variable circuit only: from low-pass (0) over band-pass (1) to high-pass (2).")));
    let mut side = |name: &str, x: Sig, used: Option<Sig>| {
        let hot = b.mul(x, into);
        let (mut cutoff, mut resonance) = (cutoff, resonance);
        if let Some(used) = used {
            cutoff = b.select(used, cutoff, zero);
            resonance = b.select(used, resonance, zero);
        }
        let mut w = wires! { "In": hot, "Cutoff": cutoff, "Resonance": resonance };
        if k.circuit.ends_with("ladder") {
            w.extend(wires! { "Drive": 0.4 });
        }
        let c = b.solder(name, &circuit, steps, w);
        let y = match morph {
            Some(m) => {
                let (low, band, high) = (b.near(m, 0), b.near(m, 1), b.near(m, 2));
                let parts = [("Low", low), ("Band", band), ("High", high)].map(|(o, g)| b.mul(c.out(o), g));
                b.sum(&parts)
            }
            None => c.out(k.out),
        };
        b.mul(y, back)
    };
    let l = side("left", x.l, None);
    let r = side("right", x.r, Some(stereo));
    let y = Stereo { l, r: b.mix(l, r, stereo) };
    b.stereo_out(y);
    finish(b)
}

/// Cutoff knob, playing and LFO, added up in octaves.
fn movement() -> Arc<Patch> {
    let mut b = PatchBuilder::new("movement");
    let x = b.input("listens to");
    let cutoff = b.knob(hz("cutoff", 1500.0, 40.0, 12_000.0, "Where the filter stands."));
    let base = b.log2(cutoff);
    let follow = b.knob(plain("follow", 1.5, -5.0, 5.0, "Octaves that loud playing opens the filter, or closes it if negative."));
    let level = b.place("loudness", "follow", Default::default(), wires! {
        "in": x, "attack": 0.005, "release": seconds("fall", 0.15, 0.02, 1.5, "How quickly the filter falls back after a note."),
    });
    let loud = b.scale(level.out("env"), 3.0);
    let loud = b.sqrt(loud);
    let one = b.konst(1.2);
    let loud = b.min(loud, one);
    let touched = b.mul(loud, follow);
    let sway = b.knob(plain("LFO", 0.0, 0.0, 4.0, "Octaves that the LFO moves the filter up and down."));
    let rate = b.instance1("speed", &speed(hz("rate", 0.5, 0.03, 16.0, "Speed of the LFO when sync is off."), true, 1), &[]);
    let lfo = b.place("LFO", "lfo", Default::default(), wires! {
        "hz": rate, "shape": plain("LFO shape", 0.0, 0.0, 6.0, "0 sine, 1 triangle, 2 rising, 3 square, 4 falling, 5 random steps, 6 random curve."), "smooth": 0.004,
    });
    let swung = b.mul(lfo.out("out"), sway);
    let octaves = b.sum(&[base, touched, swung]);
    let octaves = b.label(octaves, "cutoff in octaves");
    b.output("octaves", octaves);
    finish(b)
}

pub fn circuitfilter() -> Arc<Patch> {
    let mut b = device("Circuit Filter", "filter", "Four analogue filters as real circuits, from creamy to screaming, moved by hand, by your playing and by an LFO.", 0.36);
    let x = b.stereo_in();
    let names: Vec<&str> = KINDS.iter().map(|k| k.name).collect();
    let which = b.knob(choice("circuit", 0, &names, "Transistor ladder: creamy and deep. Diode ladder: rubbery. Screaming: diodes in the feedback tear it apart. State-variable: clear, with band- and high-pass."));
    let resonance = b.turn(resonance_knob(), 0.0, 1.0);
    let push = b.knob(db("push", 0.0, -18.0, 24.0, "Level into the circuit, taken back behind it: more push, more growl."));
    let listens = b.mono(x);
    let stereo = b.knob(switch("stereo", false, "Off, both sides are added up into one circuit, as in the original machines. On, each side has its own, at twice the work."));
    let stereo = b.soften("no click", stereo, 0.01);
    let one = b.mix(listens, x.l, stereo);
    let two = b.mul(x.r, stereo);
    let hot = b.level("push", Stereo { l: one, r: two }, push);
    let octaves = b.instance1("movement", &movement(), &[listens]);
    let mut wet = Vec::new();
    for (k, kind) in KINDS.iter().enumerate() {
        let here = b.near(which, k);
        let chosen = b.soften(&format!("fade {}", k + 1), here, 0.01);
        wet.push(Stereo::of(&b.instance(kind.name, &pair(kind), &[hot.l, hot.r, octaves, resonance, chosen, stereo])));
    }
    let y = wet.into_iter().reduce(|a, c| b.plus(a, c)).unwrap_or(x);
    let mix = b.knob(mix(1.0));
    let y = b.blend("dry / wet", x, y, mix);
    // Squashed peaks don't get as loud again as they went in.
    let back = b.scale(push, -0.85);
    let level = b.knob(db("level", 0.0, -24.0, 12.0, "Level into the mix."));
    let back = b.add(back, level);
    let y = b.level("volume", y, back);
    b.stereo_out(y);
    b.section("circuit", View::Selector, &["circuit", "morph", "stereo"], None);
    b.section("filter", View::Circuit, &["cutoff", "resonance", "push"], Some("transistor ladder/left"));
    b.section("your playing", View::Knobs, &["follow", "fall"], None);
    b.section("LFO", View::Scope, &["LFO", "LFO shape", "sync", "cycle", "rate"], Some("movement/LFO"));
    b.section("out", View::Knobs, &["mix", "level"], None);
    finish(b)
}

pub fn circuitfilter_presets() -> Vec<Preset> {
    vec![
        Preset::new("cream", &["ladder", "warm", "smooth"], &[("circuit", 0.0), ("cutoff", 1200.0), ("resonance", 3.0), ("follow", 1.5)]),
        Preset::new("it opens when you play", &["ladder", "envelope", "funk"], &[("circuit", 0.0), ("cutoff", 350.0), ("resonance", 6.0), ("follow", 4.0), ("fall", 0.18)]),
        Preset::new("rubber band", &["diode", "acid", "squelch"], &[("circuit", 1.0), ("cutoff", 450.0), ("resonance", 8.0), ("follow", 3.5), ("fall", 0.12), ("level", 3.0)]),
        Preset::new("steam whistle", &["screaming", "wild", "distorted"], &[("circuit", 2.0), ("cutoff", 700.0), ("resonance", 8.0), ("push", 9.0), ("follow", 2.5)]),
        Preset::new("four bar rise", &["ladder", "sweep", "build"], &[("circuit", 0.0), ("cutoff", 1200.0), ("resonance", 5.0), ("LFO", 3.0), ("cycle", 0.0), ("follow", 0.0)]),
        Preset::new("step by step", &["state-variable", "random", "rhythm"], &[("circuit", 3.0), ("morph", 1.0), ("cutoff", 1100.0), ("resonance", 6.0), ("LFO", 2.0), ("LFO shape", 5.0), ("cycle", 6.0), ("follow", 0.0), ("level", 3.0)]),
        Preset::new("telephone booth", &["state-variable", "band", "lofi"], &[("circuit", 3.0), ("morph", 1.0), ("cutoff", 1300.0), ("resonance", 2.0), ("follow", 0.0), ("level", 3.0), ("level", 3.0)]),
        Preset::new("thin air", &["state-variable", "high", "clean"], &[("circuit", 3.0), ("morph", 2.0), ("cutoff", 600.0), ("resonance", 3.0), ("follow", 0.0), ("level", 3.0)]),
        Preset::new("eighth note gates", &["diode", "rhythm", "sync"], &[("circuit", 1.0), ("cutoff", 700.0), ("resonance", 5.0), ("LFO", 2.5), ("LFO shape", 4.0), ("cycle", 5.0), ("follow", 0.0)]),
        Preset::new("growling bass", &["ladder", "bass", "drive"], &[("circuit", 0.0), ("cutoff", 500.0), ("resonance", 4.0), ("push", 14.0), ("follow", 2.0), ("fall", 0.2)]),
    ]
}
