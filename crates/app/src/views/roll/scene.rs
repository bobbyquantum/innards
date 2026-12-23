//! What is being edited, and where it lies on the screen.
//!
//! Time runs in ticks of the clip's content: the clip shows the window
//! `offset .. offset + len` of it, and a looped clip repeats the first
//! `loop_len` ticks. The grid shows this time unrolled.

use std::ops::RangeInclusive;
use std::sync::Arc;

use innards_song::{Clip, Key, Note, PPQ, Project, Tick, Track, note_name};
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::Axis;
use innards_ui::{Rect, Vec2, rect};

use super::sounds::Sound;

/// One clip as it is in this frame.
pub struct Scene {
    pub id: u64,
    pub track: Arc<Track>,
    pub clip: Arc<Clip>,
    pub notes: Arc<Vec<Note>>,
    pub hue: Hue,
    pub key: Key,
    pub bar: Tick,
    pub beat: Tick,
}

impl Scene {
    pub fn of(p: &Project, id: u64) -> Option<Self> {
        let (track, clip) = p.clip(id)?;
        let notes = clip.notes()?.clone();
        Some(Self {
            id,
            hue: theme::hue(track.hue),
            track: track.clone(),
            clip: clip.clone(),
            notes,
            key: p.key,
            bar: p.bar(),
            beat: 4 * PPQ / p.signature.1.max(1) as Tick,
        })
    }

    /// Content time + this = song time.
    pub fn base(&self) -> Tick {
        self.clip.start - self.clip.offset
    }
    /// The part of the content that the clip plays.
    pub fn window(&self) -> (Tick, Tick) {
        (self.clip.offset, self.clip.offset + self.clip.len)
    }
    pub fn period(&self) -> Option<Tick> {
        self.clip.loop_len.filter(|l| *l > 0)
    }
    /// Time in a repeat → the time of the original.
    pub fn fold(&self, t: Tick) -> Tick {
        self.period().map_or(t, |p| t.rem_euclid(p))
    }
    /// Where new notes end at the latest to be heard whole.
    pub fn room(&self) -> Tick {
        self.period().unwrap_or(Tick::MAX)
    }
    /// How far the repeats overlapping `from..to` are moved from the original.
    pub fn repeats(&self, from: Tick, to: Tick) -> impl Iterator<Item = Tick> + use<> {
        let (a, b) = self.window();
        let p = self.period().unwrap_or(Tick::MAX / 4);
        let (from, to) = (from.max(a), to.min(b));
        let first = from.div_euclid(p).max(1);
        (first..).map(move |k| k * p).take_while(move |s| *s < to)
    }
    /// Whether the original of this note is heard at least once.
    pub fn is_heard(&self, n: &Note) -> bool {
        let (a, b) = self.window();
        match self.period() {
            Some(p) => n.start < p,
            None => n.start >= a && n.start < b,
        }
    }
    /// Where the interesting part is: the loop, or the clip.
    pub fn focus(&self) -> (Tick, Tick) {
        let (a, b) = self.window();
        match self.period() {
            Some(p) if a < p => (a, b.min(p)),
            _ => (a, b),
        }
    }
    /// The key that sounds for a written one.
    pub fn sounding(&self, key: u8) -> u8 {
        (key as i32 + self.clip.transpose as i32).clamp(0, 127) as u8
    }
    /// The instrument sings words.
    pub fn sings(&self) -> bool {
        self.track.instrument.as_ref().is_some_and(|d| matches!(d.patch.meta.category.as_str(), "voice" | "vocal"))
            || self.notes.iter().any(|n| !n.lyric.is_empty())
    }
}

/// What the rows of the grid stand for, from the bottom up.
#[derive(Clone)]
pub enum Rows {
    /// Named as in the key of the song.
    Keys(Key),
    Sounds(Arc<Vec<Sound>>),
}

impl Rows {
    pub fn count(&self) -> usize {
        match self {
            Rows::Keys(_) => 128,
            Rows::Sounds(s) => s.len(),
        }
    }
    pub fn key(&self, row: i32) -> Option<u8> {
        let row = usize::try_from(row).ok()?;
        match self {
            Rows::Keys(_) => (row < 128).then_some(row as u8),
            Rows::Sounds(s) => s.get(row).map(|s| s.key),
        }
    }
    pub fn row(&self, key: u8) -> Option<i32> {
        match self {
            Rows::Keys(_) => Some(key as i32),
            Rows::Sounds(s) => s.iter().position(|s| s.key == key).map(|i| i as i32),
        }
    }
    pub fn name(&self, key: u8) -> String {
        match self {
            Rows::Keys(k) => k.note_name(key),
            Rows::Sounds(s) => s.iter().find(|s| s.key == key).map_or_else(|| note_name(key), |s| s.name.clone()),
        }
    }
    pub fn drums(&self) -> bool {
        matches!(self, Rows::Sounds(_))
    }
}

/// Places things on the grid.
#[derive(Clone)]
pub struct Geo {
    pub grid: Rect,
    /// Ticks from the left edge.
    pub x: Axis,
    /// Rows from the bottom edge.
    pub y: Axis,
    pub rows: Rows,
    /// Width of a drum hit.
    pub cell: Tick,
    /// How much further than a mouse the pointer reaches: more for fingers.
    pub slack: f32,
}

