//! One device, split between two threads.
//!
//! * [`Host`] lives on the control/UI thread. It compiles patches, works out
//!   which state carries over, and sends finished programs to the audio side.
//! * [`Engine`] lives on the audio thread. It never allocates, locks or
//!   frees: new programs arrive through a lock-free queue, and replaced ones
//!   go back through another queue to be dropped by the host.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use crossbeam_queue::ArrayQueue;
use innards_dsp::{BLOCK, SamplePool};

use crate::CompileError;
use crate::compile::{
    CompileInfo, CompileOptions, Compiled, PARAM_CAPACITY, ParamRegistry, Running, Signal,
    compile_with, migration_map,
};
use crate::graph::Patch;
use crate::reel::{Holder, REEL};
use crate::program::{Costs, Operand, Program, StateEntry};
use crate::voices::{Hand, VoiceAllocator, VoiceMode};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    NoteOn {
        key: u8,
        /// 0..1
        velocity: f32,
        /// Lyric id for singing voices; 0 = none.
        syllable: u32,
        /// Bend the sounding voice to this note instead of striking it.
        slide: bool,
    },
    NoteOff {
        key: u8,
    },
    AllNotesOff,
    /// Semitones.
    Bend(f32),
    ModWheel(f32),
    Pressure(f32),
}

impl Event {
    pub fn on(key: u8, velocity: f32) -> Self {
        Event::NoteOn { key, velocity, syllable: 0, slide: false }
    }
    pub fn off(key: u8) -> Self {
        Event::NoteOff { key }
    }
}

/// An event at a frame offset into the buffer being processed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timed {
    pub frame: u32,
    pub event: Event,
}

/// Song time at the start of a buffer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    pub bpm: f32,
    pub beat: f64,
    pub playing: bool,
}

impl Default for Clock {
    fn default() -> Self {
        Self { bpm: 120.0, beat: 0.0, playing: false }
    }
}

/// Knob values, shared lock-free between threads.
pub struct ParamBank {
    values: Box<[AtomicU32]>,
}

impl Default for ParamBank {
    fn default() -> Self {
        Self { values: (0..PARAM_CAPACITY).map(|_| AtomicU32::new(0)).collect() }
    }
}

impl ParamBank {
    pub fn set(&self, slot: usize, v: f32) {
        self.values[slot].store(v.to_bits(), Ordering::Relaxed);
    }
    #[inline]
    pub fn get(&self, slot: usize) -> f32 {
        f32::from_bits(self.values[slot].load(Ordering::Relaxed))
    }
}

/// Signals the UI can watch per device at the same time.
pub const PROBES: usize = 64;
/// Samples of history per probe.
pub const PROBE_LEN: usize = 2048;
/// Chips whose telemetry can be watched at the same time.
pub const WATCHES: usize = 12;
pub const WATCH_LEN: usize = 1024;
/// Buffers whose telemetry is remembered for players that work ahead.
pub const PAST: usize = 256;
/// Longer telemetry, that of curves and circuits, goes on a reel.
const PAST_LEN: usize = 64;
/// Room for one buffer's telemetry on a reel.
const LONG: usize = REEL / PAST;

struct Probe {
    /// generation << 32 | register << 1 | poly; `u64::MAX` = off
    target: AtomicU64,
    ring: Box<[AtomicU32]>,
    /// The same for longer, once somebody wants to see what was.
    reel: Holder,
    /// Where the recording on the reel begins, as `probe_head`, and the
    /// first buffer that is all on it.
    since: AtomicU32,
    from: AtomicU32,
}

impl Probe {
    fn begin(&self, s: &Shared) {
        self.since.store(s.probe_head.load(Ordering::Acquire), Ordering::Relaxed);
        self.from.store(s.made.load(Ordering::Acquire).wrapping_add(2), Ordering::Relaxed);
    }
}

struct Watch {
    /// generation << 32 | kernel index; `u64::MAX` = off
    target: AtomicU64,
    len: AtomicU32,
    values: Box<[AtomicU32]>,
    /// What it was after each of the last buffers: whose, how much, and the
    /// values. Only there once somebody asks.
    past: OnceLock<Box<[AtomicU32]>>,
    reel: Holder,
}

const STEP: usize = PAST_LEN + 2;

/// Tells chips, and versions of a patch, apart.
fn tag(target: u64) -> u32 {
    (target as u32) ^ (target >> 32) as u32
}

fn atomics(n: usize) -> Box<[AtomicU32]> {
    (0..n).map(|_| AtomicU32::new(0)).collect()
}

pub struct Shared {
    events: ArrayQueue<Event>,
    swaps: ArrayQueue<Box<Program>>,
    graveyard: ArrayQueue<Box<Program>>,
    /// Numbered like those that come with programs: the newest one holds.
    modes: ArrayQueue<(u64, VoiceMode)>,
    probes: Vec<Probe>,
    /// Frames written to every probe ring.
    probe_head: AtomicU32,
    /// The number of the last buffer, and for each of the last ones its
    /// number and the `probe_head` after it.
    made: AtomicU32,
    heads: Box<[AtomicU64]>,
    probe_count: AtomicU32,
    watches: Vec<Watch>,
    /// Somebody looks at other signals than before: a sleeping engine would
    /// show them what was there earlier.
    looked: AtomicBool,
    voices: AtomicU32,
    /// How much too loud the output is right now, as `f32` bits; 0 if it isn't.
    hot: AtomicU32,
    /// 1 for a while after the numbers ran away and were cleared.
    lost: AtomicU32,
}

