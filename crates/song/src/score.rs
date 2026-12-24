//! The project's timeline, compiled for the audio thread.

use std::sync::Arc;

use innards_dsp::singer::{Idea, Sung};
use innards_dsp::{Sample, math};
use innards_engine::{Curve, Event, Hand, ParamSpec, Unit};

use crate::model::{Clip, Content, Lane, Note, PPQ, Project, Target, Tick, Track};
use crate::tempo::TempoMap;

pub struct Score {
    pub tempo: TempoMap,
    /// Ticks per bar and per beat, the lower number of the time signature.
    pub bar: f64,
    pub beat: f64,
    pub tracks: Vec<TrackScore>,
}

#[derive(Default)]
pub struct TrackScore {
    pub id: u64,
    /// Sorted by tick. At equal ticks notes end first, then those begin that
    /// slide on from them, each on the string nearest to it, then the others.
    pub events: Vec<(Tick, Event)>,
    /// (on, off, event) sorted by start, to pick up held notes when
    /// starting in the middle: struck, as there is nothing to slide from.
    pub held: Vec<(Tick, Tick, Event)>,
    pub regions: Vec<Region>,
    pub lanes: Vec<Curves>,
}

/// A stretch of a sample on the timeline.
pub struct Region {
    /// Seconds from the start of the song.
    pub start: f64,
    pub end: f64,
    pub sample: Arc<Sample>,
    /// Seconds into the sample at `start`.
    pub offset: f64,
    pub rate: f64,
    pub gain: f32,
    pub fade_in: f64,
    pub fade_out: f64,
    /// See [`crate::model::AudioClip::round`].
    pub round: (bool, bool),
    pub reverse: bool,
}

/// Notes this close in time can be one chord.
const TOGETHER: Tick = PPQ / 16;

/// Where an automation value goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dest {
    Gain,
    Pan,
    Send(usize),
    Hand(Hand),
    Param { device: u64, slot: u32 },
}

pub struct Curves {
    pub dest: Dest,
    map: ParamSpec,
    /// (tick, unit value 0..1, bend, hold)
    points: Vec<(f64, f32, f32, bool)>,
}

impl Curves {
    pub fn at(&self, tick: f64) -> f32 {
        self.map.from_unit(self.unit(tick))
    }

    fn unit(&self, tick: f64) -> f32 {
        let i = self.points.partition_point(|p| p.0 <= tick);
        if i == 0 {
            return self.points[0].1;
        }
        let a = self.points[i - 1];
        let Some(b) = self.points.get(i) else { return a.1 };
        if a.3 {
            return a.1;
        }
        let t = ((tick - a.0) / (b.0 - a.0).max(1e-9)) as f32;
        a.1 + (b.1 - a.1) * bend(t, a.2)
    }
}

/// Bend a 0..1 ramp: `b` > 0 starts slowly, `b` < 0 starts fast. The UI
/// draws automation with the same function.
pub fn bend(t: f32, b: f32) -> f32 {
    if b.abs() < 1e-3 {
        return t;
    }
    let k = b.clamp(-1.0, 1.0) * 6.0;
    ((k * t).exp() - 1.0) / (k.exp() - 1.0)
}

/// Fader and send range used for automation.
pub fn gain_spec() -> ParamSpec {
    ParamSpec::new("gain", 0.0, -60.0, 12.0)
}
pub fn pan_spec() -> ParamSpec {
    ParamSpec::new("pan", 0.0, -1.0, 1.0)
}
pub fn hand_spec(hand: Hand) -> ParamSpec {
    match hand {
        Hand::Wheel => ParamSpec { unit: Unit::Percent, ..ParamSpec::new("mod wheel", 0.0, 0.0, 1.0) },
        Hand::Bend => ParamSpec { unit: Unit::Semitones, ..ParamSpec::new("pitch bend", 0.0, -12.0, 12.0) },
        Hand::Pressure => ParamSpec { unit: Unit::Percent, ..ParamSpec::new("pressure", 0.0, 0.0, 1.0) },
    }
}

/// (device id, parameter name) → running slot and description.
pub type SlotLookup<'a> = dyn Fn(u64, &str) -> Option<(u32, ParamSpec)> + 'a;

