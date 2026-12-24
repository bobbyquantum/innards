//! From what was played or sung during a recording to notes and clips.

use std::collections::BTreeSet;
use std::sync::{Arc, MutexGuard};

use innards_dsp::Sample;
use innards_engine::Event;
use innards_song::*;

use crate::audio::Microphone;
use crate::tape::{Heard, Outline, Slip, Spot};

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
    /// How the song has run meanwhile.
    pub run: Run,
    /// Somebody was told that nothing comes from the microphone.
    pub warned: bool,
}

impl Take {
    pub fn spot(&self) -> Spot {
        Spot {
            track: self.track,
            from: self.from,
            heard_from: self.heard_from,
            count: self.count,
            looped: self.run.looped,
            slips: self.run.slips.clone(),
        }
    }

    /// Watch how the song runs on, which is at `now`: a microphone hears
    /// everything in one go, and to put that in its place one has to know
    /// what was played to it when. Says why if there is no telling any more.
    pub fn follow(&mut self, p: &Project, now: f64, heard_from: Option<f64>) -> Result<(), &'static str> {
        let (Some(_), true, Some(heard)) = (&self.mic, self.begun, heard_from) else {
            // Until then anything may still change.
            self.run = Run::new(p);
            return Ok(());
        };
        self.run.follow(p, self.from, now, heard)
    }
}

/// How the song runs while a microphone listens.
#[derive(Default)]
pub struct Run {
    pub tempo: Vec<TempoPoint>,
    /// The loop of the song, and the one that it goes round in: one that is
    /// switched on behind the playhead does nothing.
    asked: Option<(Tick, Tick)>,
    looped: Option<(Tick, Tick)>,
    /// How often it has started over.
    rounds: f64,
    /// When the start of the song would have been heard, as the clocks have it
    /// by now. Each round moves that on.
    due: Option<f64>,
    slips: Vec<Slip>,
    /// Where it may have slipped, and for how many looks.
    doubt: Option<(f64, u32)>,
    /// Seconds of the song that were played so far, rounds and all.
    long: f64,
}

/// Seconds that the song and the sound can be apart without anybody hearing.
const APART: f64 = 0.015;
/// So many looks in a row have to agree: single times jump about.
const SURE: u32 = 8;

impl Run {
    pub fn new(p: &Project) -> Self {
        Self { tempo: p.tempo.clone(), asked: loop_of(p), looped: loop_of(p), ..Default::default() }
    }

    fn follow(&mut self, p: &Project, from: Tick, now: f64, heard: f64) -> Result<(), &'static str> {
        let was = TempoMap::new(&self.tempo);
        if self.tempo != p.tempo {
            // What comes later may still change.
            let same = (was.seconds(now) - p.tempo_map().seconds(now)).abs() < 1e-6;
            if !same || self.rounds > 0.0 {
                return Err("The tempo was changed");
            }
            self.tempo.clone_from(&p.tempo);
        }
        if self.asked != loop_of(p) {
            if self.rounds > 0.0 {
                return Err("The loop was changed");
            }
            self.asked = loop_of(p);
            self.looped = self.asked.filter(|l| now < l.1 as f64);
        }
        let map = p.tempo_map();
        let round = self.looped.filter(|l| from < l.1).map_or(0.0, |(a, b)| map.seconds(b as f64) - map.seconds(a as f64));
        let due = self.due.get_or_insert(heard);
        if round > 0.0 {
            let more = ((heard - *due) / round).round().max(0.0);
            *due += more * round;
            self.rounds += more;
        }
        // The place is told a little later than the time, and there can be
        // the start of a round between them.
        let mut long = map.seconds(now) - map.seconds(from as f64) + self.rounds * round;
        if round > 0.0 && long < self.long - round * 0.5 {
            long += round;
        }
        self.long = long;
        let off = heard - *due;
        if off.abs() < APART {
            // Clocks run a little differently, which is no slip. A few lost
            // buffers are, once they come to something.
            *due += off.clamp(-2e-6, 2e-6);
            self.doubt = None;
            return Ok(());
        }
        let (at, looks) = self.doubt.unwrap_or((long, 0));
        self.doubt = Some((at, looks + 1));
        if looks + 1 >= SURE {
            self.slips.push(Slip { at, by: off });
            *due = heard;
            self.doubt = None;
        }
        Ok(())
    }
}

