//! Writing for a guitar the way a guitarist thinks: strings and frets, a hand
//! that picks, a hand that strums, and notes that ring until something else
//! happens on their string.
//!
//! ```ignore
//! let g = STANDARD.shape("320033");             // low string first, x = not played
//! let mut t = Take::new(STANDARD);
//! t.pick(0.0, 0.5, g, "b!+1 3 2 1 2>3 3");      // strings, one group per step
//! t.strum(3.0, 0.5, g, "D . d u x u");          // down, up, dead strings
//! let notes = t.notes(12.0, 104.0, &THUMB_AND_FINGERS);
//! ```

use innards_dsp::Rng;
use innards_song::{Note, beats};

use crate::compose::Notes;

/// Open strings, low to high.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Neck(pub [u8; 6]);

pub const STANDARD: Neck = Neck([40, 45, 50, 55, 59, 64]);
pub const OPEN_D: Neck = Neck([38, 45, 50, 54, 57, 62]);
/// Five strings, the fifth a short drone; the sixth place is empty.
pub const BANJO: Neck = Neck([0, 67, 50, 55, 59, 62]);
/// Four pairs, in the places of the four high strings.
pub const MANDOLIN: Neck = Neck([0, 0, 55, 62, 69, 76]);
pub const OPEN_G: Neck = Neck([38, 43, 50, 55, 59, 62]);

/// The fret on each string, low to high; `None` is not played.
pub type Shape = [Option<u8>; 6];

impl Neck {
    /// `"x32010"`; letters go on after 9: `a` is the tenth fret.
    pub fn shape(self, text: &str) -> Shape {
        assert_eq!(text.len(), 6, "`{text}` needs six strings");
        let mut frets = text.chars().map(|c| if c == 'x' { None } else { Some(c.to_digit(20).unwrap_or_else(|| panic!("`{c}` in `{text}`")) as u8) });
        std::array::from_fn(|_| frets.next().flatten())
    }
    /// A whole shape moved up the neck like a barre.
    pub fn capo(self, fret: u8) -> Neck {
        Neck(self.0.map(|k| k + fret))
    }
}

/// One thing that happens on one string.
#[derive(Clone, Debug)]
struct Pluck {
    at: f64,
    /// 0 is the lowest string.
    string: usize,
    fret: u8,
    vel: f32,
    /// Fretted while sounding: hammer-on, pull-off or slide.
    slide: bool,
    /// Plucks that belong together shift together.
    group: usize,
    /// Seconds after its group, for the way across the strings.
    spread: f64,
    /// Beats after which it is stopped whatever happens.
    most: f64,
}

/// A player's habits.
pub struct Touch {
    /// Milliseconds behind the beat; negative pushes.
    pub late: f64,
    pub loose: f64,
    pub uneven: f32,
    pub seed: u64,
}

/// Everything one guitar plays in a part.
#[derive(Clone)]
pub struct Take {
    neck: Neck,
    plucks: Vec<Pluck>,
    groups: usize,
    /// Moments when the hand leaves the strings and all is quiet.
    stops: Vec<f64>,
    /// When the left hand takes hold of what.
    grips: Vec<(f64, Shape)>,
}

/// Furthest a hand reaches, in frets.
const STRETCH: u8 = 4;

impl Take {
    pub fn new(neck: Neck) -> Self {
        Self { neck, plucks: Vec::new(), groups: 0, stops: Vec::new(), grips: Vec::new() }
    }

    /// Fingers: one group of strings per step, separated by spaces. A string
    /// is its number (1 is the highest) or `b`, the lowest of the shape, and
    /// `a`, the next one up. `+` joins strings played together, `=5` takes
    /// another fret, `>2` goes on to a fret without plucking halfway through
    /// the step, `!` and `?` are louder and softer, `.` waits.
    pub fn pick(&mut self, at: f64, step: f64, shape: Shape, pattern: &str) -> &mut Self {
        self.grips.push((at, shape));
        let played: Vec<usize> = (0..6).filter(|i| shape[*i].is_some()).collect();
        for (i, group) in pattern.split_whitespace().filter(|g| *g != "|").enumerate() {
            let start = at + i as f64 * step;
            if group == "." {
                continue;
            }
            self.groups += 1;
            for (n, part) in group.split('+').enumerate() {
                let mut c = part.chars().peekable();
                let string = match c.next() {
                    Some('b') => played[0],
                    Some('a') => played[1],
                    Some(d @ '1'..='6') => 6 - d.to_digit(10).unwrap_or(1) as usize,
                    _ => panic!("no string in `{part}` ({pattern})"),
                };
                let mut fret = shape[string];
                // The thumb is heavier than the fingers.
                let mut vel: f32 = if string < 3 { 0.66 } else { 0.6 };
                let mut then = Vec::new();
                while let Some(sign) = c.next() {
                    let mut number = || {
                        let mut n = String::new();
                        while let Some(d) = c.next_if(char::is_ascii_digit) {
                            n.push(d);
                        }
                        n.parse::<u8>().unwrap_or_else(|_| panic!("no fret in `{part}`"))
                    };
                    match sign {
                        '=' => fret = Some(number()),
                        '>' => then.push(number()),
                        '!' => vel += 0.2,
                        '?' => vel -= 0.17,
                        _ => panic!("`{sign}` in `{part}` ({pattern})"),
                    }
                }
                let fret = fret.unwrap_or_else(|| panic!("string {} is not in the shape ({pattern})", 6 - string));
                // A finger that is only passing through soon lifts again.
                let last = then.last().copied().unwrap_or(fret);
                let most = if last > 0 && shape[string] != Some(last) { 2.5 * step } else { f64::MAX };
                let base = Pluck { at: start, string, fret, vel, slide: false, group: self.groups, spread: n as f64 * 0.004, most };
                let share = step / (then.len() + 1) as f64;
                for (k, f) in then.into_iter().enumerate() {
                    // Fingers come down in time, not halfway to the next step.
                    self.plucks.push(Pluck { at: start + share * (k + 1) as f64, fret: f, vel: vel * 0.95, slide: true, ..base.clone() });
                }
                self.plucks.push(base);
            }
        }
        self
    }

