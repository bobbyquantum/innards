//! Live sound on its way into a track: whoever sings hears themselves through
//! the devices of the track, while they sing.
//!
//! Microphone and speakers have clocks and buffers of their own. The microphone
//! puts frames into a queue; the audio side takes them out at the speed at which
//! they come, with as few waiting as it can do without running dry.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crossbeam_queue::ArrayQueue;
use innards_dsp::math::hermite;

use crate::rig::{Link, MAX_FRAMES};

/// What the two sides share.
pub(crate) struct Ear {
    queue: ArrayQueue<[f32; 2]>,
    /// Of the microphone (f32 bits).
    rate: AtomicU32,
    /// The track that hears it; 0 = none.
    pub track: AtomicU64,
    /// It was switched off, since the speakers fed the microphone.
    pub howled: AtomicBool,
}

impl Ear {
    pub fn new() -> Self {
        Self { queue: ArrayQueue::new(1 << 14), rate: AtomicU32::new(48000f32.to_bits()), track: AtomicU64::new(0), howled: AtomicBool::new(false) }
    }

    fn howl(&self) {
        self.track.store(0, Ordering::Relaxed);
        self.howled.store(true, Ordering::Relaxed);
    }
}

/// Where a microphone puts what it hears; made to be used on its thread.
#[derive(Clone)]
pub struct EarSender {
    pub(crate) link: Arc<Link>,
}

impl EarSender {
    /// Whoever hears the speakers feed the microphone says so.
    pub fn howl(&self) {
        self.link.ear.howl();
    }

    pub fn put(&self, rate: f32, frames: impl Iterator<Item = [f32; 2]>) {
        let e = &self.link.ear;
        e.rate.store(rate.to_bits(), Ordering::Relaxed);
        for f in frames {
            // If nobody listens the newest is worth more than the oldest.
            e.queue.force_push(f.map(|x| if x.is_finite() { x.clamp(-4.0, 4.0) } else { 0.0 }));
        }
    }
}

/// Seconds of sound that wait at least when a buffer has been made.
const LEAST: f32 = if PAGE { 0.025 } else { 0.001 };
const MOST: f32 = if PAGE { 0.08 } else { 0.03 };
/// Longer than this nobody waits: it is thrown away.
const HOPELESS: f32 = if PAGE { 0.16 } else { 0.06 };
/// In a page both sides come in bursts, whenever the page gets round to it.
const PAGE: bool = cfg!(target_arch = "wasm32");
/// Seconds over which the smallest reserve is looked for.
const WATCH: f32 = 0.4;
/// Loud as only a howl is, for longer than any note is held at full voice: at
/// the microphone, or in what the track makes of it if the speakers are far
/// away and the track makes up for that.
const HOWL: f32 = 0.45;
const HOWL_MADE: f32 = 0.6;
const HOWL_FOR: f32 = 0.6;
/// A howl is one tone, so its peaks are hardly above its power (1.4 times for a
/// sine). Voices and strings have much higher ones.
const HOWL_CREST: f32 = 1.8;

/// The side that takes it out.
pub(crate) struct Listener {
    pub out: [Vec<f32>; 2],
    /// The last four frames, and the place between the middle ones.
    near: [[f32; 2]; 4],
    at: f32,
    /// Changes slowly, so that nothing clicks when it runs dry or stops.
    gain: f32,
    /// Running, and not waiting for a reserve.
    flows: bool,
    reserve: f32,
    /// The least that was left over since `watched` seconds.
    least: f32,
    watched: f32,
    speed: f32,
    power: f32,
    peak: f32,
    /// Power of what the track makes of it.
    made: f32,
    loud_for: f32,
}

impl Listener {
    pub fn new() -> Self {
        Self::resting([vec![0.0; MAX_FRAMES], vec![0.0; MAX_FRAMES]])
    }

    fn resting(out: [Vec<f32>; 2]) -> Self {
        Self {
            out,
            near: [[0.0; 2]; 4],
            at: 0.0,
            gain: 0.0,
            flows: false,
            reserve: LEAST,
            least: f32::MAX,
            watched: 0.0,
            speed: 1.0,
            power: 0.0,
            peak: 0.0,
            made: 0.0,
            loud_for: 0.0,
        }
    }

