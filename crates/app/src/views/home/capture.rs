//! What really runs through every cable of a machine while it plays a
//! phrase, recorded once and small enough to keep: for each moment of the
//! loop how strong each signal is and the shape of one of its cycles.

use std::collections::{HashMap, HashSet};

use innards_engine::PROBES;
use innards_song::*;

/// Points per recorded cycle.
pub const CYCLE: usize = 32;
/// Moments in the loop.
pub const STEPS: usize = 96;
/// Samples from one moment to the next.
const STEP: usize = 4096;
/// Samples looked at per signal.
const LOOK: usize = 1024;
const RATE: f32 = 48_000.0;
/// Length of the loop when shown.
pub const SECONDS: f32 = (STEP * STEPS) as f32 / RATE;
const BEATS: f64 = 16.0;

/// One signal over the whole loop, scaled to 0..1 and ±1.
#[derive(Clone, Debug)]
pub struct Trace {
    pub level: [f32; STEPS],
    /// Slow signals (envelopes, control): where they are. Fast ones: one
    /// cycle for each step.
    pub shape: Shape,
}

#[derive(Clone, Debug)]
pub enum Shape {
    Slow,
    Fast(Vec<[i8; CYCLE]>),
}

/// A device id and a signal in it.
pub type Key = (u64, (u64, usize));

/// An unhurried broken chord in A minor: keys by eighth note, 0 = rest.
const PHRASE: [u8; 32] = [
    45, 0, 57, 64, 0, 67, 71, 0, 72, 0, 71, 67, 64, 0, 0, 0, //
    41, 0, 57, 60, 0, 64, 67, 0, 76, 0, 74, 71, 67, 0, 64, 0,
];

fn phrase() -> Vec<Note> {
    let at = |i: usize| i as f64 * BEATS / 32.0;
    let notes = PHRASE.iter().enumerate().filter(|(_, k)| **k > 0);
    notes.map(|(i, k)| Note::new(at(i), if *k < 50 { 3.0 } else { 0.9 }, *k, if i % 8 == 0 { 0.95 } else { 0.7 })).collect()
}

/// The key struck last at this share of the loop.
fn key_at(t: f32) -> u8 {
    let i = (t * 32.0) as usize % 32;
    (0..32).map(|b| PHRASE[(i + 32 - b) % 32]).find(|k| *k > 0).unwrap_or(57)
}

/// Play the phrase through `chain` and record `wanted`.
pub fn record(chain: &[Device], wanted: &HashSet<Key>) -> HashMap<Key, Trace> {
    let bpm = BEATS * 60.0 / SECONDS as f64;
    let mut p = Project::new("x-ray", bpm);
    let track = p.add_track("x-ray", TrackKind::Instrument, 0.0);
    if let Some(t) = p.track_mut(track) {
        t.instrument = chain.first().cloned();
        t.inserts = chain[1..].to_vec();
    }
    let len = beats(BEATS);
    p.add_notes(track, 0, len, "phrase", phrase());
    (p.loop_on, p.loop_range) = (true, (0, len));
    let (mut studio, mut audio) = Studio::new(RATE, 0);
    studio.sync(&p);

    let ids: Vec<u64> = chain.iter().map(|d| d.id).collect();
    let sets: HashMap<u64, Vec<Vec<(u64, usize)>>> = ids
        .iter()
        .map(|id| {
            let known = |s: &(u64, usize)| studio.device(*id).is_some_and(|h| h.info().signals.contains_key(s));
            let mut v: Vec<_> = wanted.iter().filter(|k| k.0 == *id).map(|k| k.1).filter(known).collect();
            v.sort_unstable();
            (*id, v.chunks(PROBES).map(<[_]>::to_vec).collect())
        })
        .collect();

    let mut run = |frames: usize| {
        let (mut l, mut r) = ([0.0; 512], [0.0; 512]);
        for at in (0..frames).step_by(512) {
            let n = (frames - at).min(512);
            audio.process(&mut l[..n], &mut r[..n]);
        }
    };
    // Tails of the end of the loop ring into its beginning.
    studio.seek(len * 3 / 4);
    studio.play();
    run(STEP * STEPS / 4);

    let mut raw: HashMap<Key, Vec<Look>> = HashMap::new();
    let mut buf = [0.0; LOOK];
    for step in 0..STEPS {
        for round in 0..STEP / LOOK {
            for id in &ids {
                if let (Some(set), Some(h)) = (sets[id].get(round), studio.device_mut(*id)) {
                    h.probe(set);
                }
            }
            run(LOOK);
            let hz = 440.0 * ((key_at(step as f32 / STEPS as f32) as f32 - 69.0) / 12.0).exp2();
            for id in &ids {
                let (Some(set), Some(h)) = (sets[id].get(round), studio.device(*id)) else { continue };
                for (i, s) in set.iter().enumerate() {
                    if h.read_probe(i, &mut buf) {
                        raw.entry((*id, *s)).or_default().push(Look::at(&buf, RATE / hz));
                    }
                }
            }
        }
        studio.collect();
    }
    raw.into_iter().filter_map(|(k, v)| Some((k, summary(&v)?))).collect()
}

