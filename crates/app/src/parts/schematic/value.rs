//! Component values as people write them: "4.7 kΩ", "4k7", "220n".

use innards_circuit::PartKind;

const PREFIXES: [(&str, f64); 9] = [
    ("T", 1e12),
    ("G", 1e9),
    ("M", 1e6),
    ("k", 1e3),
    ("", 1.0),
    ("m", 1e-3),
    ("µ", 1e-6),
    ("n", 1e-9),
    ("p", 1e-12),
];

/// Three significant digits with an SI prefix: `4.7 kΩ`.
pub fn eng(v: f64, unit: &str) -> String {
    eng_digits(v, unit, 3)
}

/// Like [`eng`] for readings that move: always three digits, so that the
/// text keeps its width.
pub fn reading(v: f64, unit: &str) -> String {
    if !v.is_finite() {
        return format!("– {unit}");
    }
    let (p, k) = prefix(v.abs() * 1.000_5);
    let x = v / k;
    let places = if x.abs() >= 99.95 { 0 } else if x.abs() >= 9.995 { 1 } else { 2 };
    minus(format!("{x:.places$} {p}{unit}"))
}

fn eng_digits(v: f64, unit: &str, digits: i32) -> String {
    if v == 0.0 || !v.is_finite() {
        return format!("0 {unit}");
    }
    let (p, k) = prefix(v.abs() * 1.000_5);
    let x = v / k;
    let places = (digits - 1 - x.abs().log10().floor() as i32).max(0) as usize;
    let s = format!("{x:.places$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    minus(format!("{s} {p}{unit}"))
}

fn minus(s: String) -> String {
    match s.strip_prefix('-') {
        Some(rest) if rest.starts_with("0.00 ") => rest.into(),
        Some(rest) => format!("−{rest}"),
        None => s,
    }
}

fn prefix(a: f64) -> (&'static str, f64) {
    PREFIXES.into_iter().find(|p| a >= p.1).unwrap_or(if a < 1e-15 { ("", 1.0) } else { ("p", 1e-12) })
}

/// Read a value as typed: `4k7`, `4.7k`, `220n`, `1M`, `2R2`, `0.1 µF`.
/// For resistances `m` means mega, as nobody types milliohms.
pub fn parse(s: &str, unit: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".").replace('−', "-");
    let (sign, s) = s.strip_prefix('-').map_or((1.0, s.as_str()), |r| (-1.0, r));
    let end = s.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(s.len());
    let (head, tail) = s.split_at(end);
    let tail = tail.trim_start();
    let lower = tail.to_lowercase();
    let (scale, used) = match tail.chars().next() {
        _ if lower.starts_with("meg") => (1e6, 3),
        Some('T') => (1e12, 1),
        Some('G' | 'g') => (1e9, 1),
        Some('M') => (1e6, 1),
        Some('m') if unit == "Ω" => (1e6, 1),
        Some('k' | 'K') => (1e3, 1),
        Some('m') => (1e-3, 1),
        Some(c @ ('µ' | 'μ' | 'u' | 'U')) => (1e-6, c.len_utf8()),
        Some('n' | 'N') => (1e-9, 1),
        Some('p' | 'P') => (1e-12, 1),
        Some(c @ ('R' | 'r' | 'V' | 'v' | 'F' | 'f' | 'H' | 'h' | 'Ω')) => (1.0, c.len_utf8()),
        _ => (1.0, 0),
    };
    let rest = &tail[used..];
    let more: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let word = rest[more.len()..].trim().to_lowercase();
    if !["", "ω", "ohm", "ohms", "f", "h", "v", "a", "s"].contains(&word.as_str()) {
        return None;
    }
    let number = match (more.is_empty(), head.contains('.')) {
        (true, _) => head.to_string(),
        (false, false) => format!("{head}.{more}"),
        (false, true) => return None,
    };
    number.parse::<f64>().ok().map(|v| sign * v * scale).filter(|v| v.is_finite())
}

const E24: [f64; 24] = [
    1.0, 1.1, 1.2, 1.3, 1.5, 1.6, 1.8, 2.0, 2.2, 2.4, 2.7, 3.0, 3.3, 3.6, 3.9, 4.3, 4.7, 5.1, 5.6, 6.2, 6.8, 7.5,
    8.2, 9.1,
];

