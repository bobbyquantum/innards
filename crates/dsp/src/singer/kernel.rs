//! The `singer` kernel: reads notes and syllable numbers, decides when each
//! sound starts, and runs glottis and vocal tract.
//!
//! Timing. Singers put the *vowel* on the beat, so consonants belong before
//! the note. Live (mode 0) that is impossible: onsets are kept short and
//! start with the note. With look-ahead (mode 1) the kernel delays itself by
//! [`LOOK_AHEAD`], reports it as latency, and uses the time to sing codas and
//! onsets ahead of the beat like a person would.

use crate::kernel::{BLOCK, Kernel, KernelDef, MakeCtx, Rng, port};
use crate::math::{clean, db_to_gain, exp2, log2, note_to_hz, sin2pi, smooth_coef};

use super::glottis::{Glottis, LEVELS, Tone};
use super::lines::Idea;
use super::perform::{Performer, View};
use super::phone::Phone;
use super::score::{Plan, Seg, Tracks, held, par::*};
use super::table;
use super::text::Syllable;
use super::ways::{Acting, Spot, Way};
use super::tract::{FORMANTS, Rate, Shape, Tract, ring_db, ring_gain, tube_gain};

/// Seconds of latency in mode 1.
pub const LOOK_AHEAD: f32 = 0.24;

pub const DEF: KernelDef = KernelDef {
    kind: "singer",
    title: "Singer",
    group: "voice",
    doc: "A synthetic singer: English syllables on notes. `syllable` takes a number from the lyric table; \
          0 means no lyric, then `mouth` picks the vowel. Mode 0 plays live; mode 1 looks 0.24 s ahead (compensated latency) so that vowels \
          land exactly on the beat, with consonants before it. Hold the gate and re-trigger for legato.",
    inputs: &[
        port("note", 60.0, 36.0, 84.0, "MIDI note, may glide"),
        port("gate", 0.0, 0.0, 1.0, "sing while high; the last consonants follow its end"),
        port("trig", 0.0, 0.0, 1.0, "starts a syllable; while the gate is high, legato"),
        port("velocity", 0.8, 0.0, 1.0, "loudness, and with it effort"),
        port("syllable", 0.0, 0.0, super::lines::LARGEST as f32, "number of the syllable in the lyric table"),
        port("breath", 0.2, 0.0, 1.0, "air in the voice: 0 clear, 1 almost a whisper"),
        port("vibrato", 0.3, 0.0, 2.0, "vibrato depth in semitones"),
        port("vibrato rate", 5.6, 0.1, 9.0, "Hz"),
        port("vibrato delay", 0.35, 0.0, 2.0, "seconds of straight tone before vibrato grows"),
        port("tension", 0.45, 0.0, 1.0, "effort of the voice: 0 soft and round, 1 pressed belting"),
        port("gender", 0.0, -1.0, 1.0, "size of the singer: −1 bass, −0.5 man, 0.5 woman, 1 child"),
        port("brightness", 0.0, -1.0, 1.0, "tilt of the highs"),
        port("growl", 0.0, 0.0, 1.0, "rasp: irregular, rough voice"),
        port("consonants", 1.0, 0.5, 2.0, "speed of consonants"),
        port("drift", 0.35, 0.0, 1.0, "human imprecision: wandering pitch, level and voice size; 0 is a machine"),
        port("ring", 0.3, 0.0, 1.0, "singer's formant: gathers F3–F5 so the voice carries over a band"),
        port("scoop", 0.35, 0.0, 1.0, "slides into notes, overshoot on jumps; 0 for hard-tuned vocals"),
        port("mouth", 3.0, 0.0, 5.0, "vowel of notes without a lyric: 0 mm, 1 ooh, 2 oh, 3 ah, 4 eh, 5 ee; moves smoothly in between"),
        port("phrasing", 0.0, 0.0, 1.0, "what a singer does unasked: lines that swell and sink, small words in passing, held notes that open up and let go; 0 sings what is written"),
        port("attack", 0.0, 0.0, 1.0, "how firmly the cords set off words that begin with a vowel"),
        port("register", 0.0, 0.0, 1.0, "how much the voice lightens into the head above its bridge; 0 keeps the chest all the way up"),
        port("breaths", 0.0, 0.0, 1.0, "breath drawn before a line, where there is time for it; mode 1 only"),
        port("other", 0.0, 0.0, 1.0, "somebody else of the same kind: other mouth, other habits. A different one for every lane and seed"),
    ],
    outputs: &["out", "pitch"],
    telemetry: "0 phone index, 1 sung MIDI note, 2–6 F1–F5 in Hz, 7 voicing, 8 breath noise, 9 hiss, \
                10 stage (0 silent, 1 onset, 2 vowel, 3 ending)",
    make: |c, cfg| Box::new(Singer::new(c, cfg.mode == 1)),
};

/// Input order of the port table.
pub(super) mod inp {
    pub const NOTE: usize = 0;
    pub const GATE: usize = 1;
    pub const TRIG: usize = 2;
    pub const VEL: usize = 3;
    pub const SYLLABLE: usize = 4;
    pub const AIR: usize = 5;
    pub const VIB: usize = 6;
    pub const VIB_RATE: usize = 7;
    pub const VIB_DELAY: usize = 8;
    pub const TENSION: usize = 9;
    pub const GENDER: usize = 10;
    pub const BRIGHT: usize = 11;
    pub const GROWL: usize = 12;
    pub const SPEED: usize = 13;
    pub const DRIFT: usize = 14;
    pub const RING: usize = 15;
    pub const SCOOP: usize = 16;
    pub const MOUTH: usize = 17;
    pub const PHRASING: usize = 18;
    pub const ATTACK: usize = 19;
    pub const REGISTER: usize = 20;
    pub const BREATHS: usize = 21;
    pub const OTHER: usize = 22;
    pub const COUNT: usize = 23;
}

/// Input values at one control tick.
pub(super) type Ctl = [f32; inp::COUNT];

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    On,
    Off,
}

#[derive(Clone, Copy)]
struct Event {
    /// Control tick at which it takes effect.
    at: i64,
    what: What,
    syllable: &'static Syllable,
    /// No lyric: the vowel follows the `mouth` port.
    free: bool,
    note: f32,
    vel: f32,
    /// What was planned for it, if its line was known beforehand.
    idea: Option<Idea>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    Silent,
    Onset,
    Vowel,
    Coda,
}