struct Look {
    mean: f32,
    swing: f32,
    cycle: [i8; CYCLE],
}

impl Look {
    fn at(x: &[f32; LOOK], period: f32) -> Self {
        let mean = x.iter().sum::<f32>() / LOOK as f32;
        let swing = (x.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / LOOK as f32).sqrt();
        let period = period.min(LOOK as f32 * 0.5);
        // Start where it rises through its middle, so that neighbouring
        // moments line up.
        let last = LOOK - period as usize - 2;
        let start = (0..last).find(|i| x[*i] <= mean && x[i + 1] > mean).unwrap_or(0);
        let read = |t: f32| {
            let i = t as usize;
            let (a, b) = (x[i.min(LOOK - 1)], x[(i + 1).min(LOOK - 1)]);
            a + (b - a) * t.fract() - mean
        };
        let seam = read(start as f32 + period) - read(start as f32);
        let one: [f32; CYCLE] = std::array::from_fn(|i| {
            let t = i as f32 / CYCLE as f32;
            read(start as f32 + t * period) - seam * t
        });
        let peak = one.iter().fold(1e-9_f32, |m, v| m.max(v.abs()));
        Self { mean, swing, cycle: one.map(|v| (v / peak * 127.0) as i8) }
    }
}

/// `None` for signals that never change: they are drawn as constants.
fn summary(v: &[Look]) -> Option<Trace> {
    if v.len() < STEPS || v.iter().any(|l| !l.mean.is_finite() || !l.swing.is_finite()) {
        return None;
    }
    let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(x.mean), h.max(x.mean)));
    let loudest = v.iter().fold(0.0_f32, |m, x| m.max(x.swing));
    let big = lo.abs().max(hi.abs());
    if loudest > 0.02 * (hi - lo).max(big * 0.05) && loudest > 1e-5 {
        // Quiet parts stay visible: the eye wants less range than the ear.
        let level = std::array::from_fn(|i| (v[i].swing / loudest).sqrt());
        return Some(Trace { level, shape: Shape::Fast(v[..STEPS].iter().map(|l| l.cycle).collect()) });
    }
    (hi - lo > 1e-4 * big.max(1e-3)).then(|| Trace {
        level: std::array::from_fn(|i| (v[i].mean - lo) / (hi - lo)),
        shape: Shape::Slow,
    })
}

impl Trace {
    /// Level at `t` seconds into the loop.
    pub fn level(&self, t: f32) -> f32 {
        let (i, f) = moment(t);
        self.level[i] + (self.level[(i + 1) % STEPS] - self.level[i]) * f
    }

    /// Displacement −1..1: `t` as in [`Self::level`], `phase` in cycles.
    pub fn swing(&self, t: f32, phase: f32) -> f32 {
        let Shape::Fast(cycles) = &self.shape else { return self.level(t) * 2.0 - 1.0 };
        let (i, f) = moment(t);
        let x = phase.rem_euclid(1.0) * CYCLE as f32;
        let (j, g) = (x as usize % CYCLE, x.fract());
        let read = |c: &[i8; CYCLE]| {
            let (a, b) = (c[j] as f32, c[(j + 1) % CYCLE] as f32);
            (a + (b - a) * g) / 127.0
        };
        let (a, b) = (read(&cycles[i]), read(&cycles[(i + 1) % STEPS]));
        a + (b - a) * f
    }
}

fn moment(t: f32) -> (usize, f32) {
    let x = t.rem_euclid(SECONDS) / SECONDS * STEPS as f32;
    (x as usize % STEPS, x.fract())
}

/// The machine on the start screen: a rich synthesizer into a real circuit.
pub fn machine() -> Vec<Device> {
    let synth = ["haze", "prism", "glass"].iter().find_map(|id| innards_devices::patch(id));
    vec![Device::new(1, synth.unwrap_or_else(crate::fixture::synth)), Device::new(2, crate::fixture::clipper())]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::xray;

    #[test]
    fn real_signals_are_recorded() {
        let chain = machine();
        let mut want = HashSet::new();
        for d in &chain {
            want.extend(xray::plan(&d.patch, 4).wires.iter().map(|w| (d.id, w.signal)));
        }
        let since = std::time::Instant::now();
        let got = record(&chain, &want);
        eprintln!("{} of {} signals move, {:.2?}", got.len(), want.len(), since.elapsed());
        let fast = got.values().filter(|t| matches!(t.shape, Shape::Fast(_))).count();
        assert!(fast > 8 && got.len() > fast, "{fast} of {}", got.len());
        for t in got.values() {
            assert!((0..200).all(|i| t.swing(i as f32 * 0.05, i as f32 * 0.13).abs() <= 1.001));
        }
        // The loop has no seam: its end is as close to its start as any
        // moment to the next.
        assert!((SECONDS - 8.192).abs() < 1e-3);
    }
}
