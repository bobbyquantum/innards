//! Voice allocation: turns note events into per-voice lanes. Lives on the
//! audio thread, outside the patch graph.

use innards_dsp::{BLOCK, Rng};
use serde::{Deserialize, Serialize};

use crate::compile::MAX_VOICES;
use crate::engine::Event;
use crate::program::{Lanes, Program};

/// Silence below this level lets a released voice go to sleep.
const SILENCE: f32 = 1.5e-5;
/// … after this long.
const SILENT_SECONDS: f32 = 0.3;
/// Fade when a voice is choked.
const CHOKE_SECONDS: f32 = 0.004;
/// Fade out, and then in, when a sounding voice is taken for a new note.
const STEAL_FRAMES: f32 = BLOCK as f32;
/// Slide time when a slide note arrives and glide is off.
const SLIDE_SECONDS: f32 = 0.06;
const HELD: usize = 16;

/// How an instrument spends its voices.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceMode {
    /// Notes that can sound at once. 1 = mono, last note wins, releasing it
    /// returns to the previous held key.
    pub voices: u8,
    /// Voices stacked per note.
    pub unison: u8,
    /// Width of the stack in cents.
    pub detune: f32,
    /// Portamento time in seconds; 0 = off.
    pub glide: f32,
    /// Mono: overlapping notes change pitch without retriggering. Poly: a
    /// note struck at the very moment another one ends takes over its voices
    /// (the nearest key first), with a trigger but without a gap in the gate,
    /// like the parts of a choir from chord to chord.
    pub legato: bool,
}

impl Default for VoiceMode {
    fn default() -> Self {
        Self { voices: 8, unison: 1, detune: 12.0, glide: 0.0, legato: false }
    }
}

impl VoiceMode {
    pub fn poly(voices: u8) -> Self {
        Self { voices, ..Default::default() }
    }
    pub fn mono(glide: f32, legato: bool) -> Self {
        Self { voices: 1, glide, legato, ..Default::default() }
    }
    pub fn unison(mut self, count: u8, detune: f32) -> Self {
        self.unison = count;
        self.detune = detune;
        self
    }
    /// Lanes the program must be compiled for.
    pub fn lanes(&self) -> usize {
        (self.voices.max(1) as usize * self.unison.max(1) as usize).min(MAX_VOICES)
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Voice {
    key: u8,
    gate: bool,
    /// The [`VoiceAllocator::moment`] when it was let go last, and when it was
    /// struck, slid or taken over last; the key it slid from, if it slid.
    let_go: u64,
    begun: u64,
    from: Option<u8>,
    /// Pitch and trigger as they were before it was let go: a slide that
    /// begins at the same moment goes on from there.
    before: (f32, bool),
    velocity: f32,
    trigger: bool,
    /// Sounding (computed) at all.
    active: bool,
    pitch: f32,
    target: f32,
    /// Semitones per sample while gliding.
    rate: f32,
    detune: f32,
    spread: f32,
    random: f32,
    syllable: f32,
    /// Time of last note-on (if gated) or note-off (if released).
    stamp: u64,
    silent: u32,
    /// 1 = normal; falling = being choked.
    fade: f32,
    fading: bool,
    /// Goes on from the note before, on the same string.
    carried: bool,
}

/// What a player's other hand moves while the keys sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    /// 0..1.
    Wheel,
    /// In semitones.
    Bend,
    /// 0..1.
    Pressure,
}

pub struct VoiceAllocator {
    voices: [Voice; MAX_VOICES],
    /// Notes waiting for the voice they took over to fade out.
    waiting: [Option<Voice>; MAX_VOICES],
    mode: VoiceMode,
    sr: f32,
    clock: u64,
    /// Goes up with every frame that something is played for: all events of
    /// one moment happen at once.
    moment: u64,
    held: [u8; HELD],
    held_len: usize,
    last_pitch: Option<f32>,
    bend: f32,
    bend_target: f32,
    pressure: f32,
    mod_wheel: f32,
    drawn: [f32; 3],
    rng: Rng,
    focus: usize,
}

impl VoiceAllocator {
    pub fn new(mode: VoiceMode, sr: f32) -> Self {
        Self {
            voices: [Voice::default(); MAX_VOICES],
            waiting: [None; MAX_VOICES],
            mode,
            sr,
            clock: 0,
            moment: 1,
            held: [0; HELD],
            held_len: 0,
            last_pitch: None,
            bend: 0.0,
            bend_target: 0.0,
            pressure: 0.0,
            mod_wheel: 0.0,
            drawn: [f32::NAN; 3],
            rng: Rng::new(99),
            focus: 0,
        }
    }

