use super::super::sing::{AH, EE, Sound, sing};
use super::*;
use crate::kernel::Rng;
use crate::singer;
use crate::testkit::{self, rms};
use crate::{Config, SamplePool};

const SR: f32 = 48_000.0;

/// (start, length, key), in seconds.
type Truth = Vec<(f32, f32, u8)>;

/// How a pretend person sings.
#[derive(Clone, Copy)]
struct Manner {
    /// Semitones up and down.
    vibrato: f32,
    /// Seconds a change of note takes.
    slide: f32,
    /// Semitones off concert pitch.
    detune: f32,
    /// Semitones each note sinks.
    sag: f32,
    /// Semitones each note is missed by, at random.
    miss: f32,
    formants: &'static [(f32, f32)],
}

const PLAIN: Manner = Manner { vibrato: 0.0, slide: 0.06, detune: 0.0, sag: 0.0, miss: 0.0, formants: AH };

/// Nobody is perfect.
const PERSON: Manner = Manner { vibrato: 0.4, slide: 0.1, detune: 0.25, sag: 0.2, miss: 0.2, formants: AH };

/// A melody in C major: some notes touch, some follow a rest or an "s", some
/// repeat after a short stop.
fn melody(low: u8, count: usize, quick: f32, seed: u64) -> Vec<(f32, f32, u8, char)> {
    let mut rng = Rng::new(seed);
    let scale = [0, 2, 4, 5, 7, 9, 11, 12, 14];
    let (mut t, mut at) = (0.2, 3i32);
    let mut out = vec![];
    for i in 0..count {
        let len = quick * [1.0, 1.0, 2.0, 1.0, 3.0][(rng.unit() * 5.0) as usize % 5];
        let kind = ['-', '-', '-', 's', 't', ' '][(rng.unit() * 6.0) as usize % 6];
        let step = [-2, -1, 1, 2, 1, -1, 4, -4][(rng.unit() * 8.0) as usize % 8];
        // Repeats need something between them.
        let step = if kind == 't' && rng.unit() < 0.6 { 0 } else { step };
        at = if (0..9).contains(&(at + step)) { at + step } else { at - step }.clamp(0, 8);
        let kind = if i == 0 { ' ' } else { kind };
        t += match kind {
            's' => 0.11,
            't' => 0.06,
            ' ' => 0.25,
            _ => 0.0,
        };
        out.push((t, len, low + scale[at as usize], kind));
        t += len;
    }
    out
}

fn perform(m: &[(f32, f32, u8, char)], how: Manner, seed: u64) -> (Vec<f32>, Truth) {
    let mut rng = Rng::new(seed ^ 7);
    let miss: Vec<f32> = m.iter().map(|_| how.miss * rng.bipolar()).collect();
    let end = m.last().map_or(0.0, |n| n.0 + n.1) + 0.3;
    let aim = |i: usize, t: f32| m[i].2 as f32 + how.detune + miss[i] - how.sag * (t - m[i].0);
    let take = sing(SR, end, how.formants, |t| {
        let i = m.partition_point(|n| n.0 <= t);
        let next = m.get(i);
        let Some(i) = i.checked_sub(1) else { return Sound::Silence };
        if t > m[i].0 + m[i].1 {
            return match next {
                Some(n) if n.3 == 's' => Sound::Hiss,
                _ => Sound::Silence,
            };
        }
        let mut note = aim(i, t);
        // Slides are centred on the change.
        let half = how.slide / 2.0;
        let smooth = |x: f32| x * x * (3.0 - 2.0 * x);
        if i > 0 && m[i].3 == '-' && t - m[i].0 < half {
            let x = smooth(((t - m[i].0) / how.slide + 0.5).clamp(0.0, 1.0));
            note = aim(i - 1, t) + (note - aim(i - 1, t)) * x;
        } else if let Some(n) = next.filter(|n| n.3 == '-' && n.0 - t < half) {
            let x = smooth(((t - n.0) / how.slide + 0.5).clamp(0.0, 1.0));
            note += (aim(i + 1, t) - note) * x;
        }
        let into = ((t - m[i].0 - 0.12) * 5.0).clamp(0.0, 1.0);
        Sound::Voice(note + how.vibrato * into * (t * 5.5 * std::f32::consts::TAU).sin())
    });
    (take.audio, m.iter().map(|n| (n.0, n.1, n.2)).collect())
}

