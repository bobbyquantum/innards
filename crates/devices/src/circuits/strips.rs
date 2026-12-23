//! Circuits for whole tracks and buses, in stereo: valve colour, transistor
//! colour and a compressor.

use std::sync::Arc;

use innards_circuit::{Circuit, PartKind, Pt, Wire as Copper};
use innards_engine::{ParamSpec, Patch, PatchBuilder, Sig, View};

use super::parts::*;
use crate::Preset;

fn output() -> ParamSpec {
    db("output", 0.0, -24.0, 12.0, "Level into the mix.")
}

// ---- colour --------------------------------------------------------------

fn drive_knob() -> ParamSpec {
    db("drive", 6.0, -12.0, 24.0, "Level into the circuit: a little weight, a warm glow, or open distortion. The output is turned down to match.")
}

/// Two channels through one stage each, turned down again as far as they
/// were turned up, or less where the stage itself holds them back.
fn stage(title: &str, key: &str, pots: &[(&str, f32)], volts: f32, squash: &[(f32, f32)]) -> Arc<Patch> {
    let mut b = PatchBuilder::new(title);
    let x = b.stereo_in();
    let drive = b.knob(drive_knob());
    let into = factor(&mut b, drive);
    let into = b.scale(into, volts);
    let into = b.label(into, "into the circuit");
    let back = b.curve(drive, squash);
    let back = factor(&mut b, back);
    // One stage alone turns the wave upside down. Mixed with the clean
    // sound that would cancel it, so it is turned back here.
    let back = b.scale(back, -1.0);
    let back = b.label(back, "and back, right way up");
    let circuit = schematic(key);
    let mut side = |name: &str, x: Sig| {
        let hot = b.mul(x, into);
        let mut w = wires! { "In": hot };
        w.extend(pots.iter().map(|(p, v)| (p.to_string(), Wire::Fixed(*v))));
        let y = b.solder(name, &circuit, FINE, w).first();
        b.mul(y, back)
    };
    let y = Stereo { l: side("left", x.l), r: side("right", x.r) };
    b.stereo_out(y);
    finish(b)
}

fn colour(mut b: PatchBuilder, inner: &Arc<Patch>) -> Arc<Patch> {
    let x = b.stereo_in();
    let y = b.stage("circuit", inner, x, &[]);
    let y = b.effect("tone", "eq8", y, wires! {
        "low freq": 120.0, "low gain": db("weight", 0.0, -9.0, 9.0, "Bass after the circuit."),
        "high freq": 6000.0, "high gain": db("air", 0.0, -9.0, 9.0, "Treble after the circuit."),
    });
    let dry = b.instep("clean", x, "circuit:2");
    let mix = b.knob(mix(1.0));
    let y = b.blend("dry / wet", dry, y, mix);
    let g = b.knob(output());
    let y = b.level("volume", y, g);
    b.stereo_out(y);
    b.section("circuit", View::Circuit, &["drive"], Some("circuit/left"));
    b.section("tone", View::Eq, &["weight", "air"], Some("tone"));
    b.section("out", View::Knobs, &["mix", "output"], None);
    finish(b)
}

pub fn valves() -> Arc<Patch> {
    let b = device("Valve Colour", "distortion", "One glowing valve per side: roundness and weight for a voice, a bass or a whole mix.", 0.08);
    let inner = stage("valve stage", "triode-preamp", &[("Drive", 0.6), ("Level", 0.8)], 1.0, &[(-12.0, 13.8), (6.0, -4.2), (15.0, -12.0), (24.0, -17.0)]);
    colour(b, &inner)
}

pub fn valves_presets() -> Vec<Preset> {
    vec![
        Preset::new("warm glow", &["valve", "warm", "bus"], &[("drive", 6.0)]),
        Preset::new("vocal weight", &["valve", "voice", "body"], &[("drive", 9.0), ("weight", 1.5), ("air", 1.0)]),
        Preset::new("bass bloom", &["valve", "bass", "thick"], &[("drive", 13.0), ("weight", 1.0)]),
        Preset::new("hot bottle", &["valve", "distortion", "drums"], &[("drive", 19.0), ("mix", 0.6)]),
        Preset::new("mix cushion", &["valve", "master", "subtle"], &[("drive", 2.0), ("air", 0.5)]),
        Preset::new("burnt", &["valve", "distortion", "effect"], &[("drive", 24.0), ("weight", -2.0), ("air", 2.0)]),
    ]
}

pub fn transistors() -> Arc<Patch> {
    let b = device("Transistor Colour", "distortion", "One field-effect transistor per side: cleaner and closer than a valve, with the same lean.", 0.45);
    let inner = stage("transistor stage", "jfet-boost", &[("Boost", 0.6), ("Level", 0.8)], 0.5, &[(-12.0, 16.8), (6.0, -1.2), (15.0, -10.1), (24.0, -17.3)]);
    colour(b, &inner)
}

pub fn transistors_presets() -> Vec<Preset> {
    vec![
        Preset::new("clean lift", &["transistor", "subtle", "bus"], &[("drive", 6.0)]),
        Preset::new("snare snap", &["transistor", "drums", "bright"], &[("drive", 16.0), ("air", 2.0)]),
        Preset::new("close voice", &["transistor", "voice", "present"], &[("drive", 12.0), ("weight", -1.0), ("air", 2.0)]),
        Preset::new("bass edge", &["transistor", "bass", "growl"], &[("drive", 18.0), ("weight", 2.0), ("mix", 0.7)]),
        Preset::new("mix paint", &["transistor", "master", "subtle"], &[("drive", 3.0)]),
        Preset::new("overcooked", &["transistor", "distortion", "effect"], &[("drive", 24.0), ("air", -2.0)]),
    ]
}

