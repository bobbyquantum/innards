//! From a recording of one voice to the notes it sings.
//!
//! The pitch curve is cut where the voice stops or dips (a consonant, a new
//! breath on the same note), then each piece is explained by as few steady
//! notes as possible. Vibrato is taken out before that, slides count little,
//! and everything is measured against the singer's own tuning.
//!
//! Allocates freely; never call it on the audio thread.

use super::offline::track_pitch;
use super::scale::Scale;
use crate::fft::{Fft, hann};
use crate::math::{gain_to_db, note_to_hz};
use crate::spectral::size_for;

/// A note, in seconds from the start of the recording.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SungNote {
    pub start: f32,
    pub len: f32,
    pub key: u8,
    /// 0..1, 0.8 for the usual loudness of this singer.
    pub velocity: f32,
}

impl SungNote {
    pub fn end(&self) -> f32 {
        self.start + self.len
    }
}

/// The voice at one moment, every [`STEP`] seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SungPoint {
    /// MIDI note as a fraction, the singer's own tuning taken out; `None`
    /// where nothing is sung.
    pub note: Option<f32>,
    /// dB relative to the usual loudness of this singer.
    pub level: f32,
}

/// What was sung.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Singing {
    pub notes: Vec<SungNote>,
    pub curve: Vec<SungPoint>,
    /// How far the whole performance is above concert pitch, in semitones.
    pub tuning: f32,
}

/// Seconds between points of the curve.
pub const STEP: f32 = 0.005;

/// Frames for a number of milliseconds.
const fn ms(t: usize) -> usize {
    t / 5
}

/// The shortest thing called a note.
const SHORTEST: usize = ms(70);
/// Silence of the pitch that is a consonant or a rest, not a flaw.
const GAP: usize = ms(35);
/// Below the usual loudness by this much is background, dB.
const FLOOR: f32 = -38.0;
/// What a change of note costs, in frames spent a semitone off.
const CHANGE: f32 = 6.0;
/// What a note outside the song's scale costs per frame, in semitones².
const FOREIGN: f32 = 0.16;

/// Find the notes in a recording of one voice. With the `scale` of the song,
/// notes on the border between two keys go to the one that belongs to it.
pub fn find_notes(x: &[f32], sr: f32, scale: Option<Scale>) -> Singing {
    let sr = if sr.is_finite() { sr.clamp(4_000.0, 768_000.0) } else { 48_000.0 };
    let mut v = Voice::listen(x, sr);
    if v.pitch.iter().all(Option::is_none) {
        return Singing::default();
    }
    v.repair_octaves(x, sr);
    v.watch_mouth(x, sr);
    let runs = v.runs();
    let lines: Vec<Line> = runs.iter().map(|r| v.line(r)).collect();
    let tuning = tuning(&lines, scale);
    let mut found = vec![];
    for (run, line) in runs.iter().zip(&lines) {
        for (from, to, key) in line.notes(tuning, scale) {
            found.push(Piece { from: run.from + from, to: run.from + to, key });
        }
    }
    v.finish(found, tuning)
}

/// A note in frames.
#[derive(Clone, Copy, Debug)]
struct Piece {
    from: usize,
    to: usize,
    key: i32,
}

/// Frames sung without a break.
#[derive(Clone, Copy, Debug)]
struct Run {
    from: usize,
    to: usize,
}

struct Voice {
    pitch: Vec<Option<f32>>,
    /// dB relative to the usual loudness.
    level: Vec<f32>,
    /// The same of what lies above the lowest partials: consonants with a
    /// closed mouth take that away, even when they hum on.
    bright: Vec<f32>,
    /// The shape of the mouth: levels of the partials near [`WHERE`], in dB
    /// around their average. Independent of the pitch.
    mouth: Vec<[f32; WHERE.len()]>,
}

/// Frequencies at which the mouth is looked at, Hz.
const WHERE: [f32; 11] = [350.0, 500.0, 700.0, 900.0, 1150.0, 1450.0, 1800.0, 2200.0, 2700.0, 3300.0, 4000.0];

/// RMS level in dB around every frame.
fn loudness(x: &[f32], sr: f32, frames: usize) -> Vec<f32> {
    let mut sum = Vec::with_capacity(x.len() + 1);
    let mut s = 0.0f64;
    sum.push(s);
    for v in x {
        s += (*v as f64).powi(2);
        sum.push(s);
    }
    let half = 0.010 * sr;
    (0..frames)
        .map(|i| {
            let at = i as f32 * STEP * sr;
            let a = ((at - half).max(0.0) as usize).min(x.len());
            let b = ((at + half) as usize).min(x.len());
            gain_to_db((((sum[b] - sum[a]) / (b - a).max(1) as f64) as f32).sqrt().max(1e-6))
        })
        .collect()
}

