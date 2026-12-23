//! Scales, chords, and which chord could come next.

use innards_song::{Key, NOTE_NAMES, SCALES};

/// Semitones of the scale's tones above its root.
pub fn tones(key: Key) -> &'static [u8] {
    SCALES.get(key.scale as usize).map_or(SCALES[0].1, |s| s.1)
}

/// The scale with every semitone doesn't tell anything about a song.
pub fn has_scale(key: Key) -> bool {
    tones(key).len() < 12
}

/// Number of the scale tone at or just below `note`, counted from the
/// lowest root.
pub fn degree(key: Key, note: u8) -> i32 {
    let t = tones(key);
    let rel = note as i32 - key.root as i32;
    let pc = rel.rem_euclid(12) as u8;
    let below = t.iter().rposition(|s| *s <= pc).unwrap_or(0);
    rel.div_euclid(12) * t.len() as i32 + below as i32
}

/// Inverse of [`degree`], kept within the keyboard by octaves.
pub fn from_degree(key: Key, d: i32) -> u8 {
    let t = tones(key);
    let n = t.len() as i32;
    let mut k = key.root as i32 + 12 * d.div_euclid(n) + t[d.rem_euclid(n) as usize] as i32;
    while k < 0 {
        k += 12;
    }
    while k > 127 {
        k -= 12;
    }
    k as u8
}

/// The nearest tone of the scale; of two equally near the lower.
pub fn snap(key: Key, note: u8) -> u8 {
    let fits = |k: i32| (0..128).contains(&k) && key.contains(k as u8);
    let n = note as i32;
    (0..12).flat_map(|d| [n - d, n + d]).find(|k| fits(*k)).unwrap_or(n) as u8
}

/// `steps` scale tones up or down. A note outside the scale first moves to
/// the neighbour in that direction, which counts as a step.
pub fn step(key: Key, note: u8, steps: i32) -> u8 {
    let inside = key.contains(note);
    let d = degree(key, note);
    let d = if !inside && steps < 0 { d + 1 } else { d };
    if steps == 0 { note } else { from_degree(key, d + steps) }
}

/// The key nearest to `note` that is scale tone `nth` (0 = root) in some
/// octave.
pub fn nearest_tone(key: Key, note: u8, nth: usize) -> u8 {
    let t = tones(key);
    let pc = (key.root as i32 + t[nth % t.len()] as i32) % 12;
    let up = (pc - note as i32).rem_euclid(12);
    let k = if up <= 6 { note as i32 + up } else { note as i32 + up - 12 };
    if k > 127 { (k - 12) as u8 } else if k < 0 { (k + 12) as u8 } else { k as u8 }
}

/// Chords to stamp: name, semitones. The first is built from the song's
/// scale instead.
pub const CHORDS: &[(&str, &[u8])] = &[
    ("In key", &[]),
    ("Major", &[0, 4, 7]),
    ("Minor", &[0, 3, 7]),
    ("Diminished", &[0, 3, 6]),
    ("Augmented", &[0, 4, 8]),
    ("Sus 2", &[0, 2, 7]),
    ("Sus 4", &[0, 5, 7]),
    ("Fifth", &[0, 7, 12]),
    ("Sixth", &[0, 4, 7, 9]),
    ("Minor sixth", &[0, 3, 7, 9]),
    ("Seventh", &[0, 4, 7, 10]),
    ("Major seventh", &[0, 4, 7, 11]),
    ("Minor seventh", &[0, 3, 7, 10]),
    ("Half-diminished", &[0, 3, 6, 10]),
    ("Add 9", &[0, 4, 7, 14]),
    ("Ninth", &[0, 4, 7, 10, 14]),
    ("Major ninth", &[0, 4, 7, 11, 14]),
    ("Minor ninth", &[0, 3, 7, 10, 14]),
];

/// A chord to put on the grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stamp {
    /// Index into [`CHORDS`].
    pub kind: usize,
    /// Tones of the chord in key: 3 triad, 4 seventh, 5 ninth.
    pub size: usize,
    /// How many of the lowest tones go up an octave.
    pub inversion: usize,
    /// Every second tone an octave up.
    pub open: bool,
}

impl Default for Stamp {
    fn default() -> Self {
        Self { kind: 0, size: 3, inversion: 0, open: false }
    }
}

