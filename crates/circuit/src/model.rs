//! The schematic: parts on an integer grid, joined by wires.
//!
//! Connectivity is geometric, like a drawn schematic: part terminals, wire
//! vertices and wire segments that touch the same grid point are one net. Two
//! wires that merely cross in the middle of both segments are NOT connected;
//! a wire vertex or terminal lying on another wire's segment is.

use serde::{Deserialize, Serialize};

pub type Pt = [i32; 2];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Circuit {
    pub name: String,
    #[serde(default)]
    pub blurb: String,
    pub parts: Vec<Part>,
    pub wires: Vec<Wire>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    /// Unique within the circuit; stable across edits.
    pub id: u32,
    /// "R1", "Q2" …
    pub label: String,
    pub kind: PartKind,
    pub at: Pt,
    /// Quarter turns clockwise, 0..4.
    #[serde(default)]
    pub rot: u8,
    /// Mirror left-right before rotating.
    #[serde(default)]
    pub flip: bool,
}

/// A polyline on the grid.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wire {
    pub points: Vec<Pt>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Taper {
    Linear,
    /// Audio taper: slow start.
    Log,
    ReverseLog,
}

/// Junction diode families: (is, n) pairs live in the solver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiodeKind {
    Silicon,
    Germanium,
    Schottky,
    RedLed,
    Zener5V1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BjtKind {
    /// Small-signal silicon, medium gain.
    Silicon,
    HighGain,
    /// Leaky, low gain, soft.
    Germanium,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TriodeKind {
    /// High-mu preamp valve (mu ≈ 100).
    HighMu,
    /// Medium-mu driver valve (mu ≈ 20).
    MediumMu,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PartKind {
    Resistor(f64),
    Capacitor(f64),
    Inductor(f64),
    /// Three terminals: a, wiper, b. Becomes a control port of the circuit
    /// node, named by the part's label; `set` (0..1) is its resting place.
    /// At 1 the wiper sits at `a`, at 0 at `b` (a volume control has the
    /// signal on `a` and ground on `b`). Pots and rheostats that share a
    /// label are ganged: one port moves them all, like a dual-gang pot.
    Pot { ohms: f64, taper: Taper, set: f64 },
    /// Two-terminal variable resistor, otherwise like `Pot`: 0 Ω at 0 and
    /// `ohms` at 1.
    Rheostat { ohms: f64, taper: Taper, set: f64 },
    Diode(DiodeKind),
    Npn(BjtKind),
    Pnp(BjtKind),
    Njf,
    Nmos,
    Pmos,
    Triode(TriodeKind),
    /// Single-pole gain-bandwidth-limited op-amp with output clamped to
    /// ±`rail` volts.
    OpAmp { rail: f64 },
    /// Ideal transformer, primary:secondary turns.
    Transformer { ratio: f64 },
    /// Two-terminal DC source.
    Battery(f64),
    /// One-terminal supply rail against ground.
    Rail(f64),
    Ground,
    /// Audio input: a voltage source of `volts` per unit of signal behind
    /// `ohms`. Becomes a signal port named by the part's label.
    Input { volts: f64, ohms: f64 },
    /// High-impedance probe: output = net voltage × `gain`, DC blocked by
    /// the solver if `ac` is set. Named by the part's label.
    Output { gain: f64, ac: bool },
    /// Voltage-controlled current source: p, n control; a, b output.
    /// I(a→b) = gm · (Vp − Vn), saturating smoothly at ±`imax` amps
    /// (an OTA with fixed bias).
    Ota { gm: f64, imax: f64 },
    /// Light-controlled resistor: a red light-emitting diode and a
    /// photoresistor in one dark case. The more current flows from + to -,
    /// the less resistance there is between a and b, a moment later.
    Opto {
        /// Ohms long after the light has gone out.
        dark: f64,
        /// Ohms with a steady 10 mA through the light.
        lit: f64,
        /// Seconds from putting out a steady light of 10 mA until the
        /// resistance is a hundred times `lit` (with nothing in parallel: it
        /// never exceeds `dark`). It climbs fast at first and then ever more
        /// slowly.
        fall: f64,
    },
}

/// An input port of the circuit as seen from the patch.
#[derive(Clone, Debug, PartialEq)]
pub struct PortInfo {
    pub part: u32,
    pub name: String,
    pub default: f32,
    pub min: f32,
    pub max: f32,
}

impl PartKind {
    /// Terminal names and positions relative to the part's centre, unrotated.
    /// Terminal order is the order the solver uses.
    pub fn terminals(&self) -> &'static [(&'static str, Pt)] {
        use PartKind::*;
        match self {
            Resistor(_) | Capacitor(_) | Inductor(_) | Rheostat { .. } => {
                &[("a", [-2, 0]), ("b", [2, 0])]
            }
            Diode(_) => &[("anode", [-2, 0]), ("cathode", [2, 0])],
            Battery(_) => &[("+", [0, -2]), ("-", [0, 2])],
            Pot { .. } => &[("a", [-2, 0]), ("wiper", [0, 2]), ("b", [2, 0])],
            Npn(_) => &[("b", [-2, 0]), ("c", [1, -2]), ("e", [1, 2])],
            Pnp(_) => &[("b", [-2, 0]), ("c", [1, 2]), ("e", [1, -2])],
            Njf | Nmos => &[("g", [-2, 0]), ("d", [1, -2]), ("s", [1, 2])],
            Pmos => &[("g", [-2, 0]), ("d", [1, 2]), ("s", [1, -2])],
            Triode(_) => &[("g", [-2, 0]), ("p", [0, -3]), ("k", [0, 3])],
            OpAmp { .. } => &[("+", [-3, 1]), ("-", [-3, -1]), ("out", [3, 0])],
            Transformer { .. } => &[
                ("p1", [-2, -2]),
                ("p2", [-2, 2]),
                ("s1", [2, -2]),
                ("s2", [2, 2]),
            ],
            Opto { .. } => &[("+", [-2, -2]), ("-", [-2, 2]), ("a", [2, -2]), ("b", [2, 2])],
            Ota { .. } => &[("p", [-3, 1]), ("n", [-3, -1]), ("a", [3, 0]), ("b", [0, 3])],
            Rail(_) => &[("v", [0, 1])],
            Ground => &[("0", [0, -1])],
            Input { .. } => &[("out", [2, 0])],
            Output { .. } => &[("in", [-2, 0])],
        }
    }

    /// Half-extents of the symbol on the grid, unrotated (for hit tests).
    pub fn half_size(&self) -> Pt {
        let (mut w, mut h) = (1, 1);
        for (_, p) in self.terminals() {
            w = w.max(p[0].abs());
            h = h.max(p[1].abs());
        }
        [w, h]
    }
}