/// What is wrong with the sound of a device that does run.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Trouble {
    /// Peak of the output while it is being held down for being far too
    /// loud, else 0.
    pub hot: f32,
    /// Something grew beyond all numbers, so everything started afresh.
    pub lost: bool,
}

/// Cheap, cloneable handle for sending note events from any thread
/// (e.g. a MIDI callback).
#[derive(Clone)]
pub struct EventSender(Arc<Shared>);

impl EventSender {
    pub fn send(&self, ev: Event) -> bool {
        self.0.events.push(ev).is_ok()
    }
}

pub struct Host {
    shared: Arc<Shared>,
    registry: ParamRegistry,
    /// Where the audio thread reads the knobs of the latest program.
    bank: Arc<ParamBank>,
    opts: CompileOptions,
    mode: VoiceMode,
    /// Goes up with every change of `mode`.
    mode_age: u64,
    layout: Vec<StateEntry>,
    running: Running,
    kernel_keys: Vec<(u64, usize)>,
    generation: u64,
    info: CompileInfo,
    probed: Vec<(u64, usize)>,
    watched: Vec<u64>,
}

impl Host {
    /// `mode` decides the number of lanes; `opts.voices` is overwritten.
    pub fn new(
        patch: &Patch,
        mut opts: CompileOptions,
        mode: VoiceMode,
    ) -> Result<(Host, Engine), CompileError> {
        opts.voices = mode.lanes();
        let shared = Arc::new(Shared {
            events: ArrayQueue::new(1024),
            swaps: ArrayQueue::new(8),
            graveyard: ArrayQueue::new(16),
            modes: ArrayQueue::new(8),
            probes: (0..PROBES)
                .map(|_| Probe {
                    target: AtomicU64::new(u64::MAX),
                    ring: atomics(PROBE_LEN),
                    reel: Holder::default(),
                    since: AtomicU32::new(0),
                    from: AtomicU32::new(0),
                })
                .collect(),
            probe_head: AtomicU32::new(0),
            made: AtomicU32::new(0),
            heads: (0..PAST).map(|_| AtomicU64::new(u64::MAX)).collect(),
            probe_count: AtomicU32::new(0),
            watches: (0..WATCHES)
                .map(|_| Watch {
                    target: AtomicU64::new(u64::MAX),
                    len: AtomicU32::new(0),
                    values: atomics(WATCH_LEN),
                    past: OnceLock::new(),
                    reel: Holder::default(),
                })
                .collect(),
            looked: AtomicBool::new(false),
            voices: AtomicU32::new(0),
            hot: AtomicU32::new(0),
            lost: AtomicU32::new(0),
        });
        let sr = opts.sample_rate;
        let mut host = Host {
            shared: shared.clone(),
            registry: ParamRegistry::default(),
            bank: Arc::default(),
            opts,
            mode,
            mode_age: 0,
            layout: Vec::new(),
            running: Running::new(),
            kernel_keys: Vec::new(),
            generation: 0,
            info: CompileInfo::default(),
            probed: Vec::new(),
            watched: Vec::new(),
        };
        let program = host.build(patch)?;
        let engine = Engine {
            program,
            voices: VoiceAllocator::new(mode, sr),
            shared,
            auto: vec![f32::NAN; PARAM_CAPACITY],
            sr,
            quiet: 0,
            playing: false,
            plain: false,
            seam: Seam::default(),
            fuse: None,
            mode_age: 0,
            wished: None,
        };
        Ok((host, engine))
    }

    fn build(&mut self, patch: &Patch) -> Result<Box<Program>, CompileError> {
        self.collect_garbage();
        let made = compile_with(patch, &self.opts, &mut self.registry, &self.running);
        let Compiled { mut program, info, running } = match made {
            // Every name keeps its slot, also after its knob is gone. Once
            // all are taken, those of this patch start anew.
            Err(_) if self.registry.is_full() => {
                let mut registry = ParamRegistry::default();
                let made = compile_with(patch, &self.opts, &mut registry, &self.running)?;
                let bank = ParamBank::default();
                registry.fresh.clear();
                for p in &made.info.params {
                    bank.set(p.slot as usize, self.param(&p.spec.name).unwrap_or(p.spec.default));
                }
                (self.registry, self.bank) = (registry, Arc::new(bank));
                made
            }
            made => made?,
        };
        self.info = info;
        for (slot, default) in self.registry.fresh.drain(..) {
            self.bank.set(slot as usize, default);
        }
        program.bank = self.bank.clone();
        program.mode = (self.mode_age, self.mode);
        program.migrate_from = self.generation;
        program.migrate_map = migration_map(&self.layout, &program.state_layout);
        // Chips keep running across edits: move matching instances over.
        for (new, k) in program.kernels.iter().enumerate() {
            let Some(old) = self.kernel_keys.iter().position(|(key, _)| *key == k.key) else { continue };
            let list = match k.lanes.first() {
                Some(None) => &mut program.migrate_kernels,
                _ => &mut program.adopt_kernels,
            };
            list.push((old as u32, new as u32));
        }
        self.generation += 1;
        program.generation = self.generation;
        self.layout = program.state_layout.clone();
        self.kernel_keys = program.kernels.iter().map(|k| (k.key, k.lanes.len())).collect();
        self.running = running;
        self.retarget();
        Ok(Box::new(program))
    }

