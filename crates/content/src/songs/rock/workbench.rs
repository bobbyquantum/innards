//! What the band did with a soldering iron: an amplifier with a second life,
//! a guitar that hears its own loudspeaker, and the hum of the power line.

use std::sync::Arc;

use innards_circuit::model::{Circuit, DiodeKind, Part, PartKind, Pt, Taper, Wire};
use innards_circuit::stock;
use innards_dsp::Config;
use innards_engine::{NodeId, NodeKind, ParamSpec, Patch, PatchBuilder, Port, Prim, Unit, View, VoiceMode};
use innards_song::Device;

fn named(p: &Patch, label: &str) -> NodeId {
    p.nodes.iter().find(|n| n.label == label).unwrap_or_else(|| panic!("`{}` has no `{label}`", p.name)).id
}

fn inside<'a>(p: &'a mut Patch, path: &[&str]) -> &'a mut Patch {
    let Some((first, rest)) = path.split_first() else { return p };
    let id = named(p, first);
    match p.node_mut(id).map(|n| &mut n.kind) {
        Some(NodeKind::Sub(p)) => inside(Arc::make_mut(p), rest),
        _ => panic!("`{first}` is not a patch"),
    }
}

/// A new node, placed by whoever draws the patch.
fn add(p: &mut Patch, label: &str, kind: NodeKind) -> NodeId {
    let id = p.add_node(label.into(), kind, [0.0; 2]);
    if let Some(n) = p.node_mut(id) {
        n.pos = None;
    }
    id
}

fn plug(p: &mut Patch, from: NodeId, to: NodeId, input: usize) {
    p.connect(Port { node: from, port: 0 }, Port { node: to, port: input }).expect("both ends exist");
}

fn solder(c: &mut Circuit, label: &str, kind: PartKind, at: Pt, rot: u8) {
    let id = c.fresh_id();
    c.parts.push(Part { id, label: label.into(), kind, at, rot, flip: false });
}

fn wire(c: &mut Circuit, points: &[Pt]) {
    c.wires.push(Wire { points: points.to_vec() });
}

// ---- the amplifier ----------------------------------------------------------

/// The factory two-stage preamp with three changes, all in the supply and
/// around the second valve.
pub fn fence_wire_preamp() -> Circuit {
    let mut c = stock::by_key("valve-preamp").expect("factory circuit").circuit;
    c.name = "Fence Wire Preamp".into();
    c.blurb = "The two-stage valve preamp after a summer in a garage. C1 went from 22 to 68 nF, so that the low D \
               reaches the second valve in one piece. Rk2 went from 1.8 to 5.6 kΩ: V2 now idles nearly shut off \
               and clips one half of the wave long before the other, which is the bark. And both valves drink \
               from one supply through Starve, with only C5 to live on: turn it up and the amplifier dies slowly."
        .into();
    let value = |c: &mut Circuit, label: &str, kind: PartKind| {
        c.parts.iter_mut().find(|p| p.label == label).unwrap_or_else(|| panic!("no {label}")).kind = kind;
    };
    value(&mut c, "C1", PartKind::Capacitor(68e-9));
    value(&mut c, "Rk2", PartKind::Resistor(5.6e3));
    // One rail for both valves, behind a rheostat, with a reservoir.
    c.parts.retain(|p| !matches!(p.kind, PartKind::Rail(_)));
    solder(&mut c, "+250 V", PartKind::Rail(250.0), [7, -12], 0);
    wire(&mut c, &[[7, -11], [11, -11]]);
    solder(&mut c, "Starve", PartKind::Rheostat { ohms: 4.7e6, taper: Taper::Log, set: 0.0 }, [13, -11], 0);
    wire(&mut c, &[[15, -11], [50, -11]]);
    solder(&mut c, "C5", PartKind::Capacitor(4.7e-6), [35, -9], 1);
    solder(&mut c, "", PartKind::Ground, [35, -6], 0);
    c
}

