//! What there will be to see: worked out once from the song, so that every
//! picture only depends on where the playhead is.

use std::sync::Arc;

use innards_dsp::singer::ways::read_all;
use innards_dsp::singer::{SIGNS, Way};
use innards_engine::{NodeKind, Patch, Prim, level_key, node_key};
use innards_song::{AudioClip, Content, Project, TempoMap, TempoPoint, Tick, Track, TrackKind};
use innards_ui::theme::{self, Hue};

use super::tour::SHOTS;

/// A sound on a lane, in seconds of the song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub start: f32,
    pub end: f32,
    /// Where it lies on its lane, 0 (low) to 1.
    pub up: f32,
    pub vel: f32,
}

/// A recording on a lane.
pub struct Tape {
    pub start: f32,
    pub end: f32,
    pub clip: AudioClip,
    /// Seconds after which it starts over.
    pub again: Option<f32>,
}

/// Whose mouth can be seen, and how it tells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mouth {
    pub chip: u64,
    /// A `throat`, which knows its tongue; else a `singer`.
    pub open: bool,
}

pub struct Lane {
    pub track: u64,
    pub name: String,
    pub hue: Hue,
    pub device: Option<u64>,
    pub drums: bool,
    pub hits: Vec<Hit>,
    pub longest: f32,
    pub tapes: Vec<Tape>,
    pub mouth: Option<Mouth>,
    /// When there is something to hear, with short rests left out.
    pub busy: Vec<(f32, f32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Syllable {
    pub text: String,
    pub start: f32,
    pub end: f32,
    pub way: Way,
    /// How high in its line, −1 to 1.
    pub up: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Index into [`Score::lanes`].
    pub lane: usize,
    pub start: f32,
    pub end: f32,
    pub words: Vec<Vec<Syllable>>,
}

impl Line {
    pub fn text(&self) -> String {
        let word = |w: &Vec<Syllable>| w.iter().map(|s| s.text.as_str()).collect::<String>();
        self.words.iter().map(word).collect::<Vec<_>>().join(" ")
    }
}

/// An instrument's time in the middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub start: Tick,
    /// Index into [`Score::lanes`].
    pub lane: usize,
    /// How often it was there before.
    pub visit: usize,
}

#[derive(Default)]
pub struct Score {
    /// What it was made from, to notice changes.
    tracks: Vec<Arc<Track>>,
    tempo: Vec<TempoPoint>,
    /// From the middle of the stage outwards.
    pub lanes: Vec<Lane>,
    /// Lanes with a mouth, those with the most to say first.
    pub cast: Vec<usize>,
    /// One after the other, and what is sung at the same time.
    pub lines: Vec<Line>,
    pub others: Vec<Line>,
    /// Which instrument stands in the middle while nobody sings.
    pub turns: Vec<Turn>,
    /// How long the camera looks at one thing.
    pub shot: Tick,
    pub end: f32,
}

/// Rests shorter than this don't end what somebody plays, in seconds.
const REST: f32 = 1.6;
/// A line of lyrics ends where nothing is sung for so long.
const BREATH: f32 = 0.42;
/// Characters of a line that has to be broken.
const MOST: usize = 44;
/// And of what may stand alone.
const LEAST: usize = 10;

impl Score {
    pub fn is_of(&self, p: &Project) -> bool {
        self.tempo == p.tempo && self.tracks.len() == p.tracks.len() && self.tracks.iter().zip(&p.tracks).all(|(a, b)| Arc::ptr_eq(a, b))
    }

