//! Parameter ranges, units, and the behaviour shared by all value controls.

use crate::geom::{Rect, Vec2};
use crate::ui::{Edit, Id, Response, Ui};
use crate::widgets::text_field::{TextField, TextStatus};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Linear,
    Log,
    Power(f32),
    /// Decibels on a mixer fader.
    Fader,
}

/// Decibels for a tenfold change of travel on a fader.
const FADER_DECADE: f32 = 50.0;

/// The values a control can take and how they spread over its travel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValueRange {
    pub min: f32,
    pub max: f32,
    shape: Shape,
    step: f32,
}

impl ValueRange {
    /// Even spread.
    pub const fn linear(min: f32, max: f32) -> Self {
        Self {
            min,
            max,
            shape: Shape::Linear,
            step: 0.0,
        }
    }
    /// Equal ratios take equal travel: frequencies, times. Both ends must be
    /// positive.
    pub const fn log(min: f32, max: f32) -> Self {
        Self {
            shape: Shape::Log,
            ..Self::linear(min, max)
        }
    }
    /// `exponent` > 1 gives more travel to values near `min`; use it where
    /// a logarithmic range would have to start at 0.
    pub const fn power(min: f32, max: f32, exponent: f32) -> Self {
        Self {
            shape: Shape::Power(exponent),
            ..Self::linear(min, max)
        }
    }
    /// Multiples of `step` above `min` only.
    pub const fn stepped(min: f32, max: f32, step: f32) -> Self {
        Self {
            step,
            ..Self::linear(min, max)
        }
    }
    /// A mixer's volume in dB, silence to +6: most travel around 0 dB, and
    /// the bottom is [`DB_SILENCE`].
    pub const FADER: Self = Self {
        shape: Shape::Fader,
        ..Self::linear(DB_SILENCE, 6.0)
    };
    /// 0 to 1.
    pub const UNIT: Self = Self::linear(0.0, 1.0);
    /// −1 to 1.
    pub const BIPOLAR: Self = Self::linear(-1.0, 1.0);

    /// Number of steps of a stepped range.
    pub fn steps(&self) -> Option<usize> {
        (self.step > 0.0).then(|| ((self.max - self.min) / self.step).round() as usize)
    }

