//! Primitive operations: the floor of the patch hierarchy.
//!
//! Every device (oscillator, envelope, filter, whole synth) is ultimately a
//! patch of these. They are deliberately tiny: one output, fixed arity,
//! evaluated once per sample (per voice, when polyphonic).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Prim {
    // ---- sources -------------------------------------------------------
    Const(f32),
    /// A front-panel control. Global (mono) by definition.
    Param {
        name: String,
        default: f32,
        min: f32,
        max: f32,
    },
    SampleRate,

    // ---- per-voice sources (these are what make a region polyphonic) ---
    /// MIDI note number of the voice (fractional allowed).
    VoiceNote,
    /// 1.0 while the key is held.
    VoiceGate,
    /// 0..1
    VoiceVelocity,
    /// 1.0 for exactly one sample when the voice is (re)triggered.
    VoiceTrigger,

    // ---- arithmetic ----------------------------------------------------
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
    Floor,
    /// x - floor(x)
    Wrap,
    Abs,
    /// sin(2π·x) — x in cycles
    Sin2Pi,
    Tanh,
    Exp2,

    // ---- state ---------------------------------------------------------
    /// z⁻¹: output is the input from the previous sample.
    /// The only way to close a feedback loop.
    Delay1,

    // ---- domain boundary -----------------------------------------------
    /// Poly → mono: sums all voices.
    VoiceSum,
}

impl Prim {
    pub fn arity(&self) -> usize {
        use Prim::*;
        match self {
            Const(_) | Param { .. } | SampleRate | VoiceNote | VoiceGate | VoiceVelocity
            | VoiceTrigger => 0,
            Floor | Wrap | Abs | Sin2Pi | Tanh | Exp2 | Delay1 | VoiceSum => 1,
            Add | Sub | Mul | Div | Min | Max | Gt => 2,
            Select => 3,
        }
    }

    /// Value an unconnected input reads as.
    pub fn input_default(&self, port: usize) -> f32 {
        match (self, port) {
            (Prim::Mul, _) => 1.0,
            (Prim::Div, 1) => 1.0,
            _ => 0.0,
        }
    }

    /// Names of the input ports, for display.
    pub fn port_names(&self) -> &'static [&'static str] {
        use Prim::*;
        match self {
            Add | Sub | Mul | Div | Min | Max | Gt => &["a", "b"],
            Select => &["cond", "a", "b"],
            Delay1 | VoiceSum | Floor | Wrap | Abs | Sin2Pi | Tanh | Exp2 => &["in"],
            _ => &[],
        }
    }

    /// Evaluate a stateless operation (used for constant folding). Must
    /// match [`crate::program::Program::tick`] exactly.
    pub fn eval(&self, x: f32, y: f32, z: f32) -> Option<f32> {
        use Prim::*;
        Some(match self {
            Add => x + y,
            Sub => x - y,
            Mul => x * y,
            Div => {
                if y == 0.0 {
                    0.0
                } else {
                    x / y
                }
            }
            Min => x.min(y),
            Max => x.max(y),
            Gt => {
                if x > y {
                    1.0
                } else {
                    0.0
                }
            }
            Select => {
                if x > 0.5 {
                    y
                } else {
                    z
                }
            }
            Floor => x.floor(),
            Wrap => x - x.floor(),
            Abs => x.abs(),
            Sin2Pi => (x * std::f32::consts::TAU).sin(),
            Tanh => x.tanh(),
            Exp2 => x.exp2(),
            VoiceSum => x, // of a mono value: identity
            _ => return None,
        })
    }

    /// Every primitive kind, for the editor's palette.
    pub fn palette() -> Vec<Prim> {
        use Prim::*;
        vec![
            Const(1.0),
            Param {
                name: "knob".into(),
                default: 0.5,
                min: 0.0,
                max: 1.0,
            },
            SampleRate,
            VoiceNote,
            VoiceGate,
            VoiceVelocity,
            VoiceTrigger,
            Add,
            Sub,
            Mul,
            Div,
            Min,
            Max,
            Gt,
            Select,
            Floor,
            Wrap,
            Abs,
            Sin2Pi,
            Tanh,
            Exp2,
            Delay1,
            VoiceSum,
        ]
    }

    pub fn is_poly_source(&self) -> bool {
        matches!(
            self,
            Prim::VoiceNote | Prim::VoiceGate | Prim::VoiceVelocity | Prim::VoiceTrigger
        )
    }

    pub fn name(&self) -> String {
        use Prim::*;
        match self {
            Const(v) => format!("const({v})"),
            Param { name, .. } => format!("param({name})"),
            SampleRate => "sr".into(),
            VoiceNote => "voice.note".into(),
            VoiceGate => "voice.gate".into(),
            VoiceVelocity => "voice.vel".into(),
            VoiceTrigger => "voice.trig".into(),
            Add => "add".into(),
            Sub => "sub".into(),
            Mul => "mul".into(),
            Div => "div".into(),
            Min => "min".into(),
            Max => "max".into(),
            Gt => "gt".into(),
            Select => "select".into(),
            Floor => "floor".into(),
            Wrap => "wrap".into(),
            Abs => "abs".into(),
            Sin2Pi => "sin2pi".into(),
            Tanh => "tanh".into(),
            Exp2 => "exp2".into(),
            Delay1 => "z⁻¹".into(),
            VoiceSum => "voice.sum".into(),
        }
    }
}