#[derive(Default, Debug)]
struct Score {
    truth: usize,
    found: usize,
    hits: usize,
    octaves: usize,
    onset: Vec<f32>,
}

impl Score {
    fn add(&mut self, s: &Singing, truth: &Truth) {
        self.truth += truth.len();
        self.found += s.notes.len();
        let mut free: Vec<bool> = vec![true; s.notes.len()];
        for t in truth {
            let near = |n: &SungNote| (n.start - t.0).abs() < 0.08;
            let hit = s.notes.iter().enumerate().find(|(i, n)| free[*i] && near(n) && n.key == t.2);
            if let Some((i, n)) = hit {
                free[i] = false;
                self.hits += 1;
                self.onset.push((n.start - t.0) * 1000.0);
            } else if s.notes.iter().any(|n| near(n) && n.key.abs_diff(t.2) >= 11) {
                self.octaves += 1;
            }
        }
    }
    fn recall(&self) -> f32 {
        self.hits as f32 / self.truth.max(1) as f32
    }
    fn precision(&self) -> f32 {
        self.hits as f32 / self.found.max(1) as f32
    }
    fn show(&self, name: &str) {
        let abs = |x: &[f32]| x.iter().map(|v| v.abs()).collect::<Vec<_>>();
        println!(
            "{name:<38} recall {:5.1} % precision {:5.1} % octaves {} onset {:+5.1} ms, off by {:4.1} (95 %: {:4.1})",
            self.recall() * 100.0,
            self.precision() * 100.0,
            self.octaves,
            median(self.onset.clone()),
            median(abs(&self.onset)),
            percentile(&mut abs(&self.onset), 0.95),
        );
    }
}

fn noisy(x: &mut [f32], db: f32) {
    let k = rms(x) * 10.0f32.powf(db / 20.0) * 3f32.sqrt();
    let mut rng = Rng::new(5);
    x.iter_mut().for_each(|v| *v += k * rng.bipolar());
}

fn in_a_room(x: &[f32], decay: f32, mix: f32) -> Vec<f32> {
    let mut k = testkit::make("room", &Config::default(), SR, &SamplePool::default());
    let ins: [(&str, &[f32]); 4] = [("left", x), ("right", x), ("decay", &[decay]), ("mix", &[mix])];
    testkit::run("room", &mut *k, &ins, x.len()).swap_remove(0)
}

/// The project's own singer with words. Notes in whole tones around `low`.
fn own_singer(name: &str, low: u8, words: &str, quick: f64, ports: &[(&str, f32)], seed: u64) -> (Vec<f32>, Truth) {
    let mut rng = Rng::new(seed);
    let syllables = singer::split_line(words);
    let steps = [0, 2, 4, 5, 7, 9];
    let (mut t, mut at) = (0.4, 2i32);
    let mut notes: Vec<(f64, f64, f32, &str)> = vec![];
    for (i, s) in syllables.iter().enumerate() {
        let len = quick * if i % 4 == 3 { 2.0 } else { 1.0 };
        at = (at + [-1, 1, 0, 2, -2, 1][(rng.unit() * 6.0) as usize % 6]).clamp(0, 5);
        notes.push((t, len * if i % 8 == 7 { 0.75 } else { 1.0 }, (low + steps[at as usize]) as f32, s));
        t += len;
    }
    let x = singer::sing_with(&notes, singer::preset(name).expect("voice"), SR, ports, seed);
    (x, notes.iter().map(|n| (n.0 as f32, n.1 as f32, n.2 as u8)).collect())
}

type Make = Box<dyn Fn(u64) -> (Vec<f32>, Truth) + Sync>;

