//! The compiled, runnable form of a patch.
//!
//! A flat list of instructions over a register file. Mono values occupy one
//! register; poly values occupy one register per voice, laid out
//! contiguously so each instruction is a loop over lanes — exactly the shape
//! a later SIMD/JIT backend wants. An operand with `stride == 0` is a mono
//! value broadcast into a poly instruction.
//!
//! Everything here is preallocated: [`Program::tick`] never allocates.

use crate::engine::ParamBank;

#[derive(Clone, Copy, Debug)]
pub struct Operand {
    pub base: u32,
    pub stride: u32,
}

#[derive(Clone, Copy, Debug)]
pub enum Op {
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
    /// Sum `lanes` lanes of `a` into one register.
    VoiceSum { lanes: u32 },
    /// Copy delay state into the register (start of sample).
    DelayRead { state: u32 },
}

#[derive(Clone, Copy, Debug)]
pub struct Instr {
    pub op: Op,
    pub dst: u32,
    pub lanes: u32,
    pub a: Operand,
    pub b: Operand,
    pub c: Operand,
}

/// Delay write-back, done after every instruction has run.
#[derive(Clone, Copy, Debug)]
pub struct Commit {
    pub state: u32,
    pub src: Operand,
    pub lanes: u32,
}

/// Where a stateful node's memory lives, keyed by its stable path key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateEntry {
    pub key: u64,
    pub base: u32,
    pub lanes: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct VoiceRegs {
    pub note: Option<u32>,
    pub gate: Option<u32>,
    pub velocity: Option<u32>,
    pub trigger: Option<u32>,
}

#[derive(Debug)]
pub struct Program {
    pub(crate) generation: u64,
    pub(crate) voices: usize,
    pub(crate) regs: Vec<f32>,
    pub(crate) state: Vec<f32>,
    pub(crate) instrs: Vec<Instr>,
    pub(crate) commits: Vec<Commit>,
    pub(crate) params: Vec<(u32, u32)>, // (bank slot, register)
    pub(crate) voice_regs: VoiceRegs,
    pub(crate) outputs: Vec<u32>,
    pub(crate) state_layout: Vec<StateEntry>,
    /// (old state index, new state index), applied when swapping in over
    /// the program whose generation is `migrate_from`.
    pub(crate) migrate_from: u64,
    pub(crate) migrate_map: Vec<(u32, u32)>,
    /// Human-readable listing, one line per instruction.
    pub(crate) listing: Vec<String>,
}

impl Program {
    pub fn voices(&self) -> usize {
        self.voices
    }
    pub fn num_outputs(&self) -> usize {
        self.outputs.len()
    }
    pub fn num_instructions(&self) -> usize {
        self.instrs.len()
    }
    pub fn state_layout(&self) -> &[StateEntry] {
        &self.state_layout
    }
    pub fn state(&self) -> &[f32] {
        &self.state
    }
    pub fn listing(&self) -> &[String] {
        &self.listing
    }

    #[inline]
    pub fn output(&self, i: usize) -> f32 {
        self.regs[self.outputs[i] as usize]
    }

    pub(crate) fn load_params(&mut self, bank: &ParamBank) {
        for &(slot, reg) in &self.params {
            self.regs[reg as usize] = bank.get(slot as usize);
        }
    }

    #[inline]
    pub(crate) fn write_voice(&mut self, lane: usize, note: f32, gate: f32, vel: f32, trig: f32) {
        let r = &mut self.regs;
        let v = &self.voice_regs;
        if let Some(b) = v.note {
            r[b as usize + lane] = note;
        }
        if let Some(b) = v.gate {
            r[b as usize + lane] = gate;
        }
        if let Some(b) = v.velocity {
            r[b as usize + lane] = vel;
        }
        if let Some(b) = v.trigger {
            r[b as usize + lane] = trig;
        }
    }

    /// Run one sample.
    #[inline]
    pub fn tick(&mut self) {
        let Program {
            regs,
            state,
            instrs,
            commits,
            ..
        } = self;

        for ins in instrs.iter() {
            let dst = ins.dst as usize;
            let lanes = ins.lanes as usize;
            let (a, b, c) = (ins.a, ins.b, ins.c);
            let at = |r: &[f32], o: Operand, l: usize| r[(o.base + o.stride * l as u32) as usize];

            macro_rules! unary {
                ($f:expr) => {
                    for l in 0..lanes {
                        let x = at(regs, a, l);
                        regs[dst + l] = $f(x);
                    }
                };
            }
            macro_rules! binary {
                ($f:expr) => {
                    for l in 0..lanes {
                        let x = at(regs, a, l);
                        let y = at(regs, b, l);
                        regs[dst + l] = $f(x, y);
                    }
                };
            }

            match ins.op {
                Op::Add => binary!(|x: f32, y: f32| x + y),
                Op::Sub => binary!(|x: f32, y: f32| x - y),
                Op::Mul => binary!(|x: f32, y: f32| x * y),
                Op::Div => binary!(|x: f32, y: f32| if y == 0.0 { 0.0 } else { x / y }),
                Op::Min => binary!(f32::min),
                Op::Max => binary!(f32::max),
                Op::Gt => binary!(|x: f32, y: f32| if x > y { 1.0 } else { 0.0 }),
                Op::Select => {
                    for l in 0..lanes {
                        let cond = at(regs, a, l);
                        regs[dst + l] = if cond > 0.5 {
                            at(regs, b, l)
                        } else {
                            at(regs, c, l)
                        };
                    }
                }
                Op::Floor => unary!(f32::floor),
                Op::Wrap => unary!(|x: f32| x - x.floor()),
                Op::Abs => unary!(f32::abs),
                Op::Sin2Pi => unary!(|x: f32| (x * std::f32::consts::TAU).sin()),
                Op::Tanh => unary!(f32::tanh),
                Op::Exp2 => unary!(f32::exp2),
                Op::VoiceSum { lanes: n } => {
                    let mut s = 0.0;
                    for l in 0..n as usize {
                        s += at(regs, a, l);
                    }
                    regs[dst] = s;
                }
                Op::DelayRead { state: sb } => {
                    let sb = sb as usize;
                    regs[dst..dst + lanes].copy_from_slice(&state[sb..sb + lanes]);
                }
            }
        }

        for c in commits.iter() {
            for l in 0..c.lanes as usize {
                let v = regs[(c.src.base + c.src.stride * l as u32) as usize];
                // Flush denormals and non-finite values so a blown-up
                // feedback loop can't poison the patch forever.
                state[c.state as usize + l] = if v.is_finite() && v.abs() > 1e-20 {
                    v
                } else {
                    0.0
                };
            }
        }
    }
}
