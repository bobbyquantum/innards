//! `mimic`: takes a voice apart while it sings, into the signals of
//! [`crate::singer::mouth`].
//!
//! The tracker finds the pitch, [`spectrum`] how loud each overtone is,
//! [`fit`] which mouths would make them that loud, [`path`] which of those
//! follow each other like a mouth moves, and [`prior`] how large the person
//! is. Everything describes the moment in the middle of what was heard, so
//! the kernel is late by half a window and a bit; the hiss of the consonants
//! is delayed to match.

mod bands;
mod fit;
mod path;
mod prior;
mod spectrum;
#[cfg(test)]
mod tests;
#[doc(hidden)]
pub mod truth;

use super::tracker::Tracker;
use super::util::{audio, ctl};
use crate::kernel::{Config, Kernel, KernelDef, MakeCtx, port};
use crate::math::{exp2, log2, smooth_coef};
use crate::singer::mouth;
use bands::Bands;
use fit::{BEST, Cand, Fit, Points};
use path::Path;
use prior::{Prior, Size};
use spectrum::Spectrum;

pub const DEF: KernelDef = KernelDef {
    kind: "mimic",
    title: "Mimic",
    group: "voice",
    doc: "Listens to somebody sing or speak and says what cords, jaw, tongue and lips are doing: the signals of `words`, but from a \
          microphone. Drive `cords` and `throat` with them and another body sings along, or a filter, and your mouth is the pedal. \
          Answers after 29 ms; mode 1 is for voices above C3 only and answers after 21 ms.",
    inputs: &[
        port("in", 0.0, -1.0, 1.0, "one voice, close to the microphone"),
        port("size", 0.0, -1.0, 1.0, "who is singing: −1 giant, −0.5 man, 0.5 woman, 1 child"),
        port("learn", 1.0, 0.0, 1.0, "1 finds out size, loudness and usual effort by listening, 0 believes `size`"),
        port("sensitivity", 0.5, 0.0, 1.0, "how quiet and how breathy a voice may be"),
        port("smooth", 0.2, 0.0, 1.0, "0 follows every twitch, 1 moves like honey"),
    ],
    outputs: &["note", "voice", "press", "breath", "jaw", "tongue", "lips", "nose", "shut", "consonants", "gate"],
    telemetry: "0 MIDI note, 1 voice, 2–4 F1–F3 in Hz, 5 breath, 6 shut, 7 size of the singer as far as learnt",
    make: |c, cfg| Box::new(Mimic::new(c, cfg)),
};

/// Tracker frames per look at the mouth.
const EVERY: usize = 2;
/// Looks at the mouth that may still change the opinion about an earlier one.
const LOOK: usize = 1;
/// Looks remembered.
const KEPT: usize = 16;
/// Signals that move in ramps: all outputs but the consonants.
const RAMPS: usize = 12;

/// dB before the mouth, at C3, that count as a voice of 1.
const FULL: f32 = -47.6;
/// Share of the lows (dB) below which nothing is a voice.
const LOWS: f32 = -10.0;
/// Hops after which a leap to another note counts.
const PATIENCE: usize = 5;
/// Fall of the overtones of a singer who makes some effort, dB per octave.
const TILT: f32 = -8.4;
/// Distance in Hz at which the noise of a whisper is looked at.
const WHISPER: f32 = 110.0;
/// Seconds the gate stays open behind a voice, so that a consonant is no pause.
const HOLD: f32 = 0.06;
/// dB per octave of power.
const DB: f32 = 3.010_3;

mod inp {
    pub const IN: usize = 0;
    pub const SIZE: usize = 1;
    pub const LEARN: usize = 2;
    pub const SENSITIVITY: usize = 3;
    pub const SMOOTH: usize = 4;
}

/// The mouth as it was seen in one look.
#[derive(Clone, Copy, Default)]
struct Look {
    /// Moment it is about, in input samples.
    time: f64,
    voiced: bool,
    /// No voice, but breath.
    whisper: bool,
    trust: f32,
    best: Cand,
}

/// Before anything was heard.
const NOTHING: Look = Look { time: 0.0, voiced: false, whisper: false, trust: 0.0, best: path::REST };

struct Mimic {
    sr: f32,
    tracker: Tracker,
    bands: Bands,
    spectrum: Spectrum,
    points: Points,
    fit: Fit,
    prior: Prior,
    size: Size,
    path: Path,
    set: [Cand; BEST],
    looks: [Look; KEPT],
    count: usize,
    /// Hz up to which the tracker is believed.
    highest: f32,
    hop: usize,
    delay: usize,
    now: i64,
    state: State,
}

