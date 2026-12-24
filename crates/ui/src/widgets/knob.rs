use std::f32::consts::PI;
use std::hash::Hash;

use crate::geom::{Rect, Vec2, rect, vec2};
use crate::gfx::{Align, Stroke};
use crate::theme::{self, Hue};
use crate::ui::{Cursor, IdSource, Response, Sense, Tip, Ui};
use crate::widgets::values::{Travel, Unit, ValueRange, adjust, is_wheeling, type_value};

/// The knob's travel: 270° with the gap at the bottom.
const START: f32 = 0.75 * PI;
const SWEEP: f32 = 1.5 * PI;

/// A rotary control: hairline track, luminous arc, bone pointer.
///
/// Drag up/down (shift = fine), scroll to nudge, double-click for the
/// default, or just type a number while the pointer is on it.
///
/// ```no_run
/// # use innards_ui::*;
/// # use innards_ui::widgets::*;
/// # fn demo(ui: &mut Ui, r: Rect, cutoff: &mut f32, lfo: f32) {
/// let k = Knob::new("Brightness")
///     .range(ValueRange::log(20.0, 20_000.0))
///     .unit(Unit::Hz)
///     .default(1200.0)
///     .hue(theme::track_hue(0))
///     .modulated(lfo)
///     .tip("How bright the tone is: the filter's cutoff frequency.")
///     .show(ui, r, cutoff);
/// if k.edit.began { /* open an undo step */ }
/// if k.edit.changed { /* send to the engine */ }
/// if k.edit.ended { /* close the undo step */ }
/// # }
/// ```
///
/// The dial fills the width of the rectangle, or its height minus
/// [`Knob::LABEL_H`] for the label; 44×60 is a good normal size, 28×44 a
/// small one.
pub struct Knob<'a> {
    id: IdSource,
    label: &'a str,
    range: ValueRange,
    unit: Unit,
    default: Option<f32>,
    hue: Hue,
    bipolar: bool,
    modulated: Option<f32>,
    mod_range: Option<(f32, f32)>,
    waiting: Option<f32>,
    tip: &'a str,
    always_value: bool,
    display: Option<String>,
}

impl<'a> Knob<'a> {
    /// Space below the dial for the label.
    pub const LABEL_H: f32 = 16.0;