    /// So many programs are waiting for the audio thread that no other can be
    /// loaded. Try again after the next buffer.
    pub fn is_busy(&self) -> bool {
        self.shared.swaps.is_full()
    }

    /// Compile `patch` and hot-swap it in. State of every node whose path
    /// still exists carries over; new nodes start fresh.
    ///
    /// Returns how many state values were carried over.
    pub fn load(&mut self, patch: &Patch) -> Result<usize, CompileError> {
        if self.is_busy() {
            return Err(CompileError("the audio engine is busy".into()));
        }
        let program = self.build(patch)?;
        let carried = program.migrate_map.len() + program.migrate_kernels.len();
        let _ = self.shared.swaps.push(program);
        Ok(carried)
    }

    /// The same with other voices. They change together with the program,
    /// which has the lanes for them; neither does when it can't be compiled.
    pub fn load_as(&mut self, patch: &Patch, mode: VoiceMode) -> Result<usize, CompileError> {
        let before = (self.mode, self.opts.voices);
        if mode != self.mode {
            self.mode_age += 1;
        }
        (self.mode, self.opts.voices) = (mode, mode.lanes());
        let made = self.load(patch);
        if made.is_err() {
            (self.mode, self.opts.voices) = before;
        }
        made
    }

    /// Change polyphony, unison, glide. Recompiles if the lane count changes.
    pub fn set_voice_mode(&mut self, patch: &Patch, mode: VoiceMode) -> Result<(), CompileError> {
        if mode.lanes() != self.opts.voices {
            return self.load_as(patch, mode).map(|_| ());
        }
        self.mode_age += 1;
        self.mode = mode;
        let _ = self.shared.modes.force_push((self.mode_age, mode));
        Ok(())
    }

    pub fn voice_mode(&self) -> VoiceMode {
        self.mode
    }

    /// Replace the sample pool. Takes effect for kernels built from now on;
    /// `rebuild` forces every chip that uses samples to be rebuilt.
    pub fn set_samples(&mut self, pool: SamplePool, rebuild: bool) {
        self.opts.samples = pool;
        if rebuild {
            self.running.retain(|_, (p, _)| match p {
                crate::Prim::Kernel(k) => k.config.sample.is_none() && k.config.zones.is_empty(),
                _ => true,
            });
        }
    }

    /// Facts about the most recent successful compile.
    pub fn info(&self) -> &CompileInfo {
        &self.info
    }
    pub fn sample_rate(&self) -> f32 {
        self.opts.sample_rate
    }
    pub fn latency(&self) -> usize {
        self.info.latency
    }
    pub fn sender(&self) -> EventSender {
        EventSender(self.shared.clone())
    }
    pub fn send(&self, ev: Event) -> bool {
        self.shared.events.push(ev).is_ok()
    }
    /// Voices computing right now.
    pub fn sounding_voices(&self) -> u32 {
        self.shared.voices.load(Ordering::Relaxed)
    }

    /// Far too loud, or run away?
    pub fn trouble(&self) -> Trouble {
        Trouble {
            hot: f32::from_bits(self.shared.hot.load(Ordering::Relaxed)),
            lost: self.shared.lost.load(Ordering::Relaxed) != 0,
        }
    }