/// The stations of the `mouth` port. `open` because an "oh" that lasts must
/// not close towards its end.
static MOUTHS: [Syllable; 6] = {
    const fn hold(vowel: Phone) -> Syllable {
        Syllable { vowel, open: true, ..Syllable::AH }
    }
    [hold(Phone::M), hold(Phone::UW), hold(Phone::OW), Syllable::AH, hold(Phone::EH), hold(Phone::IY)]
};

fn station(mouth: f32) -> &'static Syllable {
    &MOUTHS[(mouth.round() as usize).min(MOUTHS.len() - 1)]
}

/// Targets of a vowel between two stations.
fn between(mouth: f32) -> super::score::Target {
    let i = (mouth as usize).min(MOUTHS.len() - 2);
    let t = mouth - i as f32;
    let (a, b) = (held(&MOUTHS[i]), held(&MOUTHS[i + 1]));
    std::array::from_fn(|k| a[k] + t * (b[k] - a[k]))
}

/// Pending notes; more than fit in the look-ahead are dropped.
struct Queue {
    e: [Event; 32],
    n: usize,
}

impl Queue {
    fn push(&mut self, e: Event) {
        if self.n < self.e.len() {
            self.e[self.n] = e;
            self.n += 1;
        }
    }
    fn pop(&mut self) {
        if self.n > 0 {
            self.e.copy_within(1..self.n, 0);
            self.n -= 1;
        }
    }
    fn get(&self, i: usize) -> Option<Event> {
        self.e[..self.n].get(i).copied()
    }
}

/// Slowly wandering value: smoothed noise with about unit size.
#[derive(Clone, Copy, Default)]
struct Wander {
    a: f32,
    b: f32,
}

impl Wander {
    fn step(&mut self, rng: &mut Rng, hz: f32, dt: f32) -> f32 {
        let k = (std::f32::consts::TAU * hz * dt).min(1.0);
        self.a += k * (rng.bipolar() / k.sqrt() - self.a);
        self.b += k * (self.a - self.b);
        self.b * 1.7
    }
}

/// Values ramped linearly between control ticks.
#[derive(Clone, Copy, Default)]
pub(super) struct Ramp {
    pub now: f32,
    inc: f32,
}

impl Ramp {
    pub fn at(now: f32) -> Self {
        Self { now, inc: 0.0 }
    }
    pub fn to(&mut self, v: f32, n: f32) {
        self.inc = (v - self.now) / n;
    }
    #[inline]
    pub fn next(&mut self) -> f32 {
        self.now += self.inc;
        self.now
    }
}

/// Ways in which one person differs from the next: three formants, the rest
/// of the throat, cords, vibrato speed, depth and patience, tuning, size.
const TRAITS: usize = 10;
mod who {
    pub const FORMANT: usize = 0;
    pub const THROAT: usize = 3;
    pub const CORDS: usize = 4;
    pub const VIB_RATE: usize = 5;
    pub const VIB_DEPTH: usize = 6;
    pub const VIB_DELAY: usize = 7;
    pub const TUNING: usize = 8;
    pub const SIZE: usize = 9;
}

/// Seconds a mouth that has gone silent is still computed.
const RING_OUT: f32 = 0.05;

/// Most host samples in one control tick (at 192 kHz and beyond).
pub(super) const MOST: usize = 64;

/// Level of the cords for a full, even voice.
pub(super) const FULL: f32 = 0.108;

/// What the performer wants from cords and mouth at one control tick, for
/// those who bring their own.
#[derive(Clone, Copy, Default)]
pub(super) struct Wish {
    /// 1 is a full voice.
    pub voice: f32,
    /// Air for h and after voiceless stops, on the same scale.
    pub breath: f32,
    pub shut: f32,
    pub nose: f32,
    /// Shape of the pulses as the glottis counts it, without breathiness.
    pub rd: f32,
    /// log2 Hz of F1–F3 as the words want them.
    pub formants: [f32; 3],
    /// Slow, uneven swings of the cords, 0..1.
    pub creak: f32,
}

pub(super) struct Singer {
    seed: u64,
    host_sr: f32,
    /// Internal rate.
    sr: f32,
    /// Host samples per control tick, internal samples, and seconds.
    pub(super) every: usize,
    pub(super) inner: usize,
    dt: f32,
    /// This tick's sound, and how much of it has been handed out.
    pub(super) ready: [[f32; MOST]; 2],
    pub(super) used: usize,
    pub(super) rate: Rate,
    look: usize,
    lead: usize,
    ring: Vec<Ctl>,
    tick: i64,
    /// When the first note after a silence was struck.
    phrase: i64,
    was_gated: bool,
    rose: bool,
    fell: bool,

    queue: Queue,
    plan: Plan,
    next: Plan,
    /// Cached length of what must be sung before the first queued note.
    need: Option<f32>,
    at: usize,
    left: f32,
    stage: Stage,
    syl: &'static Syllable,
    vowel_since: i64,
    free: bool,
    /// Where the mouth of a free vowel is heading.
    mouth: f32,
    vel: f32,
    /// Sing this instead of the note port until the given tick.
    pinned: (f32, i64),

    tracks: Tracks,
    pub(super) rng: Rng,
    size: f32,
    pitch: f32,
    pitch_speed: f32,
    vib_phase: f32,
    vib_age: f32,
    vib_fade: f32,
    wander: [Wander; 6],
    level: f32,
    level_wait: usize,
    held: super::score::Target,
    effort: f32,
    /// The `gender` input, gliding.
    body: f32,
    pub(super) sung: f32,
    formants: [f32; FORMANTS],
    /// The mouth never stands quite still either: log2 of F1 and F2.
    sway: [f32; 2],
    performer: Performer,
    acting: Acting,
    /// Fixed part of this singer's lateness, 0..1.
    lag: f32,
    swell: f32,
    /// What sets this person apart from others of the same kind, −1..1.
    person: [f32; TRAITS],
    /// Seconds of silence so far, and whether a breath was drawn in it.
    pause: f32,
    inhaled: bool,
    /// How much of the voice is in the head, 0..1.
    head: f32,
    /// Creak that comes in as the last sound of a line dies.
    tired: f32,
    /// Seconds since the last sound was let go.
    quiet: f32,
    /// Starts out of silence in this step.
    sets_in: bool,
    /// Nothing follows what is being let go.
    ends: bool,

