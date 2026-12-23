//! Scales and note choice.

/// Scales by index, as used by every `scale` port. Bit `n` of the mask is
/// the note `n` semitones above the key.
pub const SCALES: &[(&str, u16)] = &[
    ("chromatic", 0b1111_1111_1111),
    ("major", 0b1010_1011_0101),
    ("minor", 0b0101_1010_1101),
    ("harmonic minor", 0b1001_1010_1101),
    ("melodic minor", 0b1010_1010_1101),
    ("dorian", 0b0110_1010_1101),
    ("phrygian", 0b0101_1010_1011),
    ("lydian", 0b1010_1101_0101),
    ("mixolydian", 0b0110_1011_0101),
    ("major pentatonic", 0b0010_1001_0101),
    ("minor pentatonic", 0b0100_1010_1001),
    ("blues", 0b0100_1110_1001),
    ("whole tone", 0b0101_0101_0101),
];

/// Highest valid value of a `scale` port.
pub const SCALE_MAX: f32 = (SCALES.len() - 1) as f32;

/// The notes a singer may land on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    mask: u16,
    key: i32,
}

impl Scale {
    /// From port values: key 0..11 (C = 0) and an index into [`SCALES`].
    pub fn from_ports(key: f32, scale: f32) -> Self {
        let i = (scale.max(0.0).round() as usize).min(SCALES.len() - 1);
        Self {
            mask: SCALES[i].1,
            key: key.round() as i32,
        }
    }

    /// Parse a custom scale: pitch names or semitone numbers separated by
    /// spaces or commas (`"C Eb F G Bb"`, `"0 3 5 7 10"`), taken relative to
    /// the key.
    pub fn parse(text: &str) -> Option<u16> {
        let mut mask = 0;
        for word in text.split([' ', ',']).filter(|w| !w.is_empty()) {
            mask |= 1 << pitch_class(word)?;
        }
        (mask != 0).then_some(mask)
    }

    pub fn with_mask(self, mask: Option<u16>) -> Self {
        Self {
            mask: mask.unwrap_or(self.mask),
            ..self
        }
    }

    pub fn contains(&self, note: i32) -> bool {
        self.mask >> (note - self.key).rem_euclid(12) & 1 == 1
    }

    /// Closest allowed note.
    pub fn nearest(&self, note: f32) -> i32 {
        let base = note.round() as i32;
        (-7..=7)
            .map(|d| base + d)
            .filter(|n| self.contains(*n))
            .min_by(|a, b| {
                let d = |n: &i32| (*n as f32 - note).abs();
                d(a).total_cmp(&d(b))
            })
            .unwrap_or(base)
    }

    /// Move `degrees` scale steps from an allowed note.
    pub fn step(&self, note: i32, degrees: i32) -> i32 {
        let dir = degrees.signum();
        let mut n = note;
        for _ in 0..degrees.abs() {
            n += dir;
            // At most 11 misses: a mask always has at least one note.
            for _ in 0..12 {
                if self.contains(n) {
                    break;
                }
                n += dir;
            }
        }
        n
    }
}

fn pitch_class(word: &str) -> Option<u16> {
    if let Ok(n) = word.parse::<i32>() {
        return Some(n.rem_euclid(12) as u16);
    }
    let mut c = word.chars();
    let base = match c.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let mut n: i32 = base;
    for x in c {
        match x {
            '#' | '♯' => n += 1,
            'b' | '♭' => n -= 1,
            _ => return None,
        }
    }
    Some(n.rem_euclid(12) as u16)
}

/// Picks the target note so that neither vibrato nor a note sung between two
/// steps makes it flap: it judges the centre of a held note rather than the
/// moment, and prefers the note it is on.
#[derive(Clone, Copy, Default)]
pub(crate) struct Picker {
    held: Option<i32>,
    /// Running centre of the sung note and how long it has been running.
    centre: f32,
    seconds: f32,
}