/// What moves from hop to hop.
struct State {
    /// Formants as shown, log2 Hz.
    f: [f32; 3],
    /// Last note that was sung, and for how many hops another one has been
    /// heard.
    note: f32,
    leaps: usize,
    ramp: [[f32; 2]; RAMPS],
    /// dB of a full voice before the mouth, of the quiet room, and below which
    /// everything is taken for silence.
    full: f32,
    room: f32,
    floor: f32,
    press: f32,
    /// Usual fall of this voice's overtones, dB per octave.
    tilt: f32,
    /// What the mouth usually adds, dB; breath is measured against it.
    gain: f32,
    /// dB of the voice lately, while it was certainly one.
    sung: f32,
    /// Seconds of voice heard.
    known: f32,
    nose: f32,
    /// dB of the open mouth lately.
    usual: f32,
    /// Seconds since something was sung.
    still: f32,
}

/// Which ramp is what: the outputs in their order, then how much of the
/// middle and the high band is consonant.
mod to {
    pub const NOTE: usize = 0;
    pub const VOICE: usize = 1;
    pub const PRESS: usize = 2;
    pub const BREATH: usize = 3;
    pub const JAW: usize = 4;
    pub const NOSE: usize = 7;
    pub const SHUT: usize = 8;
    pub const GATE: usize = 9;
    pub const MID: usize = 10;
    pub const HIGH: usize = 11;
}

fn db(power: f32) -> f32 {
    DB * log2(power + 1e-14)
}

/// 0 below `from`, 1 above `to`, a straight line in between.
fn between(x: f32, from: f32, to: f32) -> f32 {
    ((x - from) / (to - from)).clamp(0.0, 1.0)
}

impl State {
    fn new() -> Self {
        Self {
            f: path::REST.f,
            note: 57.0,
            leaps: 0,
            ramp: [[0.0; 2]; RAMPS],
            full: FULL,
            room: -80.0,
            floor: -60.0,
            press: 0.7,
            tilt: TILT,
            gain: 22.0,
            sung: -200.0,
            known: 0.0,
            nose: 0.0,
            usual: -80.0,
            still: 1.0,
        }
    }
}

impl Mimic {
    fn new(c: &MakeCtx, cfg: &Config) -> Self {
        let sr = c.sample_rate;
        let (lo, hi) = if cfg.mode == 1 { (128.0, 1600.0) } else { (65.0, 1200.0) };
        let tracker = Tracker::new(sr, lo, hi);
        let hop = tracker.hop();
        // When a look has been confirmed by the ones after it, rounded up to
        // whole hops.
        let delay = (tracker.lag() as usize + hop * EVERY * (LOOK + 1)).div_ceil(hop) * hop;
        Self {
            sr,
            bands: Bands::new(sr, hop, delay),
            spectrum: Spectrum::new(&tracker, sr),
            points: Points::new(),
            fit: Fit::new(),
            prior: Prior::new(),
            size: Size::new(),
            path: Path::new((hop * EVERY) as f32 / sr),
            set: [Cand::default(); BEST],
            looks: [NOTHING; KEPT],
            count: 0,
            highest: 0.93 * hi,
            hop,
            delay,
            now: 0,
            state: State::new(),
            tracker,
        }
    }

    /// Find out what the mouth is doing in the middle of what was heard last.
    fn look(&mut self, size: f32, learn: bool) {
        let f = *self.tracker.latest();
        let reach = self.tracker.lag() as f32 - self.tracker.low_delay() as f32;
        let mut l = Look { time: f.time, ..Look::default() };
        if f.voiced && self.is_voice(f.time, f.hz) {
            self.spectrum.listen(&self.tracker, self.sr, f.time, f.hz, reach, &mut self.points);
            weigh(&mut self.points, f.hz);
            l.voiced = true;
            l.trust = between(f.clarity, 0.5, 0.8);
            let n = self.fit.search(&self.points, &self.prior, size, &mut self.set);
            self.path.push(&self.set, n, l.trust);
        } else if self.whispers(f.time) {
            self.spectrum.listen(&self.tracker, self.sr, f.time, WHISPER, reach, &mut self.points);
            weigh(&mut self.points, WHISPER);
            l.whisper = true;
            let n = self.fit.search(&self.points, &self.prior, size, &mut self.set);
            // Noise shows a mouth less clearly.
            self.path.push(&self.set, n, 0.3);
        } else {
            self.path.hold();
        }
        self.looks[self.count % KEPT] = l;
        self.count += 1;
        if self.count > LOOK {
            let l = &mut self.looks[(self.count - 1 - LOOK) % KEPT];
            l.best = *self.path.at(LOOK);
            let dt = (self.hop * EVERY) as f32 / self.sr;
            if learn && l.voiced {
                self.size.hear(&self.prior, l.best.f, f.note, l.trust, dt);
            }
        }
    }

