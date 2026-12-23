use innards_song::{Key, Note, PPQ, Tick};

use super::harmony::*;
use super::shape::nearest_line;
use super::*;

const A_MINOR: Key = Key { root: 9, scale: 2 };
const C_MAJOR: Key = Key { root: 0, scale: 1 };
const S: Tick = PPQ / 4;

fn n(start: Tick, len: Tick, key: u8) -> Note {
    Note { start, len, key, vel: 0.8, ..Default::default() }
}
fn all(notes: Vec<Note>) -> Phrase {
    Phrase::new(notes, Pick::new()).or_all()
}
fn starts(p: &Phrase) -> Vec<Tick> {
    p.notes.iter().map(|n| n.start).collect()
}
fn keys(p: &Phrase) -> Vec<u8> {
    p.notes.iter().map(|n| n.key).collect()
}

#[test]
fn a_group_keeps_its_shape_at_the_edges() {
    let mut p = all(vec![n(100, 50, 120), n(300, 50, 100)]);
    p.shift(-500, 20);
    assert_eq!((starts(&p), keys(&p)), (vec![0, 200], vec![127, 107]));
    p.pick = [1].into();
    p.shift(10, -1);
    assert_eq!((starts(&p), keys(&p)), (vec![0, 210], vec![127, 106]));
}

#[test]
fn ends_and_starts_move_without_vanishing() {
    let mut p = all(vec![n(S, S, 60)]);
    p.move_ends(-10 * S);
    assert_eq!(p.notes[0], n(S, SHORTEST, 60));
    let mut p = all(vec![n(S, S, 60)]);
    p.move_starts(-10 * S);
    assert_eq!(p.notes[0], n(0, 2 * S, 60));
    p.move_starts(10 * S);
    assert_eq!(p.notes[0].end(), 2 * S);
    assert_eq!(p.notes[0].len, SHORTEST);
}

#[test]
fn tidy_cuts_and_replaces() {
    let mut p = Phrase::new(vec![n(0, 4 * S, 60), n(2 * S, S, 60), n(2 * S, S, 60), n(0, 4 * S, 61)], [2].into());
    p.notes[2].vel = 0.3;
    p.tidy();
    assert_eq!(p.notes.len(), 3);
    assert_eq!(p.notes[0].len, 2 * S);
    // The picked one won, and is still picked.
    assert_eq!(p.picked().map(|n| n.vel).collect::<Vec<_>>(), [0.3]);
    assert_eq!(p.notes[2].len, 4 * S);
}

#[test]
fn copy_paste_duplicate_delete() {
    let mut p = all(vec![n(S, S, 60), n(2 * S, S, 64)]);
    let c = p.copy();
    assert_eq!(c[0].start, 0);
    p.duplicate(PPQ);
    assert_eq!(starts(&p), [S, 2 * S, S + PPQ, 2 * S + PPQ]);
    assert_eq!(p.pick, [2, 3].into());
    p.delete();
    assert_eq!(starts(&p), [S, 2 * S]);
    assert!(p.pick.is_empty());
}

#[test]
fn split_and_join_are_inverse() {
    let mut p = all(vec![n(0, 4 * S, 60), n(0, S, 67)]);
    assert!(p.split(2 * S));
    assert_eq!(p.notes.len(), 3);
    assert_eq!(p.notes[2], n(2 * S, 2 * S, 60));
    p.join();
    assert_eq!(p.notes, [n(0, 4 * S, 60), n(0, S, 67)]);
    assert!(!p.split(4 * S));
}

#[test]
fn quantise_strength_swing_and_ends() {
    let mut p = all(vec![n(20, 200, 60), n(S + 100, 200, 60)]);
    p.quantise(S, 0.5, 0.5, false, 0);
    assert_eq!(starts(&p), [10, S + 50]);
    let mut p = all(vec![n(20, 200, 60), n(S - 30, 270, 60)]);
    p.quantise(S, 1.0, 2.0 / 3.0, true, 0);
    assert_eq!(starts(&p), [0, 320]);
    assert_eq!(p.notes[1].end(), 480);
    assert_eq!(nearest_line(-10, S, 0.5), 0);
    // A clip that begins off the grid.
    let mut p = all(vec![n(20, 200, 60)]);
    p.quantise(S, 1.0, 0.5, false, 100);
    assert_eq!(starts(&p), [100]);
}

#[test]
fn humanise_is_small_and_repeatable() {
    let make = |seed| {
        let mut p = all((0..32).map(|i| n(i * S, S, 60)).collect());
        p.humanise(20, 0.1, 0, seed);
        p
    };
    assert_eq!(make(1), make(1));
    assert_ne!(make(1), make(2));
    for (i, x) in make(1).notes.iter().enumerate() {
        assert!((x.start - i as Tick * S).abs() <= 20 && (x.vel - 0.8).abs() <= 0.101);
    }
}

