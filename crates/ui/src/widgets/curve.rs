//! Editors for shapes: curves with tension, ADSR envelopes, step bars.

use std::hash::Hash;

use crate::geom::{Rect, Vec2, rect, vec2};
use crate::gfx::{Align, Painter};
use crate::theme::{self, Hue};
use crate::ui::{Cursor, Edit, Id, IdSource, Response, Sense, Tip, Ui};
use crate::widgets::slider::value_flag;
use crate::widgets::values::{Unit, ValueRange};

/// A point of a [`CurveEditor`]; `x` and `y` run over 0..1, y upwards.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CurvePoint {
    pub x: f32,
    pub y: f32,
    /// Bend of the segment after this point: −1..1, 0 = straight.
    pub tension: f32,
}

impl CurvePoint {
    pub const fn new(x: f32, y: f32, tension: f32) -> Self {
        Self { x, y, tension }
    }
}

/// A segment's shape: `t` and the result run over 0..1. Positive tension
/// starts slowly, negative quickly.
pub fn bend(t: f32, tension: f32) -> f32 {
    let k = tension.clamp(-1.0, 1.0) * 6.0;
    if k.abs() < 1e-3 {
        t
    } else {
        ((k * t).exp() - 1.0) / (k.exp() - 1.0)
    }
}

/// The curve's value at `x`.
pub fn curve_value(points: &[CurvePoint], x: f32) -> f32 {
    let i = points.partition_point(|p| p.x <= x);
    match (i.checked_sub(1).map(|i| points[i]), points.get(i)) {
        (Some(a), Some(b)) => {
            let t = (x - a.x) / (b.x - a.x).max(1e-6);
            a.y + (b.y - a.y) * bend(t, a.tension)
        }
        (Some(a), None) => a.y,
        (None, Some(b)) => b.y,
        (None, None) => 0.0,
    }
}

/// Edit a curve: drag points, double-click to add or remove them, drag a
/// line up or down to bend it.
pub struct CurveEditor {
    id: IdSource,
    hue: Hue,
    /// First and last point keep their x.
    fixed_ends: bool,
    grid: (usize, usize),
    playhead: Option<f32>,
}

/// What a drag in the editor moves.
#[derive(Clone, Copy, Default, PartialEq)]
enum Grab {
    #[default]
    Nothing,
    Point(usize),
    Segment(usize, f32),
}

impl CurveEditor {
    pub fn new(id: impl Hash) -> Self {
        Self {
            id: IdSource::new((id, "curve")),
            hue: theme::NEUTRAL,
            fixed_ends: true,
            grid: (4, 4),
            playhead: None,
        }
    }
    pub fn hue(self, hue: Hue) -> Self {
        Self { hue, ..self }
    }
    pub fn free_ends(self) -> Self {
        Self {
            fixed_ends: false,
            ..self
        }
    }
    pub fn grid(self, columns: usize, rows: usize) -> Self {
        Self {
            grid: (columns, rows),
            ..self
        }
    }
    /// Light at the current position, 0..1.
    pub fn playhead(self, x: Option<f32>) -> Self {
        Self {
            playhead: x,
            ..self
        }
    }