    glottis: &'static Glottis,
    tone: Tone,
    phase: f32,
    odd: bool,
    cycle_amp: f32,
    cycle_rate: f32,
    jitter: f32,
    shimmer: f32,
    growl: f32,
    inc: Ramp,
    note_out: Ramp,
    voice: Ramp,
    air: Ramp,
    breath: Ramp,
    pub(super) hiss: Ramp,
    shut: Ramp,
    low: [f32; 2],
    low_k: f32,
    air_low: f32,
    air_k: f32,
    pub(super) noise_gain: f32,
    pub(super) tract: Tract,
    shelf: f32,
    shelf_k: f32,
    shelf_gain: Ramp,
    dc: [f32; 2],
    dc_k: f32,
    pub(super) wish: Wish,
}

impl Singer {
    pub(super) fn new(c: &MakeCtx, ahead: bool) -> Self {
        let sr = c.sample_rate.clamp(8000.0, 384_000.0);
        let dt = Self::every(sr) as f32 / sr;
        let look = if ahead { (LOOK_AHEAD / dt).round() as usize } else { 0 };
        let seed = c.seed ^ (c.lane as u64 + 1).wrapping_mul(0x51_7cc1_b727_220a);
        Self::build(seed, sr, vec![[0.0; inp::COUNT]; look + 1])
    }

    /// Samples per control step, about 6000 steps a second.
    fn every(sr: f32) -> usize {
        4 * ((sr / 24_000.0).round() as usize).max(1)
    }

    /// Does not allocate: `ring` has one entry per look-ahead step plus one.
    fn build(seed: u64, host_sr: f32, ring: Vec<Ctl>) -> Self {
        let every = Self::every(host_sr);
        let dt = every as f32 / host_sr;
        let look = ring.len() - 1;
        let rate = Rate::new(host_sr);
        let inner = every * rate.per4 / 4;
        let sr = inner as f32 / dt;
        let mut s = Self {
            seed,
            host_sr,
            sr,
            every,
            inner,
            dt,
            ready: [[0.0; MOST]; 2],
            used: every,
            rate,
            look,
            lead: if look > 0 { (0.045 / dt) as usize } else { 0 },
            ring,
            tick: 0,
            phrase: 0,
            was_gated: false,
            rose: false,
            fell: false,
            queue: Queue {
                e: [Event {
                    at: 0,
                    what: What::Off,
                    syllable: table::get(0),
                    free: true,
                    note: 60.0,
                    vel: 0.0,
                    idea: None,
                }; 32],
                n: 0,
            },
            plan: Plan::new(),
            next: Plan::new(),
            need: None,
            at: 0,
            left: 0.0,
            stage: Stage::Silent,
            syl: table::get(0),
            vowel_since: 0,
            free: true,
            mouth: 3.0,
            vel: 0.8,
            pinned: (60.0, 0),
            tracks: Tracks::new(),
            rng: Rng::new(seed),
            size: 0.0,
            pitch: 60.0,
            pitch_speed: 0.0,
            vib_phase: 0.0,
            vib_age: 0.0,
            vib_fade: 0.0,
            wander: [Wander::default(); 6],
            level: 0.0,
            level_wait: 0,
            held: held(table::get(0)),
            effort: 0.5,
            body: 0.0,
            sung: 60.0,
            formants: [0.0; FORMANTS],
            sway: [0.0; 2],
            performer: Performer::new(),
            acting: Acting::default(),
            lag: 0.0,
            swell: 1.0,
            person: [0.0; TRAITS],
            pause: 1.0,
            inhaled: false,
            head: 0.0,
            tired: 0.0,
            quiet: 0.0,
            sets_in: true,
            ends: false,
            glottis: Glottis::shared(),
            tone: Tone::default(),
            phase: 0.0,
            odd: false,
            cycle_amp: 1.0,
            cycle_rate: 1.0,
            jitter: 0.0,
            shimmer: 0.0,
            growl: 0.0,
            inc: Ramp::default(),
            note_out: Ramp {
                now: 60.0,
                inc: 0.0,
            },
            voice: Ramp::default(),
            air: Ramp::default(),
            breath: Ramp::default(),
            hiss: Ramp::default(),
            shut: Ramp::default(),
            low: [0.0; 2],
            low_k: smooth_coef(1.0 / (std::f32::consts::TAU * 330.0), sr),
            air_low: 0.0,
            air_k: smooth_coef(1.0 / (std::f32::consts::TAU * 900.0), sr),
            // Same noise power per Hz at every internal rate.
            noise_gain: (sr / 48_000.0).sqrt(),
            tract: Tract::new(sr),
            shelf: 0.0,
            shelf_k: smooth_coef(1.0 / (std::f32::consts::TAU * 3200.0), sr),
            shelf_gain: Ramp::default(),
            dc: [0.0; 2],
            dc_k: 1.0 - smooth_coef(1.0 / (std::f32::consts::TAU * 45.0), sr),
            wish: Wish::default(),
        };
        s.restart();
        s
    }

    /// State that depends on the random seed.
    fn restart(&mut self) {
        self.rng = Rng::new(self.seed);
        self.size = self.rng.bipolar();
        self.lag = self.rng.unit();
        self.vib_phase = self.rng.unit();
        self.phase = self.rng.unit();
        self.person = std::array::from_fn(|_| self.rng.bipolar());
        for r in &mut self.ring {
            *r = [0.0; inp::COUNT];
            for (v, p) in r.iter_mut().zip(DEF.inputs) {
                *v = p.default;
            }
        }
    }

    /// Collect gate and trigger edges between control ticks.
    pub(super) fn listen(&mut self, gate: f32, trig: f32) {
        let g = gate > 0.5;
        if g && (trig > 0.5 || !self.was_gated) {
            self.rose = true;
            self.fell = false;
        }
        if !g && self.was_gated {
            self.fell = true;
        }
        self.was_gated = g;
    }

