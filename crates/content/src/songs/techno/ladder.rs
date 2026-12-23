//! The acid box of "Ceiling Rain": the stock squelch with its filter pulled
//! out and a circuit put in. The circuit is the factory diode ladder after an
//! evening with a soldering iron:
//!
//! * C5 sits in the resonance path. The ladder normally feeds its whole output
//!   back, so turning up the squelch thins out the bass. The capacitor keeps
//!   the lows out of the loop and they stay.
//! * C6, R11 and "Bridge" leak the oscillator into the cutoff transistor. The
//!   filter then trembles at the pitch of the note: a growl that knows which
//!   key is held.

use std::sync::Arc;

use innards_circuit::model::{Circuit, Part, PartKind, Pt, Taper, Wire};
use innards_circuit::stock;
use innards_engine::{NodeKind, ParamSpec, Patch, PatchBuilder, Unit, View};

/// Squelch, rewired. Knobs as before, plus `growl`.
pub fn leaky_squelch() -> Arc<Patch> {
    let mut p = (*innards_devices::patch("squelch").expect("stock device")).clone();
    p.name = "Leaky squelch".into();
    p.meta.blurb = "Squelch with a real diode ladder in its filter and two repairs nobody asked for: \
                    one keeps the bass, one makes it growl. Open filter, then ladder."
        .into();
    let socket = p.nodes.iter_mut().find(|n| n.label == "filter").expect("squelch has a filter");
    socket.kind = NodeKind::Sub(filter());
    for s in &mut p.meta.sections {
        if s.title == "Filter" {
            s.title = "Ladder".into();
            s.view = View::Circuit;
            s.params.push("growl".into());
            s.source = Some("filter/ladder".into());
        }
    }
    Arc::new(p)
}

/// Same sockets as the filter it replaces: sound, cutoff in Hz, and the
/// resonance that accents add.
fn filter() -> Arc<Patch> {
    let mut b = PatchBuilder::new("filter");
    let (x, hz, extra) = (b.input("in"), b.input("cutoff"), b.input("more resonance"));
    let percent = |name: &str, at: f32, doc: &str| ParamSpec::new(name, at, 0.0, 1.0).unit(Unit::Percent).doc(doc);
    let res = b.knob(percent("resonance", 0.72, "The squelch: from round to rubbery to a whistle."));
    let push = b.knob(percent("push", 0.3, "Level into the ladder: more push, more rubber."));
    let growl = b.knob(percent("growl", 0.0, "Lets the oscillator leak into the cutoff: a hoarse edge, then a second voice."));

    let pot = b.instance1("hz to pot", &hz_to_pot(), &[hz]);
    let res = b.add(res, extra);
    let turn = b.scale(res, 0.62);
    let turn = b.offset(turn, 0.36);
    // Just short of singing by itself, and shorter the higher it is tuned.
    let short = b.scale(pot, -0.05);
    let most = b.offset(short, 0.965);
    let zero = b.konst(0.0);
    let turn = b.clamp(turn, zero, most);
    let turn = b.label(turn, "resonance pot");
    let hot = b.scale(push, 0.75);
    let hot = b.offset(hot, 0.25);
    let hot = b.label(hot, "drive pot");
    // The rheostat growls when it gets smaller.
    let open = b.scale(growl, -0.9);
    let open = b.offset(open, 1.0);
    let open = b.label(open, "bridge pot");
    let y = b.circuit(
        "ladder",
        &Arc::new(leaky_ladder()),
        1,
        &[("In", x), ("Drive", hot), ("Cutoff", pot), ("Resonance", turn), ("Bridge", open)],
    );
    // Resonance and a low drive pot both cost level; give it back.
    let more = b.scale(res, 0.9);
    let more = b.offset(more, 0.5);
    let y = b.mul(y.first(), more);
    let calm = b.scale(push, -0.9);
    let calm = b.offset(calm, 1.6);
    let y = b.mul(y, calm);
    let y = b.label(y, "makeup");
    b.output("out", y);
    b.build()
}

/// Where the cutoff pot must stand for the ladder to peak at a frequency.
/// Measured on the circuit: 151, 1810 and 12 180 Hz at 0.2, 0.6 and 1. It stops
/// near 5 kHz: a ladder that whistles above that only hurts.
fn hz_to_pot() -> Arc<Patch> {
    let mut b = PatchBuilder::new("hz to pot");
    let hz = b.input("hz");
    let oct = b.log2(hz);
    let a = b.offset(oct, -7.24);
    let c = b.offset(oct, -10.82);
    let line = b.scale(a, 0.1117);
    let curve = b.mul(a, c);
    let curve = b.scale(curve, 0.00534);
    let at = b.add(line, curve);
    let at = b.offset(at, 0.2);
    let (zero, top) = (b.konst(0.0), b.konst(0.78));
    let at = b.clamp(at, zero, top);
    b.output("pot", at);
    b.build()
}