    pub fn show(self, ui: &mut Ui, r: Rect, points: &mut Vec<CurvePoint>) -> Response {
        let id = self.id.resolve(ui);
        let mut resp = ui.interact(id, r, Sense::CLICK | Sense::DRAG_NOW);
        frame(ui, &resp, r, self.grid);
        let area = r.inset(7.0);
        let at = |p: &CurvePoint| area.at(p.x, 1.0 - p.y);
        let mut grab = *ui.state::<Grab>(id);
        if !resp.held && !resp.released {
            grab = pick(points, area, resp.pointer);
        }
        let end = |i: usize| i == 0 || i + 1 == points.len();
        if resp.double_clicked {
            match grab {
                Grab::Point(i) if !(self.fixed_ends && end(i)) => {
                    points.remove(i);
                }
                Grab::Point(_) => {}
                _ => {
                    let q = resp.pointer - area.min();
                    let x = (q.x / area.w).clamp(0.0, 1.0);
                    let y = (1.0 - q.y / area.h).clamp(0.0, 1.0);
                    let i = points.partition_point(|p| p.x <= x);
                    points.insert(i, CurvePoint::new(x, y, 0.0));
                }
            }
            resp.edit = Edit::ONCE;
            grab = Grab::Nothing;
        } else if resp.dragging {
            let fine = if ui.mods().shift { 0.2 } else { 1.0 };
            let d = resp.drag * fine;
            match grab {
                Grab::Point(i) if i < points.len() => {
                    let lo = if i > 0 { points[i - 1].x } else { 0.0 };
                    let hi = points.get(i + 1).map_or(1.0, |p| p.x);
                    let fixed = self.fixed_ends && end(i);
                    let p = &mut points[i];
                    if !fixed {
                        p.x = (p.x + d.x / area.w).clamp(lo, hi);
                    }
                    p.y = (p.y - d.y / area.h).clamp(0.0, 1.0);
                    value_flag(
                        ui,
                        at(&points[i]) - vec2(0.0, 6.0),
                        &format!("{:.0} %", points[i].y * 100.0),
                    );
                }
                Grab::Segment(i, _) if i + 1 < points.len() => {
                    // The line follows the pointer whichever way it leans.
                    let rising = points[i + 1].y >= points[i].y;
                    let k = if rising { 1.0 } else { -1.0 };
                    let t = &mut points[i].tension;
                    *t = (*t + k * d.y / area.h * 2.2).clamp(-1.0, 1.0);
                }
                _ => {}
            }
            resp.edit = Edit {
                began: resp.drag_started,
                changed: true,
                ended: false,
            };
        }
        resp.edit.ended |= resp.drag_stopped;
        *ui.state::<Grab>(id) = grab;
        let lit = if resp.hovered || resp.held {
            grab
        } else {
            Grab::Nothing
        };
        if resp.hovered || resp.held {
            ui.set_cursor(match grab {
                Grab::Point(_) => Cursor::Move,
                Grab::Segment(..) => Cursor::ResizeY,
                Grab::Nothing => Cursor::Crosshair,
            });
        }

        let line = polyline(points, area, ui.p.scale());
        draw_curve(&mut ui.p, &line, area.bottom(), self.hue);
        if let Some(x) = self.playhead {
            let y = curve_value(points, x);
            playhead(ui, area, vec2(x, y), self.hue);
        }
        for (i, p) in points.iter().enumerate() {
            handle(ui, id.with(i), at(p), lit == Grab::Point(i), self.hue);
        }
        if let Grab::Segment(i, _) = lit
            && i + 1 < points.len()
        {
            let x = (points[i].x + points[i + 1].x) * 0.5;
            let c = area.at(x, 1.0 - curve_value(points, x));
            ui.p.ring(c, 4.0, 1.0, theme::BONE);
        }
        resp
    }
}

fn pick(points: &[CurvePoint], area: Rect, at: Vec2) -> Grab {
    let pos = |p: &CurvePoint| area.at(p.x, 1.0 - p.y);
    let near = points
        .iter()
        .enumerate()
        .map(|(i, p)| (i, pos(p).distance(at)))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((i, d)) = near
        && d < 9.0
    {
        return Grab::Point(i);
    }
    let x = (at.x - area.x) / area.w;
    let i = points.partition_point(|p| p.x <= x);
    if i == 0 || i >= points.len() {
        return Grab::Nothing;
    }
    let y = area.at(0.0, 1.0 - curve_value(points, x)).y;
    if (y - at.y).abs() < 14.0 {
        Grab::Segment(i - 1, 0.0)
    } else {
        Grab::Nothing
    }
}

/// The curve as points on screen, dense where it bends.
fn polyline(points: &[CurvePoint], area: Rect, scale: f32) -> Vec<Vec2> {
    let at = |x: f32, y: f32| area.at(x, 1.0 - y);
    let mut out = Vec::new();
    if let Some(p) = points.first() {
        out.push(at(0.0, p.y));
    }
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let px = (b.x - a.x) * area.w * scale;
        let n = if a.tension == 0.0 {
            1
        } else {
            (px / 3.0).clamp(12.0, 200.0) as usize
        };
        out.extend((0..=n).map(|i| {
            let t = i as f32 / n as f32;
            at(
                a.x + (b.x - a.x) * t,
                a.y + (b.y - a.y) * bend(t, a.tension),
            )
        }));
    }
    if let Some(p) = points.last() {
        out.push(at(1.0, p.y));
    }
    out
}

