//! Changing notes: pure functions on a list of notes and a selection.
//!
//! Everything works on a [`Phrase`] and touches only the picked notes. The
//! note editor takes a phrase from a clip, changes it, and puts it back as
//! one undo step.

pub mod harmony;
mod make;
mod shape;

use std::collections::BTreeSet;

use innards_dsp::singer;
use innards_song::{Note, Tick};

pub use make::{Feel, Melody, euclid};
pub use shape::{Arp, Strum};

/// Shortest note anything here leaves behind (a 128th).
pub const SHORTEST: Tick = 30;

/// Positions in the note list.
pub type Pick = BTreeSet<usize>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Phrase {
    pub notes: Vec<Note>,
    pub pick: Pick,
}

impl Phrase {
    pub fn new(notes: Vec<Note>, pick: Pick) -> Self {
        let n = notes.len();
        Self { notes, pick: pick.into_iter().filter(|i| *i < n).collect() }
    }

    /// Everything picked if nothing was: what tools work on.
    pub fn or_all(mut self) -> Self {
        if self.pick.is_empty() {
            self.pick = (0..self.notes.len()).collect();
        }
        self
    }

    pub fn picked(&self) -> impl Iterator<Item = &Note> {
        self.pick.iter().filter_map(|i| self.notes.get(*i))
    }

    pub fn each(&mut self, mut f: impl FnMut(&mut Note)) {
        for i in &self.pick {
            if let Some(n) = self.notes.get_mut(*i) {
                f(n);
            }
        }
    }

    /// First start and last end of the picked notes.
    pub fn span(&self) -> Option<(Tick, Tick)> {
        let a = self.picked().map(|n| n.start).min()?;
        Some((a, self.picked().map(|n| n.end()).max()?))
    }

    /// Lowest and highest picked key.
    pub fn keys(&self) -> Option<(u8, u8)> {
        Some((self.picked().map(|n| n.key).min()?, self.picked().map(|n| n.key).max()?))
    }

    /// Picked positions grouped by start, in time; keys rising in a group.
    /// Starts within `slack` of the group's first belong together.
    pub fn chords(&self, slack: Tick) -> Vec<Vec<usize>> {
        let mut order: Vec<usize> = self.pick.iter().copied().filter(|i| *i < self.notes.len()).collect();
        order.sort_by_key(|i| (self.notes[*i].start, self.notes[*i].key));
        let mut out: Vec<Vec<usize>> = Vec::new();
        for i in order {
            match out.last_mut() {
                Some(g) if self.notes[i].start - self.notes[g[0]].start <= slack => g.push(i),
                _ => out.push(vec![i]),
            }
        }
        for g in &mut out {
            g.sort_by_key(|i| self.notes[*i].key);
        }
        out
    }

    // ---- adding and removing ----------------------------------------------------

    /// Add notes; they become the picked ones.
    pub fn add(&mut self, new: impl IntoIterator<Item = Note>) {
        let from = self.notes.len();
        self.notes.extend(new);
        self.pick = (from..self.notes.len()).collect();
    }

    /// Keep only the notes `f` says; the picked ones stay picked.
    pub fn retain(&mut self, mut f: impl FnMut(usize, &Note) -> bool) {
        let mut pick = Pick::new();
        let mut kept = Vec::with_capacity(self.notes.len());
        for (i, n) in std::mem::take(&mut self.notes).into_iter().enumerate() {
            if f(i, &n) {
                if self.pick.contains(&i) {
                    pick.insert(kept.len());
                }
                kept.push(n);
            }
        }
        (self.notes, self.pick) = (kept, pick);
    }

    pub fn delete(&mut self) {
        let pick = std::mem::take(&mut self.pick);
        self.retain(|i, _| !pick.contains(&i));
    }

    /// The picked notes, the first starting at 0.
    pub fn copy(&self) -> Vec<Note> {
        let from = self.span().map_or(0, |s| s.0);
        let mut v: Vec<Note> = self.picked().map(|n| Note { start: n.start - from, ..n.clone() }).collect();
        v.sort_by_key(|n| (n.start, n.key));
        v
    }

    pub fn paste(&mut self, notes: &[Note], at: Tick) {
        self.add(notes.iter().map(|n| Note { start: n.start + at, ..n.clone() }));
    }

    /// Copy the picked notes right behind themselves, `grid` deciding where
    /// that is: a pattern of one bar repeats on the next bar.
    pub fn duplicate(&mut self, grid: Tick) {
        let Some((a, b)) = self.span() else { return };
        let g = grid.max(1);
        let by = ((b - a + g - 1) / g * g).max(g);
        let copy = self.copy();
        self.paste(&copy, a + by);
    }

    /// Of notes on one key, a later one ends the earlier; of two at the same
    /// time the picked one stays.
    pub fn tidy(&mut self) {
        let mut order: Vec<usize> = (0..self.notes.len()).collect();
        order.sort_by_key(|&i| (self.notes[i].key, self.notes[i].start, !self.pick.contains(&i)));
        let mut drop = BTreeSet::new();
        let mut last: Option<usize> = None;
        for i in order {
            if let Some(l) = last.filter(|l| self.notes[*l].key == self.notes[i].key) {
                if self.notes[l].start == self.notes[i].start {
                    drop.insert(i);
                    continue;
                }
                let room = self.notes[i].start - self.notes[l].start;
                self.notes[l].len = self.notes[l].len.min(room);
            }
            last = Some(i);
        }
        if !drop.is_empty() {
            self.retain(|i, _| !drop.contains(&i));
        }
    }