    pub fn slot(&self, name: &str) -> Option<u32> {
        self.registry.lookup(name)
    }
    pub fn set_param(&self, name: &str, v: f32) -> bool {
        match self.registry.lookup(name) {
            Some(slot) => {
                self.bank.set(slot as usize, v);
                true
            }
            None => false,
        }
    }
    pub fn param(&self, name: &str) -> Option<f32> {
        self.registry.lookup(name).map(|s| self.bank.get(s as usize))
    }
    pub fn param_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.registry.names().map(String::from).collect();
        v.sort();
        v
    }

    // ---- looking inside ----------------------------------------------------

    /// Choose the signals (node key, output port) to record, replacing the
    /// previous choice; at most [`PROBES`]. Survives recompiles.
    pub fn probe(&mut self, signals: &[(u64, usize)]) {
        let signals = &signals[..signals.len().min(PROBES)];
        if self.probed != signals {
            for (i, p) in self.shared.probes.iter().enumerate() {
                match signals.get(i) {
                    Some(k) if Some(k) == self.probed.get(i) => {}
                    Some(k) if self.info.signals.contains_key(k) => {
                        p.reel.wipe();
                        p.begin(&self.shared);
                    }
                    _ => p.reel.give_back(),
                }
            }
            self.probed = signals.to_vec();
            self.retarget();
        }
    }

    /// Choose the chips (node keys) whose telemetry to record.
    pub fn watch(&mut self, chips: &[u64]) {
        let chips = &chips[..chips.len().min(WATCHES)];
        if self.watched != chips {
            for (i, w) in self.shared.watches.iter().enumerate() {
                if chips.get(i) != self.watched.get(i) {
                    w.reel.give_back();
                }
            }
            self.watched = chips.to_vec();
            self.retarget();
        }
    }

    fn retarget(&self) {
        let generation = self.generation << 32;
        for (i, p) in self.shared.probes.iter().enumerate() {
            let reg = self
                .probed
                .get(i)
                .and_then(|k| self.info.signals.get(k))
                .and_then(|t| t.reg);
            let t = reg.map_or(u64::MAX, |r| generation | (r.base as u64) << 1 | r.stride as u64);
            p.target.store(t, Ordering::Relaxed);
        }
        self.shared.probe_count.store(self.probed.len() as u32, Ordering::Relaxed);
        for (i, w) in self.shared.watches.iter().enumerate() {
            let t = self.watched.get(i).and_then(|k| self.info.chips.get(k));
            w.target.store(t.map_or(u64::MAX, |c| generation | *c as u64), Ordering::Relaxed);
        }
        self.shared.looked.store(true, Ordering::Release);
    }

    /// The most recent `out.len()` (≤ [`PROBE_LEN`]) samples of probe `i`,
    /// oldest first. Constants read as a flat line; `false` if there is
    /// nothing to see.
    pub fn read_probe(&self, i: usize, out: &mut [f32]) -> bool {
        self.read_probe_at(i, None, out)
    }

    /// The same up to the end of buffer number `n`, see [`Engine::remember`];
    /// the most recent ones if that isn't known.
    pub fn read_probe_at(&self, i: usize, n: Option<u32>, out: &mut [f32]) -> bool {
        let Some(tap) = self.probed.get(i).and_then(|k| self.info.signals.get(k)) else {
            out.fill(0.0);
            return false;
        };
        if tap.signal == Signal::Const {
            out.fill(tap.value);
            return true;
        }
        let p = &self.shared.probes[i];
        let len = out.len().min(PROBE_LEN);
        let begin = |head: u32| head.wrapping_sub(len as u32);
        if let Some((tape, head)) = self.on_reel(i, n) {
            // What was before the recording began is as it was then.
            let least = (p.since.load(Ordering::Relaxed).wrapping_sub(begin(head)) as i32).max(0) as u32;
            for (k, o) in out[..len].iter_mut().enumerate() {
                let at = begin(head).wrapping_add((k as u32).max(least)) as usize % REEL;
                *o = f32::from_bits(tape[at].load(Ordering::Relaxed));
            }
        } else {
            let from = begin(self.shared.probe_head.load(Ordering::Acquire));
            for (k, o) in out[..len].iter_mut().enumerate() {
                let at = from.wrapping_add(k as u32) as usize % PROBE_LEN;
                *o = f32::from_bits(p.ring[at].load(Ordering::Relaxed));
            }
        }
        tap.reg.is_some()
    }

    /// Up to where [`Self::read_probe_at`] reads, counted in samples: tells
    /// how many are new since the last look. And whether that is the end of
    /// buffer `n`: a while after somebody asks for the first time, it is.
    pub fn probe_end(&self, i: usize, n: Option<u32>) -> (u32, bool) {
        match self.on_reel(i, n) {
            Some((_, head)) => (head, true),
            None => (self.shared.probe_head.load(Ordering::Acquire), false),
        }
    }

    /// Where buffer `n` ended, if that is known.
    fn end_of(&self, n: u32) -> Option<u32> {
        let step = self.shared.heads[n as usize % PAST].load(Ordering::Acquire);
        ((step >> 32) as u32 == n).then_some(step as u32)
    }

    /// The same without looking at a probe.
    pub fn end(&self, n: Option<u32>) -> u32 {
        n.and_then(|n| self.end_of(n)).unwrap_or_else(|| self.shared.probe_head.load(Ordering::Acquire))
    }

    /// How many buffers have been made since number `n`.
    pub fn ahead_of(&self, n: u32) -> u32 {
        (self.shared.made.load(Ordering::Acquire).wrapping_sub(n) as i32).max(0) as u32
    }

    /// The reel of probe `i` and where buffer `n` ends on it, if that is
    /// there. Asking makes it be there soon.
    fn on_reel(&self, i: usize, n: Option<u32>) -> Option<(&'static [AtomicU32], u32)> {
        let (p, n) = (self.shared.probes.get(i)?, n?);
        if p.reel.fetch() {
            p.begin(&self.shared);
            return None;
        }
        let tape = p.reel.tape()?;
        let head = self.end_of(n)?;
        let known = n.wrapping_sub(p.from.load(Ordering::Relaxed)) as i32 >= 0;
        let old = self.shared.probe_head.load(Ordering::Acquire).wrapping_sub(head) as usize;
        (known && old < REEL - 2 * PROBE_LEN).then_some((tape, head))
    }

    /// Telemetry of watched chip `i`; returns how many values are valid.
    pub fn read_watch(&self, i: usize, out: &mut [f32]) -> usize {
        let Some(w) = self.shared.watches.get(i) else { return 0 };
        let n = (w.len.load(Ordering::Acquire) as usize).min(out.len()).min(WATCH_LEN);
        for (o, v) in out[..n].iter_mut().zip(&w.values) {
            *o = f32::from_bits(v.load(Ordering::Relaxed));
        }
        n
    }

    /// The same as it was after buffer number `n`, see [`Engine::remember`];
    /// the latest if that isn't known.
    pub fn read_watch_at(&self, i: usize, n: u32, out: &mut [f32]) -> usize {
        let Some(w) = self.shared.watches.get(i) else {
            return 0;
        };
        let past = w.past.get_or_init(|| atomics(PAST * STEP));
        let mut step = &past[n as usize % PAST * STEP..][..STEP];
        if w.len.load(Ordering::Acquire) as usize > PAST_LEN {
            w.reel.fetch();
            if let Some(tape) = w.reel.tape() {
                step = &tape[n as usize % PAST * LONG..][..LONG];
            }
        }
        let len = step[1].load(Ordering::Acquire) as usize;
        if len == 0 || step[0].load(Ordering::Relaxed) != tag(w.target.load(Ordering::Relaxed)) {
            return self.read_watch(i, out);
        }
        for (o, v) in out.iter_mut().zip(&step[2..2 + len]) {
            *o = f32::from_bits(v.load(Ordering::Relaxed));
        }
        len.min(out.len())
    }

    /// Drop programs the audio thread has finished with.
    pub fn collect_garbage(&self) -> usize {
        let mut n = 0;
        while self.shared.graveyard.pop().is_some() {
            n += 1;
        }
        n
    }
}