/// The factory diode ladder with four parts added by hand.
pub fn leaky_ladder() -> Circuit {
    let mut c = stock::by_key("diode-ladder").expect("factory circuit").circuit;
    c.name = "Leaky ladder".into();
    c.blurb = "The diode ladder after a long night with a soldering iron. C5 keeps the bass out of the \
               resonance path, so it stays while the filter screams. C6, R11 and Bridge leak the input into \
               the cutoff transistor Q3: the filter growls at the pitch of the note."
        .into();
    // C5 takes the place of the first piece of wire behind the resonance pot.
    let feedback = c.wires.iter_mut().find(|w| w.points.first() == Some(&[70, 30])).expect("the resonance wiper");
    feedback.points.remove(0);
    solder(&mut c, "C5", PartKind::Capacitor(470e-9), [68, 30]);

    wire(&mut c, &[[15, 40], [15, 62], [16, 62]]);
    solder(&mut c, "C6", PartKind::Capacitor(1e-6), [18, 62]);
    wire(&mut c, &[[20, 62], [22, 62]]);
    solder(&mut c, "R11", PartKind::Resistor(22e3), [24, 62]);
    wire(&mut c, &[[26, 62], [28, 62]]);
    solder(&mut c, "Bridge", PartKind::Rheostat { ohms: 1e6, taper: Taper::Log, set: 1.0 }, [30, 62]);
    wire(&mut c, &[[32, 62], [35, 62], [35, 50]]);
    c
}

fn solder(c: &mut Circuit, label: &str, kind: PartKind, at: Pt) {
    let id = c.fresh_id();
    c.parts.push(Part { id, label: label.into(), kind, at, rot: 0, flip: false });
}

fn wire(c: &mut Circuit, points: &[Pt]) {
    c.wires.push(Wire { points: points.to_vec() });
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_circuit::CircuitSim;

    const SR: f32 = 48_000.0;

    /// Level of harmonic `k` of a 98 Hz saw behind the circuit, dB.
    fn harmonics(c: &Circuit, resonance: f32, bridge: f32) -> Vec<f32> {
        let mut sim = CircuitSim::new(c, SR, 1).expect("solvable");
        let n = 24_000;
        let saw: Vec<f32> = (0..n).map(|i| (i as f32 * 98.0 / SR).fract() * 2.0 - 1.0).collect();
        let ports: Vec<Vec<f32>> = c
            .inputs()
            .iter()
            .map(|p| match p.name.as_str() {
                "In" => saw.clone(),
                "Drive" => vec![1.0; n],
                "Cutoff" => vec![0.45; n],
                "Resonance" => vec![resonance; n],
                _ => vec![bridge; n],
            })
            .collect();
        let mut out = vec![0.0; n];
        for (at, chunk) in out.chunks_mut(64).enumerate() {
            let ins: Vec<&[f32]> = ports.iter().map(|p| &p[at * 64..at * 64 + chunk.len()]).collect();
            sim.process(&ins, &mut [chunk]);
        }
        assert_eq!(sim.newton_stats().unconverged, 0);
        (1..9)
            .map(|k| {
                let w = std::f32::consts::TAU * 98.0 * k as f32 / SR;
                let (re, im) = out[n / 2..].iter().enumerate().fold((0.0, 0.0), |(re, im), (i, x)| {
                    (re + x * (w * i as f32).cos(), im + x * (w * i as f32).sin())
                });
                10.0 * ((re * re + im * im).max(1e-12)).log10()
            })
            .collect()
    }

    #[test]
    fn the_capacitor_keeps_the_bass() {
        let stock = stock::by_key("diode-ladder").expect("factory circuit").circuit;
        let gain = harmonics(&leaky_ladder(), 0.95, 1.0)[0] - harmonics(&stock, 0.95, 1.0)[0];
        assert!(gain > 5.0, "only {gain} dB more bass");
    }

    #[test]
    fn the_bridge_changes_the_colour() {
        let (off, on) = (harmonics(&leaky_ladder(), 0.85, 1.0), harmonics(&leaky_ladder(), 0.85, 0.2));
        let change = off.iter().zip(&on).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(change > 5.0, "{off:?} {on:?}");
    }

    #[test]
    fn faceplate_and_wiring_fit() {
        let p = leaky_squelch();
        let knobs = innards_song::Device::new(1, p.clone()).param_specs();
        assert!(p.meta.sections.iter().flat_map(|s| &s.params).all(|k| knobs.iter().any(|s| s.name == *k)));
        assert_eq!(innards_circuit::nets(&leaky_ladder()).warnings, []);
    }
}