#[test]
fn legato_treats_chords_as_one() {
    let mut p = all(vec![n(0, S, 60), n(5, S, 64), n(PPQ, S, 60)]);
    p.legato(0);
    assert_eq!(p.notes.iter().map(|n| n.len).collect::<Vec<_>>(), [PPQ, PPQ - 5, S]);
    p.staccato(0.5);
    assert_eq!(p.notes[0].len, PPQ / 2);
}

#[test]
fn mirrors() {
    let mut p = all(vec![n(0, S, 60), n(S, 3 * S, 64), n(4 * S, S, 67)]);
    let q = p.clone();
    p.reverse();
    assert_eq!(starts(&p), [4 * S, S, 0]);
    p.reverse();
    assert_eq!(p, q);
    p.invert(None);
    assert_eq!(keys(&p), [67, 63, 60]);
    p.invert(None);
    assert_eq!(p, q);
    p.invert(Some(C_MAJOR));
    assert_eq!(keys(&p), [67, 64, 60]);
}

#[test]
fn stretch_from_the_first_note() {
    let mut p = all(vec![n(S, S, 60), n(3 * S, S, 60)]);
    p.stretch(2.0);
    assert_eq!(p.notes, [n(S, 2 * S, 60), n(5 * S, 2 * S, 60)]);
    p.stretch(0.5);
    assert_eq!(p.notes, [n(S, S, 60), n(3 * S, S, 60)]);
}

#[test]
fn scales() {
    for k in 0..128u8 {
        if A_MINOR.contains(k) {
            assert_eq!(from_degree(A_MINOR, degree(A_MINOR, k)), k);
            assert_eq!(snap(A_MINOR, k), k);
        }
    }
    assert_eq!(step(A_MINOR, 69, 1), 71);
    assert_eq!(step(A_MINOR, 69, 7), 81);
    assert_eq!(step(A_MINOR, 69, -1), 67);
    // From between the tones.
    assert_eq!((step(A_MINOR, 70, 1), step(A_MINOR, 70, -1)), (71, 69));
    assert_eq!(snap(A_MINOR, 70), 69);
    assert_eq!(nearest_tone(A_MINOR, 60, 0), 57);
}

#[test]
fn strums_and_arpeggios() {
    let chord = || all(vec![n(0, PPQ, 60), n(0, PPQ, 64), n(0, PPQ, 67)]);
    let mut p = chord();
    p.strum(60, Strum::Down, 0.5);
    assert_eq!(starts(&p), [60, 30, 0]);
    assert!(p.notes.iter().all(|n| n.end() == PPQ));
    assert!((p.notes[0].vel - 0.4).abs() < 1e-6);
    let line = |how, oct| {
        let mut p = chord();
        p.arpeggiate(how, S, oct, 0.5, 3);
        assert_eq!(starts(&p), [0, S, 2 * S, 3 * S]);
        assert_eq!(p.pick.len(), 4);
        keys(&p)
    };
    assert_eq!(line(Arp::Up, 1), [60, 64, 67, 60]);
    assert_eq!(line(Arp::Up, 2), [60, 64, 67, 72]);
    assert_eq!(line(Arp::Down, 1), [67, 64, 60, 67]);
    assert_eq!(line(Arp::UpDown, 1), [60, 64, 67, 64]);
    assert_eq!(line(Arp::Inward, 1), [60, 67, 64, 60]);
    line(Arp::Random, 1);
}

#[test]
fn velocity_ramp() {
    let mut p = all((0..5).map(|i| n(i * S, S, 60)).collect());
    p.ramp(0.2, 1.0);
    let v: Vec<f32> = p.notes.iter().map(|n| (n.vel * 10.0).round()).collect();
    assert_eq!(v, [2.0, 4.0, 6.0, 8.0, 10.0]);
}

#[test]
fn euclidean_rhythms() {
    let s = |h, n, r| euclid(h, n, r).iter().map(|b| if *b { 'x' } else { '.' }).collect::<String>();
    assert_eq!(s(4, 16, 0), "x...x...x...x...");
    assert_eq!(s(3, 8, 0), "x..x..x.");
    assert_eq!(s(3, 8, 1), "..x..x.x");
    assert_eq!(s(0, 4, 0), "....");
    assert_eq!(s(9, 4, 2), "xxxx");
    for hits in 0..=13 {
        assert_eq!(euclid(hits, 13, 5).iter().filter(|b| **b).count(), hits);
    }
}