pub struct Engine {
    program: Box<Program>,
    voices: VoiceAllocator,
    shared: Arc<Shared>,
    /// Automation overrides per slot; NaN = follow the knob.
    auto: Vec<f32>,
    sr: f32,
    /// Frames since anything was audible.
    quiet: u64,
    /// Was the song playing in the last buffer?
    playing: bool,
    plain: bool,
    seam: Seam,
    fuse: Option<Fuse>,
    /// Of the voices' mode, see [`Program::mode`]; and one that waits for a
    /// program with as many lanes.
    mode_age: u64,
    wished: Option<(u64, VoiceMode)>,
}

/// Outputs that are looked after; devices have two.
const ENDS: usize = 4;

/// Joins the sound before an edit to the sound after it. The new program
/// goes on from the old one's state, but a cable that was cut or a number
/// that was changed still makes a step in the wave, which is heard as a
/// click. The step (and the kink) is taken out and given back over a few
/// milliseconds.
#[derive(Default)]
struct Seam {
    /// The way of each output when the program was exchanged.
    due: Option<[Way; ENDS]>,
    /// Step and kink still to be given back.
    gap: [(f32, f32); ENDS],
    /// Frames since the exchange.
    at: f32,
    /// Frames the last block had.
    last: usize,
}

#[derive(Clone, Copy, Default)]
struct Way {
    /// Where the next sample would have been.
    next: f32,
    slope: f32,
    /// How much the wave jumps about anyway.
    rough: f32,
}

const SEAM_SECONDS: f32 = 0.008;
/// The kink is given back in this fraction of the time: it leads away from
/// the new sound, and must not lead far.
const KINK: f32 = 4.0;

impl Seam {
    /// Remember the way of `old`, which is about to go.
    fn part(&mut self, old: &Program) {
        if self.due.is_some() || self.last < 3 {
            return;
        }
        let mut due = [Way::default(); ENDS];
        for (c, d) in due.iter_mut().enumerate().take(old.num_outputs()) {
            let s = &old.output(c)[..self.last];
            let slope = s[s.len() - 1] - s[s.len() - 2];
            let rough = s.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f32::max);
            *d = Way { next: s[s.len() - 1] + slope, slope, rough };
        }
        self.due = Some(due);
    }

    /// What is still missing after `t` (0..1) of the time.
    fn rest((step, kink): (f32, f32), t: f32) -> f32 {
        let (u, v) = (1.0 - t.min(1.0), (t * KINK).min(1.0));
        u * u * step * (1.0 + 2.0 * t) + v * (1.0 - v) * (1.0 - v) * kink
    }

    /// The first block of a new program: how far it is off the way.
    fn join(&mut self, new: &Program, n: usize, sr: f32) {
        let Some(due) = self.due.take() else { return };
        let frames = SEAM_SECONDS * sr;
        let at = self.at / frames;
        for (c, way) in due.into_iter().enumerate().take(new.num_outputs()) {
            let s = &new.output(c)[..n];
            let step = way.next - s[0];
            let kink = if n > 1 { way.slope - (s[1] - s[0]) } else { 0.0 };
            // Whatever an edit just before this one left behind goes on.
            let mut gap = (Self::rest(self.gap[c], at), 0.0);
            // Noise jumps about all the time: nothing to mend there.
            if step.is_finite() && kink.is_finite() && step.abs() > 2.0 * way.rough + 1e-5 {
                gap.0 += step.clamp(-8.0, 8.0);
                gap.1 = (kink * frames / KINK).clamp(-4.0, 4.0);
            }
            self.gap[c] = gap;
        }
        self.at = 0.0;
    }

    fn mend(&self, c: usize, out: &mut [f32], sr: f32) {
        let gap = self.gap.get(c).copied().unwrap_or_default();
        let k = 1.0 / (SEAM_SECONDS * sr);
        if gap == (0.0, 0.0) || self.at * k >= 1.0 {
            return;
        }
        for (i, x) in out.iter_mut().enumerate() {
            *x += Self::rest(gap, (self.at + i as f32) * k);
        }
    }
}

