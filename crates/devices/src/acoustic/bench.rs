//! Playing instruments offline and putting numbers on what comes out.

use std::sync::Arc;

use innards_dsp::measure::Report;
use innards_dsp::testkit::{peak, rms, spectrum};
use innards_engine::{Clock, CompileOptions, Event, Host, Patch, Timed};

use crate::{DeviceDef, Preset};

pub const SR: f32 = 48_000.0;
const N: usize = 240;

/// An instrument to play: patch and knobs.
pub struct Player {
    pub id: &'static str,
    pub patch: Arc<Patch>,
    pub preset: Preset,
}

/// Processor time this thread has used, in seconds. Unlike the clock on the
/// wall it doesn't care what else the machine is doing.
#[cfg(target_os = "macos")]
fn cpu_seconds() -> f64 {
    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock: u32) -> u64;
    }
    const THREAD_CPUTIME: u32 = 16;
    // SAFETY: part of libSystem since macOS 10.12, takes and returns plain numbers.
    unsafe { clock_gettime_nsec_np(THREAD_CPUTIME) as f64 * 1e-9 }
}
#[cfg(not(target_os = "macos"))]
fn cpu_seconds() -> f64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// Seconds, event.
pub type Score = Vec<(f32, Event)>;

pub fn note(key: u8, vel: f32, on: f32, off: f32) -> Score {
    vec![(on, Event::on(key, vel)), (off, Event::off(key))]
}
pub fn chord(keys: &[u8], vel: f32, on: f32, off: f32) -> Score {
    keys.iter().flat_map(|k| note(*k, vel, on, off)).collect()
}

pub fn dbs(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

impl Player {
    pub fn new(d: &DeviceDef) -> Self {
        Self { id: d.id, patch: (d.build)(), preset: Preset::default() }
    }
    pub fn set(mut self, params: &[(&'static str, f32)]) -> Self {
        self.preset.params.extend_from_slice(params);
        self
    }
    /// Dry, so that measurements see the instrument and not the room.
    pub fn dry(self) -> Self {
        self.set(&[("room", 0.0), ("hall", 0.0)])
    }
    pub fn preset(mut self, p: Preset) -> Self {
        self.preset = p;
        self
    }

    /// Left, right, percent of a core.
    pub fn play(&self, score: &Score, seconds: f32) -> (Vec<f32>, Vec<f32>, f32) {
        let mode = self.preset.voice.or(self.patch.meta.voice).unwrap_or_default();
        let (host, mut e) = Host::new(&self.patch, CompileOptions::new(SR, 1), mode).unwrap_or_else(|e| panic!("{}: {}", self.id, e.0));
        for (k, v) in &self.preset.params {
            host.set_param(k, *v);
        }
        let blocks = (seconds * SR / N as f32) as usize;
        let (mut l, mut r) = (vec![0.0; blocks * N], vec![0.0; blocks * N]);
        let started = cpu_seconds();
        for (k, (l, r)) in l.chunks_mut(N).zip(r.chunks_mut(N)).enumerate() {
            let mut evs: Vec<Timed> = score
                .iter()
                .map(|(t, e)| ((t * SR) as usize, *e))
                .filter(|(at, _)| at / N == k)
                .map(|(at, event)| Timed { frame: (at % N) as u32, event })
                .collect();
            evs.sort_by_key(|t| t.frame);
            let clock = Clock { bpm: 120.0, beat: (k * N) as f64 / SR as f64 * 2.0, playing: true };
            e.process(&clock, &[], &evs, &mut [l, r]);
        }
        let cpu = (cpu_seconds() - started) as f32 / seconds * 100.0;
        assert!(l.iter().chain(&r).all(|v| v.is_finite()), "{} is not finite", self.id);
        (l, r, cpu)
    }

    pub fn mono(&self, score: &Score, seconds: f32) -> Vec<f32> {
        let (l, r, _) = self.play(score, seconds);
        l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect()
    }
}

pub fn at(x: &[f32], from: f32, to: f32) -> &[f32] {
    &x[(from * SR) as usize..((to * SR) as usize).min(x.len())]
}

/// Hann-weighted complex amplitude at `hz`.
fn bin(x: &[f32], hz: f64) -> (f64, f64) {
    let n = x.len() as f64;
    x.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, v)| {
        let h = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n).cos();
        let a = std::f64::consts::TAU * hz * i as f64 / SR as f64;
        (re + *v as f64 * h * a.cos(), im - *v as f64 * h * a.sin())
    })
}

/// Level of the partial at `hz`, dB.
pub fn partial(x: &[f32], hz: f32) -> f32 {
    let (re, im) = bin(x, hz as f64);
    dbs((re.hypot(im) * 4.0 / x.len() as f64) as f32)
}

