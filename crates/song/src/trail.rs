//! What was made for which time. A player in a browser works ahead, by a
//! second or more when nobody plays along. The trail tells what is heard
//! meanwhile, so that playhead and meters show that, and where the song was
//! some frames ago, so that it can go back there after an edit.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::rig::{load, store};

/// Buffers that are remembered: 2.7 seconds in pieces of 512 frames.
const LENGTH: usize = innards_engine::PAST;

/// Where the song was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub tick: f64,
    pub seconds: f64,
}

/// The start of a buffer, with the heads of both taps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Moment {
    pub place: Place,
    pub head: u32,
    pub focus: u32,
}

#[derive(Default)]
struct Step {
    heard: AtomicU64,
    tick: AtomicU64,
    seconds: AtomicU64,
    frames: AtomicU32,
    head: AtomicU32,
    focus: AtomicU32,
}

/// Written by the audio side only.
pub(crate) struct Trail {
    steps: Box<[Step]>,
    /// The buffers of this playback that are still known, by number.
    from: AtomicU32,
    to: AtomicU32,
}

impl Trail {
    pub fn new() -> Self {
        Self { steps: (0..LENGTH).map(|_| Step::default()).collect(), from: AtomicU32::new(0), to: AtomicU32::new(0) }
    }

    /// Playback begins.
    pub fn clear(&self) {
        self.from.store(self.next(), Ordering::Release);
    }

    /// The number of the buffer that comes next.
    pub fn next(&self) -> u32 {
        self.to.load(Ordering::Acquire)
    }

    pub fn put(&self, heard: f64, frames: usize, m: Moment) {
        let n = self.next();
        let s = self.step(n);
        s.heard.store(heard.to_bits(), Ordering::Relaxed);
        s.tick.store(m.place.tick.to_bits(), Ordering::Relaxed);
        s.seconds.store(m.place.seconds.to_bits(), Ordering::Relaxed);
        s.frames.store(frames as u32, Ordering::Relaxed);
        s.head.store(m.head, Ordering::Relaxed);
        s.focus.store(m.focus, Ordering::Relaxed);
        self.from.fetch_max((n + 1).saturating_sub(LENGTH as u32), Ordering::AcqRel);
        self.to.store(n + 1, Ordering::Release);
    }

    /// Forget the latest buffers, as many as fit into `spare` frames. Returns
    /// how many frames that were, and where the first of them began.
    pub fn back(&self, spare: usize) -> Option<(usize, Moment)> {
        let to = self.next();
        let (mut frames, mut first) = (0, to);
        for n in (self.first()..to).rev() {
            let more = frames + self.step(n).frames.load(Ordering::Relaxed) as usize;
            if more > spare {
                break;
            }
            (frames, first) = (more, n);
        }
        (first < to).then(|| {
            self.to.store(first, Ordering::Release);
            (frames, self.moment(first))
        })
    }

    /// The number of the buffer that is heard at this time.
    pub fn at(&self, time: f64) -> Option<u32> {
        let heard = |n: &u32| f64::from_bits(self.step(*n).heard.load(Ordering::Relaxed)) <= time;
        (self.first()..self.next()).rev().find(heard)
    }

    pub fn moment(&self, n: u32) -> Moment {
        let s = self.step(n);
        let float = |a: &AtomicU64| f64::from_bits(a.load(Ordering::Relaxed));
        Moment {
            place: Place { tick: float(&s.tick), seconds: float(&s.seconds) },
            head: s.head.load(Ordering::Relaxed),
            focus: s.focus.load(Ordering::Relaxed),
        }
    }

    fn first(&self) -> u32 {
        self.from.load(Ordering::Acquire)
    }

    fn step(&self, n: u32) -> &Step {
        &self.steps[n as usize % LENGTH]
    }
}

/// Levels of one track along the trail: two peaks, two loudnesses, fader
/// and pan.
pub(crate) struct Past(Box<[[AtomicU32; 6]]>);

impl Past {
    pub fn new() -> Self {
        Self((0..LENGTH).map(|_| Default::default()).collect())
    }

    pub fn put(&self, n: u32, levels: [f32; 6]) {
        for (a, x) in self.0[n as usize % LENGTH].iter().zip(levels) {
            store(a, x);
        }
    }

    pub fn get(&self, n: u32) -> [f32; 6] {
        self.0[n as usize % LENGTH].each_ref().map(load)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment(n: u32) -> Moment {
        Moment { place: Place { tick: n as f64 * 10.0, seconds: n as f64 }, head: n * 512, focus: 0 }
    }

    #[test]
    fn tells_what_is_heard_and_goes_back() {
        let t = Trail::new();
        assert_eq!((t.at(1e9), t.back(1 << 20)), (None, None));
        for n in 0..1000 {
            t.put(n as f64, 512, moment(n));
        }
        assert_eq!(t.at(990.5), Some(990));
        assert_eq!(t.at(10.0), None, "long forgotten");
        assert_eq!(t.back(511), None);
        assert_eq!(t.back(3 * 512 + 100), Some((3 * 512, moment(997))));
        assert_eq!(t.at(5000.0), Some(996));
        // As far as nothing was overwritten.
        assert_eq!(t.back(1 << 20), Some(((LENGTH - 3) * 512, moment(1000 - LENGTH as u32))));
        t.clear();
        assert_eq!((t.at(5000.0), t.back(1 << 20)), (None, None));
    }
}