    pub fn of(p: &Project) -> Self {
        let map = p.tempo_map();
        let mut lanes: Vec<(f32, Lane, Vec<Line>)> = p.tracks.iter().filter_map(|t| lane(t, &map)).collect();
        // Voices in the middle, drums at the edge, everything else from high
        // to low between them.
        lanes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut lines = Vec::new();
        let mut all = Vec::new();
        for (i, (_, l, words)) in lanes.into_iter().enumerate() {
            lines.push((i, words));
            all.push(l);
        }
        let lanes: Vec<Lane> = all;
        let said = |i: usize| lines[i].1.iter().map(|l| l.words.len()).sum::<usize>();
        let mut cast: Vec<usize> = (0..lanes.len()).filter(|i| lanes[*i].mouth.is_some()).collect();
        let sung = |i: usize| lanes[i].hits.iter().map(|h| h.end - h.start).sum::<f32>();
        cast.sort_by(|a, b| (said(*b), lanes[*a].drums).cmp(&(said(*a), lanes[*b].drums)).then(sung(*b).total_cmp(&sung(*a))));
        let mut s = Self { tracks: p.tracks.clone(), tempo: p.tempo.clone(), cast, end: map.seconds(p.end() as f64) as f32, ..Self::default() };
        for i in s.cast.clone() {
            for line in std::mem::take(&mut lines[i].1) {
                let line = Line { lane: i, ..line };
                let meets = |o: &Line| o.start < line.end - 0.1 && line.start < o.end - 0.1;
                let same = |o: &Line| (o.start - line.start).abs() < 1.0 && letters(&o.text()) == letters(&line.text());
                if s.lines.iter().chain(&s.others).any(same) {
                    // Sung together.
                } else if !s.lines.iter().any(meets) {
                    s.lines.push(line);
                } else if !s.others.iter().any(meets) {
                    s.others.push(line);
                }
            }
        }
        s.lines.sort_by(|a, b| a.start.total_cmp(&b.start));
        s.others.sort_by(|a, b| a.start.total_cmp(&b.start));
        s.lanes = lanes;
        // Whole bars, or beats where they are long.
        s.shot = p.bar().max(1);
        let seconds = |t: Tick| map.seconds(t as f64);
        while seconds(s.shot) < 2.8 {
            s.shot *= 2;
        }
        while seconds(s.shot) > 6.5 && s.shot % 2 == 0 {
            s.shot /= 2;
        }
        s.turns = s.lead(&map);
        s
    }

    /// Who stands in the middle: whoever plays most of a while, and high;
    /// but those who were there lately step back for the others.
    fn lead(&self, map: &TempoMap) -> Vec<Turn> {
        let mut out: Vec<Turn> = Vec::new();
        let long = self.shot * SHOTS as Tick;
        // Turns since a lane was in the middle, and how often it was.
        let mut rest = vec![f32::MAX; self.lanes.len()];
        let mut visits = vec![0; self.lanes.len()];
        for turn in 0.. {
            let start = turn * long;
            let (from, to) = (map.seconds(start as f64) as f32, map.seconds((start + long) as f64) as f32);
            if from >= self.end || long <= 0 {
                break;
            }
            let score = |i: usize| {
                let l = &self.lanes[i];
                if l.device.is_none() || l.mouth.is_some() {
                    return 0.0;
                }
                // A tune moves: a chord counts once, and a long note not
                // for more than a short one of a second.
                let mut last = f32::MIN;
                let mut moves = 0.0;
                for h in l.hits.iter().filter(|h| h.start < to && h.end > from) {
                    if h.start > last + 0.03 {
                        moves += (h.end.min(to) - h.start.max(from)).min(0.8) * h.vel;
                        last = h.start;
                    }
                }
                let much = (moves / (to - from).max(0.1)).min(0.6);
                // Inner lanes are higher.
                let place = 1.0 - 0.6 * i as f32 / self.lanes.len() as f32;
                let fresh = 1.0 - 0.85 * (-0.45 * (rest[i] - 1.0)).exp();
                much * place * fresh * if l.drums { 0.45 } else { 1.0 }
            };
            let best = (0..self.lanes.len()).map(|i| (score(i), i)).filter(|s| s.0 > 0.0).max_by(|a, b| a.0.total_cmp(&b.0));
            rest.iter_mut().for_each(|r| *r += 1.0);
            if let Some((_, lane)) = best {
                out.push(Turn { start: if out.is_empty() { 0 } else { start }, lane, visit: visits[lane] });
                visits[lane] += 1;
                rest[lane] = 1.0;
            }
        }
        out
    }

    /// Whose turn it is at a tick.
    pub fn turn(&self, tick: f64) -> Option<&Turn> {
        self.turns.iter().rev().find(|t| t.start as f64 <= tick)
    }