/// Saves ears and speakers: a device that gets louder than any music (a
/// loop that feeds itself too much, an octave sent to an amplifier) is held
/// down until it behaves. Below [`TOO_LOUD`] nothing is touched.
struct Fuse {
    gain: f32,
    peak: f32,
    /// Frames since it was last too loud, and since numbers were lost.
    calm: f32,
    whole: f32,
}

/// +18 dB over full scale.
const TOO_LOUD: f32 = 8.0;
/// What is left of it.
const HELD_AT: f32 = 0.2;

impl Default for Fuse {
    fn default() -> Self {
        Self { gain: 1.0, peak: 0.0, calm: f32::MAX, whole: f32::MAX }
    }
}

impl Fuse {
    /// The gain for a block of `n` frames with this peak.
    fn hold(&mut self, peak: f32, n: usize, sr: f32) -> f32 {
        self.whole += n as f32;
        if peak > TOO_LOUD {
            self.gain = self.gain.min(HELD_AT / peak);
            self.peak = self.peak.max(peak);
            self.calm = 0.0;
        } else if self.gain < 1.0 {
            self.calm += n as f32;
            if self.calm > 0.05 * sr {
                self.gain *= (n as f32 / (0.01 * sr)).exp();
            }
            if self.gain >= 1.0 {
                (self.gain, self.peak) = (1.0, 0.0);
            }
        }
        self.gain
    }

    fn report(&self, to: &Shared, sr: f32) {
        to.hot.store(self.peak.to_bits(), Ordering::Relaxed);
        to.lost.store((self.whole < 2.0 * sr) as u32, Ordering::Relaxed);
    }
}

/// Knob smoothing time.
const GLIDE_SECONDS: f32 = 0.006;
const QUIET: f32 = 1e-6;

impl Engine {
    pub fn program(&self) -> &Program {
        &self.program
    }
    pub fn active_voices(&self) -> usize {
        self.voices.active()
    }
    pub fn latency(&self) -> usize {
        self.program.latency
    }
    /// Is the device currently skipping work because nothing is audible?
    pub fn asleep(&self) -> bool {
        !self.plain && self.quiet as f32 > self.program.doze * self.sr
    }

    /// Compute everything the long way and never sleep, to check that
    /// shortcuts change nothing. Allocates: for tests only.
    pub fn take_no_shortcuts(&mut self) {
        self.plain = true;
    }

    /// Measure from now on what every step costs. Allocates: for tools only.
    pub fn profile(&mut self, clock: fn() -> u64) {
        self.program.costs = Some(Box::new(Costs { clock, steps: Vec::new(), runs: 0, voices: 0 }));
    }
    pub fn costs(&self) -> Option<&Costs> {
        self.program.costs.as_deref()
    }

    /// Override parameter `slot` (automation); NaN hands it back to the knob.
    pub fn automate(&mut self, slot: u32, value: f32) {
        if let Some(a) = self.auto.get_mut(slot as usize) {
            *a = value;
        }
    }

    /// The same for the mod wheel, pitch bend and pressure.
    pub fn automate_hand(&mut self, hand: Hand, value: f32) {
        self.voices.draw(hand, value);
    }

    pub fn clear_automation(&mut self) {
        self.auto.fill(f32::NAN);
        for h in [Hand::Wheel, Hand::Bend, Hand::Pressure] {
            self.voices.draw(h, f32::NAN);
        }
    }

    /// Hold the output down when it gets louder than any music. For what
    /// ends up in ears; without it, outputs can be any numbers.
    pub fn protect(&mut self) {
        self.fuse = Some(Fuse::default());
    }

    /// Kill all sound and state, as if just loaded.
    pub fn reset(&mut self) {
        self.voices.reset();
        self.program.reset();
        self.quiet = 0;
        self.seam = Seam::default();
        self.fuse = self.fuse.take().map(|_| Fuse::default());
    }

    /// Take in edits without making a sound, for a device that is switched
    /// off. Call it instead of [`Self::process`]. Is it another patch now?
    pub fn idle(&mut self) -> bool {
        let before = self.program.generation;
        self.poll();
        // Nobody hears the wave from before: nothing to join it to later.
        self.seam = Seam::default();
        self.program.generation != before
    }

    /// Take in edits now and not with the next call of [`Self::process`], for
    /// whoever has to say again what is automated: see [`Self::automate`].
    pub fn take_in(&mut self) {
        self.poll();
    }

    /// Older ones than the one at work come too late.
    fn take_mode(&mut self, (age, mode): (u64, VoiceMode)) {
        if age > self.mode_age {
            self.mode_age = age;
            self.voices.set_mode(mode);
        }
    }

