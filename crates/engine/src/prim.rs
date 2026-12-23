//! Primitive operations: the floor of the patch hierarchy.
//!
//! Every device is ultimately a patch of these. Most are tiny arithmetic;
//! `Kernel` nodes are native algorithms and `Circuit` nodes are electrical
//! schematics, which can be opened further down to their components.

use std::sync::Arc;

use innards_circuit::Circuit;
use innards_dsp::{KernelSpec, math};
use serde::{Deserialize, Serialize};

/// How a knob maps position to value, and how the value reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Curve {
    #[default]
    Linear,
    /// Equal ratios per turn (frequencies, times). Needs `min > 0`; with
    /// `min == 0` it behaves like a fourth-power curve.
    Log,
    /// Whole numbers; not smoothed.
    Steps,
    /// Off/on; not smoothed.
    Switch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    #[default]
    None,
    /// 0..1 shown as percent.
    Percent,
    Hz,
    Seconds,
    Db,
    Semitones,
    Cents,
    /// Shown as a musical length: value in beats.
    Beats,
    Ratio,
    Volts,
    /// For what is a number of milliseconds itself.
    Millis,
    Metres,
    /// Inches per second: how fast tape runs.
    Ips,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParamSpec {
    /// Unique per device; two nodes with the same name are the same knob.
    pub name: String,
    pub default: f32,
    pub min: f32,
    pub max: f32,
    #[serde(default)]
    pub curve: Curve,
    #[serde(default)]
    pub unit: Unit,
    /// Names for the positions of a `Steps` param (`min` is the first).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub doc: String,
}

impl ParamSpec {
    pub fn new(name: &str, default: f32, min: f32, max: f32) -> Self {
        Self {
            name: name.into(),
            default,
            min,
            max,
            curve: Curve::Linear,
            unit: Unit::None,
            choices: Vec::new(),
            doc: String::new(),
        }
    }
    pub fn log(mut self) -> Self {
        self.curve = Curve::Log;
        self
    }
    pub fn steps(mut self) -> Self {
        self.curve = Curve::Steps;
        self
    }
    pub fn unit(mut self, u: Unit) -> Self {
        self.unit = u;
        self
    }
    pub fn doc(mut self, d: &str) -> Self {
        self.doc = d.into();
        self
    }
    /// A named choice; the value is the index into `names`.
    pub fn choice(name: &str, default: usize, names: &[&str]) -> Self {
        let mut p = Self::new(name, default as f32, 0.0, names.len().saturating_sub(1) as f32);
        p.curve = Curve::Steps;
        p.choices = names.iter().map(|s| s.to_string()).collect();
        p
    }
    pub fn switch(name: &str, on: bool) -> Self {
        let mut p = Self::new(name, on as u8 as f32, 0.0, 1.0);
        p.curve = Curve::Switch;
        p
    }

    pub fn is_stepped(&self) -> bool {
        matches!(self.curve, Curve::Steps | Curve::Switch)
    }

    /// Knob position 0..1 → value.
    pub fn from_unit(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        let (lo, hi) = (self.min, self.max);
        match self.curve {
            Curve::Linear => lo + (hi - lo) * t,
            Curve::Log if lo > 0.0 && hi > lo => lo * (hi / lo).powf(t),
            Curve::Log => lo + (hi - lo) * t.powi(4),
            Curve::Steps => (lo + (hi - lo) * t).round(),
            Curve::Switch => (t > 0.5) as u8 as f32,
        }
    }

    /// Value → knob position 0..1.
    pub fn to_unit(&self, v: f32) -> f32 {
        let (lo, hi) = (self.min, self.max);
        // Also when a damaged file has no numbers here.
        if hi.partial_cmp(&lo) != Some(std::cmp::Ordering::Greater) {
            return 0.0;
        }
        let v = v.clamp(lo, hi);
        match self.curve {
            Curve::Log if lo > 0.0 => (v / lo).ln() / (hi / lo).ln(),
            Curve::Log => ((v - lo) / (hi - lo)).powf(0.25),
            _ => (v - lo) / (hi - lo),
        }
    }

