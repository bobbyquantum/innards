//! Shares the engine's few probes and watches between everything on screen.
//!
//! The engine records at most [`PROBES`] signals and [`WATCHES`] chips per
//! device, chosen as one list. Views just ask for what they draw, every
//! frame; whatever nobody has asked for in a while makes room.

use std::collections::HashMap;

use innards_engine::{PROBES, WATCHES};
use innards_song::Studio;

/// Frames without a request until a place is free again.
const PATIENCE: u32 = 20;

#[derive(Default)]
pub struct Looks {
    devices: HashMap<u64, Look>,
    now: u32,
}

#[derive(Default)]
struct Look {
    probes: Places<(u64, usize)>,
    watches: Places<u64>,
}

/// Things keep their place while they are wanted, so that recordings don't
/// get mixed up when others come and go.
struct Places<K> {
    list: Vec<Option<Wanted<K>>>,
}

struct Wanted<K> {
    key: K,
    asked: u32,
    /// The engine has been told.
    live: bool,
}

impl<K> Default for Places<K> {
    fn default() -> Self {
        Self { list: Vec::new() }
    }
}

impl<K: Copy + PartialEq> Places<K> {
    /// The place of `key` if it is being recorded.
    fn want(&mut self, key: K, now: u32, most: usize) -> Option<usize> {
        if let Some(i) = self.list.iter().position(|w| w.as_ref().is_some_and(|w| w.key == key)) {
            let w = self.list[i].as_mut()?;
            w.asked = now;
            return w.live.then_some(i);
        }
        let new = Some(Wanted { key, asked: now, live: false });
        match self.list.iter().position(Option::is_none) {
            Some(i) => self.list[i] = new,
            None if self.list.len() < most => self.list.push(new),
            None => {}
        }
        None
    }

    fn settle(&mut self, now: u32, nothing: K) -> Vec<K> {
        for w in &mut self.list {
            if w.as_ref().is_some_and(|w| now.wrapping_sub(w.asked) > PATIENCE) {
                *w = None;
            }
        }
        while matches!(self.list.last(), Some(None)) {
            self.list.pop();
        }
        let tell = |w: &mut Option<Wanted<K>>| {
            w.as_mut().map_or(nothing, |w| {
                w.live = true;
                w.key
            })
        };
        self.list.iter_mut().map(tell).collect()
    }
}

impl Looks {
    pub(crate) fn probe(&mut self, s: &Studio, device: u64, signal: (u64, usize), out: &mut [f32]) -> bool {
        let place = self.devices.entry(device).or_default().probes.want(signal, self.now, PROBES);
        match place {
            Some(i) => s.read_probe(device, i, out),
            None => {
                out.fill(0.0);
                false
            }
        }
    }

    /// Up to where [`Self::probe`] reads this signal, in samples; nothing if
    /// it isn't recorded yet.
    pub(crate) fn probe_end(&mut self, s: &Studio, device: u64, signal: (u64, usize)) -> Option<u32> {
        let place = self.devices.entry(device).or_default().probes.want(signal, self.now, PROBES)?;
        Some(s.device(device)?.probe_end(place, s.shown()).0)
    }

    pub(crate) fn watch(&mut self, s: &Studio, device: u64, chip: u64, out: &mut [f32]) -> usize {
        let place = self.devices.entry(device).or_default().watches.want(chip, self.now, WATCHES);
        place.map_or(0, |i| s.read_watch(device, i, out))
    }

    /// Pass the wishes on; once per frame.
    pub(crate) fn apply(&mut self, s: &mut Studio) {
        self.now = self.now.wrapping_add(1);
        let now = self.now;
        self.devices.retain(|id, l| {
            let probes = l.probes.settle(now, (0, usize::MAX));
            let watches = l.watches.settle(now, 0);
            if let Some(h) = s.device_mut(*id) {
                h.probe(&probes);
                h.watch(&watches);
            }
            !(probes.is_empty() && watches.is_empty())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_stable_and_come_free() {
        let mut p = Places::default();
        for k in 0..3 {
            assert_eq!(p.want(k, 0, 3), None);
        }
        assert_eq!(p.want(9, 0, 3), None);
        assert_eq!(p.settle(1, -1), [0, 1, 2]);
        assert_eq!((p.want(0, 30, 3), p.want(2, 30, 3)), (Some(0), Some(2)));
        assert_eq!(p.settle(31, -1), [0, -1, 2]);
        assert_eq!(p.want(9, 31, 3), None);
        assert_eq!(p.settle(32, -1), [0, 9, 2]);
        assert_eq!(p.want(9, 33, 3), Some(1));
        assert!(p.settle(90, -1).is_empty());
    }
}