    /// Is there breath to see the mouth by?
    fn whispers(&self, time: f64) -> bool {
        let (level, low) = self.shares(time);
        level > self.state.floor + 4.0 && low > LOWS
    }

    /// Hiss has no lows, and in the last breath of a voice the tracker likes
    /// to jump to the highest note it knows.
    fn is_voice(&self, time: f64, hz: f32) -> bool {
        hz < self.highest && self.shares(time).1 > LOWS
    }

    /// Level at an input time and the share of the lows in it, both dB. Where
    /// there are no lows it is hiss, whatever the tracker says.
    fn shares(&self, time: f64) -> (f32, f32) {
        let ago = (self.now as f64 - time).max(0.0) as usize;
        let [low, mid, high] = self.bands.around(ago / self.hop, 3);
        let all = db(low + mid + high);
        (all, db(low) - all)
    }

    /// The mouth at an input time, between two looks.
    fn mouth_at(&self, time: f64) -> Look {
        let newest = self.count.saturating_sub(1 + LOOK);
        let mut b = self.looks[newest % KEPT];
        for k in 1..KEPT - 2 - LOOK {
            if b.time <= time || k > newest {
                break;
            }
            let a = self.looks[(newest - k) % KEPT];
            if a.time <= time {
                let t = ((time - a.time) / (b.time - a.time).max(1.0)) as f32;
                let mut m = if t < 0.5 { a } else { b };
                // Behind a gap the mouth is somewhere else at once.
                let (blind, sees) = (!a.voiced && !a.whisper, b.voiced || b.whisper);
                let t = if blind && sees { 1.0 } else { t };
                m.best.f = std::array::from_fn(|i| a.best.f[i] + (b.best.f[i] - a.best.f[i]) * t);
                m.best.gain = a.best.gain + (b.best.gain - a.best.gain) * t;
                return m;
            }
            b = a;
        }
        b
    }

    /// Where all signals should be one hop from now.
    fn aim(&mut self, i: &[&[f32]], s: usize) {
        let learn = i[inp::LEARN][s] > 0.5;
        let size = if learn { self.size.now } else { ctl(i[inp::SIZE][s], -1.4, 1.5, 0.0) };
        if self.tracker.count().is_multiple_of(EVERY) {
            self.look(size, learn);
        }
        let dt = self.hop as f32 / self.sr;
        let ahead = self.delay - self.hop;
        let time = (self.now - ahead as i64) as f64;
        let mouth = self.mouth_at(time);
        let sings = self.listen_for_note(time);
        let note = self.state.note;
        let heard = self.hear(ahead, self.tracker.period(time) as f32, sings);
        // The same swings an octave higher have half as many overtones, each
        // twice as strong.
        let high = 6.020_6 * (note - 48.0) / 12.0;
        // No mouth is that much smaller than usual: more likely a wrong look.
        let gain = mouth.best.gain.max(self.state.gain - 9.0) + high;
        let sensitivity = ctl(i[inp::SENSITIVITY][s], 0.0, 1.0, 0.5);
        self.watch_room(&heard, sensitivity, dt);
        if mouth.voiced && sings && heard.voice > 0.8 {
            self.get_used_to(&heard, &mouth.best, gain, learn, dt);
        }
        if !learn {
            (self.state.full, self.state.tilt) = (FULL, TILT);
        }

        let mut aim = [0.0; RAMPS];
        let open = between(heard.level, self.state.floor, self.state.floor + 8.0);
        let loud = |db: f32| exp2((db - self.state.full) / 6.020_6);
        aim[to::NOTE] = note;
        aim[to::VOICE] = (open * heard.voice * loud(heard.level - gain)).min(1.5);
        aim[to::BREATH] = (open * loud(db(heard.air) - self.state.gain)).min(1.5);
        aim[to::PRESS] = self.state.press;
        // What is quiet compared to the learnt voice becomes louder with it.
        let nearer = open * exp2((FULL - self.state.full) / 6.020_6);
        aim[to::MID] = heard.mid * nearer;
        aim[to::HIGH] = heard.high * nearer;
        self.state.still = if heard.voice * open > 0.3 { 0.0 } else { self.state.still + dt };
        aim[to::GATE] = (self.state.still < HOLD) as u8 as f32;

        let smooth = ctl(i[inp::SMOOTH][s], 0.0, 1.0, 0.0);
        let k = smooth_coef(0.15 * smooth * smooth, 1.0 / dt);
        for (f, to) in self.state.f.iter_mut().zip(mouth.best.f) {
            *f += k * (to - *f);
        }
        let position = mouth::position(self.state.f, size).map(|p| p.clamp(-0.1, 1.15));
        aim[to::JAW..to::JAW + 3].copy_from_slice(&position);
        let hums = mouth.best.nose > 0 && heard.voice > 0.0;
        self.state.nose += k.min(0.4) * (hums as u8 as f32 - self.state.nose);
        aim[to::NOSE] = self.state.nose;
        aim[to::SHUT] = self.shut(ahead, &heard, dt);

        for (r, a) in self.state.ramp.iter_mut().zip(aim) {
            r[1] = (a - r[0]) / self.hop as f32;
        }
        // A switch, not a fader.
        self.state.ramp[to::GATE] = [aim[to::GATE], 0.0];
    }

