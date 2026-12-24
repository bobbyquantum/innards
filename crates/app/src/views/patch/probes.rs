//! Which signals are measured, and what is known about each.
//!
//! The engine records at most 64 signals per device. Whatever is drawn asks
//! for its signal with a priority; the winners keep their place as long as
//! they are wanted, the rest take turns.

use std::collections::HashMap;

use innards_engine::{Host, PROBE_LEN, PROBES, Signal, WATCHES};
use innards_song::Studio;
use innards_ui::widgets::trigger;

/// Node key and output port.
pub type Key = (u64, usize);

/// Frames until a retargeted probe has only samples of its new signal.
const FRESH: u32 = 5;
/// Values kept, one per frame.
const HISTORY: usize = 240;
const SHAPE: usize = 200;

pub struct Trace {
    /// Newest last. Empty until it has been measured.
    pub raw: Vec<f32>,
    /// What a cable shows: centred and scaled.
    pub shape: Vec<f32>,
    /// How much it is sound (1) rather than a slow value (0).
    pub sound: f32,
    /// Peak of the sound part.
    pub level: f32,
    pub value: f32,
    pub history: Vec<f32>,
    /// How much goes on here, 0..1: loudness of a sound, movement of a value.
    pub loud: f32,
    /// When it last jumped (a gate that opened, a new note), and how far.
    pub strikes: Vec<(f64, f32)>,
    slot: Option<usize>,
    age: u32,
    /// Up to where it has been read, and whether that was what is heard.
    end: u32,
    timed: bool,
    wanted: f32,
    /// Fades in and out as signals come and go.
    pub light: f32,
    seen: u64,
}

impl Default for Trace {
    fn default() -> Self {
        Self {
            raw: Vec::new(),
            shape: Vec::new(),
            sound: 0.0,
            level: 0.0,
            value: 0.0,
            history: Vec::new(),
            loud: 0.0,
            strikes: Vec::new(),
            slot: None,
            age: 0,
            end: 0,
            timed: false,
            wanted: 0.0,
            light: 0.0,
            seen: 0,
        }
    }
}

#[derive(Default)]
pub struct Probes {
    device: u64,
    time: f64,
    frame: u64,
    slots: Vec<Option<Key>>,
    traces: HashMap<Key, Trace>,
    watched: Vec<u64>,
    want_watch: Vec<(f32, u64)>,
    telemetry: HashMap<u64, Vec<f32>>,
}

impl Probes {
    /// Ask for a signal; the highest priority of a frame counts.
    pub fn want(&mut self, key: Key, priority: f32) {
        let t = self.traces.entry(key).or_default();
        t.wanted = if t.seen == self.frame { t.wanted.max(priority) } else { priority };
        t.seen = self.frame;
    }
    pub fn want_watch(&mut self, chip: u64, priority: f32) {
        self.want_watch.push((priority, chip));
    }
    pub fn get(&self, key: Key) -> Option<&Trace> {
        self.traces.get(&key).filter(|t| !t.raw.is_empty())
    }
    pub fn telemetry(&self, chip: u64) -> &[f32] {
        self.telemetry.get(&chip).map_or(&[], |v| v)
    }

    /// Once per frame, before anything asks: hand out what was asked for in
    /// the last one, and read. During a dive two levels ask together.
    pub fn update(&mut self, time: f64, device: u64, studio: &mut Studio) {
        if self.time == time && self.device == device {
            return;
        }
        if self.device != device {
            *self = Self { device, ..Self::default() };
        }
        self.time = time;
        let shown = studio.shown();
        let Some(host) = studio.device_mut(device) else { return };
        self.assign(host, shown);
        self.read(host, shown);
        self.frame += 1;
        let now = self.frame;
        self.traces.retain(|_, t| now - t.seen < 120);
    }