// ---- compressor ----------------------------------------------------------

/// Two copies of a mono circuit on one board, their pots ganged, with a
/// strap between the two points at `node`. The strap runs down past the
/// right edge of the drawing.
fn strapped(mono: &Circuit, node: Pt) -> Circuit {
    let edge = |k: usize, far: fn(i32, i32) -> i32| {
        mono.parts.iter().flat_map(|p| p.terminal_points()).chain(mono.wires.iter().flat_map(|w| w.points.clone())).map(|p| p[k]).reduce(far).unwrap_or(0)
    };
    let down = edge(1, i32::max) - edge(1, i32::min) + 16;
    let first = mono.parts.iter().map(|p| p.id).max().unwrap_or(0) + 1;
    let mut both = mono.clone();
    for (k, p) in mono.parts.iter().enumerate() {
        let port = matches!(p.kind, PartKind::Input { .. } | PartKind::Output { .. });
        let mut twin = p.clone();
        twin.id = first + p.id;
        twin.at[1] += down;
        if port {
            twin.label = format!("{} right", p.label);
            both.parts[k].label = format!("{} left", p.label);
        } else if !p.is_control() {
            twin.label = format!("{}b", p.label);
        }
        both.parts.push(twin);
    }
    for w in &mono.wires {
        both.wires.push(Copper { points: w.points.iter().map(|p| [p[0], p[1] + down]).collect() });
    }
    let x = edge(0, i32::max) + 6;
    let [nx, ny] = node;
    both.wires.push(Copper { points: vec![[nx, ny], [x, ny], [x, ny + down], [nx, ny + down]] });
    both
}

/// Where the FET compressor's detector meets the transistor's gate.
const GATE: Pt = [86, 28];

pub fn fetcomp() -> Arc<Patch> {
    let mut b = device("Transistor Compressor", "dynamics", "Grabs like nothing else: a transistor shorts the signal to ground as soon as it gets loud. Drums, voices and bass jump forward.", 0.56);
    let x = b.stereo_in();
    let squeeze = dial("squeeze", 5.0, "Pushes the sound into the compressor; the output stays where it is.");
    let input = b.turn(squeeze.clone(), 0.4, 0.85);
    let attack = b.turn(dial("attack", 3.0, "How fast it grabs: 0 flattens every click, 10 lets the hit through."), 0.0, 1.0);
    let release = b.turn(dial("release", 4.0, "How fast it lets go: 0 pumps and breathes, 10 holds on."), 0.0, 1.0);
    let mut pair = strapped(&schematic("fet-compressor"), GATE);
    pair.name = "FET Compressor, Stereo Pair".into();
    pair.blurb = "Two FET compressors on one board. The strap between their detectors makes both sides duck together, so the picture stays put.".into();
    let c = b.solder("compressor", &Arc::new(pair), FINE, wires! {
        "In left": x.l, "In right": x.r, "Input": input, "Attack": attack, "Release": release, "Output": 0.8,
    });
    let y = Stereo { l: c.out("Out left"), r: c.out("Out right") };
    let squeeze = b.knob(squeeze);
    let back = b.curve(squeeze, &[(0.0, 4.7), (1.7, 1.1), (5.5, -5.3), (10.0, -6.9)]);
    let back = b.label(back, "even level");
    let y = b.level("makeup", y, back);
    let dry = b.instep("clean", x, "circuit:2");
    let mix = b.knob(percent("mix", 1.0, "Down from 100 % the untouched sound comes back: thick and still alive."));
    let y = b.blend("dry / wet", dry, y, mix);
    let g = b.knob(output());
    let y = b.level("volume", y, g);
    b.stereo_out(y);
    b.section("compressor", View::Circuit, &["squeeze", "attack", "release"], Some("compressor"));
    b.section("out", View::Knobs, &["mix", "output"], None);
    finish(b)
}

pub fn fetcomp_presets() -> Vec<Preset> {
    vec![
        Preset::new("drum bus slam", &["drums", "bus", "punch"], &[("squeeze", 6.0), ("attack", 5.0), ("release", 2.0)]),
        Preset::new("parallel crush", &["drums", "parallel", "thick"], &[("squeeze", 9.0), ("attack", 1.0), ("release", 1.5), ("mix", 0.35)]),
        Preset::new("voice up front", &["voice", "present", "fast"], &[("squeeze", 5.5), ("attack", 3.0), ("release", 4.0)]),
        Preset::new("bass anchor", &["bass", "even", "steady"], &[("squeeze", 5.5), ("attack", 4.0), ("release", 5.0)]),
        Preset::new("snare crack", &["snare", "attack", "punch"], &[("squeeze", 5.5), ("attack", 8.0), ("release", 3.0)]),
        Preset::new("room breathing", &["drums", "room", "pump"], &[("squeeze", 8.0), ("attack", 0.0), ("release", 0.0)]),
        Preset::new("gentle hold", &["bus", "subtle", "glue"], &[("squeeze", 4.0), ("attack", 6.0), ("release", 6.0)]),
    ]
}
