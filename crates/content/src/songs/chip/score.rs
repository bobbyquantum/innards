//! What is played.
//!
//! Everything is written in D and moved elsewhere as a whole. The changes
//! climb: D–G, Em–A, F–Gm, each pair one step higher, so that the peaks of
//! the tune go A B C C♯ D. The anthem was written over the same changes:
//! it comes second and in B♭, and nobody need notice until both are played
//! at once at the end.

use crate::compose::*;
use innards_song::{Note, beats};

/// Chord symbols with their lengths in beats.
pub type Changes = &'static [(&'static str, f64)];

pub const TUNE: Changes = &[
    ("D", 4.0), ("G", 4.0), ("Em7", 4.0), ("A", 4.0), ("F", 4.0), ("Gm7", 4.0), ("Em7", 2.0), ("A7", 2.0), ("D", 4.0),
];
/// Ends on the dominant of B♭.
pub const TUNE_OUT: Changes = &[
    ("D", 4.0), ("G", 4.0), ("Em7", 4.0), ("A", 4.0), ("F", 4.0), ("Gm7", 4.0), ("Em7", 2.0), ("A7", 2.0), ("D", 2.0), ("F7", 2.0),
];
/// The anthem's way back: a major third up, which from B♭ is D.
pub const ANTHEM_OUT: Changes = &[
    ("D", 4.0), ("G", 4.0), ("Em7", 4.0), ("A", 4.0), ("F", 4.0), ("Gm7", 4.0), ("Em7", 2.0), ("A7", 2.0), ("D", 2.0), ("C#7", 2.0),
];
/// The last time, the pairs don't stop climbing: A♭ and B♭ minor as well.
pub const TUNE_LONG: Changes = &[
    ("D", 4.0), ("G", 4.0), ("Em7", 4.0), ("A", 4.0), ("F", 4.0), ("Gm7", 4.0), ("Ab", 4.0), ("Bbm7", 4.0), ("Em7", 2.0), ("A7", 2.0), ("D", 4.0),
];
/// One flight of stairs: two bars of seven eighths.
pub const FLIGHT: Changes = &[("D", 3.5), ("G", 3.5)];
/// The tender version, in D♭. G♭ minor puts a flat sixth under the last bars.
pub const TENDER: Changes = &[
    ("Dbmaj7", 4.0), ("Bbm7", 4.0), ("Gbmaj7", 4.0), ("Ebm7", 4.0), ("Gbmaj7", 4.0), ("F7", 4.0), ("Bbm7", 2.0), ("Gbm6", 2.0), ("Ab7sus4", 2.0), ("Ab7", 2.0),
];
/// The A♭ that is left over: seventh chord on itself, then a semitone up.
pub const ZOOM_OUT: Changes = &[("Ab7", 4.0), ("A7", 4.0)];
/// The second time nobody moves: the A♭ was the G♯ of E major all along.
pub const SAME_NOTE: Changes = &[("Ab7", 4.0), ("B13", 4.0)];
/// ♭VI ♭VII I in E.
pub const TAG: Changes = &[("C", 4.0), ("D", 4.0), ("E", 6.0)];

// ---- tunes ----------------------------------------------------------------------------

/// Two bars of the idea: long short long short, then a stumble down.
const IDEA: &str = "f#5:1.5! d5:.5 a5:1.5! g5:.5 | f#5:.5 e5 d5 e5:1 b4:1.5";

pub fn tune() -> Notes {
    mel(IDEA)
        .then(8.0, mel(IDEA_IN_E))
        .then(16.0, mel(IDEA).up(3))
        .then(24.0, mel("e5:.5 g5 b5:1! a5:.5 b5 c#6:1 | d6:1.5! a5:.5 f#5 a5 d5:1"))
}
const IDEA_IN_E: &str = "g5:1.5! e5:.5 b5:1.5! a5:.5 | g5:.5 f#5 e5 f#5:1 c#5:1.5";

/// The same with a last bar that tips over into B♭.
pub fn tune_out() -> Notes {
    tune().cut(0.0, 28.0).then(28.0, mel("d6:1.5! c6:.5 a5 f5 c5 eb5"))
}