    fn assign(&mut self, host: &mut Host, shown: Option<u32>) {
        self.slots.resize(PROBES, None);
        let now = self.frame;
        let real = |k: &Key| host.info().signals.get(k).is_some_and(|t| t.reg.is_some() && t.signal != Signal::Const);
        // Low priorities take turns: those that waited long move up. Longer
        // turns if it takes a second until there is something to see.
        let ahead = shown.is_some_and(|n| host.ahead_of(n) > 32);
        let turn = (now / if ahead { 240 } else { 45 }) as f32;
        let mut wants: Vec<(f32, Key)> = self
            .traces
            .iter()
            .filter(|(k, t)| t.seen == now && real(k))
            .map(|(k, t)| {
                let wheel = ((k.0 >> 7) as f32 % 97.0 + turn * 31.0) % 97.0 / 97.0;
                let stay = if t.slot.is_some() { 0.3 } else { 0.0 };
                (t.wanted + wheel * 0.5 + stay, *k)
            })
            .collect();
        wants.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        wants.truncate(PROBES);
        let chosen: std::collections::HashSet<Key> = wants.iter().map(|w| w.1).collect();
        for s in &mut self.slots {
            if let Some(k) = *s
                && !chosen.contains(&k)
            {
                *s = None;
                if let Some(t) = self.traces.get_mut(&k) {
                    t.slot = None;
                }
            }
        }
        for (_, k) in wants {
            let Some(t) = self.traces.get_mut(&k) else { continue };
            if t.slot.is_none()
                && let Some(i) = self.slots.iter().position(Option::is_none)
            {
                self.slots[i] = Some(k);
                t.slot = Some(i);
                t.age = 0;
            }
        }
        // Unused places in between need a key that means nothing.
        let used = self.slots.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
        let keys: Vec<Key> = self.slots[..used].iter().map(|s| s.unwrap_or((0, usize::MAX))).collect();
        host.probe(&keys);

        self.want_watch.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        self.want_watch.dedup_by_key(|w| w.1);
        self.want_watch.truncate(WATCHES);
        let wanted: Vec<u64> = self.want_watch.drain(..).map(|w| w.1).collect();
        let mut keep: Vec<u64> = self.watched.iter().copied().filter(|w| wanted.contains(w)).collect();
        keep.extend(wanted.iter().filter(|w| !self.watched.contains(w)));
        if keep != self.watched {
            self.telemetry.retain(|k, _| keep.contains(k));
            self.watched = keep;
            host.watch(&self.watched);
        }
    }

    fn read(&mut self, host: &Host, shown: Option<u32>) {
        let mut buf = [0.0f32; PROBE_LEN];
        for t in self.traces.values_mut() {
            t.age += 1;
            let live = t.slot.is_some() && t.age > FRESH;
            t.light += (live as u8 as f32 - t.light) * 0.14;
            let Some(i) = t.slot.filter(|_| live) else {
                // Remembered until its next turn, but not forever.
                t.loud *= 0.994;
                continue;
            };
            let (end, timed) = host.probe_end(i, shown);
            if shown.is_some() && t.timed && !timed {
                // It has a new place: better what it was than what comes.
                continue;
            }
            if host.read_probe_at(i, shown, &mut buf) {
                let new = end.wrapping_sub(t.end) as usize;
                let new = if timed == t.timed && new <= PROBE_LEN { new } else { 0 };
                (t.end, t.timed) = (end, timed);
                t.strike(&buf, new, self.time);
                t.digest(&buf);
            }
        }
        let mut buf = [0.0f32; 256];
        for (i, chip) in self.watched.iter().enumerate() {
            let n = match shown {
                Some(n) => host.read_watch_at(i, n, &mut buf),
                None => host.read_watch(i, &mut buf),
            };
            let v = self.telemetry.entry(*chip).or_default();
            v.clear();
            v.extend_from_slice(&buf[..n]);
        }
    }
}

impl Trace {
    /// Look for a jump among the `new` latest samples.
    fn strike(&mut self, s: &[f32], new: usize, now: f64) {
        self.strikes.retain(|k| now - k.0 < 1.5);
        let from = s.len().saturating_sub(new).max(1);
        let opened = (from..s.len()).any(|i| s[i] > 0.5 && s[i - 1] <= 0.5);
        let (last, v) = (self.value, s[s.len() - 1]);
        let h = &self.history;
        let rested = h.len() > 6 && h[h.len() - 4..].iter().all(|x| *x == last);
        let stepped = rested && self.sound < 0.5 && (v - last).abs() > 1e-3 * last.abs().max(1.0);
        let recent = self.strikes.last().is_some_and(|k| now - k.0 < 0.03);
        if (opened || stepped) && !recent {
            self.strikes.push((now, 1.0));
        }
    }