    // ---- moving -------------------------------------------------------------------

    /// Move by ticks and semitones. The group keeps its shape: at the edges
    /// it stops as a whole.
    pub fn shift(&mut self, dt: Tick, dk: i32) {
        let (Some((a, _)), Some((lo, hi))) = (self.span(), self.keys()) else { return };
        let dt = dt.max(-a);
        let dk = dk.clamp(-(lo as i32), 127 - hi as i32);
        self.each(|n| {
            n.start += dt;
            n.key = (n.key as i32 + dk) as u8;
        });
    }

    /// Move the ends; notes get no shorter than [`SHORTEST`].
    pub fn move_ends(&mut self, dt: Tick) {
        self.each(|n| n.len = (n.len + dt).max(SHORTEST.min(n.len)));
    }

    /// Move the starts, leaving the ends in place.
    pub fn move_starts(&mut self, dt: Tick) {
        self.each(|n| {
            let end = n.end();
            n.start = (n.start + dt).clamp(0, end - SHORTEST.min(n.len));
            n.len = end - n.start;
        });
    }

    pub fn louder(&mut self, by: f32) {
        self.each(|n| n.vel = (n.vel + by).clamp(0.01, 1.0));
    }

    // ---- switches -------------------------------------------------------------------

    /// Mute all, or unmute if all are muted.
    pub fn toggle_mute(&mut self) {
        let on = !self.picked().all(|n| n.muted);
        self.each(|n| n.muted = on);
    }
    pub fn toggle_slide(&mut self) {
        let on = !self.picked().all(|n| n.slide);
        self.each(|n| n.slide = on);
    }

    // ---- cutting ----------------------------------------------------------------------

    /// Cut the picked notes at `at`. Returns whether it went through any.
    pub fn split(&mut self, at: Tick) -> bool {
        let mut new = Vec::new();
        self.each(|n| {
            if n.start < at && at < n.end() {
                let lyric = if n.lyric.is_empty() { String::new() } else { "-".into() };
                new.push(Note { start: at, len: n.end() - at, lyric, ..n.clone() });
                n.len = at - n.start;
            }
        });
        let from = self.notes.len();
        self.notes.extend(new);
        self.pick.extend(from..self.notes.len());
        self.notes.len() > from
    }

    /// Join picked notes of the same key into one, over any gap.
    pub fn join(&mut self) {
        let mut order: Vec<usize> = self.pick.iter().copied().collect();
        order.sort_by_key(|&i| (self.notes[i].key, self.notes[i].start));
        let mut drop = BTreeSet::new();
        let mut first: Option<usize> = None;
        for i in order {
            match first.filter(|f| self.notes[*f].key == self.notes[i].key) {
                Some(f) => {
                    let end = self.notes[f].end().max(self.notes[i].end());
                    self.notes[f].len = end - self.notes[f].start;
                    drop.insert(i);
                }
                None => first = Some(i),
            }
        }
        self.retain(|i, _| !drop.contains(&i));
    }

    // ---- words --------------------------------------------------------------------------

    /// Picked positions in singing order.
    pub fn order(&self) -> Vec<usize> {
        self.chords(0).into_iter().flatten().collect()
    }

    /// Lay words on the picked notes, one syllable each; notes without one
    /// are cleared.
    pub fn sing(&mut self, syllables: &[String]) {
        for (n, i) in self.order().into_iter().enumerate() {
            self.notes[i].lyric = syllables.get(n).cloned().unwrap_or_default();
        }
    }

    /// Words of all notes in order, whose they are, and which are picked.
    fn lyrics(&self) -> (Vec<&str>, Vec<usize>, Vec<usize>) {
        let order = Self::new(self.notes.clone(), (0..self.notes.len()).collect()).order();
        let picked = (0..order.len()).filter(|n| self.pick.contains(&order[*n])).collect();
        (order.iter().map(|i| self.notes[*i].lyric.as_str()).collect(), order, picked)
    }

    /// Whether all picked notes with words on them are sung this way.
    pub fn is_sung(&self, way: singer::Way) -> bool {
        let (words, _, picked) = self.lyrics();
        singer::is_marked(&words, &picked, way)
    }

    /// Write or take away a sign for how the picked notes are sung.
    pub fn sing_like(&mut self, sign: &singer::Sign, on: bool) {
        let (words, order, picked) = self.lyrics();
        for (i, l) in order.into_iter().zip(singer::mark(&words, &picked, sign, on)) {
            self.notes[i].lyric = l;
        }
    }

    /// The words on the picked notes as one line.
    pub fn words(&self) -> String {
        let mut out = String::new();
        for i in self.order() {
            let l = self.notes[i].lyric.as_str();
            if l.is_empty() {
                continue;
            }
            if !out.is_empty() && (l.starts_with('-') || !out.ends_with('-') || out.ends_with(" -")) {
                out.push(' ');
            }
            out.push_str(l);
        }
        out
    }
}

/// Small, fast, repeatable randomness.
#[derive(Clone, Copy)]
pub(crate) struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03)
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// 0..1
    pub fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    /// −1..1, near 0 more often.
    pub fn around(&mut self) -> f32 {
        self.unit() + self.unit() - 1.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

#[cfg(test)]
mod tests;