impl Part {
    /// Absolute grid positions of the terminals.
    pub fn terminal_points(&self) -> Vec<Pt> {
        self.kind.terminals().iter().map(|(_, p)| self.place(*p)).collect()
    }
    /// Map a point in symbol space to the grid.
    pub fn place(&self, p: Pt) -> Pt {
        let [mut x, mut y] = p;
        if self.flip {
            x = -x;
        }
        for _ in 0..self.rot % 4 {
            (x, y) = (-y, x);
        }
        [self.at[0] + x, self.at[1] + y]
    }
    /// Is this part a control or signal input port of the node?
    pub fn is_port(&self) -> bool {
        self.is_control() || matches!(self.kind, PartKind::Input { .. })
    }
    /// Is this a pot or rheostat?
    pub fn is_control(&self) -> bool {
        matches!(self.kind, PartKind::Pot { .. } | PartKind::Rheostat { .. })
    }
}

impl Circuit {
    pub fn part(&self, id: u32) -> Option<&Part> {
        self.parts.iter().find(|p| p.id == id)
    }
    pub fn part_mut(&mut self, id: u32) -> Option<&mut Part> {
        self.parts.iter_mut().find(|p| p.id == id)
    }
    pub fn fresh_id(&self) -> u32 {
        let top = self.parts.iter().map(|p| p.id).max().unwrap_or(0);
        // Files may hold any number; then a gap will do.
        top.checked_add(1).or_else(|| (1..).find(|id| self.part(*id).is_none())).unwrap_or(1)
    }

    /// The same circuit with other ids than any in `old`, for putting it in
    /// the place of that one: what is kept by id, like charges and cables,
    /// must not go to a part that has nothing to do with it.
    pub fn renumbered_after(&self, old: &Circuit) -> Circuit {
        let mut new = self.clone();
        let ids: Vec<u32> = new.parts.iter().map(|p| p.id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        let most = u32::MAX - sorted.len() as u32;
        let first = old.parts.iter().map(|p| p.id).max().map_or(1, |top| if top < most { top + 1 } else { 1 });
        // Ports are in the order of the ids, so that stays.
        for (p, id) in new.parts.iter_mut().zip(ids) {
            p.id = first + sorted.partition_point(|x| *x < id) as u32;
        }
        new
    }

    /// Why this is more than anybody draws, if it is. Quick, whatever the
    /// size: ask before doing anything that looks at every pair of parts.
    pub fn too_large(&self) -> Option<String> {
        const MOST_PARTS: usize = 1500;
        const MOST_POINTS: usize = 8000;
        let points: usize = self.wires.iter().map(|w| w.points.len()).sum();
        (self.parts.len() > MOST_PARTS || points > MOST_POINTS)
            .then(|| format!("circuit is too large ({} parts, wires with {points} corners)", self.parts.len()))
    }

    /// Input ports of the circuit node: audio `Input`s first, then pots and
    /// rheostats, each in part-id order. Ports are addressed by position.
    /// A gang (several pots with one label) is a single port, listed as its
    /// first member.
    pub fn inputs(&self) -> Vec<PortInfo> {
        let mut parts: Vec<&Part> = self.parts.iter().filter(|p| p.is_port()).collect();
        parts.sort_by_key(|p| (!matches!(p.kind, PartKind::Input { .. }), p.id));
        let leads = |i: usize, p: &Part| {
            !p.is_control()
                || p.label.is_empty()
                || !parts[..i].iter().any(|q| q.is_control() && q.label == p.label)
        };
        parts
            .iter()
            .enumerate()
            .filter(|(i, p)| leads(*i, p))
            .map(|(_, p)| p)
            .map(|p| {
                let (default, min, max) = match p.kind {
                    PartKind::Pot { set, .. } | PartKind::Rheostat { set, .. } => {
                        (set as f32, 0.0, 1.0)
                    }
                    _ => (0.0, -1.0, 1.0),
                };
                PortInfo {
                    part: p.id,
                    name: p.label.clone(),
                    default,
                    min,
                    max,
                }
            })
            .collect()
    }

    /// Output ports: (part id, label) in part-id order.
    pub fn outputs(&self) -> Vec<(u32, String)> {
        let mut v: Vec<(u32, String)> = self
            .parts
            .iter()
            .filter(|p| matches!(p.kind, PartKind::Output { .. }))
            .map(|p| (p.id, p.label.clone()))
            .collect();
        v.sort_by_key(|p| p.0);
        v
    }
}