/// Where the seconds of the song are in the sound of a take, counted from
/// where it begins and on through all rounds.
struct Course {
    into: f64,
    slips: Vec<Slip>,
}

impl Course {
    fn new(first: Option<f64>, spot: &Spot, tempo: &TempoMap) -> Self {
        Self { into: into(first, spot, tempo), slips: spot.slips.clone() }
    }

    fn sound(&self, song: f64) -> f64 {
        self.into + song + self.slips.iter().filter(|s| s.at <= song).map(|s| s.by).sum::<f64>()
    }

    /// How much of the song fits into so much sound.
    fn long(&self, sound: f64) -> f64 {
        let mut long = sound - self.into;
        for s in &self.slips {
            if long <= s.at {
                break;
            }
            long = (long - s.by).max(s.at);
        }
        long.max(0.0)
    }
}

/// The sound of a take that is still going on, at its place in the song.
pub struct Growing<'a> {
    outline: MutexGuard<'a, Outline>,
    sample_rate: f64,
    tempo: TempoMap,
    course: Course,
    /// Seconds into the song where the take begins.
    begin: f64,
    /// The loop it goes round in, in seconds.
    looped: Option<(f64, f64)>,
}

impl<'a> Growing<'a> {
    pub fn new(t: &'a Take) -> Option<Self> {
        let tape = &t.mic.as_ref()?.tape;
        // The count-in isn't part of it, nor known to be over at once.
        if !t.begun || (t.count > 0.0 && t.heard_from.is_none()) {
            return None;
        }
        let tempo = TempoMap::new(&t.run.tempo);
        let looped = t.run.looped.filter(|l| t.from < l.1).map(|(a, b)| (tempo.seconds(a as f64), tempo.seconds(b as f64)));
        let (course, begin) = (Course::new(tape.head.first(), &t.spot(), &tempo), tempo.seconds(t.from as f64));
        Some(Self { outline: tape.head.outline(), sample_rate: tape.sample_rate as f64, tempo, course, begin, looped })
    }

    /// Seconds of the song that were heard.
    fn long(&self) -> f64 {
        self.course.long(self.outline.frames() as f64 / self.sample_rate)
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
        let frame = self.course.sound(at) * self.sample_rate;
        self.outline.span(frame, frame + (to - from) * self.sample_rate)
    }
}

/// Where the sound of a take belongs.
pub struct Placed {
    pub sample: Sample,
    /// One clip, or several where the song has slipped.
    pub parts: Vec<Part>,
    /// How many times the loop was recorded.
    pub rounds: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub at: Tick,
    pub len: Tick,
    /// Seconds into the sample at which the clip begins.
    pub start: f64,
}

/// Clocks further apart than this can't be of the same recording.
const MOST: f64 = 10.0;

/// Seconds into the sound at which the player heard the song where the take
/// begins; negative if the microphone woke up later than that.
fn into(first: Option<f64>, spot: &Spot, tempo: &TempoMap) -> f64 {
    let into = match (first, spot.heard_from) {
        (Some(first), Some(song)) => song + tempo.seconds(spot.from as f64) - first,
        _ => 0.0,
    };
    if into.abs() < MOST + spot.count { into } else { 0.0 }
}