/// Puts the rebuilt preamp into a stock `crunchamp`, with a new knob.
pub fn rebuild_preamp(amp: &mut Device) {
    let p = Arc::make_mut(&mut amp.patch);
    p.name = "fence wire amp".into();
    p.meta.blurb = "A crunch amplifier with a rebuilt preamp: more low end into a second valve that is biased \
                    nearly shut, and a supply that can be starved. Open the preamp, then valves."
        .into();
    let board = inside(p, &["preamp"]);
    let valves = named(board, "valves");
    let circuit = Arc::new(fence_wire_preamp());
    let port = circuit.inputs().iter().position(|i| i.name == "Starve").expect("just soldered");
    match board.node_mut(valves).map(|n| &mut n.kind) {
        Some(NodeKind::Prim(Prim::Circuit { circuit: old, .. })) => *old = circuit,
        _ => panic!("the valves are a circuit"),
    }
    let knob = ParamSpec::new("starve", 0.0, 0.0, 10.0)
        .doc("Chokes the supply of both valves: first softer, then sputtering, then gone. It takes a moment, as a capacitor has to run dry.");
    let knob = add(board, "starve", NodeKind::Prim(Prim::Param(knob)));
    let tenth = add(board, "a tenth", NodeKind::Prim(Prim::Const(0.1)));
    let pot = add(board, "starve pot", NodeKind::Prim(Prim::Mul));
    plug(board, knob, pot, 0);
    plug(board, tenth, pot, 1);
    plug(board, pot, valves, port);
    let section = p.meta.sections.iter_mut().find(|s| s.title == "preamp").expect("the amp has a preamp");
    section.params.push("starve".into());
    amp.name = "fence wire amp".into();
}

// ---- the guitar ---------------------------------------------------------------

/// Stands the player in front of the loudspeaker: what the pickup hears comes
/// back as sound and shakes the string it came from. A held note then doesn't
/// fade but climbs into one of its overtones.
pub fn stand_close(guitar: &mut Device) {
    let p = Arc::make_mut(&mut guitar.patch);
    let string = inside(p, &["string", "first"]);
    let (wave, pitch) = (named(string, "string"), named(string, "pitch"));
    let air = add(string, "loudspeaker", NodeKind::Sub(loudspeaker()));
    plug(string, wave, air, 0);
    plug(string, pitch, air, 1);
    // The string kernel's fifth input shakes it where it is plucked.
    plug(string, air, wave, 4);
    p.meta.sections.push(innards_engine::Section {
        title: "Loudspeaker".into(),
        view: View::Knobs,
        params: vec!["howl".into(), "overtone".into()],
        source: None,
    });
    guitar.name = "strum, close to the amp".into();
}

fn loudspeaker() -> Arc<Patch> {
    let mut b = PatchBuilder::new("loudspeaker");
    let (string, hz) = (b.input("string"), b.input("hz"));
    let howl = b.knob(
        ParamSpec::new("howl", 0.0, 0.0, 1.0)
            .unit(Unit::Percent)
            .doc("How close the guitar is to the loudspeaker. Held notes stop fading and turn into feedback."),
    );
    let overtone = b.knob(
        ParamSpec::new("overtone", 2.0, 1.0, 5.0).doc("Which overtone the room likes best: 2 is an octave up, 3 a fifth above that."),
    );
    let f = b.mul(hz, overtone);
    let sharp = b.konst(0.9);
    let room = b.kernel("what the room likes", "svf", Config::default(), &[("in", string), ("cutoff", f), ("resonance", sharp)]);
    // A loudspeaker can only get so loud, and that is what keeps this sane.
    let push = b.scale(room.out("band"), 5.0);
    let loud = b.tanh(push);
    let gate = b.voice_gate();
    let amount = b.mul(howl, gate);
    let back = b.scale(amount, 0.01);
    let y = b.mul(loud, back);
    let (last, open) = b.feedback("through the air");
    b.close(open, y);
    b.output("shake", last);
    b.build()
}