/// How many cents the partial near `hz` is off, from its phase in two
/// windows. Coarse to fine, so ±60 cents are read correctly.
pub fn cents_off(x: &[f32], hz: f32) -> f32 {
    let mut f = hz as f64;
    for (win, hop) in [(0.2f64, 0.01f64), (0.4, 0.04), (0.6, 0.15)] {
        let win = ((win * SR as f64) as usize).min(x.len() * 3 / 4);
        let hop = ((hop * SR as f64) as usize).min(x.len() - win);
        let (a, b) = (bin(&x[..win], f), bin(&x[hop..hop + win], f));
        // Both windows start their own clock: put back what f itself turned.
        let turn = f * hop as f64 / SR as f64;
        let mut d = (b.1.atan2(b.0) - a.1.atan2(a.0)) / std::f64::consts::TAU - turn;
        d -= d.round();
        f += d / (hop as f64 / SR as f64);
    }
    (1200.0 * (f / hz as f64).log2()) as f32
}

/// Centre of the amplitude spectrum in Hz. The sound is mirrored in time
/// first, so that the window looks at the attack and not past it.
pub fn centroid(x: &[f32]) -> f32 {
    let half = &x[..((x.len() + 1).next_power_of_two() / 2).min(x.len())];
    let both: Vec<f32> = half.iter().rev().chain(half).copied().collect();
    let (bin, a) = spectrum(&both, SR);
    let (mut num, mut den) = (0.0f64, 1e-20f64);
    for (i, v) in a.iter().enumerate().skip(1) {
        num += *v as f64 * i as f64;
        den += *v as f64;
    }
    (num / den) as f32 * bin
}

/// Level in dB with the bass turned down the way ears do at moderate volume
/// (two poles at 90 Hz).
pub fn loudness(x: &[f32]) -> f32 {
    let k = 1.0 - (-std::f32::consts::TAU * 90.0 / SR).exp();
    let (mut a, mut b) = (0.0, 0.0);
    let heard: Vec<f32> = x
        .iter()
        .map(|v| {
            a += (v - a) * k;
            let y = v - a;
            b += (y - b) * k;
            y - b
        })
        .collect();
    dbs(rms(&heard))
}

/// Seconds to fall by 60 dB, from the slope of the level between two times.
pub fn t60(x: &[f32], from: f32, to: f32) -> f32 {
    let w = 0.12;
    let (a, b) = (dbs(rms(at(x, from, from + w))), dbs(rms(at(x, to, to + w))));
    60.0 * (to - from) / (a - b).max(0.01)
}

/// Everything about one device on a page.
pub fn page(p: &Player, keys: &[u8]) {
    println!("== {}", p.id);
    println!("key  cents  loud  rms   peak   T60   centroid at velocity .25/.6/1   level .25/1  0.6 s after release");
    for &key in keys {
        let x = p.mono(&note(key, 0.75, 0.0, 2.5), 3.5);
        let bright: Vec<(f32, f32)> = [0.25, 0.6, 1.0]
            .iter()
            .map(|v| {
                let x = p.mono(&note(key, *v, 0.0, 1.0), 0.7);
                (centroid(at(&x, 0.0, 0.35)), loudness(at(&x, 0.0, 0.7)))
            })
            .collect();
        println!(
            "{key:>3} {:>6.1} {:>6.1} {:>5.1} {:>6.2} {:>6.2}   {:>5.0} {:>5.0} {:>5.0}   {:>6.1} {:>6.1}   {:>6.1}",
            cents_off(at(&x, 0.25, 1.2), hz(key)),
            loudness(at(&x, 0.0, 1.0)),
            dbs(rms(at(&x, 0.0, 1.0))),
            peak(&x),
            t60(&x, 0.3, 1.5),
            bright[0].0,
            bright[1].0,
            bright[2].0,
            bright[0].1,
            bright[2].1,
            dbs(rms(at(&x, 3.1, 3.3))),
        );
    }
    let (l, r, _) = p.play(&chord(&EIGHT, 0.75, 0.0, 3.5), 4.0);
    let cpu = cost(p, 8);
    println!("8-note chord: {cpu:.2} % of a core\n{}", Report::of(&l, &r, SR));
}

/// A chord of eight with some of everything.
pub const EIGHT: [u8; 8] = [40, 47, 52, 56, 59, 64, 68, 71];

/// Percent of a core for a held chord. The machine has other things to do:
/// the fastest run counts.
pub fn cost(p: &Player, notes: usize) -> f32 {
    let score = chord(&EIGHT[..notes], 0.75, 0.0, 3.5);
    (0..12).map(|_| p.play(&score, 0.5).2).fold(f32::MAX, f32::min)
}

/// What an instrument has to prove besides passing `check`.
pub struct Exam {
    pub id: &'static str,
    /// The keys it is made for.
    pub keys: &'static [u8],
    /// How much more overtone-rich the hardest touch is than a soft one.
    pub brighter: f32,
    /// Struck and plucked notes die away; bowed and blown ones don't.
    pub dies: bool,
    /// Seconds after which a released note must be gone.
    pub gone: f32,
}

/// Everything that moves the pitch on purpose, switched off. Knobs an
/// instrument doesn't have are ignored.
const STRAIGHT: &[(&str, f32)] = &[
    ("vibrato", 0.0),
    ("detune", 0.0),
    ("players", 0.0),
    ("scoop", 0.0),
    ("unsteady", 0.0),
    ("beating", 0.0),
    ("slide", 0.0),
    ("chorus", 0.0),
    ("tremolo", 0.0),
];