/// Every kind of recording with the least it has to reach: recall and
/// precision in percent. `ONLY=hall` looks at one of them.
#[test]
fn melodies_are_understood() {
    fn by(m: Manner) -> Make {
        Box::new(move |s| perform(&melody(55, 16, 0.22, s), m, s))
    }
    fn at(low: u8, quick: f32, count: usize) -> Make {
        Box::new(move |s| perform(&melody(low, count, quick, s), PERSON, s))
    }
    fn spoilt(f: impl Fn(Vec<f32>) -> Vec<f32> + Sync + 'static) -> Make {
        Box::new(move |s| {
            let (x, t) = perform(&melody(55, 16, 0.22, s), PERSON, s);
            (f(x), t)
        })
    }
    fn words(name: &'static str, low: u8, words: &'static str, quick: f64) -> Make {
        Box::new(move |s| own_singer(name, low, words, quick, &[], s))
    }
    const LINE: &str = "the river runs along the garden wall and silver morning light is falling down on me";
    let free = None;
    let c = Some(Scale::from_ports(0.0, 1.0));
    #[rustfmt::skip]
    let cases: Vec<(&str, Option<Scale>, Make, f32, f32)> = vec![
        ("plain", free, by(PLAIN), 98.0, 98.0),
        ("vibrato 50 cents", free, by(Manner { vibrato: 0.5, ..PLAIN }), 98.0, 98.0),
        ("vibrato 100 cents", free, by(Manner { vibrato: 1.0, ..PLAIN }), 95.0, 90.0),
        ("slides 160 ms", free, by(Manner { slide: 0.16, ..PLAIN }), 95.0, 98.0),
        ("flat by 40 cents", free, by(Manner { detune: -0.4, vibrato: 0.3, ..PLAIN }), 98.0, 98.0),
        ("sinking 60 cents/s", free, by(Manner { sag: 0.6, ..PLAIN }), 98.0, 98.0),
        ("missing by up to 45 cents, in key", c, by(Manner { miss: 0.45, ..PLAIN }), 92.0, 92.0),
        ("a person", c, by(PERSON), 98.0, 98.0),
        ("a person, ee", c, by(Manner { formants: EE, ..PERSON }), 98.0, 98.0),
        ("a person, low", c, at(41, 0.22, 16), 98.0, 98.0),
        ("a person, high", c, at(67, 0.22, 16), 98.0, 98.0),
        ("a person, notes of 130 ms", c, at(55, 0.13, 24), 85.0, 95.0),
        ("a person, noise -15 dB", c, spoilt(|mut x| { noisy(&mut x, -15.0); x }), 98.0, 95.0),
        ("a person, small room", c, spoilt(|x| in_a_room(&x, 0.4, 0.25)), 95.0, 90.0),
        ("a person, hall", c, spoilt(|x| in_a_room(&x, 1.8, 0.3)), 80.0, 70.0),
        ("Milo, a line of words", c, words("Milo", 53, LINE, 0.4), 85.0, 92.0),
        ("Ada, a line of words", c, words("Ada", 57, LINE, 0.4), 72.0, 92.0),
        ("Wren, a line of words", c, words("Wren", 60, LINE, 0.4), 85.0, 90.0),
        ("Bram, a line of words", c, words("Bram", 41, LINE, 0.4), 80.0, 92.0),
        ("Juno, a line of words", c, words("Juno", 57, LINE, 0.4), 80.0, 92.0),
        ("Rook, a line of words", c, words("Rook", 50, LINE, 0.4), 80.0, 90.0),
        // Room for one note too many in 48: a line that begins with a long
        // hummed "l" can sound like two.
        ("Milo, la la la", c, words("Milo", 53, "la la la la la la la la la la la la", 0.35), 98.0, 97.0),
        ("Milo, doo doo doo", c, words("Milo", 53, "doo doo doo doo doo doo doo doo doo", 0.35), 98.0, 98.0),
        ("Milo, me me me", c, words("Milo", 53, "me me me me me me me me me me", 0.35), 98.0, 98.0),
    ];
    let only = std::env::var("ONLY").unwrap_or_default();
    let mut weak = vec![];
    for (name, scale, make, recall, precision) in cases.iter().filter(|c| c.0.contains(&only)) {
        let mut score = Score::default();
        std::thread::scope(|threads| {
            let hear = |seed| {
                let (x, truth) = make(seed);
                (find_notes(&x, SR, *scale), truth)
            };
            let all: Vec<_> = (1..=4).map(|seed| threads.spawn(move || hear(seed))).collect();
            all.into_iter().for_each(|t| t.join().map(|(s, truth)| score.add(&s, &truth)).expect("heard"));
        });
        score.show(name);
        let late = percentile(&mut score.onset.iter().map(|v| v.abs()).collect::<Vec<_>>(), 0.5);
        if score.recall() * 100.0 < *recall || score.precision() * 100.0 < *precision || late > 40.0 {
            weak.push(*name);
        }
    }
    assert!(weak.is_empty(), "{weak:?}");
}

