//! From phones to movements: every sound becomes a few timed *segments*,
//! each a full set of targets for the articulators, and smooth tracks move
//! from one to the next. Coarticulation comes from targets that depend on
//! the neighbours and from transitions longer than the segments they are in.

use crate::math::log2;

use super::phone::{Manner, Phone, Phone::*, fric, inherent, locus, offglide, tract};
use super::text::Syllable;

/// Controlled parameters. Formants are log2 Hz of the average man plus a
/// log2 ratio towards the average woman, so `gender` can move while singing.
pub mod par {
    pub const F1: usize = 0;
    pub const F2: usize = 1;
    pub const F3: usize = 2;
    pub const R1: usize = 3;
    pub const R2: usize = 4;
    pub const R3: usize = 5;
    pub const B1: usize = 6;
    pub const B2: usize = 7;
    pub const B3: usize = 8;
    pub const NASAL: usize = 9;
    pub const ZERO: usize = 10;
    pub const DEPTH: usize = 11;
    /// Amplitudes: voicing, aspiration, frication.
    pub const VOICE: usize = 12;
    pub const BREATH: usize = 13;
    pub const HISS: usize = 14;
    /// 1 = mouth shut: only the lowest harmonics get out through the skin.
    pub const SHUT: usize = 15;
    /// Added to the voice quality (breathier near voiceless sounds).
    pub const RD: usize = 16;
    /// 1 = the cords creak: slow, uneven swings, as at the start of an "ah!"
    /// and at the end of a tired line.
    pub const CREAK: usize = 17;
    pub const N1: usize = 18;
    pub const N2: usize = 21;
    pub const FLAT: usize = 24;
    pub const COUNT: usize = 25;
}
use par::*;

pub type Target = [f32; COUNT];

/// Which time constant moves a parameter.
fn group(i: usize) -> usize {
    match i {
        F2 | F3 | R2 | R3 | B2 | B3 => 3,
        0..=DEPTH => 0,
        VOICE..=CREAK => 1,
        _ => 2,
    }
}

#[derive(Clone, Copy)]
pub struct Seg {
    pub phone: Phone,
    pub dur: f32,
    /// Seconds to reach the target: jaw, amplitudes, noise colour, tongue.
    /// Negative leaves that group on its current course.
    pub move_: [f32; 4],
    pub to: Target,
    /// Bursts keep their length whatever the tempo.
    pub fixed: bool,
}

const NOTHING: Seg = Seg {
    phone: AA,
    dur: 0.0,
    move_: [-1.0; 4],
    to: [0.0; COUNT],
    fixed: true,
};

/// Enough for a ten-phone coda followed by a ten-phone onset.
const MAX_SEGS: usize = 88;

pub struct Plan {
    seg: [Seg; MAX_SEGS],
    len: usize,
    /// First segment of the held vowel, if the plan has one.
    pub hold: Option<usize>,
    /// First segment after the last consonant of a coda that ends in silence.
    pub tail: usize,
}

/// What is next to a consonant.
#[derive(Clone, Copy)]
struct Around {
    left: Option<Phone>,
    right: Option<Phone>,
    /// Nearest vowel, for the locus.
    vowel: Phone,
    coda: bool,
}

/// Loudest noise sounds relative to a full vowel. Set by measurement, see
/// the level test in `kernel.rs`.
fn hiss_level(p: Phone) -> f32 {
    match p {
        S => 0.243,
        Z => 0.16,
        SH | CH => 0.446,
        ZH => 0.2,
        JH => 0.55,
        F => 0.045,
        TH => 0.06,
        V => 0.035,
        DH => 0.028,
        T => 0.28,
        K => 0.55,
        P => 0.35,
        D => 0.22,
        G => 0.4,
        B => 0.08,
        _ => 0.0,
    }
}

fn sonorant(p: Option<Phone>) -> bool {
    p.is_some_and(|p| matches!(p.manner(), Manner::Vowel | Manner::Approximant | Manner::Nasal))
}