fn median(mut x: Vec<f32>) -> f32 {
    percentile(&mut x, 0.5)
}

fn percentile(x: &mut [f32], at: f32) -> f32 {
    if x.is_empty() {
        return 0.0;
    }
    let i = ((x.len() - 1) as f32 * at).round() as usize;
    *x.select_nth_unstable_by(i, f32::total_cmp).1
}

impl Voice {
    fn listen(x: &[f32], sr: f32) -> Self {
        let frames = (x.len() as f32 / sr / STEP) as usize + 1;
        let x: Vec<f32> = x.iter().map(|v| super::util::audio(*v)).collect();
        let points = track_pitch(&x, sr);
        let mut pitch = vec![None; frames];
        let mut k = 0;
        for (i, p) in pitch.iter_mut().enumerate() {
            let t = i as f32 * STEP;
            while k + 1 < points.len() && (points[k + 1].time - t).abs() <= (points[k].time - t).abs() {
                k += 1;
            }
            *p = points.get(k).filter(|q| q.voiced && (q.time - t).abs() < 2.0 * STEP).map(|q| q.note);
        }
        let mut level = loudness(&x, sr, frames);
        // Two gentle slopes at 700 Hz.
        let a = 1.0 - (-std::f32::consts::TAU * 700.0 / sr).exp();
        let (mut p, mut q) = (0.0, 0.0);
        let high: Vec<f32> = x
            .iter()
            .map(|v| {
                p += a * (v - p);
                let y = v - p;
                q += a * (y - q);
                y - q
            })
            .collect();
        let mut bright = loudness(&high, sr, frames);
        for l in [&mut level, &mut bright] {
            let sung = l.iter().zip(&pitch).filter(|(_, p)| p.is_some()).map(|(l, _)| *l);
            let mut sung: Vec<f32> = sung.collect();
            let loud = percentile(&mut sung, 0.9);
            sung.retain(|v| *v > loud - 20.0);
            let usual = median(sung);
            l.iter_mut().for_each(|v| *v -= usual);
        }
        for (p, l) in pitch.iter_mut().zip(&level) {
            if *l < FLOOR {
                *p = None;
            }
        }
        Self { pitch, level, bright, mouth: vec![] }
    }

    /// Stretches in which the pitch moves without a leap.
    fn fragments(&self) -> Vec<Run> {
        let mut out: Vec<Run> = vec![];
        for (i, p) in self.pitch.iter().enumerate() {
            let Some(p) = p else { continue };
            let before = i.checked_sub(1).and_then(|i| self.pitch[i]);
            match out.last_mut() {
                Some(r) if before.is_some_and(|b| (b - p).abs() < 1.0) => r.to = i + 1,
                _ => out.push(Run { from: i, to: i + 1 }),
            }
        }
        out
    }

    /// A tracker sometimes hears an octave (or a twelfth) too high or too
    /// low. A leap by just that much is believed only if the sound itself
    /// says so.
    fn repair_octaves(&mut self, x: &[f32], sr: f32) {
        let all = self.fragments();
        let pitch = |v: &Self, r: &Run| median(v.pitch[r.from..r.to].iter().flatten().copied().collect());
        for i in 0..all.len() {
            let r = all[i];
            let here = pitch(self, &r);
            // A scrap doesn't outvote the line it hangs on.
            let counts = |o: &Run| 4 * (o.to - o.from) >= r.to - r.from;
            let near = |o: Option<&Run>| o.filter(|o| counts(o) && o.to + ms(80) > r.from && r.to + ms(80) > o.from).map(|o| pitch(self, o));
            let sides = [i.checked_sub(1).and_then(|i| near(all.get(i))), near(all.get(i + 1))];
            for off in [12.0, -12.0, 19.0, -19.0, 24.0, -24.0f32] {
                let astray = |s: &Option<f32>| s.is_some_and(|s| (here - s - off).abs() < 1.0);
                let wrong = match (astray(&sides[0]), astray(&sides[1])) {
                    (true, true) if r.to - r.from < ms(120) => true,
                    (false, false) => false,
                    _ => self.is_partial(x, sr, r, off),
                };
                if wrong {
                    self.pitch[r.from..r.to].iter_mut().flatten().for_each(|p| *p -= off);
                    break;
                }
            }
        }
    }