    /// The shot of a turn, and how far into it (0..1).
    pub fn shot(&self, turn: &Turn, tick: f64) -> (usize, f64) {
        let shots = (tick - turn.start as f64).max(0.0) / self.shot.max(1) as f64;
        (shots as usize, shots.fract())
    }
}

impl Lane {
    /// Sounds, or will in `before`, or did until `after` ago.
    pub fn is_busy(&self, now: f32, before: f32, after: f32) -> bool {
        self.busy.iter().any(|(a, b)| now > a - before && now < b + after)
    }

    /// What lies between two moments. Sorted by start.
    pub fn between(&self, from: f32, to: f32) -> impl Iterator<Item = &Hit> {
        let first = self.hits.partition_point(|h| h.start < from - self.longest);
        self.hits[first..].iter().take_while(move |h| h.start < to).filter(move |h| h.end > from)
    }

    /// The note that sounds.
    pub fn now(&self, now: f32) -> Option<&Hit> {
        self.between(now, now + 1e-3).last()
    }
}

/// Of one track: where it belongs, and what is sung on it.
fn lane(t: &Arc<Track>, map: &TempoMap) -> Option<(f32, Lane, Vec<Line>)> {
    if t.kind == TrackKind::Bus || t.strip.mute || t.clips.iter().all(|c| c.muted) {
        return None;
    }
    let at = |x: Tick| map.seconds(x as f64) as f32;
    let mut notes: Vec<(f32, f32, u8, f32, String)> = Vec::new();
    let mut tapes = Vec::new();
    for c in t.clips.iter().filter(|c| !c.muted) {
        match &c.content {
            Content::Notes(list) => {
                let up = |i: usize| (list[i].key as i32 + c.transpose as i32).clamp(0, 127) as u8;
                notes.extend(c.sounding().into_iter().map(|(a, b, i)| (at(a), at(b), up(i), list[i].vel, list[i].lyric.clone())));
            }
            Content::Audio(a) => {
                let again = c.loop_len.map(|l| at(c.start + l) - at(c.start));
                tapes.push(Tape { start: at(c.start), end: at(c.end()), clip: a.clone(), again });
            }
        }
    }
    notes.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.2.cmp(&a.2)));
    let patch = t.instrument.as_ref().map(|d| &d.patch);
    let category = patch.map_or("", |p| p.meta.category.as_str());
    let mouth = patch.and_then(|p| mouth(p));
    // Consonants for drums: short, and always the same.
    let keys = notes.iter().map(|n| n.2);
    let (lo, hi) = (keys.clone().min().unwrap_or(0), keys.max().unwrap_or(0));
    let short = !notes.is_empty() && notes.iter().filter(|n| n.1 - n.0 < 0.3).count() * 10 > notes.len() * 9;
    let drums = category == "drums" || (mouth.is_some() && short && hi - lo < 3);
    let span = (hi - lo).max(5) as f32;
    let middle = (hi + lo) as f32 * 0.5;
    let hits: Vec<Hit> = notes.iter().map(|n| Hit { start: n.0, end: n.1, up: 0.5 + (n.2 as f32 - middle) / span, vel: n.3 }).collect();
    let mut spans: Vec<(f32, f32)> = hits.iter().map(|h| (h.start, h.end)).chain(tapes.iter().map(|t| (t.start, t.end))).collect();
    if spans.is_empty() {
        return None;
    }
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut busy: Vec<(f32, f32)> = Vec::new();
    for s in spans {
        match busy.last_mut() {
            Some(b) if s.0 < b.1 + REST => b.1 = b.1.max(s.1),
            _ => busy.push(s),
        }
    }
    let lines = if mouth.is_some() { lines(&notes) } else { Vec::new() };
    let mean = if notes.is_empty() { 60.0 } else { notes.iter().map(|n| n.2 as f32).sum::<f32>() / notes.len() as f32 };
    let order = match (drums, mouth.is_some()) {
        (true, _) => 300.0,
        (_, true) => -100.0 - lines.len() as f32,
        _ => 127.0 - mean,
    };
    let lane = Lane {
        track: t.id,
        name: t.name.clone(),
        hue: theme::hue(t.hue),
        device: t.instrument.as_ref().map(|d| d.id),
        drums,
        longest: hits.iter().map(|h| h.end - h.start).fold(0.0, f32::max),
        hits,
        tapes,
        mouth,
        busy,
    };
    Some((order, lane, lines))
}

