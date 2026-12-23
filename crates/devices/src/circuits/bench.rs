//! A test bench: a guitarist, a bass player, and instruments to look at
//! what comes out of the amplifier.

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use innards_circuit::CircuitSim;
use innards_dsp::measure::loudness;
use innards_dsp::testkit::{make, run, tone};
use innards_dsp::{Config, SamplePool};
use innards_engine::{Clock, CompileOptions, Engine, Event, Host, Timed, VoiceMode};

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
    at: usize,
}

impl Rig {
    pub fn new(id: &str, knobs: &[(&str, f32)]) -> Self {
        let d = crate::find(id).unwrap_or_else(|| panic!("no device {id}"));
        Self::with(d, &Preset::new("", &[], &[]), knobs)
    }
    pub fn with(d: &DeviceDef, preset: &Preset, knobs: &[(&str, f32)]) -> Self {
        let p = crate::patch(d.id).expect(d.id);
        let mode = preset.voice.or(p.meta.voice).unwrap_or(VoiceMode::default());
        let (host, engine) = Host::new(&p, CompileOptions::new(SR, 1), mode).expect(d.id);
        let mut rig = Self::from(host, engine);
        for (k, v) in preset.params.iter().map(|(k, v)| (*k, *v)).chain(knobs.iter().copied()) {
            rig.set(k, v);
        }
        rig
    }
    pub fn from(host: Host, engine: Engine) -> Self {
        Self { host, engine, at: 0 }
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
        self.stereo(x, x, &[]).0
    }
    pub fn notes(&mut self, seconds: f32, notes: &[(f32, Event)]) -> Vec<f32> {
        let quiet = vec![0.0; frames(seconds)];
        self.stereo(&quiet, &quiet, notes).0
    }
}

pub fn play(id: &str, knobs: &[(&str, f32)], x: &[f32]) -> Vec<f32> {
    Rig::new(id, knobs).play(x)
}

/// Percent of one core while `x` plays. Other programs slow everything down,
/// so a circuit of known cost runs in turns with the device and serves as
/// the yardstick.
pub fn cpu(rig: &mut Rig, x: &[f32]) -> f32 {
    /// `power-stage` at 2x on an idle M1 performance core.
    const KNOWN: f32 = 5.3;
    let c = super::parts::schematic("power-stage");
    let mut yard = CircuitSim::new(&c, SR, 2).expect("yardstick");
    let (mut device, mut stick) = (Duration::ZERO, Duration::ZERO);
    let mut out = [0.0; 480];
    for part in x.chunks_exact(480) {
        let t = Instant::now();
        rig.play(part);
        let middle = Instant::now();
        yard.process(&[part], &mut [&mut out]);
        device += middle - t;
        stick += middle.elapsed();
    }
    KNOWN * device.as_secs_f32() / stick.as_secs_f32()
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

/// Picked steel strings over a magnetic pickup, dry: chords peak around
/// −6 dBFS, single notes around −12.
pub fn guitar(seconds: f32, plucks: &[Pluck]) -> Vec<f32> {
    let pool = SamplePool::default();
    let n = frames(seconds);
    let mut out = vec![0.0; n];
    for p in plucks {
        let hz = 440.0 * ((p.note - 69.0) / 12.0).exp2();
        let from = frames(p.at);
        let len = frames(p.length + 0.3).min(n - from);
        let mut trig = vec![0.0; len];
        trig[0] = 1.0;
        let gate: Vec<f32> = (0..len).map(|i| (i < frames(p.length)) as u8 as f32).collect();
        let (decay, damping) = if p.muted { (0.35, 0.8) } else { (6.0, 0.35) };
        let mut k = make("string", &Config::default(), SR, &pool);
        let y = run(
            "string",
            k.as_mut(),
            &[
                ("hz", &[hz]),
                ("trig", &trig),
                ("gate", &gate),
                ("velocity", &[p.velocity]),
                ("position", &[0.1]),
                ("hardness", &[0.8]),
                ("decay", &[decay]),
                ("damping", &[damping]),
                ("body", &[0.0]),
            ],
            len,
        )
        .swap_remove(0);
        for (o, x) in out[from..].iter_mut().zip(y) {
            *o += x;
        }
    }
    // The coil rings at 3.5 kHz and is deaf beyond.
    let mut k = make("eqband", &Config { mode: 4, ..Default::default() }, SR, &pool);
    let y = run("eqband", k.as_mut(), &[("in", &out), ("freq", &[3800.0]), ("q", &[1.3])], n).swap_remove(0);
    y.iter().map(|v| 0.17 * v).collect()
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