    /// Is the pitch of this fragment really `off` semitones lower?
    fn is_partial(&self, x: &[f32], sr: f32, r: Run, off: f32) -> bool {
        let at = (r.from + r.to) / 2;
        let Some(note) = self.pitch[at] else { return false };
        let ratio = (off.abs() / 12.0).exp2().round() as usize;
        let low = note_to_hz(if off > 0.0 { note - off } else { note });
        let half = ((0.03 * sr) as usize).min((r.to - r.from) * (STEP * sr) as usize / 2 + 1);
        let mid = (at as f32 * STEP * sr) as usize;
        let part = &x[mid.saturating_sub(half).min(x.len())..(mid + half).min(x.len())];
        let top = ((5000.0f32.min(0.45 * sr) / low) as usize).min(8 * ratio);
        let size: Vec<f32> = (0..=top).map(|k| if k == 0 { 0.0 } else { partial(part, low * k as f32 / sr) }).collect();
        // If the lower pitch is the true one, its own partials are about as
        // strong as their neighbours, which the higher pitch has as well.
        // Traces of another note in a room fit only here and there.
        let (mut there, mut all) = (0.0f32, 0.0f32);
        for k in (1..top).filter(|k| !k.is_multiple_of(ratio)) {
            let (a, b) = (k / ratio * ratio, k / ratio * ratio + ratio);
            let beside: Vec<f32> = [a, b].iter().filter(|i| **i > 0).filter_map(|i| size.get(*i)).copied().collect();
            let beside = beside.iter().sum::<f32>() / beside.len().max(1) as f32;
            all += beside.sqrt();
            if size[k] > 0.3 * beside {
                there += beside.sqrt();
            }
        }
        (there > 0.55 * all) == (off > 0.0)
    }

    fn watch_mouth(&mut self, x: &[f32], sr: f32) {
        let n = size_for(sr, 2048);
        let (fft, window) = (Fft::new(n), hann(n));
        let mut last = [0.0; WHERE.len()];
        self.mouth = Vec::with_capacity(self.pitch.len());
        for (i, p) in self.pitch.iter().enumerate() {
            if let Some(note) = p {
                let from = (i as f32 * STEP * sr) as i64 - n as i64 / 2;
                let at = |k: usize| usize::try_from(from + k as i64).ok().and_then(|k| x.get(k)).copied().unwrap_or(0.0);
                let mut re: Vec<f32> = window.iter().enumerate().map(|(k, w)| at(k) * w).collect();
                let mut im = vec![0.0; n];
                fft.forward(&mut re, &mut im);
                last = envelope(&re[..n / 2], &im[..n / 2], note_to_hz(*note) * n as f32 / sr, n as f32 / sr);
            }
            self.mouth.push(last);
        }
    }

    /// How much the mouth does something here that it did neither before nor
    /// does after: an l or r between two vowels. A vowel that turns into
    /// another one isn't that.
    fn passing(&self, r: Run, i: usize) -> f32 {
        let mean = |a: usize, b: usize| {
            let mut m = [0.0; WHERE.len()];
            for e in &self.mouth[a..b] {
                m.iter_mut().zip(e).for_each(|(m, e)| *m += e / (b - a) as f32);
            }
            m
        };
        if i < r.from + ms(100) || i + ms(100) > r.to {
            return 0.0;
        }
        let (before, after) = (mean(i - ms(100), i - ms(50)), mean(i + ms(50), i + ms(100)));
        let here = mean(i - 1, i + 2);
        let (a, b) = (apart(&here, &before), apart(&here, &after));
        (a.min(b) - 0.7 * apart(&before, &after)).max(0.0)
    }

    /// Where the voice sings without a break: cut at silence, at sounds
    /// without pitch and at dips.
    fn runs(&mut self) -> Vec<Run> {
        let mut rough: Vec<Run> = vec![];
        for r in self.fragments() {
            match rough.last_mut() {
                Some(l) if r.from - l.to < GAP && !self.sinks(l.to, r.from) => {
                    self.bridge(l.to, r.from);
                    l.to = r.to;
                }
                _ => rough.push(r),
            }
        }
        rough.iter().flat_map(|r| self.split_at_dips(*r)).filter_map(|r| self.trim(r)).collect()
    }

    /// Does the level fall away between two frames?
    fn sinks(&self, from: usize, to: usize) -> bool {
        let side = |a: usize, b: usize| self.level[a..b].iter().copied().fold(f32::MIN, f32::max);
        let around = side(from.saturating_sub(ms(40)), from).min(side(to, (to + ms(40)).min(self.level.len())));
        from < to && self.level[from..to].iter().any(|l| *l < around - 9.0)
    }