#[test]
fn the_curve_and_the_tuning_are_those_of_the_singer() {
    let how = Manner { detune: -0.3, vibrato: 0.4, ..PLAIN };
    let m = [(0.2, 1.0, 60, ' '), (1.2, 1.0, 64, '-')];
    let (x, _) = perform(&m, how, 1);
    let s = find_notes(&x, SR, None);
    assert!((s.tuning + 0.3).abs() < 0.04, "{}", s.tuning);
    let mut worst = 0.0f32;
    for i in (90..220).chain(270..420) {
        let t = i as f32 * STEP;
        let n = if t < 1.2 { m[0] } else { m[1] };
        let into = ((t - n.0 - 0.12) * 5.0).clamp(0.0, 1.0);
        let want = n.2 as f32 + 0.4 * into * (t * 5.5 * std::f32::consts::TAU).sin();
        worst = worst.max((s.curve[i].note.expect("sung") - want).abs());
    }
    println!("tuning {:.3}, curve within {:.1} cents", s.tuning, worst * 100.0);
    assert!(worst < 0.08);
}

#[test]
fn louder_notes_are_struck_harder() {
    let (mut x, _) = perform(&[(0.2, 0.5, 60, ' '), (0.9, 0.5, 60, ' '), (1.6, 0.5, 60, ' ')], PLAIN, 1);
    x[(0.8 * SR) as usize..(1.5 * SR) as usize].iter_mut().for_each(|v| *v *= 0.25);
    let s = find_notes(&x, SR, None);
    let v: Vec<f32> = s.notes.iter().map(|n| n.velocity).collect();
    assert!(v.len() == 3 && (v[0] - v[2]).abs() < 0.05 && v[1] < 0.6 * v[0], "{v:?}");
}

#[test]
fn what_is_no_singing_gives_no_notes() {
    let mut rng = Rng::new(3);
    let noise: Vec<f32> = (0..96_000).map(|_| 0.3 * rng.bipolar()).collect();
    let clicks: Vec<f32> = (0..96_000).map(|i| if i % 12_000 < 40 { 0.8 } else { 0.0 }).collect();
    let broken = [f32::NAN, f32::INFINITY, 1e30, -1e30].repeat(9000);
    for x in [&[][..], &[0.5], &[0.0; 48_000], &noise, &clicks] {
        assert!(find_notes(x, SR, None).notes.is_empty());
    }
    find_notes(&broken, SR, None);
    find_notes(&noise, f32::NAN, None);
}

#[test]
fn simplified_curves_stay_close() {
    let curve: Vec<(f64, f32)> = (0..2000).map(|i| (i as f64 * 0.005, (i as f32 * 0.17).sin() * 0.4)).collect();
    let keep = simplify(&curve, 0.05);
    let worst = curve.iter().map(|(t, v)| {
        let k = keep.partition_point(|i| curve[*i].0 <= *t).clamp(1, keep.len() - 1);
        let ((a, va), (b, vb)) = (curve[keep[k - 1]], curve[keep[k]]);
        (va + (vb - va) * ((t - a) / (b - a)) as f32 - v).abs()
    });
    let worst = worst.fold(0.0, f32::max);
    println!("{} of {} points, within {worst:.3}", keep.len(), curve.len());
    assert!(worst <= 0.0501 && keep.len() < 330);
    assert!(simplify(&[], 1.0).is_empty() && simplify(&[(0.0, 1.0)], 1.0) == [0]);
}

#[test]
fn a_scrap_does_not_move_a_whole_line() {
    // Five seconds rightly heard, then 25 ms two octaves up.
    let (x, truth) = own_singer("Milo", 53, "la la la la la la la la la la la la", 0.35, &[], 3);
    let mut v = Voice::listen(&x, SR);
    let end = v.pitch.iter().rposition(Option::is_some).expect("a voice") + 1;
    let note = v.pitch[end - 20].expect("a voice");
    v.pitch[end - 5..end].fill(Some(note + 24.0));
    v.repair_octaves(&x, SR);
    let (from, to) = (ms((truth[1].0 * 1000.0) as usize), end - 10);
    assert!(v.pitch[from..to].iter().flatten().all(|p| *p < 66.0));
}
