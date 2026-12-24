//! What a part is, and what it is doing right now, in plain words.

use innards_circuit::PartKind;
use innards_circuit::model::{BjtKind, DiodeKind, Taper, TriodeKind};

use crate::parts::schematic::value::reading;

pub fn name(k: &PartKind) -> &'static str {
    use PartKind::*;
    match k {
        Resistor(_) => "Resistor",
        Capacitor(_) => "Capacitor",
        Inductor(_) => "Coil",
        Pot { .. } => "Potentiometer",
        Rheostat { .. } => "Variable resistor",
        Diode(DiodeKind::RedLed) => "Light-emitting diode",
        Diode(DiodeKind::Zener5V1) => "Zener diode",
        Diode(_) => "Diode",
        Npn(_) => "NPN transistor",
        Pnp(_) => "PNP transistor",
        Njf => "Junction FET",
        Nmos => "N-channel MOSFET",
        Pmos => "P-channel MOSFET",
        Triode(_) => "Valve (triode)",
        OpAmp { .. } => "Op-amp",
        Transformer { .. } => "Transformer",
        Opto { .. } => "Light-controlled resistor",
        Battery(_) => "Battery",
        Rail(_) => "Supply",
        Ground => "Ground",
        Input { .. } => "Input",
        Output { .. } => "Output",
        Ota { .. } => "Transconductance amp",
    }
}

/// One sentence for the palette.
pub fn purpose(k: &PartKind) -> &'static str {
    use PartKind::*;
    match k {
        Resistor(_) => "Holds back current. Two in a row divide a voltage.",
        Capacitor(_) => "Stores charge: lets changes through and blocks steady voltage.",
        Inductor(_) => "Keeps a current going: lets steady current through and resists changes.",
        Pot { .. } => "A resistor with a sliding contact. Becomes a knob of the device.",
        Rheostat { .. } => "A resistor that a knob sets.",
        Diode(DiodeKind::RedLed) => "A diode that shines when current flows; clips later than others.",
        Diode(DiodeKind::Zener5V1) => "Also conducts backwards, from 5.1 V on: holds a voltage steady.",
        Diode(_) => "Lets current through one way only.",
        Npn(_) => "A small current into the base lets a big one through from collector to emitter.",
        Pnp(_) => "An NPN transistor upside down: a small current out of the base opens it.",
        Njf => "The voltage on the gate squeezes the channel. Needs no gate current.",
        Nmos => "Conducts once the gate is well above the source.",
        Pmos => "Conducts once the gate is well below the source.",
        Triode(_) => "Electrons fly from a hot cathode to the plate; the grid between them is the tap.",
        OpAmp { .. } => "Amplifies the difference of its inputs enormously; feedback tames it.",
        Transformer { .. } => "Two coils on one core: trades voltage for current.",
        Opto { .. } => "A light shines on a photoresistor in a dark case: quick to wake, slow to forget.",
        Battery(_) => "A steady voltage between two points.",
        Rail(_) => "A steady voltage against ground.",
        Ground => "The point all voltages are measured from.",
        Input { .. } => "Where the signal comes in.",
        Output { .. } => "Where the signal is picked up.",
        Ota { .. } => "Turns a voltage difference into a current.",
    }
}

/// Models to choose from: names and kinds.
pub fn models(k: &PartKind) -> Vec<(&'static str, PartKind)> {
    use PartKind::*;
    let diodes = [
        ("Silicon", DiodeKind::Silicon),
        ("Germanium", DiodeKind::Germanium),
        ("Schottky", DiodeKind::Schottky),
        ("Red LED", DiodeKind::RedLed),
        ("Zener 5.1 V", DiodeKind::Zener5V1),
    ];
    let bipolar = [("Silicon", BjtKind::Silicon), ("High gain", BjtKind::HighGain), ("Germanium", BjtKind::Germanium)];
    match k {
        Diode(_) => diodes.map(|(n, d)| (n, Diode(d))).into(),
        Npn(_) => bipolar.map(|(n, b)| (n, Npn(b))).into(),
        Pnp(_) => bipolar.map(|(n, b)| (n, Pnp(b))).into(),
        Triode(_) => vec![("High gain", Triode(TriodeKind::HighMu)), ("Medium gain", Triode(TriodeKind::MediumMu))],
        Njf | Nmos | Pmos => vec![("N junction", Njf), ("N-channel MOS", Nmos), ("P-channel MOS", Pmos)],
        Pot { ohms, taper, set } => tapers(*taper).map(|(n, t)| (n, Pot { ohms: *ohms, taper: t, set: *set })).into(),
        Rheostat { ohms, taper, set } => {
            tapers(*taper).map(|(n, t)| (n, Rheostat { ohms: *ohms, taper: t, set: *set })).into()
        }
        _ => vec![],
    }
}