    /// Fill a flaw in the curve with a straight line.
    fn bridge(&mut self, from: usize, to: usize) {
        let (Some(a), Some(b)) = (self.pitch[from - 1], self.pitch[to]) else { return };
        for i in from..to {
            let t = (i + 1 - from) as f32 / (to + 1 - from) as f32;
            self.pitch[i] = Some(a + (b - a) * t);
        }
    }

    /// Cut where a consonant is hummed or a note is struck again without the
    /// voice stopping.
    fn split_at_dips(&self, r: Run) -> Vec<Run> {
        let signs = self.signs(r);
        let shake = self.shake(r);
        let sum = |i: usize| signs.get(i).map_or(0.0, |s| s.iter().sum::<f32>());
        let mut out = vec![];
        let mut from = r.from;
        for i in 0..signs.len() {
            let here = sum(i);
            let (before, after) = (i.saturating_sub(ms(60))..i, i + 1..i + ms(60));
            if here < 1.2 + 1.5 * shake[i] || before.into_iter().any(|k| sum(k) > here) || after.into_iter().any(|k| sum(k) >= here) {
                continue;
            }
            let (a, b) = self.around(r, r.from + i, signs[i]);
            if a > from && b < r.to {
                out.push(Run { from, to: a });
                from = b;
            }
        }
        out.push(Run { from, to: r.to });
        out
    }

    /// Depth of the vibrato around every frame of a run, semitones. The level
    /// swings with it, more so in a room.
    fn shake(&self, r: Run) -> Vec<f32> {
        let x = blur(&self.raw(&r), ms(10));
        let off: Vec<f32> = without_vibrato(&x).iter().zip(&x).map(|(m, x)| (m - x).abs()).collect();
        let most = |i: usize| off[i.saturating_sub(ms(100))..off.len().min(i + ms(100))].iter().copied().fold(0.0, f32::max);
        (0..off.len()).map(|i| most(i).min(1.0)).collect()
    }

    fn raw(&self, r: &Run) -> Vec<f32> {
        self.pitch[r.from..r.to].iter().map(|p| p.unwrap_or(0.0)).collect()
    }

    /// Signs of a new syllable at every frame of a run: the level dips, the
    /// partials above 700 Hz dip, the mouth passes through a consonant. Each
    /// is less what it does anyway in the half second around, because of
    /// vibrato or the room, and 1 where it would do almost alone.
    fn signs(&self, r: Run) -> Vec<[f32; 3]> {
        let raw = |i: usize| [self.dip(&self.level, r, i) / 5.5, self.dip(&self.bright, r, i) / 8.0, self.passing(r, i) / 2.5];
        let raw: Vec<[f32; 3]> = (r.from..r.to).map(raw).collect();
        let usual = |i: usize, k: usize| {
            let far = |j: &usize| j.abs_diff(i) > ms(60);
            let mut near: Vec<f32> = (i.saturating_sub(ms(450))..raw.len().min(i + ms(450))).filter(far).map(|j| raw[j][k]).collect();
            percentile(&mut near, 0.85)
        };
        (0..raw.len())
            .map(|i| {
                if raw[i].iter().sum::<f32>() < 1.0 {
                    return [0.0; 3];
                }
                let by = [0.7, 0.7, 1.0];
                std::array::from_fn(|k| (raw[i][k] - by[k] * usual(i, k)).max(0.0))
            })
            .collect()
    }

    /// How far a band lies below what it has on both sides, dB.
    fn dip(&self, band: &[f32], r: Run, i: usize) -> f32 {
        let top = |a: usize, b: usize| percentile(&mut band[a..b].to_vec(), 0.8);
        let (lo, hi) = (r.from.max(i.saturating_sub(ms(100))), r.to.min(i + ms(130)));
        if i < lo + ms(20) || i + ms(20) > hi {
            return 0.0;
        }
        let bottom = band[i - 2..i + 3].iter().copied().fold(f32::MAX, f32::min);
        (top(lo, i).min(top(i + 1, hi)) - bottom).max(0.0)
    }

    /// Where the sound leaves before a consonant, and where it is back.
    fn around(&self, r: Run, i: usize, signs: [f32; 3]) -> (usize, usize) {
        let band = if signs[0] > signs[1] { &self.level } else { &self.bright };
        if signs[2] > signs[0].max(signs[1]) {
            return (i - ms(15), i + ms(35));
        }
        let half = band[i] + 0.5 * self.dip(band, r, i);
        let (lo, hi) = (r.from.max(i.saturating_sub(ms(100))), r.to.min(i + ms(130)));
        let a = (lo..i).rev().find(|k| band[*k] > half).map_or(lo, |k| k + 1);
        (a, (i..hi).find(|k| band[*k] > half).unwrap_or(hi))
    }

