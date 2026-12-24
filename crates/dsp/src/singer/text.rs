//! English text to syllables: dictionary, morphology, letter-to-sound rules,
//! syllable division and the assignment of a lyric line to notes.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::numbers::spoken;
use super::phone::{Manner, Phone, Phone::*};
use super::ways::{self, Way, is_hold};

/// Most phones on either side of a nucleus. Generous, because a whole word
/// sung on one note packs its unstressed syllables in there too.
pub const MAX_SIDE: usize = 10;

/// A short inline list of phones, so a [`Syllable`] needs no heap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Phones {
    len: u8,
    p: [Phone; MAX_SIDE],
}

impl Phones {
    pub const EMPTY: Phones = Phones {
        len: 0,
        p: [AA; MAX_SIDE],
    };
    /// Anything past [`MAX_SIDE`] is dropped.
    pub fn push(&mut self, p: Phone) {
        if (self.len as usize) < MAX_SIDE {
            self.p[self.len as usize] = p;
            self.len += 1;
        }
    }
}

impl std::ops::Deref for Phones {
    type Target = [Phone];
    fn deref(&self) -> &[Phone] {
        &self.p[..self.len as usize]
    }
}

impl FromIterator<Phone> for Phones {
    fn from_iter<T: IntoIterator<Item = Phone>>(it: T) -> Self {
        let mut s = Self::EMPTY;
        it.into_iter().for_each(|p| s.push(p));
        s
    }
}

/// What one note sings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Syllable {
    pub onset: Phones,
    /// The held sound: normally a vowel, but "mmm" holds an M.
    pub vowel: Phone,
    pub coda: Phones,
    /// 2 the weight of its word, 1 a small word that leans on its
    /// neighbours ("the", "of", "and"), 0 an unstressed syllable.
    pub stress: u8,
    /// A word begins with it.
    pub first: bool,
    /// Continues the vowel of the note before (melisma): no new attack.
    pub tie: bool,
    /// The vowel goes on in the next note, which also has the coda.
    pub open: bool,
    /// How to sing it, beyond its note.
    pub way: Way,
}

impl Syllable {
    /// A plain "ah".
    pub const AH: Syllable = Syllable {
        onset: Phones::EMPTY,
        vowel: AA,
        coda: Phones::EMPTY,
        stress: 2,
        first: true,
        tie: false,
        open: false,
        way: Way::PLAIN,
    };
    pub fn phones(&self) -> impl Iterator<Item = Phone> + '_ {
        self.onset
            .iter()
            .chain(std::iter::once(&self.vowel))
            .chain(self.coda.iter())
            .copied()
    }
}

/// Phonetic spelling that [`syllabify`] reads back, e.g. `HH AX L OW`.
impl std::fmt::Display for Syllable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.tie {
            write!(f, "- ")?;
        }
        for (i, p) in self.phones().enumerate() {
            write!(f, "{}{}", if i > 0 { " " } else { "" }, p.name())?;
        }
        Ok(())
    }
}

/// A phone of a word, before it is cut into syllables.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tok {
    p: Phone,
    stress: bool,
    /// An explicit syllable boundary comes before this phone.
    cut: bool,
}

/// Number of words in the embedded dictionary.
pub fn dictionary_len() -> usize {
    dict().len()
}

fn dict() -> &'static HashMap<&'static str, &'static str> {
    static D: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    D.get_or_init(|| {
        let mut m = HashMap::new();
        for line in include_str!("dict.txt").lines().filter(|l| !l.starts_with('#')) {
            let mut w = line.split_whitespace();
            while let (Some(k), Some(v)) = (w.next(), w.next()) {
                m.entry(k).or_insert(v);
            }
        }
        m
    })
}

/// Read the one-character code. Unmarked words are stressed on their first
/// full vowel.
fn decode(code: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut stress = false;
    for c in code.chars() {
        if c == '\'' {
            stress = true;
        } else if let Some(p) = Phone::from_code(c) {
            out.push(Tok {
                p,
                stress: stress && p.is_vowel(),
                cut: false,
            });
            stress &= !p.is_vowel();
        }
    }
    if !out.iter().any(|t| t.stress) {
        let full = out.iter().position(|t| t.p.is_vowel() && t.p != AX);
        if let Some(i) = full.or_else(|| out.iter().position(|t| t.p.is_vowel())) {
            out[i].stress = true;
        }
    }
    out
}

fn toks(phones: &[Phone]) -> impl Iterator<Item = Tok> + '_ {
    phones.iter().map(|p| Tok {
        p: *p,
        stress: false,
        cut: false,
    })
}

/// Lower case, straight apostrophes, no other punctuation.
fn normalise(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    for c in word.chars().flat_map(char::to_lowercase) {
        let plain = match c {
            '’' | '‘' | '`' | '´' | 'ʼ' | '′' => "'",
            'à' | 'á' | 'â' | 'ä' | 'å' | 'ã' | 'ā' | 'ă' | 'ą' => "a",
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ě' | 'ę' => "e",
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => "i",
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' | 'ø' | 'ō' | 'ő' => "o",
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => "u",
            'ý' | 'ÿ' => "y",
            'ñ' | 'ń' | 'ň' => "n",
            'ç' | 'ć' | 'č' => "c",
            'š' | 'ś' | 'ş' | 'ș' => "s",
            'ž' | 'ź' | 'ż' => "z",
            'ř' => "r",
            'ł' => "l",
            'ť' | 'ţ' | 'ț' => "t",
            'ď' | 'đ' => "d",
            'ğ' => "g",
            'ß' => "ss",
            'æ' => "ae",
            'œ' => "oe",
            'þ' | 'ð' => "th",
            c => {
                if c.is_ascii_alphanumeric() || c == '\'' {
                    out.push(c);
                }
                ""
            }
        };
        out.push_str(plain);
    }
    out
}

/// Phones of one word, best source first: dictionary, dictionary plus
/// inflection, compound of two dictionary words, spelling rules.
fn pronounce(word: &str) -> Vec<Tok> {
    if let Some(t) = known(word) {
        return t;
    }
    let bare: String = word.chars().filter(|c| *c != '\'').collect();
    known(&bare)
        .or_else(|| compound(&bare).map(|c| c.1))
        .or_else(|| letter(&bare))
        .or_else(|| drawn_out(&bare))
        .or_else(|| over_and_over(&bare))
        .unwrap_or_else(|| by_rules(&bare))
}

fn known(word: &str) -> Option<Vec<Tok>> {
    dict().get(word).map(|c| decode(c)).or_else(|| inflected(word)).or_else(|| dropped_g(word))
}

/// "nothin'", also without the apostrophe: the word with its g, whose NG
/// became an N. A short rest is no verb ("cabin").
fn dropped_g(word: &str) -> Option<Vec<Tok>> {
    let w = word.strip_suffix('\'').unwrap_or(word);
    if w.len() < 5 || !w.ends_with("in") {
        return None;
    }
    let w = format!("{w}g");
    let mut t = dict().get(w.as_str()).map(|c| decode(c)).or_else(|| inflected(&w))?;
    let last = t.last_mut().filter(|t| t.p == NG)?;
    last.p = N;
    Some(t)
}

