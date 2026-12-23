//! Linear value controls: slider, range slider, fader, xy pad, number.

use std::hash::Hash;

use crate::geom::{Rect, rect, vec2};
use crate::gfx::{Align, Paint, Stroke, TextStyle};
use crate::theme::{self, Hue};
use crate::ui::{Cursor, Edit, IdSource, Response, Sense, Tip, Ui};
use crate::widgets::values::{Travel, Unit, ValueRange, adjust, is_wheeling, type_value};

/// A horizontal slider with label and value above the track; with an empty
/// label just the track.
pub struct Slider<'a> {
    id: IdSource,
    label: &'a str,
    range: ValueRange,
    unit: Unit,
    default: Option<f32>,
    hue: Hue,
    modulated: Option<f32>,
    tip: &'a str,
}

impl<'a> Slider<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            id: IdSource::new((label, "slider")),
            label,
            range: ValueRange::UNIT,
            unit: Unit::None,
            default: None,
            hue: theme::NEUTRAL,
            modulated: None,
            tip: "",
        }
    }
    pub fn id(self, id: impl Hash) -> Self {
        Self {
            id: IdSource::new(id),
            ..self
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
    pub fn modulated(self, value: f32) -> Self {
        Self {
            modulated: Some(value),
            ..self
        }
    }
    pub fn tip(self, tip: &'a str) -> Self {
        Self { tip, ..self }
    }

    pub fn show(self, ui: &mut Ui, r: Rect, value: &mut f32) -> Response {
        let id = self.id.resolve(ui);
        let mut resp = ui.interact(
            id,
            r,
            Sense::CLICK | Sense::DRAG_NOW | Sense::SCROLL | Sense::TAB,
        );
        ui.name(self.label, r);
        let mut line = r;
        let labelled = !self.label.is_empty();
        let head = if labelled {
            line.take_top(r.h - 10.0)
        } else {
            Rect::ZERO
        };
        let track = rect(r.x, line.center().y, r.w, 0.0);
        let travel = Travel {
            pixels: r.w.max(40.0),
            up: vec2(1.0, 0.0),
            range: self.range,
            default: self.default,
            unit: self.unit,
        };
        resp.edit = adjust(ui, &resp, value, &travel);
        if resp.hovered || resp.held {
            ui.set_cursor(Cursor::ResizeX);
        }
        let busy = resp.held || is_wheeling(ui, id);
        let hover = ui.animate_bool(id.with("hover"), resp.hovered || busy);
        let entry = if labelled {
            head
        } else {
            r.centered(64.0, 18.0)
        };
        let typing = type_value(ui, &resp, entry, value, &travel);
        resp.edit = resp.edit.or(typing.unwrap_or_default());

        let target = self.range.position(*value);
        if busy {
            ui.set_animation(id.with("t"), target);
        }
        let t = ui.animate(id.with("t"), target);
        let bipolar = self.range.min < 0.0 && self.range.max > 0.0;
        let zero = if bipolar {
            self.range.position(0.0)
        } else {
            0.0
        };
        let x = |t: f32| track.x + track.w * t;
        let y = track.y;
        let hair = ui.p.hair().max(0.75);
        let c = theme::BONE_FAINT.alpha(0.55 + 0.4 * hover);
        ui.p.hline(track.x, track.right(), y, hair, c);
        if bipolar {
            ui.p.vline(x(zero), y - 3.0, y + 3.0, 1.0, theme::BONE_FAINT);
        }
        let base = self.hue.base;
        let s = Stroke::new(2.0, base.alpha(0.7)).to(base);
        ui.p.with_glow(0.5 + 0.3 * hover, |p| {
            p.line(vec2(x(zero), y), vec2(x(t), y), s);
        });
        if let Some(m) = self.modulated {
            let m = vec2(x(self.range.position(m)), y);
            ui.p.line(vec2(x(t), y), m, (2.0, base.alpha(0.35)));
            ui.p.with_glow(1.2, |p| p.circle(m, 1.8, self.hue.bright));
        }
        let h = 9.0 + 2.0 * hover;
        let thumb = Rect::from_center(vec2(x(t), y), 2.5, h);
        ui.p.with_snap(false, |p| p.fill(thumb, 1.25, theme::BONE));
        let text = self.unit.format(*value);
        if labelled && typing.is_none() {
            let c = theme::BONE_DIM.mix(theme::BONE, hover);
            let w =
                ui.p.text_in(head, Align::Right, &text, &theme::number().color(c));
            let room = rect(head.x, head.y, head.w - w - 8.0, head.h);
            ui.p.text_in(room, Align::Left, self.label, &theme::small());
        }
        ui.focus_ring(&resp, r, theme::R_CONTROL);
        if !busy {
            ui.tooltip(&resp, || Tip::new(self.label).value(text).text(self.tip));
        }
        resp
    }
}

/// Two thumbs on one track: key or velocity ranges, loop bounds. Drag
/// between them to move both.
pub struct RangeSlider<'a> {
    label: &'a str,
    range: ValueRange,
    unit: Unit,
    hue: Hue,
}

