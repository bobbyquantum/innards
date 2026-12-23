//! From what was played or sung during a recording to notes and clips.

use std::collections::BTreeSet;
use std::sync::{Arc, MutexGuard};

use innards_dsp::Sample;
use innards_engine::Event;
use innards_song::*;

use crate::audio::Microphone;
use crate::tape::{Heard, Outline, Spot};

/// A recording that is going on.
pub struct Take {
    /// Song position where it began.
    pub from: Tick,
    pub notes: Vec<Recorded>,
    /// The same as notes, up to now.
    pub live: Vec<Note>,
    pub mic: Option<Microphone>,
    pub track: u64,
    /// When the start of the song was or would have been heard.
    pub heard_from: Option<f64>,
    /// Seconds of count-in before it.
    pub count: f64,
    /// The count-in, if there is one, is over.
    pub begun: bool,
}

impl Take {
    pub fn spot(&self) -> Spot {
        Spot { track: self.track, from: self.from, heard_from: self.heard_from, count: self.count }
    }
}

/// The sound of a take that is still going on, at its place in the song.
pub struct Growing<'a> {
    outline: MutexGuard<'a, Outline>,
    sample_rate: f64,
    tempo: TempoMap,
    /// Seconds: into the sound where the take begins, and in the song.
    into: f64,
    begin: f64,
    /// The loop it goes round in, in seconds.
    looped: Option<(f64, f64)>,
}

impl<'a> Growing<'a> {
    pub fn new(t: &'a Take, p: &Project) -> Option<Self> {
        let tape = &t.mic.as_ref()?.tape;
        // The count-in isn't part of it, nor known to be over at once.
        if !t.begun || (t.count > 0.0 && t.heard_from.is_none()) {
            return None;
        }
        let tempo = p.tempo_map();
        let looped = loop_of(p).filter(|l| t.from < l.1).map(|(a, b)| (tempo.seconds(a as f64), tempo.seconds(b as f64)));
        let (into, begin) = (into(tape.head.first(), t.spot(), &tempo), tempo.seconds(t.from as f64));
        Some(Self { outline: tape.head.outline(), sample_rate: tape.sample_rate as f64, tempo, into, begin, looped })
    }

    /// Seconds of the song that were heard.
    fn long(&self) -> f64 {
        self.outline.frames() as f64 / self.sample_rate - self.into
    }

    /// The loop, once it has started over.
    pub fn round(&self) -> Option<(f64, f64)> {
        let (a, b) = self.looped.filter(|l| self.long() > l.1 - self.begin)?;
        Some((self.tempo.tick(a), self.tempo.tick(b)))
    }

    /// Lowest and highest value between two song positions, of the last time
    /// that they were heard.
    pub fn between(&self, from: f64, to: f64) -> Option<[f32; 2]> {
        let (from, to) = (self.tempo.seconds(from), self.tempo.seconds(to));
        let mut at = from - self.begin;
        if let Some((a, b)) = self.looped.filter(|_| self.round().is_some()) {
            if from < a || from >= b {
                return None;
            }
            // In the first round after the start, and then as often as there
            // has been time for.
            let again = b - self.begin + from - a;
            let rounds = ((self.long() - again) / (b - a)).floor();
            at = if rounds >= 0.0 { again + rounds * (b - a) } else { at };
        }
        if at < 0.0 {
            return None;
        }
        let frame = |s: f64| (self.into + s) * self.sample_rate;
        self.outline.span(frame(at), frame(at + to - from))
    }
}

/// Where the sound of a take belongs.
pub struct Placed {
    pub sample: Sample,
    pub at: Tick,
    pub len: Tick,
    /// Seconds into the sample at which the clip begins.
    pub start: f64,
    /// How many times the loop was recorded.
    pub rounds: usize,
}

/// Clocks further apart than this can't be of the same recording.
const MOST: f64 = 10.0;

/// Seconds into the sound at which the player heard the song where the take
/// begins; negative if the microphone woke up later than that.
fn into(first: Option<f64>, spot: Spot, tempo: &TempoMap) -> f64 {
    let into = match (first, spot.heard_from) {
        (Some(first), Some(song)) => song + tempo.seconds(spot.from as f64) - first,
        _ => 0.0,
    };
    if into.abs() < MOST + spot.count { into } else { 0.0 }
}