    pub fn new(label: &'a str) -> Self {
        Self {
            id: IdSource::new(label),
            label,
            range: ValueRange::UNIT,
            unit: Unit::None,
            default: None,
            hue: theme::NEUTRAL,
            bipolar: false,
            modulated: None,
            mod_range: None,
            waiting: None,
            tip: "",
            always_value: false,
            display: None,
        }
    }
    pub fn id(self, id: impl Hash) -> Self {
        Self {
            id: IdSource::new(id),
            ..self
        }
    }
    /// Ranges with a negative minimum and positive maximum draw the arc
    /// from 0, others from the minimum.
    pub fn range(self, range: ValueRange) -> Self {
        Self {
            bipolar: range.min < 0.0 && range.max > 0.0,
            range,
            ..self
        }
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
    /// Draw the arc from 0 (or not), whatever the range.
    pub fn bipolar(self, bipolar: bool) -> Self {
        Self { bipolar, ..self }
    }
    /// The value as it is right now under modulation, drawn as a ghost arc.
    pub fn modulated(self, value: f32) -> Self {
        Self {
            modulated: Some(value),
            ..self
        }
    }
    /// How far modulation can push the value, drawn as a fine outer arc.
    pub fn mod_range(self, low: f32, high: f32) -> Self {
        Self {
            mod_range: Some((low, high)),
            ..self
        }
    }
    /// Where a hardware knob stands that hasn't met this one yet: a hollow
    /// dot at that value.
    pub fn waiting(self, at: Option<f32>) -> Self {
        Self { waiting: at, ..self }
    }
    /// What it does, in one sentence, for the tooltip.
    pub fn tip(self, tip: &'a str) -> Self {
        Self { tip, ..self }
    }
    /// Show the value instead of the label all the time.
    pub fn show_value(self) -> Self {
        Self {
            always_value: true,
            ..self
        }
    }
    /// Write this instead of the number, e.g. a waveform's name.
    pub fn display(self, text: impl Into<String>) -> Self {
        Self {
            display: Some(text.into()),
            ..self
        }
    }

    pub fn show(self, ui: &mut Ui, r: Rect, value: &mut f32) -> Response {
        let id = self.id.resolve(ui);
        let label_h = if self.label.is_empty() {
            0.0
        } else {
            Self::LABEL_H
        };
        let d = r.w.min(r.h - label_h).max(8.0);
        let dial = rect(r.center().x - d * 0.5, r.y, d, d);
        let sense = Sense::CLICK | Sense::DRAG_NOW | Sense::NUDGE | Sense::TAB;
        let mut resp = ui.interact(id, r, sense);
        ui.name(self.label, dial);
        let travel = Travel {
            pixels: 170.0,
            up: vec2(0.0, -1.0),
            range: self.range,
            default: self.default,
            unit: self.unit,
        };
        resp.edit = adjust(ui, &resp, value, &travel);
        let below = rect(r.x - 6.0, dial.bottom(), r.w + 12.0, Self::LABEL_H);
        let entry = if label_h > 0.0 {
            below
        } else {
            dial.centered(d + 12.0, 18.0)
        };
        let typing = type_value(ui, &resp, entry, value, &travel);
        resp.edit = resp.edit.or(typing.unwrap_or_default());

        let wheeling = is_wheeling(ui, id);
        let busy = resp.held || wheeling;
        if resp.hovered || resp.held {
            ui.set_cursor(Cursor::ResizeY);
        }
        let hover = ui.animate_bool(id.with("hover"), resp.hovered || busy);
        // Dragging must feel attached; jumps are smoothed.
        let target = self.range.position(*value);
        if busy {
            ui.set_animation(id.with("t"), target);
        }
        let t = ui.animate(id.with("t"), target);
        self.dial(ui, dial, t, hover);
        ui.focus_ring(&resp, dial, d * 0.5);

        let text = match &self.display {
            Some(s) => s.clone(),
            None => self.unit.format(*value),
        };
        if typing.is_none() && label_h > 0.0 {
            let active = resp.hovered || busy || self.always_value;
            let shown = ui.animate_bool(id.with("value"), active);
            let line = rect(below.x, below.y + 3.0, below.w, below.h - 3.0);
            ui.p.with_opacity(1.0 - shown, |p| {
                p.text_in(line, Align::Center, self.label, &theme::engraved())
            });
            let st = theme::number().size(theme::T_TINY + 0.5);
            ui.p.with_opacity(shown, |p| p.text_in(line, Align::Center, &text, &st));
        }
        if !busy {
            ui.tooltip(&resp, || Tip::new(self.label).value(text).text(self.tip));
        }
        resp
    }

    fn dial(&self, ui: &mut Ui, r: Rect, t: f32, hover: f32) {
        let c = r.center();
        let big = r.w;
        // Stroke weights grow slower than the dial.
        let w = (0.9 + big / 34.0).clamp(1.5, 4.0);
        let radius = big * 0.5 - w * 0.5 - 1.5;
        let at = |t: f32| START + SWEEP * t.clamp(0.0, 1.0);
        let p = &mut ui.p;

        // The body: just enough glass to hold on to.
        let glass = theme::BONE.alpha(0.030 + 0.035 * hover);
        let rim = theme::BONE.alpha(0.10 + 0.10 * hover);
        p.disc(c, radius - w - 1.5, glass, p.hair(), rim);

        let track = theme::BONE_FAINT.alpha(0.55 + 0.35 * hover);
        p.arc(c, radius, START, START + SWEEP, (p.hair().max(0.75), track));
        self.ticks(p, c, radius, w);

        let zero = if self.bipolar {
            self.range.position(0.0)
        } else {
            0.0
        };
        if let Some((lo, hi)) = self.mod_range {
            let (a, b) = (self.range.position(lo), self.range.position(hi));
            let s = Stroke::new(1.0, self.hue.base.alpha(0.55));
            p.arc(c, radius + w * 0.5 + 1.5, at(a), at(b), s);
        }
        let base = self.hue.base;
        if (t - zero).abs() > 0.002 {
            // Brighter towards the value: light runs to the pointer.
            let s = Stroke::new(w, base.alpha(0.72)).to(base.mix(self.hue.bright, 0.45));
            p.with_glow(0.55 + 0.35 * hover, |p| {
                p.arc(c, radius, at(zero), at(t), s)
            });
        }
        if let Some(m) = self.modulated {
            let m = self.range.position(m);
            p.with_glow(0.5, |p| {
                p.arc(c, radius, at(t), at(m), (w, base.alpha(0.32)));
            });
            let dot = c + Vec2::polar(at(m), radius);
            p.with_glow(1.3, |p| p.circle(dot, w * 0.62, self.hue.bright));
        }
        if let Some(v) = self.waiting {
            let dot = c + Vec2::polar(at(self.range.position(v)), radius);
            p.disc(dot, w * 0.5 + 1.0, theme::PLATE, 1.0, theme::BONE);
        }
        let (from, to) = (radius * 0.36, radius - w * 0.5 - 2.5);
        let dir = |r: f32| c + Vec2::polar(at(t), r);
        let pointer = theme::BONE.mix(crate::Color::WHITE, hover);
        p.line(dir(from), dir(to), ((w * 0.72).max(1.25), pointer));
    }

    /// Marks at the ends, the default, and every step if there are few.
    fn ticks(&self, p: &mut crate::Painter, c: Vec2, radius: f32, w: f32) {
        let mut tick = |t: f32, len: f32, color| {
            let a = START + SWEEP * t;
            let r0 = radius + w * 0.5 + 0.25;
            let (from, to) = (c + Vec2::polar(a, r0), c + Vec2::polar(a, r0 + len));
            p.line(from, to, (1.0, color));
        };
        match self.range.steps() {
            Some(n) if n <= 16 && n > 0 => {
                for i in 0..=n {
                    tick(i as f32 / n as f32, 1.6, theme::BONE_FAINT);
                }
            }
            _ => {
                if self.bipolar {
                    tick(self.range.position(0.0), 2.2, theme::BONE_DIM);
                }
            }
        }
    }
}