    /// From where the note is there until it is let go: a room rings on, and
    /// a voice creeps in.
    fn trim(&self, r: Run) -> Option<Run> {
        if r.to < r.from + ms(30) {
            return None;
        }
        let all = &self.level[r.from..r.to];
        let first = percentile(&mut all[..all.len().min(ms(250))].to_vec(), 0.8);
        let last = percentile(&mut all[all.len().saturating_sub(ms(500))..].to_vec(), 0.8);
        let from = r.from + all.iter().position(|l| *l > first - 10.0)?;
        let to = r.from + all.iter().rposition(|l| *l > last - 14.0)? + 1;
        (to > from + ms(20)).then_some(Run { from, to })
    }

    /// The melody of a run without its vibrato.
    fn line(&self, r: &Run) -> Line {
        Line::new(&self.raw(r))
    }

    fn finish(&self, mut found: Vec<Piece>, tuning: f32) -> Singing {
        found.retain(|p| p.to - p.from >= SHORTEST && (0..=127).contains(&p.key));
        let note = |p: &Piece| {
            let mut level = self.level[p.from..p.to.min(p.from + ms(600))].to_vec();
            let loud = percentile(&mut level, 0.7);
            SungNote {
                start: p.from as f32 * STEP,
                len: (p.to - p.from) as f32 * STEP,
                key: p.key as u8,
                // About how instruments here answer to velocity.
                velocity: (0.8 * (loud / 28.0 * std::f32::consts::LOG2_10).exp2()).clamp(0.15, 1.0),
            }
        };
        Singing {
            notes: found.iter().filter(|p| self.stands_out(p)).map(note).collect(),
            curve: self
                .pitch
                .iter()
                .zip(&self.level)
                .map(|(p, l)| SungPoint { note: p.map(|p| p - tuning), level: *l })
                .collect(),
            tuning,
        }
    }

    /// Not the echo of something or a noise far away.
    fn stands_out(&self, p: &Piece) -> bool {
        median(self.level[p.from..p.to].to_vec()) > -26.0
    }
}

/// Levels of the partials of `f0` (in bins) around the frequencies
/// [`WHERE`], less their average, in dB.
fn envelope(re: &[f32], im: &[f32], f0: f32, bins_per_hz: f32) -> [f32; WHERE.len()] {
    let size = |k: usize| {
        let at = (k as f32 * f0).round() as usize;
        let near = at.saturating_sub(1)..(at + 2).min(re.len());
        near.map(|i| re[i].hypot(im[i])).fold(0.0, f32::max)
    };
    let count = (re.len() as f32 / f0) as usize;
    let all: Vec<f32> = (1..=count.min(120)).map(size).collect();
    let loudest = all.iter().copied().fold(1e-9, f32::max);
    let db = |k: usize| all.get(k.max(1) - 1).map_or(-50.0, |a| gain_to_db((a / loudest).max(3e-3)));
    let mut out = WHERE.map(|hz| {
        let at = hz * bins_per_hz / f0;
        let (k, t) = (at as usize, at.fract());
        db(k) + (db(k + 1) - db(k)) * t
    });
    let mean = out.iter().sum::<f32>() / out.len() as f32;
    out.iter_mut().for_each(|v| *v -= mean);
    out
}

/// Distance of two mouths, dB.
fn apart(a: &[f32; WHERE.len()], b: &[f32; WHERE.len()]) -> f32 {
    (a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum::<f32>() / a.len() as f32).sqrt()
}

/// Size of a sine of `f` cycles per sample in `x`.
fn partial(x: &[f32], f: f32) -> f32 {
    let (mut re, mut im) = (0.0f32, 0.0f32);
    let n = x.len().max(1) as f32;
    for (i, v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (std::f32::consts::TAU * (i as f32 + 0.5) / n).cos();
        let (s, c) = ((f as f64 * i as f64).fract() * std::f64::consts::TAU).sin_cos();
        re += v * w * c as f32;
        im += v * w * s as f32;
    }
    (re * re + im * im).sqrt() / n
}

/// The melody of a run, and how much each frame says about it.
struct Line {
    note: Vec<f32>,
    /// 1 where the pitch stands, near 0 while it slides.
    weight: Vec<f32>,
}