impl<'a> RangeSlider<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            range: ValueRange::UNIT,
            unit: Unit::None,
            hue: theme::NEUTRAL,
        }
    }
    pub fn range(self, range: ValueRange) -> Self {
        Self { range, ..self }
    }
    pub fn unit(self, unit: Unit) -> Self {
        Self { unit, ..self }
    }
    pub fn hue(self, hue: Hue) -> Self {
        Self { hue, ..self }
    }

    pub fn show(self, ui: &mut Ui, r: Rect, low: &mut f32, high: &mut f32) -> Response {
        #[derive(Default)]
        struct Grab {
            /// -1 low, 1 high, 0 both
            part: i32,
            start: (f32, f32),
            began: bool,
        }
        let id = ui.id((self.label, "range"));
        let mut resp = ui.interact(id, r, Sense::CLICK | Sense::DRAG_NOW);
        ui.name(self.label, r);
        let mut line = r;
        let head = line.take_top(r.h - 10.0);
        let y = line.center().y;
        let (a, b) = (self.range.position(*low), self.range.position(*high));
        let x = |t: f32| r.x + r.w * t;
        let near = if (resp.pointer.x - x(a))
            .abs()
            .min((resp.pointer.x - x(b)).abs())
            < 7.0
            || resp.pointer.x < x(a)
            || resp.pointer.x > x(b)
        {
            if (resp.pointer.x - x(a)).abs() < (resp.pointer.x - x(b)).abs() {
                -1
            } else {
                1
            }
        } else {
            0
        };
        let g = ui.state::<Grab>(id);
        if resp.pressed {
            *g = Grab {
                part: near,
                start: (a, b),
                began: false,
            };
        }
        if resp.dragging {
            let d = resp.drag_total.x / r.w.max(1.0);
            let (s0, s1) = g.start;
            let (na, nb) = match g.part {
                -1 => ((s0 + d).clamp(0.0, s1), s1),
                1 => (s0, (s1 + d).clamp(s0, 1.0)),
                _ => {
                    let d = d.clamp(-s0, 1.0 - s1);
                    (s0 + d, s1 + d)
                }
            };
            let new = (self.range.value(na), self.range.value(nb));
            if new != (*low, *high) {
                (*low, *high) = new;
                resp.edit.changed = true;
                resp.edit.began = !std::mem::replace(&mut g.began, true);
            }
        }
        if resp.released {
            resp.edit.ended = std::mem::take(&mut g.began);
        }
        let part = if resp.held { g.part } else { near };
        let hover = ui.animate_bool(id.with("hover"), resp.hovered || resp.held);
        if resp.hovered || resp.held {
            ui.set_cursor(if part == 0 {
                Cursor::Grab
            } else {
                Cursor::ResizeX
            });
        }
        let (a, b) = (self.range.position(*low), self.range.position(*high));
        let hair = ui.p.hair().max(0.75);
        ui.p.hline(r.x, r.right(), y, hair, theme::BONE_FAINT);
        ui.p.with_glow(0.5 + 0.3 * hover, |p| {
            p.line(vec2(x(a), y), vec2(x(b), y), (2.0, self.hue.base));
        });
        for t in [a, b] {
            let thumb = Rect::from_center(vec2(x(t), y), 2.5, 10.0 + 2.0 * hover);
            ui.p.with_snap(false, |p| p.fill(thumb, 1.25, theme::BONE));
        }
        let text = format!("{} – {}", self.unit.format(*low), self.unit.format(*high));
        let w = ui.p.text_in(head, Align::Right, &text, &theme::number());
        let room = rect(head.x, head.y, head.w - w - 8.0, head.h);
        ui.p.text_in(room, Align::Left, self.label, &theme::small());
        resp
    }
}