/// The name of a letter that stands alone. A lone "m" is hummed.
fn letter(word: &str) -> Option<Vec<Tok>> {
    const NAMES: [&str; 26] = [
        "e", "bi", "si", "di", "i", "Ef", "ji", "eC", "Y", "je", "ke", "El", "Em", "En", "o", "pi", "kyu", "ar", "Es", "ti", "yu",
        "vi", "dVb@lyu", "Eks", "wY", "zi",
    ];
    match word.as_bytes() {
        [c @ b'a'..=b'z'] => Some(decode(NAMES[(c - b'a') as usize])),
        _ => None,
    }
}

/// "lalala", "hahaha": one known piece, three times or more.
fn over_and_over(word: &str) -> Option<Vec<Tok>> {
    if !word.is_ascii() {
        return None;
    }
    let n = (2..=word.len() / 3).find(|n| word.len().is_multiple_of(*n) && word.as_bytes().chunks(*n).all(|c| c == &word.as_bytes()[..*n]))?;
    Some(known(&word[..n])?.repeat(word.len() / n))
}

/// "sooo", "yeahh", "looove": a known word whose letters are drawn out.
fn drawn_out(word: &str) -> Option<Vec<Tok>> {
    let runs = || word.as_bytes().chunk_by(|a, b| a == b);
    // Two of these at the end are no spelling, "caress" is.
    let twice = runs().last().is_some_and(|r| r.len() == 2 && b"hywaui".contains(&r[0]));
    if !twice && !runs().any(|r| r.len() > 2) {
        return None;
    }
    let short = |most: usize, end: usize| -> String {
        let n = runs().count();
        let cut = |(i, r): (usize, &[u8])| {
            let len = if r.len() > 2 { most } else { r.len() }.min(if i + 1 == n { end } else { r.len() });
            String::from_utf8_lossy(&r[..len]).into_owned()
        };
        runs().enumerate().map(cut).collect()
    };
    [(2, 2), (2, 1), (1, 2), (1, 1)].into_iter().find_map(|(most, end)| known(&short(most, end)))
}

/// The dictionary form a suffix was added to: as is, with a dropped e, with
/// a doubled consonant, or with y turned into i. An apostrophe leaves a y
/// alone: "ain't" is not "ay" with an ending.
fn stem(s: &str, suffix: &str) -> Option<Vec<Tok>> {
    let get = |w: &str| dict().get(w).map(|c| decode(c));
    let b = s.as_bytes();
    let n = b.len();
    if n < 2 {
        return None;
    }
    let e = || get(&format!("{s}e"));
    // "hop" doubles its p, so "hoping" and "hopes" are from "hope".
    let short = n > 2 && consonant(b[n - 1]) && !b"wx".contains(&b[n - 1]) && vowel(b[n - 2]) && !vowel(b[n - 3]);
    let same = if short && suffix.starts_with(['e', 'i']) { e().or_else(|| get(s)) } else { get(s).or_else(e) };
    same.or_else(|| if n > 3 && b[n - 1] == b[n - 2] { get(&s[..n - 1]) } else { None })
        .or_else(|| s.strip_suffix('i').filter(|_| !suffix.contains('\'')).and_then(|r| get(&format!("{r}y"))))
}

fn inflected(word: &str) -> Option<Vec<Tok>> {
    // Suffixes with a fixed sound.
    const FIXED: [(&str, &[Phone]); 19] = [
        ("ingly", &[IH, NG, L, IY]),
        ("ing", &[IH, NG]),
        ("in'", &[IH, N]),
        ("ings", &[IH, NG, Z]),
        ("lessly", &[L, AX, S, L, IY]),
        ("fully", &[F, AX, L, IY]),
        ("iness", &[IY, N, AX, S]),
        ("ness", &[N, AX, S]),
        ("less", &[L, AX, S]),
        ("ful", &[F, AX, L]),
        ("est", &[IH, S, T]),
        ("ers", &[ER, Z]),
        ("er", &[ER]),
        ("ly", &[L, IY]),
        ("ship", &[SH, IH, P]),
        ("'ll", &[AX, L]),
        ("n't", &[AX, N, T]),
        ("'ve", &[AX, V]),
        ("'re", &[ER]),
    ];
    let with = |mut t: Vec<Tok>, s: &[Phone]| {
        t.extend(toks(s));
        t
    };
    // Plurals, possessives and past tenses agree with the sound before.
    for (suffix, stop) in [("'s", D), ("s'", D), ("es", D), ("s", D), ("ed", T), ("'d", T)] {
        let Some(t) = word.strip_suffix(suffix).and_then(|s| stem(s, suffix)) else {
            continue;
        };
        let last = t.last()?.p;
        let tail: &[Phone] = if stop == D {
            match last {
                S | Z | SH | ZH | CH | JH => &[IH, Z],
                p if p.voiced() => &[Z],
                _ => &[S],
            }
        } else {
            match last {
                T | D => &[IH, D],
                p if p.voiced() => &[D],
                _ => &[T],
            }
        };
        return Some(with(t, tail));
    }
    for (suffix, s) in FIXED {
        if let Some(t) = word.strip_suffix(suffix).and_then(|s| stem(s, suffix)) {
            return Some(with(t, s));
        }
    }
    // Double inflections and prefixes, one level deep.
    for (suffix, s) in [("ingly", &[IH, NG, L, IY][..]), ("edly", &[IH, D, L, IY])] {
        if let Some(t) = word.strip_suffix(suffix).and_then(|s| stem(s, suffix)) {
            return Some(with(t, s));
        }
    }
    for (prefix, code) in [("un", "Vn"), ("re", "ri"), ("over", "ovR"), ("under", "VndR"), ("out", "Wt"), ("mis", "mIs")] {
        let Some(rest) = word.strip_prefix(prefix).filter(|r| r.len() > 2) else {
            continue;
        };
        if let Some(t) = dict().get(rest).map(|c| decode(c)).or_else(|| inflected(rest)) {
            let mut v = decode(code);
            v.iter_mut().for_each(|t| t.stress = false);
            v.extend(t);
            return Some(v);
        }
    }
    None
}

/// "starlight" → star + light, and where it was cut. Both halves must be
/// known and not tiny.
fn compound(word: &str) -> Option<(usize, Vec<Tok>)> {
    if !word.is_ascii() || word.len() < 6 {
        return None;
    }
    // Longest first half wins; the main stress stays there.
    (3..=word.len() - 3).rev().find_map(|i| {
        let (a, b) = word.split_at(i);
        let mut v = known(a)?;
        let mut t = known(b)?;
        t.iter_mut().for_each(|t| t.stress = false);
        t[0].cut = true;
        v.extend(t);
        Some((i, v))
    })
}

struct Rule {
    left: &'static [u8],
    mid: &'static [u8],
    right: &'static [u8],
    out: &'static str,
}

fn rules() -> &'static Vec<Rule> {
    static R: OnceLock<Vec<Rule>> = OnceLock::new();
    R.get_or_init(|| {
        include_str!("rules.txt")
            .lines()
            .filter(|l| !l.starts_with('#') || l.starts_with("#:") || l.starts_with("#[") || l.starts_with("#^"))
            .filter_map(|l| {
                let (ctx, out) = l.split_once(' ')?;
                let (left, rest) = ctx.split_once('[')?;
                let (mid, right) = rest.split_once(']')?;
                Some(Rule {
                    left: left.as_bytes(),
                    mid: mid.as_bytes(),
                    right: right.as_bytes(),
                    out: if out == "-" { "" } else { out },
                })
            })
            .collect()
    })
}