/// The first singer in a patch, however deep.
fn mouth(p: &Patch) -> Option<Mouth> {
    fn find(p: &Patch, path: &mut Vec<innards_engine::NodeId>, kind: &str) -> Option<u64> {
        let key = level_key(path);
        for n in &p.nodes {
            match &n.kind {
                NodeKind::Prim(Prim::Kernel(k)) if k.kind == kind => return Some(node_key(key, n.id)),
                NodeKind::Sub(s) => {
                    path.push(n.id);
                    let found = find(s, path, kind);
                    path.pop();
                    if found.is_some() {
                        return found;
                    }
                }
                _ => {}
            }
        }
        None
    }
    let chip = |kind| find(p, &mut Vec::new(), kind);
    chip("throat").map(|chip| Mouth { chip, open: true }).or_else(|| chip("singer").map(|chip| Mouth { chip, open: false }))
}

fn letters(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// A lyric as people write it: without the signs of [`SIGNS`] that say how
/// to sing it, and without phones in brackets.
fn spelled(lyric: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in lyric.chars() {
        match c {
            '[' => inside = true,
            ']' => inside = false,
            _ if inside => {}
            // It is also what people write.
            '!' => out.push(c),
            '“' | '”' | '„' => {}
            _ if SIGNS.iter().any(|s| s.before.contains(c) || s.after.contains(c)) => {}
            _ => out.push(c),
        }
    }
    out.trim().to_string()
}

/// Notes (start, end, key, strength, lyric), sorted, as lines of words.
fn lines(notes: &[(f32, f32, u8, f32, String)]) -> Vec<Line> {
    // The notes of a chord sing one word together.
    let mut tune: Vec<&(f32, f32, u8, f32, String)> = Vec::new();
    for n in notes {
        match tune.last_mut() {
            Some(t) if n.0 - t.0 < 0.03 => {
                if t.4.is_empty() {
                    *t = n;
                }
            }
            _ => tune.push(n),
        }
    }
    let ways = read_all(&tune.iter().map(|n| n.4.as_str()).collect::<Vec<_>>()).1;
    let mut phrases: Vec<Vec<Vec<Syllable>>> = Vec::new();
    let (mut goes_on, mut fresh) = (false, true);
    for (n, way) in tune.iter().zip(ways) {
        let text = spelled(&n.4);
        let last = phrases.last_mut().and_then(|p| p.last_mut()).and_then(|w| w.last_mut()).filter(|_| !fresh);
        if n.4.is_empty() || !text.is_empty() && text.chars().all(|c| matches!(c, '-' | '_' | '+' | '–' | '—')) {
            // One more note on the same vowel.
            if let Some(s) = last.filter(|s| n.0 < s.end + BREATH) {
                s.end = n.1;
            }
            continue;
        }
        let part = text.trim_start_matches('-').trim_end_matches('-');
        if part.is_empty() {
            // Only phones: a drum, or a noise.
            (goes_on, fresh) = (false, true);
            continue;
        }
        let s = Syllable { text: part.into(), start: n.0, end: n.1, way, up: n.2 as f32 };
        let joined = goes_on || text.starts_with('-');
        goes_on = text.ends_with('-');
        let rested = last.as_ref().is_some_and(|l| n.0 > l.end + 0.1);
        let ends = last.is_none_or(|l| n.0 > l.end + BREATH || l.text.ends_with(['.', '?', '!', ';', ':']));
        // Poets begin a line with a capital, and call themselves by one.
        let capital = part.starts_with(char::is_uppercase) && part != "I" && !part.starts_with("I'") && !part.starts_with("I’");
        let begins = capital || part == "I" && rested;
        let new = !joined && (ends || begins && phrases.last().is_some_and(|p| letters_in(p) >= LEAST));
        fresh = false;
        match phrases.last_mut() {
            Some(p) if !new && !p.is_empty() => match p.last_mut().filter(|_| joined) {
                Some(w) => w.push(s),
                None => p.push(vec![s]),
            },
            _ => phrases.push(vec![vec![s]]),
        }
    }
    let mut out: Vec<Line> = Vec::new();
    for p in phrases {
        broken(p, &mut |words| {
            let ends = |w: &[Vec<Syllable>]| Some((w.first()?.first()?.start, w.last()?.last()?.end));
            if let Some((start, end)) = ends(&words) {
                out.push(Line { lane: 0, start, end, words });
            }
        });
    }
    for l in &mut out {
        let keys = || l.words.iter().flatten().map(|s| s.up);
        let (lo, hi) = (keys().fold(f32::MAX, f32::min), keys().fold(f32::MIN, f32::max));
        let half = ((hi - lo) * 0.5).max(3.0);
        for s in l.words.iter_mut().flatten() {
            s.up = (s.up - (lo + hi) * 0.5) / half;
        }
    }
    out
}

fn letters_in(words: &[Vec<Syllable>]) -> usize {
    words.iter().map(|w| 1 + w.iter().map(|s| s.text.chars().count()).sum::<usize>()).sum()
}

/// What is too long for a line becomes several: where there is a comma or a
/// rest, and neither side gets too short.
fn broken(mut words: Vec<Vec<Syllable>>, out: &mut impl FnMut(Vec<Vec<Syllable>>)) {
    let all = letters_in(&words) as f32;
    if all <= MOST as f32 || words.len() < 2 {
        return out(words);
    }
    let cost = |i: usize| {
        let (Some(a), Some(b)) = (words[i - 1].last(), words[i].first()) else { return f32::MAX };
        let uneven = (letters_in(&words[..i]) as f32 * 2.0 - all).abs();
        // Little words belong to what comes.
        let little = words[i - 1].len() == 1 && ["a", "the", "an", "of", "to", "and", "my", "in", "your", "so"].contains(&a.text.as_str());
        uneven + if little { 16.0 } else { 0.0 } - if a.text.ends_with(',') { 26.0 } else { 0.0 } - (b.start - a.end).clamp(0.0, 0.5) * 60.0
    };
    let at = (1..words.len()).min_by(|a, b| cost(*a).total_cmp(&cost(*b))).unwrap_or(1);
    let rest = words.split_off(at);
    broken(words, out);
    broken(rest, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sing(words: &[(f32, f32, &str)]) -> Vec<Line> {
        lines(&words.iter().map(|w| (w.0, w.1, 60, 0.8, w.2.to_string())).collect::<Vec<_>>())
    }

    #[test]
    fn syllables_become_words_and_lines() {
        let l = sing(&[(0.0, 0.4, "Hel-"), (0.4, 0.8, "lo"), (0.8, 1.2, "-"), (1.2, 1.5, "(there)"), (1.5, 1.9, "you."), (2.0, 2.4, "Next!"), (4.0, 4.2, "[B AH]"), (4.3, 4.6, "one"), (4.7, 5.0, "wait[W EH Y T].")]);
        let text: Vec<String> = l.iter().map(Line::text).collect();
        assert_eq!(text, ["Hello there you.", "Next!", "one wait."]);
        assert_eq!(l[0].words[0].len(), 2);
        // The held note belongs to its syllable.
        assert_eq!(l[0].words[0][1].end, 1.2);
        assert!(l[0].words[1][0].way.has(Way::WHISPER));
        assert!(l[1].words[0][0].way.has(Way::BELT));
    }

    #[test]
    fn every_demo_has_something_to_show() {
        for song in innards_content::songs::SONGS {
            let p = (song.build)();
            let s = Score::of(&p);
            assert!(s.is_of(&p));
            assert!(s.lanes.len() > 3, "{}", song.id);
            assert!(!s.turns.is_empty() || s.lanes.iter().all(|l| l.mouth.is_some()), "{} has nobody in the middle", song.id);
            for l in &s.lanes {
                assert!(l.hits.iter().all(|h| (-0.01..=1.01).contains(&h.up) && h.end >= h.start), "{} {}", song.id, l.name);
            }
            for l in s.lines.iter().chain(&s.others) {
                let text = l.text();
                assert!(!text.contains(['[', ']', '*', '^', '~', '\\', '>', '(', ')', '"']) && !text.ends_with('-'), "{}: {text}", song.id);
                assert!(text.chars().count() < MOST + 16, "{}: {text}", song.id);
                assert!(l.start < l.end && s.lanes[l.lane].mouth.is_some());
            }
        }
    }
}