impl Geo {
    pub fn px(&self, t: Tick) -> f32 {
        self.grid.x + self.x.px(t as f64)
    }
    pub fn tick(&self, x: f32) -> Tick {
        self.x.at(x - self.grid.x).round() as Tick
    }
    pub fn row_h(&self) -> f32 {
        self.y.scale as f32
    }
    /// Top of a row.
    pub fn row_y(&self, row: i32) -> f32 {
        self.grid.bottom() - self.y.px(row as f64 + 1.0)
    }
    pub fn row_at(&self, y: f32) -> i32 {
        self.y.at(self.grid.bottom() - y).floor() as i32
    }
    pub fn key_at(&self, y: f32) -> Option<u8> {
        self.rows.key(self.row_at(y))
    }
    pub fn visible_rows(&self) -> RangeInclusive<i32> {
        let last = self.rows.count() as i32 - 1;
        self.row_at(self.grid.bottom() - 0.5).max(0)..=self.row_at(self.grid.y + 0.5).min(last)
    }
    /// First and last tick on screen.
    pub fn visible(&self) -> (Tick, Tick) {
        (self.tick(self.grid.x) - 1, self.tick(self.grid.right()) + 1)
    }

    /// Where a note is drawn, `shift` ticks later. `None` without a row.
    pub fn note(&self, n: &Note, shift: Tick) -> Option<Rect> {
        let row = self.rows.row(n.key)?;
        let x = self.px(n.start + shift);
        let h = self.row_h();
        let gap = if h > 12.0 { 1.0 } else { 0.5 };
        let w = if self.rows.drums() {
            (self.cell as f64 * self.x.scale) as f32 - 2.0
        } else {
            (n.len as f64 * self.x.scale) as f32 - 0.75
        };
        let r = rect(x, self.row_y(row) + gap, w.max(3.0), h - 2.0 * gap);
        Some(if self.rows.drums() { rect(r.x + 1.0, r.y + 1.0, r.w, r.h - 2.0) } else { r })
    }
}

/// Ends of a note to pull, or its middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Start,
    Body,
    End,
}

/// A note under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub note: usize,
    /// Which repeat was hit, as its distance from the original.
    pub shift: Tick,
    pub part: Part,
}

impl Geo {
    /// The topmost note at `p`; `first` are drawn above the others.
    pub fn hit(&self, s: &Scene, first: &crate::notes::Pick, p: Vec2) -> Option<Hit> {
        let key = self.key_at(p.y)?;
        let on = |i: usize, shift: Tick| -> Option<Hit> {
            let r = self.note(&s.notes[i], shift)?;
            // Short notes are still easy to grab.
            let mine = first.contains(&i) && shift == 0;
            let reach = ((9.0 + self.slack - r.w) * 0.5).max(if mine { self.slack } else { 0.0 });
            let grown = r.inset_xy(-reach, -1.0);
            if !grown.contains(p) {
                return None;
            }
            // Fingers find the ends only of what is chosen, which shows them.
            let ends = !self.rows.drums() && (self.slack == 0.0 || mine);
            let grip = if ends { (r.w * 0.28).min(7.0 + self.slack * 0.5) } else { 0.0 };
            let part = match p.x {
                x if ends && x > r.right() - grip => Part::End,
                x if ends && x < r.x + grip * 0.7 => Part::Start,
                _ => Part::Body,
            };
            Some(Hit { note: i, shift, part })
        };
        let same = |i: &usize| s.notes.get(*i).is_some_and(|n| n.key == key);
        let real = first.iter().copied().filter(same).find_map(|i| on(i, 0));
        let real = real.or_else(|| (0..s.notes.len()).rev().filter(same).find_map(|i| on(i, 0)));
        real.or_else(|| {
            let p = s.period()?;
            let (a, b) = self.visible();
            s.repeats(a - p, b)
                .find_map(|shift| (0..s.notes.len()).rev().filter(same).filter(|i| s.is_heard(&s.notes[*i])).find_map(|i| on(i, shift)))
        })
    }
}

/// `3.2.4`: bar, beat and sixteenth of a song position; ticks if it's off.
pub fn position(t: Tick, bar: Tick, beat: Tick) -> String {
    let (b, r) = (t.div_euclid(bar), t.rem_euclid(bar));
    let (q, r) = (r / beat, r % beat);
    let (s, r) = (r / (PPQ / 4), r % (PPQ / 4));
    let mut out = format!("{}.{}.{}", b + 1, q + 1, s + 1);
    if r != 0 {
        out.push_str(&format!(" +{r}"));
    }
    out
}

/// The inverse of [`position`]; later parts may be missing.
pub fn parse_position(s: &str, bar: Tick, beat: Tick) -> Option<Tick> {
    let (main, more) = s.split_once('+').unwrap_or((s, "0"));
    let mut parts = main.split(['.', ' ', ':']).filter(|p| !p.is_empty()).map(|p| p.parse::<Tick>());
    let mut next = || parts.next().unwrap_or(Ok(1)).ok();
    let (b, q, x) = (next()?, next()?, next()?);
    Some((b - 1) * bar + (q - 1) * beat + (x - 1) * (PPQ / 4) + more.trim().parse::<Tick>().ok()?)
}

