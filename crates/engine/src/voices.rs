//! Voice allocation: turns note events into per-voice note/gate/velocity/
//! trigger lanes. Lives on the audio thread, outside the patch graph.

use crate::compile::MAX_VOICES;
use crate::program::Program;

#[derive(Clone, Copy, Debug, Default)]
struct Voice {
    note: f32,
    gate: bool,
    velocity: f32,
    trigger: bool,
    /// Clock value at last note-on (if gated) or note-off (if released).
    stamp: u64,
}

#[derive(Debug)]
pub struct VoiceAllocator {
    voices: [Voice; MAX_VOICES],
    count: usize,
    clock: u64,
}

impl VoiceAllocator {
    pub fn new(count: usize) -> Self {
        Self {
            voices: [Voice::default(); MAX_VOICES],
            count: count.clamp(1, MAX_VOICES),
            clock: 0,
        }
    }

    pub fn set_count(&mut self, count: usize) {
        let count = count.clamp(1, MAX_VOICES);
        for v in &mut self.voices[count..] {
            v.gate = false;
        }
        self.count = count;
    }

    pub fn note_on(&mut self, note: u8, velocity: f32) {
        self.clock += 1;
        let active = &mut self.voices[..self.count];
        // Prefer the voice released longest ago; otherwise steal the oldest.
        let idx = active
            .iter()
            .enumerate()
            .filter(|(_, v)| !v.gate)
            .min_by_key(|(_, v)| v.stamp)
            .or_else(|| active.iter().enumerate().min_by_key(|(_, v)| v.stamp))
            .map(|(i, _)| i)
            .unwrap_or(0);
        active[idx] = Voice {
            note: note as f32,
            gate: true,
            velocity,
            trigger: true,
            stamp: self.clock,
        };
    }

    pub fn note_off(&mut self, note: u8) {
        self.clock += 1;
        for v in &mut self.voices[..self.count] {
            if v.gate && v.note == note as f32 {
                v.gate = false;
                v.stamp = self.clock;
            }
        }
    }

    pub fn all_notes_off(&mut self) {
        for v in &mut self.voices {
            v.gate = false;
        }
    }

    #[inline]
    pub(crate) fn write(&self, program: &mut Program) {
        for (lane, v) in self.voices[..self.count].iter().enumerate() {
            program.write_voice(
                lane,
                v.note,
                v.gate as u8 as f32,
                v.velocity,
                v.trigger as u8 as f32,
            );
        }
    }

    #[inline]
    pub(crate) fn clear_triggers(&mut self) {
        for v in &mut self.voices[..self.count] {
            v.trigger = false;
        }
    }

    pub fn active(&self) -> usize {
        self.voices[..self.count].iter().filter(|v| v.gate).count()
    }
}