    /// One control tick. False while there is nothing to be heard.
    pub(super) fn control(&mut self, input: Ctl) -> bool {
        self.tick += 1;
        let n = self.ring.len();
        let was = self.ring[(self.tick as usize - 1) % n];
        self.ring[self.tick as usize % n] = input;
        // Singers in a choir are never together to the millisecond.
        let loose = (input[inp::DRIFT] - 0.5).max(0.0) * 0.07;
        let late = loose * (0.6 * self.lag + 0.4 * self.rng.unit());
        let at = self.tick + self.look as i64 + (late / self.dt) as i64;
        let number = input[inp::SYLLABLE] as u32;
        let free = table::bare(number) == 0;
        let syllable = if free { station(input[inp::MOUTH]) } else { table::get(number) };
        // A new lyric under a held note counts as a new note.
        let changed = self.was_gated && table::bare(number) != table::bare(was[inp::SYLLABLE] as u32) && self.tick > 1;
        let idea = Idea::of(number);
        let e = Event {
            at,
            what: What::On,
            syllable,
            free,
            note: input[inp::NOTE],
            vel: input[inp::VEL],
            idea,
        };
        if self.rose || changed {
            // On purpose a little off the beat, if it can be seen coming.
            let off = idea.filter(|_| self.look > 0).map_or(0.0, |i| i.late() * input[inp::PHRASING]);
            let e = Event { at: at + (off / self.dt) as i64, ..e };
            if self.stage == Stage::Silent && self.queue.n == 0 {
                self.phrase = self.tick;
            }
            self.queue.push(e);
        }
        if self.fell {
            self.queue.push(Event { what: What::Off, ..e });
        }
        (self.rose, self.fell) = (false, false);

        // The oldest entry is the present, `lead` entries later the pitch.
        // What the inputs did before a phrase is of no interest: a host may
        // have let this voice sleep, or used it for something else.
        let seen = |ticks_ago: usize| {
            let at = (self.tick - ticks_ago as i64).max(self.phrase).max(0);
            &self.ring[at as usize % n]
        };
        let mut now = *seen(self.look);
        let soon = seen(self.look - self.lead.min(self.look))[inp::NOTE];
        let later = seen(self.look - (3 * self.lead).min(self.look))[inp::NOTE];
        // Nobody changes size at once; the tract would ring.
        let k = if self.stage == Stage::Silent { 1.0 } else { smooth_coef(0.04, 1.0 / self.dt) };
        self.body += k * (now[inp::GENDER] - self.body);
        now[inp::GENDER] = self.body;
        let other = now[inp::OTHER];
        if other > 0.0 {
            let is = |k: usize, by: f32| 1.0 + other * by * self.person[k];
            now[inp::GENDER] += 0.2 * other * self.person[who::SIZE];
            now[inp::VIB_RATE] *= is(who::VIB_RATE, 0.09);
            now[inp::VIB] *= is(who::VIB_DEPTH, 0.5);
            now[inp::VIB_DELAY] *= is(who::VIB_DELAY, 0.5);
        }
        if self.stage == Stage::Silent {
            self.pause += self.dt;
        } else if !self.inhaling() {
            (self.pause, self.inhaled) = (0.0, false);
        }
        self.schedule(&now);
        self.advance();
        self.shape_mouth(now[inp::MOUTH]);
        self.tracks.step(self.dt);
        let awake = !self.resting();
        if awake {
            self.sing(&now, soon, later);
        }
        awake
    }

    /// Between phrases, once the last sound has rung out, there is nothing
    /// to compute.
    fn resting(&mut self) -> bool {
        if self.stage != Stage::Silent || !self.tracks.silent() {
            self.quiet = 0.0;
            return false;
        }
        let audible = self.quiet <= RING_OUT || self.ready[0][..self.every].iter().any(|x| x.abs() > 1e-6);
        if audible {
            self.quiet += self.dt;
        } else {
            self.tract.clear();
            (self.low, self.dc, self.shelf) = ([0.0; 2], [0.0; 2], 0.0);
        }
        !audible
    }

    /// Decide whether it is time to begin the next queued event.
    fn schedule(&mut self, c: &Ctl) {
        for _ in 0..4 {
            let Some(e) = self.queue.get(0) else {
                return;
            };
            let done = match e.what {
                What::Off => self.try_off(e, c),
                What::On => self.try_on(e, c),
            };
            if !done {
                return;
            }
            self.queue.pop();
            self.need = None;
        }
    }

    /// Whether what sounds right now is a breath in.
    fn inhaling(&self) -> bool {
        self.stage == Stage::Coda && self.plan.get(0).is_some_and(|s| s.phone == Phone::BR)
    }

    fn secs(&self, ticks: i64) -> f32 {
        ticks as f32 * self.dt
    }

    /// Earliest moment the current vowel may end, given when it should.
    fn fair(&self, due: i64) -> f32 {
        // A vowel gets at least a third of its note.
        self.secs(self.vowel_since - self.tick) + 0.35 * self.secs(due - self.vowel_since).max(0.06)
    }

    fn try_off(&mut self, e: Event, c: &Ctl) -> bool {
        match self.stage {
            Stage::Silent | Stage::Coda => return self.tick >= e.at,
            Stage::Onset => return false,
            Stage::Vowel => {}
        }
        let speed = c[inp::SPEED];
        let after = self.queue.get(1).filter(|n| n.what == What::On);
        let own = *self.need.get_or_insert_with(|| {
            self.next.clear();
            self.next.coda(self.syl, None);
            self.next.lead() / speed
        });
        let mut wait = self.secs(e.at - self.tick);
        if self.look > 0 {
            wait -= (0.55 * own).min(0.13);
            if let Some(next) = after {
                self.next.clear();
                self.next.onset(next.syllable, None, 0.0);
                wait = wait.min(self.secs(next.at - self.tick) - self.next.lead() / speed - own);
            }
        }
        if wait.max(self.fair(e.at)) > 0.0 {
            return false;
        }
        self.plan.clear();
        self.plan.coda(self.syl, None);
        self.plan.stretch(1.0 / speed);
        // The end of a line that was not pressed may well creak.
        let soft = (0.75 - self.effort).max(0.0) * c[inp::PHRASING];
        self.tired = if after.is_none() { 1.6 * soft * self.rng.unit() } else { 0.0 };
        self.ends = after.is_none();
        self.begin(Stage::Coda);
        true
    }

