//! The phoneme inventory and what each one sounds like.
//!
//! Formant targets are the published averages for American English vowels
//! (Peterson & Barney 1952, Hillenbrand et al. 1995) for men and women; the
//! `gender` port moves along the line through both. Consonant loci, noise
//! bands and durations follow the usual phonetics literature (Klatt 1980,
//! Stevens 1998, Sussman's locus equations), then adjusted for singing.

/// ARPAbet, plus schwa (`AX`), the flap in "pretty" (`DX`) and an audible
/// breath in (`BR`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
#[rustfmt::skip]
pub enum Phone {
    #[default]
    AA, AE, AH, AO, AW, AX, AY, EH, ER, EY, IH, IY, OW, OY, UH, UW,
    B, CH, D, DH, DX, F, G, HH, JH, K, L, M, N, NG, P, R, S, SH, T, TH, V, W, Y, Z, ZH,
    BR,
}

use Phone::*;

/// Every phone with its name and the one-character code used in `dict.txt`.
#[rustfmt::skip]
pub const PHONES: [(Phone, &str, char); 42] = [
    (AA, "AA", 'a'), (AE, "AE", 'A'), (AH, "AH", 'V'), (AO, "AO", 'O'), (AW, "AW", 'W'),
    (AX, "AX", '@'), (AY, "AY", 'Y'), (EH, "EH", 'E'), (ER, "ER", 'R'), (EY, "EY", 'e'),
    (IH, "IH", 'I'), (IY, "IY", 'i'), (OW, "OW", 'o'), (OY, "OY", 'J'), (UH, "UH", 'U'),
    (UW, "UW", 'u'), (B, "B", 'b'), (CH, "CH", 'C'), (D, "D", 'd'), (DH, "DH", 'D'),
    (DX, "DX", 'x'), (F, "F", 'f'), (G, "G", 'g'), (HH, "HH", 'h'), (JH, "JH", 'j'),
    (K, "K", 'k'), (L, "L", 'l'), (M, "M", 'm'), (N, "N", 'n'), (NG, "NG", 'N'),
    (P, "P", 'p'), (R, "R", 'r'), (S, "S", 's'), (SH, "SH", 'S'), (T, "T", 't'),
    (TH, "TH", 'T'), (V, "V", 'v'), (W, "W", 'w'), (Y, "Y", 'y'), (Z, "Z", 'z'),
    (ZH, "ZH", 'Z'), (BR, "BR", '*'),
];

/// How a phone is produced, which decides how the kernel plays it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manner {
    Vowel,
    /// L R W Y: voiced and vowel-like.
    Approximant,
    Nasal,
    Fricative,
    Stop,
    Affricate,
    /// HH and the breath: noise through the whole tract.
    Aspirate,
}

impl Phone {
    pub fn name(self) -> &'static str {
        PHONES[self as usize].1
    }
    pub fn code(self) -> char {
        PHONES[self as usize].2
    }
    pub fn from_code(c: char) -> Option<Phone> {
        PHONES.iter().find(|p| p.2 == c).map(|p| p.0)
    }
    /// ARPAbet name, any case. Returns the stress digit too, if there is one.
    /// An unstressed `AH0` is a schwa.
    pub fn parse(s: &str) -> Option<(Phone, Option<u8>)> {
        let up = s.trim().to_ascii_uppercase();
        let (name, stress) = match up.as_bytes().last()? {
            d @ b'0'..=b'2' => (&up[..up.len() - 1], Some(d - b'0')),
            _ => (up.as_str(), None),
        };
        let p = PHONES.iter().find(|p| p.1 == name).map(|p| p.0)?;
        Some((if p == AH && stress == Some(0) { AX } else { p }, stress))
    }
    pub fn from_index(i: usize) -> Phone {
        PHONES.get(i).map_or(AA, |p| p.0)
    }
    pub fn manner(self) -> Manner {
        match self {
            L | R | W | Y => Manner::Approximant,
            M | N | NG => Manner::Nasal,
            F | V | TH | DH | S | Z | SH | ZH => Manner::Fricative,
            P | B | T | D | K | G | DX => Manner::Stop,
            CH | JH => Manner::Affricate,
            HH | BR => Manner::Aspirate,
            _ => Manner::Vowel,
        }
    }
    pub fn is_vowel(self) -> bool {
        self.manner() == Manner::Vowel
    }
    pub fn voiced(self) -> bool {
        !matches!(self, F | TH | S | SH | P | T | K | CH | HH | BR)
    }
    /// Rank used to choose a nucleus in words without a vowel ("mmm", "shh").
    pub fn sonority(self) -> u8 {
        match self.manner() {
            Manner::Vowel => 5,
            Manner::Approximant => 4,
            Manner::Nasal => 3,
            Manner::Fricative => 2,
            Manner::Aspirate => 1,
            Manner::Stop | Manner::Affricate => 0,
        }
    }
    /// Where a diphthong is heading, if it is one.
    pub fn glide(self) -> bool {
        matches!(self, AW | AY | EY | OW | OY)
    }
}