fn logs(t: super::phone::Tract) -> [f32; 6] {
    let m = t.male.map(log2);
    let r: [f32; 3] = std::array::from_fn(|i| log2(t.female[i]) - m[i]);
    [m[0], m[1], m[2], r[0], r[1], r[2]]
}

fn with_formants(f: [f32; 6]) -> Target {
    let mut t = [0.0; COUNT];
    t[..6].copy_from_slice(&f);
    let hz = |i: usize| crate::math::exp2(f[i]);
    // Wall and radiation losses grow with frequency.
    t[B1] = 52.0 + 0.045 * hz(0);
    t[B2] = 62.0 + 0.022 * hz(1);
    t[B3] = 50.0 + 0.040 * hz(2);
    t[ZERO] = 1000.0;
    t
}

/// Steady position of a sonorant.
fn posture(p: Phone, coda: bool) -> Target {
    let mut f = logs(tract(p));
    if p == L && coda {
        // Dark l.
        f[0] = log2(440.0);
        f[1] = log2(830.0);
        f[2] = log2(2650.0);
    }
    let mut t = with_formants(f);
    match p {
        L => (t[B1], t[B2], t[B3]) = (90.0, 160.0, 220.0),
        R => (t[B1], t[B2], t[B3]) = (75.0, 100.0, 120.0),
        W => (t[B1], t[B2], t[B3]) = (60.0, 90.0, 200.0),
        Y => (t[B1], t[B2], t[B3]) = (55.0, 130.0, 260.0),
        _ => {}
    }
    t
}

/// The held vowel, coloured by what follows it in the syllable.
fn vowel(s: &Syllable) -> Target {
    let mut t = posture(s.vowel, false);
    if !s.vowel.is_vowel() {
        return murmur(s.vowel);
    }
    match s.coda.first() {
        Some(R) if s.vowel != ER => {
            t[F3] -= 0.18;
            t[F2] += 0.03;
        }
        Some(L) => t[F2] -= 0.05,
        Some(M | N | NG) => t[NASAL] = 0.22,
        _ => {}
    }
    t[VOICE] = 1.0;
    t
}

/// Closed mouth, open nose.
fn murmur(p: Phone) -> Target {
    if p.manner() != Manner::Nasal {
        // A held consonant that is not a nasal: "shh", "lll".
        let mut t = posture(p, false);
        if p.manner() == Manner::Approximant {
            t[VOICE] = 0.9;
        } else if p.manner() == Manner::Aspirate {
            t[BREATH] = 0.3;
        } else {
            color(&mut t, p, p);
            t[HISS] = hiss_level(p);
            t[VOICE] = if p.voiced() { 0.4 } else { 0.0 };
        }
        return t;
    }
    let mut t = posture(p, false);
    (t[B1], t[B2], t[B3]) = (70.0, 180.0, 220.0);
    t[NASAL] = 1.0;
    t[ZERO] = match p {
        M => 900.0,
        N => 1650.0,
        _ => 3000.0,
    };
    t[DEPTH] = 0.85;
    t[VOICE] = 0.95;
    t
}

/// Mouth position at the moment a constriction closes or opens.
fn closure(p: Phone, vowel: Phone) -> Target {
    let v = tract(vowel).male;
    let l = locus(p, v[1]);
    let f1 = match p.manner() {
        Manner::Fricative => 300.0,
        _ => 240.0,
    };
    let f = [f1, l.slope * v[1] + l.icpt, l.f3 + l.f3_slope * (v[2] - 2450.0)].map(log2);
    let mut t = with_formants([f[0], f[1], f[2], 0.16, 0.21, 0.21]);
    t[B1] = 90.0;
    t
}

