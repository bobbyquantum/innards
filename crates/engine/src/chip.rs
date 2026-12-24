//! Building the native instance behind a `Kernel` or `Circuit` node.

use std::sync::Arc;

use innards_circuit::{Circuit, CircuitSim};
use innards_dsp::kernel::Silence;
use innards_dsp::{Kernel, MakeCtx};

use crate::compile::CompileOptions;
use crate::prim::Prim;

pub(crate) fn make(p: &Prim, ctx: &MakeCtx) -> Box<dyn Kernel> {
    match p {
        Prim::Kernel(spec) => match spec.def() {
            Some(d) => (d.make)(ctx, &spec.config),
            None => Box::new(Silence),
        },
        Prim::Circuit { circuit, oversample } => simulate(circuit, *oversample, ctx),
        _ => Box::new(Silence),
    }
}

/// Circuits that can't be simulated are silent; the bench shows why.
fn simulate(c: &Circuit, oversample: u32, ctx: &MakeCtx) -> Box<dyn Kernel> {
    match CircuitSim::new(c, ctx.sample_rate, oversample) {
        Ok(sim) => Box::new(CircuitKernel(sim)),
        Err(_) => Box::new(Silence),
    }
}

/// Telemetry, as far as it fits: voltage of every net, then the main
/// current through every part, the recent peak voltage of every net, the
/// current into every terminal, and the state that a [`CircuitSim`] twin
/// can continue from.
struct CircuitKernel(CircuitSim);

impl Kernel for CircuitKernel {
    fn process(&mut self, inputs: &[&[f32]], outputs: &mut [&mut [f32]]) {
        self.0.process(inputs, outputs);
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn latency(&self) -> usize {
        self.0.latency()
    }
    fn telemetry(&self, out: &mut [f32]) -> usize {
        let seen = [
            self.0.net_voltages(),
            self.0.part_currents(),
            self.0.net_peaks(),
            self.0.terminal_currents(),
        ];
        let mut n = 0;
        for (o, x) in out.iter_mut().zip(seen.into_iter().flatten().copied().chain(self.0.state())) {
            *o = x;
            n += 1;
        }
        n
    }
    fn adopt(&mut self, old: &dyn Kernel) {
        if let Some(old) = old.as_any().and_then(|o| o.downcast_ref::<CircuitKernel>()) {
            self.0.copy_state_from(&old.0);
        }
    }
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// Latency of one instance. Builds a throwaway one, so results are cached
/// per kind, mode, text and sample rate.
pub(crate) fn latency(p: &Prim, opts: &CompileOptions) -> usize {
    use std::collections::HashMap;
    use std::sync::Mutex;
    /// (kind, text, mode, sample rate) → samples
    type Cache = HashMap<(String, Option<String>, u32, u32), usize>;
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    let key = match p {
        Prim::Kernel(s) => (s.kind.clone(), s.config.text.clone(), s.config.mode, opts.sample_rate as u32),
        Prim::Circuit { oversample, .. } => ("circuit".into(), None, *oversample, opts.sample_rate as u32),
        _ => return 0,
    };
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = guard.get_or_insert_with(HashMap::new);
    if let Some(l) = cache.get(&key) {
        return *l;
    }
    let ctx = MakeCtx { sample_rate: opts.sample_rate, lane: 0, seed: 0, samples: &opts.samples };
    let l = match p {
        // The same for all of them, also when this one can't be simulated
        // and is silent.
        Prim::Circuit { oversample, .. } => {
            make(&Prim::Circuit { circuit: Arc::default(), oversample: *oversample }, &ctx).latency()
        }
        _ => make(p, &ctx).latency(),
    };
    cache.insert(key, l);
    l
}
