//! A test bench: a guitarist, a bass player, and instruments to look at
//! what comes out of the amplifier.

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use innards_dsp::measure::loudness;
use innards_dsp::testkit::tone;
use innards_engine::{Clock, CompileOptions, Engine, Event, Host, Timed};

use crate::{DeviceDef, Preset};

pub const SR: f32 = 48_000.0;

pub fn frames(seconds: f32) -> usize {
    (seconds * SR) as usize
}
pub fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// A device under test.
pub struct Rig {
    pub host: Host,
    pub engine: Engine,
    /// Notes that [`Rig::play`] plays along, seconds from the beginning.
    pub notes: Vec<(f32, Event)>,
    at: usize,
}

impl Rig {
    pub fn new(id: &str, knobs: &[(&str, f32)]) -> Self {
        let d = crate::find(id).unwrap_or_else(|| panic!("no device {id}"));
        Self::with(d, &Preset::new("", &[], &[]), knobs)
    }
    pub fn with(d: &DeviceDef, preset: &Preset, knobs: &[(&str, f32)]) -> Self {
        let p = crate::patch(d.id).expect(d.id);
        let mode = preset.voice.or(p.meta.voice).unwrap_or_default();
        let (host, engine) = Host::new(&p, CompileOptions::new(SR, 1), mode).expect(d.id);
        let mut rig = Self::from(host, engine);
        for (k, v) in preset.params.iter().map(|(k, v)| (*k, *v)).chain(knobs.iter().copied()) {
            rig.set(k, v);
        }
        rig
    }
    pub fn from(host: Host, engine: Engine) -> Self {
        Self { host, engine, notes: Vec::new(), at: 0 }
    }
    pub fn set(&mut self, knob: &str, v: f32) {
        assert!(self.host.set_param(knob, v), "no knob `{knob}`");
    }
    pub fn stereo(&mut self, l: &[f32], r: &[f32], notes: &[(f32, Event)]) -> (Vec<f32>, Vec<f32>) {
        let mut out = (vec![0.0; l.len()], vec![0.0; l.len()]);
        const N: usize = 256;
        for from in (0..l.len()).step_by(N) {
            let to = (from + N).min(l.len());
            let events: Vec<Timed> = notes
                .iter()
                .map(|(t, e)| (frames(*t), *e))
                .filter(|(f, _)| (from..to).contains(f))
                .map(|(f, event)| Timed { frame: (f - from) as _, event })
                .collect();
            let clock = Clock { bpm: 120.0, beat: self.at as f64 / SR as f64 * 2.0, playing: true };
            let ins: &[&[f32]] = &[&l[from..to], &r[from..to]];
            let (a, b) = (&mut out.0[from..to], &mut out.1[from..to]);
            self.engine.process(&clock, ins, &events, &mut [a, b]);
            self.at += to - from;
        }
        out
    }
    /// Mono in, left out.
    pub fn play(&mut self, x: &[f32]) -> Vec<f32> {
        let (from, to) = (self.now(), self.now() + x.len() as f32 / SR);
        let now: Vec<_> = self.notes.iter().filter(|(t, _)| (from..to).contains(t)).map(|(t, e)| (t - from, *e)).collect();
        self.stereo(x, x, &now).0
    }
    /// Seconds played so far.
    pub fn now(&self) -> f32 {
        self.at as f32 / SR
    }
    /// Caches filled, filters settled.
    pub fn warm_up(&mut self, x: &[f32]) {
        self.play(&x[..frames(0.2)]);
    }
    pub fn notes(&mut self, seconds: f32, notes: &[(f32, Event)]) -> Vec<f32> {
        let quiet = vec![0.0; frames(seconds)];
        self.stereo(&quiet, &quiet, notes).0
    }
}

pub fn play(id: &str, knobs: &[(&str, f32)], x: &[f32]) -> Vec<f32> {
    Rig::new(id, knobs).play(x)
}

/// Percent of one core while `x` plays. Other programs steal time and never
/// give any, so several copies play the same and the quickest counts, a
/// twentieth of a second at a time.
pub fn cpu(rig: impl Fn() -> Rig, x: &[f32]) -> f32 {
    let mut rigs: Vec<Rig> = (0..5).map(|_| rig()).collect();
    let quickest = |part: &[f32]| {
        let times = rigs.iter_mut().map(|r| {
            let start = Instant::now();
            r.play(part);
            start.elapsed()
        });
        times.min().unwrap_or_default()
    };
    let busy: Duration = x.chunks_exact(2400).map(quickest).sum();
    100.0 * busy.as_secs_f32() * SR / x.len() as f32
}

// ---- players -------------------------------------------------------------

pub struct Pluck {
    pub at: f32,
    pub note: f32,
    pub length: f32,
    pub velocity: f32,
    pub muted: bool,
}

pub fn pluck(at: f32, note: f32, length: f32) -> Pluck {
    Pluck { at, note, length, velocity: 0.8, muted: false }
}

/// The stock electric guitar with its strings straight into a cable. Muted
/// notes lay the palm on the bridge with the mod wheel, as in a song.
pub fn guitar(seconds: f32, plucks: &[Pluck]) -> Vec<f32> {
    let d = crate::find("strum").expect("a guitar");
    let mut rig = Rig::with(d, &d.preset("ready for the amp").expect("its preset"), &[]);
    let mut notes = Vec::new();
    for p in plucks {
        let key = p.note as u8;
        notes.push(((p.at - 0.002).max(0.0), Event::ModWheel(if p.muted { 0.7 } else { 0.0 })));
        notes.push((p.at, Event::on(key, p.velocity)));
        notes.push((p.at + p.length, Event::off(key)));
    }
    notes.sort_by(|a, b| a.0.total_cmp(&b.0));
    rig.notes(seconds, &notes)
}