/// The standard value `n` steps up (or down) from `v`: twelve to the
/// decade, or twenty-four if `fine`.
pub fn step(v: f64, n: i32, fine: bool) -> f64 {
    if v <= 0.0 || !v.is_finite() {
        return 1.0;
    }
    let stride = if fine { 1 } else { 2 };
    let decade = v.log10().floor() as i32;
    let per = 24 / stride;
    let at = |i: i32| {
        let d = i.div_euclid(per);
        E24[(i.rem_euclid(per) * stride) as usize] * 10f64.powi(d)
    };
    let first = decade * per;
    let mut v = v;
    for _ in 0..n.abs() {
        let i = (first - 2 * per..first + 3 * per).map(at);
        v = if n > 0 {
            i.clone().find(|x| *x > v * 1.0005).unwrap_or(v)
        } else {
            i.clone().rfind(|x| *x < v * 0.9995).unwrap_or(v)
        };
    }
    // Away with rounding dust like 4.7000000000000004e-9.
    format!("{v:.3e}").parse().unwrap_or(v)
}

/// The one number that a part is known by, with unit and sensible limits.
pub struct Main {
    pub value: f64,
    pub unit: &'static str,
    pub min: f64,
    pub max: f64,
    /// Comes in standard steps; otherwise in even ones.
    pub series: bool,
}

/// How far the lit resistance may go up to the dark one and the other way
/// round. Files may say anything.
fn limit(ohms: f64, otherwise: f64) -> f64 {
    if ohms.is_finite() { ohms.clamp(10.0, 1e9) } else { otherwise }
}

pub fn main_value(k: &PartKind) -> Option<Main> {
    use PartKind::*;
    let series = |value, unit, min, max| Main { value, unit, min, max, series: true };
    Some(match k {
        Resistor(v) => series(*v, "Ω", 0.1, 100e6),
        Capacitor(v) => series(*v, "F", 1e-12, 0.1),
        Inductor(v) => series(*v, "H", 1e-7, 100.0),
        Pot { ohms, .. } | Rheostat { ohms, .. } => series(*ohms, "Ω", 10.0, 100e6),
        Battery(v) | Rail(v) => Main { value: *v, unit: "V", min: -500.0, max: 500.0, series: false },
        OpAmp { rail } => Main { value: *rail, unit: "V", min: 1.0, max: 50.0, series: false },
        Ota { gm, .. } => series(*gm, "S", 1e-7, 1.0),
        Opto { dark, lit, .. } => series(*lit, "Ω", 10.0, limit(*dark, 1e9)),
        _ => return None,
    })
}

pub fn set_main(k: &mut PartKind, v: f64) {
    use PartKind::*;
    let Some(m) = main_value(k) else { return };
    let v = v.clamp(m.min, m.max);
    match k {
        Resistor(x) | Capacitor(x) | Inductor(x) | Battery(x) | Rail(x) => *x = v,
        Pot { ohms, .. } | Rheostat { ohms, .. } => *ohms = v,
        OpAmp { rail } => *rail = v,
        Ota { gm, .. } => *gm = v,
        Opto { lit, .. } => *lit = v,
        _ => {}
    }
}

/// All numbers of a part, each with what it is; the main one first, which
/// needs no name where it is the only one.
pub fn values(k: &PartKind) -> Vec<(&'static str, Main)> {
    let Some(main) = main_value(k) else { return vec![] };
    let PartKind::Opto { dark, lit, fall } = k else { return vec![("", main)] };
    let more = |value, unit, min, max| Main { value, unit, min, max, series: true };
    vec![("Lit", main), ("Dark", more(*dark, "Ω", limit(*lit, 10.0), 1e9)), ("Fades in", more(*fall, "s", 0.005, 20.0))]
}

/// Set the value that is at place `i` in [`values`].
pub fn set_value(k: &mut PartKind, i: usize, v: f64) {
    let all = values(k);
    let Some((_, m)) = all.get(i) else { return };
    let v = v.clamp(m.min, m.max);
    match (k, i) {
        (k, 0) => set_main(k, v),
        (PartKind::Opto { dark, .. }, 1) => *dark = v,
        (PartKind::Opto { fall, .. }, 2) => *fall = v,
        _ => {}
    }
}