impl Stamp {
    /// The keys of the chord on `root`, rising.
    pub fn keys(&self, key: Key, root: u8) -> Vec<u8> {
        let mut k: Vec<i32> = match self.kind {
            0 => {
                let d = degree(key, snap(key, root));
                // In scales of fewer tones, thirds are every second tone too.
                (0..self.size as i32).map(|i| from_degree(key, d + 2 * i) as i32).collect()
            }
            n => CHORDS[n.min(CHORDS.len() - 1)].1.iter().map(|s| root as i32 + *s as i32).collect(),
        };
        for _ in 0..self.inversion.min(k.len().saturating_sub(1)) {
            let low = k.remove(0);
            k.push(low + 12);
        }
        if self.open {
            k.iter_mut().skip(1).step_by(2).for_each(|k| *k += 12);
        }
        k.sort_unstable();
        k.dedup();
        k.into_iter().filter(|k| (0..128).contains(k)).map(|k| k as u8).collect()
    }
}

/// Name of a chord from its keys: `F♯m7/A`. `None` if it is no chord known
/// here.
pub fn name(keys: &[u8]) -> Option<String> {
    let (root, quality, bass) = identify(keys)?;
    let over = if root == bass { String::new() } else { format!("/{}", NOTE_NAMES[bass as usize]) };
    Some(format!("{}{quality}{over}", NOTE_NAMES[root as usize]))
}

/// Pitch class of the root, quality, pitch class of the bass.
fn identify(keys: &[u8]) -> Option<(u8, &'static str, u8)> {
    let bass = *keys.iter().min()? % 12;
    let mut pcs: Vec<u8> = keys.iter().map(|k| k % 12).collect();
    pcs.sort_unstable();
    pcs.dedup();
    // The bass is most likely the root.
    let roots = std::iter::once(bass).chain(pcs.iter().copied().filter(|p| *p != bass));
    for root in roots {
        let mut rel: Vec<u8> = pcs.iter().map(|p| (p + 12 - root) % 12).collect();
        rel.sort_unstable();
        if let Some(q) = quality(&rel) {
            return Some((root, q, bass));
        }
    }
    None
}

fn quality(rel: &[u8]) -> Option<&'static str> {
    Some(match rel {
        [0, 4, 7] | [0, 4] => "",
        [0, 3, 7] | [0, 3] => "m",
        [0, 3, 6] => "dim",
        [0, 4, 8] => "aug",
        [0, 2, 7] => "sus2",
        [0, 5, 7] => "sus4",
        [0, 7] => "5",
        [0, 4, 7, 9] => "6",
        [0, 3, 7, 9] => "m6",
        [0, 4, 7, 10] | [0, 4, 10] => "7",
        [0, 4, 7, 11] | [0, 4, 11] => "maj7",
        [0, 3, 7, 10] | [0, 3, 10] => "m7",
        [0, 3, 6, 10] => "m7♭5",
        [0, 3, 6, 9] => "dim7",
        [0, 2, 4, 7] => "add9",
        [0, 2, 3, 7] => "m add9",
        [0, 2, 4, 7, 10] => "9",
        [0, 2, 4, 7, 11] => "maj9",
        [0, 2, 3, 7, 10] => "m9",
        _ => return None,
    })
}

/// A chord that could follow.
#[derive(Clone, Debug, PartialEq)]
pub struct Next {
    /// `E7`
    pub name: String,
    /// `V7`
    pub roman: String,
    /// What it does to the ear, in two or three words.
    pub feel: &'static str,
    /// Voiced close to the chord before.
    pub keys: Vec<u8>,
}

/// Where each step of a seven-tone scale likes to go, best first.
const MOVES: [&[usize]; 7] = [
    &[3, 5, 4, 1, 2],
    &[4, 6, 3, 0],
    &[5, 3, 1],
    &[4, 0, 1, 5],
    &[0, 5, 3],
    &[3, 1, 4, 2],
    &[0, 2, 5],
];
const FEEL: [&str; 7] = ["comes home", "moves on", "drifts", "opens up", "wants home", "a softer home", "on edge"];
const ROMAN: [&str; 7] = ["I", "II", "III", "IV", "V", "VI", "VII"];

/// Chords only make sense in scales of seven: the nearest one.
fn seven(key: Key) -> Key {
    let scale = match SCALES.get(key.scale as usize).map_or("", |s| s.0) {
        "minor pentatonic" | "blues" => 2,
        "chromatic" | "major pentatonic" | "whole tone" => 1,
        _ => key.scale,
    };
    Key { scale, ..key }
}

