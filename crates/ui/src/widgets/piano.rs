use std::hash::Hash;

use crate::geom::{Rect, rect};
use crate::gfx::{Align, Painter, Radii};
use crate::theme::{self, Hue};
use crate::ui::{IdSource, Response, Sense, Ui};
use crate::widgets::scroll::Axis;

/// Whether a MIDI note is a black key.
pub fn is_black(note: u8) -> bool {
    matches!(note % 12, 1 | 3 | 6 | 8 | 10)
}

/// `60` → `"C4"`, as everywhere in the studio.
pub fn note_name(note: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B",
    ];
    format!("{}{}", NAMES[note as usize % 12], note as i32 / 12 - 1)
}

/// A key played with the mouse or a finger.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyPlay {
    /// Note and velocity 0..1 (harder towards the front of the key).
    On(u8, f32),
    Off(u8),
}

pub struct PianoResponse {
    pub response: Response,
    /// What to send to the instrument, in order.
    pub played: Vec<KeyPlay>,
    pub hovered: Option<u8>,
}

/// A keyboard to play with the mouse that shows what is sounding.
///
/// [`Piano::show`] draws it horizontally; [`Piano::show_vertical`] beside a
/// piano roll, with equal rows and its zoom.
pub struct Piano<'a> {
    id: IdSource,
    hue: Hue,
    held: &'a [(u8, f32)],
    range: (u8, u8),
}

impl<'a> Piano<'a> {
    pub fn new(id: impl Hash) -> Self {
        Self {
            id: IdSource::new((id, "piano")),
            hue: theme::NEUTRAL,
            held: &[],
            range: (36, 96),
        }
    }
    pub fn hue(self, hue: Hue) -> Self {
        Self { hue, ..self }
    }
    /// Sounding notes with their level or velocity 0..1.
    pub fn held(self, held: &'a [(u8, f32)]) -> Self {
        Self { held, ..self }
    }
    /// First and last note; both should be white keys.
    pub fn range(self, low: u8, high: u8) -> Self {
        Self {
            range: (low, high.max(low)),
            ..self
        }
    }

    pub fn show(self, ui: &mut Ui, r: Rect) -> PianoResponse {
        let (lo, hi) = self.range;
        let whites = (lo..=hi).filter(|n| !is_black(*n)).count().max(1);
        let w = r.w / whites as f32;
        let mut keys = Vec::with_capacity((hi - lo + 1) as usize);
        let mut x = r.x;
        for n in lo..=hi {
            if is_black(n) {
                // Off-centre like on the real thing.
                let shift = match n % 12 {
                    1 | 6 => -0.12,
                    3 | 10 => 0.12,
                    _ => 0.0,
                };
                let bw = w * 0.6;
                keys.push((n, rect(x - bw * 0.5 + shift * w, r.y, bw, r.h * 0.62)));
            } else {
                keys.push((n, rect(x, r.y, w, r.h)));
                x += w;
            }
        }
        let hit = move |p: crate::Vec2, r: Rect| (p.y - r.y) / r.h;
        self.run(ui, r, keys, hit, |p, note, k, lit, hover, hue| {
            horizontal_key(p, note, k, lit, hover, hue);
        })
    }

    /// Rows of equal height: `axis` maps the note number (row of note n =
    /// n … n + 1) to pixels from the *bottom* of `r`.
    pub fn show_vertical(self, ui: &mut Ui, r: Rect, axis: &Axis) -> PianoResponse {
        let first = axis.at(0.0).floor().clamp(0.0, 127.0) as u8;
        let last = axis.at(r.h).ceil().clamp(0.0, 127.0) as u8;
        let keys = (first..=last)
            .map(|n| {
                let (a, b) = (axis.px(n as f64), axis.px(n as f64 + 1.0));
                let w = if is_black(n) { r.w * 0.62 } else { r.w };
                (n, rect(r.x, r.bottom() - b, w, b - a))
            })
            .collect();
        ui.clip(r, 0.0, |ui| {
            let hit = |p: crate::Vec2, r: Rect| (p.x - r.x) / r.w;
            self.run(ui, r, keys, hit, vertical_key)
        })
    }