    /// Update the note from what the tracker heard at an input time; says
    /// whether there was one.
    fn listen_for_note(&mut self, time: f64) -> bool {
        let pitch = self.tracker.at(time);
        if !pitch.voiced || !self.is_voice(time, pitch.hz) {
            self.state.leaps = 0;
            return false;
        }
        // A leap has to last before it is believed: while a voice fades the
        // tracker is easily mistaken, and one wrong high note is a shriek.
        if (pitch.note - self.state.note).abs() > 6.0 && self.state.leaps < PATIENCE {
            self.state.leaps += 1;
            return false;
        }
        (self.state.note, self.state.leaps) = (pitch.note, 0);
        true
    }

    /// The mouth is closed while the cords go on: b, d and g before they
    /// burst. All that is left is a quiet rumble.
    fn shut(&mut self, ago: usize, h: &Heard, dt: f32) -> f32 {
        let [low, mid, high] = self.bands.around(ago / self.hop, 3);
        let now = db(low + mid + high);
        let k = if now > self.state.usual { dt / 0.02 } else { dt / 0.4 };
        self.state.usual += k.min(1.0) * (now - self.state.usual).max(-40.0);
        between(self.state.usual - now, 9.0, 16.0) * between(db(mid + high) - db(low), -4.0, -9.0) * h.voice
    }

    /// Tell voice, breath and hiss apart, `ago` samples back.
    fn hear(&self, ago: usize, period: f32, voiced: bool) -> Heard {
        // At least one swing of the cords has to fit, or the level ripples.
        let n = ((period / self.hop as f32) as usize + 1).clamp(3, 9) | 1;
        let back = ago / self.hop;
        let wide = self.bands.around(back, if voiced { n } else { 3 });
        let [low, mid, high] = self.bands.around(back, 3);
        // Hiss has nothing below; the tracker alone is too slow to tell.
        let bottom = db(low) - db(low + mid + high);
        let deep = between(bottom, -14.0, -8.0);
        let sharp = db(high) - db(low + mid);
        let mut h = Heard { level: db(wide[0] + wide[1]), voice: 0.0, air: 0.0, mid: 1.0 - deep, high: 1.0 - deep };
        if voiced {
            h.voice = deep;
            // z buzzes and hisses at once.
            let hiss = between(sharp, -16.0, -8.0);
            if hiss > 0.0 {
                let buzz = Bands::repeats(&self.bands.high, ago, period);
                h.high = h.high.max(hiss * between(buzz, 0.5, 0.25));
            }
            let clean = Bands::repeats(&self.bands.mid, ago, period);
            h.air = deep * mid * between(clean, 0.55, 0.0);
        } else {
            // As loud as the voice just was: no whisper but a creak, swings too
            // slow or too uneven for the tracker.
            let creak = between(db(low + mid + high) - self.state.sung, -15.0, -9.0);
            h.voice = deep * creak;
            h.air = deep * mid * (1.0 - creak);
        }
        h
    }