    fn try_on(&mut self, e: Event, c: &Ctl) -> bool {
        let wait = self.secs(e.at - self.tick);
        let sounding = matches!(self.stage, Stage::Vowel | Stage::Onset);
        if e.syllable.tie && sounding && e.syllable.vowel == self.syl.vowel {
            if wait > 0.0 {
                return false;
            }
            self.acting.begin(self.syl.way, e.syllable.way, false);
            self.syl = e.syllable;
            self.vel = e.vel;
            self.vowel_since = self.tick;
            self.performer.syllable(e.syllable.stress, true, e.idea, &mut self.rng);
            return true;
        }
        // Finish what is being said first; `advance` hurries meanwhile.
        if self.stage == Stage::Onset || (self.stage == Stage::Coda && self.at < self.plan.tail) {
            return false;
        }
        let legato = self.stage == Stage::Vowel;
        if self.need.is_none() {
            self.compose(&e, legato, c[inp::ATTACK]);
            self.need = Some(self.next.lead() / c[inp::SPEED]);
        }
        let need = self.need.unwrap_or(0.0);
        let mut start = wait - need;
        if legato {
            start = start.max(self.fair(e.at));
        }
        if start > 0.0 {
            let room = start - 0.02;
            let first = self.stage == Stage::Silent && !self.inhaled && self.pause > 0.12;
            if first && c[inp::BREATHS] > 0.0 && room > 0.06 {
                self.inhaled = true;
                self.plan.clear();
                let deep = e.idea.map_or(1.0, |i| 1.0 + c[inp::PHRASING] * (i.breath() - 1.0));
                self.plan.inhale(e.syllable, room, c[inp::BREATHS] * deep);
                self.begin(Stage::Coda);
            }
            return false;
        }
        let fresh = self.stage == Stage::Silent || self.inhaling() || self.tracks.silent();
        self.compose(&e, legato, c[inp::ATTACK]);
        std::mem::swap(&mut self.plan, &mut self.next);
        let k = if self.look > 0 {
            (wait / need.max(1e-3)).clamp(0.45, 1.0)
        } else {
            // Live, the vowel is late by the length of the consonants.
            (0.15 / need.max(1e-3)).clamp(0.45, 0.8)
        };
        self.plan.stretch(k / c[inp::SPEED]);
        if fresh {
            // Never quite the same way twice.
            let slip = 1.0 + 0.6 * c[inp::PHRASING] * self.rng.bipolar();
            self.pitch = e.note - 1.1 * c[inp::SCOOP] * slip;
            self.performer.breathe(e.note);
            self.pitch_speed = 0.0;
            self.vib_age = 0.0;
            self.vib_fade = 0.0;
            self.sets_in = true;
        } else {
            self.vib_age = self.vib_age.min(0.5 * c[inp::VIB_DELAY]);
        }
        if !legato {
            self.pinned = (e.note, e.at);
        }
        self.acting.begin(self.syl.way, e.syllable.way, fresh);
        self.syl = e.syllable;
        self.free = e.free;
        self.mouth = MOUTHS.iter().position(|m| m == e.syllable).unwrap_or(3) as f32;
        self.held = held(e.syllable);
        self.vel = e.vel;
        self.performer.syllable(e.syllable.stress, false, e.idea, &mut self.rng);
        self.begin(Stage::Onset);
        true
    }

    /// Let a held vowel without a lyric follow the `mouth` port.
    fn shape_mouth(&mut self, mouth: f32) {
        let due = self.tick % 16 == 0 && self.free && self.stage == Stage::Vowel;
        if !due || (mouth - self.mouth).abs() < 0.004 {
            return;
        }
        self.mouth = mouth;
        self.syl = station(mouth);
        self.held = between(mouth);
        self.tracks.aim(&Seg {
            phone: self.syl.vowel,
            dur: f32::INFINITY,
            move_: [0.07, 0.07, -1.0, 0.07],
            to: self.held,
            fixed: true,
        });
    }

    /// Put what must be sung to get to a new note into `next`.
    fn compose(&mut self, e: &Event, legato: bool, attack: f32) {
        self.next.clear();
        let mut prev = None;
        if legato {
            let first = e.syllable.onset.first().copied().unwrap_or(e.syllable.vowel);
            self.next.coda(self.syl, Some(first));
            prev = self.syl.coda.last().copied().or(Some(self.syl.vowel));
        }
        self.next.onset(e.syllable, prev, attack);
    }

    fn begin(&mut self, stage: Stage) {
        self.stage = stage;
        self.at = 0;
        if let Some(s) = self.plan.get(0) {
            self.left = s.dur;
            self.tracks.aim(s);
        }
        self.arrive();
    }

    /// Notice when the vowel or the end is reached.
    fn arrive(&mut self) {
        if self.stage == Stage::Onset && self.plan.hold.is_some_and(|h| self.at >= h) {
            self.stage = Stage::Vowel;
            self.vowel_since = self.tick;
        }
        if self.stage == Stage::Coda && self.at >= self.plan.len() {
            self.stage = Stage::Silent;
        }
    }

    fn advance(&mut self) {
        if self.stage == Stage::Silent {
            return;
        }
        // Someone is waiting for this to finish.
        let late = self.queue.get(0).is_some_and(|e| e.at <= self.tick);
        let hurry = if late && self.stage != Stage::Vowel { 1.7 } else { 1.0 };
        self.left -= self.dt * hurry;
        while self.left <= 0.0 && self.stage != Stage::Silent {
            self.at += 1;
            if let Some(s) = self.plan.get(self.at) {
                self.left += s.dur;
                self.tracks.aim(s);
            }
            self.arrive();
        }
    }

    /// Seconds until the voice falls silent, if that is in sight.
    fn ending(&self) -> Option<f32> {
        let off = self.queue.get(0).filter(|e| e.what == What::Off)?;
        let next = self.queue.get(1);
        next.is_none_or(|n| n.at > off.at + (0.05 / self.dt) as i64).then(|| self.secs(off.at - self.tick).max(0.0))
    }

