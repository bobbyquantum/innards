//! A dry path that keeps up with latent kernels.

use crate::kernel::{Config, Kernel, KernelDef, KernelSpec, MakeCtx, port};
use crate::math::clean;

pub const DEF: KernelDef = KernelDef {
    kind: "instep",
    title: "Keep in step",
    group: "time",
    doc: "Delays a dry signal exactly as long as other chips hold up the wet one, at any sample rate, so that blending them does not hollow out the sound. Config text lists the chips in the wet path: `sat`, `sat, tape`, or with their mode `pitch.shift:1`. An electrical circuit is `circuit:` and its oversampling: `circuit:2`.",
    inputs: &[
        port("left", 0.0, -1.0, 1.0, "dry signal, left"),
        port("right", 0.0, -1.0, 1.0, "dry signal, right"),
    ],
    outputs: &["left", "right"],
    telemetry: "",
    make: |c, cfg| Box::new(InStep::new(c, cfg)),
};

/// Sum of the latencies of the kernels named in `list`.
fn latency_of(list: &str, c: &MakeCtx) -> usize {
    let one = |item: &str| {
        let (kind, mode) = item.split_once(':').unwrap_or((item, "0"));
        if kind.trim() == "circuit" {
            return circuit_latency(mode.trim().parse().unwrap_or(1), c.sample_rate);
        }
        let config = Config { mode: mode.trim().parse().unwrap_or(0), ..Default::default() };
        let spec = KernelSpec { kind: kind.trim().into(), config };
        // Naming itself would never end.
        let def = spec.def().filter(|d| d.kind != DEF.kind);
        def.map_or(0, |d| (d.make)(c, &spec.config).latency())
    };
    list.split(',').map(one).sum()
}

/// The same for every schematic: it is the oversampling that takes time.
fn circuit_latency(oversample: u32, sample_rate: f32) -> usize {
    use innards_circuit::{Circuit, CircuitSim};
    CircuitSim::new(&Circuit::default(), sample_rate, oversample).map_or(0, |sim| sim.latency())
}

struct InStep {
    /// One frame per sample of delay.
    past: Vec<[f32; 2]>,
    at: usize,
}

impl InStep {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let n = cfg.text.as_deref().map_or(0, |t| latency_of(t, c));
        Self { past: vec![[0.0; 2]; n], at: 0 }
    }
}

impl Kernel for InStep {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        for s in 0..o[0].len() {
            let mut x = [clean(i[0][s]), clean(i[1][s])];
            if let Some(p) = self.past.get_mut(self.at) {
                std::mem::swap(p, &mut x);
                self.at = (self.at + 1) % self.past.len();
            }
            [o[0][s], o[1][s]] = x;
        }
    }
    fn reset(&mut self) {
        self.past.fill([0.0; 2]);
        self.at = 0;
    }
    fn latency(&self) -> usize {
        self.past.len()
    }
}

#[cfg(test)]
mod tests {
    use crate::testkit::*;
    use crate::{Config, SamplePool};

    #[test]
    fn waits_as_long_as_the_chips_it_names() {
        let pool = SamplePool::default();
        for sr in [44_100.0, 48_000.0, 96_000.0] {
            let wet = |kind: &str, mode| make(kind, &Config { mode, ..Default::default() }, sr, &pool).latency();
            for (text, want) in [
                ("tape", wet("tape", 0)),
                ("sat, pitch.shift:1", wet("sat", 0) + wet("pitch.shift", 1)),
                ("svf", 0),
                ("circuit:2, circuit:1", 5),
                ("no such thing, instep", 0),
            ] {
                let cfg = Config { text: Some(text.into()), ..Default::default() };
                let mut k = make("instep", &cfg, sr, &pool);
                assert_eq!(k.latency(), want, "{text}");
                let mut x = vec![0.0; want + 100];
                x[7] = 0.5;
                let y = run("instep", k.as_mut(), &[("left", &x)], x.len());
                assert_eq!(y[0].iter().position(|v| *v == 0.5), Some(want + 7));
            }
        }
    }
}
