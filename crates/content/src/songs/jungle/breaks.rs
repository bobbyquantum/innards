//! Cutting breaks with a pencil: a bar is sixteen characters, each the name
//! of a kind of hit, and the cutter finds slices of the loop that fit.
//!
//! `K` kick, `k` lighter kick, `S` snare, `s` lighter snare, `g` ghost note,
//! `h` ride or hat, `q` the quietest ghost, `C` kick with a crash, `R` drag;
//! `.` lets the slice ring, `,` stops it dead, `(ss)` and `(sss)` squeeze
//! several into one sixteenth. Spaces are only for the eye.

use innards_dsp::Sample;
use innards_song::Note;

use crate::compose::Notes;

/// How much later every second sixteenth falls, in sixteenths. All drums of
/// the song share it, so that layers stay on top of each other.
pub const SWING: f64 = 0.07;

/// Which sixteenths of a two-bar loop hold which kind of hit.
pub struct Loop {
    pub sample: &'static str,
    pub kinds: &'static [(char, &'static [usize])],
}

pub const RUNAWAY: Loop = Loop {
    sample: "factory/loops/break/runaway 160",
    kinds: &[
        ('K', &[0, 0, 16]),
        ('k', &[2, 18, 10]),
        ('S', &[4, 20, 12]),
        ('s', &[30, 7, 12]),
        ('g', &[9, 15, 23, 25, 17]),
        ('h', &[6, 14, 22, 28]),
        ('q', &[8, 24]),
        ('C', &[26]),
        ('R', &[26]),
    ],
};

pub const BRICKWORK: Loop = Loop {
    sample: "factory/loops/break/brickwork 96",
    kinds: &[
        ('K', &[0, 16]),
        ('k', &[2, 18, 13]),
        ('S', &[4, 20, 28]),
        ('s', &[9, 25, 15]),
        ('g', &[5, 8, 21, 14, 24]),
        ('h', &[6, 22]),
        ('q', &[10, 26]),
        ('R', &[30]),
    ],
};

/// One hit of a pattern: when (sixteenths), how long, what, and whether it
/// shares its sixteenth with others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub at: f64,
    pub len: f64,
    pub kind: char,
    pub squeezed: bool,
}

/// Read bars of sixteen characters. An empty string is a bar of silence.
pub fn read(bars: &[&str]) -> Vec<Hit> {
    let mut out: Vec<Hit> = Vec::new();
    let mut open = false;
    for (n, bar) in bars.iter().enumerate() {
        let from = n as f64 * 16.0;
        let end = |out: &mut Vec<Hit>, at: f64, open: &mut bool| {
            if let Some(h) = out.last_mut().filter(|_| *open) {
                h.len = at - h.at;
            }
            *open = false;
        };
        if bar.is_empty() {
            end(&mut out, from, &mut open);
            continue;
        }
        let mut chars = bar.chars().filter(|c| !c.is_whitespace());
        let mut step = 0;
        while let Some(c) = chars.next() {
            let place = |x: f64| from + step as f64 + if step % 2 == 1 { SWING * (1.0 - x) } else { 0.0 } + x;
            match c {
                '.' => {}
                ',' => end(&mut out, place(0.0), &mut open),
                '(' => {
                    let group: Vec<char> = chars.by_ref().take_while(|c| *c != ')').collect();
                    for (i, kind) in group.iter().enumerate() {
                        let at = place(i as f64 / group.len() as f64);
                        end(&mut out, at, &mut open);
                        out.push(Hit { at, len: 1.0, kind: *kind, squeezed: true });
                        open = true;
                    }
                }
                kind => {
                    end(&mut out, place(0.0), &mut open);
                    out.push(Hit { at: place(0.0), len: 1.0, kind, squeezed: false });
                    open = true;
                }
            }
            step += 1;
        }
        assert_eq!(step, 16, "bar {n}: `{bar}`");
    }
    if let Some(h) = out.last_mut().filter(|_| open) {
        h.len = bars.len() as f64 * 16.0 - h.at;
    }
    out
}

fn velocity(kind: char) -> f32 {
    match kind {
        'K' | 'S' | 'C' => 1.0,
        'k' | 'R' => 0.86,
        's' => 0.8,
        'g' => 0.84,
        'h' => 0.78,
        _ => 0.62,
    }
}

impl Loop {
    /// The slice that starts at a sixteenth of the recording.
    fn slice(&self, s: &Sample, step: usize) -> usize {
        let six = s.len() as f64 / 32.0;
        let off = |m: &usize| (*m as f64 - step as f64 * six).abs();
        let (i, m) = s.slices.iter().enumerate().min_by(|a, b| off(a.1).total_cmp(&off(b.1))).expect("the loop has slices");
        assert!(off(m) < 0.4 * six, "{} has no hit at {step}", self.sample);
        i
    }

    /// Notes for a `slices` device with this loop, first slice on 36.
    pub fn cut(&self, bars: &[&str]) -> Notes {
        let s = crate::factory::get(self.sample).expect("a factory loop");
        let mut turn = [0usize; 128];
        read(bars)
            .iter()
            .map(|h| {
                let kinds = self.kinds.iter().find(|k| k.0 == h.kind).unwrap_or_else(|| panic!("{} has no `{}`", self.sample, h.kind)).1;
                let t = &mut turn[h.kind as usize];
                // A roll is one slice again and again; otherwise take turns.
                let step = kinds[if h.squeezed { 0 } else { *t % kinds.len() }];
                *t += 1;
                // Every other hit of a roll is the other hand.
                let hand = if h.squeezed && *t % 2 == 0 { 0.86 } else { 1.0 };
                Note::new(h.at / 4.0, h.len / 4.0, 36 + self.slice(&s, step) as u8, velocity(h.kind) * hand)
            })
            .collect()
    }

    /// (start, end) of some sixteenths as fractions of the recording.
    pub fn stretch(&self, from: usize, to: usize) -> (f32, f32) {
        let s = crate::factory::get(self.sample).expect("a factory loop");
        let at = |step: usize| if step >= 32 { 1.0 } else { s.slices[self.slice(&s, step)] as f32 / s.len() as f32 };
        (at(from), at(to))
    }
}

/// One-shots under a break: `key` wherever one of `kinds` falls, except in rolls.
pub fn under(bars: &[&str], kinds: &str, key: u8) -> Notes {
    read(bars)
        .iter()
        .filter(|h| !h.squeezed && kinds.contains(h.kind))
        .map(|h| Note::new(h.at / 4.0, 0.2, key, velocity(h.kind)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_is_read_as_it_looks() {
        let h = read(&["K.k. S,,, .... (ss)...", ""]);
        let got: Vec<_> = h.iter().map(|h| (h.at, (h.len * 100.0).round() / 100.0, h.kind)).collect();
        assert_eq!(got, [(0.0, 2.0, 'K'), (2.0, 2.0, 'k'), (4.0, 1.07, 'S'), (12.0, 0.5, 's'), (12.5, 3.5, 's')]);
    }

    #[test]
    fn every_kind_has_its_slice() {
        for (l, bars) in [(&RUNAWAY, ["KkSs ghqC RKkS sghq"; 3]), (&BRICKWORK, ["KkSs ghqR KkSs ghqR"; 3])] {
            let notes = l.cut(&bars);
            assert_eq!(notes.len(), 48);
            assert!(notes.iter().all(|n| n.key >= 36));
        }
    }
}