    /// Everything that changes slowly: pitch, voice quality, formants.
    fn sing(&mut self, c: &Ctl, soon: f32, later: f32) {
        let dt = self.dt;
        // How far the last sound of a line has died away.
        let gone = if self.stage == Stage::Coda { (1.0 - self.tracks.get(VOICE)).clamp(0.0, 1.0) } else { 0.0 };
        let mut c = *c;
        let spot = Spot {
            vowel: matches!(self.stage, Stage::Vowel | Stage::Coda).then(|| self.secs(self.tick - self.vowel_since)),
            left: self.queue.get(0).filter(|_| self.stage == Stage::Vowel).map(|e| self.secs(e.at - self.tick).max(0.0)),
            gone,
        };
        // Whoever breathes in for a word doesn't act yet.
        let way = if self.inhaling() { Way::PLAIN } else { self.syl.way };
        let act = self.acting.step(way, spot, &mut c, dt);
        let c = &c;
        let drift = c[inp::DRIFT];
        let hum: [f32; 6] = {
            let rng = &mut self.rng;
            let hz = [1.1, 5.0, 0.7, 0.25, 1.7, 2.3];
            std::array::from_fn(|i| self.wander[i].step(rng, hz[i], dt))
        };
        self.sway = [0.05 * drift * hum[4], 0.035 * drift * hum[5]];
        let t = &self.tracks;
        let av = t.get(VOICE).max(0.0);

        let mut moment = self.performer.step(
            View {
                note: if self.tick < self.pinned.1 { self.pinned.0 } else { soon },
                later: if self.tick < self.pinned.1 { self.pinned.0 } else { later },
                end: self.ending(),
                singing: self.stage != Stage::Silent,
            },
            c[inp::PHRASING],
            dt,
        );
        moment.db += act.db;
        // Effort: loud singing is pressed and bright, soft singing breathy.
        let effort = (0.55 * self.vel + 0.75 * c[inp::TENSION] - 0.1 + 0.035 * moment.db).clamp(0.0, 1.0);
        let k = if self.sets_in { 1.0 } else { smooth_coef(0.03, 1.0 / dt) };
        self.effort += k * (effort - self.effort);

        // Pitch: a damped spring gives natural slides and overshoot.
        let note = if self.tick < self.pinned.1 { self.pinned.0 } else { soon } + moment.bend + act.bend;
        let scoop = c[inp::SCOOP];
        // People take 60 to 100 ms from note to note, machines nothing.
        let ease = 1.6 * c[inp::PHRASING] * (scoop * 3.0).min(1.0);
        let w = 38.0 * exp2(2.2 * (1.0 - scoop) - ease);
        let damp = 1.0 - 0.42 * scoop;
        let a = w * w * (note - self.pitch) - 2.0 * damp * w * self.pitch_speed;
        self.pitch_speed += a * dt;
        self.pitch += self.pitch_speed * dt;

        // Vibrato grows after a while, with a rate that is never quite even.
        if self.stage != Stage::Silent {
            self.vib_age += dt;
        }
        let open = self.vib_age > c[inp::VIB_DELAY] * moment.wait;
        self.vib_fade += smooth_coef(0.22, 1.0 / dt) * (open as u8 as f32 - self.vib_fade);
        self.vib_phase += c[inp::VIB_RATE] * moment.vibrato[1] * (1.0 + 0.08 * drift * hum[2]) * dt;
        self.vib_phase -= self.vib_phase.floor();
        let vib = c[inp::VIB] * moment.vibrato[0] * self.vib_fade * sin2pi(self.vib_phase) * (1.0 + 0.35 * drift * hum[3]);
        // The level goes with it.
        let pulse = (1.9 * vib).clamp(-1.2, 1.2);

        // Constrictions load the glottis and pull the pitch down a little.
        let dip = -0.35 * t.get(SHUT) - 0.12 * (t.get(HISS) > 0.05) as u8 as f32;
        let human = self.own(c, who::TUNING, 0.08) + drift * (0.24 * hum[0] + 0.05 * hum[1]);
        let creak = (t.get(CREAK) + gone * self.tired).clamp(0.0, 1.0);
        let fall = if self.ends { gone * c[inp::PHRASING] * scoop * 1.5 } else { 0.0 };
        self.sung = (self.pitch + vib + human + dip * (0.3 + 0.7 * scoop) - 3.0 * creak - fall).clamp(0.0, 125.0);
        // Above the bridge the cords lengthen and touch only lightly. Whoever
        // pushes takes the chest further up.
        let bridge = 63.5 + 4.2 * (c[inp::GENDER] + 0.5) + 4.0 * (self.effort - 0.5);
        let up = ((self.sung - bridge + 3.0) / 9.0).clamp(0.0, 1.0);
        self.head = (c[inp::REGISTER] * up * up * (3.0 - 2.0 * up)).max(act.head);
        let hz = note_to_hz(self.sung);
        let n = self.inner as f32;
        self.inc.to(hz / self.sr, n);
        self.note_out.to(self.sung, self.every as f32);

        // Voice quality.
        let breath = c[inp::AIR];
        // Women stay light when they get loud, men stay firm when they get soft.
        let light = ((c[inp::GENDER] + 0.3) / 0.6).clamp(0.0, 1.0);
        let firm = 1.35 + 0.75 * light - (0.90 + 0.20 * light) * self.effort;
        let rd = firm + 0.75 * breath + t.get(RD) * 0.8 + 0.08 * drift * hum[1] + 0.9 * self.head + self.own(c, who::CORDS, 0.3);
        self.tone = Glottis::tone(rd, hz, self.sr);
        self.jitter = 0.003 * drift + 0.035 * c[inp::GROWL] + 0.06 * creak;
        self.shimmer = 0.02 * drift + 0.12 * c[inp::GROWL] + 0.15 * creak;
        self.growl = c[inp::GROWL].max(creak);

        // Formants move slowly enough for every other step, but a voice that
        // sets in needs its own at once.
        let even = self.tick & 1 == 0;
        if even || self.sets_in {
            let shape = self.shape(c, hz);
            self.tract.set(&shape, if even { 2.0 * n } else { n });
            self.formants = shape.freq;
            self.even_out(&shape, c, hz);
            self.sets_in = false;
        }

        // Held notes bloom a little, then settle.
        let bloom = if self.stage == Stage::Vowel {
            let t = self.secs(self.tick - self.vowel_since);
            1.0 + 0.12 * (t * 4.0).min(1.0) - 0.10 * ((t - 0.7) * 0.6).clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.swell += smooth_coef(0.05, 1.0 / dt) * (bloom - self.swell);

        let loud = 0.10 + 0.90 * self.vel.powf(1.4);
        let t = &self.tracks;
        let gain = FULL * loud * self.swell * exp2(self.level) * db_to_gain(0.9 * drift * hum[3] + moment.db + pulse);
        // Pushing air costs a little voice.
        let voiced = 1.0 - 0.97 * act.whisper;
        let whisper = 0.32 * av * act.whisper;
        self.voice.to(av * gain * voiced * (1.0 - 0.35 * breath), n);
        self.breath.to(av * gain * (0.06 + 0.75 * breath * breath + 0.1 * breath) * 0.55, n);
        self.air.to((t.get(BREATH).max(0.0) + whisper) * gain, n);
        self.hiss.to(t.get(HISS).max(0.0) * 0.5 * (0.35 + 0.65 * loud), n);
        self.shut.to(t.get(SHUT).clamp(0.0, 1.0), n);
        let g = c[inp::GENDER] + 0.5 + 0.22 * drift * self.size;
        self.wish = Wish {
            voice: av * gain * voiced / FULL,
            breath: (t.get(BREATH).max(0.0) + whisper) * gain / FULL,
            shut: t.get(SHUT).clamp(0.0, 1.0),
            nose: t.get(NASAL),
            // Those who bring their own cords have no other rasp.
            creak: creak.max(0.6 * c[inp::GROWL] * (self.syl.way.has(Way::GROWL) as u8 as f32)),
            rd: rd - 0.75 * breath,
            formants: [
                open_up(t.get(F1) + g * t.get(R1), hz, g) + self.sway[0] + self.own(c, who::FORMANT, 0.08),
                t.get(F2) + g * t.get(R2) + self.sway[1] + self.own(c, who::FORMANT + 1, 0.06),
                t.get(F3) + g * t.get(R3) + self.own(c, who::FORMANT + 2, 0.06),
            ],
        };
        // More highs than the plain model help words to be understood; real
        // voices have them, too, and more of them the harder they push.
        let push = self.effort - 0.5;
        let bright = 4.0 + c[inp::BRIGHT] * 9.0 + 6.5 * push + light * (1.5 + 3.0 * push) - 2.0 * self.head;
        self.shelf_gain.to(db_to_gain(bright) - 1.0, n);
        if self.tick % 64 == 0 {
            self.tract.check();
        }
    }

    /// How far this person is from the average in trait `k`, at most `by`.
    fn own(&self, c: &Ctl, k: usize, by: f32) -> f32 {
        c[inp::OTHER] * by * self.person[k]
    }

    /// Formants of this moment for this singer.
    fn shape(&self, c: &Ctl, hz: f32) -> Shape {
        let t = &self.tracks;
        let g = c[inp::GENDER] + 0.5 + 0.22 * c[inp::DRIFT] * self.size;
        let l0 = log2(hz);
        // Formant tuning: sopranos open the mouth so that F1 stays above the
        // sung pitch.
        let above = |x: f32, floor: f32, width: f32| floor + width * log2(1.0 + exp2((x - floor) / width));
        let f1 = above(open_up(t.get(F1) + g * t.get(R1), hz, g) + self.sway[0] + self.own(c, who::FORMANT, 0.08), l0, 0.10);
        let f2 = above(t.get(F2) + g * t.get(R2) + self.sway[1] + self.own(c, who::FORMANT + 1, 0.06), f1 + 0.42, 0.08);
        let f3 = above(t.get(F3) + g * t.get(R3) + self.own(c, who::FORMANT + 2, 0.06), f2 + 0.18, 0.05);
        let size = exp2(0.225 * g);
        // Singer's formant: F3, F4 and F5 move together (mostly low voices).
        let ring = c[inp::RING] * 0.75 * t.get(VOICE).clamp(0.0, 1.0);
        let center = 2850.0 * exp2(0.17 * g);
        let third = exp2(f3);
        let fourth = (3400.0 * size * exp2(self.own(c, who::THROAT, 0.09))).max(third + 350.0);
        let fifth = (4350.0 * size).max(fourth + 500.0);
        let f3 = third + ring * 0.5 * (center - 260.0 - third).max(0.0);
        let f4 = (fourth + ring * (center + 180.0 - fourth)).max(f3 + 250.0);
        let f5 = fifth + ring * 0.8 * (center + 700.0 - fifth);
        let wide = 1.0 + 0.12 * g;
        let freq = [exp2(f1), exp2(f2), f3, f4, f5];
        let bw = [t.get(B1), t.get(B2), t.get(B3), 190.0, 260.0].map(|b| b * wide);
        Shape {
            freq,
            bw,
            size,
            nasal: t.get(NASAL),
            zero: [t.get(ZERO), t.get(DEPTH)],
            ring: [center, ring_db(c[inp::RING], self.effort, freq[1] / size) * t.get(VOICE).clamp(0.0, 1.0)],
            noise: [
                [t.get(N1) * (1.0 + 0.13 * g), t.get(N1 + 1), t.get(N1 + 2)],
                [t.get(N2) * (1.0 + 0.13 * g), t.get(N2 + 1), t.get(N2 + 2)],
            ],
            flat: t.get(FLAT),
        }
    }

    /// Estimate how loud the held vowel would come out at this pitch and
    /// follow it with a gain, so that no vowel or note sticks out.
    fn even_out(&mut self, s: &Shape, c: &Ctl, hz: f32) {
        self.level_wait = self.level_wait.wrapping_sub(1);
        if self.sets_in || self.level_wait.is_multiple_of(8) {
            let g = c[inp::GENDER] + 0.5;
            let l0 = log2(hz);
            let mut f = s.freq;
            for i in 0..3 {
                f[i] = exp2(self.held[F1 + i] + g * self.held[R1 + i]);
            }
            f[0] = exp2(open_up(log2(f[0]), hz, g));
            f[0] = f[0].max(exp2(l0 + 0.08));
            f[1] = f[1].max(f[0] * 1.35);
            let bw = [self.held[B1], self.held[B2], self.held[B3], s.bw[3], s.bw[4]];
            let src = self.glottis.levels(self.tone);
            let mut e = 1e-6;
            for h in 1..=LEVELS.min((4500.0 / hz) as usize).max(1) {
                let x = h as f32 * hz;
                // Roughly how the ear weighs it.
                let ear = x * x / (x * x + 2.2e4) * (1.0 + 1.2 * x * x / (x * x + 2.2e6));
                let a = src[h - 1];
                e += a * a * ear * tube_gain(x, &f, &bw, s.size) * ring_gain(x, s.ring).sqrt();
            }
            // Not all the way: some difference between vowels is natural.
            let want = -0.5 * 0.88 * log2(e);
            let k = if self.sets_in || (self.stage == Stage::Onset && self.tracks.silent()) { 1.0 } else { 16.0 * self.dt / 0.05 };
            self.level += k.min(1.0) * (want - self.level);
        }
    }

    #[inline]
    fn new_cycle(&mut self) {
        self.odd = !self.odd;
        let sub = if self.odd { self.growl * (0.42 + 0.2 * self.rng.bipolar()) } else { 0.0 };
        self.cycle_amp = (1.0 + self.shimmer * self.rng.bipolar() - sub).max(0.0);
        self.cycle_rate = 1.0 + self.jitter * self.rng.bipolar();
    }

    fn rest(&mut self) {
        self.ready = [[0.0; MOST], [self.sung; MOST]];
        self.note_out.now = self.sung;
    }

    /// One control tick of sound into `ready`.
    fn render(&mut self) {
        let mut raw = [0.0; MOST];
        for o in &mut raw[..self.inner] {
            self.phase += self.inc.next() * self.cycle_rate;
            if self.phase >= 1.0 {
                self.phase -= self.phase.floor();
                self.new_cycle();
            }
            let (e, open) = self.glottis.read(self.tone, self.phase);

            // Voice, through closed lips if need be.
            let voice = self.voice.next();
            let v = e * voice * self.cycle_amp;
            self.low[0] += self.low_k * (v - self.low[0]);
            self.low[1] += self.low_k * (self.low[0] - self.low[1]);
            let shut = self.shut.next();
            let v = v + shut * (self.low[1] - v);

            // Breath noise comes in puffs, one per glottal cycle.
            let n = self.rng.bipolar() * self.noise_gain;
            self.air_low += self.air_k * (n - self.air_low);
            let high = n - 0.8 * self.air_low;
            let puff = 0.15 + 1.1 * open * open;
            let air = high * (self.breath.next() * puff * (1.0 - shut) + self.air.next());

            let y = self.tract.voice(v + air, open);
            let hiss = self.hiss.next();
            // Voiced fricatives buzz: their noise is gated by the glottis.
            let buzz = (voice * 14.0).min(1.0);
            let z = if hiss > 1e-6 {
                let n = self.rng.bipolar() * self.noise_gain;
                self.tract.hiss(n * hiss * (1.0 - 0.75 * buzz * (1.0 - open)))
            } else {
                self.tract.hiss(0.0)
            };

            self.shelf += self.shelf_k * (y - self.shelf);
            let y = y + (y - self.shelf) * self.shelf_gain.next() + z;
            // DC and rumble blocker.
            let hp = y - self.dc[0] + self.dc_k * self.dc[1];
            self.dc = [y, clean(hp)];
            *o = self.dc[1];
        }
        let [sound, pitch] = &mut self.ready;
        self.rate.convert(&raw[..self.inner], &mut sound[..self.every]);
        for p in &mut pitch[..self.every] {
            *p = self.note_out.next();
        }
    }
}

/// Inputs as the kernel uses them: finite and within working range.
pub(super) fn sane(inputs: &[&[f32]], at: usize) -> Ctl {
    std::array::from_fn(|k| {
        let p = &DEF.inputs[k];
        let v = inputs.get(k).map_or(p.default, |x| x[at]);
        let v = if v.is_finite() { v } else { p.default };
        match k {
            inp::NOTE => v.clamp(12.0, 120.0),
            // A little beyond the knob range is fine for modulation.
            inp::GENDER => v.clamp(-1.5, 1.6),
            inp::BRIGHT => v.clamp(-2.0, 2.0),
            _ => v.clamp(p.min, p.max),
        }
    })
}

impl Kernel for Singer {
    fn process(&mut self, inputs: &[&[f32]], outputs: &mut [&mut [f32]]) {
        let [out, pitch] = outputs else {
            return;
        };
        let n = out.len();
        let edge = |k: usize, i: usize| {
            let v = inputs.get(k).map_or(0.0, |x| x[i]);
            if v.is_finite() { v } else { 0.0 }
        };
        debug_assert!(n <= BLOCK);
        for i in 0..n {
            self.listen(edge(inp::GATE, i), edge(inp::TRIG, i));
            if self.used >= self.every {
                if self.control(sane(inputs, i)) {
                    self.render();
                } else {
                    self.rest();
                }
                self.used = 0;
            }
            out[i] = self.ready[0][self.used];
            pitch[i] = self.ready[1][self.used];
            self.used += 1;
        }
    }