    /// The value as people read it: `1.20 kHz`, `45%`, `−6.0 dB`.
    pub fn format(&self, v: f32) -> String {
        if self.curve == Curve::Switch {
            return if v > 0.5 { "on" } else { "off" }.into();
        }
        if !self.choices.is_empty() {
            let i = (v - self.min).round().max(0.0) as usize;
            return self.choices.get(i).cloned().unwrap_or_default();
        }
        let num = |v: f32| -> String {
            let a = v.abs();
            let s = if self.curve == Curve::Steps || a >= 100.0 {
                format!("{v:.0}")
            } else if a >= 10.0 {
                format!("{v:.1}")
            } else {
                format!("{v:.2}")
            };
            s.replace('-', "−")
        };
        match self.unit {
            Unit::None => num(v),
            Unit::Percent => format!("{:.0}%", v * 100.0).replace('-', "−"),
            Unit::Hz if v.abs() >= 1000.0 => format!("{:.2} kHz", v / 1000.0),
            Unit::Hz => format!("{} Hz", num(v)),
            Unit::Seconds if v.abs() < 1.0 => format!("{:.0} ms", v * 1000.0),
            Unit::Seconds => format!("{v:.2} s"),
            Unit::Db if v <= -90.0 => "−∞ dB".into(),
            Unit::Db => format!("{v:+.1} dB").replace('-', "−"),
            Unit::Semitones => format!("{} st", num(v)),
            Unit::Cents => format!("{} ct", num(v)),
            Unit::Beats => beats_label(v),
            Unit::Ratio => format!("{} : 1", num(v)),
            Unit::Volts => format!("{} V", num(v)),
            Unit::Millis => format!("{} ms", num(v)),
            Unit::Metres => format!("{} m", num(v)),
            Unit::Ips => format!("{} in/s", num(v)),
        }
    }
}

