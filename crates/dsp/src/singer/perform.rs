//! What a good singer does without being told. The notes say which pitch and
//! when, the words which sounds; this adds how a person gets through them:
//! a line that swells and sinks, small words sung in passing, a held note
//! that opens up and lets go, a vibrato that is never twice the same.
//!
//! Only the past and the look-ahead are known here, so all of it is habit. In a
//! song every note also brings an [`Idea`] from [`super::lines`], where the
//! whole line was known: then that decides which word matters, and habit fills
//! in what happens within a note. All of it is scaled by one amount; at 0 nothing remains.

use super::lines::Idea;
use crate::kernel::Rng;

/// What to do to the voice at this moment. At rest it changes nothing.
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    /// Loudness in dB; the voice also puts in the effort that goes with it.
    pub db: f32,
    /// Semitones added to the note the voice is heading for.
    pub bend: f32,
    /// Factors for depth and speed of the vibrato.
    pub vibrato: [f32; 2],
    /// Factor for the time before there is any.
    pub wait: f32,
}

impl Moment {
    pub const PLAIN: Moment = Moment { db: 0.0, bend: 0.0, vibrato: [1.0; 2], wait: 1.0 };
}

/// What can be seen from here.
#[derive(Clone, Copy)]
pub struct View {
    /// The note now, and the one a little later.
    pub note: f32,
    pub later: f32,
    /// Seconds until the voice falls silent, if that can be seen already.
    pub end: Option<f32>,
    /// Whether anything is being sung.
    pub singing: bool,
}

pub struct Performer {
    /// Seconds since the line and since the syllable began.
    line: f32,
    note: f32,
    /// Around which pitch the line has been moving.
    centre: f32,
    /// dB the syllable is worth, and what is left of the last one.
    weight: f32,
    now: f32,
    accent: f32,
    vibrato: [f32; 2],
    idea: Option<Idea>,
    /// Semitones off the note at present.
    tune: f32,
}

impl Performer {
    pub fn new() -> Self {
        Self { line: 0.0, note: 0.0, centre: 60.0, weight: 0.0, now: 0.0, accent: 0.0, vibrato: [0.0; 2], idea: None, tune: 0.0 }
    }

    /// A line begins.
    pub fn breathe(&mut self, note: f32) {
        (self.line, self.centre) = (0.0, note);
        self.now = 0.0;
    }

    /// A syllable of this weight (see `Syllable::stress`) begins; `tie` goes
    /// on with the vowel before.
    pub fn syllable(&mut self, stress: u8, tie: bool, idea: Option<Idea>, rng: &mut Rng) {
        self.note = 0.0;
        self.idea = idea;
        self.vibrato = [rng.bipolar(), rng.bipolar()];
        if tie {
            self.accent = 0.0;
            if let Some(i) = idea {
                self.weight = i.db();
            }
            return;
        }
        (self.weight, self.accent) = match stress {
            0 => (-1.0, 0.0),
            1 => (-1.6, 0.0),
            _ => (0.6, 0.8),
        };
        // No two are the same.
        let chance = rng.bipolar();
        self.weight = idea.map_or(self.weight + 0.5 * chance, |i| i.db() + 0.3 * chance);
    }

