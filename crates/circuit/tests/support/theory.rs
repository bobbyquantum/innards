//! Small-signal theory to hold the simulator against: textbook nodal
//! analysis with complex numbers, one frequency at a time. Knows resistors,
//! capacitors, coils, pots and ideal single-pole op-amps; diodes are off.

use innards_circuit::model::PartKind::*;
use innards_circuit::{Circuit, nets, pot_ohms};

#[derive(Clone, Copy, Debug)]
struct C(f64, f64);

impl C {
    fn add(self, o: C) -> C {
        C(self.0 + o.0, self.1 + o.1)
    }
    fn sub(self, o: C) -> C {
        C(self.0 - o.0, self.1 - o.1)
    }
    fn mul(self, o: C) -> C {
        C(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn div(self, o: C) -> C {
        let d = o.0 * o.0 + o.1 * o.1;
        C((self.0 * o.0 + self.1 * o.1) / d, (self.1 * o.0 - self.0 * o.1) / d)
    }
    fn abs(self) -> f64 {
        self.0.hypot(self.1)
    }
}

/// Gain in dB from the first input to output number `out` with pots at
/// `at(label)`.
pub fn gain_db(c: &Circuit, at: impl Fn(&str) -> f64, out: usize, hz: f64) -> f64 {
    let w = std::f64::consts::TAU * hz;
    let netlist = nets(c);
    let n = netlist.count;
    let mut y = vec![vec![C(0.0, 0.0); n + 1]; n];
    let mut stamp = |a: usize, b: usize, g: C| {
        for (i, j, k) in [(a, a, 1.0), (b, b, 1.0), (a, b, -1.0), (b, a, -1.0)] {
            y[i][j] = y[i][j].add(C(k * g.0, k * g.1));
        }
    };
    let input = c.parts.iter().filter(|p| matches!(p.kind, Input { .. })).map(|p| p.id).min();
    let mut sources = Vec::new();
    let mut amps = Vec::new();
    for (p, t) in c.parts.iter().zip(&netlist.terminals) {
        match &p.kind {
            Resistor(r) => stamp(t[0], t[1], C(1.0 / r, 0.0)),
            Capacitor(f) => stamp(t[0], t[1], C(0.0, w * f)),
            Inductor(l) => stamp(t[0], t[1], C(0.0, -1.0 / (w * l))),
            Pot { ohms, taper, .. } => {
                let (a, b) = pot_ohms(*ohms, *taper, at(&p.label));
                stamp(t[0], t[1], C(1.0 / a, 0.0));
                stamp(t[1], t[2], C(1.0 / b, 0.0));
            }
            Rheostat { ohms, taper, .. } => {
                let (_, b) = pot_ohms(*ohms, *taper, at(&p.label));
                stamp(t[0], t[1], C(1.0 / b, 0.0));
            }
            Input { volts, ohms } => {
                stamp(t[0], 0, C(1.0 / ohms, 0.0));
                if Some(p.id) == input {
                    sources.push((t[0], volts / ohms));
                }
            }
            Rail(_) => stamp(t[0], 0, C(10.0, 0.0)),
            OpAmp { .. } => amps.push((t[0], t[1], t[2])),
            Diode(_) | Ground | Output { .. } => {}
            other => panic!("no theory for {other:?}"),
        }
    }
    // Output stage: 75 Ω behind A(s) · (v+ − v−), A(s) = GBW / (jf).
    for (plus, minus, o) in amps {
        let a = C(0.0, -3.0e6 / hz / 75.0);
        y[o][o] = y[o][o].add(C(1.0 / 75.0, 0.0));
        y[o][plus] = y[o][plus].sub(a);
        y[o][minus] = y[o][minus].add(a);
    }
    for (node, amps) in sources {
        y[node][n].0 += amps;
    }
    for v in &mut y[0] {
        *v = C(0.0, 0.0);
    }
    y[0][0] = C(1.0, 0.0);
    // Gauss–Jordan.
    for k in 0..n {
        let best = (k..n).max_by(|i, j| y[*i][k].abs().total_cmp(&y[*j][k].abs())).unwrap();
        y.swap(k, best);
        let pivot = y[k].clone();
        for (r, row) in y.iter_mut().enumerate() {
            if r != k {
                let f = row[k].div(pivot[k]);
                for (v, p) in row.iter_mut().zip(&pivot) {
                    *v = v.sub(f.mul(*p));
                }
            }
        }
    }
    let mut outs: Vec<(u32, usize, f64)> = (c.parts.iter().zip(&netlist.terminals))
        .filter_map(|(p, t)| match p.kind {
            Output { gain, .. } => Some((p.id, t[0], gain)),
            _ => None,
        })
        .collect();
    outs.sort_by_key(|o| o.0);
    let (_, node, gain) = outs[out];
    // The 4 Hz DC blocker.
    let block = 1.0 / (1.0 + (4.0 / hz).powi(2)).sqrt();
    20.0 * (y[node][n].div(y[node][node]).abs() * gain * block).log10()
}