fn vowel(c: u8) -> bool {
    matches!(c, b'a' | b'e' | b'i' | b'o' | b'u' | b'y')
}
fn consonant(c: u8) -> bool {
    c.is_ascii_lowercase() && !vowel(c)
}

/// Match context symbols outwards from the letters. `at` walks away from
/// them in direction `dir`; the word is padded with `_`.
fn context(w: &[u8], mut at: isize, dir: isize, pat: &[u8]) -> bool {
    let get = |i: isize| if i < 0 { b'_' } else { w.get(i as usize).copied().unwrap_or(b'_') };
    let mut i = 0;
    while i < pat.len() {
        let k = if dir > 0 { i } else { pat.len() - 1 - i };
        match pat[k] {
            b'#' => {
                if !vowel(get(at)) {
                    return false;
                }
                while vowel(get(at)) {
                    at += dir;
                }
            }
            b':' => {
                while consonant(get(at)) {
                    at += dir;
                }
            }
            b'%' => {
                let rest = &w[at.max(0) as usize..];
                return [&b"e_"[..], b"es_", b"ed_", b"er_", b"ing_", b"ely_"].contains(&rest);
            }
            c => {
                let g = get(at);
                let ok = match c {
                    b'^' => consonant(g),
                    b'.' => b"bdvgjlmnrwz".contains(&g),
                    b'+' => matches!(g, b'e' | b'i' | b'y'),
                    b'&' => b"scgzxjh".contains(&g),
                    c => c == g,
                };
                if !ok {
                    return false;
                }
                at += dir;
            }
        }
        i += 1;
    }
    true
}

fn by_rules(word: &str) -> Vec<Tok> {
    let mut w = vec![b'_'];
    w.extend(word.bytes().filter(u8::is_ascii_lowercase));
    w.push(b'_');
    let mut code = String::new();
    let mut i = 1;
    while i < w.len() - 1 {
        let hit = rules().iter().find(|r| {
            w[i..].starts_with(r.mid)
                && context(&w, i as isize - 1, -1, r.left)
                && context(&w, (i + r.mid.len()) as isize, 1, r.right)
        });
        match hit {
            Some(r) => {
                code.push_str(r.out);
                i += r.mid.len();
            }
            None => i += 1,
        }
    }
    let mut t: Vec<Tok> = decode(&code);
    place_stress(word, &mut t);
    t
}

/// Guess the stressed vowel of an unknown word and reduce the others.
fn place_stress(word: &str, t: &mut [Tok]) {
    let v: Vec<usize> = (0..t.len()).filter(|i| t[*i].p.is_vowel()).collect();
    let n = v.len();
    if n < 2 {
        return;
    }
    let ends = |l: &[&str]| l.iter().any(|s| word.ends_with(s));
    let begins = |l: &[&str]| l.iter().any(|s| word.starts_with(s));
    let k = if ends(&["tion", "sion", "cian", "ic", "ics", "cious", "tious", "cial", "tial"]) {
        n - 2
    } else if ends(&["ity", "ify", "ical", "ian", "ious", "eous", "ogy", "aphy", "ually"]) {
        n.saturating_sub(3)
    } else if ends(&["ee", "eer", "ette", "oon", "ique", "esque", "ade"])
        || (n == 2 && begins(&["be", "de", "re", "ex", "con", "com", "a", "un", "dis", "mis", "pre", "pro"]) && word.len() > 5)
    {
        n - 1
    } else if n >= 4 {
        n - 3
    } else {
        0
    };
    for (j, &i) in v.iter().enumerate() {
        t[i].stress = j == k;
        if j != k && j > 0 && matches!(t[i].p, AE | AA | AH | EH) {
            t[i].p = AX;
        } else if j != k && t[i].p == EH && i == 0 {
            t[i].p = IH;
        }
    }
}

/// Consonants that may start an English syllable together.
fn legal_onset(c: &[Phone]) -> bool {
    match c {
        [] => true,
        [NG] => false,
        [_] => true,
        [S, P | T | K | M | N | W | L | F] => true,
        [P | B | F | K | G, L | R] => true,
        [T | D | TH | SH, R] => true,
        [T | D | K | TH | G, W] => true,
        [B | P | M | F | V | K | HH, Y] => true,
        [S, P | K, L | R | Y] | [S, T, R] | [S, K, W] => true,
        _ => false,
    }
}

fn build(t: &[Tok]) -> Vec<Syllable> {
    if t.is_empty() {
        return Vec::new();
    }
    let mut nuclei: Vec<usize> = (0..t.len()).filter(|i| t[*i].p.is_vowel()).collect();
    if nuclei.is_empty() {
        // "mmm", "shh": hold the most sonorous sound there is.
        let best = (0..t.len()).rev().max_by_key(|i| t[*i].p.sonority());
        nuclei.extend(best);
    }
    // Where each syllable starts: as many consonants as English allows.
    let mut starts = vec![0];
    for w in nuclei.windows(2) {
        let (a, b) = (w[0] + 1, w[1]);
        let forced = (a..=b).find(|i| t[*i].cut);
        let phones: Vec<Phone> = t[a..b].iter().map(|t| t.p).collect();
        let k = (0..=phones.len()).find(|k| legal_onset(&phones[*k..])).unwrap_or(phones.len());
        starts.push(forced.unwrap_or(a + k));
    }
    starts.push(t.len());
    nuclei
        .iter()
        .enumerate()
        .map(|(i, &n)| Syllable {
            onset: t[starts[i]..n].iter().map(|t| t.p).collect(),
            vowel: t[n].p,
            coda: t[n + 1..starts[i + 1].max(n + 1)].iter().map(|t| t.p).collect(),
            stress: 2 * t[n].stress as u8,
            first: i == 0,
            tie: false,
            way: Way::PLAIN,
            open: false,
        })
        .collect()
}

/// American flapping: "pretty" → "priddy", but not "button" or "return".
fn flap(t: &mut [Tok]) {
    for i in 1..t.len().saturating_sub(1) {
        let before = t[i - 1].p.is_vowel() || t[i - 1].p == R;
        let after = t[i + 1].p.is_vowel() && !t[i + 1].stress;
        let button = t[i + 1].p == AX && t.get(i + 2).is_some_and(|t| t.p == N);
        if t[i].p == T && before && after && !button && !t[i].cut {
            t[i].p = DX;
        }
    }
}

/// `[HH AH0 L OW1]`: explicit phones. A `-`, `.` or `|` divides syllables.
fn override_phones(body: &str) -> Vec<Tok> {
    let mut out: Vec<Tok> = Vec::new();
    let mut cut = false;
    let body = body.trim_matches(|c| c == '[' || c == ']');
    let spaced = body.replace(['-', '.', '|'], " | ").replace([',', '_', '/'], " ");
    for w in spaced.split_whitespace() {
        if w == "|" {
            cut = true;
        } else if let Some((p, s)) = Phone::parse(w) {
            out.push(Tok {
                p,
                stress: s == Some(1),
                cut: std::mem::take(&mut cut),
            });
        }
    }
    if !out.iter().any(|t| t.stress)
        && let Some(i) = out.iter().position(|t| t.p.is_vowel() && t.p != AX)
    {
        out[i].stress = true;
    }
    out
}

