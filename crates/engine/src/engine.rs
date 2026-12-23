//! One device, split between two threads.
//!
//! * [`Host`] lives on the control/UI thread. It compiles patches, works out
//!   which state carries over, and sends finished programs to the audio side.
//! * [`Engine`] lives on the audio thread. It never allocates, locks or
//!   frees: new programs arrive through a lock-free queue, and replaced ones
//!   go back through another queue to be dropped by the host.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crossbeam_queue::ArrayQueue;
use innards_dsp::{BLOCK, SamplePool};

use crate::CompileError;
use crate::compile::{
    CompileInfo, CompileOptions, Compiled, PARAM_CAPACITY, ParamRegistry, Running, Signal,
    compile_with, migration_map,
};
use crate::graph::Patch;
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

struct Probe {
    /// generation << 32 | register << 1 | poly; `u64::MAX` = off
    target: AtomicU64,
    ring: Box<[AtomicU32]>,
}

struct Watch {
    /// generation << 32 | kernel index; `u64::MAX` = off
    target: AtomicU64,
    len: AtomicU32,
    values: Box<[AtomicU32]>,
}

fn atomics(n: usize) -> Box<[AtomicU32]> {
    (0..n).map(|_| AtomicU32::new(0)).collect()
}

pub struct Shared {
    events: ArrayQueue<Event>,
    swaps: ArrayQueue<Box<Program>>,
    graveyard: ArrayQueue<Box<Program>>,
    modes: ArrayQueue<VoiceMode>,
    probes: Vec<Probe>,
    /// Frames written to every probe ring.
    probe_head: AtomicU32,
    probe_count: AtomicU32,
    watches: Vec<Watch>,
    /// Somebody looks at other signals than before: a sleeping engine would
    /// show them what was there earlier.
    looked: AtomicBool,
    voices: AtomicU32,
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
                .map(|_| Probe { target: AtomicU64::new(u64::MAX), ring: atomics(PROBE_LEN) })
                .collect(),
            probe_head: AtomicU32::new(0),
            probe_count: AtomicU32::new(0),
            watches: (0..WATCHES)
                .map(|_| Watch {
                    target: AtomicU64::new(u64::MAX),
                    len: AtomicU32::new(0),
                    values: atomics(WATCH_LEN),
                })
                .collect(),
            looked: AtomicBool::new(false),
            voices: AtomicU32::new(0),
        });
        let sr = opts.sample_rate;
        let mut host = Host {
            shared: shared.clone(),
            registry: ParamRegistry::default(),
            bank: Arc::default(),
            opts,
            mode,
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

    /// Change polyphony, unison, glide. Recompiles if the lane count changes.
    pub fn set_voice_mode(&mut self, patch: &Patch, mode: VoiceMode) -> Result<(), CompileError> {
        self.mode = mode;
        let _ = self.shared.modes.force_push(mode);
        if mode.lanes() != self.opts.voices {
            self.opts.voices = mode.lanes();
            self.load(patch)?;
        }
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
        if self.probed != signals[..signals.len().min(PROBES)] {
            self.probed = signals[..signals.len().min(PROBES)].to_vec();
            self.retarget();
        }
    }

    /// Choose the chips (node keys) whose telemetry to record.
    pub fn watch(&mut self, chips: &[u64]) {
        if self.watched != chips[..chips.len().min(WATCHES)] {
            self.watched = chips[..chips.len().min(WATCHES)].to_vec();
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
        let Some(tap) = self.probed.get(i).and_then(|k| self.info.signals.get(k)) else {
            out.fill(0.0);
            return false;
        };
        if tap.signal == Signal::Const {
            out.fill(tap.value);
            return true;
        }
        let head = self.shared.probe_head.load(Ordering::Acquire) as usize;
        let ring = &self.shared.probes[i].ring;
        let n = out.len().min(PROBE_LEN);
        for (k, o) in out[..n].iter_mut().enumerate() {
            let at = (head + PROBE_LEN - n + k) % PROBE_LEN;
            *o = f32::from_bits(ring[at].load(Ordering::Relaxed));
        }
        tap.reg.is_some()
    }

    /// Where the probes write next, modulo [`PROBE_LEN`]: tells how many
    /// samples are new since the last look.
    pub fn probe_head(&self) -> usize {
        self.shared.probe_head.load(Ordering::Acquire) as usize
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
}

/// Knob smoothing time.
const GLIDE_SECONDS: f32 = 0.006;
/// Effects and idle synths stop computing after this much silence, which
/// must be longer than any gap between echoes.
const SLEEP_SECONDS: f32 = 5.0;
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
        !self.plain && self.quiet as f32 > SLEEP_SECONDS * self.sr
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

    /// Kill all sound and state, as if just loaded.
    pub fn reset(&mut self) {
        self.voices.reset();
        self.program.reset();
        self.quiet = 0;
    }

    /// Take in edits without making a sound, for a device that is switched
    /// off. Call it instead of [`Self::process`]. Is it another patch now?
    pub fn idle(&mut self) -> bool {
        let before = self.program.generation;
        self.poll();
        self.program.generation != before
    }

    fn poll(&mut self) {
        while let Some(mode) = self.shared.modes.pop() {
            self.voices.set_mode(mode);
        }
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
            let old = std::mem::replace(&mut self.program, next);
            if let Err(old) = self.shared.graveyard.push(old) {
                // Host isn't collecting; leak rather than free on this thread.
                std::mem::forget(old);
            }
            self.quiet = 0;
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
            self.voices.end(&self.program.lanes, n);

            let nout = self.program.num_outputs();
            for (c, o) in out.iter_mut().enumerate() {
                let src = &self.program.output(c.min(nout - 1))[..n];
                let mut peak = 0.0f32;
                for (d, s) in o[at..at + n].iter_mut().zip(src) {
                    let x = if s.is_finite() { s.clamp(-1000.0, 1000.0) } else { 0.0 };
                    sane &= s.is_finite();
                    *d = x;
                    peak = peak.max(x.abs());
                }
                audible |= peak > QUIET;
            }
            self.record(n);
            at += n;
            if !sane {
                // Whatever went round in a loop has grown beyond all numbers
                // and would never come back by itself.
                self.program.reset();
                sane = true;
            }
        }
        // Events past the end belong to nobody else: play them now.
        for e in &events[next..] {
            self.voices.event(&e.event, self.program.choke.as_deref());
        }
        self.quiet = if audible || self.voices.active() > 0 { 0 } else { self.quiet + frames as u64 };
        self.shared.voices.store(self.voices.sounding() as u32, Ordering::Relaxed);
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
        let head = self.shared.probe_head.load(Ordering::Relaxed) as usize;
        for p in &self.shared.probes[..count.min(PROBES)] {
            let t = p.target.load(Ordering::Relaxed);
            let current = t != u64::MAX && t >> 32 == self.program.generation & 0xffff_ffff;
            let o = Operand { base: (t as u32) >> 1, stride: (t & 1) as u32 };
            let lane = if o.stride == 1 { self.voices.focus().min(self.program.voices - 1) } else { 0 };
            let src = if current { Some(self.program.reg(o.base + lane as u32)) } else { None };
            for i in 0..n {
                let x = src.map_or(0.0, |s| s[i]);
                p.ring[(head + i) % PROBE_LEN].store(x.to_bits(), Ordering::Relaxed);
            }
        }
        self.shared
            .probe_head
            .store(((head + n) % PROBE_LEN) as u32, Ordering::Release);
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
