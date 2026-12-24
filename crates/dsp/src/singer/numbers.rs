//! Numbers and signs in a lyric as the words they are said with:
//! `99` → ninety nine, `24/7` → twenty four seven, `R&B` → r & b.

const ONES: [&str; 20] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen",
    "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen",
];
const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
/// Numbers of three digits that nobody says as hundreds.
const BY_DIGIT: [u64; 9] = [211, 303, 404, 411, 606, 707, 808, 909, 911];
const BY_PAIR: [u64; 4] = [187, 360, 420, 747];

type Words = Vec<&'static str>;

/// Below a hundred. Zero says nothing, the hundreds before it are enough.
fn tens(n: u64) -> Words {
    match n {
        0 => vec![],
        1..20 => vec![ONES[n as usize]],
        _ => {
            let mut w = vec![TENS[n as usize / 10]];
            w.extend(tens(n % 10));
            w
        }
    }
}

fn cardinal(n: u64) -> Words {
    if n == 0 {
        return vec![ONES[0]];
    }
    for (size, name) in [(1_000_000_000, "billion"), (1_000_000, "million"), (1000, "thousand"), (100, "hundred")] {
        if n >= size {
            let mut w = cardinal(n / size);
            w.push(name);
            if !n.is_multiple_of(size) {
                w.extend(cardinal(n % size));
            }
            return w;
        }
    }
    tens(n)
}

fn digits(s: &str) -> Words {
    s.bytes().map(|b| if b == b'0' { "oh" } else { ONES[(b - b'0') as usize] }).collect()
}

/// The second half of a year or a time: "oh five", "thirty".
fn half(n: u64) -> Words {
    if n < 10 { vec!["oh", ONES[n as usize]] } else { tens(n) }
}

/// A row of digits the way it is most likely meant: an amount, a year, or
/// only digits, like a telephone number. `amount` is for one with commas.
fn number(s: &str, amount: bool) -> Words {
    let n = match s.parse::<u64>() {
        Ok(n) if n < 1_000_000_000_000 && (s.len() == 1 || !s.starts_with('0')) => n,
        _ => return digits(s),
    };
    if amount {
        return cardinal(n);
    }
    match s.len() {
        3 if BY_DIGIT.contains(&n) => digits(s),
        3 if BY_PAIR.contains(&n) => [cardinal(n / 100), half(n % 100)].concat(),
        // 1984, 1905, 1066, 2024; but "two thousand five".
        4 if n % 1000 >= 10 && n.is_multiple_of(100) => [tens(n / 100), vec!["hundred"]].concat(),
        4 if n % 1000 >= 10 => [tens(n / 100), half(n % 100)].concat(),
        5.. if !n.is_multiple_of(1000) => digits(s),
        _ => cardinal(n),
    }
}

fn ordinal(w: &str) -> String {
    match w {
        "one" => "first".into(),
        "two" => "second".into(),
        "three" => "third".into(),
        "five" => "fifth".into(),
        "eight" => "eighth".into(),
        "nine" => "ninth".into(),
        "twelve" => "twelfth".into(),
        w => w.strip_suffix('y').map_or_else(|| format!("{w}th"), |w| format!("{w}ieth")),
    }
}

fn plural(w: &str) -> String {
    match w {
        "six" => "sixes".into(),
        w => w.strip_suffix('y').map_or_else(|| format!("{w}s"), |w| format!("{w}ies")),
    }
}

