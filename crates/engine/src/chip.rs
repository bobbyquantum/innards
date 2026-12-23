//! Building the native instance behind a `Kernel` or `Circuit` node.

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
        _ => Box::new(Silence),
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
    let l = make(p, &ctx).latency();
    cache.insert(key, l);
    l
}