/// Line up what the microphone heard with what the player heard. The song's
/// loop, if it was on: then the clip shows the last complete round, and the
/// others are in the sample before it.
pub fn place(h: Heard, spot: Spot, tempo: &TempoMap, looped: Option<(Tick, Tick)>) -> Placed {
    let from = spot.from;
    let sr = h.sample_rate as f64;
    let begin = tempo.seconds(from as f64);
    let into = into(h.first, spot, tempo);
    let sample_rate = h.sample_rate;
    let mut channels = h.channels();
    if into < 0.0 {
        // The microphone woke up late.
        let gap = (-into * sr).round() as usize;
        for c in &mut channels {
            c.splice(0..0, std::iter::repeat_n(0.0, gap));
        }
    }
    let into = into.max(0.0);
    let sample = Sample { sample_rate, channels, root: 60.0, ..Default::default() };
    let long = (sample.len() as f64 / sr - into).max(0.0);
    let to = |seconds: f64| tempo.tick(seconds).round() as Tick;
    if let Some((a, b)) = looped.filter(|l| l.0 < l.1 && from < l.1) {
        let (sa, sb) = (tempo.seconds(a as f64), tempo.seconds(b as f64));
        let (first, round) = (sb - begin, sb - sa);
        // Stopping a little early still counts as a whole round.
        let more = ((long - first) / round + 0.05).floor().max(0.0) as usize;
        if more > 0 {
            let start = into + first + (more - 1) as f64 * round;
            return Placed { sample, at: a, len: b - a, start, rounds: more + 1 };
        }
        if long > first {
            return Placed { sample, at: from, len: b - from, start: into, rounds: 1 };
        }
    }
    Placed { sample, at: from, len: (to(begin + long) - from).max(1), start: into, rounds: 1 }
}

/// Pair recorded note-ons and -offs. `end` is where the recording stopped;
/// a note held while the loop started over ends with the loop.
pub fn notes(events: &[Recorded], end: Tick, looped: Option<(Tick, Tick)>) -> Vec<Note> {
    let mut held: [Option<(Tick, f32)>; 128] = [None; 128];
    let mut out = Vec::new();
    let mut close = |held: &mut [Option<(Tick, f32)>; 128], key: u8, at: Tick| {
        if let Some((start, vel)) = held[key as usize & 127].take() {
            let end = match looped {
                Some((_, b)) if at < start && b > start => b,
                _ => at,
            };
            // Shorter than anyone can play: both came in the same buffer.
            let len = (end - start).max(PPQ / 32);
            out.push(Note { start, len, key, vel, ..Default::default() });
        }
    };
    for r in events {
        let at = r.tick.round() as Tick;
        match r.event {
            Event::NoteOn { key, velocity, .. } if velocity > 0.0 => {
                close(&mut held, key, at);
                held[key as usize & 127] = Some((at, velocity));
            }
            Event::NoteOn { key, .. } | Event::NoteOff { key } => close(&mut held, key, at),
            Event::AllNotesOff => (0..128).for_each(|key| close(&mut held, key, at)),
            _ => {}
        }
    }
    for key in 0..128 {
        close(&mut held, key, end);
    }
    out.sort_by_key(|n| (n.start, n.key));
    out
}

/// The clip for recorded notes: whole bars, from the one where the take or
/// its first note began. Returns start, length and the notes within.
pub fn whole_bars(mut notes: Vec<Note>, from: Tick, bar: Tick) -> (Tick, Tick, Vec<Note>) {
    let bar = bar.max(1);
    let first = notes.iter().map(|n| n.start).min().unwrap_or(from).min(from);
    let start = first.div_euclid(bar) * bar;
    for n in &mut notes {
        n.start -= start;
    }
    let last = notes.iter().map(|n| n.end()).max().unwrap_or(bar);
    (start, ((last + bar - 1).div_euclid(bar) * bar).max(bar), notes)
}