    /// Make the next `frames`. Gives the track they are for.
    pub fn listen(&mut self, ear: &Ear, frames: usize, sr: f32) -> Option<u64> {
        let track = ear.track.load(Ordering::Relaxed);
        if track == 0 {
            if self.flows || self.gain > 0.0 {
                *self = Self::resting(std::mem::take(&mut self.out));
            }
            return None;
        }
        let rate = f32::from_bits(ear.rate.load(Ordering::Relaxed)).clamp(4000.0, 400_000.0);
        let ratio = rate / sr;
        let needs = frames as f32 * ratio;
        let waiting = ear.queue.len() as f32;
        if !self.flows {
            self.flows = waiting >= needs + self.reserve * rate;
            (self.least, self.watched) = (f32::MAX, 0.0);
        }
        if self.flows {
            let mut over = waiting - needs - HOPELESS * rate;
            if over > 0.0 {
                over += (HOPELESS - self.reserve) * rate;
                (0..over as usize).for_each(|_| {
                    ear.queue.pop();
                });
                self.gain = 0.0;
            }
        }
        let step = 1.0 / (0.008 * sr);
        for i in 0..frames {
            if self.flows {
                self.at += ratio * self.speed;
                while self.at >= 1.0 {
                    self.at -= 1.0;
                    let Some(next) = ear.queue.pop() else {
                        // Dry. Next time it waits for a little more.
                        self.flows = false;
                        self.reserve = (self.reserve * 1.6 + 0.001).min(MOST);
                        break;
                    };
                    self.near = [self.near[1], self.near[2], self.near[3], next];
                }
            }
            let goal = if self.flows { 1.0 } else { 0.0 };
            self.gain += (goal - self.gain).clamp(-step, step);
            for c in 0..2 {
                let [a, b, d, e] = self.near.map(|f| f[c]);
                self.out[c][i] = self.gain * hermite(a, b, d, e, self.at.fract());
            }
        }
        self.keep_pace(ear.queue.len() as f32 / rate, frames as f32 / sr);
        Some(track)
    }

    /// Two clocks never agree. A little faster or slower, by less than anyone
    /// hears, keeps the wait as short as it can be.
    fn keep_pace(&mut self, left: f32, time: f32) {
        if !self.flows {
            return;
        }
        self.least = self.least.min(left);
        self.watched += time;
        if self.watched > WATCH {
            self.speed = 1.0 + ((self.least - self.reserve) * 0.4).clamp(-0.002, 0.002);
            (self.least, self.watched) = (f32::MAX, 0.0);
        }
    }

    /// Stop listening if the speakers feed the microphone. `made` is what the
    /// track put out in these `frames`.
    pub fn guard(&mut self, ear: &Ear, made: [&[f32]; 2], frames: usize, sr: f32) {
        // A hole in the sound is not the end of a howl.
        if !self.flows {
            return;
        }
        let n = frames.max(1) as f32;
        let power = |x: &[f32]| x[..frames].iter().map(|x| x * x).sum::<f32>() / n;
        let goes = (-n / (0.05 * sr)).exp();
        let follow = |old: &mut f32, now: f32| *old += (now - *old) * (1.0 - goes);
        follow(&mut self.power, self.out.iter().map(|c| power(c)).fold(0.0, f32::max));
        // Not a number is no howl, and must not stay here.
        let made = made.map(power).into_iter().fold(0.0, f32::max);
        follow(&mut self.made, made.min(100.0));
        let top = self.out.iter().flat_map(|c| &c[..frames]).fold(0.0f32, |m, x| m.max(x.abs()));
        self.peak = (self.peak * goes).max(top);
        let level = self.power.sqrt();
        let loud = level > HOWL || self.made.sqrt() > HOWL_MADE && level > 0.01;
        self.loud_for = if loud && self.peak < HOWL_CREST * level { self.loud_for + n / sr } else { (self.loud_for - n / sr).max(0.0) };
        if self.loud_for > HOWL_FOR {
            ear.howl();
        }
    }
}