    /// Automation of a hand on the instrument; NaN gives it back to the player.
    pub(crate) fn draw(&mut self, hand: Hand, value: f32) {
        self.drawn[hand as usize] = value;
    }

    pub(crate) fn hand(&self, hand: Hand) -> f32 {
        let x = self.drawn[hand as usize];
        if !x.is_nan() {
            return x;
        }
        match hand {
            Hand::Wheel => self.mod_wheel,
            Hand::Bend => self.bend_target,
            Hand::Pressure => self.pressure,
        }
    }

    pub fn set_mode(&mut self, mode: VoiceMode) {
        if mode.lanes() < self.mode.lanes() {
            for v in &mut self.voices[mode.lanes()..] {
                *v = Voice::default();
            }
            self.waiting[mode.lanes()..].fill(None);
        }
        self.mode = mode;
    }

    /// Silence everything at once and restart the random stream.
    pub fn reset(&mut self) {
        *self = Self { mod_wheel: self.mod_wheel, ..Self::new(self.mode, self.sr) };
    }

    pub fn active(&self) -> usize {
        let waiting = self.waiting.iter().flatten().count();
        self.voices.iter().filter(|v| v.gate).count() + waiting
    }
    pub fn sounding(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }
    /// Lane of the most recently struck voice, for scopes.
    pub fn focus(&self) -> usize {
        self.focus
    }

    pub(crate) fn event(&mut self, ev: &Event, choke: Option<&[u8; 128]>) {
        match *ev {
            Event::NoteOn { key, velocity, syllable, slide } if velocity > 0.0 => {
                self.note_on(key, velocity, syllable, slide, choke)
            }
            Event::NoteOn { key, .. } | Event::NoteOff { key } => self.note_off(key),
            Event::AllNotesOff => {
                self.held_len = 0;
                self.clock += 1;
                for v in self.voices.iter_mut().chain(self.waiting.iter_mut().flatten()) {
                    v.gate = false;
                    v.stamp = self.clock;
                }
            }
            Event::Bend(st) => self.bend_target = st,
            Event::ModWheel(x) => self.mod_wheel = x,
            Event::Pressure(x) => self.pressure = x,
        }
    }

    fn note_on(&mut self, key: u8, vel: f32, syllable: u32, slide: bool, choke: Option<&[u8; 128]>) {
        self.clock += 1;
        let key = key.min(127);
        if let Some(groups) = choke {
            let g = groups[key as usize];
            if g != 0 {
                for v in self.voices.iter_mut().filter(|v| v.active) {
                    if v.key != key && groups[v.key as usize] == g {
                        v.gate = false;
                        v.fading = true;
                    }
                }
                for w in &mut self.waiting {
                    if w.is_some_and(|w| w.key != key && groups[w.key as usize] == g) {
                        *w = None;
                    }
                }
            }
        }
        let mono = self.mode.voices <= 1;
        self.hold(key);
        let glide = if self.mode.glide > 0.0 {
            self.mode.glide
        } else if slide {
            SLIDE_SECONDS
        } else {
            0.0
        };
        let from = if glide > 0.0 { self.last_pitch } else { None };
        self.last_pitch = Some(key as f32);

        if mono {
            // The note before may have ended this very moment, and a slide
            // still goes on from it.
            let on = self.voices[0].gate || (slide && self.voices[0].let_go == self.moment);
            if on && (self.mode.legato || slide) {
                for v in self.voices.iter_mut().filter(|v| v.gate || v.let_go == self.moment) {
                    if slide && v.let_go == self.moment {
                        (v.pitch, v.trigger) = v.before;
                    }
                    v.bend(key, syllable);
                    glide_to(v, key as f32, glide, self.sr);
                }
                return;
            }
        } else if slide && self.slide(key, vel, syllable, glide) {
            return;
        }

        if !mono && self.mode.legato && self.take_over(key, vel, syllable, glide) {
            return;
        }

        let unison = self.mode.unison.max(1) as usize;
        let lanes = self.mode.lanes();
        for u in 0..unison.min(lanes) {
            let i = if mono { u } else { self.pick(lanes) };
            let spread = if unison > 1 { u as f32 / (unison - 1) as f32 * 2.0 - 1.0 } else { 0.0 };
            let was = self.voices[i];
            let mut v = Voice {
                key,
                gate: true,
                let_go: 0,
                begun: self.moment,
                from: None,
                before: (key as f32, true),
                velocity: vel,
                trigger: true,
                active: true,
                pitch: from.unwrap_or(key as f32),
                target: key as f32,
                rate: 0.0,
                detune: spread * self.mode.detune * 0.005,
                spread,
                random: self.rng.bipolar(),
                syllable: syllable as f32,
                stamp: self.clock,
                silent: 0,
                fade: 1.0,
                fading: false,
                carried: false,
            };
            if mono && was.active && glide > 0.0 {
                v.pitch = was.pitch;
            }
            glide_to(&mut v, key as f32, glide, self.sr);
            if was.active && !was.trigger && !mono {
                // Cutting a wave short clicks: let it fade first.
                self.voices[i].fading = true;
                self.waiting[i] = Some(v);
            } else {
                self.voices[i] = v;
            }
            if u == 0 {
                self.focus = i;
            }
        }
    }

