//! `words`, `cords` and `throat` wired in a row must sing like `singer`.

use super::kernel::{DEF, inp};
use super::offline::perform;
use super::phone::{Phone::*, tract};
use super::presets::{Preset, preset};
use super::sing_with;
use super::tests::*;
use crate::kernel::{BLOCK, Config, Kernel, SamplePool};
use crate::testkit::*;

/// The three pieces behind the ports of `singer`.
struct Apart {
    words: Box<dyn Kernel>,
    cords: Box<dyn Kernel>,
    throat: Box<dyn Kernel>,
    late: usize,
}

impl Apart {
    fn kernel(sr: f32, mode: u32) -> Box<dyn Kernel> {
        let pool = SamplePool::default();
        let cfg = Config { mode, ..Config::default() };
        let words = make("words", &cfg, sr, &pool);
        let late = words.latency();
        Box::new(Self {
            words,
            cords: make("cords", &Config::default(), sr, &pool),
            throat: make("throat", &Config::default(), sr, &pool),
            late,
        })
    }
}

impl Kernel for Apart {
    fn process(&mut self, i: &[&[f32]], o: &mut [&mut [f32]]) {
        assert_eq!(i.len(), DEF.inputs.len());
        let n = o[0].len();
        let mut s = vec![[0.0; BLOCK]; 11];
        {
            let mut to: Vec<&mut [f32]> = s.iter_mut().map(|s| &mut s[..n]).collect();
            let from = [
                inp::NOTE, inp::GATE, inp::TRIG, inp::VEL, inp::SYLLABLE, inp::VIB, inp::VIB_RATE, inp::VIB_DELAY,
                inp::TENSION, inp::GENDER, inp::SPEED, inp::DRIFT, inp::SCOOP, inp::MOUTH,
                inp::PHRASING, inp::ATTACK, inp::REGISTER, inp::BREATHS, inp::OTHER,
            ]
            .map(|k| i[k]);
            self.words.process(&from, &mut to);
        }
        let [note, voice, press, breath, jaw, tongue, lips, nose, shut, hiss, creak] = std::array::from_fn(|k| &s[k][..n]);
        let (mut buzz, mut open) = ([0.0; BLOCK], [0.0; BLOCK]);
        self.cords.process(
            &[note, voice, press, breath, i[inp::AIR], i[inp::GROWL], i[inp::DRIFT], creak],
            &mut [&mut buzz[..n], &mut open[..n]],
        );
        let still = [0.0; BLOCK];
        let still = &still[..n];
        let mouth = [&buzz[..n], &open[..n], note, jaw, tongue, lips, nose, shut, hiss, i[inp::GENDER], i[inp::RING], i[inp::BRIGHT], still];
        self.throat.process(&mouth, &mut o[..1]);
        o[1].copy_from_slice(note);
    }
    fn reset(&mut self) {}
    fn latency(&self) -> usize {
        self.late
    }
}

fn both(notes: &[(f64, f64, f32, &str)], who: &Preset, ports: &[(&str, f32)]) -> [Vec<f32>; 2] {
    [sing_with(notes, who, SR, ports, 1), perform(Apart::kernel(SR, 1), notes, who, SR, ports)]
}

/// Thirds of octaves from 100 Hz to 10 kHz, in dB.
fn thirds(x: &[f32]) -> Vec<f32> {
    let (bin, p) = power(x);
    (0..20)
        .map(|i| {
            let f = 100.0 * 2f32.powf(i as f32 / 3.0);
            let (a, b) = (f * 0.89, f * 1.123);
            let e: f32 = p.iter().enumerate().filter(|(k, _)| (a..b).contains(&(*k as f32 * bin))).map(|(_, e)| e).sum();
            10.0 * (e + 1e-9).log10()
        })
        .collect()
}

#[test]
fn a_voice_in_pieces_sings_like_the_whole() {
    let words = ["sil-", "ver", "moon", "light", "on", "the", "wa-", "ter", "sing", "for", "me", "now"];
    for (name, low) in [("Milo", 50.0), ("Ada", 57.0), ("Wren", 62.0), ("Bram", 43.0), ("Sprite", 67.0), ("Rook", 52.0), ("Juno", 60.0)] {
        let notes: Vec<_> =
            words.iter().enumerate().map(|(i, w)| (0.3 + 0.4 * i as f64, 0.4, low + [0.0, 2.0, 4.0, 7.0][i % 4], *w)).collect();
        let [a, b] = both(&notes, preset(name).unwrap(), &[]);
        assert!(all_finite(&b));
        let (ta, tb) = (thirds(&a), thirds(&b));
        // What lies 45 dB under the loudest band, such as the rumble below the
        // lowest note, nobody hears.
        let least = ta.iter().copied().fold(-200.0, f32::max) - 45.0;
        let off: Vec<f32> = ta.iter().zip(&tb).map(|(a, b)| b.max(least) - a.max(least)).collect();
        println!("{name:7} rms {:.1} / {:.1} dB, peak {:.2} / {:.2}, bands {:.0?}", db(rms(&a)), db(rms(&b)), peak(&a), peak(&b), off);
        // Syllable by syllable: level and brightness.
        for (n, w) in notes.iter().zip(words) {
            let (x, y) = (part(&a, n.0, n.0 + 0.3), part(&b, n.0, n.0 + 0.3));
            let (d, c) = (db(rms(y)) - db(rms(x)), centroid(y, 100.0, 9000.0) / centroid(x, 100.0, 9000.0));
            if d.abs() > 1.5 || !(0.8..1.25).contains(&c) {
                println!("   {w}: {d:+.1} dB, centroid × {c:.2}");
            }
        }
        assert!((db(rms(&b)) - db(rms(&a))).abs() < 1.5, "{name} level");
        let mean = off.iter().map(|d| d.abs()).sum::<f32>() / off.len() as f32;
        assert!(mean < 2.0, "{name} spectrum: {mean}");
    }
}

