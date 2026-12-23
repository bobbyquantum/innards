//! A tiny knob without a label, for rows of values and sockets.

use std::f32::consts::PI;
use std::hash::Hash;

use crate::geom::{Rect, Vec2, vec2};
use crate::gfx::Stroke;
use crate::theme::{self, Hue, NEUTRAL};
use crate::ui::{Cursor, Edit, IdSource, Response, Sense, Ui};
use crate::widgets::values::{Travel, Unit, ValueRange, adjust, is_wheeling, type_value};

/// Behaves like a [`crate::widgets::Knob`], but draws only a small arc (or
/// nothing), and can be grabbed anywhere in a bigger area such as a row with
/// its name and value. The caller writes those and the tooltip.
pub struct Dial {
    id: IdSource,
    range: ValueRange,
    unit: Unit,
    default: Option<f32>,
    hue: Hue,
}

impl Dial {
    pub fn new(id: impl Hash) -> Self {
        Self {
            id: IdSource::new(id),
            range: ValueRange::UNIT,
            unit: Unit::None,
            default: None,
            hue: NEUTRAL,
        }
    }
    pub fn range(self, range: ValueRange) -> Self {
        Self { range, ..self }
    }
    pub fn unit(self, unit: Unit) -> Self {
        Self { unit, ..self }
    }
    pub fn default(self, default: f32) -> Self {
        Self {
            default: Some(default),
            ..self
        }
    }
    pub fn hue(self, hue: Hue) -> Self {
        Self { hue, ..self }
    }

    /// `area` can be grabbed, `dial` is where the arc goes (empty: none),
    /// and a number is typed into `entry`. The flag tells whether one is
    /// being typed right now.
    pub fn show(
        self,
        ui: &mut Ui,
        area: Rect,
        dial: Rect,
        entry: Rect,
        value: &mut f32,
    ) -> (Response, bool) {
        let id = self.id.resolve(ui);
        // No SCROLL: these sit on canvases that scroll.
        let mut resp = ui.interact(id, area, Sense::CLICK | Sense::DRAG_NOW);
        let travel = Travel {
            pixels: 170.0,
            up: vec2(0.0, -1.0),
            range: self.range,
            default: self.default,
            unit: self.unit,
        };
        resp.edit = adjust(ui, &resp, value, &travel);
        let typing = type_value(ui, &resp, entry, value, &travel);
        resp.edit = resp.edit.or(typing.unwrap_or(Edit::NONE));
        if resp.hovered || resp.held {
            ui.set_cursor(Cursor::ResizeY);
        }
        if !dial.is_empty() {
            let busy = resp.hovered || resp.held || is_wheeling(ui, id);
            let hover = ui.animate_bool(id.with("hover"), busy);
            self.draw(ui, dial, self.range.position(*value), hover);
        }
        (resp, typing.is_some())
    }

    fn draw(&self, ui: &mut Ui, r: Rect, t: f32, hover: f32) {
        let (c, w) = (r.center(), (r.w / 9.0).max(1.25));
        let radius = r.w * 0.5 - w * 0.5;
        let start = PI * 0.75;
        let at = |t: f32| start + PI * 1.5 * t;
        let p = &mut ui.p;
        let track = theme::BONE_FAINT.alpha(0.55 + 0.45 * hover);
        p.arc(c, radius, at(0.0), at(1.0), (w * 0.7, track));
        let zero = if self.range.min < 0.0 && self.range.max > 0.0 {
            self.range.position(0.0)
        } else {
            0.0
        };
        if (t - zero).abs() > 0.004 {
            let s = Stroke::new(w, self.hue.base.alpha(0.8 + 0.2 * hover));
            p.with_glow(0.3 + 0.5 * hover, |p| p.arc(c, radius, at(zero), at(t), s));
        }
        let tip = |k: f32| c + Vec2::polar(at(t), radius * k);
        let hand = theme::BONE_DIM.mix(theme::BONE, hover);
        p.line(tip(0.15), tip(0.8), (w * 0.8, hand));
    }
}
