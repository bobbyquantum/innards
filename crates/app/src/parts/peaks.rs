//! Outlines of samples at several resolutions, so that a waveform costs the
//! same however long it is and however far one zooms out.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use innards_dsp::Sample;
use innards_ui::Waker;

/// Frames per bin of the finest level; each further level is [`STEP`] times
/// coarser.
const FINEST: usize = 32;
const STEP: usize = 4;
/// Samples longer than this are measured on another thread.
const LONG: usize = 1_500_000;

/// Lowest and highest value of all channels per bin, at several bin sizes.
pub struct Peaks {
    sample: Arc<Sample>,
    levels: Vec<Vec<[f32; 2]>>,
}

fn join(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0].min(b[0]), a[1].max(b[1])]
}

const NOTHING: [f32; 2] = [f32::MAX, f32::MIN];

impl Peaks {
    pub fn new(sample: &Arc<Sample>) -> Self {
        let n = sample.len();
        let mut fine = vec![NOTHING; n.div_ceil(FINEST)];
        for c in &sample.channels {
            for (bin, x) in fine.iter_mut().zip(c.chunks(FINEST)) {
                *bin = x.iter().fold(*bin, |b, v| [b[0].min(*v), b[1].max(*v)]);
            }
        }
        let mut levels = vec![fine];
        while levels[levels.len() - 1].len() > STEP {
            let last = &levels[levels.len() - 1];
            levels.push(last.chunks(STEP).map(|c| c.iter().fold(NOTHING, |a, b| join(a, *b))).collect());
        }
        Self { sample: sample.clone(), levels }
    }

    /// Frames of the sample.
    pub fn frames(&self) -> usize {
        self.sample.len()
    }

    /// Lowest and highest value between two positions in frames. Closer
    /// than one frame it follows the line between the samples; outside the
    /// sample it is silent.
    pub fn span(&self, from: f64, to: f64) -> [f32; 2] {
        let n = self.sample.len();
        let (a, b) = (from.min(to), from.max(to));
        if b < 0.0 || a >= n as f64 || n == 0 {
            return [0.0; 2];
        }
        let width = b - a;
        if width < 1.0 {
            return self.line(a, b);
        }
        if width < 2.0 * FINEST as f64 {
            let (i, j) = (a.max(0.0) as usize, (b.ceil() as usize).min(n));
            let all = self.sample.channels.iter().flat_map(|c| &c[i.min(c.len())..j.min(c.len())]);
            return tidy(all.fold(NOTHING, |m, v| [m[0].min(*v), m[1].max(*v)]));
        }
        let (mut level, mut size) = (0, FINEST);
        while level + 1 < self.levels.len() && (size * STEP * 2) as f64 <= width {
            level += 1;
            size *= STEP;
        }
        let bins = &self.levels[level];
        let i = ((a / size as f64).max(0.0) as usize).min(bins.len());
        let j = ((b / size as f64).ceil() as usize).clamp(i, bins.len());
        tidy(bins[i..j].iter().fold(NOTHING, |m, v| join(m, *v)))
    }

    fn line(&self, a: f64, b: f64) -> [f32; 2] {
        let at = |pos: f64| {
            let k = pos.max(0.0) as usize;
            let t = (pos - k as f64).clamp(0.0, 1.0) as f32;
            let one = |c: &Vec<f32>| {
                let v = |i: usize| c.get(i).copied().unwrap_or(0.0);
                v(k) + (v(k + 1) - v(k)) * t
            };
            self.sample.channels.iter().map(one).sum::<f32>() / self.sample.channels.len().max(1) as f32
        };
        let (x, y) = (at(a), at(b));
        [x.min(y), x.max(y)]
    }

    /// Even columns over a range of frames, ready for `Painter::wave`.
    pub fn columns(&self, from: f64, to: f64, n: usize) -> Vec<[f32; 2]> {
        let k = (to - from) / n.max(1) as f64;
        (0..n).map(|i| self.span(from + k * i as f64, from + k * (i + 1) as f64)).collect()
    }
}

fn tidy(b: [f32; 2]) -> [f32; 2] {
    if b[0] > b[1] { [0.0; 2] } else { b }
}

enum Entry {
    Ready(Arc<Peaks>),
    Coming(Arc<Sample>, Receiver<Peaks>),
}

/// [`Peaks`] by sample. Holds on to samples only while someone else does.
#[derive(Default)]
pub struct PeakCache {
    map: HashMap<*const Sample, Entry>,
}

impl PeakCache {
    /// `None` while a long sample is still being measured; `waker` then
    /// asks for a new frame when it is done.
    pub fn get(&mut self, s: &Arc<Sample>, waker: impl FnOnce() -> Waker) -> Option<Arc<Peaks>> {
        let key = Arc::as_ptr(s);
        match self.map.get(&key) {
            Some(Entry::Ready(p)) => return Some(p.clone()),
            Some(Entry::Coming(_, rx)) => {
                let p = Arc::new(rx.try_recv().ok()?);
                self.map.insert(key, Entry::Ready(p.clone()));
                return Some(p);
            }
            None => {}
        }
        self.forget_unused();
        if s.len() < LONG {
            let p = Arc::new(Peaks::new(s));
            self.map.insert(key, Entry::Ready(p.clone()));
            return Some(p);
        }
        let (tx, rx) = channel();
        let (sample, waker) = (s.clone(), waker());
        innards_host::work::spawn(move || {
            let _ = tx.send(Peaks::new(&sample));
            waker.wake();
        });
        self.map.insert(key, Entry::Coming(s.clone(), rx));
        None
    }

    fn forget_unused(&mut self) {
        self.map.retain(|_, e| match e {
            Entry::Ready(p) => Arc::strong_count(&p.sample) > 1,
            Entry::Coming(s, _) => Arc::strong_count(s) > 1,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_zoom_shows_the_same_outline() {
        let mut data: Vec<f32> = (0..100_000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        data[70_000] = -0.9;
        let s = Arc::new(Sample::mono("a", 48_000.0, data));
        let p = Peaks::new(&s);
        for n in [3, 50, 1000, 20_000] {
            let c = p.columns(0.0, 100_000.0, n);
            let low = c.iter().fold(0.0f32, |m, c| m.min(c[0]));
            let high = c.iter().fold(0.0f32, |m, c| m.max(c[1]));
            assert!((low + 0.9).abs() < 1e-3 && (high - 0.5).abs() < 0.01, "{n}: {low} {high}");
        }
        // The spike is where it belongs, and outside there is silence.
        assert_eq!(p.span(69_990.0, 70_010.0)[0], -0.9);
        assert!(p.span(60_000.0, 69_500.0)[0] > -0.6);
        assert_eq!(p.span(-50.0, -10.0), [0.0; 2]);
        assert_eq!(p.span(100_000.0, 100_500.0), [0.0; 2]);
    }

    #[test]
    fn the_cache_lets_go_of_samples() {
        let mut c = PeakCache::default();
        let waker = || unreachable!("short samples are measured at once");
        let one = Arc::new(Sample::mono("a", 48_000.0, vec![0.5; 100]));
        assert!(c.get(&one, waker).is_some());
        let weak = Arc::downgrade(&one);
        drop(one);
        let two = Arc::new(Sample::mono("b", 48_000.0, vec![0.5; 100]));
        c.get(&two, waker);
        assert!(weak.upgrade().is_none());
        assert_eq!(c.map.len(), 1);
    }
}