/// Line up what the microphone heard with what the player heard. If the song
/// went round in its loop, the clip shows the last complete round, and the
/// others are in the sample before it.
pub fn place(h: Heard, spot: &Spot, tempo: &TempoMap) -> Placed {
    let from = spot.from;
    let sr = h.sample_rate as f64;
    let begin = tempo.seconds(from as f64);
    let mut course = Course::new(h.first, spot, tempo);
    let sample_rate = h.sample_rate;
    let mut channels = h.channels();
    if course.into < 0.0 {
        // The microphone woke up late.
        let gap = (-course.into * sr).round() as usize;
        for c in &mut channels {
            c.splice(0..0, std::iter::repeat_n(0.0, gap));
        }
        course.into = 0.0;
    }
    let sample = Sample { sample_rate, channels, root: 60.0, ..Default::default() };
    let long = course.long(sample.len() as f64 / sr);
    let to = |seconds: f64| tempo.tick(seconds).round() as Tick;
    // Seconds of the song from `a` to `b`, which are at these ticks.
    let parts = |a: f64, b: f64, at: Tick, end: Tick| {
        let there = tempo.seconds(at as f64);
        let inside = course.slips.iter().map(|s| s.at).filter(|s| (a + 0.05..b - 0.05).contains(s));
        let mut parts: Vec<Part> = Vec::new();
        for (at, s) in [(at, a)].into_iter().chain(inside.map(|s| (to(there + s - a), s))) {
            if let Some(last) = parts.last_mut() {
                last.len = at - last.at;
            }
            parts.push(Part { at, len: end - at, start: course.sound(s) });
        }
        parts.retain(|p| p.len > 0);
        parts
    };
    if let Some((a, b)) = spot.looped.filter(|l| l.0 < l.1 && from < l.1) {
        let (sa, sb) = (tempo.seconds(a as f64), tempo.seconds(b as f64));
        let (first, round) = (sb - begin, sb - sa);
        // Stopping a little early still counts as a whole round.
        let more = ((long - first) / round + 0.05).floor().max(0.0) as usize;
        if more > 0 {
            let start = first + (more - 1) as f64 * round;
            return Placed { parts: parts(start, start + round, a, b), sample, rounds: more + 1 };
        }
        if long > first {
            return Placed { parts: parts(0.0, first, from, b), sample, rounds: 1 };
        }
    }
    let end = to(begin + long).max(from + 1);
    Placed { parts: parts(0.0, long, from, end), sample, rounds: 1 }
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
/// clips and how many rounds of the loop there are. `tempo` is what the song
/// had while it was made.
pub fn lay(p: &mut Project, h: Heard, spot: &Spot, tempo: &TempoMap, name: &str, hue: f32) -> (u64, BTreeSet<u64>, usize) {
    let mut placed = place(h, spot, tempo);
    // To the end of the sound, also if the tempo is another one by now.
    if let Some(last) = placed.parts.last_mut() {
        let now = p.tempo_map();
        let long = |t: &TempoMap, to: Tick| t.seconds(to as f64) - t.seconds(last.at as f64);
        let was = long(tempo, last.at + last.len);
        if (was - long(&now, last.at + last.len)).abs() > 1e-3 {
            last.len = (now.tick(now.seconds(last.at as f64) + was).round() as Tick - last.at).max(1);
        }
    }
    p.samples.insert(name, named(placed.sample, name));
    let track = track_for(p, spot.track, TrackKind::Audio, hue);
    let mut clips = BTreeSet::new();
    for Part { at, len, start } in placed.parts {
        let id = p.fresh_id();
        let content = Content::Audio(AudioClip { sample: name.into(), start, ..Default::default() });
        let clip = Clip { id, start: at, len, name: name.into(), content, ..Default::default() };
        crate::views::arrange::put(p, track, clip, &clips);
        clips.insert(id);
    }
    (track, clips, placed.rounds)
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
        Spot { track: 1, from, heard_from, count: 0.0, looped: None, slips: Vec::new() }
    }

    fn click_in(p: &Placed, tempo: &TempoMap) -> f64 {
        let i = p.sample.left().iter().position(|x| *x > 0.5).unwrap();
        let sound = i as f64 / p.sample.sample_rate as f64;
        let part = p.parts.iter().rfind(|q| q.start <= sound).unwrap();
        tempo.seconds(part.at as f64) + sound - part.start
    }

    #[test]
    fn sound_lands_where_it_was_made() {
        let tempo = TempoMap::new(&[TempoPoint::new(0, 120.0)]);
        for early in [0.3, 0.0, -0.2] {
            let (h, song) = click_at(3.0, early, 2.0, 4.0);
            let p = place(h.clone(), &at(4 * PPQ, Some(song)), &tempo);
            assert_eq!((p.parts[0].at, p.parts.len()), (4 * PPQ, 1));
            assert!((click_in(&p, &tempo) - 3.0).abs() < 1e-4, "{early}: {}", click_in(&p, &tempo));
            assert!(((p.parts[0].len as f64) / PPQ as f64 * 0.5 - (4.0 - early)).abs() < 0.01);
        }
        // Twelve seconds of count-in are in the sample, before the clip.
        let (h, song) = click_at(3.0, 12.0, 2.0, 16.0);
        let p = place(h.clone(), &Spot { count: 12.0, ..at(4 * PPQ, Some(song)) }, &tempo);
        assert!((p.parts[0].start - 12.0).abs() < 1e-6 && (click_in(&p, &tempo) - 3.0).abs() < 1e-4);
        // No clock, or nonsense: from the beginning.
        let (h, _) = click_at(3.0, 0.0, 2.0, 4.0);
        assert_eq!(place(h.clone(), &at(0, Some(1e6)), &tempo).parts[0].start, 0.0);
        assert_eq!(place(h.clone(), &at(0, None), &tempo).parts[0].start, 0.0);
    }

    #[test]
    fn sound_after_a_slip_of_the_song_lands_where_it_was_made() {
        // The output stood still for 0.3 seconds when the song was at 4: what
        // was sung to second 5 came that much later.
        let tempo = TempoMap::new(&[TempoPoint::new(0, 120.0)]);
        let slips = vec![Slip { at: 2.0, by: 0.3 }];
        let (h, song) = click_at(5.3, 0.1, 2.0, 6.0);
        let p = place(h, &Spot { slips: slips.clone(), ..at(4 * PPQ, Some(song)) }, &tempo);
        assert_eq!(p.parts.iter().map(|q| q.at).collect::<Vec<_>>(), [4 * PPQ, 8 * PPQ]);
        assert_eq!(p.parts[0].len, 4 * PPQ);
        assert!((click_in(&p, &tempo) - 5.0).abs() < 1e-4, "{}", click_in(&p, &tempo));
        // The last round of a loop, with the slip before it.
        let looped = Some((0, 4 * PPQ));
        let (h, song) = click_at(4.8, 0.1, 1.0, 6.4);
        let p = place(h, &Spot { looped, slips: vec![Slip { at: 0.5, by: 0.3 }], ..at(2 * PPQ, Some(song)) }, &tempo);
        assert_eq!((p.parts.len(), p.parts[0].at, p.rounds), (1, 0, 3));
        assert!((click_in(&p, &tempo) - 0.5).abs() < 1e-4, "{}", click_in(&p, &tempo));
    }

    /// The song at 120, watched 60 times a second from `from` seconds on, by
    /// clocks that jump about by a few milliseconds.
    fn watched(p: &Project, from: f64, seconds: f64, late: impl Fn(f64) -> f64) -> (Run, Result<(), &'static str>) {
        let map = p.tempo_map();
        let looped = loop_of(p).map(|(a, b)| (map.seconds(a as f64), map.seconds(b as f64)));
        let mut run = Run::new(p);
        let mut done = Ok(());
        for i in 0..(seconds * 60.0) as usize {
            let long = i as f64 / 60.0;
            let (mut at, mut rounds) = (from + long, 0.0);
            while let Some((a, b)) = looped.filter(|l| at >= l.1) {
                (at, rounds) = (at - (b - a), rounds + (b - a));
            }
            let heard = 100.0 + rounds + late(long) + 0.004 * (i as f64 * 1.7).sin();
            done = done.and_then(|_| run.follow(p, map.tick(from).round() as Tick, map.tick(at), heard));
        }
        (run, done)
    }

    #[test]
    fn slips_of_the_song_are_noticed_and_nothing_else_is() {
        let mut p = Project { tempo: vec![TempoPoint::new(0, 120.0)], ..Default::default() };
        // Clocks that run apart, and one time that is wrong.
        let drift = |t: f64| t * 1e-4 + if (30.0..30.05).contains(&t) { 0.1 } else { 0.0 };
        for looped in [false, true] {
            (p.loop_on, p.loop_range) = (looped, (0, 4 * PPQ));
            let (run, done) = watched(&p, 1.0, 400.0, drift);
            assert_eq!((run.slips.len(), done), (0, Ok(())));
            let (run, _) = watched(&p, 1.0, 20.0, |t| if t < 7.0 { 0.0 } else { 0.3 });
            assert_eq!(run.slips.len(), 1, "{:?}", run.slips);
            let s = run.slips[0];
            assert!((s.at - 7.0).abs() < 0.03 && (s.by - 0.3).abs() < 0.01, "{s:?}");
        }
    }

    #[test]
    fn a_loop_or_tempo_that_changes_under_a_take_ends_it_only_if_it_has_to() {
        let mut p = Project { tempo: vec![TempoPoint::new(0, 120.0)], loop_range: (0, 4 * PPQ), ..Default::default() };
        let (mut run, _) = watched(&p, 1.0, 9.0, |_| 0.0);
        // Behind the playhead, a loop does nothing.
        p.loop_on = true;
        assert_eq!((run.follow(&p, 2 * PPQ, 20.0 * PPQ as f64, 100.0), run.looped), (Ok(()), None));
        p.loop_range = (0, 40 * PPQ);
        assert_eq!((run.follow(&p, 2 * PPQ, 20.0 * PPQ as f64, 100.0), run.looped), (Ok(()), Some((0, 40 * PPQ))));
        // A tempo that is still to come can be set.
        p.tempo.push(TempoPoint::new(30 * PPQ, 90.0));
        assert_eq!(run.follow(&p, 2 * PPQ, 20.0 * PPQ as f64, 100.0), Ok(()));
        p.tempo[0].bpm = 121.0;
        assert!(run.follow(&p, 2 * PPQ, 20.0 * PPQ as f64, 100.0).is_err());
        // Once around, there is no other loop.
        let mut p = Project { tempo: vec![TempoPoint::new(0, 120.0)], loop_on: true, loop_range: (0, 4 * PPQ), ..Default::default() };
        let (mut run, _) = watched(&p, 1.0, 9.0, |_| 0.0);
        assert_eq!(run.rounds, 4.0);
        p.loop_on = false;
        assert!(run.follow(&p, 2 * PPQ, 0.0, 108.0).is_err());
    }

    #[test]
    fn a_loop_keeps_the_last_whole_round() {
        // Two seconds around, from the middle of the loop: one second, two
        // whole rounds, and half of another.
        let tempo = TempoMap::new(&[TempoPoint::new(0, 120.0)]);
        let round = (0, 4 * PPQ);
        let (h, song) = click_at(4.5, 0.1, 1.0, 6.1);
        let spot = |song| Spot { looped: Some(round), ..at(2 * PPQ, Some(song)) };
        let p = place(h.clone(), &spot(song), &tempo);
        assert_eq!((p.parts[0].at, p.parts[0].len, p.rounds), (0, 4 * PPQ, 3));
        // Song time 4.5 without the loop is 0.5 in the round from 4 to 6.
        assert!((click_in(&p, &tempo) - 0.5).abs() < 1e-4, "{}", click_in(&p, &tempo));
        // Not once around: what there is, up to the end of the loop.
        let (h, song) = click_at(1.5, 0.0, 1.0, 1.5);
        let p = place(h.clone(), &spot(song), &tempo);
        assert_eq!((p.parts[0].at, p.parts[0].len, p.rounds), (2 * PPQ, 2 * PPQ, 1));
    }
}
