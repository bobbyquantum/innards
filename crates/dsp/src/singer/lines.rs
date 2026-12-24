//! What a singer decides before a line begins. [`super::perform`] only knows
//! the past and a quarter of a second ahead; here the whole of a part is
//! known, words and tune: where its lines end, which word each of them is
//! about, how much breath it takes and where a held note may bloom.
//!
//! The song works it out while nothing sounds, and sends it along with the
//! number of each syllable, so that it costs no delay. Played by hand there
//! is no plan, and habit does what it can.

use super::table::CAPACITY;
use super::text::Syllable;
use super::ways::Way;

/// A pause as long as this ends a line: it is enough to breathe in.
const BREATH: f64 = 0.12;
/// dB between two levels.
const STEP: f32 = 1.2;
/// The number of a syllable has the plan for its note above this bit.
const SHIFT: u32 = CAPACITY.ilog2();

/// One note of a part, in seconds.
#[derive(Clone, Copy, Debug)]
pub struct Sung {
    pub start: f64,
    pub end: f64,
    pub note: f32,
    pub vel: f32,
}

/// What is planned for one note, in few enough steps to travel with it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Idea {
    /// 1 to 7, 4 is in the middle; 0 if nothing was planned.
    level: u8,
    /// Of 0 to 3 each.
    breath: u8,
    tune: u8,
    vibrato: u8,
    time: u8,
}

impl Idea {
    /// Loudness in dB, and the effort that goes with it.
    pub fn db(self) -> f32 {
        (self.level as f32 - 4.0) * STEP
    }
    /// How deep a breath to take before it: 1 is an ordinary one.
    pub fn breath(self) -> f32 {
        [0.8, 0.55, 1.0, 1.5][self.breath as usize]
    }
    /// Semitones off the note: bright at the top of a line, tired at its end.
    pub fn tune(self) -> f32 {
        [-0.09, 0.0, 0.03, 0.07][self.tune as usize]
    }
    /// Factors for the depth of the vibrato and for the wait before it.
    pub fn vibrato(self) -> [f32; 2] {
        [[0.4, 1.3], [0.8, 1.1], [1.1, 0.9], [1.4, 0.6]][self.vibrato as usize]
    }
    /// Whether the line is about this word.
    pub fn is_point(self) -> bool {
        self.tune == 3
    }
    /// How deep a breath begins a line here.
    pub fn begins(self) -> Option<f32> {
        (self.breath > 0).then(|| self.breath())
    }
    /// Seconds after the beat.
    pub fn late(self) -> f32 {
        [-0.016, 0.0, 0.016, 0.034][self.time as usize]
    }

    /// Write it onto the number of a syllable.
    pub fn onto(self, id: u32) -> u32 {
        let id = id & (CAPACITY as u32 - 1);
        if id == 0 {
            return 0;
        }
        let all = [(self.level, 0), (self.breath, 3), (self.tune, 5), (self.vibrato, 7), (self.time, 9)];
        id | all.iter().fold(0, |sum, (v, at)| sum | (*v as u32) << at) << SHIFT
    }
    /// What is written on one. `None` if nobody planned.
    pub fn of(id: u32) -> Option<Idea> {
        let bits = id >> SHIFT;
        let of = |at: u32| (bits >> at & 3) as u8;
        (bits & 7 > 0).then(|| Idea { level: (bits & 7) as u8, breath: of(3), tune: of(5), vibrato: of(7), time: of(9) })
    }
}

/// The biggest number that a syllable with a plan can have. All of them are
/// exact as `f32`, which is how they reach the voice.
pub const LARGEST: u32 = (CAPACITY as u32) << 11;

/// Plan a part: its notes in order, one at a time, and what they sing.
pub fn plan(notes: &[Sung], words: &[Syllable]) -> Vec<Idea> {
    let n = notes.len().min(words.len());
    let mut out = Vec::with_capacity(n);
    // Lines that were sung before, and how often.
    let mut before: Vec<(&[Syllable], usize)> = Vec::new();
    let mut from = 0;
    while from < n {
        let to = (from + 1..n).find(|&i| notes[i].start - notes[i - 1].end > BREATH).unwrap_or(n);
        let gap = if from == 0 { 9.0 } else { notes[from].start - notes[from - 1].end };
        let said = &words[from..to];
        let again = match before.iter_mut().find(|b| b.0 == said) {
            Some(b) => {
                b.1 += 1;
                b.1
            }
            None => {
                before.push((said, 0));
                0
            }
        };
        one_line(&notes[from..to], said, gap, again, &mut out);
        from = to;
    }
    out
}