    /// Bend sounding voices to `key`: those of the nearest key that was let go
    /// just now, or else the latest ones. Not those that this moment has bent
    /// or struck already, or the notes of a chord would end up on one string.
    /// Returns whether there were any.
    fn slide(&mut self, key: u8, vel: f32, syllable: u32, glide: f32) -> bool {
        let now = self.moment;
        let ends = |v: &Voice| v.let_go == now && !v.gate && v.active && !v.fading;
        let sounds = |v: &Voice| v.gate && v.begun != now && !v.fading;
        // Where notes have ended now, those that go on belong to others.
        let chord = self.voices.iter().any(|v| v.let_go == now);
        let nearest = self.voices.iter().filter(|v| ends(v)).min_by_key(|v| v.key.abs_diff(key)).map(|v| v.key);
        let latest = self.voices.iter().filter(|v| sounds(v) && !chord).max_by_key(|v| v.stamp).map(|v| v.stamp);
        if nearest.is_none() && latest.is_none() {
            return false;
        }
        let legato = self.mode.legato;
        for (i, v) in self.voices.iter_mut().enumerate() {
            let mine = match nearest {
                Some(old) => ends(v) && v.key == old,
                None => sounds(v) && Some(v.stamp) == latest,
            };
            if mine {
                v.from = Some(v.key);
                v.bend(key, syllable);
                if legato && nearest.is_some() {
                    (v.velocity, v.trigger) = (vel, true);
                }
                (v.begun, v.stamp, v.silent) = (now, self.clock, 0);
                glide_to(v, key as f32, glide, self.sr);
                self.focus = i;
            }
        }
        self.uncross(glide);
        true
    }

    /// Of two strings that slide at the same time, the higher one stays the
    /// higher one, although the nearest key may have been the other's.
    fn uncross(&mut self, glide: f32) {
        while let Some((i, j)) = self.crossed() {
            let (a, b) = (self.voices[i], self.voices[j]);
            for (at, to) in [(i, b), (j, a)] {
                let v = &mut self.voices[at];
                (v.key, v.velocity, v.syllable, v.stamp) = (to.key, to.velocity, to.syllable, to.stamp);
                glide_to(v, to.key as f32, glide, self.sr);
            }
        }
    }

    /// The lower and the higher one of two strings that change places now.
    fn crossed(&self) -> Option<(usize, usize)> {
        let slid = |i: &usize| self.voices[*i].begun == self.moment && self.voices[*i].gate;
        (0..MAX_VOICES).filter(slid).find_map(|i| {
            let a = &self.voices[i];
            let above = |b: &Voice| a.from.zip(b.from).is_some_and(|(x, y)| x < y) && a.key > b.key;
            (0..MAX_VOICES).filter(slid).find(|j| above(&self.voices[*j])).map(|j| (i, j))
        })
    }