/// The main value moved by `n` steps.
pub fn nudge(k: &PartKind, n: i32, fine: bool) -> Option<f64> {
    Some(main_value(k)?.moved(n, fine))
}

impl Main {
    /// Moved by `n` steps.
    pub fn moved(&self, n: i32, fine: bool) -> f64 {
        let v = if self.series {
            step(self.value, n, fine)
        } else {
            let by = if fine { 0.1 } else if self.value.abs() >= 60.0 { 10.0 } else { 1.0 };
            ((self.value / by).round() + n as f64) * by
        };
        v.clamp(self.min, self.max)
    }
}
/// How the value is written next to the part.
pub fn text(k: &PartKind) -> String {
    use PartKind::*;
    match k {
        Rail(v) if *v > 0.0 => format!("+{}", eng(*v, "V")),
        OpAmp { rail } => format!("±{}", eng(*rail, "V")),
        Transformer { ratio } if *ratio >= 1.0 => format!("{} : 1", short(*ratio)),
        Transformer { ratio } => format!("1 : {}", short(1.0 / ratio)),
        _ => main_value(k).map_or(String::new(), |m| eng(m.value, m.unit)),
    }
}

fn short(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_and_write() {
        for (s, unit, v) in [
            ("4k7", "Ω", 4700.0),
            ("4.7k", "Ω", 4700.0),
            ("4,7 kΩ", "Ω", 4700.0),
            ("220n", "F", 220e-9),
            ("0.1uF", "F", 1e-7),
            ("1m", "Ω", 1e6),
            ("1meg", "Ω", 1e6),
            ("2R2", "Ω", 2.2),
            ("10m", "H", 0.01),
            ("−12", "V", -12.0),
            ("9V", "V", 9.0),
            ("47", "Ω", 47.0),
            ("3p3", "F", 3.3e-12),
        ] {
            let got = parse(s, unit).unwrap_or(f64::NAN);
            assert!((got / v - 1.0).abs() < 1e-9, "{s}: {got}");
        }
        for s in ["", "k", "4k7k", "hello", "1.2k3", "4 apples"] {
            assert_eq!(parse(s, "Ω"), None, "{s}");
        }
        assert_eq!(eng(4700.0, "Ω"), "4.7 kΩ");
        assert_eq!(eng(100e3, "Ω"), "100 kΩ");
        assert_eq!(eng(2.2e-7, "F"), "220 nF");
        assert_eq!(eng(999.9, "Ω"), "1 kΩ");
        assert_eq!(eng(-9.0, "V"), "−9 V");
        assert_eq!(reading(0.0123, "A"), "12.3 mA");
        assert_eq!(reading(-0.5, "V"), "−500 mV");
    }

    /// Whatever a file says, every value can be shown and stepped.
    #[test]
    fn all_three_values_of_a_light_controlled_resistor_can_be_set() {
        let mut k = PartKind::Opto { dark: 10e6, lit: 1e3, fall: 0.2 };
        for (i, v) in [(0, 470.0), (1, 1e6), (2, 0.5)] {
            set_value(&mut k, i, v);
        }
        assert_eq!(k, PartKind::Opto { dark: 1e6, lit: 470.0, fall: 0.5 });
        // Never darker in the light than in the dark.
        set_value(&mut k, 0, 5e6);
        assert_eq!(k, PartKind::Opto { dark: 1e6, lit: 1e6, fall: 0.5 });
        assert_eq!(text(&k), "1 MΩ");
        for odd in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let k = PartKind::Opto { dark: odd, lit: odd, fall: odd };
            for (_, m) in values(&k) {
                m.moved(1, false);
            }
        }
    }

    #[test]
    fn steps_follow_the_standard_series() {
        assert_eq!(step(4700.0, 1, false), 5600.0);
        assert_eq!(step(4700.0, 1, true), 5100.0);
        assert_eq!(step(1000.0, -1, false), 820.0);
        assert_eq!(step(8.2e-9, 1, false), 10e-9);
        assert_eq!(step(5000.0, 1, false), 5600.0);
        assert_eq!(step(100e3, 12, false), 1e6);
        assert_eq!(nudge(&PartKind::Rail(9.0), -1, false), Some(8.0));
    }
}