/// The syllables of one word: `hello` → `HH AX`, `L OW`. Also accepts
/// explicit phones, `[HH AX L OW]`, also after a word: that is how it looks
/// and these are its sounds. Numbers and `&` are said, words with hyphens
/// between them (`no-no-no`) are read one by one. Empty for text that this
/// English singer cannot read.
pub fn syllabify(word: &str) -> Vec<Syllable> {
    let mut all = Vec::new();
    fragments(word, 0, &mut all);
    readings(&all).into_iter().flat_map(|r| r.syls).collect()
}

/// Whether there is anything to sing in what is written on a note. Other
/// alphabets and pictures are not read; such a note goes on with the vowel
/// before it.
pub fn is_read(lyric: &str) -> bool {
    let (core, _) = ways::read_all(&[lyric]);
    is_hold(&core[0]) || !syllabify(&core[0]).is_empty()
}

fn sound(mut t: Vec<Tok>) -> Vec<Syllable> {
    flap(&mut t);
    build(&t)
}

/// A stretch of letters without a hyphen in it.
#[derive(Default)]
struct Fragment {
    /// As it was typed.
    raw: String,
    /// [`normalise`]d.
    letters: String,
    /// The note it is on.
    note: usize,
    /// No word goes on from the one before into this one, or from this one
    /// into the next.
    begins: bool,
    ends: bool,
    /// Sounds in brackets, nothing is left to read.
    said: Option<Vec<Syllable>>,
}

fn fragments(lyric: &str, note: usize, out: &mut Vec<Fragment>) {
    for (k, w) in words(lyric).into_iter().enumerate() {
        if let Some(at) = w.find('[') {
            let end = w.rfind(']').filter(|i| *i > at).unwrap_or(w.len());
            out.push(Fragment {
                raw: w.into(),
                note,
                begins: true,
                ends: true,
                said: Some(build(&override_phones(&w[at..end]))),
                ..Default::default()
            });
            continue;
        }
        let mut begins = k > 0;
        for part in w.split('-') {
            let Some(said) = spoken(part, |w| dict().contains_key(w)) else {
                if part.contains(char::is_alphanumeric) {
                    let letters = normalise(part);
                    out.push(Fragment { raw: part.into(), letters, note, begins, ..Default::default() });
                    begins = false;
                }
                continue;
            };
            for w in said {
                let n = w.split('-').count();
                out.extend(w.split('-').enumerate().map(|(i, l)| Fragment {
                    raw: l.into(),
                    letters: if l == "&" { "and".into() } else { normalise(l) },
                    note,
                    begins: i == 0,
                    ends: i + 1 == n,
                    said: None,
                }));
            }
        }
    }
}

/// Fragments that are one word, and how it sounds.
struct Reading {
    of: std::ops::Range<usize>,
    syls: Vec<Syllable>,
}

fn readings(all: &[Fragment]) -> Vec<Reading> {
    let mut out = Vec::new();
    let mut at = 0;
    for group in all.chunk_by(|a, b| !a.ends && !b.begins) {
        if let Some(s) = &group[0].said {
            out.push(Reading { of: at..at + 1, syls: s.clone() });
        } else {
            out.extend(joined(group).into_iter().map(|(from, to, t)| Reading { of: at + from..at + to, syls: sound(t) }));
        }
        at += group.len();
    }
    out
}

/// What hyphens hold together is one word in pieces (`hel-lo`), a word made
/// of two (`star-light`), or words in a row (`no-no-no`, `merry-go-round`).
/// The spelling rules only guess, so they come last.
fn joined(f: &[Fragment]) -> Vec<(usize, usize, Vec<Tok>)> {
    let n = f.len();
    let word: String = f.iter().map(|f| f.letters.as_str()).collect();
    if n == 1 {
        return vec![(0, 1, pronounce(&word))];
    }
    let one = |f: &Fragment| f.letters.len() == 1 && f.letters != "'";
    let spelled = f.iter().all(one) && f.windows(2).any(|w| w[0].letters != w[1].letters);
    // "Y-M-C-A": no syllable is one letter after the other.
    if spelled {
        let name = |f: &Fragment| letter(&f.letters).unwrap_or_else(|| pronounce(&f.letters));
        return f.iter().enumerate().map(|(i, f)| (i, i + 1, name(f))).collect();
    }
    if let Some(t) = known(&word) {
        return vec![(0, n, t)];
    }
    // "ba-","by-","ba-","by-": no word says it all again.
    let same = |a: usize, b: usize| f.get(b).is_some_and(|b| b.letters == f[a].letters);
    let again = (1..=4).any(|k| (0..n).any(|i| (i..i + k).all(|i| same(i, i + k))));
    if (n == 2 || !again)
        && let Some((cut, t)) = compound(&word)
    {
        let mut at = 0;
        if f.iter().any(|f| {
            at += f.letters.len();
            at == cut
        }) {
            return vec![(0, n, t)];
        }
    }
    // As few known words as possible. Something sung twice in a row counts
    // as a word, and if there is any, the rest does not have to be known.
    let twice = |i: usize| i > 0 && f[i - 1].letters == f[i].letters || f.get(i + 1).is_some_and(|x| x.letters == f[i].letters);
    let loose = (0..n).any(twice);
    // An unknown word that was only cut to fit its notes: "in-","de-","cent".
    if !again {
        let t = pronounce(&word);
        if f.iter().map(|f| &f.letters).eq(&hyphenate(&word, sound(t.clone()).len())) {
            return vec![(0, n, t)];
        }
    }
    let alone = |i: usize| {
        let l = &f[i].letters;
        // "b-b-baby", "ch-ch-changes"
        let next = f[i..].iter().find(|x| x.letters != *l);
        if !l.is_empty() && l.bytes().all(consonant) && next.is_some_and(|x| x.letters.starts_with(l.as_str())) {
            let mut t = by_rules(l);
            t.extend(toks(&[AX]));
            return Some((1, t));
        }
        let word = || known(l).or_else(|| letter(l)).or_else(|| (l.is_empty() || twice(i)).then(|| full(l, pronounce(l))));
        word().map(|t| (1, t)).or_else(|| loose.then(|| (3, pronounce(l))))
    };
    // The cheapest way to each place: its cost, where its last word begins.
    type Way = (usize, usize, Vec<Tok>);
    let mut best: Vec<Option<Way>> = vec![Some((0, 0, Vec::new()))];
    for to in 1..=n {
        let mut way: Option<Way> = None;
        for from in to.saturating_sub(8)..to {
            let Some(before) = best[from].as_ref().map(|b| b.0) else { continue };
            let read = if to - from == 1 {
                alone(from)
            } else {
                known(&f[from..to].iter().map(|f| f.letters.as_str()).collect::<String>()).map(|t| (1, t))
            };
            if let Some((cost, t)) = read
                && way.as_ref().is_none_or(|w| before + cost < w.0)
            {
                way = Some((before + cost, from, t));
            }
        }
        best.push(way);
    }
    if best[n].is_none() {
        return vec![(0, n, pronounce(&word))];
    }
    let mut out = Vec::new();
    let mut to = n;
    while to > 0 {
        let Some((_, from, t)) = best[to].take() else { break };
        out.push((from, to, t));
        to = from;
    }
    out.reverse();
    out
}