    pub fn step(&mut self, v: View, amount: f32, dt: f32) -> Moment {
        if !v.singing || amount <= 0.0 {
            return Moment::PLAIN;
        }
        self.line += dt;
        self.note += dt;
        self.centre += (dt / 1.6).min(1.0) * (v.note - self.centre);

        // A line starts gently, comes into its own, and runs out of air.
        let begin = -1.8 * (-self.line / 0.6).exp();
        let tire = -(0.4 * (self.line - 3.0)).clamp(0.0, 1.8);
        // Up is louder: more pressure is how a voice gets there.
        let height = (0.28 * (v.note - self.centre)).clamp(-1.8, 2.4);
        // Who knows the line has thought of all that.
        let (begin, tire, height, slow) = match self.idea {
            Some(_) => (0.5 * begin, 0.0, 0.0, 0.08),
            None => (begin, tire, height, 0.05),
        };
        let tune = self.idea.map_or(0.0, Idea::tune);
        self.tune += (dt / 0.12).min(1.0) * (tune - self.tune);
        let [deep, wait] = self.idea.map_or([1.0; 2], Idea::vibrato);
        self.now += (dt / slow).min(1.0) * (self.weight + height - self.now);
        // A held note opens up, then settles.
        let t = self.note;
        let open = 1.4 * smooth((t - 0.3) / 0.9) - 1.2 * smooth((t - 1.6) / 2.0);
        let accent = self.accent * smooth(t / 0.03) * (-t / 0.12).exp();
        // And lets go before it ends.
        let go = v.end.map_or(0.0, |e| -2.5 * smooth(1.0 - e / 0.22) * smooth(t / 0.4));
        let db = begin + tire + self.now + open + accent + go;

        // Before it moves, the pitch leans the other way for a moment.
        let lean = (0.05 * (v.note - v.later)).clamp(-0.35, 0.35);
        let late = smooth((t - 0.5) / 1.5);
        let hurry = v.end.map_or(0.0, |e| 0.07 * smooth(1.0 - e / 0.24));
        Moment {
            db: amount * db,
            bend: amount * (lean + self.tune),
            vibrato: [
                (1.0 + amount * (deep - 1.0)) * (1.0 + amount * (0.3 * self.vibrato[0] + 0.3 * late - 0.15)),
                1.0 + amount * (0.045 * self.vibrato[1] + hurry),
            ],
            wait: 1.0 + amount * (wait - 1.0),
        }
    }
}

/// 0 to 1 for x from 0 to 1, flat at both ends.
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 6000.0;

    /// A line of notes of this many seconds; every moment of it.
    fn line(notes: &[(f32, f32, u8)], amount: f32) -> Vec<Moment> {
        let mut p = Performer::new();
        let mut rng = Rng::new(5);
        p.breathe(notes[0].1);
        let end: f32 = notes.iter().map(|n| n.0).sum();
        let (mut out, mut now) = (Vec::new(), 0.0);
        for (i, n) in notes.iter().enumerate() {
            p.syllable(n.2, false, None, &mut rng);
            for k in 0..(n.0 / DT) as usize {
                let later = if n.0 - k as f32 * DT < 0.1 { notes.get(i + 1).map_or(n.1, |m| m.1) } else { n.1 };
                let left = end - now;
                out.push(p.step(View { note: n.1, later, end: (left < 0.24).then_some(left), singing: true }, amount, DT));
                now += DT;
            }
        }
        out
    }

    fn mean(x: &[Moment]) -> f32 {
        x.iter().map(|m| m.db).sum::<f32>() / x.len() as f32
    }

    #[test]
    fn nothing_at_zero_and_smooth_at_one() {
        let notes = [(0.4, 60.0, 2), (0.3, 62.0, 1), (0.3, 67.0, 0), (2.0, 64.0, 2)];
        for m in line(&notes, 0.0) {
            assert_eq!((m.db, m.bend, m.vibrato), (0.0, 0.0, [1.0; 2]));
        }
        let all = line(&notes, 1.0);
        for w in all.windows(2) {
            assert!((w[1].db - w[0].db).abs() < 0.9, "the level jumps");
        }
        assert!(all.iter().all(|m| m.db.abs() < 9.0 && m.bend.abs() < 0.5 && (0.3..1.7).contains(&m.vibrato[0])));
    }

    #[test]
    fn a_line_has_a_shape() {
        let even: Vec<_> = (0..12).map(|_| (0.4, 60.0, 2)).collect();
        let all = line(&even, 1.0);
        let third = all.len() / 3;
        let [a, b, c] = [0, 1, 2].map(|i| mean(&all[i * third..(i + 1) * third]));
        assert!(b > a + 0.3 && b > c + 0.3, "{a} {b} {c}");
        // What carries the meaning is louder, and so is what is high.
        let of = |stress, note| mean(&line(&[(0.4, 60.0, 2), (0.4, note, stress)], 1.0)[2600..4000]);
        assert!(of(2, 60.0) > of(1, 60.0) + 1.0);
        assert!(of(2, 65.0) > of(2, 60.0) + 0.6);
    }

    #[test]
    fn long_notes_open_up_and_let_go() {
        let all = line(&[(3.0, 60.0, 2)], 1.0);
        let at = |t: f32| all[(t / DT) as usize].db;
        assert!(at(1.3) > at(0.25) + 1.0 && at(2.99) < at(2.6) - 1.0);
    }
}