    /// Value → position 0..1.
    pub fn position(&self, v: f32) -> f32 {
        let v = v.clamp(self.min.min(self.max), self.max.max(self.min));
        let t = match self.shape {
            Shape::Linear => (v - self.min) / (self.max - self.min),
            Shape::Log => (v / self.min).ln() / (self.max / self.min).ln(),
            Shape::Power(e) => ((v - self.min) / (self.max - self.min)).powf(1.0 / e),
            Shape::Fader => {
                let low = 10f32.powf((self.min - self.max) / FADER_DECADE);
                (10f32.powf((v - self.max) / FADER_DECADE) - low) / (1.0 - low)
            }
        };
        if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Position 0..1 → value.
    pub fn value(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        let v = match self.shape {
            Shape::Linear => self.min + (self.max - self.min) * t,
            Shape::Log => self.min * (self.max / self.min).powf(t),
            Shape::Power(e) => self.min + (self.max - self.min) * t.powf(e),
            Shape::Fader => {
                let low = 10f32.powf((self.min - self.max) / FADER_DECADE);
                self.max + (low + t * (1.0 - low)).log10() * FADER_DECADE
            }
        };
        self.snap(v)
    }

    /// The nearest allowed value.
    pub fn snap(&self, v: f32) -> f32 {
        let v = if self.step > 0.0 {
            self.min + ((v - self.min) / self.step).round() * self.step
        } else {
            v
        };
        v.clamp(self.min.min(self.max), self.max.max(self.min))
    }
}

/// How a value is written, and read when typed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Unit {
    #[default]
    None,
    /// The value 0..1 written as 0..100 %.
    Percent,
    /// Decibels; the lowest values read −∞.
    Db,
    Hz,
    /// The value is in seconds, written as ms or s.
    Seconds,
    Semitones,
    Cents,
    /// `×2.00`
    Ratio,
    Bpm,
    /// A number with one decimal at most.
    Tenths,
    /// −1..1 written as 50L … C … 50R.
    Pan,
    /// A whole number with this ending.
    Count(&'static str),
    /// A key of the keyboard: 60 is C4.
    Key,
    /// A number with this ending.
    Suffix(&'static str),
}

/// The value at and below which decibels read as silence.
pub const DB_SILENCE: f32 = -90.0;

/// Three significant digits, true minus sign.
fn digits(v: f32) -> String {
    let a = v.abs();
    let s = if a >= 99.95 {
        format!("{a:.0}")
    } else if a >= 9.995 {
        format!("{a:.1}")
    } else {
        format!("{a:.2}")
    };
    signed(v, s)
}

fn signed(v: f32, magnitude: String) -> String {
    let zero = magnitude.chars().all(|c| c == '0' || c == '.');
    if v < 0.0 && !zero {
        format!("−{magnitude}")
    } else {
        magnitude
    }
}

impl Unit {
    pub fn format(&self, v: f32) -> String {
        match self {
            Unit::None => digits(v),
            Unit::Percent => signed(v, format!("{:.0} %", v.abs() * 100.0)),
            Unit::Db if v <= DB_SILENCE => "−∞ dB".into(),
            Unit::Db => format!("{} dB", signed(v, format!("{:.1}", v.abs()))),
            Unit::Hz if v.abs() >= 1000.0 => format!("{} kHz", digits(v / 1000.0)),
            Unit::Hz => format!("{} Hz", digits(v)),
            Unit::Seconds if v.abs() >= 1.0 => format!("{} s", digits(v)),
            Unit::Seconds => format!("{} ms", digits(v * 1000.0)),
            Unit::Semitones => format!("{} st", signed(v, trim(format!("{:.2}", v.abs())))),
            Unit::Cents => format!("{} ct", signed(v, format!("{:.0}", v.abs()))),
            Unit::Ratio => format!("×{}", digits(v)),
            Unit::Bpm => format!("{} bpm", trim(format!("{v:.2}"))),
            Unit::Tenths => signed(v, trim(format!("{:.1}", v.abs()))),
            Unit::Pan => {
                let p = (v * 50.0).round();
                match p {
                    p if p < 0.0 => format!("{:.0} L", -p),
                    p if p > 0.0 => format!("{p:.0} R"),
                    _ => "C".into(),
                }
            }
            Unit::Key => {
                let key = v.round().clamp(0.0, 127.0);
                let off = ((v - key) * 100.0).round();
                let name = super::piano::note_name(key as u8);
                if off == 0.0 { name } else { format!("{name} {}{:.0} ct", if off > 0.0 { "+" } else { "−" }, off.abs()) }
            }
            Unit::Count(s) => format!("{}{s}", signed(v, format!("{:.0}", v.abs()))),
            Unit::Suffix(s) => format!("{}{s}", digits(v)),
        }
    }

    /// Read what someone typed: `"1.2k"`, `"-6 db"`, `"250ms"`, `"30 L"`.
    pub fn parse(&self, s: &str) -> Option<f32> {
        let s = s.trim().to_lowercase().replace('−', "-").replace(',', ".");
        if *self == Unit::Db && s.starts_with("-inf") || s.starts_with("-∞") {
            return Some(DB_SILENCE);
        }
        if *self == Unit::Pan && s.starts_with('c') {
            return Some(0.0);
        }
        if *self == Unit::Key && s.starts_with(|c: char| ('a'..='g').contains(&c)) {
            return key(&s);
        }
        let s = s.trim_start_matches(['×', 'x', '+']).trim_start();
        let end = s
            .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .unwrap_or(s.len());
        let v: f32 = s[..end].parse().ok()?;
        let rest = s[end..].trim();
        Some(match self {
            Unit::Percent => v / 100.0,
            Unit::Pan if rest.starts_with('l') => -v / 50.0,
            Unit::Pan => v / 50.0,
            Unit::Seconds if rest.starts_with('s') => v,
            Unit::Seconds => v / 1000.0,
            _ if rest.starts_with('k') => v * 1000.0,
            _ => v,
        })
    }
}

/// `"c4"` → 60, `"f#2"` → 42, `"eb3"` → 51
fn key(s: &str) -> Option<f32> {
    let step = [9, 11, 0, 2, 4, 5, 7][(s.bytes().next()? - b'a') as usize];
    let rest = &s[1..];
    let (shift, rest) = match rest.chars().next() {
        Some(c @ ('#' | '♯')) => (1, &rest[c.len_utf8()..]),
        Some(c @ ('b' | '♭')) => (-1, &rest[c.len_utf8()..]),
        _ => (0, rest),
    };
    let octave: i32 = rest.trim().parse().ok()?;
    let key = (octave + 1) * 12 + step + shift;
    (0..=127).contains(&key).then_some(key as f32)
}

/// `"2.50"` → `"2.5"`, `"3.00"` → `"3"`.
fn trim(s: String) -> String {
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Movement of a value control.
#[derive(Clone, Copy)]
pub(crate) struct Travel {
    /// Pixels of dragging for the whole range.
    pub pixels: f32,
    /// Dragging direction that increases the value.
    pub up: Vec2,
    pub range: ValueRange,
    pub default: Option<f32>,
    pub unit: Unit,
}

#[derive(Default)]
struct Gesture {
    /// Position before rounding to steps and without limits.
    raw: f32,
    wheel_until: f64,
    wheeling: bool,
    began: bool,
}

/// Dragging, wheel, arrow keys and double-click for any value control.
pub(crate) fn adjust(ui: &mut Ui, resp: &Response, value: &mut f32, t: &Travel) -> Edit {
    let fine = if ui.mods().shift { 0.1 } else { 1.0 };
    ui.note_control(resp);
    let steps = ui.arrow_steps(resp);
    let scroll = ui.scroll_on(resp.id).y;
    let precise = ui.scroll_is_precise();
    let now = ui.time();
    let mut edit = Edit::NONE;
    let before = *value;

    if resp.double_clicked
        && let Some(d) = t.default
    {
        *value = t.range.snap(d);
        return if *value == before {
            Edit::NONE
        } else {
            Edit::ONCE
        };
    }
    if steps != 0.0 {
        *value = match t.range.steps() {
            Some(_) => t.range.snap(*value + steps * t.range.step),
            None => t
                .range
                .value(t.range.position(*value) + steps * 0.01 * fine),
        };
        return if *value == before {
            Edit::NONE
        } else {
            Edit::ONCE
        };
    }

    let g = ui.state::<Gesture>(resp.id);
    if resp.pressed {
        g.raw = t.range.position(*value);
        g.began = false;
    }
    if resp.dragging {
        g.raw += resp.drag.dot(t.up) / t.pixels * fine;
        // Coming back from beyond an end should react at once.
        g.raw = g.raw.clamp(0.0, 1.0);
        *value = t.range.value(g.raw);
        edit.changed = *value != before;
        edit.began = edit.changed && !g.began;
        g.began |= edit.changed;
    }
    if resp.released {
        edit.ended = std::mem::take(&mut g.began);
    }

    if scroll != 0.0 {
        if !g.wheeling {
            g.raw = t.range.position(*value);
        }
        // Wheel notches turn up; two fingers push the value (natural
        // scrolling reports that the other way round).
        let d = if precise {
            -scroll / 500.0
        } else {
            scroll / 40.0 * 0.025
        };
        g.raw = (g.raw + d * fine).clamp(0.0, 1.0);
        *value = t.range.value(g.raw);
        edit.changed = *value != before;
        edit.began = !g.wheeling;
        g.wheeling = true;
        g.wheel_until = now + 0.35;
    } else if g.wheeling && now >= g.wheel_until {
        g.wheeling = false;
        edit.ended = true;
    }
    if g.wheeling {
        let rest = (g.wheel_until - now) as f32;
        ui.request_redraw_after(rest.max(0.0));
    }
    edit
}

/// Recent activity: the control should show its value.
pub(crate) fn is_wheeling(ui: &mut Ui, id: Id) -> bool {
    ui.state::<Gesture>(id).wheeling
}

#[derive(Default)]
struct Entry {
    text: Option<String>,
}

/// Typing a number while hovering (or focusing) a control opens a small
/// field in `r`. Returns the finished edit, or `None` while not typing.
pub(crate) fn type_value(
    ui: &mut Ui,
    resp: &Response,
    r: Rect,
    value: &mut f32,
    t: &Travel,
) -> Option<Edit> {
    let field = resp.id.with("entry");
    if ui.state::<Entry>(resp.id).text.is_none() {
        let first = if ui.wants_typing(resp.id) {
            String::new()
        } else {
            if !(resp.hovered || resp.focused) || resp.held {
                return None;
            }
            ui.take_digits(resp.id, t.unit == Unit::Key)?
        };
        ui.state::<Entry>(resp.id).text = Some(first);
        ui.set_focus(field);
    }
    let mut text = ui.state::<Entry>(resp.id).text.take().unwrap_or_default();
    let status = TextField::with_id(field)
        .compact()
        .show(ui, r, &mut text)
        .status;
    match status {
        TextStatus::Cancelled => return Some(Edit::NONE),
        TextStatus::Submitted | TextStatus::Left => {
            let Some(v) = t.unit.parse(&text) else {
                return Some(Edit::NONE);
            };
            *value = t.range.snap(v);
            return Some(Edit::ONCE);
        }
        TextStatus::Editing | TextStatus::Idle => {}
    }
    ui.state::<Entry>(resp.id).text = Some(text);
    Some(Edit::NONE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_invert() {
        for r in [
            ValueRange::linear(-3.0, 9.0),
            ValueRange::log(20.0, 20_000.0),
            ValueRange::power(0.0, 10.0, 3.0),
            ValueRange::FADER,
        ] {
            for i in 0..=20 {
                let t = i as f32 / 20.0;
                assert!((r.position(r.value(t)) - t).abs() < 1e-3, "{r:?} {t}");
            }
        }
        let s = ValueRange::stepped(1.0, 8.0, 1.0);
        assert_eq!(s.steps(), Some(7));
        assert_eq!(s.value(0.5), 5.0);
    }

    #[test]
    fn units_format_and_parse() {
        assert_eq!((Unit::Key.format(42.0), Unit::Key.format(60.25)), ("F♯2".into(), "C4 +25 ct".into()));
        for (s, v) in [("c4", 60.0), ("F#2", 42.0), ("eb3", 51.0), ("g♯-1", 8.0), ("61", 61.0)] {
            assert_eq!(Unit::Key.parse(s), Some(v), "{s}");
        }
        assert_eq!(Unit::Key.parse("h"), None);
        assert_eq!(Unit::Hz.format(1234.0), "1.23 kHz");
        assert_eq!(Unit::Seconds.format(0.25), "250 ms");
        assert_eq!(Unit::Db.format(-6.02), "−6.0 dB");
        assert_eq!(Unit::Db.format(-0.01), "0.0 dB");
        assert_eq!(Unit::Pan.format(-0.6), "30 L");
        assert_eq!(Unit::Hz.parse("1.2k"), Some(1200.0));
        assert_eq!(Unit::Seconds.parse("1.5 s"), Some(1.5));
        assert_eq!(Unit::Seconds.parse("80"), Some(0.08));
        assert_eq!(Unit::Pan.parse("30L"), Some(-0.6));
        assert_eq!(Unit::Percent.parse("45 %"), Some(0.45));
        assert_eq!(Unit::Db.parse("−6"), Some(-6.0));
        assert_eq!(Unit::None.parse("abc"), None);
        for u in [
            Unit::Percent,
            Unit::Db,
            Unit::Hz,
            Unit::Seconds,
            Unit::Semitones,
        ] {
            let v = 0.25;
            assert!((u.parse(&u.format(v)).unwrap() - v).abs() < 0.06, "{u:?}");
        }
    }
}