// ---- the line -------------------------------------------------------------------

/// A mains transformer, a bridge of four diodes and a tired capacitor. What
/// is left on the capacitor is the hum in every old amplifier: twice the
/// mains, with a corner where the diodes let go.
pub fn power_supply() -> Circuit {
    let mut c = Circuit {
        name: "Tired Power Supply".into(),
        blurb: "Why old amplifiers hum. The bridge turns both halves of the mains the same way up, C1 fills on every \
                crest and is drained by the load in between. The ripple on it has twice the frequency of the mains. \
                A dried-out C1 (Load up) hums louder."
            .into(),
        ..Default::default()
    };
    solder(&mut c, "Mains", PartKind::Input { volts: 20.0, ohms: 10.0 }, [0, 0], 0);
    wire(&mut c, &[[2, 0], [6, 0], [6, 4]]);
    solder(&mut c, "T1", PartKind::Transformer { ratio: 1.0 }, [8, 6], 0);
    solder(&mut c, "", PartKind::Ground, [6, 9], 0);
    // The bridge: cathodes up to the plus rail, anodes down to ground.
    for (label, at) in [("D1", [16, 1]), ("D2", [16, 7]), ("D3", [24, 1]), ("D4", [24, 7])] {
        solder(&mut c, label, PartKind::Diode(DiodeKind::Silicon), at, 3);
    }
    wire(&mut c, &[[10, 4], [16, 4]]);
    wire(&mut c, &[[16, 3], [16, 5]]);
    wire(&mut c, &[[10, 8], [12, 8], [12, 13], [27, 13], [27, 4], [24, 4]]);
    wire(&mut c, &[[24, 3], [24, 5]]);
    wire(&mut c, &[[16, 9], [16, 10], [24, 10], [24, 9]]);
    solder(&mut c, "", PartKind::Ground, [20, 11], 0);
    wire(&mut c, &[[16, -1], [16, -3], [42, -3]]);
    wire(&mut c, &[[24, -1], [24, -3]]);
    // Reservoir and load.
    wire(&mut c, &[[32, -3], [32, -1]]);
    solder(&mut c, "C1", PartKind::Capacitor(47e-6), [32, 1], 1);
    solder(&mut c, "", PartKind::Ground, [32, 4], 0);
    wire(&mut c, &[[38, -3], [38, -1]]);
    solder(&mut c, "Load", PartKind::Rheostat { ohms: 20e3, taper: Taper::Log, set: 0.3 }, [38, 1], 1);
    wire(&mut c, &[[38, 3], [38, 4]]);
    solder(&mut c, "R1", PartKind::Resistor(330.0), [38, 6], 1);
    solder(&mut c, "", PartKind::Ground, [38, 9], 0);
    solder(&mut c, "Out", PartKind::Output { gain: 0.1, ac: true }, [44, -3], 0);
    c
}