fn tapers(_: Taper) -> [(&'static str, Taper); 3] {
    [("Even", Taper::Linear), ("Audio", Taper::Log), ("Reverse audio", Taper::ReverseLog)]
}

const LEAK: f32 = 1e-6;

/// What the part is doing. `v` holds voltage and inward current of every
/// terminal in the part's order.
pub fn now(k: &PartKind, v: &[(f32, f32)], turn: f32) -> String {
    use PartKind::*;
    let volts = |x: f32| reading(x.abs() as f64, "V");
    let amps = |x: f32| reading(x.abs() as f64, "A");
    let across = |a: usize, b: usize| v[a].0 - v[b].0;
    if v.len() < k.terminals().len() {
        return purpose(k).into();
    }
    match k {
        Resistor(_) => format!("{} across it push {} through.", volts(across(0, 1)), amps(v[0].1)),
        Rheostat { .. } => format!("Turned to {:.0} %: {} flow through it.", turn * 100.0, amps(v[0].1)),
        Capacitor(_) => {
            let (u, i) = (across(0, 1), v[0].1);
            match u * i {
                p if i.abs() < 1e-7 || p == 0.0 => format!("Charged to {} and at rest: no steady current gets past it.", volts(u)),
                p if p > 0.0 => format!("Filling up with {}, now at {}.", amps(i), volts(u)),
                _ => format!("Giving back {}, now at {}.", amps(i), volts(u)),
            }
        }
        Inductor(_) => {
            let grows = across(0, 1) * v[0].1 > 0.0;
            let how = if grows { "building up its field" } else { "living off its field" };
            format!("{} flow, {how}.", amps(v[0].1))
        }
        Pot { .. } => format!(
            "The wiper is {:.0} % of the way up and picks off {} of the {} at the top.",
            turn * 100.0,
            volts(v[1].0),
            volts(v[0].0)
        ),
        Diode(kind) => diode(*kind, across(0, 1), v[0].1),
        Npn(_) => bipolar(across(0, 2), across(1, 2), v[0].1, v[1].1, ["into", "above"]),
        Pnp(_) => bipolar(-across(0, 2), -across(1, 2), -v[0].1, -v[1].1, ["out of", "below"]),
        Njf => {
            let (gate, i) = (across(0, 2), v[1].1.abs());
            if i < LEAK {
                format!("The gate at −{} pinches the channel shut.", volts(gate))
            } else {
                format!("The gate sits {} from the source and leaves the channel open for {}.", volts(gate), amps(i))
            }
        }
        Nmos | Pmos => {
            let (gate, i) = (across(0, 2), v[1].1.abs());
            let state = if i < LEAK { "too little to open the channel".into() } else { format!("enough to let {} flow", amps(i)) };
            format!("{} between gate and source: {state}.", volts(gate))
        }
        Triode(_) => {
            let (grid, i) = (across(0, 2), v[1].1.abs());
            if i < LEAK {
                return "The grid turns all electrons back: no current.".into();
            }
            let side = if grid < 0.0 { "below" } else { "above" };
            format!(
                "Electrons boil off the glowing cathode and fly to the plate: {}. The grid, {} {side} the cathode, holds the rest back.",
                amps(i),
                volts(grid)
            )
        }
        OpAmp { rail } => {
            let (gap, out) = (across(0, 1), v[2].0);
            if out.abs() > 0.97 * *rail as f32 {
                format!("The output has hit its limit of {}; it can't keep up.", volts(out))
            } else {
                format!("Holds its output at {} to keep both inputs equal: {} apart.", signed(out), volts(gap))
            }
        }
        Ota { .. } => format!("{} between its inputs make {} flow at the output.", volts(across(0, 1)), amps(v[2].1)),
        Transformer { .. } => format!("{} on the left become {} on the right.", volts(across(0, 1)), volts(across(2, 3))),
        Opto { .. } => {
            let light = if v[0].1 > LEAK { format!("{} make it shine", amps(v[0].1)) } else { "It is dark".into() };
            let (u, i) = (across(2, 3).abs(), v[2].1.abs());
            // Too little to tell voltage and current from rounding dust.
            if u < 1e-3 || i < 1e-10 {
                format!("{light}. Nothing flows through the resistor just now.")
            } else {
                format!("{light}, and the resistor stands at {}.", reading((u / i) as f64, "Ω"))
            }
        }
        Battery(_) | Rail(_) => format!("Delivers {}.", amps(v[0].1)),
        Ground => "The point all voltages are measured from.".into(),
        Input { .. } => format!("The signal is at {} and drives {} into the circuit.", signed(v[0].0), amps(v[0].1)),
        Output { .. } => format!("Listens to {} without drawing any current.", signed(v[0].0)),
    }
}

fn signed(v: f32) -> String {
    reading(v as f64, "V")
}

fn diode(kind: DiodeKind, u: f32, i: f32) -> String {
    let (volts, amps) = (reading(u.abs() as f64, "V"), reading(i.abs() as f64, "A"));
    match (u > 0.0, i.abs() > LEAK) {
        (true, true) if kind == DiodeKind::RedLed => format!("Open and shining: {amps} flow, and {volts} are lost on the way."),
        (true, true) => format!("Open: {amps} flow the way it points, and {volts} are lost on the way."),
        (true, false) => format!("Almost shut: {volts} are not enough to open it yet."),
        (false, true) => format!("Broken through: it holds {volts} backwards while {amps} flow."),
        (false, false) => format!("Shut: it holds back {volts}, as current can't flow against its arrow."),
    }
}

fn bipolar(base: f32, room: f32, ib: f32, ic: f32, [into, above]: [&str; 2]) -> String {
    let (volts, small, big) = (reading(base.abs() as f64, "V"), reading(ib.abs() as f64, "A"), reading(ic.abs() as f64, "A"));
    if ic < LEAK {
        return if base > 0.0 {
            format!("Shut: the base is only {volts} {above} the emitter. It opens at about 0.6 V.")
        } else {
            format!("Shut: the base is on the wrong side of the emitter by {volts}.")
        };
    }
    if room < 0.15 {
        return format!("Wide open: {big} flow, and more base current ({small}) can't let any more through.");
    }
    let times = ic / ib.max(1e-9);
    let times = if times > 1000.0 { "far more".into() } else { format!("{times:.0} times as much") };
    format!("{small} {into} the base let {big} through from collector to emitter: {times}. That is how it amplifies.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transistor_explains_itself() {
        let k = PartKind::Npn(BjtKind::Silicon);
        let on = now(&k, &[(0.65, 1e-5), (5.0, 1.4e-3), (0.0, -1.41e-3)], 0.0);
        assert!(on.contains("10.0 µA into the base") && on.contains("140 times"), "{on}");
        let off = now(&k, &[(0.3, 0.0), (9.0, 1e-9), (0.0, 0.0)], 0.0);
        assert!(off.starts_with("Shut") && off.contains("300 mV above"), "{off}");
        let full = now(&k, &[(0.7, 1e-4), (0.05, 2e-3), (0.0, -2.1e-3)], 0.0);
        assert!(full.starts_with("Wide open"), "{full}");
    }

    #[test]
    fn a_light_controlled_resistor_tells_its_resistance() {
        let k = PartKind::Opto { dark: 10e6, lit: 1e3, fall: 0.2 };
        let on = now(&k, &[(1.7, 5e-3), (0.0, -5e-3), (1.0, 5e-4), (0.0, -5e-4)], 0.0);
        assert_eq!(on, "5.00 mA make it shine, and the resistor stands at 2.00 kΩ.");
        let off = now(&k, &[(0.0, 0.0), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0)], 0.0);
        assert!(off.starts_with("It is dark."), "{off}");
    }

    #[test]
    fn every_part_has_words() {
        for s in innards_circuit::stock::all() {
            for p in &s.circuit.parts {
                let n = p.kind.terminals().len();
                assert!(now(&p.kind, &vec![(1.0, 1e-3); n], 0.5).ends_with('.'));
                assert!(now(&p.kind, &[], 0.5).ends_with('.'));
            }
        }
    }
}
