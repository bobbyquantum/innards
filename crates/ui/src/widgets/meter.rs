use std::hash::Hash;

use crate::color::Color;
use crate::geom::{Rect, rect};
use crate::gfx::Paint;
use crate::theme::{self, Hue};
use crate::ui::{IdSource, Response, Sense, Tip, Ui};
use crate::widgets::values::{DB_SILENCE, Unit, ValueRange};

/// Level of one channel, linear (1 = 0 dB).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Level {
    /// Highest absolute sample since the last frame.
    pub peak: f32,
    pub rms: f32,
}

/// Linear level → dB, never below [`DB_SILENCE`].
pub fn to_db(v: f32) -> f32 {
    if v > 0.0 {
        (20.0 * v.log10()).max(DB_SILENCE)
    } else {
        DB_SILENCE
    }
}

/// dB per second a peak falls.
const FALL: f32 = 26.0;
const HOLD_SECONDS: f32 = 1.2;

#[derive(Clone, Copy)]
struct Channel {
    peak: f32,
    rms: f32,
    hold: f32,
    held_for: f32,
    clipped: bool,
}

impl Default for Channel {
    fn default() -> Self {
        Self {
            peak: DB_SILENCE,
            rms: DB_SILENCE,
            hold: DB_SILENCE,
            held_for: 0.0,
            clipped: false,
        }
    }
}

impl Channel {
    fn update(&mut self, l: Level, dt: f32) {
        let l = Level {
            peak: if l.peak.is_finite() { l.peak } else { 0.0 },
            rms: if l.rms.is_finite() { l.rms } else { 0.0 },
        };
        let peak = to_db(l.peak);
        self.peak = peak.max(self.peak - FALL * dt).max(DB_SILENCE);
        let k = 1.0 - (-dt / 0.06).exp();
        self.rms += (to_db(l.rms) - self.rms) * k;
        if DB_SILENCE + 0.5 > self.rms {
            self.rms = DB_SILENCE;
        }
        self.held_for += dt;
        if peak >= self.hold {
            (self.hold, self.held_for) = (peak, 0.0);
        } else if self.held_for > HOLD_SECONDS {
            self.hold = (self.hold - FALL * 1.5 * dt).max(self.peak);
        }
        self.clipped |= l.peak > 1.0;
    }
    fn moving(&self) -> bool {
        self.hold > DB_SILENCE || self.rms > DB_SILENCE
    }
}

/// A level meter: RMS as a column of light, peak above it, a held tick, and
/// a lamp that stays on after clipping until clicked. It has the scale of
/// [`crate::widgets::Fader`].
///
/// Give it fresh levels every frame; it does the ballistics and asks for
/// redraws while it moves.
pub struct Meter {
    id: IdSource,
    hue: Hue,
    graded: bool,
    horizontal: bool,
}

impl Meter {
    pub fn new(id: impl Hash) -> Self {
        Self {
            id: IdSource::new((id, "meter")),
            hue: theme::NEUTRAL,
            graded: false,
            horizontal: false,
        }
    }
    pub fn hue(self, hue: Hue) -> Self {
        Self { hue, ..self }
    }
    /// Colour by level (green, amber, red) instead of a hue: for the master.
    pub fn graded(self) -> Self {
        Self {
            graded: true,
            ..self
        }
    }
    pub fn horizontal(self) -> Self {
        Self {
            horizontal: true,
            ..self
        }
    }

