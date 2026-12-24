//! What the transport did lately, frame by frame.
//!
//! Some tracks come late, since their devices look ahead. All others wait for
//! them: they do what the transport did some time ago, rather than doing it at
//! once and keeping the sound back. So a rewiring has no sound to lose, and
//! what is played or sung into a track that waits is heard at once.

use innards_dsp::BLOCK;

use crate::model::PPQ;
use crate::tempo::TempoMap;

/// A stretch of time with uniform transport state.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Slice {
    /// Frames made before it.
    pub from: u64,
    /// The same, counted from the start of the buffer it is looked at in.
    pub at: usize,
    pub n: usize,
    pub playing: bool,
    /// Song position at the start and end.
    pub tick: (f64, f64),
    pub seconds: f64,
    pub beat: f64,
    pub bpm: f32,
    pub jump: Jump,
    /// Playback has just been stopped.
    pub release: bool,
    /// Where the metronome is, from and to: with the song, or ahead of it
    /// while counting in.
    pub beats: Option<(f64, f64)>,
    /// Nothing was made yet at that time.
    pub before: bool,
}

/// How the song got to where a slice starts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Jump {
    /// It went on.
    #[default]
    No,
    /// The loop started over, or the song begins after a count-in: end the
    /// song's notes, not the player's.
    Loop,
    /// Playback starts here or was moved here: end all notes.
    Seek,
}

impl Slice {
    fn end(&self) -> u64 {
        self.from + self.n as u64
    }

    /// The part between two frames that lie in it.
    fn part(&self, from: u64, to: u64, sr: f64) -> Slice {
        let (a, b) = ((from - self.from) as usize, (to - self.from) as usize);
        if a == 0 && b == self.n {
            return *self;
        }
        let place = |(x, y): (f64, f64), k: usize| if k == self.n { y } else { x + (y - x) * k as f64 / self.n as f64 };
        let seconds = a as f64 / sr;
        Slice {
            from,
            n: b - a,
            tick: (place(self.tick, a), place(self.tick, b)),
            seconds: if self.playing { self.seconds + seconds } else { self.seconds },
            beat: self.beat + seconds * self.bpm as f64 / 60.0,
            jump: if a == 0 { self.jump } else { Jump::No },
            release: self.release && a == 0,
            beats: self.beats.map(|x| (place(x, a), place(x, b))),
            ..*self
        }
    }
}

/// Longest time that a track waits for others, in frames.
pub(crate) const MOST_WAIT: usize = 1 << 17;
/// Slices that are remembered: enough for [`MOST_WAIT`] in buffers of 16
/// frames, and for what a player in a browser has made ahead.
const LENGTH: usize = 1 << 14;
/// Counting starts here, so that nobody looks at frames below zero.
const START: u64 = 1 << 40;

pub(crate) struct Course {
    slices: Box<[Slice]>,
    first: usize,
    len: usize,
    end: u64,
    sr: f64,
}

impl Course {
    pub fn new(sr: f32) -> Self {
        Self { slices: vec![Slice::default(); LENGTH].into(), first: 0, len: 0, end: START, sr: sr as f64 }
    }

    /// All frames so far.
    pub fn end(&self) -> u64 {
        self.end
    }

    /// `s` comes next; it need not know when that is.
    pub fn push(&mut self, s: Slice) {
        if self.len == LENGTH {
            self.first = (self.first + 1) % LENGTH;
            self.len -= 1;
        }
        self.slices[(self.first + self.len) % LENGTH] = Slice { from: self.end, ..s };
        self.len += 1;
        self.end += s.n as u64;
    }

    /// Forget the last `frames`. Returns how the song had got to where they
    /// began.
    pub fn back(&mut self, frames: usize) -> Jump {
        self.end -= frames as u64;
        let mut jump = Jump::No;
        while self.len > 0 && self.get(self.len - 1).from >= self.end {
            self.len -= 1;
            jump = self.get(self.len).jump;
        }
        if self.len > 0 && self.get(self.len - 1).end() > self.end {
            let last = (self.first + self.len - 1) % LENGTH;
            self.slices[last] = self.slices[last].part(self.slices[last].from, self.end, self.sr);
            jump = Jump::No;
        }
        jump
    }

    fn get(&self, i: usize) -> &Slice {
        &self.slices[(self.first + i) % LENGTH]
    }