    fn poll(&mut self) {
        while let Some(mut next) = self.shared.swaps.pop() {
            let old = &mut *self.program;
            if next.migrate_from == old.generation {
                for &(o, n) in &next.migrate_map {
                    next.state[n as usize] = old.state[o as usize];
                }
                for &(o, n) in &next.adopt_kernels {
                    let from = &old.kernels[o as usize].lanes;
                    for (dst, src) in next.kernels[n as usize].lanes.iter_mut().zip(from) {
                        if let (Some(dst), Some(src)) = (dst, src) {
                            dst.adopt(&**src);
                        }
                    }
                }
                for &(o, n) in &next.migrate_kernels {
                    let from = old.kernels[o as usize].lanes.iter_mut();
                    for (dst, src) in next.kernels[n as usize].lanes.iter_mut().zip(from) {
                        if dst.is_none() {
                            std::mem::swap(dst, src);
                        }
                    }
                }
            }
            if !Arc::ptr_eq(&next.bank, &old.bank) {
                // Other slots: whoever automates them says so again.
                self.auto.fill(f32::NAN);
            }
            self.seam.part(&self.program);
            let old = std::mem::replace(&mut self.program, next);
            if let Err(old) = self.shared.graveyard.push(old) {
                // Host isn't collecting; leak rather than free on this thread.
                std::mem::forget(old);
            }
            // After `part`, which hides the step where voices go.
            self.take_mode(self.program.mode);
            self.quiet = 0;
        }
        while let Some(mode) = self.shared.modes.pop() {
            self.wished = Some(mode);
        }
        // Its program may still be on the way.
        let fits = self.program.voices;
        if let Some(mode) = self.wished.take_if(|m| m.1.lanes() == fits) {
            self.take_mode(mode);
        }
    }

    /// Render `out[0].len()` frames (any number). `inputs` are the device's
    /// audio inputs (missing ones read as silence); `events` must be sorted
    /// by frame. Fills every output slice; a device with fewer outputs than
    /// slices repeats its last one.
    pub fn process(&mut self, clock: &Clock, inputs: &[&[f32]], events: &[Timed], out: &mut [&mut [f32]]) {
        self.poll();
        self.program.plain = self.plain;
        self.program.probing = self.shared.probe_count.load(Ordering::Relaxed) > 0;
        let frames = out.first().map_or(0, |o| o.len());
        while let Some(ev) = self.shared.events.pop() {
            self.voices.event(&ev, self.program.choke.as_deref());
            self.quiet = 0;
        }
        let heard = inputs.iter().any(|x| x.iter().any(|v| v.abs() > QUIET));
        // A device can sound by itself: hiss, crackle, a clock.
        let started = std::mem::replace(&mut self.playing, clock.playing) != clock.playing;
        let stirred = started || self.program.has_moved(&self.auto);
        if heard || stirred || !events.is_empty() || self.shared.looked.swap(false, Ordering::Acquire) {
            self.quiet = 0;
        }
        if self.asleep() {
            out.iter_mut().for_each(|o| o.fill(0.0));
            self.shared.voices.store(0, Ordering::Relaxed);
            if let Some(f) = &mut self.fuse {
                *f = Fuse::default();
                f.report(&self.shared, self.sr);
            }
            return;
        }

        let beats_per_frame = clock.bpm as f64 / 60.0 / self.sr as f64;
        let mut next = 0;
        let mut at = 0;
        let mut audible = false;
        let mut sane = true;
        while at < frames {
            let n = (frames - at).min(BLOCK);
            self.globals(clock, clock.beat + at as f64 * beats_per_frame, beats_per_frame, inputs, at, n);

            // Events on the first frame, then lanes, then the rest.
            let mut from = 0;
            while let Some(e) = events.get(next).filter(|e| e.frame as usize <= at) {
                self.voices.event(&e.event, self.program.choke.as_deref());
                next += 1;
            }
            let max = self.program.voices;
            self.voices.begin(&mut self.program.lanes, max, n);
            while let Some(e) = events.get(next).filter(|e| (e.frame as usize) < at + n) {
                let f = e.frame as usize - at;
                self.voices.fill(&mut self.program, from, f);
                from = f;
                self.voices.event(&e.event, self.program.choke.as_deref());
                next += 1;
            }
            self.voices.fill(&mut self.program, from, n);

            self.program.run(n);
            self.voices.end(&self.program.lanes, self.program.pause, n);

            self.seam.join(&self.program, n, self.sr);
            let nout = self.program.num_outputs();
            let mut loudest = 0.0f32;
            for (c, o) in out.iter_mut().enumerate() {
                let src = &self.program.output(c.min(nout - 1))[..n];
                let o = &mut o[at..at + n];
                let mut peak = 0.0f32;
                for (d, s) in o.iter_mut().zip(src) {
                    let x = if s.is_finite() { s.clamp(-1000.0, 1000.0) } else { 0.0 };
                    sane &= s.is_finite();
                    *d = x;
                    peak = peak.max(x.abs());
                }
                self.seam.mend(c.min(nout - 1), o, self.sr);
                audible |= peak > QUIET;
                loudest = loudest.max(peak);
            }
            self.seam.at += n as f32;
            self.seam.last = n;
            let gain = self.fuse.as_mut().map_or(1.0, |f| f.hold(loudest, n, self.sr));
            if gain < 1.0 {
                out.iter_mut().flat_map(|o| &mut o[at..at + n]).for_each(|x| *x *= gain);
            }
            self.record(n);
            at += n;
            if !sane {
                // Whatever went round in a loop has grown beyond all numbers
                // and would never come back by itself.
                self.program.reset();
                if let Some(f) = &mut self.fuse {
                    f.whole = 0.0;
                }
                sane = true;
            }
        }
        // Events past the end belong to nobody else: play them now.
        for e in &events[next..] {
            self.voices.event(&e.event, self.program.choke.as_deref());
        }
        self.quiet = if audible || self.voices.active() > 0 { 0 } else { self.quiet + frames as u64 };
        self.shared.voices.store(self.voices.sounding() as u32, Ordering::Relaxed);
        if let Some(f) = &self.fuse {
            f.report(&self.shared, self.sr);
        }
        self.telemetry();
    }

