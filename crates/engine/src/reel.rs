//! Long recordings of what a player made ahead of time, for pictures that
//! are shown when it is heard. All devices share a few reels: only what is
//! on the screen needs one, and only while somebody works ahead.
//!
//! Reels are never freed, and everything in them is atomic. So the audio
//! thread may still write to one that has just changed hands: at worst a
//! picture shows a few wrong samples.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Samples on a reel, a power of two: 2.7 seconds at 48 kHz.
pub(crate) const REEL: usize = 1 << 17;
/// Half a megabyte each, once they are used.
const REELS: usize = 96;

struct Reel {
    taken: AtomicBool,
    tape: OnceLock<Box<[AtomicU32]>>,
}

static SHELF: [Reel; REELS] = [const { Reel { taken: AtomicBool::new(false), tape: OnceLock::new() } }; REELS];

const NONE: u32 = u32::MAX;

/// Place for a reel. The control side puts one in and takes it out, the
/// audio side writes to it if it is there.
pub(crate) struct Holder(AtomicU32);

impl Default for Holder {
    fn default() -> Self {
        Self(AtomicU32::new(NONE))
    }
}

impl Holder {
    pub fn tape(&self) -> Option<&'static [AtomicU32]> {
        let i = self.0.load(Ordering::Acquire);
        SHELF.get(i as usize)?.tape.get().map(|t| &**t)
    }

    /// Forget what is on it.
    pub fn wipe(&self) {
        if let Some(t) = self.tape() {
            t.iter().for_each(|x| x.store(0, Ordering::Relaxed));
        }
    }

    /// An empty reel, unless there is one already or all are in use. True if
    /// there is a new one.
    pub fn fetch(&self) -> bool {
        if self.0.load(Ordering::Relaxed) != NONE {
            return false;
        }
        let free = |r: &Reel| r.taken.compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed).is_ok();
        let Some(i) = SHELF.iter().position(free) else {
            return false;
        };
        SHELF[i].tape.get_or_init(|| (0..REEL).map(|_| AtomicU32::new(0)).collect());
        self.0.store(i as u32, Ordering::Release);
        self.wipe();
        true
    }

    pub fn give_back(&self) {
        let i = self.0.swap(NONE, Ordering::AcqRel);
        if let Some(r) = SHELF.get(i as usize) {
            r.taken.store(false, Ordering::Release);
        }
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        self.give_back();
    }
}