/// 0.25 → "1/16", 0.75 → "1/8 dotted", 1/3 → "1/8 triplet".
fn beats_label(v: f32) -> String {
    for (d, name) in [(1, "1"), (2, "1/2"), (4, "1/4"), (8, "1/8"), (16, "1/16"), (32, "1/32")] {
        let whole = 4.0 / d as f32;
        for (k, suffix) in [(1.0, ""), (1.5, " dotted"), (2.0 / 3.0, " triplet")] {
            if (v - whole * k).abs() < 0.004 {
                return format!("{name}{suffix}");
            }
        }
    }
    if v > 4.0 && (v / 4.0).fract().abs() < 0.01 {
        return format!("{:.0} bars", v / 4.0);
    }
    format!("{v:.2} beats")
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Prim {
    // ---- mono sources ----------------------------------------------------
    Const(f32),
    /// A front-panel control. Global (mono) by definition.
    Param(ParamSpec),
    SampleRate,
    /// Song tempo in beats per minute.
    Tempo,
    /// Song position in beats. Keeps counting at the song tempo while
    /// stopped, so synced modulation stays alive.
    Beat,
    /// 1 while the transport runs.
    Playing,
    /// Mod wheel, 0..1.
    ModWheel,
    /// Audio input `n` of the device. Made by the flattener from the
    /// top-level patch's inputs; not placeable.
    #[serde(skip)]
    AudioIn(usize),

    // ---- per-voice sources (these make a region polyphonic) --------------
    /// MIDI note number of the voice, including glide, bend and detune.
    VoiceNote,
    /// 1.0 while the key is held.
    VoiceGate,
    /// 0..1
    VoiceVelocity,
    /// 1.0 for exactly one sample when the voice is (re)triggered.
    VoiceTrigger,
    /// −1..1, new for every note.
    VoiceRandom,
    /// Position in the unison stack, −1..1; 0 without unison.
    VoiceUnison,
    /// Aftertouch, 0..1.
    VoicePressure,
    /// Id of the syllable to sing, for the singer kernel.
    VoiceSyllable,
    /// How far the voice still has to slide to its note, in semitones; 0 once
    /// it has arrived. Added to [`Prim::VoiceNote`] it gives the goal at once.
    VoiceSlide,

    // ---- arithmetic ------------------------------------------------------
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
    /// a > b ? 1 : 0
    Gt,
    /// cond > 0.5 ? a : b    (inputs: cond, a, b)
    Select,
    /// a·(1−t) + b·t    (inputs: a, b, t)
    Mix,
    /// clamp(x, lo, hi)
    Clamp,
    Floor,
    /// x − floor(x)
    Wrap,
    Abs,
    Sqrt,
    /// sin(2π·x), x in cycles
    Sin2Pi,
    Tanh,
    Exp2,
    Log2,

    // ---- state -----------------------------------------------------------
    /// z⁻¹: output is the input from the previous sample.
    /// The only way to close a feedback loop.
    Delay1,

    // ---- domain boundary -------------------------------------------------
    /// Poly → mono: sums all voices.
    VoiceSum,

    // ---- chips -----------------------------------------------------------
    /// A native algorithm from `innards-dsp`.
    Kernel(KernelSpec),
    /// An electrical circuit, solved in real time.
    Circuit {
        circuit: Arc<Circuit>,
        /// 1, 2 or 4.
        oversample: u32,
    },
}

impl Prim {
    pub fn kernel(kind: &str) -> Prim {
        Prim::Kernel(KernelSpec::new(kind))
    }

    pub fn arity(&self) -> usize {
        use Prim::*;
        match self {
            Const(_) | Param(_) | SampleRate | Tempo | Beat | Playing | ModWheel | AudioIn(_)
            | VoiceNote | VoiceGate | VoiceVelocity | VoiceTrigger | VoiceRandom | VoiceUnison
            | VoicePressure | VoiceSyllable | VoiceSlide => 0,
            Floor | Wrap | Abs | Sqrt | Sin2Pi | Tanh | Exp2 | Log2 | Delay1 | VoiceSum => 1,
            Add | Sub | Mul | Div | Min | Max | Gt => 2,
            Select | Mix | Clamp => 3,
            Kernel(k) => k.def().map_or(0, |d| d.inputs.len()),
            Circuit { circuit, .. } => circuit.inputs().len(),
        }
    }

    pub fn num_outputs(&self) -> usize {
        match self {
            Prim::Kernel(k) => k.def().map_or(1, |d| d.outputs.len()),
            Prim::Circuit { circuit, .. } => circuit.outputs().len(),
            _ => 1,
        }
    }

    /// Value an unconnected input reads as.
    pub fn input_default(&self, port: usize) -> f32 {
        match (self, port) {
            (Prim::Mul, _) | (Prim::Div, 1) | (Prim::Clamp, 2) => 1.0,
            (Prim::Mix, 2) => 0.5,
            (Prim::Kernel(k), _) => k.def().and_then(|d| d.inputs.get(port)).map_or(0.0, |p| p.default),
            (Prim::Circuit { circuit, .. }, _) => circuit.inputs().get(port).map_or(0.0, |p| p.default),
            _ => 0.0,
        }
    }

    /// Names of the input ports, for display.
    pub fn input_names(&self) -> Vec<String> {
        use Prim::*;
        let fixed: &[&str] = match self {
            Add | Sub | Mul | Div | Min | Max | Gt => &["a", "b"],
            Select => &["cond", "a", "b"],
            Mix => &["a", "b", "t"],
            Clamp => &["in", "lo", "hi"],
            Kernel(k) => {
                return k.def().map_or(vec![], |d| d.inputs.iter().map(|p| p.name.into()).collect());
            }
            Circuit { circuit, .. } => return circuit.inputs().into_iter().map(|p| p.name).collect(),
            p if p.arity() == 1 => &["in"],
            _ => &[],
        };
        fixed.iter().map(|s| s.to_string()).collect()
    }

    pub fn output_names(&self) -> Vec<String> {
        match self {
            Prim::Kernel(k) => k.def().map_or(vec!["out".into()], |d| {
                d.outputs.iter().map(|s| s.to_string()).collect()
            }),
            Prim::Circuit { circuit, .. } => circuit.outputs().into_iter().map(|o| o.1).collect(),
            _ => vec!["out".into()],
        }
    }

    /// Evaluate a stateless operation (used for constant folding). Must
    /// match [`crate::program`] exactly.
    pub fn eval(&self, x: f32, y: f32, z: f32) -> Option<f32> {
        use Prim::*;
        Some(match self {
            Add => x + y,
            Sub => x - y,
            Mul => x * y,
            Div => div(x, y),
            Min => x.min(y),
            Max => x.max(y),
            Gt => (x > y) as u8 as f32,
            Select => {
                if x > 0.5 {
                    y
                } else {
                    z
                }
            }
            Mix => x + (y - x) * z,
            Clamp => x.max(y).min(z),
            Floor => x.floor(),
            Wrap => x - x.floor(),
            Abs => x.abs(),
            Sqrt => x.max(0.0).sqrt(),
            Sin2Pi => math::sin2pi(x),
            Tanh => math::tanh(x),
            Exp2 => math::exp2(x),
            Log2 => math::log2(x),
            VoiceSum => x, // of a mono value: identity
            _ => return None,
        })
    }

    /// Every arithmetic/source primitive, for the editor's palette. Kernels
    /// come from [`innards_dsp::registry`], circuits from the stock library.
    pub fn palette() -> Vec<Prim> {
        use Prim::*;
        vec![
            Const(1.0),
            Param(ParamSpec::new("knob", 0.5, 0.0, 1.0)),
            VoiceNote,
            VoiceGate,
            VoiceTrigger,
            VoiceVelocity,
            VoiceRandom,
            VoiceUnison,
            VoicePressure,
            VoiceSyllable,
            VoiceSlide,
            VoiceSum,
            Add,
            Sub,
            Mul,
            Div,
            Mix,
            Min,
            Max,
            Clamp,
            Gt,
            Select,
            Floor,
            Wrap,
            Abs,
            Sqrt,
            Sin2Pi,
            Tanh,
            Exp2,
            Log2,
            Delay1,
            Tempo,
            Beat,
            Playing,
            ModWheel,
            SampleRate,
        ]
    }

    pub fn is_poly_source(&self) -> bool {
        use Prim::*;
        matches!(
            self,
            VoiceNote
                | VoiceGate
                | VoiceVelocity
                | VoiceTrigger
                | VoiceRandom
                | VoiceUnison
                | VoicePressure
                | VoiceSyllable
                | VoiceSlide
        )
    }

    pub fn name(&self) -> String {
        use Prim::*;
        match self {
            Const(v) => return format!("{v}"),
            Param(p) => return p.name.clone(),
            Kernel(k) => return k.kind.clone(),
            Circuit { circuit, .. } => return circuit.name.clone(),
            AudioIn(i) => return format!("audio in {i}"),
            SampleRate => "sample rate",
            Tempo => "tempo",
            Beat => "beat",
            Playing => "playing",
            ModWheel => "mod wheel",
            VoiceNote => "voice.note",
            VoiceGate => "voice.gate",
            VoiceVelocity => "voice.vel",
            VoiceTrigger => "voice.trig",
            VoiceRandom => "voice.random",
            VoiceUnison => "voice.unison",
            VoicePressure => "voice.pressure",
            VoiceSyllable => "voice.syllable",
            VoiceSlide => "voice.slide",
            Add => "add",
            Sub => "sub",
            Mul => "mul",
            Div => "div",
            Min => "min",
            Max => "max",
            Gt => "gt",
            Select => "select",
            Mix => "mix",
            Clamp => "clamp",
            Floor => "floor",
            Wrap => "wrap",
            Abs => "abs",
            Sqrt => "sqrt",
            Sin2Pi => "sin",
            Tanh => "tanh",
            Exp2 => "exp2",
            Log2 => "log2",
            Delay1 => "z⁻¹",
            VoiceSum => "voice.sum",
        }
        .into()
    }
}

#[inline(always)]
pub(crate) fn div(x: f32, y: f32) -> f32 {
    if y == 0.0 { 0.0 } else { x / y }
}
