//! Handing a circuit's electrical state to a twin, for the bench: it runs
//! its own copy of the circuit in slow motion from where the real one was.

use super::CircuitSim;

impl CircuitSim {
    /// Values [`state`](Self::state) produces: voltage and current of every
    /// capacitor and coil, then every junction's voltage, then what is left
    /// of the light in every photoresistor.
    pub fn state_len(&self) -> usize {
        2 * self.core.ns + self.core.np + self.cells.len()
    }

    /// Real-time safe.
    pub fn state(&self) -> impl Iterator<Item = f32> + '_ {
        let c = &self.core;
        let stores = (0..c.ns).flat_map(|k| [c.y[c.np + k], c.is[k]]);
        stores.chain(c.v.iter().copied()).chain(self.cells.iter().map(|c| c.at)).map(|x| x as f32)
    }

    /// Continue from a state taken from a simulator of the same circuit.
    /// Ignored if it doesn't fit or isn't finite.
    pub fn set_state(&mut self, state: &[f32]) {
        if state.len() != self.state_len() || state.iter().any(|x| !x.is_finite()) {
            return;
        }
        let (state, light) = state.split_at(2 * self.core.ns + self.core.np);
        for (c, m) in self.cells.iter_mut().zip(light) {
            let m = m.clamp(0.0, 2.0) as f64;
            (c.at, c.good) = (m, m);
        }
        self.sync_cells();
        let c = &mut self.core;
        let (stores, junctions) = state.split_at(2 * c.ns);
        for (k, s) in stores.as_chunks::<2>().0.iter().enumerate() {
            c.set_state(k, s[0] as f64, s[1] as f64);
        }
        for (j, v) in junctions.iter().enumerate() {
            c.v[j] = *v as f64;
            c.v1[j] = *v as f64;
        }
        c.wake_all();
        c.save(&mut self.last_good);
        self.rest.calm = 0;
    }

    /// Refresh [`net_voltages`](Self::net_voltages) and the currents now
    /// instead of every 64 frames.
    pub fn look(&mut self) {
        self.probe();
    }
}

#[cfg(test)]
mod tests {
    use crate::{CircuitSim, stock};

    /// A twin given the state follows the original closely.
    #[test]
    fn a_twin_continues_where_the_original_is() {
        for s in stock::all() {
            let mut a = CircuitSim::new(&s.circuit, 48e3, 2).expect("solvable");
            let ports = s.circuit.inputs();
            let run = |sim: &mut CircuitSim, from: usize, n: usize| {
                let x: Vec<Vec<f32>> = ports
                    .iter()
                    .enumerate()
                    .map(|(k, p)| {
                        let wave = |i: usize| (i as f32 * 0.03).sin() * 0.4;
                        (from..from + n).map(|i| if k == 0 && p.min < 0.0 { wave(i) } else { p.default }).collect()
                    })
                    .collect();
                let x: Vec<&[f32]> = x.iter().map(|v| v.as_slice()).collect();
                let mut y = vec![0.0; n];
                sim.process(&x, &mut [&mut y]);
                sim.look();
                sim.net_voltages().to_vec()
            };
            run(&mut a, 0, 4000);
            let state: Vec<f32> = a.state().collect();
            assert_eq!(state.len(), a.state_len());
            let mut b = CircuitSim::new(&s.circuit, 48e3, 2).expect("solvable");
            b.set_state(&state);
            let (va, vb) = (run(&mut a, 4000, 400), run(&mut b, 4000, 400));
            let top = va.iter().fold(0.1f32, |m, v| m.max(v.abs()));
            for (x, y) in va.iter().zip(&vb) {
                assert!((x - y).abs() < 0.03 * top, "{}: {va:?} {vb:?}", s.key);
            }
        }
    }

    /// A sleeping circuit wakes up when it is given a state.
    #[test]
    fn a_state_wakes_a_resting_circuit() {
        let s = stock::all().into_iter().next().expect("a circuit");
        let mut a = CircuitSim::new(&s.circuit, 48e3, 1).expect("solvable");
        let mut y = vec![0.0; 48_000];
        for _ in 0..40 {
            a.process(&[], &mut [&mut y]);
        }
        assert!(a.at_rest(), "{} never rests", s.key);
        let state: Vec<f32> = a.state().map(|x| x * 0.5).collect();
        a.set_state(&state);
        assert!(!a.at_rest());
    }
}