fn color(t: &mut Target, p: Phone, vowel: Phone) {
    let v = tract(vowel).male;
    let c = fric(p, 0.0, v[1], v[2]);
    t[N1..N1 + 3].copy_from_slice(&c.a);
    t[N2..N2 + 3].copy_from_slice(&c.b);
    t[FLAT] = c.flat;
}

const MS: f32 = 0.001;

impl Plan {
    pub fn new() -> Self {
        Self {
            seg: [NOTHING; MAX_SEGS],
            len: 0,
            hold: None,
            tail: 0,
        }
    }
    pub fn clear(&mut self) {
        self.len = 0;
        self.hold = None;
        self.tail = 0;
    }
    pub fn get(&self, i: usize) -> Option<&Seg> {
        self.seg[..self.len].get(i)
    }
    pub fn len(&self) -> usize {
        self.len
    }
    /// Seconds until the vowel is heard, or until the end if there is none.
    pub fn lead(&self) -> f32 {
        let end = self.hold.unwrap_or(self.tail.min(self.len));
        // After r, w and y the mouth opens so slowly that listeners place the
        // beat halfway through.
        let slow = self.hold.map_or(0.0, |h| 0.5 * (self.seg[h].move_[3] - 65.0 * MS).max(0.0));
        self.seg[..end].iter().map(|s| s.dur).sum::<f32>() + slow
    }
    /// Make everything before the vowel `k` times as long.
    pub fn stretch(&mut self, k: f32) {
        let end = self.hold.unwrap_or(self.len);
        for s in self.seg[..end].iter_mut().filter(|s| !s.fixed) {
            s.dur *= k;
            // Movements shorten less than segments: fast speech is blurred.
            let m = k.max(0.0).sqrt();
            s.move_.iter_mut().for_each(|t| *t *= m);
        }
    }

    /// Times in milliseconds.
    fn push(&mut self, phone: Phone, dur: f32, [jaw, amp, hiss]: [f32; 3], to: Target) {
        self.push_apart(phone, dur, [jaw, amp, hiss, jaw], to);
    }
    /// The tongue may take another time than the jaw.
    fn push_apart(&mut self, phone: Phone, dur: f32, move_: [f32; 4], to: Target) {
        if self.len < MAX_SEGS {
            self.seg[self.len] = Seg {
                phone,
                dur: dur * MS,
                move_: move_.map(|m| m * MS),
                to,
                fixed: false,
            };
            self.len += 1;
        }
    }
    fn fix_last(&mut self) {
        if self.len > 0 {
            self.seg[self.len - 1].fixed = true;
        }
    }

    /// Everything after the held vowel. `next` is what is sung right after
    /// without a break; without it the plan ends in silence.
    pub fn coda(&mut self, s: &Syllable, next: Option<Phone>) {
        let mut left = s.vowel;
        if !s.open
            && let Some(end) = offglide(s.vowel)
        {
            let mut t = with_formants(logs(end));
            t[VOICE] = 0.92;
            self.push(s.vowel, 150.0, [115.0, 60.0, -1.0], t);
        }
        // The same consonant across a word boundary is sung once.
        let n = s.coda.len();
        let n = if n > 0 && next == s.coda.last().copied() { n - 1 } else { n };
        let mut v = s.vowel;
        for i in 0..n {
            let around = Around {
                left: Some(left),
                right: s.coda[..n].get(i + 1).copied().or(next),
                vowel: v,
                coda: true,
            };
            self.sound(s.coda[i], around);
            left = s.coda[i];
            if left.is_vowel() {
                v = left;
            }
        }
        self.tail = self.len;
        if next.is_none() {
            self.silence(left);
        }
    }