/// A turning point of the pitch.
#[derive(Clone, Copy)]
struct Turn {
    at: usize,
    note: f32,
}

impl Line {
    fn new(raw: &[f32]) -> Self {
        let smooth = blur(raw, ms(10));
        let note = blur(&without_vibrato(&smooth), ms(10));
        let n = note.len();
        let weight = (0..n)
            .map(|i| {
                let (a, b) = (i.saturating_sub(ms(20)), (i + ms(20)).min(n - 1));
                let speed = (note[b] - note[a]).abs() / ((b - a).max(1) as f32 * STEP);
                1.0 / (1.0 + (speed / 6.0).powi(2))
            })
            .collect();
        Self { note, weight }
    }

    /// (from, to, key), without gaps.
    fn notes(&self, tuning: f32, scale: Option<Scale>) -> Vec<(usize, usize, i32)> {
        let mut parts = self.explain(tuning, scale);
        self.join_drifts(&mut parts);
        self.drop_glitches(&mut parts);
        let mut out: Vec<(usize, usize, i32)> = vec![];
        for (from, to) in parts {
            let key = self.key(from, to, tuning, scale);
            match out.last_mut() {
                Some(l) if l.2 == key => l.1 = to,
                _ => out.push((from, to, key)),
            }
        }
        self.place(&mut out);
        out
    }

    /// The path through steady notes that costs least.
    fn explain(&self, tuning: f32, scale: Option<Scale>) -> Vec<(usize, usize)> {
        let (lo, hi) = self.note.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        let base = (lo - tuning).floor() as i32 - 1;
        let count = ((hi - tuning).ceil() as i32 + 2 - base).clamp(1, 160) as usize;
        let foreign = |k: usize| match scale {
            Some(s) if !s.contains(base + k as i32) => FOREIGN,
            _ => 0.0,
        };
        let mut cost = vec![0.0f32; count];
        let mut back: Vec<Vec<u8>> = Vec::with_capacity(self.note.len());
        for (note, weight) in self.note.iter().zip(&self.weight) {
            let best = (0..count).min_by(|a, b| cost[*a].total_cmp(&cost[*b])).unwrap_or(0);
            let least = cost[best];
            let mut from = vec![0; count];
            for (k, c) in cost.iter_mut().enumerate() {
                from[k] = k as u8;
                if least + CHANGE < *c {
                    *c = least + CHANGE;
                    from[k] = best as u8;
                }
                let d = note - tuning - (base + k as i32) as f32;
                *c += weight * ((d * d).min(5.0) + foreign(k)) - least;
            }
            back.push(from);
        }
        let mut k = (0..count).min_by(|a, b| cost[*a].total_cmp(&cost[*b])).unwrap_or(0);
        let mut cuts = vec![self.note.len()];
        for (i, from) in back.iter().enumerate().rev() {
            let before = from[k] as usize;
            if before != k && i > 0 {
                cuts.push(i);
            }
            k = before;
        }
        cuts.push(0);
        cuts.reverse();
        cuts.windows(2).map(|w| (w[0], w[1])).collect()
    }

    /// The pitch a stretch stands at.
    fn stand(&self, from: usize, to: usize) -> f32 {
        let mut v: Vec<(f32, f32)> = (from..to).map(|i| (self.note[i], self.weight[i] + 1e-3)).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        let half = v.iter().map(|x| x.1).sum::<f32>() / 2.0;
        let mut sum = 0.0;
        for (note, w) in &v {
            sum += w;
            if sum >= half {
                return *note;
            }
        }
        0.0
    }

    /// A voice that sinks slowly sings one note. A new one needs a step.
    fn join_drifts(&self, parts: &mut Vec<(usize, usize)>) {
        let mut i = 1;
        while i < parts.len() {
            let (a, b) = (parts[i - 1], parts[i]);
            let cut = a.1;
            let before = self.stand(a.0.max(cut.saturating_sub(ms(130))), cut.saturating_sub(ms(25)).max(a.0 + 1));
            let after = self.stand((cut + ms(25)).min(b.1 - 1), b.1.min(cut + ms(130)));
            let far = (self.stand(a.0, a.1) - self.stand(b.0, b.1)).abs();
            if (after - before).abs() < 0.6 && far < 1.25 {
                parts[i - 1].1 = b.1;
                parts.remove(i);
                i = i.saturating_sub(1).max(1);
            } else {
                i += 1;
            }
        }
    }