/// What could come after the chord `last` (empty: how to begin) in this key.
pub fn suggest(key: Key, last: &[u8]) -> Vec<Next> {
    let key = seven(key);
    let t = tones(key);
    let pc = |d: usize| (key.root + t[d % 7]) % 12;
    let triad = |d: usize| [pc(d), pc(d + 2), pc(d + 4)];
    let here = (!last.is_empty()).then(|| {
        // Its root says most about a chord, else its bass.
        let bass = last.iter().min().map_or(0, |k| k % 12);
        let root = identify(last).map_or(bass, |c| c.0);
        let score = |d: &usize| {
            let c = triad(*d);
            let shared = last.iter().map(|k| k % 12).filter(|p| c.contains(p)).count() * 4 / last.len().max(1);
            2 * shared + (c[0] == root) as usize * 5
        };
        (0..7).max_by_key(|d| (score(d), 7 - d)).unwrap_or(0)
    });
    let ways: Vec<usize> = match here {
        Some(d) => MOVES[d].to_vec(),
        None => vec![0, 5, 3, 1],
    };
    let tense = identify(last).is_some_and(|c| c.1 == "7");
    let sevenths = !tense && last.iter().map(|k| k % 12).collect::<std::collections::BTreeSet<_>>().len() > 3;
    let mut out: Vec<Next> = Vec::new();
    for d in ways {
        let mut c = triad(d).to_vec();
        // In minor, the fifth step pulls home only with a raised third.
        let pull = d == 4 && (c[1] + 12 - c[0]) % 12 == 3 && (t[2] == 3);
        if pull {
            c[1] = (c[1] + 1) % 12;
        }
        if sevenths || pull {
            c.push(pc(d + 6));
        }
        out.push(voiced(d, c, last, key));
    }
    // One from outside: the fifth of where it would go first.
    if let Some(d) = here {
        let goal = pc(MOVES[d][0]);
        let root = (goal + 7) % 12;
        let c = vec![root, (root + 4) % 12, (root + 7) % 12, (root + 10) % 12];
        let mut n = voiced(4, c, last, key);
        n.roman = format!("V7/{}", roman(MOVES[d][0], &triad(MOVES[d][0])));
        n.feel = "a surprise";
        if !out.iter().any(|o| o.name == n.name) {
            out.push(n);
        }
    }
    out
}

fn roman(d: usize, c: &[u8]) -> String {
    let third = (c[1] + 12 - c[0]) % 12;
    let fifth = (c[2] + 12 - c[0]) % 12;
    let r = ROMAN[d];
    match (third, fifth) {
        (3, 6) => format!("{}°", r.to_lowercase()),
        (3, _) => r.to_lowercase(),
        _ => r.into(),
    }
}

fn voiced(d: usize, pcs: Vec<u8>, last: &[u8], key: Key) -> Next {
    let keys = near(&pcs, last, key);
    let mut rel: Vec<u8> = pcs.iter().map(|p| (p + 12 - pcs[0]) % 12).collect();
    rel.sort_unstable();
    let q = quality(&rel).unwrap_or("");
    let more = if pcs.len() > 3 { "7" } else { "" };
    Next {
        name: format!("{}{q}", NOTE_NAMES[pcs[0] as usize % 12]),
        roman: format!("{}{more}", roman(d, &pcs)),
        feel: FEEL[d],
        keys,
    }
}

/// The position of the chord that moves the voices of `last` the least. A
/// bass set apart from the rest goes to the root.
fn near(pcs: &[u8], last: &[u8], key: Key) -> Vec<u8> {
    let mut was: Vec<i32> = last.iter().map(|k| *k as i32).collect();
    was.sort_unstable();
    was.dedup();
    let around = |pc: u8, k: i32| nearest_tone(Key { root: pc, scale: 1 }, k.clamp(0, 127) as u8, 0) as i32;
    if was.is_empty() {
        let root = around(pcs[0], 54 + key.root as i32 % 3);
        return pcs.iter().map(|p| (root + (*p as i32 - pcs[0] as i32).rem_euclid(12)) as u8).collect();
    }
    let bass = (was.len() > 3 && was[1] - was[0] >= 7).then(|| was.remove(0));
    let mid = was.iter().sum::<i32>() / was.len() as i32;
    let mut best = (i32::MAX, Vec::new());
    for low in mid - 18..=mid + 6 {
        if low < 0 || !pcs.contains(&(low.rem_euclid(12) as u8)) {
            continue;
        }
        // Closed position upwards from `low`.
        let mut v: Vec<i32> = pcs.iter().map(|p| low + (*p as i32 - low).rem_euclid(12)).collect();
        v.sort_unstable();
        let far = |a: &i32, to: &[i32]| to.iter().map(|b| (a - b).abs()).min().unwrap_or(0);
        let cost = v.iter().map(|k| far(k, &was)).sum::<i32>() + was.iter().map(|k| far(k, &v)).sum::<i32>();
        if cost < best.0 {
            best = (cost, v);
        }
    }
    let mut out: Vec<i32> = bass.map(|b| around(pcs[0], b)).into_iter().chain(best.1).collect();
    out.sort_unstable();
    out.dedup();
    out.into_iter().filter(|k| (0..128).contains(k)).map(|k| k as u8).collect()
}