/// An instrument that plays the hum of [`power_supply`]. Pressing the key
/// throws the switch, with the thump of the capacitor filling up.
pub fn hum() -> Arc<Patch> {
    let mut b = PatchBuilder::new("power line");
    b.meta("synth", "The hum of an old amplifier: mains, a bridge of diodes and a tired capacitor, tuned to the key you hold.", 0.15);
    b.voice_mode(VoiceMode::mono(0.0, true));
    let note = b.voice_note();
    // The bridge doubles the mains, so the mains runs an octave lower.
    let octave = b.offset(note, -81.0);
    let octave = b.scale(octave, 1.0 / 12.0);
    let hz = b.exp2(octave);
    let hz = b.scale(hz, 440.0);
    let hz = b.label(hz, "mains Hz");
    let mains = b.kernel("mains", "osc", Config::default(), &[("hz", hz)]);
    let gate = b.voice_gate();
    let (quick, slow) = (b.konst(0.004), b.konst(0.02));
    let on = b.kernel("switch", "adsr", Config::default(), &[("gate", gate), ("attack", quick), ("release", slow)]);
    let on = b.mul(mains.out("sine"), on.first());

    let load = b.knob(ParamSpec::new("load", 6.0, 0.0, 10.0).doc("How much is drained from the capacitor: a faint hum, or a buzz."));
    let load = b.scale(load, -0.1);
    let load = b.offset(load, 1.0);
    let load = b.label(load, "load pot");
    let ripple = b.circuit("power supply", &Arc::new(power_supply()), 1, &[("Mains", on), ("Load", load)]);
    let bright = b.knob(ParamSpec::new("brightness", 1800.0, 200.0, 8000.0).unit(Unit::Hz).doc("How much of the buzz gets through the cabinet."));
    let resonance = b.konst(0.15);
    let tone = b.kernel("tone", "svf", Config::default(), &[("in", ripple.first()), ("cutoff", bright), ("resonance", resonance)]);
    let level = b.knob(ParamSpec::new("level", 0.5, 0.0, 1.0).unit(Unit::Percent).doc("Overall loudness."));
    let y = b.mul(tone.out("low"), level);
    let y = b.voice_sum(y);
    b.output("left", y);
    b.output("right", y);
    b.section("Power supply", View::Circuit, &["load"], Some("power supply"));
    b.section("Out", View::Knobs, &["brightness", "level"], None);
    b.build()
}

#[cfg(test)]
mod tests {
    use innards_circuit::CircuitSim;
    use innards_song::{Note, RenderOptions, Target, render};

    use super::*;
    use crate::Composer;

    const SR: f32 = 48_000.0;

    /// Runs a circuit on `x`, with its other ports where `port` puts them.
    fn run(c: &Circuit, x: &[f32], port: impl Fn(&str, usize) -> Option<f32>) -> Vec<f32> {
        let mut sim = CircuitSim::new(c, SR, 1).expect("solvable");
        let audio = c.inputs()[0].name.clone();
        let ports: Vec<Vec<f32>> = c
            .inputs()
            .iter()
            .map(|p| if p.name == audio { x.to_vec() } else { (0..x.len()).map(|i| port(&p.name, i).unwrap_or(p.default)).collect() })
            .collect();
        let mut out = vec![0.0; x.len()];
        for (at, chunk) in out.chunks_mut(64).enumerate() {
            let ins: Vec<&[f32]> = ports.iter().map(|p| &p[at * 64..at * 64 + chunk.len()]).collect();
            sim.process(&ins, &mut [chunk]);
        }
        println!("{}: {:?}", c.name, sim.newton_stats());
        out
    }

    fn sine(hz: f32, level: f32, seconds: f32) -> Vec<f32> {
        (0..(seconds * SR) as usize).map(|i| level * (std::f32::consts::TAU * hz * i as f32 / SR).sin()).collect()
    }