    /// What is too short, or only passed through, belongs to the note it
    /// leads to.
    fn drop_glitches(&self, parts: &mut Vec<(usize, usize)>) {
        while parts.len() > 1 {
            let steady = |p: &(usize, usize)| self.weight[p.0..p.1].iter().sum::<f32>();
            let Some((i, _)) = parts
                .iter()
                .enumerate()
                .map(|(i, p)| (i, steady(p)))
                .filter(|(i, s)| parts[*i].1 - parts[*i].0 < SHORTEST || *s < ms(25) as f32)
                .min_by(|a, b| a.1.total_cmp(&b.1))
            else {
                break;
            };
            let (from, to) = parts.remove(i);
            // The way out of the last note belongs to it.
            if i < parts.len() { parts[i].0 = from } else { parts[i - 1].1 = to }
        }
    }

    fn key(&self, from: usize, to: usize, tuning: f32, scale: Option<Scale>) -> i32 {
        nearest(self.stand(from, to) - tuning, scale)
    }

    /// Put every change where the voice leaves the old note for the new one.
    fn place(&self, notes: &mut [(usize, usize, i32)]) {
        for i in 1..notes.len() {
            let (a, b) = (notes[i - 1], notes[i]);
            let (from, to) = (self.stand(a.0, a.1), self.stand(b.0, b.1));
            let gone = |k: usize| (self.note[k] - from) / (to - from);
            // Back from where the new note is reached to where the old one
            // was left.
            let limit = (b.1 - 1).min(b.0 + ms(150));
            let there = (b.0.saturating_sub(ms(60)).max(a.0 + 1)..limit).find(|k| gone(*k) > 0.8).unwrap_or(b.0);
            let cut = (a.0 + SHORTEST.min(a.1 - a.0 - 1)..there).rev().find(|k| gone(*k) < 0.4).map_or(b.0, |k| k + 1);
            notes[i - 1].1 = cut;
            notes[i].0 = cut;
        }
    }
}

/// The key a pitch means.
fn nearest(note: f32, scale: Option<Scale>) -> i32 {
    let base = note.round() as i32;
    let cost = |k: i32| {
        let d = note - k as f32;
        d * d + if scale.is_some_and(|s| !s.contains(k)) { FOREIGN } else { 0.0 }
    };
    (base - 1..=base + 1).min_by(|a, b| cost(*a).total_cmp(&cost(*b))).unwrap_or(base)
}

/// Average over `half` frames on either side.
fn blur(x: &[f32], half: usize) -> Vec<f32> {
    let n = x.len();
    (0..n)
        .map(|i| {
            // The same on both sides, or the ends would lean inwards.
            let h = half.min(i).min(n - 1 - i);
            x[i - h..=i + h].iter().sum::<f32>() / (2 * h + 1) as f32
        })
        .collect()
}

/// Turning points of a curve that are at least `least` apart in height.
fn turns(x: &[f32], least: f32) -> Vec<Turn> {
    let mut out: Vec<Turn> = vec![];
    let (mut hi, mut lo) = (Turn { at: 0, note: x[0] }, Turn { at: 0, note: x[0] });
    let mut up: Option<bool> = None;
    for (at, note) in x.iter().copied().enumerate() {
        if note > hi.note {
            hi = Turn { at, note };
        }
        if note < lo.note {
            lo = Turn { at, note };
        }
        if up != Some(false) && hi.note - note > least {
            out.push(hi);
            (up, lo) = (Some(false), Turn { at, note });
        } else if up != Some(true) && note - lo.note > least {
            out.push(lo);
            (up, hi) = (Some(true), Turn { at, note });
        }
    }
    out
}