    /// Air drawn in through a mouth that already opens for the first sound.
    pub fn inhale(&mut self, s: &Syllable, secs: f32, much: f32) {
        let open = posture(BR, false);
        let mut t = posture(if s.vowel.is_vowel() { s.vowel } else { AX }, false);
        (0..6).for_each(|i| t[i] += 0.5 * (open[i] - t[i]));
        (t[B1], t[B2], t[B3]) = (260.0, 170.0, 200.0);
        let ms = secs / MS;
        t[BREATH] = 0.12 * much;
        t[RD] = 1.0;
        self.push(BR, 0.7 * ms, [0.0, 0.62 * ms, -1.0], t);
        t[BREATH] = 0.0;
        self.push(BR, 0.3 * ms, [-1.0, 0.28 * ms, -1.0], t);
    }

    fn silence(&mut self, last: Phone) {
        let i = self.len.checked_sub(1);
        let mut t = i.map_or([0.0; COUNT], |i| self.seg[i].to);
        (t[VOICE], t[HISS], t[RD]) = (0.0, 0.0, 0.9);
        // A sung ending trails off in breath; a consonant just stops.
        let (fade, breath) = match last.manner() {
            Manner::Vowel | Manner::Approximant => (110.0, 0.05),
            Manner::Nasal => (90.0, 0.0),
            _ => (28.0, 0.0),
        };
        let keep = if i.is_some() { 60.0 } else { -1.0 };
        t[BREATH] = breath;
        self.push(last, fade, [keep, fade, -1.0], t);
        t[BREATH] = 0.0;
        self.push(last, 60.0, [-1.0, 60.0, -1.0], t);
    }

    /// Consonants before the vowel, then the vowel, held until further
    /// notice. `prev` is what sounded right before, if anything; `attack` is
    /// how firmly words that begin with a vowel are set off from it.
    pub fn onset(&mut self, s: &Syllable, prev: Option<Phone>, attack: f32) {
        let mut left = prev;
        for i in 0..s.onset.len() {
            let vowel = s.onset[i..].iter().copied().find(|p| p.is_vowel()).unwrap_or(s.vowel);
            let around = Around {
                left,
                right: s.onset.get(i + 1).copied().or(Some(s.vowel)),
                vowel,
                coda: false,
            };
            self.sound(s.onset[i], around);
            left = Some(s.onset[i]);
        }
        let to = vowel(s);
        // Between sounding neighbours the cords close for a moment before a
        // word that begins with a vowel, or "the open" becomes "they open".
        let mut glide = Self::into_vowel(left);
        if s.first && s.onset.is_empty() && s.vowel.is_vowel() && sonorant(prev) && attack > 0.0 {
            let much = attack * if s.stress > 1 { 1.0 } else { 0.6 };
            let mut t = to;
            t[VOICE] = 1.0 - 0.75 * much;
            t[CREAK] = 0.8 * much;
            t[RD] = -0.5 * much;
            self.push(s.vowel, 65.0, [60.0, 22.0, -1.0], t);
            glide = [30.0, 22.0, -1.0, 30.0];
        }
        self.hold = Some(self.len);
        self.push_apart(s.vowel, 130.0, glide, to);
        // A held diphthong leans towards its end from early on.
        let mut lean = to;
        if !s.open {
            let drift = inherent(s.vowel);
            (0..2).for_each(|i| lean[F1 + i] += drift[i]);
        }
        if let (Some(end), false) = (offglide(s.vowel), s.open) {
            let e = logs(end);
            (0..6).for_each(|i| lean[i] += 0.6 * (e[i] - lean[i]));
        }
        self.push(s.vowel, f32::INFINITY, [380.0, 60.0, -1.0], lean);
    }

    /// Time to open into a vowel after `left`.
    fn into_vowel(left: Option<Phone>) -> [f32; 4] {
        let Some(p) = left else {
            return [0.0, 48.0, -1.0, 0.0];
        };
        let (jaw, tongue, a) = match p {
            _ if p.is_vowel() => (90.0, 90.0, 30.0),
            R | W | Y => (140.0, 140.0, 30.0),
            L => (55.0, 55.0, 24.0),
            K | G | NG => (65.0, 65.0, 14.0),
            P | B => (26.0, 48.0, 14.0),
            M | F | V => (48.0, 48.0, 14.0),
            HH | BR => (50.0, 50.0, 28.0),
            // Jaw and lips are quick, the tip of the tongue takes its time.
            T | D | DX => (32.0, 80.0, 16.0),
            _ => (62.0, 62.0, 16.0),
        };
        [jaw, a, -1.0, tongue]
    }