    /// Go on with the voices of the nearest key that was let go just now.
    fn take_over(&mut self, key: u8, vel: f32, syllable: u32, glide: f32) -> bool {
        let now = self.moment;
        let free = |v: &&Voice| v.let_go == now && !v.gate && v.active && !v.fading;
        let Some(old) = self.voices.iter().filter(free).min_by_key(|v| v.key.abs_diff(key)).map(|v| v.key) else {
            return false;
        };
        for (i, v) in self.voices.iter_mut().enumerate() {
            if v.key == old && free(&&*v) {
                *v = Voice {
                    key,
                    gate: true,
                    begun: now,
                    from: None,
                    velocity: vel,
                    trigger: true,
                    syllable: syllable as f32,
                    stamp: self.clock,
                    silent: 0,
                    carried: true,
                    ..*v
                };
                glide_to(v, key as f32, glide, self.sr);
                self.focus = i;
            }
        }
        true
    }

    /// Sleeping voice, else the one released longest ago, else the oldest.
    /// Voices of the current note (same stamp) are taken last.
    fn pick(&self, lanes: usize) -> usize {
        let now = self.clock;
        (0..lanes)
            .min_by_key(|&i| {
                let v = self.waiting[i].as_ref().unwrap_or(&self.voices[i]);
                let class = match (v.active, v.gate) {
                    (false, _) => 0u8,
                    (true, false) => 1,
                    (true, true) if v.stamp != now => 2,
                    _ => 3,
                };
                (class, if v.active { v.stamp } else { i as u64 })
            })
            .unwrap_or(0)
    }

    fn hold(&mut self, key: u8) {
        self.unhold(key);
        if self.held_len == HELD {
            self.held.copy_within(1.., 0);
            self.held_len -= 1;
        }
        self.held[self.held_len] = key;
        self.held_len += 1;
    }

    fn unhold(&mut self, key: u8) {
        if let Some(i) = self.held[..self.held_len].iter().position(|k| *k == key) {
            self.held.copy_within(i + 1..self.held_len, i);
            self.held_len -= 1;
        }
    }

    fn note_off(&mut self, key: u8) {
        self.clock += 1;
        self.unhold(key);
        if self.mode.voices <= 1 && self.held_len > 0 {
            let prev = self.held[self.held_len - 1];
            if self.voices[0].gate && self.voices[0].key == key {
                self.last_pitch = Some(prev as f32);
                for v in self.voices.iter_mut().filter(|v| v.gate) {
                    v.remember(self.moment);
                    v.key = prev;
                    // A singer moves on to the lower note, and doesn't sing
                    // the word of the upper one again.
                    v.trigger |= !self.mode.legato && v.syllable == 0.0;
                    glide_to(v, prev as f32, self.mode.glide, self.sr);
                }
            }
            return;
        }
        for v in self.voices.iter_mut().chain(self.waiting.iter_mut().flatten()) {
            if v.gate && v.key == key {
                v.remember(self.moment);
                v.gate = false;
                v.stamp = self.clock;
            }
        }
    }