/// First three formants, men and women.
#[derive(Clone, Copy, Debug)]
pub struct Tract {
    pub male: [f32; 3],
    pub female: [f32; 3],
}

const fn t(male: [f32; 3], female: [f32; 3]) -> Tract {
    Tract { male, female }
}

impl Tract {
    /// `g` 0 = average man, 1 = average woman; beyond extrapolates.
    pub fn at(&self, g: f32) -> [f32; 3] {
        std::array::from_fn(|i| {
            self.male[i] * crate::math::exp2(g * crate::math::log2(self.female[i] / self.male[i]))
        })
    }
}

/// Steady targets: for diphthongs the part that is held.
#[rustfmt::skip]
pub fn tract(p: Phone) -> Tract {
    match p {
        IY => t([270., 2290., 3010.], [310., 2790., 3310.]),
        IH => t([390., 1990., 2550.], [430., 2480., 3070.]),
        EH => t([530., 1840., 2480.], [610., 2330., 2990.]),
        AE => t([660., 1720., 2410.], [860., 2050., 2850.]),
        AA => t([730., 1090., 2440.], [850., 1220., 2810.]),
        AO => t([570.,  840., 2410.], [590.,  920., 2710.]),
        UH => t([440., 1020., 2240.], [470., 1160., 2680.]),
        UW => t([300.,  870., 2240.], [370.,  950., 2670.]),
        AH => t([640., 1190., 2390.], [760., 1400., 2780.]),
        AX => t([tune("axf1", 540.), tune("axf2", 1300.), 2400.], [tune("axf1", 540.) * 1.15, tune("axf2", 1300.) * 1.18, 2780.]),
        ER => t([490., 1350., 1690.], [500., 1640., 1960.]),
        EY => t([tune("eyf1", 450.), tune("eyf2", 2060.), 2620.], [tune("eyf1", 450.) * 1.13, tune("eyf2", 2060.) * 1.22, 3040.]),
        AY => t([730., 1220., 2460.], [860., 1420., 2820.]),
        AW => t([720., 1250., 2430.], [860., 1450., 2800.]),
        OW => t([500.,  900., 2380.], [560., 1010., 2740.]),
        OY => t([520.,  850., 2400.], [570.,  960., 2720.]),
        L  => t([tune("lf1", 350.), tune("lf2", 1080.), tune("lf3", 2750.)], [tune("lf1", 350.) * 1.12, tune("lf2", 1080.) * 1.13, tune("lf3", 2750.) * 1.12]),
        R  => t([tune("rf1", 330.), tune("rf2", 1080.), tune("rf3", 1500.)], [tune("rf1", 330.) * 1.12, tune("rf2", 1080.) * 1.15, tune("rf3", 1500.) * 1.17]),
        W  => t([290.,  640., 2200.], [330.,  720., 2560.]),
        Y  => t([265., 2250., 3000.], [300., 2720., 3400.]),
        M  => t([260., 1100., 2150.], [290., 1250., 2500.]),
        N  => t([260., 1550., 2500.], [290., 1800., 2900.]),
        NG => t([260., 1950., 2450.], [290., 2250., 2850.]),
        HH | BR => t([520., 1500., 2500.], [600., 1750., 2900.]),
        // Obstruents: only F1 of the closed tract is used as is, F2 and F3
        // come from the locus below.
        _  => t([240., 1500., 2500.], [270., 1750., 2900.]),
    }
}

/// Where a diphthong ends.
pub fn offglide(p: Phone) -> Option<Tract> {
    Some(match p {
        EY => t([320., 2250., 2920.], [350., 2720., 3280.]),
        AY => t([360., 2080., 2680.], [410., 2520., 3080.]),
        OY => t([370., 2030., 2600.], [410., 2460., 3040.]),
        AW => t([400., 880., 2300.], [450., 1000., 2680.]),
        OW => t([340., 790., 2300.], [390., 880., 2680.]),
        _ => return None,
    })
}