    fn sound(&mut self, p: Phone, a: Around) {
        match p.manner() {
            Manner::Vowel => self.short_vowel(p, a),
            Manner::Approximant => self.approximant(p, a),
            Manner::Nasal => self.nasal(p, a),
            Manner::Fricative => self.fricative(p, a),
            Manner::Stop | Manner::Affricate => self.stop(p, a),
            Manner::Aspirate => self.aspirate(p, a),
        }
    }

    /// An unheld vowel inside a squeezed word.
    fn short_vowel(&mut self, p: Phone, a: Around) {
        let mut t = posture(p, false);
        t[VOICE] = 0.82;
        let dur = if p == AX { 70.0 } else { 95.0 };
        self.push_apart(p, dur, Self::into_vowel(a.left), t);
        if let Some(end) = offglide(p) {
            let mut t = with_formants(logs(end));
            t[VOICE] = 0.8;
            self.push(p, 70.0, [80.0, 40.0, -1.0], t);
        }
    }

    fn approximant(&mut self, p: Phone, a: Around) {
        let mut t = posture(p, a.coda);
        if p == L && !a.coda {
            // The tongue body is already on its way to the vowel.
            t[F2] += 0.2 * (log2(tract(a.vowel).male[1]) - t[F2]);
        }
        t[VOICE] = match p {
            L => 0.72,
            _ => 0.85,
        };
        // After a voiceless stop the breath already covered half of it.
        let clipped = a.left.is_some_and(|l| !l.voiced());
        let dur = match (p, clipped) {
            (L, true) => 52.0,
            (_, true) => 42.0,
            (L, _) => 85.0,
            _ => 60.0,
        };
        let from = match a.left {
            None => 0.0,
            Some(l) if l.is_vowel() => 80.0,
            _ => 45.0,
        };
        self.push(p, dur + if a.coda { 50.0 } else { 0.0 }, [from, 24.0, -1.0], t);
    }

    fn nasal(&mut self, p: Phone, a: Around) {
        let mut shut = closure(p, a.vowel);
        (shut[F1], shut[NASAL], shut[VOICE]) = (log2(320.0), 0.5, 0.95);
        if sonorant(a.left) {
            self.push(p, 26.0, [34.0, 20.0, -1.0], shut);
        }
        let mut m = murmur(p);
        // The murmur leans towards the vowel's place.
        m[F2] += 0.3 * (shut[F2] - m[F2]);
        let dur = if a.coda { 95.0 } else { 58.0 };
        let quick = if a.left.is_some() { 11.0 } else { 0.0 };
        self.push(p, dur, [quick, 14.0, -1.0], m);
        if a.right.is_some_and(Phone::is_vowel) {
            // The mouth opens at once; formants then start from the locus.
            shut[F1] = log2(380.0);
            shut[NASAL] = 0.35;
            self.push(p, 6.0, [7.0, 6.0, -1.0], shut);
            self.fix_last();
        }
    }

    /// Voiced movement towards a constriction from a sonorant.
    fn approach(&mut self, p: Phone, a: Around, dur: f32) {
        if !sonorant(a.left) {
            return;
        }
        let mut t = closure(p, a.vowel);
        t[F1] = log2(if p.voiced() { 330.0 } else { 380.0 });
        t[VOICE] = 0.9;
        t[RD] = if p.voiced() { 0.1 } else { 0.5 };
        self.push(p, dur, [dur * 1.25, dur, -1.0], t);
    }