/// What a track plays between two positions, relative to the first: a take
/// adds to that. Notes of muted clips come along muted.
pub fn notes_between(t: &Track, from: Tick, to: Tick) -> Vec<Note> {
    let mut out = Vec::new();
    for c in t.clips.iter().filter(|c| c.start < to && c.end() > from) {
        let Some(notes) = c.notes() else { continue };
        for (start, end, i) in c.sounding().into_iter().filter(|s| (from..to).contains(&s.0)) {
            let key = (notes[i].key as i32 + c.transpose as i32).clamp(0, 127) as u8;
            out.push(Note { start: start - from, len: end - start, key, muted: c.muted, ..notes[i].clone() });
        }
    }
    out
}

/// The first clip without any notes between two positions.
pub fn blank(t: &Track, from: Tick, to: Tick) -> Option<Arc<Clip>> {
    let empty = |c: &&Arc<Clip>| c.start < to && c.end() > from && !c.muted && c.notes().is_some_and(|n| n.is_empty());
    t.clips.iter().find(empty).cloned()
}

/// Put a recording on its track, as the sample `name`. Returns the track, the
/// clip and how many rounds of the loop there are.
pub fn lay(p: &mut Project, h: Heard, spot: Spot, name: &str, hue: f32) -> (u64, u64, usize) {
    let placed = place(h, spot, &p.tempo_map(), loop_of(p));
    p.samples.insert(name, named(placed.sample, name));
    let track = track_for(p, spot.track, TrackKind::Audio, hue);
    let id = p.fresh_id();
    let audio = AudioClip { sample: name.into(), start: placed.start, ..Default::default() };
    let content = Content::Audio(audio);
    let clip = Clip { id, start: placed.at, len: placed.len, name: name.into(), content, ..Default::default() };
    crate::views::arrange::put(p, track, clip, &BTreeSet::new());
    (track, id, placed.rounds)
}

/// The range that playing goes round in, if it does.
pub fn loop_of(p: &Project) -> Option<(Tick, Tick)> {
    p.loop_on.then_some(p.loop_range).filter(|l| l.1 > l.0)
}

/// The track a recording goes to: if it was removed meanwhile, a new one.
pub fn track_for(p: &mut Project, track: u64, kind: TrackKind, hue: f32) -> u64 {
    if p.track(track).is_some_and(|t| t.kind == kind) { track } else { p.add_track("Recorded", kind, hue) }
}