/// Sung by itself, a piece of a word has a full vowel: "hel-hel-hello".
fn full(letters: &str, mut t: Vec<Tok>) -> Vec<Tok> {
    let written = letters.bytes().find(|c| vowel(*c));
    if let (Some(v), Some(t)) = (written, t.iter_mut().find(|t| t.p.is_vowel()))
        && t.p == AX
    {
        t.p = match v {
            b'a' => AE,
            b'e' => EH,
            b'o' => AA,
            b'u' => AH,
            _ => IH,
        };
    }
    t
}

/// Where a word ends in the middle of a stretch without spaces: after the
/// dots, dash or comma in `wait...what`, `love—you`. Not in `3.5`, `a.m.`.
fn inner_break(s: &str) -> Option<usize> {
    let c: Vec<(usize, char)> = s.char_indices().collect();
    let mark = |i: usize| c.get(i).is_some_and(|c| matches!(c.1, '–' | '—' | '.' | '…' | ',' | ';' | ':' | '!' | '?' | '/'));
    let letter = |i: usize| c.get(i).is_some_and(|c| c.1.is_alphabetic());
    let mut i = 1;
    while i < c.len() {
        if !mark(i) || !c[i - 1].1.is_alphanumeric() {
            i += 1;
            continue;
        }
        let end = (i..).find(|k| !mark(*k)).unwrap_or(i);
        let short = c[i].1 == '.' && end == i + 1 && (i < 2 || !letter(i - 2)) && !letter(end + 1);
        if letter(end) && !short {
            return Some(c[end].0);
        }
        i = end;
    }
    None
}

/// Split a lyric into words and bracketed overrides.
fn words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        // Signs belong to the brackets they are on.
        let signs = rest.len() - rest.trim_start_matches(|c| ways::SIGNS.iter().any(|s| s.before.starts_with(c))).len();
        // Also straight after a word: `wait[W EH Y T]`.
        let stop = rest[signs..].find(|c: char| c.is_whitespace() || c == '[').map_or(rest.len(), |i| i + signs);
        let end = if let Some(at) = inner_break(&rest[signs..stop]) {
            signs + at
        } else if rest[stop..].starts_with('[') {
            let shut = rest[stop..].find(']').map_or(rest.len(), |i| stop + i + 1);
            let more = rest[shut..].find(|c: char| c.is_whitespace() || c.is_alphanumeric() || c == '[');
            shut + more.unwrap_or(rest.len() - shut)
        } else {
            stop
        };
        out.push(&rest[..end]);
        rest = rest[end..].trim_start();
    }
    out
}

/// Split a line of lyrics into one string per note, ready to be laid onto
/// notes and handed to [`assign`]: whole words keep their spelling, longer
/// ones become `hel-`, `lo`.
pub fn split_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for w in words(line) {
        if FACES.contains(&w) {
            continue;
        }
        let hold = ways::read_all(&[w]);
        if is_hold(&hold.0[0]) {
            out.push(if hold.1[0] == Way::PLAIN { "-".into() } else { w.into() });
            continue;
        }
        if hold.0[0].contains('[') {
            let from = w.find('[').unwrap_or(0);
            let to = w.rfind(']').filter(|i| *i > from).map_or(w.len(), |i| i + 1);
            let s = syllabify(&w[from..to]);
            let first = out.len();
            out.extend(s.iter().map(|s| format!("[{s}]")));
            if let Some(o) = out.get_mut(first) {
                o.insert_str(0, &w[..from]);
            }
            if let Some(o) = out[first..].last_mut() {
                o.push_str(&w[to..]);
            }
            continue;
        }
        // A picture at the end of a line is no note.
        if !w.contains(|c: char| c.is_alphanumeric() || matches!(c, '&' | '%')) {
            continue;
        }
        let mut all = Vec::new();
        fragments(w, 0, &mut all);
        let read = readings(&all);
        let n = read.iter().map(|r| r.syls.len()).sum();
        let said = w.split('-').any(|p| spoken(p, |w| dict().contains_key(w)).is_some());
        if all.len() < 2 && !said || said && n < 2 {
            out.extend(hyphens(if said { vec![w.into()] } else { hyphenate(w, n) }));
            continue;
        }
        // Words in a row, and numbers, which are written out so that each
        // syllable can have its note.
        let first = out.len();
        for r in &read {
            let f = &all[r.of.clone()];
            let pieces = match f {
                [f] => hyphenate(&f.raw, r.syls.len()),
                // "baby-baby" is cut further, "beauti-ful" as it was typed.
                f if f.iter().all(|f| known(&f.letters).is_some()) => {
                    f.iter().flat_map(|f| hyphenate(&f.raw, syllabify(&f.letters).len())).collect()
                }
                f => f.iter().map(|f| f.raw.clone()).collect(),
            };
            out.extend(hyphens(pieces));
            let more = all.get(r.of.end).is_some_and(|next| !next.begins) && !f[f.len() - 1].ends;
            if let Some(o) = out.last_mut().filter(|_| more) {
                o.push('-');
            }
        }
        // What stood around a number: signs, and the end of a sentence.
        let part = |c: char| c.is_alphanumeric() || matches!(c, '&' | '%');
        if all[0].begins || all[0].ends {
            let signs: String = w.chars().take_while(|c| !part(*c)).filter(|c| ways::SIGNS.iter().any(|s| s.before.starts_with(*c))).collect();
            out[first].insert_str(0, &signs);
        }
        if all[all.len() - 1].ends
            && let Some(o) = out.last_mut()
        {
            o.push_str(w.rsplit(part).next().unwrap_or_default());
        }
    }
    out
}

/// Faces that have a letter or a digit in them, or what looks like a sign.
const FACES: [&str; 8] = ["<3", ":)", ":-)", ";)", ";-)", ":D", ":P", "xD"];

fn hyphens(pieces: Vec<String>) -> impl Iterator<Item = String> {
    let n = pieces.len();
    pieces.into_iter().enumerate().map(move |(i, p)| if i + 1 < n { format!("{p}-") } else { p })
}

/// Cut a word's spelling into `n` pieces with one vowel group each, as well
/// as spelling allows. [`assign`] joins them again, so this is only looks.
fn hyphenate(word: &str, n: usize) -> Vec<String> {
    let c: Vec<char> = word.chars().collect();
    let v = |ch: char| "aeiouyAEIOUY".contains(ch);
    let mut cuts = Vec::new();
    let mut i = 0;
    while i < c.len() && !v(c[i]) {
        i += 1;
    }
    while cuts.len() + 1 < n {
        while i < c.len() && v(c[i]) {
            i += 1;
        }
        let a = i;
        while i < c.len() && !v(c[i]) {
            i += 1;
        }
        if i >= c.len() || i == a {
            break;
        }
        // One consonant goes to the next syllable, two are shared.
        cuts.push(if i - a == 1 { a } else { a + (i - a) / 2 });
    }
    // "qui-et", "li-on": two vowels side by side can be two syllables.
    for i in 1..c.len() {
        let side_by_side = v(c[i - 1]) && v(c[i]) && !c.get(i + 1).is_some_and(|x| v(*x));
        let after_q = i > 1 && c[i - 1].eq_ignore_ascii_case(&'u') && c[i - 2].eq_ignore_ascii_case(&'q');
        if cuts.len() + 1 < n && side_by_side && !after_q {
            cuts.push(i);
        }
    }
    cuts.sort_unstable();
    cuts.push(c.len());
    let mut from = 0;
    cuts.into_iter()
        .map(|to| {
            let s = c[from..to].iter().collect();
            from = to;
            s
        })
        .collect()
}