/// Locus equation of a consonant's place of articulation: the F2 (and F3)
/// a transition starts from, given the vowel next to it. Male values.
#[derive(Clone, Copy, Debug)]
pub struct Locus {
    pub slope: f32,
    pub icpt: f32,
    pub f3: f32,
    /// How much of the vowel's F3 is kept.
    pub f3_slope: f32,
}

pub fn locus(p: Phone, vowel_f2: f32) -> Locus {
    let l = |slope, icpt, f3, f3_slope| Locus {
        slope,
        icpt,
        f3,
        f3_slope,
    };
    match p {
        P | B | M | F | V => l(0.82, 60.0, 2150.0, 0.35),
        T | D | N | DX => l(0.40, 1090.0, 2700.0, 0.2),
        S | Z => l(0.38, 1060.0, 2600.0, 0.25),
        TH | DH => l(0.48, 760.0, 2650.0, 0.25),
        SH | ZH | CH | JH => l(0.30, 1370.0, 2500.0, 0.2),
        // Velars: F2 and F3 pinch together, differently before front vowels.
        K | G | NG if vowel_f2 > 1500.0 => l(0.45, 1350.0, 2650.0, 0.3),
        K | G | NG => l(0.95, 330.0, 2150.0, 0.2),
        _ => l(1.0, 0.0, 0.0, 1.0),
    }
}

/// Noise made at a constriction: two resonances and a high-passed remainder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fric {
    /// Centre, bandwidth, gain of the main resonance.
    pub a: [f32; 3],
    /// The same for the second one.
    pub b: [f32; 3],
    /// Unfiltered (only high-passed) noise: the flat part of F and TH.
    pub flat: f32,
}

/// Noise colour per phone. `g` as in [`Tract::at`]; `f2` and `f3` are the
/// neighbouring vowel's, which velar bursts follow.
pub fn fric(p: Phone, g: f32, f2: f32, f3: f32) -> Fric {
    // Front cavities scale less than whole tracts.
    let k = 1.0 + 0.13 * g;
    let f = |a: [f32; 3], b: [f32; 3], flat| Fric {
        a: [a[0] * k, a[1] * k, a[2]],
        b: [b[0] * k, b[1] * k, b[2]],
        flat,
    };
    match p {
        S | Z => f([5400.0, 1500.0, 1.0], [7900.0, 2300.0, 0.9], 0.05),
        SH | ZH | CH | JH => f([2650.0, 650.0, 1.0], [4400.0, 1700.0, 0.55], 0.02),
        F | V => f([1800.0, 3000.0, tune("fa", 0.35)], [7000.0, 6000.0, tune("fb", 0.6)], tune("fflat", 0.35)),
        TH | DH => f([1700.0, 2000.0, tune("tha", 0.2)], [6000.0, 4500.0, tune("thb", 0.7)], tune("thflat", 0.35)),
        T | D | DX => f([tune("tf", 4700.0), 2000.0, 1.0], [7200.0, 3000.0, 0.8], 0.08),
        P | B => f([tune("pf", 900.0), tune("pbw", 900.0), 1.0], [2400.0, 3000.0, tune("phi", 0.35)], 0.06),
        _ => {
            // K, G: compact burst just above the vowel's F2 (back vowels)
            // or between F2 and F3 (front vowels).
            let c = if f2 > 1500.0 { 0.45 * f2 + 0.55 * f3 } else { f2 * 1.12 + 180.0 };
            Fric {
                a: [c, 380.0, 1.0],
                b: [c * 2.3, 1500.0, 0.22],
                flat: 0.02,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn table_is_in_order_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for (i, (p, n, c)) in PHONES.iter().enumerate() {
            assert_eq!(*p as usize, i, "{n}");
            assert!(seen.insert(*c));
            assert_eq!(Phone::parse(n), Some((*p, None)));
            assert_eq!(Phone::from_code(*c), Some(*p));
        }
        assert_eq!(Phone::parse("ah0"), Some((AX, Some(0))));
        assert_eq!(Phone::parse("XX"), None);
    }
}

pub fn tune(name: &str, default: f32) -> f32 {
    use std::sync::OnceLock;
    static T: OnceLock<std::collections::HashMap<String, f32>> = OnceLock::new();
    *T.get_or_init(|| {
        std::env::var("TUNE").unwrap_or_default().split(',').filter_map(|a| a.split_once('=')).map(|(k, v)| (k.to_string(), v.parse().unwrap())).collect()
    })
    .get(name)
    .unwrap_or(&default)
}