/// A mixer's volume fader in decibels, with a scale. The thin light beside
/// the slot reaches up to the cap.
pub struct Fader<'a> {
    id: IdSource,
    label: &'a str,
    hue: Hue,
    scale: bool,
    tip: &'a str,
}

impl<'a> Fader<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            id: IdSource::new((label, "fader")),
            label,
            hue: theme::NEUTRAL,
            scale: true,
            tip: "Volume",
        }
    }
    pub fn id(self, id: impl Hash) -> Self {
        Self {
            id: IdSource::new(id),
            ..self
        }
    }
    pub fn hue(self, hue: Hue) -> Self {
        Self { hue, ..self }
    }
    /// What it does, in one sentence, for the tooltip.
    pub fn tip(self, tip: &'a str) -> Self {
        Self { tip, ..self }
    }
    /// Without dB numbers (for narrow strips).
    pub fn no_scale(self) -> Self {
        Self {
            scale: false,
            ..self
        }
    }
    /// The part of the fader's rectangle that corresponds to its range. A
    /// [`crate::widgets::Meter`] drawn with the same top and height lines up.
    pub fn travel(r: Rect) -> Rect {
        r.inset_xy(0.0, 7.0)
    }

    /// `db` runs over [`ValueRange::FADER`].
    pub fn show(self, ui: &mut Ui, r: Rect, db: &mut f32) -> Response {
        let id = self.id.resolve(ui);
        let range = ValueRange::FADER;
        let track = Self::travel(r);
        let mut resp = ui.interact(
            id,
            r,
            Sense::CLICK | Sense::DRAG_NOW | Sense::SCROLL | Sense::TAB,
        );
        ui.name(self.label, r);
        let travel = Travel {
            pixels: track.h,
            up: vec2(0.0, -1.0),
            range,
            default: Some(0.0),
            unit: Unit::Db,
        };
        resp.edit = adjust(ui, &resp, db, &travel);
        if resp.hovered || resp.held {
            ui.set_cursor(Cursor::ResizeY);
        }
        let busy = resp.held || is_wheeling(ui, id);
        let hover = ui.animate_bool(id.with("hover"), resp.hovered || busy);
        let target = range.position(*db);
        if busy {
            ui.set_animation(id.with("t"), target);
        }
        let t = ui.animate(id.with("t"), target);
        let gutter = if self.scale { 18.0 } else { 0.0 };
        let cx = r.x + gutter + (r.w - gutter) * 0.5;
        if self.scale {
            db_scale(ui, rect(r.x, track.y, gutter - 3.0, track.h), cx - 7.0);
        }
        let slot = rect(cx - 1.0, track.y, 2.0, track.h);
        ui.p.fill(slot, 1.0, theme::BONE_FAINT.alpha(0.45));
        let cap_y = track.bottom() - track.h * t;
        let base = self.hue.base;
        let light = Paint::vertical(base, base.alpha(0.35));
        ui.p.with_snap(false, |p| {
            p.with_glow(0.4 + 0.3 * hover, |p| {
                p.fill(
                    rect(cx - 1.0, cap_y, 2.0, track.bottom() - cap_y),
                    1.0,
                    light,
                );
            });
            let cap = Rect::from_center(vec2(cx, cap_y), 24.0f32.min(r.w - gutter), 13.0);
            let glass = theme::PLATE_HI.mix(theme::BONE_FAINT, 0.35 + 0.25 * hover);
            let edge = theme::BONE_DIM.alpha(0.55 + 0.45 * hover);
            p.plate(cap, theme::R_CONTROL, glass.alpha(0.94), 1.0, edge);
            let mark = cap.centered(cap.w - 7.0, 1.75);
            p.fill(mark, 0.8, theme::BONE);
        });
        let entry = Rect::from_center(vec2(cx, cap_y - 18.0), 56.0, 18.0);
        let typing = type_value(ui, &resp, entry, db, &travel);
        resp.edit = resp.edit.or(typing.unwrap_or_default());
        if busy {
            value_flag(ui, vec2(cx, cap_y - 14.0), &Unit::Db.format(*db));
        } else {
            let text = Unit::Db.format(*db);
            ui.tooltip(&resp, || Tip::new(self.label).value(text).text(self.tip));
        }
        ui.focus_ring(&resp, r, theme::R_CONTROL);
        resp
    }
}