/// A line of lyrics as one syllable per note: [`split_line`], then
/// [`assign`]. A lone `-` is a melisma, one more note on the vowel before it.
pub fn line(text: &str) -> Vec<Syllable> {
    let pieces = split_line(text);
    assign(&pieces.iter().map(String::as_str).collect::<Vec<_>>())
}

/// Fold a word's syllables into one note: the stressed vowel is held, the
/// rest becomes quick lead-in and lead-out. Nothing if there are none.
fn squeeze(syls: &[Syllable]) -> Option<Syllable> {
    let k = syls.iter().position(|s| s.stress > 0).or(if syls.is_empty() { None } else { Some(0) })?;
    let before = syls[..k].iter().flat_map(|s| s.phones().collect::<Vec<_>>());
    let after = syls[k + 1..].iter().flat_map(|s| s.phones().collect::<Vec<_>>());
    Some(Syllable {
        onset: before.chain(syls[k].onset.iter().copied()).collect(),
        coda: syls[k].coda.iter().copied().chain(after).collect(),
        first: syls[0].first,
        ..syls[k]
    })
}

/// Rough number of sung vowels in a piece of spelling.
fn vowel_groups(s: &str) -> usize {
    let b = s.to_ascii_lowercase();
    let b = b.as_bytes();
    let n = (0..b.len()).filter(|&i| vowel(b[i]) && (i == 0 || !vowel(b[i - 1]))).count();
    n.max(1)
}

/// Deal a word's syllables out to the notes its fragments are written on.
fn deal(syls: Vec<Syllable>, fragments: &[String]) -> Vec<Syllable> {
    let (m, n) = (syls.len(), fragments.len());
    if m == n || m == 0 {
        return syls;
    }
    if m > n {
        // Some fragment carries several syllables ("beauti-", "ful").
        let mut out = Vec::new();
        let mut at = 0;
        for (i, f) in fragments.iter().enumerate() {
            let left = n - 1 - i;
            let take = if left == 0 { m - at } else { vowel_groups(f).min(m - at - left) };
            out.extend(squeeze(&syls[at..at + take]));
            at += take;
        }
        return out;
    }
    // More notes than syllables. "fi-re", "hou-r": the r becomes a syllable.
    let mut out = syls;
    if let Some(last) = out.last_mut()
        && last.vowel.glide()
        && last.coda.first() == Some(&R)
    {
        let rest = Syllable {
            vowel: ER,
            coda: last.coda[1..].iter().copied().collect(),
            stress: 0,
            first: false,
            ..Syllable::AH
        };
        last.coda = Phones::EMPTY;
        out.push(rest);
    }
    let silent_e = |f: &String| f.ends_with('e') && vowel_groups(f) == 1 && f.len() <= 3;
    if out.len() < n && !out.is_empty() && !fragments[1..].iter().any(silent_e) {
        // "ev-er-y": sing it as spelled.
        let piece = |f: &String| {
            let t = if ["y", "ey", "ie"].contains(&f.as_str()) { decode("i") } else { as_spelled(f) };
            squeeze(&sound(t)).unwrap_or(Syllable { tie: true, ..Syllable::AH })
        };
        return fragments.iter().map(piece).collect();
    }
    let hold = out.last().map_or(AA, |s| s.vowel);
    while out.len() < n {
        // Marked as ties; `link` moves the coda along.
        out.push(Syllable {
            vowel: hold,
            tie: true,
            stress: 0,
            first: false,
            ..Syllable::AH
        });
    }
    out
}

/// A piece of a word: a letter in it is a sound, not a name.
fn as_spelled(piece: &str) -> Vec<Tok> {
    known(piece).or_else(|| (piece.len() == 1).then(|| by_rules(piece))).unwrap_or_else(|| pronounce(piece))
}

/// Turn holds (`None`) and ties into melismas: the coda and the end of the
/// diphthong belong to the last note of the run.
fn link(notes: Vec<Option<Syllable>>) -> Vec<Syllable> {
    let mut out: Vec<Syllable> = Vec::with_capacity(notes.len());
    for s in notes {
        let tied = s.is_none_or(|s| s.tie);
        match (tied, out.last_mut()) {
            (true, Some(prev)) => {
                let next = Syllable {
                    onset: Phones::EMPTY,
                    tie: true,
                    open: false,
                    first: false,
                    ..*prev
                };
                prev.coda = Phones::EMPTY;
                prev.open = true;
                out.push(next);
            }
            (true, None) => out.push(Syllable::AH),
            (false, _) => out.push(s.unwrap_or(Syllable::AH)),
        }
    }
    out
}

/// Words that only hold a sentence together. They are said in passing, the
/// words around them are what a listener waits for.
fn small(word: &str) -> bool {
    const SMALL: &str = " a an the and but or nor of to in on at by for from with into as if than that is are was were be been \
         am do does did has have had can could will would shall should may might must it its he him his she her they them their \
         we us our you your i my me i'm it's he's she's there's that's you're we're they're i've i'll ";
    let mut w = String::with_capacity(word.len() + 2);
    w.push(' ');
    w.push_str(word);
    w.push(' ');
    word.len() < 8 && SMALL.contains(&w)
}