impl Score {
    /// `slot` resolves (device id, parameter name) to the running device's
    /// parameter slot and description.
    pub fn build(p: &Project, slot: &SlotLookup) -> Score {
        let tempo = p.tempo_map();
        let tracks = p
            .all_tracks()
            .map(|t| {
                let mut s = TrackScore { id: t.id, ..Default::default() };
                notes(t, &tempo, &mut s);
                regions(t, p, &tempo, &mut s);
                s.lanes = t.automation.iter().filter_map(|l| curves(l, slot)).collect();
                s
            })
            .collect();
        Score { tempo, bar: p.bar() as f64, beat: (4 * PPQ) as f64 / p.signature.1.max(1) as f64, tracks }
    }
}

/// A note as it sounds in the song.
pub(crate) struct Struck {
    pub on: Tick,
    pub off: Tick,
    pub key: u8,
    /// Which clip of the track it is from, and which note there.
    pub from: (usize, usize),
}

/// The notes of a track as they sound, by start and key: loops, offsets and
/// clip edges are resolved, and nothing that is muted is among them.
pub(crate) fn struck(t: &Track) -> Vec<Struck> {
    let mut clips: Vec<_> = t.clips.iter().enumerate().filter(|(_, c)| !c.muted).collect();
    clips.sort_by_key(|(_, c)| c.start);
    let mut all = Vec::new();
    for (n, c) in clips {
        let Some(notes) = c.notes() else { continue };
        for (on, off, i) in c.sounding() {
            let key = (notes[i].key as i32 + c.transpose as i32).clamp(0, 127) as u8;
            all.push(Struck { on, off: off.max(on + 1), key, from: (n, i) });
        }
    }
    all.sort_by_key(|n| (n.on, n.key));
    // The same key can't overlap itself: the later note cuts the earlier.
    let mut last = [usize::MAX; 128];
    for i in 0..all.len() {
        let (on, key) = (all[i].on, all[i].key as usize);
        if last[key] != usize::MAX && all[last[key]].off > on {
            all[last[key]].off = on;
        }
        last[key] = i;
    }
    all.retain(|n| n.off > n.on);
    all
}

fn notes(t: &Track, tempo: &TempoMap, s: &mut TrackScore) {
    let words = |c: &Arc<Clip>| {
        let notes = c.notes().filter(|_| !c.muted)?;
        Some(syllables(notes, |at| tempo.seconds((at - c.offset + c.start) as f64)))
    };
    let words: Vec<_> = t.clips.iter().map(words).collect();
    for Struck { on, off, key, from: (clip, i) } in struck(t) {
        let (Some(notes), Some(syllables)) = (t.clips[clip].notes(), &words[clip]) else { continue };
        let (velocity, slide, syllable) = (notes[i].vel, notes[i].slide, syllables[i]);
        let ev = Event::NoteOn { key, velocity: velocity.clamp(0.01, 1.0), syllable, slide };
        s.events.push((on, ev));
        s.events.push((off, Event::NoteOff { key }));
        s.held.push((on, off, Event::NoteOn { key, velocity: velocity.clamp(0.01, 1.0), syllable, slide: false }));
    }
    s.events.sort_by_key(|(tick, e)| {
        let rank = match e {
            Event::NoteOff { .. } => 0,
            Event::NoteOn { slide: true, .. } => 1,
            _ => 2,
        };
        (*tick, rank)
    });
}

/// How the singer means to sing each note of a clip, see
/// [`innards_dsp::singer::lines`]. Nothing for notes without words.
pub fn ideas(p: &Project, clip: u64) -> Vec<Option<Idea>> {
    let Some((_, c)) = p.clip(clip) else { return Vec::new() };
    let tempo = p.tempo_map();
    let ids = c.notes().map(|n| syllables(n, |at| tempo.seconds((at - c.offset + c.start) as f64)));
    ids.unwrap_or_default().into_iter().map(Idea::of).collect()
}

/// Which notes sing one word together, in time, and the lower first.
pub fn chords(notes: &[Note]) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..notes.len()).collect();
    order.sort_by_key(|&i| (notes[i].start, notes[i].key));
    // Players roll chords a little: notes still belong together when they
    // start almost at once and overlap.
    let mut chords: Vec<Vec<usize>> = Vec::new();
    for i in order {
        match chords.last_mut() {
            Some(c) if notes[i].start - notes[c[0]].start <= TOGETHER && notes[i].start < notes[c[0]].end() => c.push(i),
            _ => chords.push(vec![i]),
        }
    }
    chords
}