/// A luminous line with light falling from it to `base_y`.
pub fn draw_curve(p: &mut Painter, line: &[Vec2], base_y: f32, hue: Hue) {
    p.area(line, base_y, hue.base.alpha(0.26), hue.base.alpha(0.02));
    p.with_glow(0.7, |p| p.polyline(line, (1.75, hue.base)));
}

fn frame(ui: &mut Ui, resp: &Response, r: Rect, grid: (usize, usize)) {
    let hair = ui.p.hair();
    let edge = ui.hover_mix(resp, theme::EDGE, theme::BONE_FAINT);
    ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.6), hair, edge);
    let area = r.inset(7.0);
    let c = theme::EDGE.alpha(0.55);
    for i in 1..grid.0 {
        let x = area.at(i as f32 / grid.0 as f32, 0.0).x;
        ui.p.vline(x, r.y + 1.0, r.bottom() - 1.0, hair, c);
    }
    for i in 1..grid.1 {
        let y = area.at(0.0, i as f32 / grid.1 as f32).y;
        ui.p.hline(r.x + 1.0, r.right() - 1.0, y, hair, c);
    }
}

fn handle(ui: &mut Ui, id: Id, at: Vec2, lit: bool, hue: Hue) {
    let t = ui.animate_bool(id.with("lit"), lit);
    let c = hue.base.mix(crate::Color::WHITE, 0.4 + 0.6 * t);
    ui.p.circle(at, 5.0 + t, theme::FILM);
    ui.p.with_glow(0.5 + 0.6 * t, |p| {
        p.disc(at, 3.5 + t, hue.ink.mix(c, t), 1.5, c);
    });
}

fn playhead(ui: &mut Ui, area: Rect, at: Vec2, hue: Hue) {
    let c = area.at(at.x, 1.0 - at.y);
    ui.p.with_snap(false, |p| {
        p.vline(c.x, area.y, area.bottom(), 1.0, hue.base.alpha(0.3));
        p.with_glow(1.5, |p| p.circle(c, 2.5, hue.bright));
    });
}

/// Attack, decay and release in seconds, sustain 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Adsr {
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
}

/// Edits an [`Adsr`] by its corners.
pub struct AdsrEditor {
    id: IdSource,
    hue: Hue,
    time: ValueRange,
    level: Option<f32>,
}

impl AdsrEditor {
    pub fn new(id: impl Hash) -> Self {
        Self {
            id: IdSource::new((id, "adsr")),
            hue: theme::NEUTRAL,
            time: ValueRange::power(0.001, 10.0, 4.0),
            level: None,
        }
    }
    pub fn hue(self, hue: Hue) -> Self {
        Self { hue, ..self }
    }
    /// Range of all three times.
    pub fn time(self, time: ValueRange) -> Self {
        Self { time, ..self }
    }
    /// The envelope's current output, drawn as a level line of light.
    pub fn level(self, level: Option<f32>) -> Self {
        Self { level, ..self }
    }