/// A piece without hyphens as the words it is said with; `None` if it is
/// only letters, or a spelling the dictionary knows (`4ever`). Letters to be
/// named come out with hyphens between them (`3am` → three, a-m).
pub(super) fn spoken(piece: &str, known: impl Fn(&str) -> bool) -> Option<Vec<String>> {
    let has = |c: char| c.is_ascii_digit() || matches!(c, '&' | '%');
    let named = |s: &str| s.chars().map(String::from).collect::<Vec<_>>().join("-");
    if !piece.contains(has) {
        // "U.S.A."
        let mut parts = piece.split('.');
        let one = |p: &str| p.chars().count() == 1 && p.chars().all(char::is_alphabetic);
        let all: String = parts.by_ref().take_while(|p| one(p)).collect();
        return (all.chars().count() > 1 && parts.all(str::is_empty)).then(|| vec![named(&all)]);
    }
    let whole: String = piece.chars().filter(|c| c.is_ascii_alphanumeric()).flat_map(char::to_lowercase).collect();
    if whole.contains(|c: char| c.is_ascii_alphabetic()) && !piece.contains(['&', '%']) && known(&whole) {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    let put = |out: &mut Vec<String>, w: Words| out.extend(w.into_iter().map(String::from));
    let mut money = None;
    let mut rest = piece;
    // What came right before a number: a point or a colon says how to go on.
    let mut joint = ' ';
    while let Some(c) = rest.chars().next() {
        if c.is_ascii_digit() {
            let mut end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
            let mut s = rest[..end].to_string();
            // 10,000
            let mut amount = money.is_some();
            while joint == ' ' && s.len() <= 12 && rest[end..].starts_with(',') {
                let more = &rest[end + 1..];
                let n = more.find(|c: char| !c.is_ascii_digit()).unwrap_or(more.len());
                if n != 3 {
                    break;
                }
                s.push_str(&more[..n]);
                end += 4;
                amount = true;
            }
            rest = &rest[end..];
            match joint {
                '.' => {
                    out.push("point".into());
                    put(&mut out, digits(&s));
                }
                ':' if s == "00" => out.push("o'clock".into()),
                ':' if s.len() == 2 => put(&mut out, half(s.parse().unwrap_or(0))),
                _ => put(&mut out, number(&s, amount)),
            }
            joint = ' ';
            // The ending that is written on it.
            let tail = rest.find(|c: char| !c.is_ascii_alphabetic() && c != '\'').unwrap_or(rest.len());
            let ending = rest[..tail].to_ascii_lowercase();
            let new = match ending.trim_matches('\'') {
                "st" | "nd" | "rd" | "th" => out.pop().map(|w| ordinal(&w)),
                "s" => out.pop().map(|w| plural(&w)),
                e @ ("am" | "pm") => Some(named(e)),
                _ => None,
            };
            if let Some(new) = new {
                out.push(new);
                rest = &rest[tail..];
            }
        } else if c.is_alphabetic() {
            let end = rest.find(|c: char| !c.is_alphabetic() && !matches!(c, '\'' | '’')).unwrap_or(rest.len());
            out.push(rest[..end].into());
            rest = &rest[end..];
            joint = ' ';
        } else {
            match c {
                '&' => out.push("&".into()),
                '%' => out.push("percent".into()),
                '#' => out.push("number".into()),
                '$' => money = Some("dollar"),
                '£' => money = Some("pound"),
                '€' => money = Some("euro"),
                _ => {}
            }
            joint = if out.is_empty() { ' ' } else { c };
            rest = &rest[c.len_utf8()..];
        }
    }
    if let Some(m) = money {
        out.push(if out == ["one"] { m.into() } else { plural(m) });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_said_as_a_person_would() {
        let known = |w: &str| w == "4ever";
        for (n, want) in [
            ("0", "zero"),
            ("7", "seven"),
            ("13", "thirteen"),
            ("40", "forty"),
            ("99", "ninety nine"),
            ("100", "one hundred"),
            ("365", "three hundred sixty five"),
            ("500", "five hundred"),
            ("999", "nine hundred ninety nine"),
            ("808", "eight oh eight"),
            ("911", "nine one one"),
            ("007", "oh oh seven"),
            ("1000", "one thousand"),
            ("1066", "ten sixty six"),
            ("1900", "nineteen hundred"),
            ("1905", "nineteen oh five"),
            ("1999", "nineteen ninety nine"),
            ("2000", "two thousand"),
            ("2005", "two thousand five"),
            ("2024", "twenty twenty four"),
            ("10,000", "ten thousand"),
            ("1,250,000", "one million two hundred fifty thousand"),
            ("1000000", "one million"),
            ("90210", "nine oh two one oh"),
            ("1st", "first"),
            ("22nd", "twenty second"),
            ("30th", "thirtieth"),
            ("80s", "eighties"),
            ("1990's", "nineteen nineties"),
            ("'99", "ninety nine"),
            ("3.5", "three point five"),
            ("7:30", "seven thirty"),
            ("7:05", "seven oh five"),
            ("12:00", "twelve o'clock"),
            ("3am", "three a-m"),
            ("24/7", "twenty four seven"),
            ("100%", "one hundred percent"),
            ("$1", "one dollar"),
            ("$2000", "two thousand dollars"),
            ("#1", "number one"),
            ("R&B", "R & B"),
            ("&", "&"),
            ("U2", "U two"),
            ("U.S.A.", "U-S-A"),
        ] {
            assert_eq!(spoken(n, known).unwrap_or_default().join(" "), want, "{n}");
        }
        for w in ["4ever", "love", "wait.", "...", "a."] {
            assert_eq!(spoken(w, known), None, "{w}");
        }
        let endless = "9".repeat(50);
        assert_eq!(spoken(&endless, known).unwrap_or_default().len(), 50);
    }
}