    /// The other way of playing: `D` and `U` are strokes down and up, `d` and
    /// `u` soft ones, `B` only the bass strings, `x` strings that the left
    /// hand holds dead, `C` a chop that is let go at once, `.` waits. Going down the pick meets the low strings
    /// first; going up the high ones, and it rarely gets to the lowest.
    pub fn strum(&mut self, at: f64, step: f64, shape: Shape, pattern: &str) -> &mut Self {
        self.grips.push((at, shape));
        for (i, c) in pattern.chars().filter(|c| !c.is_whitespace() && *c != '|').enumerate() {
            let (vel, up, dead, from) = match c {
                'D' => (0.78, false, false, 0),
                'd' => (0.56, false, false, 0),
                'B' => (0.7, false, false, 0),
                'U' => (0.64, true, false, 2),
                'u' => (0.44, true, false, 3),
                'C' => (0.74, false, false, 0),
                'x' => (0.34, i % 2 == 1, true, 0),
                '.' => continue,
                _ => panic!("`{c}` in a strum"),
            };
            self.groups += 1;
            let mut strings: Vec<usize> = (0..6).filter(|s| shape[*s].is_some()).collect();
            if c == 'B' {
                strings.truncate(2);
            }
            strings.retain(|s| *s >= from || !up);
            if up {
                strings.reverse();
            }
            // A hard stroke is a fast one.
            let pace = 0.0135 - 0.0085 * vel as f64;
            for (n, string) in strings.iter().enumerate() {
                let fade = if up { 1.0 - 0.09 * n as f32 } else { 0.9 + 0.025 * n as f32 };
                self.plucks.push(Pluck {
                    at: at + i as f64 * step,
                    string: *string,
                    fret: shape[*string].unwrap_or(0),
                    vel: vel * fade,
                    slide: false,
                    group: self.groups,
                    spread: n as f64 * pace,
                    most: if dead { 0.04 } else if c == 'C' { 0.13 } else { f64::MAX },
                });
            }
        }
        self
    }

    /// A single line on given strings: `(beat, string 1–6, fret, velocity)`.
    pub fn line(&mut self, at: f64, notes: &[(f64, u8, u8, f32)]) -> &mut Self {
        for &(beat, string, fret, vel) in notes {
            self.groups += 1;
            self.plucks.push(Pluck { at: at + beat, string: 6 - string as usize, fret, vel: vel.abs(), slide: vel < 0.0, group: self.groups, spread: 0.0, most: f64::MAX });
        }
        self
    }

    /// Both hands off the strings.
    pub fn stop(&mut self, at: f64) -> &mut Self {
        self.stops.push(at);
        self
    }

    /// Louder and softer over time: (beat, factor), straight in between.
    pub fn shape_level(&mut self, points: &[(f64, f32)]) -> &mut Self {
        for p in &mut self.plucks {
            let next = points.iter().position(|q| q.0 > p.at).unwrap_or(points.len());
            let k = match (next.checked_sub(1).map(|i| points[i]), points.get(next)) {
                (Some(a), Some(b)) => a.1 + (b.1 - a.1) * ((p.at - a.0) / (b.0 - a.0)) as f32,
                (Some(a), None) => a.1,
                (None, b) => b.map_or(1.0, |b| b.1),
            };
            p.vel = (p.vel * k).clamp(0.03, 1.0);
        }
        self
    }