/// What each note sings. The notes of a chord sing the same words together,
/// so a choir's lyric reads as one line; a chord note with words of its own
/// sings those in place of the others'.
fn syllables(notes: &[Note], seconds: impl Fn(Tick) -> f64) -> Vec<u32> {
    let mut out = vec![0; notes.len()];
    if notes.iter().all(|n| n.lyric.is_empty()) {
        return out;
    }
    let chords = chords(notes);
    let words = |c: &Vec<usize>| c.iter().map(|&i| notes[i].lyric.as_str()).find(|l| !l.is_empty()).unwrap_or("");
    let mut line: Vec<&str> = chords.iter().map(words).collect();
    // A choir follows its highest part.
    let tune: Vec<Sung> = chords
        .iter()
        .map(|c| {
            let of = |f: fn(&Note) -> f32| c.iter().map(|&i| f(&notes[i])).fold(0.0, f32::max);
            let end = c.iter().map(|&i| notes[i].end()).max().unwrap_or(0);
            Sung { start: seconds(notes[c[0]].start), end: seconds(end), note: of(|n| n.key as f32), vel: of(|n| n.vel) }
        })
        .collect();
    let shared = innards_dsp::planned_syllables(&tune, &line);
    for (at, chord) in chords.iter().enumerate() {
        for &i in chord {
            let own = notes[i].lyric.as_str();
            out[i] = if own.is_empty() || own == line[at] {
                shared[at]
            } else {
                let others = std::mem::replace(&mut line[at], own);
                let id = innards_dsp::planned_syllables(&tune, &line)[at];
                line[at] = others;
                id
            };
        }
    }
    out
}

/// Fade where a loop starts over, against clicks.
const SEAM: f64 = 0.002;

fn regions(t: &Track, p: &Project, tempo: &TempoMap, s: &mut TrackScore) {
    for c in t.clips.iter().filter(|c| !c.muted) {
        let Content::Audio(a) = &c.content else { continue };
        let Some(sample) = p.samples.get(&a.sample) else { continue };
        let rate = a.rate.clamp(0.01, 100.0);
        let (from, to) = (c.offset, c.offset + c.len);
        let period = c.loop_len.filter(|l| *l > 0);
        let reps = match period {
            Some(l) => from.div_euclid(l)..=(to - 1).div_euclid(l),
            None => 0..=0,
        };
        for r in reps {
            let shift = r * period.unwrap_or(0);
            let lo = from.max(if period.is_some() { shift } else { from });
            let hi = period.map_or(to, |l| to.min(shift + l));
            if hi <= lo {
                continue;
            }
            let song = |content: Tick| tempo.seconds((content - c.offset + c.start) as f64);
            let (start, end) = (song(lo), song(hi));
            let into = song(lo) - song(shift);
            s.regions.push(Region {
                start,
                end,
                sample: sample.clone(),
                offset: a.start + into * rate,
                rate,
                gain: math::db_to_gain(a.gain_db),
                // The clip's own fades belong to its ends, not to every repeat.
                fade_in: if lo == from { a.fade_in.max(0.001) as f64 } else { SEAM },
                fade_out: if hi == to { a.fade_out.max(0.001) as f64 } else { SEAM },
                round: (a.round.0 && lo == from, a.round.1 && hi == to),
                reverse: a.reverse,
            });
        }
    }
    s.regions.sort_by(|a, b| a.start.total_cmp(&b.start));
}

pub(crate) fn curves(l: &Lane, slot: &SlotLookup) -> Option<Curves> {
    if l.off || l.points.is_empty() {
        return None;
    }
    let (dest, map) = match &l.target {
        Target::Gain => (Dest::Gain, gain_spec()),
        Target::Pan => (Dest::Pan, pan_spec()),
        Target::Send(i) => (Dest::Send(*i), gain_spec()),
        Target::Wheel => (Dest::Hand(Hand::Wheel), hand_spec(Hand::Wheel)),
        Target::Bend => (Dest::Hand(Hand::Bend), hand_spec(Hand::Bend)),
        Target::Pressure => (Dest::Hand(Hand::Pressure), hand_spec(Hand::Pressure)),
        Target::Param { device, name } => {
            let (slot, spec) = slot(*device, name)?;
            (Dest::Param { device: *device, slot }, spec)
        }
    };
    let stepped = matches!(map.curve, Curve::Steps | Curve::Switch);
    let mut points: Vec<_> = l
        .points
        .iter()
        .map(|p| (p.tick as f64, map.to_unit(p.value), p.bend, p.hold || stepped))
        .collect();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    Some(Curves { dest, map, points })
}