    fn fricative(&mut self, p: Phone, a: Around) {
        self.approach(p, a, 34.0);
        let mut t = closure(p, a.vowel);
        color(&mut t, p, a.vowel);
        t[HISS] = hiss_level(p);
        t[RD] = 0.8;
        t[B1] = 160.0;
        if p.voiced() {
            t[VOICE] = match p {
                V => 0.55,
                DH => 0.62,
                _ => 0.42,
            };
            t[SHUT] = 0.35;
            t[RD] = 0.4;
        }
        if p == DH {
            t[SHUT] = 0.5;
        }
        let near = |q: Option<Phone>| q.is_some_and(|q| !sonorant(Some(q)));
        let cluster = near(a.left) || near(a.right);
        let dur = match p {
            S => 135.0,
            SH => 105.0,
            F => 100.0,
            TH => 82.0,
            Z | ZH => 78.0,
            V => 58.0,
            _ => 46.0,
        };
        let dur = dur * if cluster { 0.78 } else { 1.0 } * if a.coda && a.right.is_none() { 1.2 } else { 1.0 };
        let from = if a.left.is_some() { 30.0 } else { 0.0 };
        self.push(p, dur, [from, 24.0, 2.0], t);
        // Fall of the noise before the vowel starts.
        t[HISS] *= 0.15;
        if !p.voiced() {
            t[VOICE] = 0.0;
        }
        self.push(p, 14.0, [-1.0, 16.0, -1.0], t);
    }

    fn stop(&mut self, p: Phone, a: Around) {
        if p == DX {
            return self.flap(a);
        }
        let place = match p {
            CH => T,
            JH => D,
            p => p,
        };
        let voiced = p.voiced();
        self.approach(place, a, 40.0);
        let mut t = closure(place, a.vowel);
        color(&mut t, place, a.vowel);
        t[SHUT] = 1.0;
        // Between vowels b, d, g keep a murmur going; from silence, English
        // starts them without.
        t[VOICE] = if voiced && a.left.is_some() { 0.03 } else { 0.0 };
        t[RD] = if voiced { 0.1 } else { 0.6 };
        let shut = match (a.left, voiced) {
            (None, _) => 5.0,
            (Some(l), _) if !sonorant(Some(l)) => 36.0,
            _ if p == CH => 70.0,
            (_, true) => 46.0,
            _ => 54.0,
        };
        let from = if a.left.is_some() { 20.0 } else { 0.0 };
        self.push(p, shut, [from, 9.0, 4.0], t);
        t[SHUT] = 0.0;
        if matches!(p, CH | JH) {
            return self.affricate(p, a, t);
        }
        // Not released before another stop ("act"), and b, d, g not before
        // any obstruent ("and honey" would turn into "and tummy").
        let blocked = |r: Phone| match r.manner() {
            Manner::Stop | Manner::Affricate => true,
            Manner::Fricative | Manner::Aspirate => voiced,
            _ => false,
        };
        if a.right.is_some_and(blocked) {
            return;
        }
        let r_blend = a.right == Some(R) && matches!(p, T | D);
        if r_blend {
            // "tree", "dream": released into sh-like noise.
            color(&mut t, SH, a.vowel);
        }
        t[HISS] = hiss_level(p) * if a.coda { 0.6 } else { 1.0 };
        t[VOICE] = if voiced { 0.3 } else { 0.0 };
        t[F1] = log2(300.0);
        self.push(p, if place == K || place == G { 15.0 } else { 9.0 }, [-1.0, 1.5, 1.0], t);
        self.fix_last();
        t[HISS] = 0.0;
        self.release(p, a, t, r_blend);
    }