/// Note lengths by name, whole notes down to 64ths, dotted and triplets.
const LENGTHS: [(&str, Tick); 17] = [
    ("1/1", 4 * PPQ),
    ("1/2.", 3 * PPQ),
    ("1/2", 2 * PPQ),
    ("1/2T", 4 * PPQ / 3),
    ("1/4.", 3 * PPQ / 2),
    ("1/4", PPQ),
    ("1/4T", 2 * PPQ / 3),
    ("1/8.", 3 * PPQ / 4),
    ("1/8", PPQ / 2),
    ("1/8T", PPQ / 3),
    ("1/16.", 3 * PPQ / 8),
    ("1/16", PPQ / 4),
    ("1/16T", PPQ / 6),
    ("1/32", PPQ / 8),
    ("1/32T", PPQ / 12),
    ("1/64", PPQ / 16),
    ("1/64T", PPQ / 24),
];

/// `1/8.` where there is a name, otherwise in beats.
pub fn length(t: Tick) -> String {
    match LENGTHS.iter().find(|l| l.1 == t) {
        Some(l) => l.0.into(),
        None => {
            let s = format!("{:.2}", t as f64 / PPQ as f64);
            format!("{} beats", s.trim_end_matches('0').trim_end_matches('.'))
        }
    }
}

/// The length of a clip or loop: in bars where it is even.
pub fn span(t: Tick, bar: Tick) -> String {
    match t / bar.max(1) {
        1 if t == bar => "1 bar".into(),
        n if n > 0 && t % bar == 0 => format!("{n} bars"),
        _ => length(t),
    }
}

pub fn parse_length(s: &str) -> Option<Tick> {
    let s = s.trim();
    if let Some(l) = LENGTHS.iter().find(|l| l.0.eq_ignore_ascii_case(s)) {
        return Some(l.1);
    }
    let number = s.trim_end_matches(|c: char| c.is_alphabetic() || c == ' ');
    if let Some((a, b)) = number.split_once('/') {
        let (a, b): (f64, f64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
        return (b > 0.0).then(|| (a / b * 4.0 * PPQ as f64).round() as Tick).filter(|t| *t > 0);
    }
    let beats: f64 = number.replace(',', ".").parse().ok()?;
    (beats > 0.0).then(|| (beats * PPQ as f64).round() as Tick)
}

/// `F#3`, `eb`, `61`; without an octave the one nearest to `near`.
pub fn parse_key(s: &str, near: u8) -> Option<u8> {
    let s = s.trim().to_lowercase().replace('♯', "#").replace('♭', "b");
    if let Ok(n) = s.parse::<u8>() {
        return (n < 128).then_some(n);
    }
    let mut c = s.chars();
    let pc = match c.next()? {
        'c' => 0,
        'd' => 2,
        'e' => 4,
        'f' => 5,
        'g' => 7,
        'a' => 9,
        'b' | 'h' => 11,
        _ => return None,
    };
    let rest = c.as_str();
    let (shift, rest) = match rest.chars().next() {
        Some('#') => (1, &rest[1..]),
        Some('b') => (-1, &rest[1..]),
        _ => (0, rest),
    };
    let k = match rest.trim() {
        "" => {
            let up = (pc + shift - near as i32).rem_euclid(12);
            near as i32 + if up > 6 { up - 12 } else { up }
        }
        o => (o.parse::<i32>().ok()? + 1) * 12 + pc + shift,
    };
    u8::try_from(k).ok().filter(|k| *k < 128)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_and_lengths_read_back() {
        let (bar, beat) = (4 * PPQ, PPQ);
        for t in [0, 960, 3840 + 240, 12345] {
            assert_eq!(parse_position(&position(t, bar, beat), bar, beat), Some(t));
        }
        assert_eq!(position(3840 + 960 + 240, bar, beat), "2.2.2");
        assert_eq!(parse_position("3", bar, beat), Some(2 * bar));
        assert_eq!(parse_position("x", bar, beat), None);
        for l in LENGTHS {
            assert_eq!(parse_length(&length(l.1)), Some(l.1));
        }
        assert_eq!(parse_length("3/16"), Some(720));
        assert_eq!(parse_length(&length(1200)), Some(1200));
        assert_eq!(parse_length(&length(8 * PPQ)), Some(8 * PPQ));
        assert_eq!(parse_length("0"), None);
        assert_eq!((span(3840, 3840), span(7680, 3840), span(480, 3840)), ("1 bar".into(), "2 bars".into(), "1/8".into()));
    }

    #[test]
    fn keys_read_back() {
        for k in 0..128 {
            assert_eq!(parse_key(&note_name(k), 60), Some(k));
        }
        assert_eq!(parse_key("a", 60), Some(57));
        assert_eq!(parse_key("f#", 60), Some(66));
        assert_eq!(parse_key("200", 60), None);
        assert_eq!(parse_key("", 60), None);
    }
}