    fn reset(&mut self) {
        let ring = std::mem::take(&mut self.ring);
        *self = Self::build(self.seed, self.host_sr, ring);
    }

    fn latency(&self) -> usize {
        self.look * self.every
    }

    fn telemetry(&self, out: &mut [f32]) -> usize {
        let phone = match self.plan.get(self.at) {
            Some(s) if !(self.free && self.stage == Stage::Vowel) => s.phone,
            _ => self.syl.vowel,
        };
        let f = &self.formants;
        let t = &self.tracks;
        let v = [
            phone as u8 as f32,
            self.sung,
            f[0],
            f[1],
            f[2],
            f[3],
            f[4],
            t.get(VOICE),
            t.get(BREATH),
            t.get(HISS),
            self.stage as u8 as f32,
        ];
        let n = v.len().min(out.len());
        out[..n].copy_from_slice(&v[..n]);
        n
    }
}

/// The phone a telemetry value stands for.
pub fn phone_of(telemetry: f32) -> Phone {
    Phone::from_index(telemetry as usize)
}

/// Whoever sings above the pitch of speech opens the jaw for it, soprano or
/// not: F1 rises by about a third of what the fundamental does. Takes and
/// returns log2 Hz; `g` is the size, 0 a man, 1 a woman.
fn open_up(f1: f32, hz: f32, g: f32) -> f32 {
    let speech = 120.0 * exp2(0.8 * g);
    log2(exp2(f1) + 0.3 * (hz - speech).max(0.0))
}