    /// Level of `hz` in `x`, dB.
    fn tone(x: &[f32], hz: f32) -> f32 {
        let w = std::f32::consts::TAU * hz / SR;
        let (re, im) = x.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, x)| (re + x * (w * i as f32).cos(), im + x * (w * i as f32).sin()));
        20.0 * ((re * re + im * im).sqrt() * 2.0 / x.len() as f32).max(1e-9).log10()
    }

    fn rms(x: &[f32]) -> f32 {
        20.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt().max(1e-9).log10()
    }

    #[test]
    fn drawings_are_clean() {
        for c in [fence_wire_preamp(), power_supply()] {
            assert_eq!(innards_circuit::nets(&c).warnings, [], "{}", c.name);
        }
    }

    #[test]
    fn the_preamp_leans_and_starves() {
        let (stock, ours) = (stock::by_key("valve-preamp").expect("factory circuit").circuit, fence_wire_preamp());
        let half = SR as usize / 2;
        for level in [0.05, 0.2, 0.6] {
            let x = sine(110.0, level, 1.0);
            for c in [&stock, &ours] {
                let y = run(c, &x, |_, _| None);
                let h: Vec<f32> = (1..7).map(|k| tone(&y[half..], 110.0 * k as f32)).collect();
                println!("{level} {}: {h:.1?}", c.name);
            }
        }
        let evens = |c| {
            let y = run(c, &sine(110.0, 0.2, 1.0), |_, _| None);
            tone(&y[half..], 220.0) - tone(&y[half..], 110.0)
        };
        assert!(evens(&ours) > evens(&stock) + 3.0);

        let x = sine(110.0, 0.3, 6.0);
        for starve in [0.2, 0.4, 0.6, 0.8, 1.0] {
            let y = run(&ours, &x, |p, i| (p == "Starve").then_some(if i > half { starve } else { 0.0 }));
            let l: Vec<f32> = y.chunks(half).map(rms).collect();
            println!("starve {starve}: {l:.1?}");
        }
    }

    fn play(seconds: f64, build: impl Fn(&mut Composer) -> u64, notes: Vec<Note>, howl: f32) -> Vec<f32> {
        let mut s = Composer::new("test", 120.0, "D", "dorian");
        let t = build(&mut s);
        if howl > 0.0 {
            let d = s.instrument(t);
            s.lane(t, Target::Param { device: d, name: "howl".into() }, &[(0.0, howl)]);
        }
        s.clip(t, 0.0, seconds / 2.0, "", seconds / 2.0, notes);
        let r = render(&s.finish(), &RenderOptions { tail: 3.0, ..Default::default() }, |_| true);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        r.left
    }

    #[test]
    fn a_held_note_turns_into_feedback() {
        let guitar = |s: &mut Composer| {
            let t = s.synth("it", "strum", "ready for the amp", 0.0);
            let d = s.instrument(t);
            stand_close(s.p.device_mut(d).expect("just made"));
            t
        };
        let hz = 440.0 * 2f32.powf((62.0 - 69.0) / 12.0);
        let sec = SR as usize;
        let mut last = Vec::new();
        for howl in [0.0, 0.1, 0.25, 0.5, 1.0] {
            let y = play(8.0, guitar, vec![Note::new(0.0, 14.0, 62, 0.9)], howl);
            let l: Vec<f32> = y.chunks(sec).map(rms).collect();
            let h: Vec<f32> = (1..6).map(|k| tone(&y[5 * sec..6 * sec], hz * k as f32)).collect();
            println!("howl {howl}: {l:.0?} harmonics {h:.0?} peak {:.2}", y.iter().fold(0.0f32, |a, x| a.max(x.abs())));
            last.push((l, h));
        }
        let (dry, wet) = (&last[0], &last[4]);
        assert!(wet.0[6] > dry.0[6] + 15.0, "it doesn't sustain");
        assert!(wet.1[1] > wet.1[0], "it doesn't climb to the octave");
        assert!(wet.0[8] < -60.0, "it goes on after the note");
    }

    #[test]
    fn the_line_hums_in_tune() {
        let y = play(6.0, |s| {
            let t = s.p.add_track("Hum", innards_song::TrackKind::Instrument, 0.0);
            s.p.set_instrument(t, &hum());
            t
        }, vec![Note::new(0.0, 8.0, 38, 0.8)], 0.0);
        let hz = 440.0 * 2f32.powf((38.0 - 69.0) / 12.0);
        let steady = &y[96_000..144_000];
        let h: Vec<f32> = (0..8).map(|k| tone(steady, hz * (k as f32 + 1.0) * 0.5)).collect();
        let l: Vec<f32> = y.chunks(12_000).map(rms).collect();
        println!("half steps of {hz:.1} Hz: {h:.0?}, quarter seconds {l:.0?}");
        assert!(h[1] > h[0] + 20.0, "the bridge should double the mains");
        assert!(l[24..].iter().all(|x| *x < -60.0), "off is off");
    }
}