    /// One bar per channel, side by side. The click resets the clip lamp.
    pub fn show(self, ui: &mut Ui, r: Rect, channels: &[Level]) -> Response {
        let id = self.id.resolve(ui);
        let resp = ui.interact(id, r, Sense::CLICK);
        let dt = ui.dt();
        let mut state = std::mem::take(ui.state::<Vec<Channel>>(id));
        state.resize(channels.len(), Channel::default());
        let mut moving = false;
        for (s, l) in state.iter_mut().zip(channels) {
            s.update(*l, dt);
            if resp.clicked {
                s.clipped = false;
                s.hold = s.peak;
            }
            moving |= s.moving();
        }
        if moving {
            ui.request_redraw();
        }
        for (i, s) in state.iter().enumerate() {
            let bar = if self.horizontal {
                r.row(i, state.len(), 2.0)
            } else {
                r.col(i, state.len(), 2.0)
            };
            self.bar(ui, bar, s);
        }
        let top = state.iter().fold(DB_SILENCE, |m, s| m.max(s.hold));
        *ui.state::<Vec<Channel>>(id) = state;
        ui.tooltip(&resp, || Tip::new("Peak").value(Unit::Db.format(top)));
        resp
    }

    fn bar(&self, ui: &mut Ui, r: Rect, s: &Channel) {
        const LAMP: f32 = 3.0;
        let range = ValueRange::FADER;
        let along = |a: f32, b: f32| {
            if self.horizontal {
                rect(r.x + r.w * a, r.y, r.w * (b - a), r.h)
            } else {
                rect(r.x, r.bottom() - r.h * b, r.w, r.h * (b - a))
            }
        };
        let p = &mut ui.p;
        p.fill(r, 1.0, theme::BONE.alpha(0.055));
        let paint = |from: Color, to: Color| {
            if self.horizontal {
                Paint::horizontal(from, to)
            } else {
                Paint::vertical(to, from)
            }
        };
        let (rms, peak) = (range.position(s.rms), range.position(s.peak));
        let zones: &[(f32, f32, Color, Color)] = &if self.graded {
            let (a, b) = (range.position(-9.0), range.position(0.0));
            [
                (0.0, a, theme::OK.alpha(0.75), theme::OK),
                (a, b, theme::OK, theme::WARN),
                (b, 1.0, theme::HOT, theme::HOT),
            ]
        } else {
            let (h, n) = (self.hue, Color::TRANSPARENT);
            [
                (0.0, 1.0, h.base.alpha(0.7), h.bright),
                (1.0, 1.0, n, n),
                (1.0, 1.0, n, n),
            ]
        };
        for &(a, b, c0, c1) in zones {
            if rms > a && b > a {
                // The gradient belongs to the scale, not to the level.
                let part = along(a, rms.min(b));
                p.with_glow(0.55, |p| {
                    p.with_clip(part, 0.0, |p| p.fill(along(a, b), 0.0, paint(c0, c1)));
                });
            }
            if peak > a.max(rms) && b > a {
                let part = along(a.max(rms), peak.min(b));
                p.with_clip(part, 0.0, |p| {
                    p.fill(along(a, b), 0.0, paint(c0.alpha(0.38), c1.alpha(0.38)));
                });
            }
        }
        if s.hold > DB_SILENCE {
            let h = range.position(s.hold);
            let len = if self.horizontal { r.w } else { r.h };
            let c = if s.hold > 0.0 {
                theme::HOT
            } else {
                theme::BONE
            };
            p.fill(along((h - 1.25 / len).max(0.0), h), 0.0, c.alpha(0.9));
        }
        if s.clipped {
            let lamp = if self.horizontal {
                rect(r.right() - LAMP, r.y, LAMP, r.h)
            } else {
                rect(r.x, r.y, r.w, LAMP)
            };
            p.with_glow(0.9, |p| p.fill(lamp, 1.0, theme::HOT));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peak_falls_hold_stays_clip_latches() {
        let mut c = Channel::default();
        c.update(
            Level {
                peak: 1.2,
                rms: 0.7,
            },
            0.016,
        );
        assert!(c.clipped && c.peak > 1.5);
        for _ in 0..30 {
            c.update(Level::default(), 0.016);
        }
        assert!(c.peak < -8.0 && c.hold > 1.5 && c.clipped);
        for _ in 0..600 {
            c.update(Level::default(), 0.016);
        }
        assert!(!c.moving());
        c.update(
            Level {
                peak: f32::NAN,
                rms: f32::NAN,
            },
            0.016,
        );
        assert!(c.peak.is_finite() && c.rms.is_finite());
    }
}