    /// After the burst: aspiration, a voiced release, or straight on.
    fn release(&mut self, p: Phone, a: Around, mut t: Target, r_blend: bool) {
        let to_sound = a.right.filter(|r| sonorant(Some(*r)));
        if p.voiced() {
            if r_blend {
                (t[HISS], t[VOICE]) = (0.12, 0.6);
                self.push(p, 26.0, [-1.0, 10.0, -1.0], t);
            } else if a.right.is_none() {
                // "good": singers let a final voiced stop go with a tiny vowel.
                t[F1] = log2(420.0);
                (t[VOICE], t[RD]) = (0.6, 0.9);
                self.push(p, 34.0, [40.0, 12.0, -1.0], t);
            }
            return;
        }
        let after_s = a.left == Some(S) && !a.coda;
        let Some(next) = to_sound else {
            if a.right.is_none() {
                (t[BREATH], t[HISS]) = (0.30, hiss_level(p) * 0.12);
                t[F1] = log2(450.0);
                self.push(p, 48.0, [40.0, 14.0, -1.0], t);
            }
            return;
        };
        // Breath through the opening mouth, formants already on their way.
        let mut b = posture(next, a.coda);
        t[..6].copy_from_slice(&b[..6]);
        color(&mut b, if r_blend { SH } else { p }, a.vowel);
        t[N1..].copy_from_slice(&b[N1..]);
        (t[B1], t[B2], t[B3]) = (220.0, 150.0, 200.0);
        t[RD] = 0.8;
        if after_s || p == DX {
            t[BREATH] = 0.12;
            return self.push(p, 9.0, [50.0, 5.0, -1.0], t);
        }
        t[BREATH] = 0.5;
        if r_blend {
            t[HISS] = 0.2;
        }
        let dur = match p {
            P => 40.0,
            T => 46.0,
            _ => 52.0,
        };
        let dur = if a.coda { dur * 0.6 } else if r_blend { 46.0 } else { dur };
        self.push(p, dur, [dur * 1.3, 7.0, if r_blend { 6.0 } else { -1.0 }], t);
    }

    fn affricate(&mut self, p: Phone, a: Around, mut t: Target) {
        color(&mut t, p, a.vowel);
        let after = closure(p, a.vowel);
        t[..6].copy_from_slice(&after[..6]);
        t[HISS] = hiss_level(p);
        t[VOICE] = if p.voiced() { 0.1 } else { 0.0 };
        self.push(p, if p.voiced() { 50.0 } else { 95.0 }, [20.0, 5.0, 1.0], t);
        t[HISS] *= 0.12;
        self.push(p, 14.0, [-1.0, 15.0, -1.0], t);
    }

    /// The tongue just touches: a dip, no silence.
    fn flap(&mut self, a: Around) {
        let mut t = closure(DX, a.vowel);
        (t[VOICE], t[SHUT], t[F1]) = (0.5, 0.55, log2(300.0));
        self.push(DX, 30.0, [30.0, 14.0, -1.0], t);
    }

    fn aspirate(&mut self, p: Phone, a: Around) {
        let ahead = a.right.filter(|r| sonorant(Some(*r))).unwrap_or(a.vowel);
        let mut t = posture(if p == BR { BR } else { ahead }, false);
        (t[B1], t[B2], t[B3]) = (200.0, 140.0, 190.0);
        t[RD] = 1.2;
        if p == BR {
            t[BREATH] = 0.35;
            self.push(p, 180.0, [0.0, 120.0, -1.0], t);
            t[BREATH] = 0.0;
            return self.push(p, 130.0, [60.0, 110.0, -1.0], t);
        }
        t[BREATH] = 0.42;
        // Between voiced sounds an h never quite stops the voice.
        t[VOICE] = if sonorant(a.left) { 0.22 } else { 0.0 };
        let from = if a.left.is_some() { 55.0 } else { 0.0 };
        self.push(p, 68.0, [from, 26.0, -1.0], t);
    }
}

/// One parameter on its way to a target along a minimum-jerk path that
/// starts with whatever speed it had.
#[derive(Clone, Copy, Default)]
struct Track {
    c: [f32; 6],
    t: f32,
    rate: f32,
    now: f32,
}

