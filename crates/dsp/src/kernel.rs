//! The native-node contract.
//!
//! A [`Kernel`] is one *lane* (one voice, or the single mono instance) of a
//! native node in a patch. Everything that would be silly or impossible to
//! wire from arithmetic lives here: delay lines, sample playback, FFTs,
//! pitch tracking, reverbs. Circuits have their own node type but run
//! through the same trait.

use std::collections::HashMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::sample::Sample;

/// Largest number of frames a kernel is ever asked for in one call.
pub const BLOCK: usize = 64;
/// Limits on ports per kernel.
pub const MAX_INPUTS: usize = 24;
pub const MAX_OUTPUTS: usize = 12;

/// One lane of a native node. See the crate docs for the real-time rules.
pub trait Kernel: Send {
    /// Process `n = outputs[k].len()` frames (`1..=BLOCK`, not constant from
    /// call to call). `inputs[i]` has exactly `n` frames for every declared
    /// input; unconnected inputs carry their declared default. Every sample
    /// of every output must be written.
    fn process(&mut self, inputs: &[&[f32]], outputs: &mut [&mut [f32]]);

    /// The same as [`Self::process`] but for rounding. Bit `i` of `steady` says
    /// that input `i` holds one value for the whole call, so that anything
    /// worked out from it alone needs working out only once.
    fn process_steady(&mut self, _steady: u32, inputs: &[&[f32]], outputs: &mut [&mut [f32]]) {
        self.process(inputs, outputs);
    }

    /// A way to run several independent instances of this kind side by side,
    /// with the same results as one after the other.
    fn batch(&self) -> Option<Batch> {
        None
    }

    /// Back to the freshly constructed state (transport stop, offline render
    /// start). Must not allocate.
    fn reset(&mut self);

    /// Samples of delay this kernel adds that the mixer should compensate.
    fn latency(&self) -> usize {
        0
    }

    /// Export numbers for the UI to draw (gain reduction, detected pitch,
    /// grain positions, spectrum …). Called on the audio thread at most once
    /// per audio callback: keep it cheap, write at most `out.len()` values,
    /// return how many. The meaning is documented in [`KernelDef::telemetry`].
    fn telemetry(&self, _out: &mut [f32]) -> usize {
        0
    }

    /// This kernel replaces `old` after its configuration was edited: take
    /// over whatever state still makes sense, so the sound doesn't jump.
    /// Real-time rules apply. Find out what `old` is with [`Self::as_any`].
    fn adopt(&mut self, _old: &dyn Kernel) {}

    /// For [`Self::adopt`]: kernels that can hand over state return themselves.
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        None
    }

    /// For [`Self::batch`]: kernels that have one return themselves.
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        None
    }
}

/// Runs at most [`BATCH`] jobs. All kernels are of one kind, though their
/// configurations may differ, and all calls have the same length.
pub type Batch = fn(&mut [Job]);
/// Largest number of jobs in a batch.
pub const BATCH: usize = 8;
/// Most ports of a kernel that can be batched.
pub const BATCH_INPUTS: usize = 8;
pub const BATCH_OUTPUTS: usize = 4;

/// One call of one kernel, to be run together with others.
pub struct Job<'a> {
    pub kernel: &'a mut dyn Kernel,
    /// As in [`Kernel::process_steady`].
    pub steady: u32,
    pub inputs: [&'a [f32]; BATCH_INPUTS],
    pub outputs: [&'a mut [f32]; BATCH_OUTPUTS],
}

impl Job<'_> {
    /// Does input `i` hold one value?
    #[inline(always)]
    pub fn steady(&self, i: usize) -> bool {
        self.steady >> i & 1 == 1
    }

    /// Run just this one, without the others. `ins` and `outs` count the
    /// kernel's ports.
    pub fn alone(&mut self, ins: usize, outs: usize) {
        self.kernel.process_steady(self.steady, &self.inputs[..ins], &mut self.outputs[..outs]);
    }

    /// The kernel as what it is.
    #[inline(always)]
    pub fn get<K: 'static>(&mut self) -> Option<&mut K> {
        self.kernel.as_any_mut()?.downcast_mut()
    }
}

/// How a port or parameter should be presented.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PortDef {
    pub name: &'static str,
    /// Value read when nothing is connected.
    pub default: f32,
    /// Sensible range, for the UI to scale a quick-knob on this port.
    pub min: f32,
    pub max: f32,
    pub doc: &'static str,
}

/// Shorthand for declaring ports in tables.
pub const fn port(
    name: &'static str,
    default: f32,
    min: f32,
    max: f32,
    doc: &'static str,
) -> PortDef {
    PortDef {
        name,
        default,
        min,
        max,
        doc,
    }
}

/// Everything known about a kind of kernel.
pub struct KernelDef {
    /// Unique, stable, saved in files: `"delay"`, `"autotune"`, …
    pub kind: &'static str,
    pub title: &'static str,
    /// Palette group: `"oscillator" | "physical" | "sampler" | "filter" | "time" |
    /// "dynamics" | "space" | "pitch" | "spectral" | "voice" | "utility" |
    /// "modulation"`.
    pub group: &'static str,
    /// One or two sentences for the palette/tooltips.
    pub doc: &'static str,
    pub inputs: &'static [PortDef],
    pub outputs: &'static [&'static str],
    /// What `telemetry` exports, for the UI. Empty if nothing.
    pub telemetry: &'static str,
    /// Build one lane. Runs on the host thread: allocate everything here.
    /// Must succeed for any config (missing sample → silence).
    pub make: fn(&MakeCtx, &Config) -> Box<dyn Kernel>,
}