    pub fn show(self, ui: &mut Ui, r: Rect, v: &mut Adsr) -> Response {
        let id = self.id.resolve(ui);
        let mut resp = ui.interact(id, r, Sense::CLICK | Sense::DRAG_NOW);
        frame(ui, &resp, r, (4, 2));
        let area = r.inset(7.0);
        // Each time has 30 % of the width, the sustain keeps 10 %.
        let part = area.w * 0.3;
        let corners = |v: &Adsr| {
            let x1 = area.x + part * self.time.position(v.attack).max(0.012);
            let x2 = x1 + part * self.time.position(v.decay).max(0.012);
            let x3 = x2 + area.w * 0.1;
            let x4 = x3 + part * self.time.position(v.release).max(0.012);
            let y = area.bottom() - area.h * v.sustain;
            [
                vec2(x1, area.y),
                vec2(x2, y),
                vec2(x3, y),
                vec2(x4, area.bottom()),
            ]
        };
        let pts = corners(v);
        let grab = *ui.state::<Option<usize>>(id);
        let grab = if resp.held || resp.released {
            grab
        } else {
            let d = |i: &usize| pts[*i].distance(resp.pointer);
            // The sustain's two ends move alike; offer the left one.
            [0usize, 1, 3]
                .into_iter()
                .min_by(|a, b| d(a).total_cmp(&d(b)))
                .filter(|i| d(i) < 26.0)
        };
        *ui.state::<Option<usize>>(id) = grab;
        let before = *v;
        if resp.dragging {
            let fine = if ui.mods().shift { 0.2 } else { 1.0 };
            let d = resp.drag * fine;
            let slide = |t: f32| self.time.value(self.time.position(t) + d.x / part);
            match grab {
                Some(0) => v.attack = slide(v.attack),
                Some(1) => {
                    v.decay = slide(v.decay);
                    v.sustain = (v.sustain - d.y / area.h).clamp(0.0, 1.0);
                }
                Some(3) => v.release = slide(v.release),
                _ => {}
            }
        }
        resp.edit = Edit {
            began: resp.drag_started && grab.is_some(),
            changed: *v != before,
            ended: resp.drag_stopped && grab.is_some(),
        };
        if grab.is_some() && (resp.hovered || resp.held) {
            ui.set_cursor(if grab == Some(1) {
                Cursor::Move
            } else {
                Cursor::ResizeX
            });
        }
        let pts = corners(v);
        let start = vec2(area.x, area.bottom());
        // Attack is straight-ish, decay and release fall exponentially.
        let mut line = vec![start];
        let mut from = start;
        for (to, bow) in [
            (pts[0], -0.25),
            (pts[1], -0.55),
            (pts[2], 0.0),
            (pts[3], -0.55),
        ] {
            let n = 24;
            line.extend((1..=n).map(|i| {
                let t = i as f32 / n as f32;
                vec2(
                    from.x + (to.x - from.x) * t,
                    from.y + (to.y - from.y) * bend(t, bow),
                )
            }));
            from = to;
        }
        draw_curve(&mut ui.p, &line, area.bottom(), self.hue);
        if let Some(l) = self.level.filter(|l| *l > 0.001) {
            let y = area.bottom() - area.h * l.clamp(0.0, 1.0);
            ui.p.with_snap(false, |p| {
                p.with_glow(1.0, |p| {
                    p.hline(r.x + 1.0, r.x + 5.0, y, 2.0, self.hue.bright)
                });
            });
        }
        let active = resp.hovered || resp.held;
        for i in [0, 1, 3] {
            handle(ui, id.with(i), pts[i], active && grab == Some(i), self.hue);
        }
        let s = |t: f32| Unit::Seconds.format(t);
        if let (true, Some(i)) = (active, grab) {
            let (name, text) = match i {
                0 => ("Attack", s(v.attack)),
                1 => (
                    "Decay",
                    format!("{}  ·  {:.0} %", s(v.decay), v.sustain * 100.0),
                ),
                _ => ("Release", s(v.release)),
            };
            if resp.held {
                value_flag(
                    ui,
                    vec2(pts[i].x, pts[i].y.max(r.y + 8.0) - 6.0),
                    &format!("{name}  {text}"),
                );
            }
        }
        resp
    }
}

/// A row of bars drawn with the mouse: step sequencers, harmonics,
/// velocities.
pub struct StepBars {
    id: IdSource,
    hue: Hue,
    bipolar: bool,
    /// Steps per group, set off by a wider gap.
    group: usize,
    current: Option<usize>,
}

impl StepBars {
    pub fn new(id: impl Hash) -> Self {
        Self {
            id: IdSource::new((id, "steps")),
            hue: theme::NEUTRAL,
            bipolar: false,
            group: 4,
            current: None,
        }
    }
    pub fn hue(self, hue: Hue) -> Self {
        Self { hue, ..self }
    }
    /// Values −1..1 around a middle line instead of 0..1.
    pub fn bipolar(self) -> Self {
        Self {
            bipolar: true,
            ..self
        }
    }
    pub fn group(self, group: usize) -> Self {
        Self { group, ..self }
    }
    /// The step that is sounding.
    pub fn current(self, current: Option<usize>) -> Self {
        Self { current, ..self }
    }