/// A sample for the pool under a name of its own.
pub fn named(mut s: Sample, name: &str) -> Arc<Sample> {
    s.name = name.into();
    Arc::new(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(tick: f64, event: Event) -> Recorded {
        Recorded { track: 1, tick, event }
    }

    fn short(n: &[Note]) -> Vec<(Tick, Tick, u8)> {
        n.iter().map(|n| (n.start, n.len, n.key)).collect()
    }

    #[test]
    fn recorded_events_become_notes() {
        let e = [ev(100.0, Event::on(60, 0.5)), ev(300.0, Event::off(60)), ev(400.0, Event::on(62, 1.0))];
        assert_eq!(short(&notes(&e, 960, None)), [(100, 200, 60), (400, 560, 62)]);
    }

    #[test]
    fn only_a_clip_without_notes_is_filled() {
        let mut p = Project::default();
        let t = p.add_track("Keys", TrackKind::Instrument, 0.0);
        let bar = p.bar();
        let empty = p.add_notes(t, bar, 8 * bar, "Verse", vec![]);
        p.add_notes(t, 10 * bar, bar, "Riff", vec![Note { len: 100, key: 60, ..Default::default() }]);
        let blank = |a, b| super::blank(p.track(t).unwrap(), a * bar, b * bar).map(|c| c.id);
        assert_eq!(blank(3, 4), Some(empty));
        assert_eq!((blank(0, 1), blank(10, 11)), (None, None));
    }

    #[test]
    fn notes_recorded_around_the_loop_stay_where_they_were_played() {
        // From the third bar, the loop starts at the first: one note is held
        // over the seam, one is played before the place where it all began.
        let bar = 4 * PPQ;
        let e = [
            ev((4 * bar - 480) as f64, Event::on(60, 0.5)),
            ev(200.0, Event::off(60)),
            ev((bar + 100) as f64, Event::on(64, 0.5)),
            ev((bar + 580) as f64, Event::off(64)),
        ];
        let n = notes(&e, 2 * bar, Some((0, 4 * bar)));
        assert_eq!(short(&n), [(bar + 100, 480, 64), (4 * bar - 480, 480, 60)]);
        let (start, len, n) = whole_bars(n, 2 * bar + 17, bar);
        assert_eq!((start, len), (bar, 3 * bar));
        assert_eq!(short(&n), [(100, 480, 64), (3 * bar - 480, 480, 60)]);
        // Without a loop the clip starts with the bar of the recording.
        assert_eq!(whole_bars(vec![], 2 * bar + 17, bar).0, 2 * bar);
    }

    /// A microphone that hears a click at song time `click`, starting to
    /// listen `early` seconds before the song is heard at `from`.
    fn click_at(click: f64, early: f64, from: f64, seconds: f64) -> (Heard, f64) {
        let (sr, song) = (48_000.0, 100.0);
        let first = song + from - early;
        let frame = ((song + click - first) * sr).round() as usize;
        let frames = (0..(seconds * sr) as usize).map(|i| [(i == frame) as u8 as f32; 2]).collect();
        (Heard { sample_rate: sr as f32, sound: frames, first: Some(first) }, song)
    }

    fn at(from: Tick, heard_from: Option<f64>) -> Spot {
        Spot { track: 1, from, heard_from, count: 0.0 }
    }

    fn click_in(p: &Placed, tempo: &TempoMap) -> f64 {
        let i = p.sample.left().iter().position(|x| *x > 0.5).unwrap();
        tempo.seconds(p.at as f64) + i as f64 / p.sample.sample_rate as f64 - p.start
    }

    #[test]
    fn sound_lands_where_it_was_made() {
        let tempo = TempoMap::new(&[TempoPoint { tick: 0, bpm: 120.0 }]);
        for early in [0.3, 0.0, -0.2] {
            let (h, song) = click_at(3.0, early, 2.0, 4.0);
            let p = place(h.clone(), at(4 * PPQ, Some(song)), &tempo, None);
            assert_eq!(p.at, 4 * PPQ);
            assert!((click_in(&p, &tempo) - 3.0).abs() < 1e-4, "{early}: {}", click_in(&p, &tempo));
            assert!(((p.len as f64) / PPQ as f64 * 0.5 - (4.0 - early)).abs() < 0.01);
        }
        // Twelve seconds of count-in are in the sample, before the clip.
        let (h, song) = click_at(3.0, 12.0, 2.0, 16.0);
        let p = place(h.clone(), Spot { count: 12.0, ..at(4 * PPQ, Some(song)) }, &tempo, None);
        assert!((p.start - 12.0).abs() < 1e-6 && (click_in(&p, &tempo) - 3.0).abs() < 1e-4);
        // No clock, or nonsense: from the beginning.
        let (h, _) = click_at(3.0, 0.0, 2.0, 4.0);
        assert_eq!(place(h.clone(), at(0, Some(1e6)), &tempo, None).start, 0.0);
        assert_eq!(place(h.clone(), at(0, None), &tempo, None).start, 0.0);
    }

    #[test]
    fn a_loop_keeps_the_last_whole_round() {
        // Two seconds around, from the middle of the loop: one second, two
        // whole rounds, and half of another.
        let tempo = TempoMap::new(&[TempoPoint { tick: 0, bpm: 120.0 }]);
        let round = (0, 4 * PPQ);
        let (h, song) = click_at(4.5, 0.1, 1.0, 6.1);
        let p = place(h.clone(), at(2 * PPQ, Some(song)), &tempo, Some(round));
        assert_eq!((p.at, p.len, p.rounds), (0, 4 * PPQ, 3));
        // Song time 4.5 without the loop is 0.5 in the round from 4 to 6.
        assert!((click_in(&p, &tempo) - 0.5).abs() < 1e-4, "{}", click_in(&p, &tempo));
        // Not once around: what there is, up to the end of the loop.
        let (h, song) = click_at(1.5, 0.0, 1.0, 1.5);
        let p = place(h.clone(), at(2 * PPQ, Some(song)), &tempo, Some(round));
        assert_eq!((p.at, p.len, p.rounds), (2 * PPQ, 2 * PPQ, 1));
    }
}