    /// Fill the program's voice registers for frames `from..to` with the
    /// current state of every active voice.
    pub(crate) fn fill(&mut self, p: &mut Program, from: usize, to: usize) {
        if from >= to {
            return;
        }
        self.moment += 1;
        let lanes = self.mode.lanes().min(p.voices);
        let r = p.voice_regs;
        let bend_step = (self.hand(Hand::Bend) - self.bend) * ((to - from) as f32 / (0.01 * self.sr)).min(1.0)
            / (to - from) as f32;
        let pressure = self.hand(Hand::Pressure);
        for i in 0..lanes {
            let v = &mut self.voices[i];
            if !v.active {
                continue;
            }
            // A voice that starts mid-block was silent before that.
            let fresh = v.trigger && from > 0;
            let whole = from == 0 && to == BLOCK;
            let mut put = |reg: Option<u32>, x: f32| {
                if let Some(reg) = reg.map(|r| r + i as u32) {
                    if whole { p.set(reg, x) } else { p.reg_mut(reg)[from..to].fill(x) }
                }
            };
            put(r.gate, v.gate as u8 as f32);
            put(r.velocity, v.velocity);
            put(r.trigger, 0.0);
            put(r.random, v.random);
            put(r.unison, v.spread);
            put(r.pressure, pressure);
            put(r.syllable, v.syllable);
            if let Some(reg) = r.trigger
                && v.trigger
            {
                p.reg_mut(reg + i as u32)[from] = 1.0;
            }
            let (to_go, rate) = (v.target - v.pitch, v.rate);
            if let Some(reg) = r.note
                && whole
                && v.rate == 0.0
                && bend_step == 0.0
            {
                p.set(reg + i as u32, v.pitch + v.detune + self.bend);
            } else if let Some(reg) = r.note {
                let (mut pitch, mut bend) = (v.pitch, self.bend);
                for x in &mut p.reg_mut(reg + i as u32)[from..to] {
                    if v.rate != 0.0 {
                        pitch += v.rate;
                        if (v.rate > 0.0) == (pitch >= v.target) {
                            pitch = v.target;
                            v.rate = 0.0;
                        }
                    }
                    bend += bend_step;
                    *x = pitch + v.detune + bend;
                }
                v.pitch = pitch;
            } else {
                v.pitch = v.target;
            }
            if let Some(reg) = r.slide {
                // Runs beside the pitch: both add up to the goal.
                // A string that wasn't sounding has nowhere to come from.
                let mut left = if v.carried { to_go } else { 0.0 };
                for x in &mut p.reg_mut(reg + i as u32)[from..to] {
                    left = if left.abs() <= rate.abs() { 0.0 } else { left - rate };
                    *x = left;
                }
            }
            if fresh && !p.lanes.list[..p.lanes.count].contains(&(i as u8)) {
                for reg in [r.gate, r.trigger].into_iter().flatten() {
                    p.reg_mut(reg + i as u32)[..from].fill(0.0);
                }
                for reg in [r.note, r.velocity, r.random, r.unison, r.pressure, r.syllable, r.slide].into_iter().flatten() {
                    let block = p.reg_mut(reg + i as u32);
                    let x = block[from];
                    block[..from].fill(x);
                }
                p.lanes.fade[i] = (1.0, 1.0);
                p.lanes.list[p.lanes.count] = i as u8;
                p.lanes.count += 1;
            }
            v.trigger = false;
        }
        self.bend += bend_step * (to - from) as f32;
    }

    /// Tell the program which lanes to compute this block.
    pub(crate) fn begin(&mut self, lanes: &mut Lanes, max: usize, n: usize) {
        lanes.count = 0;
        let step = n as f32 / (CHOKE_SECONDS * self.sr);
        for (i, v) in self.voices.iter_mut().enumerate().take(max) {
            if !v.active {
                continue;
            }
            let g0 = v.fade;
            if v.fading {
                let step = if self.waiting[i].is_some() { n as f32 / STEAL_FRAMES } else { step };
                v.fade = (v.fade - step).max(0.0);
            } else if v.fade < 1.0 {
                v.fade = (v.fade + n as f32 / STEAL_FRAMES).min(1.0);
            }
            lanes.fade[i] = (g0, v.fade);
            lanes.list[lanes.count] = i as u8;
            lanes.count += 1;
        }
    }

    /// Put voices that have rung out to sleep.
    /// `pause`: they may be silent for so long and go on after that.
    pub(crate) fn end(&mut self, lanes: &Lanes, pause: f32, n: usize) {
        let limit = (SILENT_SECONDS.max(pause + 0.1) * self.sr) as u32;
        for &l in &lanes.list[..lanes.count] {
            let v = &mut self.voices[l as usize];
            if v.fading && v.fade <= 0.0 {
                match self.waiting[l as usize].take() {
                    Some(next) => *v = Voice { fade: 0.0, ..next },
                    None => v.active = false,
                }
                continue;
            }
            if v.gate || lanes.peak[l as usize] > SILENCE {
                v.silent = 0;
            } else {
                v.silent += n as u32;
                v.active = v.silent < limit;
            }
        }
    }
}

impl Voice {
    /// Its note ends now. Of several that do, the first was the one heard.
    fn remember(&mut self, now: u64) {
        if self.let_go != now {
            (self.let_go, self.before) = (now, (self.pitch, self.trigger));
        }
    }

    /// Go on as another note, without being struck.
    fn bend(&mut self, key: u8, syllable: u32) {
        (self.key, self.gate, self.syllable, self.carried) = (key, true, syllable as f32, true);
    }
}

fn glide_to(v: &mut Voice, target: f32, seconds: f32, sr: f32) {
    v.target = target;
    let samples = seconds * sr;
    if samples < 1.0 || v.pitch == target {
        v.pitch = target;
        v.rate = 0.0;
    } else {
        v.rate = (target - v.pitch) / samples;
    }
}

const _: () = assert!(MAX_VOICES <= u8::MAX as usize && BLOCK <= 1024);