    /// Double-click clears a step.
    pub fn show(self, ui: &mut Ui, r: Rect, values: &mut [f32]) -> Response {
        let id = self.id.resolve(ui);
        let mut resp = ui.interact(id, r, Sense::CLICK | Sense::DRAG_NOW);
        let hair = ui.p.hair();
        let edge = ui.hover_mix(&resp, theme::EDGE, theme::BONE_FAINT);
        ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.6), hair, edge);
        let area = r.inset(4.0);
        let n = values.len().max(1);
        let groups = (n - 1).checked_div(self.group).unwrap_or(0);
        const WIDE: f32 = 4.0;
        let w = (area.w - WIDE * groups as f32) / n as f32;
        let x = |i: usize| {
            let g = i.checked_div(self.group).unwrap_or(0);
            area.x + w * i as f32 + WIDE * g as f32
        };
        let index = |px: f32| (0..n).rev().find(|i| px >= x(*i)).unwrap_or(0);
        let low = if self.bipolar { -1.0 } else { 0.0 };
        let value_at = |py: f32| {
            let t = 1.0 - (py - area.y) / area.h;
            (low + (1.0 - low) * t).clamp(low, 1.0)
        };
        let before: Vec<f32> = if resp.held {
            values.to_vec()
        } else {
            Vec::new()
        };
        if resp.double_clicked {
            values[index(resp.pointer.x)] = 0.0;
            resp.edit = Edit::ONCE;
        } else if resp.held && !values.is_empty() {
            // Fill every step the pointer crossed since the last frame.
            let (to, from) = (resp.pointer, resp.pointer - resp.drag);
            let (a, b) = (index(from.x), index(to.x));
            for (i, v) in values
                .iter_mut()
                .enumerate()
                .take(a.max(b) + 1)
                .skip(a.min(b))
            {
                let t = if a == b {
                    1.0
                } else {
                    (i as f32 - a as f32) / (b as f32 - a as f32)
                };
                *v = value_at(from.y + (to.y - from.y) * t);
                // Easy to hit silence and the middle.
                if v.abs() < 0.03 {
                    *v = 0.0;
                }
            }
            resp.edit = Edit {
                began: resp.pressed,
                changed: before != values,
                ended: false,
            };
        }
        resp.edit.ended |= resp.released;
        let over = (resp.hovered || resp.held).then(|| index(resp.pointer.x));
        if resp.hovered || resp.held {
            ui.set_cursor(Cursor::Crosshair);
        }
        let zero = area.bottom() - area.h * (0.0 - low) / (1.0 - low);
        for (i, v) in values.iter().enumerate() {
            let col = rect(x(i) + 1.0, area.y, w - 2.0, area.h);
            let now = self.current == Some(i);
            let ground = if now {
                0.10
            } else if over == Some(i) {
                0.07
            } else {
                0.035
            };
            ui.p.fill(col, 1.5, theme::BONE.alpha(ground));
            let y = area.bottom() - area.h * (v - low) / (1.0 - low);
            if *v != 0.0 {
                let bar = Rect::from_points(vec2(col.x, y), vec2(col.right(), zero));
                let fill = self.hue.base.alpha(if now { 0.75 } else { 0.38 });
                ui.p.fill(bar, 1.5, fill);
            }
            let tip = rect(col.x, y - 1.0, col.w, 2.0);
            let c = if now { self.hue.bright } else { self.hue.base };
            let c = if *v == 0.0 { theme::BONE_FAINT } else { c };
            let glow = if *v == 0.0 {
                0.0
            } else if now {
                1.3
            } else {
                0.45
            };
            ui.p.with_glow(glow, |p| p.fill(tip, 1.0, c));
        }
        if let Some(i) = over {
            let v = values.get(i).copied().unwrap_or(0.0);
            ui.tooltip(&resp, || {
                Tip::new(format!("Step {}", i + 1)).value(Unit::Percent.format(v))
            });
        }
        resp
    }
}

/// Numbers `1 … n` under [`StepBars`] or anything else in `n` columns.
pub fn step_numbers(ui: &mut Ui, r: Rect, n: usize) {
    for i in 0..n {
        let st = theme::number().size(theme::T_TINY).color(theme::BONE_DIM);
        ui.p.text_in(r.col(i, n, 0.0), Align::Center, &format!("{}", i + 1), &st);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_pass_through_their_points() {
        let pts = [
            CurvePoint::new(0.0, 0.0, 0.7),
            CurvePoint::new(0.4, 1.0, -0.5),
            CurvePoint::new(1.0, 0.25, 0.0),
        ];
        for p in &pts {
            assert!((curve_value(&pts, p.x) - p.y).abs() < 1e-5);
        }
        assert!(curve_value(&pts, 0.2) < 0.2, "slow start");
        assert!((bend(0.5, 0.0) - 0.5).abs() < 1e-6);
        assert!((bend(1.0, 0.9) - 1.0).abs() < 1e-6);
    }
}