impl Track {
    fn go(&mut self, to: f32, secs: f32) {
        if secs <= 0.0 {
            *self = Self {
                c: [to, 0.0, 0.0, 0.0, 0.0, 0.0],
                t: 1.0,
                rate: 0.0,
                now: to,
            };
            return;
        }
        let d = to - self.now;
        // Speed in units of the new duration, limited so that an interrupted
        // jump can't overshoot far.
        let lim = 1.8 * d.abs();
        let v = (self.speed() * secs).clamp(-lim, lim);
        self.c = [
            self.now,
            v,
            0.0,
            10.0 * d - 6.0 * v,
            -15.0 * d + 8.0 * v,
            6.0 * d - 3.0 * v,
        ];
        self.t = 0.0;
        self.rate = 1.0 / secs;
    }
    fn speed(&self) -> f32 {
        if self.t >= 1.0 {
            return 0.0;
        }
        let (c, t) = (&self.c, self.t);
        self.rate * (c[1] + t * (2.0 * c[2] + t * (3.0 * c[3] + t * (4.0 * c[4] + t * 5.0 * c[5]))))
    }
    #[inline]
    fn step(&mut self, dt: f32) {
        if self.t >= 1.0 {
            return;
        }
        self.t = (self.t + dt * self.rate).min(1.0);
        let (c, t) = (&self.c, self.t);
        self.now = c[0] + t * (c[1] + t * (c[2] + t * (c[3] + t * (c[4] + t * c[5]))));
    }
}

/// All parameters in motion.
pub struct Tracks {
    t: [Track; COUNT],
}

impl Tracks {
    pub fn new() -> Self {
        let mut s = Self {
            t: [Track::default(); COUNT],
        };
        let mut rest = posture(AX, false);
        color(&mut rest, S, AX);
        s.t.iter_mut().zip(rest).for_each(|(t, v)| t.go(v, 0.0));
        s
    }
    /// Start moving towards a segment's targets.
    pub fn aim(&mut self, s: &Seg) {
        for (i, t) in self.t.iter_mut().enumerate() {
            let secs = s.move_[group(i)];
            if secs >= 0.0 {
                t.go(s.to[i], secs);
            }
        }
    }
    pub fn step(&mut self, dt: f32) {
        self.t.iter_mut().for_each(|t| t.step(dt));
    }
    #[inline]
    pub fn get(&self, i: usize) -> f32 {
        self.t[i].now
    }
    pub fn silent(&self) -> bool {
        [VOICE, BREATH, HISS].iter().all(|i| self.t[*i].now < 1e-3)
    }
}

/// Formant targets of the held vowel, for loudness estimates.
pub fn held(s: &Syllable) -> Target {
    vowel(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::singer::text::line;

    #[test]
    fn tracks_are_smooth_and_arrive() {
        let mut t = Track::default();
        t.go(1.0, 0.1);
        let (mut last, mut speed, dt) = (0.0, 0.0f32, 1.0 / 6000.0);
        for i in 0..900 {
            if i == 250 {
                t.go(-0.5, 0.08);
            }
            t.step(dt);
            let v = (t.now - last) / dt;
            assert!((v - speed).abs() < 1.5, "speed jumps at {i}: {speed} to {v}");
            (last, speed) = (t.now, v);
        }
        assert!((t.now + 0.5).abs() < 1e-4);
    }

    #[test]
    fn plans_fit_and_stay_short() {
        let mut p = Plan::new();
        for s in line("strengths twelfth splash thrust hello beautiful extraordinarily sprint scripts glimpsed") {
            p.clear();
            p.onset(&s, None, 1.0);
            assert!(p.lead() < 0.45, "{s}: {}", p.lead());
            p.clear();
            p.coda(&s, None);
            p.onset(&s, s.coda.last().copied(), 1.0);
            assert!(p.len() < MAX_SEGS);
            let lead = p.lead();
            p.stretch(0.5);
            assert!(p.lead() < 0.75 * lead);
        }
    }
}