/// Runs all exams and reports everything that is wrong at once.
pub fn sit(devices: &[DeviceDef], exams: &[Exam]) {
    let mut wrong = Vec::new();
    for d in devices {
        match exams.iter().find(|e| e.id == d.id) {
            Some(exam) => wrong.extend(grade(d, exam).into_iter().map(|w| format!("{}: {w}", d.id))),
            None => wrong.push(format!("{}: nobody wrote an exam", d.id)),
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

fn grade(d: &DeviceDef, exam: &Exam) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut bad = |ok: bool, what: String| {
        if !ok {
            wrong.push(what);
        }
    };
    let p = Player::new(d).dry().set(STRAIGHT);
    let (mut loud, mut ring) = (Vec::new(), Vec::new());
    for &key in exam.keys {
        let x = p.mono(&note(key, 0.75, 0.0, 2.2), 2.2 + exam.gone + 0.2);
        let off = cents_off(at(&x, 0.25, 1.2), hz(key));
        bad(off.abs() <= 5.0, format!("key {key} is {off:.1} cents off"));
        loud.push(loudness(at(&x, 0.0, 1.0)));
        ring.push(t60(&x, 0.3, 1.5));
        let left = dbs(rms(at(&x, 2.2 + exam.gone, 2.4 + exam.gone)));
        bad(left < -60.0, format!("key {key} still at {left:.0} dB {} s after release", exam.gone));
    }
    let (lo, hi) = loud.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    bad(hi - lo <= 6.5, format!("loudness differs by {:.1} dB over the keys: {loud:.1?}", hi - lo));
    if exam.dies {
        let falls = ring.windows(2).all(|w| w[1] < w[0] * 1.2) && ring[ring.len() - 1] < ring[0] * 0.6;
        bad(falls, format!("decay should shorten with pitch: {ring:.1?} s"));
    }

    let middle = exam.keys[exam.keys.len() / 2];
    let touch: Vec<(f32, f32)> = [0.25, 0.6, 1.0]
        .iter()
        .map(|v| {
            let x = p.mono(&note(middle, *v, 0.0, 1.0), 0.6);
            (centroid(at(&x, 0.0, 0.35)), loudness(&x))
        })
        .collect();
    let opens = touch.windows(2).all(|w| w[1].0 > w[0].0 * 0.98 && w[1].1 > w[0].1 + 0.5) && touch[2].0 > touch[0].0 * exam.brighter;
    bad(opens, format!("touch should shape tone and level: {touch:.0?} (Hz, dB)"));

    // Fast repeats: nothing may be sharper than the attack of a single note.
    let once = p.mono(&note(middle, 0.8, 0.0, 0.5), 0.5);
    let again: Score = (0..12).flat_map(|k| note(middle, 0.8, k as f32 * 0.09, k as f32 * 0.09 + 0.06)).collect();
    let many = p.mono(&again, 1.4);
    let (one, many) = (snap(&once), snap(&many));
    bad(many < one * 2.0, format!("repeated notes click: {many:.4} against {one:.4}"));

    // What a mono speaker keeps, room and all.
    let (l, r, _) = Player::new(d).play(&chord(&[48, 55, 60, 64], 0.75, 0.0, 2.0), 2.5);
    let m: Vec<f32> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect();
    let both = ((rms(&l).powi(2) + rms(&r).powi(2)) * 0.5).sqrt();
    let lost = dbs(rms(&m)) - dbs(both);
    bad(lost > -2.5, format!("loses {lost:.1} dB in mono"));
    wrong
}

fn hz(key: u8) -> f32 {
    440.0 * ((key as f32 - 69.0) / 12.0).exp2()
}

/// The sharpest corner in a waveform: the peak of its second difference.
fn snap(x: &[f32]) -> f32 {
    x.windows(3).fold(0.0, |m, w| m.max((w[2] - 2.0 * w[1] + w[0]).abs()))
}

/// Every knob at both ends, one at a time: nothing may blow up.
pub fn turn_every_knob(devices: &[DeviceDef]) {
    let mut wrong = Vec::new();
    for d in devices {
        let patch = (d.build)();
        let (host, _) = Host::new(&patch, CompileOptions::new(SR, 1), patch.meta.voice.unwrap_or_default()).unwrap_or_else(|e| panic!("{}: {}", d.id, e.0));
        for info in host.info().params.iter().filter(|i| i.spec.name != "level") {
            for v in [info.spec.min, info.spec.max] {
                let mut p = Player::new(d);
                p.preset.params.push((String::leak(info.spec.name.to_string()), v));
                let (l, r, _) = p.play(&chord(&[40, 60, 76], 0.9, 0.0, 0.7), 0.8);
                let top = dbs(peak(&l).max(peak(&r)));
                if top > 9.0 {
                    wrong.push(format!("{}: {top:.1} dB with {} at {v}", d.id, info.spec.name));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}