    fn globals(&mut self, clock: &Clock, beat: f64, step: f64, inputs: &[&[f32]], at: usize, n: usize) {
        let glide = 1.0 - (-(n as f32) / (GLIDE_SECONDS * self.sr)).exp();
        let p = &mut *self.program;
        p.load_params(&self.auto, n, glide);
        let (tempo, beats, playing, wheel) =
            (p.globals.tempo, p.globals.beat, p.globals.playing, p.globals.mod_wheel);
        if let Some(r) = tempo {
            p.set(r, clock.bpm);
        }
        if let Some(r) = beats {
            for (i, x) in p.reg_mut(r)[..n].iter_mut().enumerate() {
                *x = (beat + i as f64 * step) as f32;
            }
        }
        if let Some(r) = playing {
            p.set(r, clock.playing as u8 as f32);
        }
        if let Some(r) = wheel {
            p.set(r, self.voices.hand(Hand::Wheel));
        }
        for i in 0..p.globals.audio.len() {
            let (k, r) = p.globals.audio[i];
            match inputs.get(k as usize).map(|x| &x[at..at + n]) {
                Some(x) if n < BLOCK || x.iter().any(|x| *x != 0.0) => p.reg_mut(r)[..n].copy_from_slice(x),
                _ => p.set(r, 0.0),
            }
        }
    }

    /// Copy watched registers into their rings.
    fn record(&self, n: usize) {
        let count = self.shared.probe_count.load(Ordering::Relaxed) as usize;
        if count == 0 {
            return;
        }
        let head = self.shared.probe_head.load(Ordering::Relaxed);
        for p in &self.shared.probes[..count.min(PROBES)] {
            let t = p.target.load(Ordering::Relaxed);
            let current = t != u64::MAX && t >> 32 == self.program.generation & 0xffff_ffff;
            let o = Operand { base: (t as u32) >> 1, stride: (t & 1) as u32 };
            let lane = if o.stride == 1 { self.voices.focus().min(self.program.voices - 1) } else { 0 };
            let src = if current { Some(self.program.reg(o.base + lane as u32)) } else { None };
            let write = |to: &[AtomicU32]| {
                for i in 0..n {
                    let x = src.map_or(0.0, |s| s[i]);
                    to[head.wrapping_add(i as u32) as usize % to.len()].store(x.to_bits(), Ordering::Relaxed);
                }
            };
            write(&p.ring);
            if let Some(tape) = p.reel.tape() {
                write(tape);
            }
        }
        self.shared
            .probe_head
            .store(head.wrapping_add(n as u32), Ordering::Release);
    }

    /// Keep the telemetry as it is now under the number `n`, and how far the
    /// probes are, for a picture that is shown later: when this is heard.
    pub fn remember(&self, n: u32) {
        let head = self.shared.probe_head.load(Ordering::Relaxed);
        self.shared.heads[n as usize % PAST].store((n as u64) << 32 | head as u64, Ordering::Release);
        self.shared.made.store(n, Ordering::Release);
        for w in &self.shared.watches {
            let target = w.target.load(Ordering::Relaxed);
            let Some(past) = w.past.get().filter(|_| target != u64::MAX) else {
                continue;
            };
            let mut step = &past[n as usize % PAST * STEP..][..STEP];
            let len = w.len.load(Ordering::Relaxed) as usize;
            if let Some(tape) = w.reel.tape().filter(|_| len > PAST_LEN) {
                step = &tape[n as usize % PAST * LONG..][..LONG];
            }
            step[0].store(tag(target), Ordering::Relaxed);
            for (d, v) in step[2..].iter().zip(&w.values) {
                d.store(v.load(Ordering::Relaxed), Ordering::Relaxed);
            }
            step[1].store(if len > step.len() - 2 { 0 } else { len as u32 }, Ordering::Release);
        }
    }

    fn telemetry(&self) {
        for w in &self.shared.watches {
            let t = w.target.load(Ordering::Relaxed);
            if t == u64::MAX || t >> 32 != self.program.generation & 0xffff_ffff {
                continue;
            }
            let Some(node) = self.program.kernels.get(t as u32 as usize) else { continue };
            let lane = self.voices.focus().min(node.lanes.len().saturating_sub(1));
            let lane = if node.lanes.len() == 1 { 0 } else { lane };
            let Some(Some(k)) = node.lanes.get(lane) else { continue };
            let mut buf = [0.0f32; WATCH_LEN];
            let n = k.telemetry(&mut buf).min(WATCH_LEN);
            for (d, v) in w.values.iter().zip(&buf[..n]) {
                d.store(v.to_bits(), Ordering::Relaxed);
            }
            w.len.store(n as u32, Ordering::Release);
        }
    }
}