    /// The quietest of the last seconds is the room; what is hardly louder
    /// is silence.
    fn watch_room(&mut self, h: &Heard, sensitivity: f32, dt: f32) {
        let st = &mut self.state;
        if h.voice < 0.5 {
            let up = if h.level > st.room { (4.0 * dt).min(1.0) } else { 1.0 };
            st.room += up * (h.level - st.room).min(6.0);
        }
        let lowest = -40.0 - 24.0 * sensitivity;
        st.floor = (st.room + 8.0).clamp(lowest, lowest + 18.0);
    }

    /// Learn from a moment that is certainly a voice.
    fn get_used_to(&mut self, h: &Heard, mouth: &Cand, gain: f32, learn: bool, dt: f32) {
        let st = &mut self.state;
        // Quick to a first opinion, slow to change it.
        let known = st.known.min(2.0);
        let toward = |x: f32, to: f32, seconds: f32| x + (dt / seconds).min(1.0) * (to - x);
        if learn && h.level > st.floor + 6.0 {
            let source = h.level - gain;
            let slow = if known < 1.0 { 0.05 + known } else { 4.0 * known };
            st.full = toward(st.full, source, if source > st.full { 0.03 + 0.15 * known } else { slow });
            st.tilt = toward(st.tilt, mouth.tilt, 1.0 + 4.0 * known);
        }
        st.sung = toward(st.sung, h.level, if h.level > st.sung { 0.05 } else { 2.0 });
        st.gain = toward(st.gain, mouth.gain, 0.3);
        let to = press(mouth.tilt, st.tilt, st.note);
        st.press = toward(st.press, to, 0.05);
        st.known += dt;
    }
}

/// What a moment sounds like.
struct Heard {
    /// dB, without the highs.
    level: f32,
    /// Power of breath, in the middle band where cords and hiss have least.
    air: f32,
    /// Shares of voice and of consonants in two bands, 0..1.
    voice: f32,
    mid: f32,
    high: f32,
}

/// Effort from the fall of the overtones (dB per octave), compared to the
/// usual fall in a voice that sings with an effort of 0.7. Pressed cords slam
/// shut, and that is what makes highs; a high note has some more by itself.
fn press(tilt: f32, usual: f32, note: f32) -> f32 {
    (0.7 + 0.1 * (tilt - usual) - 0.003 * (note - 57.0)).clamp(0.0, 1.0)
}

/// How much each overtone says about the mouth.
fn weigh(p: &mut Points, hz: f32) {
    // Loudness above the usual fall of a voice.
    let up = |p: &Points, k: usize| p.db[k] + 6.0 * log2(p.hz[k] * 0.001);
    let top = (0..p.n).map(|k| up(p, k)).fold(-200.0, f32::max);
    for k in 0..p.n {
        let f = p.hz[k];
        // The ear's bands: up high many overtones share one.
        let band = 2.0 * (25.0 + 0.108 * f);
        let dense = (hz / band).min(1.0);
        let clear = ((up(p, k) - top + 35.0) / 25.0).clamp(0.05, 1.0);
        p.weight[k] = dense * clear;
    }
}

impl Kernel for Mimic {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        self.tracker.set_sensitivity(ctl(i[inp::SENSITIVITY][0], 0.0, 1.0, 0.5));
        for s in 0..o[0].len() {
            let x = audio(i[inp::IN][s]);
            self.bands.push(x);
            self.now += 1;
            if self.tracker.push(x) {
                self.bands.mark();
                self.aim(i, s);
            }
            for r in &mut self.state.ramp {
                r[0] += r[1];
            }
            let at = self.now - 1 - self.delay as i64;
            let hiss = self.state.ramp[to::MID][0] * self.bands.mid.get(at) + self.state.ramp[to::HIGH][0] * self.bands.high.get(at);
            for (k, o) in o.iter_mut().enumerate() {
                o[s] = match k {
                    0..=8 => self.state.ramp[k][0],
                    9 => hiss,
                    _ => self.state.ramp[to::GATE][0],
                };
            }
        }
    }

    fn reset(&mut self) {
        self.tracker.reset();
        self.bands.reset();
        self.path.reset();
        self.size = Size::new();
        self.looks = [NOTHING; KEPT];
        self.state = State::new();
        (self.count, self.now) = (0, 0);
    }

    fn latency(&self) -> usize {
        self.delay
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let r = |k: usize| self.state.ramp[k][0];
        let [f1, f2, f3] = self.state.f.map(exp2);
        let v = [r(to::NOTE), r(to::VOICE), f1, f2, f3, r(to::BREATH), r(to::SHUT), self.size.now];
        let n = v.len().min(out.len());
        out[..n].copy_from_slice(&v[..n]);
        n
    }
}