#[test]
fn melodies_stay_in_key_and_range() {
    for seed in 0..20 {
        let m = Melody { seed, density: 0.6, leaps: 0.5, range: 10, middle: 69 };
        let v = m.write(A_MINOR, S, 4 * PPQ, 0, 16 * PPQ);
        assert!(v.len() > 8, "{seed}: {}", v.len());
        assert_eq!(v, m.write(A_MINOR, S, 4 * PPQ, 0, 16 * PPQ));
        assert!(v.iter().all(|n| A_MINOR.contains(n.key) && (55..85).contains(&n.key)), "{v:?}");
        assert!(v.iter().all(|n| n.end() <= 16 * PPQ && n.len > 0));
        assert!(v.windows(2).all(|w| w[0].end() <= w[1].start));
        assert_eq!(v.last().map(|n| n.key % 12), Some(9));
    }
}

#[test]
fn drum_feel() {
    let beat = || all((0..16).map(|i| n(i * S, S, 42)).chain([n(PPQ, S, 38), n(3 * PPQ, S, 38)]).collect());
    let f = Feel { swing: 0.6, accents: 1.0, ghosts: 1.0, loose: 0.0, seed: 1 };
    let mut p = beat();
    p.feel(&f, 0, 4 * PPQ);
    assert_eq!(p.notes[1].start, S + 48);
    assert_eq!(p.notes[2].start, 2 * S);
    assert!(p.notes[0].vel > p.notes[2].vel && p.notes[2].vel > p.notes[1].vel);
    let ghosts: Vec<_> = p.notes[18..].iter().collect();
    assert!(!ghosts.is_empty() && ghosts.iter().all(|n| n.key == 38 && n.vel < 0.35 && n.start < 4 * PPQ));
}

#[test]
fn stamps_and_names() {
    let mut s = Stamp::default();
    assert_eq!(s.keys(A_MINOR, 57), [57, 60, 64]);
    assert_eq!(s.keys(A_MINOR, 58), [57, 60, 64]);
    s.size = 4;
    s.inversion = 1;
    assert_eq!(s.keys(C_MAJOR, 60), [64, 67, 71, 72]);
    s = Stamp { kind: 2, open: true, ..Stamp::default() };
    assert_eq!(s.keys(C_MAJOR, 60), [60, 67, 75]);
    assert_eq!(name(&[57, 60, 64, 67], A_MINOR).as_deref(), Some("Am7"));
    assert_eq!(name(&[52, 57, 60], A_MINOR).as_deref(), Some("Am/E"));
    assert_eq!(name(&[60, 61, 62], A_MINOR), None);
    assert_eq!(name(&[], A_MINOR), None);
    assert_eq!(name(&[56, 60, 63], C_MAJOR).as_deref(), Some("A♭"));
    assert_eq!(name(&[56, 59, 62], A_MINOR).as_deref(), Some("G♯dim"));
    for (what, k) in CHORDS.iter().skip(1) {
        let keys: Vec<u8> = k.iter().map(|s| 48 + s).collect();
        assert!(name(&keys, C_MAJOR).is_some_and(|n| n.starts_with('C')), "{what}");
    }
}

#[test]
fn next_chords_fit_the_key() {
    let names = |k, last: &[u8]| suggest(k, last).into_iter().map(|n| (n.name, n.roman)).collect::<Vec<_>>();
    let s = |a: &str, b: &str| (a.to_string(), b.to_string());
    let after_g = names(C_MAJOR, &[55, 59, 62]);
    assert_eq!(after_g[0], s("C", "I"));
    let after_dm = names(A_MINOR, &[50, 53, 57]);
    assert_eq!(after_dm[0], s("E7", "V7"));
    assert_eq!(names(A_MINOR, &[])[0], s("Am", "i"));
    // The fifth step with its raised third goes home.
    assert_eq!(names(A_MINOR, &[56, 59, 62, 64])[0], s("Am", "i"));
    // Voices move little, and sevenths stay sevenths.
    for x in suggest(A_MINOR, &[57, 60, 64, 67]) {
        assert_eq!(x.keys.len(), 4, "{x:?}");
        assert!(x.keys.iter().all(|k| (50..76).contains(k)), "{x:?}");
    }
    // A bass far below goes to the root.
    let x = &suggest(C_MAJOR, &[31, 55, 59, 62])[0];
    assert_eq!((x.keys[0], x.name.as_str()), (36, "C"));
}

#[test]
fn words() {
    let mut p = all(vec![n(S, S, 60), n(0, S, 62), n(2 * S, S, 64), n(3 * S, S, 64)]);
    p.sing(&["hel-".into(), "lo".into(), "-".into()]);
    assert_eq!(p.notes.iter().map(|n| n.lyric.as_str()).collect::<Vec<_>>(), ["lo", "hel-", "-", ""]);
    assert_eq!(p.words(), "hel-lo -");
    p.notes[3].lyric = "you".into();
    assert_eq!(p.words(), "hel-lo - you");
}
