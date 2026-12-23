//! Threading model.
//!
//! * [`Host`] lives on the control/UI thread. It compiles patches, works out
//!   which state carries over, and sends finished programs to the audio side.
//! * [`Engine`] lives on the audio thread. It never allocates, locks or
//!   frees: new programs arrive through a lock-free queue, and replaced ones
//!   go back through another queue to be dropped by the host.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use crossbeam_queue::ArrayQueue;

use crate::CompileError;
use crate::compile::{
    CompileInfo, CompileOptions, PARAM_CAPACITY, ParamRegistry, compile_with_info, migration_map,
};
use crate::graph::Patch;
use crate::program::{Program, StateEntry};
use crate::voices::VoiceAllocator;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    NoteOn { note: u8, velocity: f32 },
    NoteOff { note: u8 },
    AllNotesOff,
}

/// Knob values, shared lock-free between threads.
pub struct ParamBank {
    values: Box<[AtomicU32]>,
}

impl ParamBank {
    fn new() -> Self {
        Self {
            values: (0..PARAM_CAPACITY).map(|_| AtomicU32::new(0)).collect(),
        }
    }
    pub fn set(&self, slot: usize, v: f32) {
        self.values[slot].store(v.to_bits(), Ordering::Relaxed);
    }
    #[inline]
    pub fn get(&self, slot: usize) -> f32 {
        f32::from_bits(self.values[slot].load(Ordering::Relaxed))
    }
}

pub struct Shared {
    events: ArrayQueue<Event>,
    swaps: ArrayQueue<Box<Program>>,
    graveyard: ArrayQueue<Box<Program>>,
    pub params: ParamBank,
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
    opts: CompileOptions,
    layout: Vec<StateEntry>,
    generation: u64,
    info: CompileInfo,
}

impl Host {
    pub fn new(patch: &Patch, opts: CompileOptions) -> Result<(Host, Engine), CompileError> {
        let shared = Arc::new(Shared {
            events: ArrayQueue::new(4096),
            swaps: ArrayQueue::new(8),
            graveyard: ArrayQueue::new(16),
            params: ParamBank::new(),
        });
        let mut host = Host {
            shared: shared.clone(),
            registry: ParamRegistry::default(),
            opts,
            layout: Vec::new(),
            generation: 0,
            info: CompileInfo::default(),
        };
        let program = host.build(patch)?;
        let engine = Engine {
            voices: VoiceAllocator::new(program.voices),
            program,
            shared,
        };
        Ok((host, engine))
    }

    fn build(&mut self, patch: &Patch) -> Result<Box<Program>, CompileError> {
        let (mut program, info) = compile_with_info(patch, &self.opts, &mut self.registry)?;
        self.info = info;
        for (slot, default) in self.registry.fresh.drain(..) {
            self.shared.params.set(slot as usize, default);
        }
        program.migrate_from = self.generation;
        program.migrate_map = migration_map(&self.layout, &program.state_layout);
        self.generation += 1;
        program.generation = self.generation;
        self.layout = program.state_layout.clone();
        Ok(Box::new(program))
    }

    /// Compile `patch` and hot-swap it in. State of every node whose path
    /// still exists carries over; new nodes start from zero.
    ///
    /// Returns how many state values were carried over.
    pub fn load(&mut self, patch: &Patch) -> Result<usize, CompileError> {
        let program = self.build(patch)?;
        let carried = program.migrate_map.len();
        self.shared
            .swaps
            .push(program)
            .map_err(|_| CompileError("audio thread isn't consuming programs".into()))?;
        Ok(carried)
    }

    /// Facts about the most recent successful compile.
    pub fn info(&self) -> &CompileInfo {
        &self.info
    }

    pub fn sample_rate(&self) -> f32 {
        self.opts.sample_rate
    }

    pub fn sender(&self) -> EventSender {
        EventSender(self.shared.clone())
    }

    pub fn send(&self, ev: Event) -> bool {
        self.shared.events.push(ev).is_ok()
    }

    pub fn set_param(&self, name: &str, v: f32) -> bool {
        match self.registry.lookup(name) {
            Some(slot) => {
                self.shared.params.set(slot as usize, v);
                true
            }
            None => false,
        }
    }

    pub fn param(&self, name: &str) -> Option<f32> {
        self.registry
            .lookup(name)
            .map(|s| self.shared.params.get(s as usize))
    }

    pub fn param_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.registry.names().map(String::from).collect();
        v.sort();
        v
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
}

impl Engine {
    pub fn program(&self) -> &Program {
        &self.program
    }

    pub fn active_voices(&self) -> usize {
        self.voices.active()
    }

    fn poll(&mut self) {
        while let Some(mut next) = self.shared.swaps.pop() {
            if next.migrate_from == self.program.generation {
                for &(o, n) in &next.migrate_map {
                    next.state[n as usize] = self.program.state[o as usize];
                }
            }
            self.voices.set_count(next.voices);
            let old = std::mem::replace(&mut self.program, next);
            if let Err(old) = self.shared.graveyard.push(old) {
                // Host isn't collecting; leak rather than free on this thread.
                std::mem::forget(old);
            }
        }
        while let Some(ev) = self.shared.events.pop() {
            match ev {
                Event::NoteOn { note, velocity } if velocity > 0.0 => {
                    self.voices.note_on(note, velocity)
                }
                Event::NoteOn { note, .. } | Event::NoteOff { note } => self.voices.note_off(note),
                Event::AllNotesOff => self.voices.all_notes_off(),
            }
        }
    }

    /// Render interleaved audio. Events and program swaps queued before this
    /// call take effect at its first frame.
    pub fn process(&mut self, out: &mut [f32], channels: usize) {
        self.poll();
        self.program.load_params(&self.shared.params);
        let nout = self.program.num_outputs();
        for frame in out.chunks_mut(channels) {
            self.voices.write(&mut self.program);
            self.program.tick();
            self.voices.clear_triggers();
            for (c, s) in frame.iter_mut().enumerate() {
                *s = self.program.output(c.min(nout - 1));
            }
        }
    }
}