/// Replace vibrato by its middle.
fn without_vibrato(x: &[f32]) -> Vec<f32> {
    let t = turns(x, 0.12);
    let mut out = x.to_vec();
    let mut i = 0;
    while i + 3 < t.len() {
        let mut j = i;
        while j + 1 < t.len() && shakes(x, &t, i, j) {
            j += 1;
        }
        if j < i + 3 {
            i += 1;
            continue;
        }
        let shake = &t[i..=j];
        let middle = |k: usize| {
            let at = |d: isize| shake.get((k as isize + d).max(0) as usize).map(|t| t.note);
            match (k.checked_sub(1).and_then(|_| at(-1)), at(1)) {
                (Some(a), Some(b)) => 0.25 * a + 0.5 * shake[k].note + 0.25 * b,
                (Some(b), None) | (None, Some(b)) => 0.5 * (shake[k].note + b),
                (None, None) => shake[k].note,
            }
        };
        for k in 0..shake.len() - 1 {
            let (a, b) = (shake[k].at, shake[k + 1].at);
            for (f, o) in out[a..b].iter_mut().enumerate() {
                *o = middle(k) + (middle(k + 1) - middle(k)) * f as f32 / (b - a) as f32;
            }
        }
        // Into and out of the vibrato: the last quarter turn.
        let ends = [(shake[0], shake[1]), (shake[shake.len() - 1], shake[shake.len() - 2])];
        for (n, (end, next)) in ends.into_iter().enumerate() {
            let quarter = end.at.abs_diff(next.at) / 2;
            let m = 0.5 * (end.note + next.note);
            let outside = if n == 0 { end.at.saturating_sub(quarter)..end.at } else { end.at..(end.at + quarter).min(x.len()) };
            for f in outside {
                if (out[f] - m) * (end.note - m) > 0.0 && (out[f] - m).abs() <= (end.note - m).abs() {
                    out[f] = m;
                }
            }
        }
        i = j;
    }
    out
}

/// Is the way from turn `j` to the next a swing of the vibrato that began at
/// turn `i`?
fn shakes(x: &[f32], t: &[Turn], i: usize, j: usize) -> bool {
    let (a, b) = (t[j], t[j + 1]);
    let swing = (a.note - b.note).abs();
    let slow = b.at - a.at;
    if !(ms(45)..=ms(130)).contains(&slow) || swing > 3.6 {
        return false;
    }
    if j > i {
        let before = (t[j - 1].note - a.note).abs();
        // A step of the melody on top of it.
        if swing > 2.2 * before.max(0.2) || before > 2.2 * swing.max(0.2) {
            return false;
        }
    }
    // Notes stand still at their ends, vibrato never does.
    let near = x[a.at..b.at].iter().filter(|v| (*v - a.note).abs().min((*v - b.note).abs()) < 0.15 * swing).count();
    swing < 1.4 || (near as f32) < 0.62 * slow as f32
}

/// How far the singer is from concert pitch, −0.5..0.5 semitones.
fn tuning(lines: &[Line], scale: Option<Scale>) -> f32 {
    let (mut re, mut im, mut all) = (0.0f64, 0.0f64, 0.0f64);
    let each = || lines.iter().flat_map(|l| l.note.iter().zip(&l.weight));
    for (note, w) in each() {
        let (s, c) = (*note as f64 * std::f64::consts::TAU).sin_cos();
        // Only what stands still.
        let w = (*w as f64).powi(3);
        (re, im, all) = (re + w * c, im + w * s, all + w);
    }
    let sure = (re * re + im * im).sqrt() / all.max(1e-9);
    if sure < 0.25 {
        return 0.0;
    }
    let off = (im.atan2(re) / std::f64::consts::TAU) as f32;
    // Half a semitone flat and half a semitone sharp look alike; the song's
    // scale knows better, and otherwise the smaller error is more likely.
    let other = if off > 0.0 { off - 1.0 } else { off + 1.0 };
    let foreign = |t: f32| {
        let s = scale?;
        let lost = each().filter(|(n, _)| !s.contains((*n - t).round() as i32)).map(|(_, w)| w).sum::<f32>();
        Some(lost / all.max(1e-9) as f32)
    };
    match (foreign(off), foreign(other)) {
        (Some(a), Some(b)) if off.abs() > 0.3 && b + 0.1 < a => other,
        _ => off,
    }
}

/// Leave out the points of a curve that a straight line between the others
/// replaces within `error`. Returns the indices that stay.
pub fn simplify(points: &[(f64, f32)], error: f32) -> Vec<usize> {
    let mut keep = vec![false; points.len()];
    let mut todo = vec![];
    if let Some(last) = points.len().checked_sub(1) {
        (keep[0], keep[last]) = (true, true);
        todo.push((0, last));
    }
    while let Some((a, b)) = todo.pop() {
        let ((ta, va), (tb, vb)) = (points[a], points[b]);
        let line = |t: f64| va + (vb - va) * ((t - ta) / (tb - ta).max(1e-12)) as f32;
        let off = |i: usize| (points[i].1 - line(points[i].0)).abs();
        let Some(worst) = (a + 1..b).max_by(|i, j| off(*i).total_cmp(&off(*j))) else { continue };
        if off(worst) > error {
            keep[worst] = true;
            todo.extend([(a, worst), (worst, b)]);
        }
    }
    (0..points.len()).filter(|i| keep[*i]).collect()
}

#[cfg(test)]
#[path = "notes_tests.rs"]
mod tests;