    fn run(
        self,
        ui: &mut Ui,
        r: Rect,
        keys: Vec<(u8, Rect)>,
        depth: impl Fn(crate::Vec2, Rect) -> f32,
        draw: impl Fn(&mut Painter, u8, Rect, f32, bool, Hue),
    ) -> PianoResponse {
        let id = self.id.resolve(ui);
        let response = ui.interact(id, r, Sense::CLICK | Sense::DRAG_NOW | Sense::FINGERS);
        let at = response.pointer;
        // Black keys lie on top.
        let find = |at: crate::Vec2| {
            let over = |black: bool| keys.iter().find(|(n, k)| is_black(*n) == black && k.contains(at)).copied();
            over(true).or(over(false))
        };
        let inside = r.contains(at) && (response.hovered || response.held);
        let hovered = if inside { find(at) } else { None };
        // The mouse and every finger hold one key each.
        let mouse = hovered.filter(|_| response.held).map(|k| (k, at));
        let fingers = ui.fingers_on(id);
        let want = fingers.iter().filter_map(|f| Some((find(f.1)?, f.1))).chain(mouse);
        let mut played = Vec::new();
        let mut down = std::mem::take(ui.state::<Vec<u8>>(id));
        let mut held = Vec::new();
        for ((n, k), at) in want {
            if held.contains(&n) {
                continue;
            }
            if !down.contains(&n) {
                let v = 0.3 + 0.7 * depth(at, k).clamp(0.0, 1.0);
                played.push(KeyPlay::On(n, v));
            }
            held.push(n);
        }
        down.retain(|n| !held.contains(n));
        // Keys that are left go first, as when one finger slides on.
        played.splice(0..0, down.into_iter().map(KeyPlay::Off));
        *ui.state::<Vec<u8>>(id) = held;
        for black in [false, true] {
            for (n, k) in keys.iter().filter(|(n, _)| is_black(*n) == black) {
                let level = self.held.iter().find(|h| h.0 == *n).map_or(0.0, |h| h.1);
                let hover = hovered.is_some_and(|h| h.0 == *n);
                draw(&mut ui.p, *n, *k, level, hover, self.hue);
            }
        }
        PianoResponse {
            response,
            played,
            hovered: hovered.map(|h| h.0),
        }
    }
}

fn horizontal_key(p: &mut Painter, note: u8, r: Rect, lit: f32, hover: bool, hue: Hue) {
    let black = is_black(note);
    let k = r.inset_xy(0.5, 0.0);
    let round = Radii::bottom(2.5);
    let (fill, edge) = if black {
        (theme::FILM, theme::BONE_FAINT.alpha(0.8))
    } else {
        (theme::BONE.alpha(0.12), theme::BONE_FAINT.alpha(0.55))
    };
    let fill = if hover {
        fill.mix(theme::BONE.alpha(0.25), 0.5)
    } else {
        fill
    };
    p.plate(k, round, fill, p.hair(), edge);
    if lit > 0.0 {
        let l = lit.clamp(0.0, 1.0).sqrt();
        let top = hue.base.alpha(0.25 + 0.3 * l);
        let front = hue.base.mix(hue.bright, l).alpha(0.65 + 0.35 * l);
        let k = k.inset(p.hair());
        p.fill(k, round, crate::Paint::vertical(top, front));
        // The light comes from the front edge, away from the lettering.
        let lip = rect(k.x + 1.0, k.bottom() - 2.5, k.w - 2.0, 2.5);
        p.with_glow(0.7 + 1.1 * l, |p| {
            p.fill(lip, Radii::bottom(2.0), hue.bright)
        });
    }
    if note.is_multiple_of(12) && r.w >= 13.0 {
        let c = if lit > 0.0 { hue.ink } else { theme::BONE_DIM };
        let st = theme::number().size(theme::T_TINY).color(c);
        let foot = rect(r.x, r.bottom() - 16.0, r.w, 12.0);
        p.text_in(foot, Align::Center, &note_name(note), &st);
    }
}

fn vertical_key(p: &mut Painter, note: u8, r: Rect, lit: f32, hover: bool, hue: Hue) {
    let black = is_black(note);
    let fill = if black {
        theme::FILM
    } else {
        theme::BONE.alpha(0.12)
    };
    let fill = if hover {
        fill.mix(theme::BONE.alpha(0.3), 0.5)
    } else {
        fill
    };
    if black {
        // The row behind a black key belongs to the whites.
        let row = rect(r.x, r.y, r.w / 0.62, r.h);
        p.fill(row, 0.0, theme::BONE.alpha(0.12));
        p.hline(r.right(), row.right(), r.center().y, p.hair(), theme::FILM);
        p.fill(r, Radii::right(2.0), theme::FILM);
    }
    p.fill(
        r,
        if black {
            Radii::right(2.0)
        } else {
            Radii::default()
        },
        fill,
    );
    if lit > 0.0 {
        let l = lit.clamp(0.0, 1.0).sqrt();
        p.with_glow(0.4 * l, |p| {
            p.fill(r, Radii::right(2.0), hue.base.alpha(0.35 + 0.6 * l));
        });
    }
    // Only E|F and B|C have no black key between them.
    if matches!(note % 12, 0 | 5) {
        p.hline(r.x, r.right(), r.bottom(), p.hair(), theme::FILM);
    }
    if note.is_multiple_of(12) && r.h >= 9.0 {
        let c = if lit > 0.3 { hue.ink } else { theme::BONE };
        let st = theme::number().size(theme::T_TINY).color(c);
        p.text_in(r.inset_xy(5.0, 0.0), Align::Right, &note_name(note), &st);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(note_name(60), "C4");
        assert_eq!(note_name(61), "C♯4");
        assert_eq!(note_name(0), "C-1");
        assert!(is_black(61) && !is_black(64));
    }
}