/// One steady tone through a mouth held still.
fn hum(ports: &[(&str, f32)]) -> Vec<f32> {
    let pool = SamplePool::default();
    let cords = crate::find("cords").unwrap();
    let mut k = make("cords", &Config::default(), SR, &pool);
    let mut t = make("throat", &Config::default(), SR, &pool);
    let value = |def: &crate::kernel::KernelDef| -> Vec<Vec<f32>> {
        def.inputs
            .iter()
            .map(|p| vec![ports.iter().find(|x| x.0 == p.name).map_or(p.default, |x| x.1); BLOCK])
            .collect()
    };
    let (c, mut m) = (value(cords), value(crate::find("throat").unwrap()));
    let mut out = Vec::new();
    for _ in 0..(1.2 * SR) as usize / BLOCK {
        let (mut buzz, mut open, mut y) = ([0.0; BLOCK], [0.0; BLOCK], [0.0; BLOCK]);
        k.process(&c.iter().map(Vec::as_slice).collect::<Vec<_>>(), &mut [&mut buzz, &mut open]);
        (m[0], m[1]) = (buzz.to_vec(), open.to_vec());
        t.process(&m.iter().map(Vec::as_slice).collect::<Vec<_>>(), &mut [&mut y]);
        out.extend(y);
    }
    out.split_off((0.4 * SR) as usize)
}

/// Jaw, tongue and lips do what their names promise: set to the mouth of a
/// vowel, the vowel comes out.
#[test]
fn the_mouth_can_be_moved_by_hand() {
    for v in [IY, EH, AE, AA, AO, UW, ER] {
        let want = tract(v).male;
        let [jaw, tongue, lips] = super::mouth::position(want.map(|f| f.log2()), super::mouth::MAN);
        let x = hum(&[("note", 31.0), ("jaw", jaw), ("tongue", tongue), ("lips", lips), ("ring", 0.0), ("airy", 0.0), ("unrest", 0.0)]);
        let got = formants(&x);
        println!("{} jaw {jaw:.2} tongue {tongue:.2} lips {lips:.2}: want {want:?} got {got:.0?}", v.name());
        for (i, w) in want.iter().enumerate() {
            let near = got.iter().map(|f| (f.0 / *w as f64 - 1.0).abs()).fold(9.0, f64::min);
            assert!(near < [0.12, 0.09, 0.07][i], "{} F{}: {want:?} {got:.0?}", v.name(), i + 1);
        }
    }
}

#[test]
fn every_part_does_something_on_its_own() {
    let plain = hum(&[]);
    let level = db(rms(&plain));
    println!("plain {level:.1} dB, peak {:.2}", peak(&plain));
    let shut = hum(&[("shut", 1.0)]);
    let (a, b) = (share(&shut, 1200.0, 8000.0), share(&plain, 1200.0, 8000.0));
    println!("shut {:.1} dB, highs {a:.1} instead of {b:.1} dB", db(rms(&shut)));
    assert!(db(rms(&shut)) < level && a < b - 12.0);
    let tone = |p: f32| centroid(&hum(&[("press", p)]), 60.0, 8000.0);
    assert!(tone(0.0) < tone(0.5) && tone(0.5) < tone(1.0), "{} {} {}", tone(0.0), tone(0.5), tone(1.0));
    let whisper = hum(&[("voice", 0.0), ("breath", 1.0)]);
    println!("whisper {:.1} dB", db(rms(&whisper)));
    assert!((-26.0..-2.0).contains(&(db(rms(&whisper)) - level)));
    let growl = hum(&[("growl", 1.0), ("unrest", 0.0)]);
    let f = hz_of(60.0);
    assert!(tone_db(&growl, 1.5 * f) > tone_db(&hum(&[("unrest", 0.0)]), 1.5 * f) + 12.0, "no undertone");
    let nose = hum(&[("nose", 1.0)]);
    assert!(share(&nose, 60.0, 400.0) > share(&plain, 60.0, 400.0));
    for x in [&shut, &whisper, &growl, &nose] {
        assert!(all_finite(x) && peak(x) < 1.5);
    }
}

fn hz_of(note: f32) -> f32 {
    crate::math::note_to_hz(note)
}

fn tone_db(x: &[f32], hz: f32) -> f32 {
    db(tone(x, hz, SR))
}

/// Overtone singing: a steady low note, and one of its overtones as a
/// melody above it.
#[test]
fn an_overtone_can_be_whistled() {
    use super::mouth::{MAN, position};
    let f = hz_of(45.0);
    for h in [8, 10, 12] {
        let [_, tongue, _] = position([8.0, (f * h as f32).log2(), 11.0], MAN);
        let sung = |focus| hum(&[("note", 45.0), ("jaw", 0.2), ("tongue", tongue), ("focus", focus), ("press", 0.8), ("unrest", 0.0), ("airy", 0.0)]);
        let x = sung(1.0);
        let level = |k: i32| tone_db(&x, f * k as f32);
        let above = level(h) - level(h - 1).max(level(h + 1));
        println!("overtone {h}: {above:.1} dB above its neighbours, {:.1} dB against the lowest", level(h) - level(1));
        assert!(above > 10.0, "{h}: {above}");
    }
}