/// Root, fifth and octave, struck together.
pub fn power_chord(at: f32, root: f32, length: f32) -> Vec<Pluck> {
    [0.0, 7.0, 12.0].iter().enumerate().map(|(i, k)| pluck(at + 0.004 * i as f32, root + k, length)).collect()
}

/// Muted eighths on the low string.
pub fn chugs(count: usize, root: f32) -> Vec<Pluck> {
    (0..count).map(|i| Pluck { muted: true, ..pluck(i as f32 * 0.2, root, 0.17) }).collect()
}

/// Two bars of rhythm guitar: chords, mutes, a run.
pub fn riff() -> Vec<f32> {
    let mut p = power_chord(0.0, 40.0, 0.9);
    p.extend(chugs(4, 40.0).into_iter().map(|c| Pluck { at: c.at + 1.0, ..c }));
    p.extend(power_chord(1.8, 43.0, 0.9));
    p.extend((0..6).map(|i| pluck(2.8 + 0.2 * i as f32, [52.0, 55.0, 57.0, 59.0, 62.0, 64.0][i], 0.2)));
    guitar(4.2, &p)
}

/// The stock bass, two bars of eighths.
pub fn bass_line() -> Vec<f32> {
    let line = [28, 28, 40, 28, 31, 33, 28, 35, 28, 28, 40, 38, 36, 33, 31, 28];
    let mut rig = Rig::new("upright", &[]);
    let notes: Vec<_> = line
        .iter()
        .enumerate()
        .flat_map(|(i, k)| [(i as f32 * 0.25, Event::on(*k, 0.8)), (i as f32 * 0.25 + 0.22, Event::off(*k))])
        .collect();
    rig.notes(4.2, &notes)
}

/// Something to put through a device, by name.
pub fn source(name: &str) -> Vec<f32> {
    match name {
        "bass" => bass_line(),
        "mutes" => guitar(1.6, &chugs(8, 40.0)),
        "chord" => guitar(1.5, &power_chord(0.0, 40.0, 1.4)),
        "drums" => Rig::new("thump", &[]).notes(4.0, &(0..16).map(|i| (i as f32 * 0.25, Event::on([36, 42, 38, 42][i % 4], 0.8))).collect::<Vec<_>>()),
        _ => riff(),
    }
}

// ---- instruments ---------------------------------------------------------

pub fn lufs(x: &[f32]) -> f32 {
    loudness(x, x, SR).integrated
}

/// Levels of harmonics 1..=n of a steady tone, dB relative to the first.
pub fn harmonics(y: &[f32], hz: f32, n: usize) -> Vec<f32> {
    let first = tone(y, hz, SR);
    (1..=n).map(|k| db(tone(y, hz * k as f32, SR) / first)).collect()
}

/// Share of what is not a harmonic of `hz`, dB below the total: aliasing,
/// intermodulation with it, noise.
pub fn impurity(y: &[f32], hz: f32) -> f32 {
    let total: f32 = y.iter().map(|v| v * v).sum::<f32>() / y.len() as f32;
    let mean = y.iter().sum::<f32>() / y.len() as f32;
    let mut rest = y.iter().map(|v| v - mean).collect::<Vec<_>>();
    // Least squares, one harmonic at a time; whole periods keep them apart.
    let periods = (y.len() as f32 * hz / SR).floor();
    let n = (periods * SR / hz).round() as usize;
    rest.truncate(n);
    for k in 1..=(SR / 2.0 / hz) as usize {
        let w = TAU as f64 * (hz as f64 * k as f64) / SR as f64;
        let (mut c, mut s) = (0.0f64, 0.0f64);
        for (i, v) in rest.iter().enumerate() {
            let (sn, cs) = (w * i as f64).sin_cos();
            c += *v as f64 * cs;
            s += *v as f64 * sn;
        }
        let (c, s) = (2.0 * c / n as f64, 2.0 * s / n as f64);
        for (i, v) in rest.iter_mut().enumerate() {
            let (sn, cs) = (w * i as f64).sin_cos();
            *v -= (c * cs + s * sn) as f32;
        }
    }
    let left: f32 = rest.iter().map(|v| v * v).sum::<f32>() / n as f32;
    10.0 * (left / total.max(1e-20)).max(1e-12).log10()
}

/// Energy between two frequencies, dB.
pub fn band(x: &[f32], lo: f32, hi: f32) -> f32 {
    let (bin, amp) = innards_dsp::testkit::spectrum(x, SR);
    let e: f32 = amp.iter().enumerate().filter(|(i, _)| (lo..hi).contains(&(*i as f32 * bin))).map(|(_, a)| a * a).sum();
    10.0 * e.max(1e-18).log10()
}

/// Small-signal response of a rig at some frequencies, dB.
pub fn response(id: &str, knobs: &[(&str, f32)], amp: f32, at: &[f32]) -> Vec<f32> {
    at.iter()
        .map(|hz| {
            let x = innards_dsp::testkit::sine(*hz, amp, SR, frames(0.6));
            let y = play(id, knobs, &x);
            db(tone(&y[frames(0.3)..], *hz, SR) / amp)
        })
        .collect()
}