    fn digest(&mut self, raw: &[f32]) {
        self.raw.clear();
        self.raw.extend(raw.iter().map(|x| if x.is_finite() { *x } else { 0.0 }));
        let s = &self.raw;
        let n = s.len() as f32;
        let mean = s.iter().sum::<f32>() / n;
        let (lo, hi) = s.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        let swing = (hi - lo) * 0.5;
        self.value = s[s.len() - 1];
        // Crossings of the middle, with some reluctance.
        let mid = (hi + lo) * 0.5;
        let mut above = s[0] > mid;
        let mut crossings = 0;
        for v in s {
            let far = v - mid;
            if (above && far < -swing * 0.3) || (!above && far > swing * 0.3) {
                above = !above;
                crossings += 1;
            }
        }
        let sound = swing > 2e-5 && crossings >= 2 && hi.abs().max(lo.abs()) < 50.0;
        let silent = swing < 2e-5 && mean.abs() < 1e-4;
        if !silent {
            self.sound += (sound as u8 as f32 - self.sound) * 0.2;
        }
        let peak = if sound { swing } else { 0.0 };
        self.level = peak.max(self.level * 0.9);
        let aim = if self.sound > 0.5 {
            self.level.sqrt().min(1.0)
        } else {
            let last = &self.history[self.history.len().saturating_sub(40)..];
            let (lo, hi) = last.iter().fold((self.value, self.value), |(a, b), v| (a.min(*v), b.max(*v)));
            let moved = (hi - lo) / (hi.abs().max(lo.abs()) + 0.02);
            if moved > 0.004 { 0.25 + 0.5 * moved.min(1.0) } else { 0.0 }
        };
        self.loud += (aim - self.loud) * if aim > self.loud { 0.4 } else { 0.06 };
        if self.history.len() >= HISTORY {
            self.history.remove(0);
        }
        self.history.push(self.value);

        self.shape.clear();
        if self.sound > 0.5 {
            if swing < 1e-5 {
                return self.shape.resize(SHAPE, 0.0);
            }
            // Quiet signals stay visible without looking loud.
            let gain = swing.powf(0.45).min(1.1) / swing;
            let from = trigger(&s.iter().map(|v| v - mean).collect::<Vec<_>>());
            let step = 6;
            self.shape.extend((0..SHAPE).map(|i| {
                let a = from + i * step;
                match s.get(a..a + 2) {
                    Some(v) => ((v[0] + v[1]) * 0.5 - mean) * gain,
                    None => 0.0,
                }
            }));
            // Fade the end where the recording ran out.
            let have = ((s.len() - from) / step).min(SHAPE);
            for i in 0..SHAPE.min(24) {
                if have > i {
                    self.shape[have - 1 - i] *= (i as f32 / 24.0).min(1.0);
                }
            }
        } else {
            let h = &self.history;
            let (lo, hi) = h.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
            let span = (hi - lo).max(hi.abs().max(lo.abs()) * 0.25).max(0.05);
            let n = h.len().min(120);
            // Calmer than sound: it glows with its value.
            self.shape.extend(h[h.len() - n..].iter().map(|v| (v - lo.min(0.0)).min(span) / span * 0.16));
        }
    }

    /// Pitch in Hz of a steady sound.
    pub fn pitch(&self, rate: f32) -> Option<f32> {
        if self.sound < 0.5 || self.level < 1e-4 {
            return None;
        }
        let s: Vec<f32> = self.raw.iter().step_by(2).copied().collect();
        let n = s.len() / 2;
        let energy = |o: usize| s[o..o + n].iter().map(|v| v * v).sum::<f32>();
        let e0 = energy(0).max(1e-12);
        let at = |lag: usize| {
            let c: f32 = s[..n].iter().zip(&s[lag..lag + n]).map(|(a, b)| a * b).sum();
            c / (e0 * energy(lag)).max(1e-12).sqrt()
        };
        let r: Vec<f32> = (0..n).map(at).collect();
        // Past the first dip, the first peak that is nearly the best.
        let start = r.iter().position(|v| *v < 0.4)?;
        let best = r[start..].iter().copied().fold(0.0f32, f32::max);
        if best < 0.8 {
            return None;
        }
        let i = (start + 1..n - 1).find(|i| r[*i] > best * 0.93 && r[*i] >= r[i - 1] && r[*i] >= r[i + 1])?;
        let (a, b, c) = (r[i - 1], r[i], r[i + 1]);
        let fine = i as f32 + 0.5 * (a - c) / (a - 2.0 * b + c).min(-1e-9);
        Some(rate * 0.5 / fine)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_and_slow_values_are_told_apart() {
        let mut t = Trace::default();
        let tone: Vec<f32> = (0..PROBE_LEN).map(|i| 0.4 * (i as f32 * 220.0 / 48_000.0 * std::f32::consts::TAU).sin()).collect();
        for _ in 0..20 {
            t.digest(&tone);
        }
        assert!(t.sound > 0.9 && (t.level - 0.4).abs() < 0.01);
        let hz = t.pitch(48_000.0).expect("a pitch");
        assert!((hz - 220.0).abs() < 1.0, "{hz}");
        let mut t = Trace::default();
        for i in 0..20 {
            t.digest(&vec![0.5 + i as f32 * 0.01; PROBE_LEN]);
        }
        assert!(t.sound < 0.1 && t.pitch(48_000.0).is_none());
        assert!((t.value - 0.69).abs() < 1e-4);
    }
}