/// What a kernel gets at construction.
pub struct MakeCtx<'a> {
    pub sample_rate: f32,
    /// 0-based lane, for decorrelating per-voice randomness.
    pub lane: usize,
    /// Stable per-node seed. Combine with `lane` for deterministic noise.
    pub seed: u64,
    pub samples: &'a SamplePool,
}

/// Non-signal configuration of a kernel node, saved in the patch. Changing it
/// rebuilds the kernel. Use only the fields you need and document them in
/// the kernel's `doc`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Name of a sample in the project's pool.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample: Option<String>,
    /// Multi-sample map (key/velocity zones).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<Zone>,
    /// Free text: vowel sequences, formulas, scale names, step patterns …
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Curves, wave shapes, step values.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<[f32; 2]>,
    /// A structural mode (algorithm, oversampling …) that can't be a signal.
    #[serde(skip_serializing_if = "is_zero")]
    pub mode: u32,
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

/// One region of a multi-sampled instrument.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Zone {
    pub sample: String,
    /// Inclusive key range.
    pub lo: u8,
    pub hi: u8,
    /// Key at which the sample plays at its natural pitch.
    pub root: f32,
    /// Inclusive velocity range, 0..=1.
    pub vel_lo: f32,
    pub vel_hi: f32,
    pub gain_db: f32,
    pub pan: f32,
    /// Semitones.
    pub tune: f32,
    /// Playback window as fractions of the sample's length.
    pub start: f32,
    pub end: f32,
    pub looped: bool,
    pub reverse: bool,
    /// Zones sharing a non-zero group choke each other (hi-hats).
    pub choke: u8,
    /// Zones sharing keys and a non-zero round-robin group alternate.
    pub round_robin: u8,
    /// Ignore note-off and play to the end.
    pub one_shot: bool,
}

impl Default for Zone {
    fn default() -> Self {
        Self {
            sample: String::new(),
            lo: 0,
            hi: 127,
            root: 60.0,
            vel_lo: 0.0,
            vel_hi: 1.0,
            gain_db: 0.0,
            pan: 0.0,
            tune: 0.0,
            start: 0.0,
            end: 1.0,
            looped: false,
            reverse: false,
            choke: 0,
            round_robin: 0,
            one_shot: false,
        }
    }
}

/// Samples by name. Cheap to clone; samples are immutable once shared.
#[derive(Clone, Default)]
pub struct SamplePool {
    map: Arc<HashMap<String, Arc<Sample>>>,
}

impl std::fmt::Debug for SamplePool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SamplePool({} samples)", self.map.len())
    }
}

impl SamplePool {
    /// Is this the very same pool (not merely equal)?
    pub fn same(&self, other: &SamplePool) -> bool {
        Arc::ptr_eq(&self.map, &other.map)
    }
    pub fn get(&self, name: &str) -> Option<&Arc<Sample>> {
        self.map.get(name)
    }
    pub fn insert(&mut self, name: impl Into<String>, s: Arc<Sample>) {
        Arc::make_mut(&mut self.map).insert(name.into(), s);
    }
    pub fn remove(&mut self, name: &str) -> Option<Arc<Sample>> {
        Arc::make_mut(&mut self.map).remove(name)
    }
    /// Names, sorted.
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.map.keys().cloned().collect();
        v.sort();
        v
    }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Arc<Sample>)> {
        self.map.iter()
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// A kernel node as stored in a patch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KernelSpec {
    pub kind: String,
    #[serde(default)]
    pub config: Config,
}

impl KernelSpec {
    pub fn new(kind: &str) -> Self {
        Self {
            kind: kind.into(),
            config: Config::default(),
        }
    }
    pub fn def(&self) -> Option<&'static KernelDef> {
        find(&self.kind)
    }
}

/// Every kernel in the build, in palette order.
pub fn registry() -> impl Iterator<Item = &'static KernelDef> {
    crate::TABLES.iter().flat_map(|t| t.iter())
}

pub fn find(kind: &str) -> Option<&'static KernelDef> {
    use std::sync::OnceLock;
    static MAP: OnceLock<HashMap<&'static str, &'static KernelDef>> = OnceLock::new();
    MAP.get_or_init(|| registry().map(|d| (d.kind, d)).collect())
        .get(kind)
        .copied()
}

/// Outputs silence. Stands in for unknown kinds.
pub struct Silence;

impl Kernel for Silence {
    fn process(&mut self, _: &[&[f32]], outputs: &mut [&mut [f32]]) {
        for o in outputs {
            o.fill(0.0);
        }
    }
    fn reset(&mut self) {}
}

/// Small deterministic noise source shared by kernels.
#[derive(Clone, Copy, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        // splitmix step so nearby seeds diverge
        let mut x = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        Self((x ^ (x >> 31)) | 1)
    }
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as u32
    }
    /// 0..1
    #[inline]
    pub fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }
    /// −1..1
    #[inline]
    pub fn bipolar(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}