/// One syllable per note from one lyric string per note.
///
/// * `-`, `_` or an empty string goes on with the vowel before (melisma).
/// * `hel-`, `lo` is one word over two notes and pronounced as such, even
///   with melisma notes in between.
/// * A whole word (or several) on one note is squeezed into it.
/// * `no-`, `no-`, `no` are words of their own, and so are those in a
///   hyphenated word on one note.
/// * Text that cannot be read goes on with the vowel before, too; see
///   [`is_read`].
/// * `[HH AH L OW]` gives phones explicitly, `hello[HH AH L OW]` the same
///   for a word that is written.
/// * Signs on a word say how to sing it, see [`ways::SIGNS`].
pub fn assign(lyrics: &[&str]) -> Vec<Syllable> {
    let (cores, ways) = ways::read_all(lyrics);
    let lyrics: &[&str] = &cores.iter().map(String::as_str).collect::<Vec<_>>();
    let mut out: Vec<Option<Syllable>> = vec![None; lyrics.len()];
    // Notes that carry text, grouped into words.
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut joined = false;
    for (i, l) in lyrics.iter().enumerate() {
        let l = l.trim();
        if is_hold(l) {
            continue;
        }
        let bracket = l.contains('[');
        match groups.last_mut() {
            Some(g) if !bracket && (joined || l.starts_with('-')) => g.push(i),
            _ => groups.push(vec![i]),
        }
        joined = !bracket && l.ends_with('-');
    }
    let mut the: Option<usize> = None;
    for g in &groups {
        let mut all = Vec::new();
        for (k, i) in g.iter().enumerate() {
            fragments(lyrics[*i], k, &mut all);
        }
        // Each note may have the end of one word and all of the next.
        let mut parts: Vec<Vec<Syllable>> = vec![Vec::new(); g.len()];
        for r in readings(&all) {
            let own = &all[r.of];
            let on: Vec<&[Fragment]> = own.chunk_by(|a, b| a.note == b.note).collect();
            if let [one] = on[..] {
                parts[one[0].note].extend(r.syls);
                continue;
            }
            let texts: Vec<String> = on.iter().map(|f| f.iter().map(|f| f.letters.as_str()).collect()).collect();
            for (f, s) in on.iter().zip(deal(r.syls, &texts)) {
                parts[f[0].note].push(s);
            }
        }
        let mut syls: Vec<Option<Syllable>> = parts.iter().map(|p| squeeze(p)).collect();
        if let [Some(one)] = &mut syls[..]
            && one.stress > 0
            && small(&all.iter().map(|f| f.letters.as_str()).collect::<String>())
        {
            one.stress = 1;
        }
        // "the" is "thee" before a vowel.
        if let (Some(t), Some(Some(s))) = (the, syls.first())
            && s.onset.is_empty()
            && s.vowel.manner() == Manner::Vowel
            && let Some(prev) = &mut out[t]
        {
            prev.vowel = IY;
        }
        the = (g.len() == 1 && normalise(lyrics[g[0]]) == "the").then_some(g[0]);
        for (i, s) in g.iter().zip(syls) {
            out[*i] = s;
        }
    }
    let mut out = link(out);
    out.iter_mut().zip(ways).for_each(|(s, w)| s.way = w);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(w: &str) -> String {
        syllabify(w).iter().map(|s| s.to_string()).collect::<Vec<_>>().join(" . ")
    }

    #[test]
    fn dictionary_is_sound() {
        let mut n = 0;
        let mut seen = std::collections::HashMap::new();
        for line in include_str!("dict.txt").lines().filter(|l| !l.starts_with('#')) {
            let w: Vec<&str> = line.split_whitespace().collect();
            assert!(w.len().is_multiple_of(2), "odd line: {line}");
            for p in w.chunks(2) {
                for c in p[1].chars().filter(|c| *c != '\'') {
                    assert!(Phone::from_code(c).is_some(), "{} has a bad code {c}", p[0]);
                }
                if let Some(old) = seen.insert(p[0], p[1]) {
                    assert_eq!(old, p[1], "two readings of {}", p[0]);
                }
                let s = syllabify(p[0]);
                assert!(!s.is_empty(), "{}", p[0]);
                assert!(s.iter().filter(|s| s.stress > 0).count() == 1 || !s[0].vowel.is_vowel(), "{}: {}", p[0], say(p[0]));
                let kept: usize = s.iter().map(|s| s.phones().count()).sum();
                assert_eq!(kept, p[1].chars().filter(|c| *c != '\'').count(), "{}", p[0]);
                n += 1;
            }
        }
        assert!(n > 1500 && dictionary_len() > 1500, "{n}");
    }

    #[test]
    fn words_come_out_right() {
        for (w, want) in [
            ("hello", "HH AX . L OW"),
            ("Hello,", "HH AX . L OW"),
            ("don’t", "D OW N T"),
            ("loving", "L AH . V IH NG"),
            ("kisses", "K IH . S IH Z"),
            ("dreamed", "D R IY M D"),
            ("jumped", "JH AH M P T"),
            ("wanted", "W AA N . T IH D"),
            ("cities", "S IH . DX IY Z"),
            ("stopping", "S T AA . P IH NG"),
            ("happier", "HH AE . P IY . ER"),
            ("starlight", "S T AA R . L AY T"),
            ("moonbeam", "M UW N . B IY M"),
            ("pretty", "P R IH . DX IY"),
            ("button", "B AH . T AX N"),
            ("unloved", "AH N . L AH V D"),
            ("mmm", "M"),
            ("[HH AH0 L OW1]", "HH AX . L OW"),
            ("[S T R EH NG - TH AX N]", "S T R EH NG . TH AX N"),
            ("wait[W EH Y T].", "W EH Y T"),
            ("", ""),
            ("...", ""),
            ("lalala", "L AA . L AA . L AA"),
            ("hahahaha", "HH AA . HH AA . HH AA . HH AA"),
        ] {
            assert_eq!(say(w), want, "{w}");
        }
    }

    /// Words that are not in the dictionary, so the rules must do them.
    #[test]
    fn rules_handle_unknown_words() {
        for (w, want) in [
            ("grape", "G R EY P"),
            ("sheen", "SH IY N"),
            ("throng", "TH R AO NG"),
            ("quake", "K W EY K"),
            ("plight", "P L AY T"),
            ("mope", "M OW P"),
            ("scoop", "S K UW P"),
            ("bleak", "B L IY K"),
            ("knack", "N AE K"),
            ("chirp", "CH ER P"),
            ("elation", "IH . L EY . SH AX N"),
            ("wretch", "R EH CH"),
            ("phony", "F OW . N IY"),
            ("fudge", "F AH JH"),
            ("crumble", "K R AH M . B AX L"),
        ] {
            assert!(!dict().contains_key(w), "{w} is in the dictionary");
            assert_eq!(say(w), want, "{w}");
        }
    }

    #[test]
    fn any_input_gives_something_sane() {
        let mut rng = crate::Rng::new(3);
        let odd: Vec<char> = "abcdefghijklmnopqrstuvwxyz'-[]. 7&%$,:/!()—…’éßøПр♥日½\u{301}\"".chars().collect();
        for _ in 0..20_000 {
            let n = 1 + rng.next_u32() as usize % 14;
            let w: String = (0..n).map(|_| odd[rng.next_u32() as usize % odd.len()]).collect();
            let split = split_line(&w);
            assert_eq!(line(&w).len(), split.len());
            for s in line(&w).iter().chain(&assign(&[&w, "-", &w])) {
                assert!(s.phones().count() <= 2 * MAX_SIDE + 1);
            }
            is_read(&w);
        }
        // Any characters at all, and very long ones.
        for _ in 0..5_000 {
            let w: String = (0..8).filter_map(|_| char::from_u32(rng.next_u32() % 0x11_0000)).collect();
            line(&w);
            assign(&[&w, &w]);
        }
        for w in ["la-".repeat(3000), "9".repeat(3000), "a".repeat(3000), "la♥".repeat(1000), "x-".repeat(3000), "a.b".repeat(2000)] {
            line(&w);
            assign(&[&w]);
        }
    }

    /// Words that were read wrongly once, and ordinary ones from lyrics that
    /// a listener would stumble over. The right column is one syllable per
    /// dot in the code of the dictionary.
    #[test]
    fn common_words_of_songs_are_read_right() {
        let code = |w: &str| {
            let s = syllabify(w);
            s.iter().map(|s| s.phones().map(|p| p.code()).collect::<String>()).collect::<Vec<_>>().join(".")
        };
        for l in include_str!("words.txt").lines().filter(|l| !l.starts_with('#')) {
            let w: Vec<&str> = l.split_whitespace().collect();
            for p in w.chunks(2) {
                assert_eq!(code(p[0]), p[1], "{}", p[0]);
                // On one note per syllable it is the same word.
                let split: Vec<Syllable> = line(p[0]);
                assert_eq!(split.iter().map(|s| s.phones().count()).sum::<usize>(), p[1].replace('.', "").len(), "{}", p[0]);
            }
        }
    }

    #[test]
    fn hyphens_hold_words_together_or_apart() {
        for (w, want) in [
            ("no-no-no", "N OW . N OW . N OW"),
            ("oh-oh", "OW . OW"),
            ("la-la-la", "L AA . L AA . L AA"),
            ("yeah-yeah-yeah", "Y AE . Y AE . Y AE"),
            ("uh-oh", "AH . OW"),
            ("merry-go-round", "M EH . R IY . G OW . R AW N D"),
            ("baby-baby-baby", "B EY . B IY . B EY . B IY . B EY . B IY"),
            ("b-b-baby", "B AX . B AX . B EY . B IY"),
            ("ch-ch-changes", "CH AX . CH AX . CH EY N . JH IH Z"),
            ("hel-hel-hello", "HH EH L . HH EH L . HH AX . L OW"),
            ("Y-M-C-A", "W AY . EH M . S IY . EY"),
            ("star-light", "S T AA R . L AY T"),
            ("hel-lo", "HH AX . L OW"),
            ("ha-bit", "HH AE . B IH T"),
        ] {
            assert_eq!(say(w), want, "{w}");
            let on_notes: Vec<String> = line(w).iter().map(|s| s.to_string()).collect();
            assert_eq!(on_notes.join(" . "), want, "{w} on notes");
        }
        // On fewer notes, each has what is written on it.
        assert_eq!(sung(&["merry-go-", "round"]), ["M EH R IY G OW", "R AW N D"]);
        assert_eq!(sung(&["no-no-no"]), ["N OW N OW N OW"]);
        assert_eq!(line("no-no-no").iter().map(|s| (s.stress, s.first)).collect::<Vec<_>>(), [(2, true); 3]);
        assert_eq!(split_line("baby-baby, merry-go-round"), ["ba-", "by-", "ba-", "by,", "mer-", "ry-", "go-", "round"]);
        assert_eq!(split_line("wait...what love—you and/or a.m."), ["wait...", "what", "love—", "you", "and/", "or", "a-", "m."]);
    }

    #[test]
    fn numbers_and_signs_are_said() {
        assert_eq!(split_line("99 red balloons"), ["ni-", "nety", "nine", "red", "bal-", "loons"]);
        assert_eq!(split_line("(in 1999!) 1 & 2"), ["(in", "ni-", "neteen", "ni-", "nety", "nine!)", "1", "&", "2"]);
        assert_eq!(line("in 99").iter().map(|s| s.first).collect::<Vec<_>>(), [true, true, false, true]);
        assert_eq!(sung(&["rock", "&", "roll"]), ["R AA K", "AE N D", "R OW L"]);
        assert_eq!(line("rock & roll")[1].stress, 1, "a small word");
        assert_eq!(sung(&["99"]), ["N AY N T IY N AY N"]);
        assert_eq!(say("3am"), "TH R IY . EY . EH M");
        assert_eq!(say("R&B"), "AA R . AE N D . B IY");
        // Every number is made of words the dictionary has.
        for n in (0..1100).chain((1100..2100).step_by(7)).chain([12_345, 1_000_000, 90_000_000]) {
            for w in spoken(&n.to_string(), |_| false).unwrap().iter().chain(&spoken(&format!("{n}th"), |_| false).unwrap()) {
                assert!(known(w).is_some(), "{w} of {n}");
            }
        }
    }

    #[test]
    fn what_cannot_be_read_is_no_shout() {
        assert_eq!(split_line("I love you ♥ <3 :)"), ["I", "love", "you"]);
        assert_eq!(split_line("Привет мир"), ["Привет", "мир"], "what was typed stays");
        assert_eq!(sung(&["love", "♥", "me"]), ["L AH >", "- AH V", "M IY"]);
        assert_eq!(split_line("love - ... me"), ["love", "-", "-", "me"], "held notes stay");
        for (l, read) in [("love!", true), ("-", true), ("", true), ("99", true), ("♥", false), ("мир", false), ("[AA]", true)] {
            assert_eq!(is_read(l), read, "{l}");
        }
        assert_eq!(say("Ærø"), say("aero"));
        assert_eq!(say("Małe"), say("male"));
    }

    fn sung(l: &[&str]) -> Vec<String> {
        let s = assign(l);
        assert_eq!(s.len(), l.len());
        s.iter().map(|s| format!("{s}{}", if s.open { " >" } else { "" })).collect()
    }

    #[test]
    fn notes_get_their_syllables() {
        assert_eq!(sung(&["hel-", "lo"]), ["HH AX", "L OW"]);
        assert_eq!(sung(&["hel", "-lo"]), ["HH AX", "L OW"]);
        assert_eq!(sung(&["hold", "-", ""]), ["HH OW >", "- OW >", "- OW L D"]);
        assert_eq!(sung(&["ev-", "-", "ery", "night"]), ["EH >", "- EH V", "R IY", "N AY T"]);
        assert_eq!(sung(&["the", "end", "the", "sun"]), ["DH IY", "EH N D", "DH AX", "S AH N"]);
        assert_eq!(sung(&["fire"]), ["F AY R"]);
        assert_eq!(sung(&["can", "wait[W EH Y T].", "-", "for"]), ["K AE N", "W EH >", "- EH Y T", "F AO R"]);
        assert_eq!(split_line("can wait[W EH Y T], love"), ["can", "wait[W EH Y T],", "love"]);
        assert_eq!(sung(&["fi-", "re"]), ["F AY", "ER"]);
        assert_eq!(sung(&["beauti-", "ful"]), ["B Y UW DX AX", "F AX L"]);
        assert_eq!(sung(&["hello"]), ["HH AX L OW"]);
        assert_eq!(sung(&["ev-", "er-", "y"]), ["EH V", "ER", "IY"]);
        assert_eq!(sung(&["-"]), ["AA"]);
    }

    #[test]
    fn small_words_and_word_starts_are_known() {
        let s = line("the river runs over me");
        let is: Vec<(u8, bool)> = s.iter().map(|s| (s.stress, s.first)).collect();
        assert_eq!(is, [(1, true), (2, true), (0, false), (2, true), (2, true), (0, false), (1, true)]);
        assert!(small("i'm") && !small("sun") && !small("") && !small("river"));
        // A melisma does not begin a word again.
        assert_eq!(assign(&["oh", "-"]).iter().map(|s| s.first).collect::<Vec<_>>(), [true, false]);
    }

    #[test]
    fn a_line_splits_into_notes() {
        let l = split_line("Beautiful dreamer, hold - me [AA M]");
        assert_eq!(l, ["Beau-", "ti-", "ful", "drea-", "mer,", "hold", "-", "me", "[AA M]"]);
        assert_eq!(line("Beautiful dreamer").len(), 5);
        assert_eq!(split_line("quiet lion, ninety poems"), ["qui-", "et", "li-", "on,", "ni-", "nety", "po-", "ems"]);
        // Signs stay on the word they are on.
        let l = split_line("(over and) hello! ^[AA M - N OW]~ -~ you\\");
        assert_eq!(l, ["(o-", "ver", "and)", "hel-", "lo!", "^[AA M]", "[N OW]~", "-~", "you\\"]);
        let s = line("(over and) love");
        assert!(s[..3].iter().all(|s| s.way == Way::WHISPER) && s[3].way == Way::PLAIN);
    }
}