    /// The first slice that doesn't satisfy `p`, as all after it don't.
    fn find(&self, p: impl Fn(&Slice) -> bool) -> usize {
        let (mut lo, mut hi) = (0, self.len);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if p(self.get(mid)) { lo = mid + 1 } else { hi = mid }
        }
        lo
    }

    /// The slices of `frames` frames from the frame `from` on.
    pub fn view(&self, from: u64, frames: usize) -> impl Iterator<Item = Slice> {
        let to = from + frames as u64;
        let (mut at, mut i) = (from, self.find(|s| s.end() <= from));
        std::iter::from_fn(move || {
            if at >= to {
                return None;
            }
            let s = if i < self.len { *self.get(i) } else { Slice::default() };
            let mut out = if i < self.len && s.from <= at {
                i += 1;
                s.part(at, s.end().min(to), self.sr)
            } else {
                let next = if i < self.len { s.from.min(to) } else { to };
                Slice {
                    n: ((next - at) as usize).min(BLOCK),
                    tick: (s.tick.0, s.tick.0),
                    seconds: s.seconds,
                    beat: s.beat,
                    bpm: s.bpm.max(1.0),
                    before: true,
                    ..Default::default()
                }
            };
            out.at = (at - from) as usize;
            at += out.n as u64;
            Some(out)
        })
    }

    /// Where the song had come to by the frame `frame`.
    pub fn tick(&self, frame: u64) -> f64 {
        let i = self.find(|s| s.end() < frame);
        if i == self.len {
            return if i > 0 { self.get(i - 1).tick.1 } else { 0.0 };
        }
        let s = self.get(i);
        if frame <= s.from {
            return s.tick.0;
        }
        s.part(s.from, frame, self.sr).tick.1
    }

    /// The tempo has changed, and the song, now at `tick`, will go on with the
    /// other one. The last `frames` get the places that lead there.
    pub fn retune(&mut self, tempo: &TempoMap, tick: f64, frames: usize) {
        // Of what comes after: the tick as it was, and the seconds now.
        let mut next = (tick, tempo.seconds(tick));
        for i in (0..self.len).rev() {
            let s = &mut self.slices[(self.first + i) % LENGTH];
            if s.end() + (frames as u64) < self.end {
                break;
            }
            let was = s.tick;
            if s.playing {
                let end = if was.1 == next.0 { next.1 } else { tempo.seconds(was.1) };
                s.seconds = end - s.n as f64 / self.sr;
                s.tick = (tempo.tick(s.seconds), tempo.tick(end));
                s.beat = s.tick.0 / PPQ as f64;
                s.beats = Some(s.tick);
            } else {
                s.seconds = tempo.seconds(was.0);
            }
            s.bpm = tempo.bpm_at(s.tick.0) as f32;
            next = (was.0, s.seconds);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempo::TempoPoint;

    fn slice(n: usize, tick: (f64, f64)) -> Slice {
        Slice { n, playing: true, tick, seconds: tick.0 / 1920.0, beat: tick.0 / 960.0, bpm: 120.0, ..Default::default() }
    }

    #[test]
    fn a_late_look_sees_what_was_done_then() {
        let mut c = Course::new(1920.0);
        // One tick per frame, with a jump from 200 to 1000.
        c.push(Slice { jump: Jump::Seek, ..slice(64, (100.0, 164.0)) });
        c.push(slice(36, (164.0, 200.0)));
        c.push(Slice { jump: Jump::Loop, ..slice(64, (1000.0, 1064.0)) });
        let now = c.end();
        for late in [0u64, 10, 64, 100, 131] {
            let frame = now - late;
            let seen: Vec<Slice> = c.view(frame - 30, 30).collect();
            assert_eq!(seen.iter().map(|s| s.n).sum::<usize>(), 30);
            for s in seen {
                assert!((c.tick(frame - 30 + (s.at + s.n) as u64) - s.tick.1).abs() < 1e-9);
                assert!((s.tick.1 - s.tick.0 - s.n as f64).abs() < 1e-9);
                assert!((s.seconds - s.tick.0 / 1920.0).abs() < 1e-9 && (s.beat - s.tick.0 / 960.0).abs() < 1e-6);
            }
        }
        // The end of the round before is what was heard until the jump.
        assert_eq!((c.tick(now - 64), c.tick(now - 63)), (200.0, 1001.0));
        let jumps: Vec<_> = c.view(now - 70, 20).map(|s| (s.at, s.n, s.jump)).collect();
        assert_eq!(jumps, [(0, 6, Jump::No), (6, 14, Jump::Loop)]);
        // Before the beginning there is nothing.
        let first: Vec<_> = c.view(now - 174, 20).map(|s| (s.at, s.n, s.before, s.jump)).collect();
        assert_eq!(first, [(0, 10, true, Jump::No), (10, 10, false, Jump::Seek)]);
        assert_eq!(c.back(64), Jump::Loop);
        assert_eq!(c.back(6), Jump::No);
        assert_eq!((c.end(), c.tick(c.end())), (now - 70, 194.0));
    }

    #[test]
    fn it_never_ends() {
        let mut c = Course::new(48_000.0);
        for i in 0..3 * LENGTH {
            c.push(slice(16, (i as f64, i as f64 + 1.0)));
        }
        let wait = 8 * LENGTH as u64;
        assert_eq!(c.tick(c.end() - wait), 2.5 * LENGTH as f64);
        assert!(c.view(c.end() - wait, 64).all(|s| s.playing));
        assert!(c.view(c.end() - 17 * LENGTH as u64, 64).all(|s| s.before));
    }

    #[test]
    fn another_tempo_leads_to_the_same_place() {
        let mut c = Course::new(1920.0);
        for i in 0..10 {
            c.push(slice(64, (64.0 * i as f64, 64.0 * (i + 1) as f64)));
        }
        let half = TempoMap::new(&[TempoPoint::new(0, 60.0)]);
        c.retune(&half, 640.0, 200);
        let s: Vec<_> = c.view(c.end() - 128, 128).collect();
        assert_eq!((s[1].tick, s[0].tick), ((608.0, 640.0), (576.0, 608.0)));
        assert_eq!((s[1].seconds, s[1].bpm), (608.0 / 960.0, 60.0));
    }
}