impl Picker {
    /// How much closer (semitones) a new note must be than the held one.
    const STICK: f32 = 0.18;
    /// Further than this from the centre is a new note, not vibrato.
    const LEAP: f32 = 0.8;

    /// `dt`: seconds since the last call.
    pub fn pick(&mut self, note: f32, scale: &Scale, dt: f32) -> i32 {
        if self.held.is_none() || (note - self.centre).abs() > Self::LEAP {
            (self.centre, self.seconds) = (note, 0.0);
        }
        self.seconds += dt;
        self.centre += (note - self.centre) * (dt / (0.5 * self.seconds).clamp(dt, 0.1));
        let note = self.centre;
        let new = scale.nearest(note);
        let keep = self.held.filter(|h| {
            scale.contains(*h) && (*h as f32 - note).abs() < (new as f32 - note).abs() + Self::STICK
        });
        let chosen = keep.unwrap_or(new);
        self.held = Some(chosen);
        chosen
    }
    pub fn release(&mut self) {
        self.held = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_hold_the_right_notes() {
        let notes = |i: usize| -> Vec<i32> {
            let s = Scale::from_ports(0.0, i as f32);
            (0..12).filter(|n| s.contains(*n)).collect()
        };
        assert_eq!(notes(1), [0, 2, 4, 5, 7, 9, 11]);
        assert_eq!(notes(2), [0, 2, 3, 5, 7, 8, 10]);
        assert_eq!(notes(3), [0, 2, 3, 5, 7, 8, 11]);
        assert_eq!(notes(4), [0, 2, 3, 5, 7, 9, 11]);
        assert_eq!(notes(5), [0, 2, 3, 5, 7, 9, 10]);
        assert_eq!(notes(6), [0, 1, 3, 5, 7, 8, 10]);
        assert_eq!(notes(7), [0, 2, 4, 6, 7, 9, 11]);
        assert_eq!(notes(8), [0, 2, 4, 5, 7, 9, 10]);
        assert_eq!(notes(9), [0, 2, 4, 7, 9]);
        assert_eq!(notes(10), [0, 3, 5, 7, 10]);
        assert_eq!(notes(11), [0, 3, 5, 6, 7, 10]);
        assert_eq!(notes(12), [0, 2, 4, 6, 8, 10]);
        // D major contains F#, not F.
        let d = Scale::from_ports(2.0, 1.0);
        assert!(d.contains(66) && !d.contains(65));
    }

    #[test]
    fn parses_custom_scales() {
        assert_eq!(Scale::parse("C Eb, F# 7"), Some(0b0000_1100_1001));
        assert_eq!(Scale::parse("H"), None);
        assert_eq!(Scale::parse(""), None);
    }

    #[test]
    fn thirds_are_diatonic() {
        let c = Scale::from_ports(0.0, 1.0);
        assert_eq!(c.step(60, 2), 64);
        assert_eq!(c.step(62, 2), 65);
        assert_eq!(c.step(60, -3), 55);
        assert_eq!(c.step(71, 7), 83);
    }

    #[test]
    fn picker_does_not_flap() {
        let s = Scale::from_ports(0.0, 0.0);
        let mut p = Picker::default();
        // Vibrato of ±50 cents around a note sung 20 cents sharp.
        for i in 0..1000 {
            let t = i as f32 * 0.0027;
            let sung = 60.2 + 0.5 * (t * 5.0).min(1.0) * (t * 34.0).sin();
            assert_eq!(p.pick(sung, &s, 0.0027), 60, "at {t}");
        }
        // A real change of note is taken at once.
        assert_eq!(p.pick(61.6, &s, 0.0027), 62);
        // Hovering between two notes stays put.
        p.release();
        assert_eq!(p.pick(60.4, &s, 0.0027), 60);
        for _ in 0..200 {
            assert_eq!(p.pick(60.56, &s, 0.0027), 60);
        }
    }
}