fn one_line(notes: &[Sung], words: &[Syllable], gap: f64, again: usize, out: &mut Vec<Idea>) {
    let n = notes.len();
    let (begin, end) = (notes[0].start, notes[n - 1].end);
    let long = (end - begin) as f32;
    let at = |i: usize| ((notes[i].start - begin) as f32 / long.max(0.01)).clamp(0.0, 1.0);
    // A syllable lasts until the next one, over all the notes it is held for.
    let last_of = |i: usize| (i + 1..n).find(|k| !words[*k].tie).unwrap_or(n) - 1;
    let lasts = |i: usize| (notes[last_of(i)].end - notes[i].start) as f32;
    let mean = |f: &dyn Fn(usize) -> f32| (0..n).map(f).sum::<f32>() / n as f32;
    let (middle, usual, vel) = (mean(&|i| notes[i].note), mean(&|i| (notes[i].end - notes[i].start) as f32), mean(&|i| notes[i].vel));

    // The word that the line is about: one that means something, and that the
    // tune holds up to the ear. Later is better, as long as it isn't the end.
    let height = |i: usize| (0.22 * (notes[i].note - middle)).clamp(-1.4, 1.6);
    let worth = |i: usize| {
        let w = words[i];
        let mut x = match w.stress {
            2 => 0.6,
            1 => -1.6,
            _ => -0.8,
        };
        x += height(i) + (0.8 * (lasts(i) / usual.max(0.01)).ln()).clamp(-0.8, 1.0) + 3.0 * (notes[i].vel - vel);
        x += 0.7 * at(i) - if last_of(i) == n - 1 { 0.5 } else { 0.0 };
        x + 9.0 * w.way.has(Way::POINT) as u8 as f32 + 2.0 * w.way.has(Way::BELT) as u8 as f32 - 1.5 * w.way.has(Way::WHISPER) as u8 as f32
    };
    let top = (0..n).filter(|i| !words[*i].tie).max_by(|a, b| worth(*a).total_cmp(&worth(*b))).unwrap_or(0);
    let peak = at(top);
    // Short calls have less of a shape than long lines.
    let shape = (long / 2.5).clamp(0.35, 1.0);

    let sung = words.iter().enumerate().filter(|(i, w)| *i == 0 || !w.tie).count();
    let mut held = 0;
    let head: Vec<usize> = (0..n)
        .map(|i| {
            if !words[i].tie {
                held = i;
            }
            held
        })
        .collect();
    let mut level: Vec<f32> = Vec::with_capacity(n);
    for (i, &held) in head.iter().enumerate() {
        let x = at(i);
        let arc = if x <= peak { -2.4 * (1.0 - x / peak.max(0.01)) } else { -3.0 * ((x - peak) / (1.0 - peak).max(0.01)).powf(1.5) };
        let weight = match words[held].stress {
            2 => 0.6,
            1 => -1.5,
            _ => -0.8,
        };
        let mut db = shape * arc + weight + 0.6 * height(i);
        if held == top {
            db = db.max(0.6) + 1.9;
        }
        level.push(db);
    }
    // A plan gives the line a shape; how loud it is altogether is not up to
    // it. Only whoever says something again means it more.
    let time = |i: usize| (notes[i].end - notes[i].start).max(0.01) as f32;
    let power = (0..n).map(|i| time(i) * 10f32.powf(level[i] / 10.0)).sum::<f32>() / (0..n).map(time).sum::<f32>();
    let more = if sung > 2 { 0.8 * again.min(2) as f32 } else { 0.0 };
    let shift = 0.3 + more - 10.0 * power.log10();

    for (i, &held) in head.iter().enumerate() {
        let (w, x, db) = (words[i], at(i), level[i] + shift);
        let ends = last_of(held) == n - 1;
        let (time, breath) = match () {
            _ if i == 0 && long > 1.2 => (2, 0),
            _ if w.tie => (1, 0),
            _ if i == top && i > 0 => (3, 0),
            // Small words hurry to the one they lean on.
            _ if w.stress == 1 && i + 1 < n && words[i + 1].stress == 2 => (0, 0),
            _ if ends && i > 0 => (2, 0),
            _ => (1, 0),
        };
        let breath = if i > 0 {
            breath
        } else {
            let deep = if long < 1.2 { 1 } else if long < 3.2 { 2 } else { 3 };
            if gap < 0.3 { 1 } else { deep }
        };
        let hold = lasts(held);
        let vibrato = match () {
            _ if hold < 0.4 => 0,
            _ if (held == top || ends) && hold > 0.9 => 3,
            _ if held == top || ends => 2,
            _ => 1,
        };
        let tune = match () {
            // One syllable alone is a call, not a line.
            _ if held == top && sung > 1 => 3,
            _ if ends && long > 3.5 && held != 0 => 0,
            _ if x < peak && peak - x < 0.3 => 2,
            _ => 1,
        };
        out.push(Idea { level: ((db / STEP).round() + 4.0).clamp(1.0, 7.0) as u8, breath, tune, vibrato, time });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::singer::assign;

    /// Words on a tune of (length, key), without gaps; an empty word is a rest.
    fn part(tune: &[(&str, f64, f32)]) -> (Vec<Sung>, Vec<Syllable>) {
        let (mut t, mut notes, mut words) = (0.0, Vec::new(), Vec::new());
        for (w, len, note) in tune {
            if !w.is_empty() {
                notes.push(Sung { start: t, end: t + len, note: *note, vel: 0.8 });
                words.push(*w);
            }
            t += len;
        }
        (notes, assign(&words))
    }
    fn planned(tune: &[(&str, f64, f32)]) -> Vec<Idea> {
        let (n, w) = part(tune);
        plan(&n, &w)
    }

    #[test]
    fn travels_with_the_syllable() {
        for level in 0..8 {
            for rest in 0..256u32 {
                let of = |k: u32| (rest >> (2 * k) & 3) as u8;
                let idea = Idea { level, breath: of(0), tune: of(1), vibrato: of(2), time: of(3) };
                for id in [1, 77, CAPACITY as u32 - 1] {
                    let all = idea.onto(id);
                    assert!(all < LARGEST && all as f32 as u32 == all);
                    assert_eq!(all & (CAPACITY as u32 - 1), id);
                    assert_eq!(Idea::of(all), (level > 0).then_some(idea));
                }
            }
        }
        // No word, no plan.
        assert_eq!(Idea { level: 7, ..Default::default() }.onto(0), 0);
        assert_eq!(Idea::of(12), None);
    }

    #[test]
    fn a_line_leads_to_one_word() {
        let l = [("the", 0.3, 60.0), ("ri-", 0.4, 62.0), ("ver", 0.3, 62.0), ("runs", 0.8, 67.0), ("to", 0.3, 64.0), ("the", 0.3, 62.0), ("sea", 0.9, 60.0)];
        let p = planned(&l);
        let top = p.iter().enumerate().max_by_key(|(_, i)| i.level).unwrap().0;
        assert_eq!(top, 3, "{p:?}");
        assert!(p[0].db() < p[1].db() && p[1].db() < p[3].db(), "it swells: {p:?}");
        assert!(p[6].db() < p[3].db() && p[5].db() < p[6].db(), "and sinks: {p:?}");
        assert!(p[3].late() > 0.0 && p[5].late() < 0.0, "{p:?}");
        assert!(p[6].vibrato()[0] > p[1].vibrato()[0]);
        // The singer is told what it is about, small word or not.
        for (k, word) in [(0, ">the"), (2, ">ver"), (6, ">sea")] {
            let mut m = l;
            m[k].0 = word;
            let q = planned(&m);
            let k = if k == 2 { 1 } else { k };
            assert!(q[k].is_point() && q.iter().filter(|i| i.is_point()).count() == 1, "{q:?}");
            assert!(q.iter().all(|i| i.level <= q[k].level), "{word}: {q:?}");
        }
        // Somebody belts another word: then it is about that one.
        let mut m = l;
        m[1].0 = "ri!-";
        let q = planned(&m);
        assert!(q[1].db() > p[1].db() + 0.7, "{q:?}");
    }

    #[test]
    fn breath_is_for_what_is_to_come() {
        let mut l = vec![("oh", 0.8, 60.0), ("", 0.5, 0.0)];
        l.extend((0..10).map(|_| ("love", 0.5, 62.0)));
        l.extend([("", 0.2, 0.0), ("love", 0.5, 62.0)]);
        let p = planned(&l);
        let (short, long, quick) = (p[0].breath(), p[1].breath(), p[11].breath());
        assert!(short < long && quick < long, "{short} {long} {quick}");
    }

    #[test]
    fn a_plan_is_a_shape_and_not_a_volume() {
        let mean = |p: &[Idea]| 10.0 * (p.iter().map(|i| 10f32.powf(i.db() / 10.0)).sum::<f32>() / p.len() as f32).log10();
        let of = |words: &[&'static str]| planned(&words.iter().enumerate().map(|(i, w)| (*w, 0.4, 60.0 + (i % 5) as f32)).collect::<Vec<_>>());
        for words in [&["doo"][..], &["doo", "wah"], &["the", "river", "runs", "to", "the", "sea"], &["love", "me", "till", "the", "morning", "comes", "to", "find", "us"]] {
            let p = of(words);
            assert!(mean(&p).abs() < 0.9, "{words:?}: {}", mean(&p));
        }
        // Backing singers stay in the back, however often they come.
        let calls: Vec<_> = (0..8).flat_map(|_| [("doo", 0.2, 60.0), ("", 0.4, 0.0)]).collect();
        assert!(planned(&calls).iter().all(|i| i.level == 4 && !i.is_point()));
        // Whole lines said again are meant more.
        let mut twice = vec![("hold", 0.5, 62.0), ("me", 0.4, 60.0), ("close", 0.6, 64.0), ("", 0.5, 0.0)];
        twice.extend(twice.clone());
        let p = planned(&twice);
        assert!(mean(&p[3..]) > mean(&p[..3]) + 0.4, "{p:?}");
    }

    #[test]
    fn anything_can_be_planned() {
        let (notes, words) = part(&[("love", 0.0, 0.0), ("-", 0.0, 127.0), ("-", 1e-9, 60.0)]);
        for n in 0..=3 {
            assert_eq!(plan(&notes[..n], &words).len(), n);
        }
        let back = [Sung { start: 5.0, end: 1.0, note: 60.0, vel: 0.0 }; 3];
        assert_eq!(plan(&back, &words).len(), 3);
    }
}