/// Numbers of the fader scale right-aligned in `r`, with ticks up to `x`.
fn db_scale(ui: &mut Ui, r: Rect, x: f32) {
    let style = theme::number()
        .size(theme::T_TINY)
        .color(theme::BONE_DIM.alpha(0.85));
    let range = ValueRange::FADER;
    let mut last = f32::MAX;
    for db in [6.0, 0.0, -6.0, -12.0, -20.0, -30.0, -45.0, -90.0] {
        let y = r.bottom() - r.h * range.position(db);
        // Leave out what would touch the previous number.
        if last - y > -11.0 && last != f32::MAX {
            continue;
        }
        last = y;
        let text = if db <= -90.0 {
            "∞".to_string()
        } else {
            format!("{:.0}", db.abs())
        };
        let row = rect(r.x, y - 6.0, r.w, 12.0);
        let st = if db == 0.0 {
            style.color(theme::BONE)
        } else {
            style
        };
        ui.p.text_in(row, Align::Right, &text, &st);
        let c = if db == 0.0 {
            theme::BONE_DIM
        } else {
            theme::BONE_FAINT.alpha(0.7)
        };
        ui.p.hline(r.right() + 3.0, x, y, ui.p.hair(), c);
    }
}

/// A value next to something being dragged, above everything else.
pub fn value_flag(ui: &mut Ui, bottom_center: crate::Vec2, text: &str) {
    let at = ui.p.to_window().apply(bottom_center);
    ui.overlay(crate::layer::TOOLTIP, |ui| {
        let st = theme::number();
        let w = ui.p.text_width(text, &st) + 14.0;
        let r = rect(at.x - w * 0.5, at.y - 20.0, w, 20.0);
        crate::ui::popup_plate(ui, r);
        ui.p.text_in(r, Align::Center, text, &st);
    });
}

/// Two values on a plane.
pub struct XyPad<'a> {
    id: IdSource,
    labels: (&'a str, &'a str),
    hue: Hue,
    default: Option<(f32, f32)>,
}

impl<'a> XyPad<'a> {
    /// Labels of the horizontal and vertical axis.
    pub fn new(x: &'a str, y: &'a str) -> Self {
        Self {
            id: IdSource::new((x, y, "xy")),
            labels: (x, y),
            hue: theme::NEUTRAL,
            default: None,
        }
    }
    pub fn hue(self, hue: Hue) -> Self {
        Self { hue, ..self }
    }
    pub fn default(self, x: f32, y: f32) -> Self {
        Self {
            default: Some((x, y)),
            ..self
        }
    }