pub fn tune_long() -> Notes {
    tune().cut(0.0, 24.0).then(24.0, mel(IDEA).up(6)).then(32.0, tune().cut(24.0, 32.0))
}

/// The idea with a step missing: seven eighths to the bar.
pub fn flight() -> Notes {
    mel("f#5:1! d5:.5 a5:1.5! g5:.5 | f#5:.5 e5 d5 e5:1 b4:1")
}

/// The four flights, each a major third from the last, and so back in the
/// first key after three.
pub const DOWN: [i32; 4] = [0, -4, -8, -12];
pub const UP: [i32; 4] = [-4, 0, 4, 8];

/// Four flights of a part, moved by so many semitones each.
pub fn stairs(part: Notes, floors: [i32; 4]) -> Notes {
    floors.into_iter().enumerate().flat_map(|(i, up)| part.clone().up(up).at(7.0 * i as f64)).collect()
}

/// Broad and stubborn; fits under [`tune`] bar for bar.
pub fn anthem() -> Notes {
    mel("d5:1.5! d5:.5 d5:1 a5:1 | b5:1.5! a5:.5 g5:2 | e5:1.5! e5:.5 e5:1 b5:1 | c#6:1.5! b5:.5 a5:2
         f5:1.5! f5:.5 f5:1 c6:1 | d6:1.5! c6:.5 bb5:2 | b5:1 e6! d6 c#6 | d6:3 .:1")
}

pub fn anthem_out() -> Notes {
    anthem().cut(0.0, 28.0).then(28.0, mel("d6:2 c#6:.5 g#5 f5 g#5"))
}

pub fn anthem_long() -> Notes {
    anthem()
        .cut(0.0, 24.0)
        .then(24.0, mel("ab5:1.5! ab5:.5 ab5:1 eb6:1 | f6:1.5! eb6:.5 db6:2"))
        .then(32.0, anthem().cut(24.0, 32.0))
}

/// The idea at half speed, then an answer that sinks by semitones: B♭, A, A♭.
pub fn tender() -> Notes {
    mel("f5:3 db5:1 | ab5:3 gb5:1 | f5:1 eb5 db5 eb5:2 bb4:3 | bb5:3 ab5:1 | gb5:1 f5 eb5:2 | db5:1.5 bb4:.5 a4:2 | ab4:4")
}

/// A fifth voice below the tune, moving when it holds.
pub fn under_tune() -> Notes {
    mel("d5:1.5 a4:.5 f#5:1.5 e5:.5 | d5:.5 b4 g4 b4:1 g4:1.5 | b4:1.5 g4:.5 g5:1.5 f#5:.5 | e5:.5 c#5 a4 c#5:1 a4:1.5
         f5:1.5 c5:.5 a5:1.5 g5:.5 | f5:.5 d5 bb4 d5:1 bb4:1.5 | b4:.5 e5 g5:1 f#5:.5 g5 a5:1 | f#5:1.5 d5:.5 a4 d5 f#4:1")
}

pub fn under_tune_long() -> Notes {
    under_tune().cut(0.0, 24.0).then(24.0, under_tune().cut(16.0, 24.0).up(3)).then(32.0, under_tune().cut(24.0, 32.0))
}

/// The chip gets its solo: the same eight bars at four times the speed.
pub fn solo() -> Notes {
    mel("d5:.25! f#5 a5 d6 a5 f#5 d5 a4 | b4:.5 d5:.25 e5 f#5:.5! a5
         b5:.75! a5:.25 g5:.5 d5 | g5:.25 a5 b5 d6! b5:.5 g5
         e5:.25! g5 b5 e6 b5 g5 e5 b4 | d5:.5 e5:.25 f#5 g5:.5! b5
         c#6:.75! b5:.25 a5:.5 e5 | a5:.25 g5 f#5 e5 c#5:1
         f5:.25! a5 c6 f6 c6 a5 f5 c5 | f5:.75! e5:.25 f5:.5 a5
         bb5:.75! a5:.25 g5:.5 d5 | f5:.25 g5 bb5 d6! bb5:.5 g5
         e5:.25! g5 b5 d6 b5 g5 e5 d5 | c#5! e5 g5 a5 c#6 e6 c#6 a5
         d6:1! .:.5 a5:.5 | c6:.25! a5 f5 eb5 c5 eb5 f5 a5")
}

/// Runs in the holes of the anthem, above it.
pub fn garlands() -> Notes {
    mel("d5:.25 g5 b5 d6! b5 g5 b5 d6")
        .at(6.0)
        .with(mel("e5:.25 a5 c#6 e6! c#6 a5 c#6 e6").at(14.0))
        .with(mel("d5:.25 g5 bb5 d6! bb5 g5 bb5 d6").at(22.0))
        .with(mel("d5:.25 f#5 a5 d6! a5 f#5 a5 d6").at(30.0))
}

/// A long line for the strings against the anthem: it falls where that climbs.
pub fn against_anthem() -> Notes {
    mel("f#5:2 e5:1 d5 | d5:2 b4:1 d5 | b5:2 g5:1 e5 | e5:2 c#5:1 e5 | a5:2 g5:1 f5 | f5:2 d5:1 f5 | g5:2 g5:1 e5 | f#5:4")
}

/// The flight a sixth lower, for a second voice.
pub fn under_flight() -> Notes {
    mel("d5:1 a4:.5 f#5:1.5 e5:.5 | d5:.5 b4 g4 b4:1 g4:1")
}

/// Brass over the last three bars, the head of the anthem on C, D and E.
pub fn tag() -> Notes {
    mel("c5:1.5! c5:.5 c5:1 g5 | d5:1.5! d5:.5 d5:1 a5 | b5:6!")
}

// ---- harmony ----------------------------------------------------------------------------

pub fn starts(c: Changes) -> impl Iterator<Item = (&'static str, f64, f64)> {
    c.iter().scan(0.0, |at, (sym, len)| {
        let start = *at;
        *at += len;
        Some((*sym, start, *len))
    })
}

pub fn voices(c: Changes, center: u8) -> Vec<Vec<u8>> {
    let names: Vec<_> = c.iter().map(|x| x.0).collect();
    voice_lead(&names, center)
}

/// Held chords, voice-led.
pub fn pad(c: Changes, center: u8, vel: f32) -> Notes {
    starts(c)
        .zip(&voices(c, center))
        .flat_map(|((_, at, len), keys)| keys.iter().map(move |k| Note::new(at, len * 0.98, *k, vel)))
        .collect()
}

/// One note per chord, the lowest of its voicing; the rest is in [`tables`].
/// `rhythm` is a step pattern in sixteenths, each hit held for `len` beats.
pub fn table_chords(c: Changes, center: u8, rhythm: &str, len: f64) -> Notes {
    let v = voices(c, center);
    let total: f64 = c.iter().map(|x| x.1).sum();
    let steps = rhythm.chars().filter(|c| *c != ' ').count() as f64 / 4.0;
    let mut hits = grid(rhythm, 0, 0.25).times((total / steps).ceil() as usize, steps).cut(0.0, total);
    for n in &mut hits {
        let at = n.start as f64 / 960.0;
        let i = starts(c).position(|(_, s, l)| at >= s && at < s + l).unwrap_or(0);
        n.key = v[i][0];
        n.len = beats(len);
    }
    hits
}

/// What the arpeggio table must say for each chord: (beat, how many notes,
/// steps 2, 3 and 4).
pub fn tables(c: Changes, center: u8) -> Vec<(f64, f32, [f32; 3])> {
    starts(c)
        .zip(&voices(c, center))
        .map(|((_, at, _), k)| {
            let up = |i: usize| (k[i % k.len()] as i32 + 12 * (i / k.len()) as i32 - k[0] as i32) as f32;
            (at, k.len().min(4) as f32, [up(1), up(2), up(3)])
        })
        .collect()
}

/// Broken chords; `order` counts chord tones upwards.
pub fn broken(c: Changes, center: u8, step: f64, order: &[usize]) -> Notes {
    let v = voices(c, center);
    let mut out = Vec::new();
    for ((_, at, len), keys) in starts(c).zip(&v) {
        for i in 0..(len / step).round() as usize {
            // The pattern keeps running over the chord changes.
            let n = (at / step).round() as usize + i;
            let tone = order[n % order.len()];
            let key = keys[tone % keys.len()] + 12 * (tone / keys.len()) as u8;
            let vel = if n.is_multiple_of(4) { 0.8 } else { 0.6 };
            out.push(Note::new(at + i as f64 * step, step * 0.92, key, vel));
        }
    }
    out
}

/// One channel doing two jobs: broken chords, and in between, wherever the
/// tune struck a note three sixteenths ago, a quiet echo of it.
pub fn weave(chords: Notes, tune: &Notes) -> Notes {
    chords
        .into_iter()
        .map(|n| match tune.iter().find(|t| t.start + beats(0.75) == n.start && t.len >= beats(0.75)) {
            Some(t) => Note { key: t.key, vel: 0.42, len: beats(0.4), ..n },
            None => n,
        })
        .collect::<Notes>()
        .breathe()
}

pub trait Breathe {
    /// Nobody plays between these two beats, and nothing rings into them.
    fn hush(self, from: f64, to: f64) -> Notes;
    /// No note runs into the next one, except into a slide.
    fn breathe(self) -> Notes;
}

impl Breathe for Notes {
    fn hush(mut self, from: f64, to: f64) -> Notes {
        let (from, to) = (beats(from), beats(to));
        self.retain(|n| !(from..to).contains(&n.start));
        for n in self.iter_mut().filter(|n| n.start < from) {
            n.len = n.len.min(from - n.start);
        }
        self
    }
    fn breathe(mut self) -> Notes {
        self.sort_by_key(|n| n.start);
        for i in 1..self.len() {
            let next = (self[i].start, self[i].slide);
            // About a frame of silence, so that the next note strikes.
            let end = if next.1 { next.0 } else { next.0 - 24 };
            let n = &mut self[i - 1];
            if n.start < next.0 {
                n.len = n.len.min((end - n.start).max(60));
            }
        }
        self
    }
}

/// A bass line from a step pattern in sixteenths: `R` root, `O` octave, `5`
/// fifth, lower case softer, `A` a semitone below the next root, `.` rests.
/// Every note lasts to the next, times `gate`.
pub fn bass(c: Changes, center: f32, pattern: &str, gate: f64) -> Notes {
    let steps: Vec<char> = pattern.chars().filter(|c| !c.is_whitespace()).collect();
    let roots: Vec<u8> = c.iter().map(|x| nearest(chord(x.0).0, center)).collect();
    let mut out: Notes = Vec::new();
    for (i, (_, at, len)) in starts(c).enumerate() {
        let (root, next) = (roots[i], roots[(i + 1) % roots.len()]);
        for k in 0..(len * 4.0) as usize {
            let step = (at * 4.0) as usize + k;
            // An approach only makes sense right before the change.
            let last = k as f64 >= len * 4.0 - 2.0;
            let (key, vel) = match steps[step % steps.len()] {
                'R' => (root, 0.95),
                'r' => (root, 0.7),
                'O' => (root + 12, 0.88),
                'o' => (root + 12, 0.62),
                '5' => (root + 7, 0.78),
                'A' if last => (next - 1, 0.8),
                'A' => (root + 7, 0.75),
                _ => continue,
            };
            out.push(Note::new(at + k as f64 * 0.25, 0.25, key, vel));
        }
    }
    let end = beats(c.iter().map(|x| x.1).sum());
    for i in 0..out.len() {
        let until = out.get(i + 1).map_or(end, |n| n.start);
        out[i].len = ((until - out[i].start) as f64 * gate) as i64;
    }
    out
}

/// Chords struck in a rhythm of sixteenths, two bars or as many as given.
pub fn stabs(c: Changes, center: u8, rhythm: &str, len: f64) -> Notes {
    let v = voices(c, center);
    let lead = table_chords(c, center, rhythm, len);
    lead.iter()
        .flat_map(|n| {
            let at = n.start as f64 / 960.0;
            let i = starts(c).position(|(_, s, l)| at >= s && at < s + l).unwrap_or(0);
            v[i].iter().map(move |k| Note { key: *k, ..n.clone() }).collect::<Notes>()
        })
        .collect()
}

// ---- drums ------------------------------------------------------------------------------

pub const KICK: u8 = 36;
pub const SNARE: u8 = 38;
pub const HAT: u8 = 42;
pub const OPEN: u8 = 46;
pub const CRASH: u8 = 49;
pub const RIDE: u8 = 51;

/// `bars` bars of a pattern in sixteenths; the last bar may differ.
pub fn beat(key: u8, bars: usize, pattern: &str, last: Option<&str>) -> Notes {
    let steps = pattern.chars().filter(|c| !c.is_whitespace() && *c != '|').count() as f64 / 4.0;
    let total = bars as f64 * 4.0;
    let all = grid(pattern, key, 0.25).times((total / steps).ceil() as usize, steps).cut(0.0, total);
    match last {
        Some(l) => all.cut(0.0, total - 4.0).then(total - 4.0, grid(l, key, 0.25)),
        None => all,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(c: Changes, beat: f64) -> &'static str {
        starts(c).find(|(_, s, l)| beat >= *s && beat < s + l).expect("within the changes").0
    }

    #[test]
    fn tunes_fit_their_chords() {
        for (name, tune, changes) in [
            ("tune", tune(), TUNE),
            ("tune out", tune_out(), TUNE_OUT),
            ("tune long", tune_long(), TUNE_LONG),
            ("under", under_tune(), TUNE),
            ("under long", under_tune_long(), TUNE_LONG),
            ("anthem", anthem(), TUNE),
            ("anthem out", anthem_out(), ANTHEM_OUT),
            ("anthem long", anthem_long(), TUNE_LONG),
            ("against", against_anthem(), TUNE),
            ("solo", solo(), TUNE_OUT),
            ("garlands", garlands(), TUNE),
            ("flight", flight(), FLIGHT),
            ("tender", tender(), TENDER),
            ("tag", tag(), TAG),
        ] {
            let total: f64 = changes.iter().map(|x| x.1).sum();
            assert!(tune.iter().all(|n| n.end() <= beats(total)), "{name} is too long");
            // Nothing that rests may lie a semitone above a chord tone, unless
            // it is a suspension and falls onto it next.
            for (i, n) in tune.iter().enumerate().filter(|(_, n)| n.len >= beats(1.0)) {
                let sym = at(changes, n.start as f64 / 960.0);
                let (_, pcs) = chord(sym);
                let pc = n.key % 12;
                let clash = !pcs.contains(&pc) && pcs.contains(&((pc + 11) % 12));
                let resolves = tune.get(i + 1).is_some_and(|next| next.key + 1 == n.key);
                assert!(!clash || resolves, "{name}: {} over {sym} at beat {}", n.key, n.start as f64 / 960.0);
            }
        }
    }

    /// The point of the finale: tune, anthem and the lines around them agree
    /// at every moment.
    #[test]
    fn the_lines_of_the_finale_fit_each_other() {
        let line = || against_anthem();
        for (a, b) in [
            (tune(), anthem()),
            (tune_long(), anthem_long()),
            (under_tune(), anthem()),
            (under_tune_long(), anthem_long()),
            (under_tune(), tune()),
            (line(), anthem()),
            (line(), tune()),
            (line(), under_tune()),
        ] {
            for x in &a {
                for y in b.iter().filter(|y| y.start < x.end() && x.start < y.end()) {
                    let together = x.end().min(y.end()) - x.start.max(y.start);
                    let apart = (x.key as i32 - y.key as i32).rem_euclid(12);
                    let rub = apart == 1 || apart == 11;
                    assert!(!rub || together <= beats(0.5), "{} against {} at {}", x.key, y.key, x.start as f64 / 960.0);
                }
            }
        }
    }

    #[test]
    fn the_basement_is_where_it_should_be() {
        let low = bass(TUNE, 38.0, "R", 1.0);
        assert!(low.iter().all(|n| (33..=43).contains(&n.key)), "{low:?}");
    }
}