    /// The notes, each as long as its string is left alone, at most until
    /// `end`. Panics where no hand could play it.
    pub fn notes(&self, end: f64, bpm: f64, who: &Touch) -> Notes {
        let per_ms = bpm / 60_000.0;
        let mut plucks = self.plucks.clone();
        plucks.sort_by(|a, b| a.at.total_cmp(&b.at).then(a.string.cmp(&b.string)));
        let mut rng = Rng::new(who.seed);
        let mut human: std::collections::HashMap<usize, (f64, f32)> = Default::default();
        for p in &mut plucks {
            let (off, touch) = *human.entry(p.group).or_insert_with(|| ((who.late + rng.bipolar() as f64 * who.loose) * per_ms, 1.0 + rng.bipolar() * who.uneven));
            p.at = (p.at + off + p.spread * 1000.0 * per_ms).max(0.0);
            p.vel = (p.vel * touch * (1.0 + rng.bipolar() * 0.04)).clamp(0.03, 1.0);
        }
        plucks.sort_by(|a, b| a.at.total_cmp(&b.at));
        self.playable(&plucks);
        let mut out = Notes::new();
        for (i, p) in plucks.iter().enumerate() {
            let again = plucks[i + 1..].iter().find(|q| q.string == p.string).map_or(end, |q| q.at);
            // A new chord takes the fingers off the old one; open strings
            // ring on unless they are now held down.
            let lifted = self
                .grips
                .iter()
                .filter(|(at, hold)| *at > p.at + 0.01 && hold[p.string] != Some(p.fret) && (p.fret > 0 || hold[p.string].is_some()))
                .map(|g| g.0)
                .fold(end, f64::min);
            let stop = self.stops.iter().copied().filter(|s| *s > p.at).fold(end, f64::min);
            let off = again.min(stop).min(lifted).min(p.at + p.most).min(end);
            let (start, stop) = (beats(p.at), beats(off));
            if stop > start {
                let mut n = Note::new(0.0, 1.0, self.neck.0[p.string] + p.fret, p.vel);
                (n.start, n.len, n.slide) = (start, stop - start, p.slide);
                out.push(n);
            }
        }
        out
    }

    /// Four fingers, one per string or laid across, no further apart than a
    /// hand is wide. Looks at what is struck within one quick movement.
    fn playable(&self, plucks: &[Pluck]) {
        for (i, p) in plucks.iter().enumerate() {
            let mut frets: Vec<u8> = Vec::new();
            for q in plucks[i..].iter().take_while(|q| q.group == p.group) {
                if q.fret > 0 {
                    frets.push(q.fret);
                }
            }
            let (lo, hi) = (frets.iter().min().copied().unwrap_or(0), frets.iter().max().copied().unwrap_or(0));
            assert!(hi - lo <= STRETCH, "beat {:.2}: frets {frets:?} are too far apart", p.at);
            let above = frets.iter().filter(|f| **f > lo).count();
            assert!(frets.len() <= 4 || above <= 3, "beat {:.2}: frets {frets:?} need more fingers than there are", p.at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STIFF: Touch = Touch { late: 0.0, loose: 0.0, uneven: 0.0, seed: 1 };

    #[test]
    fn strings_ring_until_they_are_played_again() {
        // The hammered D is not part of the chord: that finger lifts again.
        let mut t = Take::new(STANDARD);
        t.pick(0.0, 1.0, STANDARD.shape("x32010"), "b 2 . 2>3 b");
        let n = t.notes(8.0, 60.0, &STIFF);
        let got: Vec<_> = n.iter().map(|n| (n.start / 96, n.end() / 96, n.key, n.slide)).collect();
        assert_eq!(got, [(0, 40, 48, false), (10, 30, 60, false), (30, 35, 60, false), (35, 60, 62, true), (40, 80, 48, false)]);
    }

    #[test]
    fn a_new_chord_lifts_the_fingers_of_the_old_one() {
        let mut t = Take::new(STANDARD);
        t.pick(0.0, 1.0, STANDARD.shape("xx0232"), "4+3+2+1").pick(2.0, 1.0, STANDARD.shape("x02210"), "5");
        let ends: Vec<_> = t.notes(4.0, 60.0, &STIFF).iter().map(|n| (n.key, n.end() / 960)).collect();
        // D is let go for E, A stays under its finger, D and F# are lifted.
        assert_eq!(ends, [(50, 2), (57, 4), (62, 2), (66, 2), (45, 4)]);
    }

    #[test]
    fn strokes_cross_the_strings_both_ways() {
        let mut t = Take::new(STANDARD);
        t.strum(0.0, 1.0, STANDARD.shape("320033"), "DU");
        let n = t.notes(2.0, 60.0, &STIFF);
        let (down, up): (Vec<_>, Vec<_>) = n.iter().partition(|n| n.start < 480);
        assert!(down.len() == 6 && down.windows(2).all(|w| w[0].start < w[1].start && w[0].key < w[1].key));
        assert!(up.len() == 4 && up.windows(2).all(|w| w[0].start < w[1].start && w[0].key > w[1].key));
    }

    #[test]
    #[should_panic(expected = "too far apart")]
    fn hands_have_a_size() {
        Take::new(STANDARD).strum(0.0, 1.0, STANDARD.shape("1xxx7x"), "D").notes(1.0, 60.0, &STIFF);
    }
}