    /// Both values are positions 0..1; y grows upwards.
    pub fn show(self, ui: &mut Ui, r: Rect, x: &mut f32, y: &mut f32) -> Response {
        let id = self.id.resolve(ui);
        let mut resp = ui.interact(id, r, Sense::CLICK | Sense::DRAG_NOW);
        ui.name(self.labels.0, r);
        let area = r.inset(8.0);
        let before = (*x, *y);
        if resp.double_clicked
            && let Some(d) = self.default
        {
            (*x, *y) = d;
        } else if resp.held {
            let fine = ui.mods().shift;
            let q = resp.pointer;
            let to = (
                ((q.x - area.x) / area.w).clamp(0.0, 1.0),
                ((area.bottom() - q.y) / area.h).clamp(0.0, 1.0),
            );
            if fine && resp.dragging {
                *x = (*x + resp.drag.x / area.w * 0.1).clamp(0.0, 1.0);
                *y = (*y - resp.drag.y / area.h * 0.1).clamp(0.0, 1.0);
            } else {
                (*x, *y) = to;
            }
        }
        resp.edit = Edit {
            began: resp.pressed,
            changed: (*x, *y) != before,
            ended: resp.released,
        };
        if resp.hovered || resp.held {
            ui.set_cursor(Cursor::Crosshair);
        }
        let hover = ui.animate_bool(id.with("hover"), resp.hovered || resp.held);
        let hair = ui.p.hair();
        let edge = theme::EDGE.mix(theme::BONE_FAINT, hover);
        ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.6), hair, edge);
        for i in 1..4 {
            let t = i as f32 / 4.0;
            let c = theme::EDGE.alpha(if i == 2 { 0.9 } else { 0.45 });
            ui.p.vline(area.at(t, 0.0).x, r.y + 1.0, r.bottom() - 1.0, hair, c);
            ui.p.hline(r.x + 1.0, r.right() - 1.0, area.at(0.0, t).y, hair, c);
        }
        let ax = ui.animate(id.with("x"), *x);
        let ay = ui.animate(id.with("y"), *y);
        let (ax, ay) = if resp.held { (*x, *y) } else { (ax, ay) };
        let c = area.at(ax, 1.0 - ay);
        let line = self.hue.base.alpha(0.35 + 0.2 * hover);
        let label = theme::engraved().color(theme::BONE_DIM.alpha(0.9));
        ui.p.with_snap(false, |p| {
            p.vline(c.x, r.y + 1.0, r.bottom() - 1.0, hair, line);
            p.hline(r.x + 1.0, r.right() - 1.0, c.y, hair, line);
            p.with_glow(1.0, |p| p.circle(c, 3.5, self.hue.bright));
            p.ring(c, 7.5 + hover, 1.0, self.hue.base.alpha(0.8));
        });
        let foot = rect(r.x + 8.0, r.bottom() - 17.0, r.w - 16.0, 12.0);
        ui.p.text_in(foot, Align::Right, self.labels.0, &label);
        let head = rect(r.x + 8.0, r.y + 5.0, r.w - 16.0, 12.0);
        ui.p.text_in(head, Align::Left, self.labels.1, &label);
        resp
    }
}

/// A number you can drag, scroll, or type into: tempo, bar counts.
pub struct NumberField<'a> {
    id: IdSource,
    label: &'a str,
    range: ValueRange,
    unit: Unit,
    default: Option<f32>,
    style: TextStyle,
    align: Align,
    tip: &'a str,
    pixels: f32,
}

impl<'a> NumberField<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            id: IdSource::new((label, "number")),
            label,
            range: ValueRange::UNIT,
            unit: Unit::None,
            default: None,
            style: theme::number().size(theme::T_BODY),
            align: Align::Center,
            tip: "",
            pixels: 220.0,
        }
    }
    pub fn id(self, id: impl Hash) -> Self {
        Self {
            id: IdSource::new(id),
            ..self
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
    pub fn style(self, style: TextStyle) -> Self {
        Self { style, ..self }
    }
    pub fn align(self, align: Align) -> Self {
        Self { align, ..self }
    }
    pub fn tip(self, tip: &'a str) -> Self {
        Self { tip, ..self }
    }
    /// Pixels of dragging for the whole range (default 220).
    pub fn travel(self, pixels: f32) -> Self {
        Self { pixels, ..self }
    }

    pub fn show(self, ui: &mut Ui, r: Rect, value: &mut f32) -> Response {
        let id = self.id.resolve(ui);
        let mut resp = ui.interact(
            id,
            r,
            Sense::CLICK | Sense::DRAG_NOW | Sense::SCROLL | Sense::TAB,
        );
        ui.name(self.label, r);
        let travel = Travel {
            pixels: self.pixels,
            up: vec2(0.0, -1.0),
            range: self.range,
            default: self.default,
            unit: self.unit,
        };
        resp.edit = adjust(ui, &resp, value, &travel);
        if resp.hovered || resp.held {
            ui.set_cursor(Cursor::ResizeY);
        }
        let hover = ui.animate_bool(id.with("hover"), resp.hovered || resp.held);
        let typing = type_value(ui, &resp, r, value, &travel);
        resp.edit = resp.edit.or(typing.unwrap_or_default());
        if typing.is_none() {
            ui.p.fill(r, theme::R_CONTROL, theme::BONE.alpha(0.06 * hover));
            let text = self.unit.format(*value);
            ui.p.text_in(r.inset_xy(6.0, 0.0), self.align, &text, &self.style);
            if !resp.held {
                ui.tooltip(&resp, || Tip::new(self.label).value(text).text(self.tip));
            }
        }
        ui.focus_ring(&resp, r, theme::R_CONTROL);
        resp
    }
}
