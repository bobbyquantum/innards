//! Automation: curves in the track's hue. The arrangement shows them under
//! their track, the note editor under the notes; drawing, editing and choosing
//! a control are the same in both.

pub mod blocks;
mod edit;
mod knob;
mod picker;

use std::collections::{BTreeMap, BTreeSet};

use innards_engine::{Hand, NodeKind, ParamSpec, Patch, Prim, Unit};
use innards_song::score::{bend, gain_spec, hand_spec, pan_spec};
use innards_song::{Device, Lane, PPQ, Point, Project, Target, Tick, Track, proper_name};
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::{Axis, Menu, value_flag};
use innards_ui::{Rect, Stroke, Ui, Vec2, rect, vec2};

pub use edit::{LaneAct, PointEdit, Press, Seat, act, delete, rows, settle};
use edit::sort_points;
pub use knob::{knob_act, knob_rows, mark, moved, note, offer, shown};
pub use picker::Picker;

/// The horizontal axis on screen. The axis itself counts quarter notes.
#[derive(Clone, Copy, Debug)]
pub struct Time {
    pub x: f32,
    pub w: f32,
    pub axis: Axis,
    /// How much further than a mouse the pointer reaches: more for fingers.
    pub slack: f32,
}

impl Time {
    pub fn px(&self, t: Tick) -> f32 {
        self.pxf(t as f64)
    }
    pub fn pxf(&self, t: f64) -> f32 {
        self.x + self.axis.px(t / PPQ as f64)
    }
    pub fn tick(&self, x: f32) -> f64 {
        self.axis.at(x - self.x) * PPQ as f64
    }
    /// Width of a stretch of time.
    pub fn width(&self, t: Tick) -> f32 {
        (t as f64 * self.scale()) as f32
    }
    /// Pixels per tick.
    pub fn scale(&self) -> f64 {
        self.axis.scale / PPQ as f64
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    /// First and last visible tick.
    pub fn visible(&self) -> (f64, f64) {
        (self.tick(self.x), self.tick(self.right()))
    }
    pub fn sees(&self, a: Tick, b: Tick) -> bool {
        self.px(b) >= self.x && self.px(a) <= self.right()
    }
}

/// Points chosen for moving together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    pub track: u64,
    pub lane: usize,
    pub ticks: BTreeSet<Tick>,
}

/// What of a curve is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grab {
    Point(usize),
    /// The line after this point.
    Segment(usize),
    /// The line before the first or after the last point.
    Rest,
    /// Upper or lower edge of the chosen points.
    Edge { top: bool },
    Nothing,
}

fn find_spec<'a>(p: &'a Patch, name: &str) -> Option<&'a ParamSpec> {
    p.nodes.iter().find_map(|n| match &n.kind {
        NodeKind::Prim(Prim::Param(s)) if s.name == name => Some(s),
        NodeKind::Sub(c) => find_spec(c, name),
        _ => None,
    })
}

/// Range and unit of what a lane moves; `None` if it is gone.
pub fn spec(t: &Track, target: &Target) -> Option<ParamSpec> {
    let db = |s: ParamSpec| ParamSpec { unit: Unit::Db, ..s };
    match target {
        Target::Gain => Some(db(gain_spec())),
        Target::Pan => Some(pan_spec()),
        Target::Send(i) => t.sends.get(*i).map(|_| db(gain_spec())),
        Target::Wheel => Some(hand_spec(Hand::Wheel)),
        Target::Bend => Some(hand_spec(Hand::Bend)),
        Target::Pressure => Some(hand_spec(Hand::Pressure)),
        Target::Param { device, name } => find_spec(&device_of(t, *device)?.patch, name).cloned(),
    }
}

fn device_of(t: &Track, id: u64) -> Option<&Device> {
    t.devices().find(|d| d.id == id)
}

/// The lanes that move the most, at most `n`: as numbers, in order. Going on
/// and off counts for less than a knob that travels.
pub fn liveliest(t: &Track, n: usize) -> Vec<usize> {
    let mut all: Vec<(f32, usize)> = Vec::new();
    for (i, l) in t.automation.iter().enumerate().filter(|(_, l)| !l.off) {
        let Some(spec) = spec(t, &l.target) else { continue };
        let way: f32 = l.points.windows(2).map(|w| (spec.to_unit(w[1].value) - spec.to_unit(w[0].value)).abs()).sum();
        let switch = l.points.iter().all(|q| holds(q, &spec));
        let way = if switch { way * 0.25 } else { way };
        if way > 0.03 {
            all.push((way, i));
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<usize> = all.into_iter().take(n).map(|a| a.1).collect();
    out.sort();
    out
}

/// What a lane is called: (knob, where it is).
pub fn target_name(p: &Project, t: &Track, target: &Target) -> (String, String) {
    match target {
        Target::Gain => ("Volume".into(), String::new()),
        Target::Pan => ("Pan".into(), String::new()),
        Target::Wheel => ("Mod wheel".into(), String::new()),
        Target::Bend => ("Pitch bend".into(), String::new()),
        Target::Pressure => ("Pressure".into(), String::new()),
        Target::Send(i) => {
            let to = t.sends.get(*i).and_then(|s| p.track(s.to));
            (format!("To {}", to.map_or("nowhere", |t| &t.name)), "Send".into())
        }
        Target::Param { device, name } => {
            (proper_name(name), device_of(t, *device).map_or("Missing device".into(), |d| d.name.clone()))
        }
    }
}

/// Where the fader or knob stands without automation.
pub fn resting(t: &Track, target: &Target, spec: &ParamSpec) -> f32 {
    match target {
        Target::Gain => t.strip.gain_db,
        Target::Pan => t.strip.pan,
        Target::Wheel | Target::Bend | Target::Pressure => 0.0,
        Target::Send(i) => t.sends.get(*i).map_or(0.0, |s| s.gain_db),
        Target::Param { device, name } => {
            device_of(t, *device).and_then(|d| d.params.get(name).copied()).unwrap_or(spec.default)
        }
    }
}

pub fn format(target: &Target, spec: &ParamSpec, value: f32) -> String {
    match target {
        Target::Pan => innards_ui::widgets::Unit::Pan.format(value),
        Target::Gain | Target::Send(_) => innards_ui::widgets::Unit::Db.format(value),
        _ => spec.format(value),
    }
}

/// Position 0..1 of the curve at a time, as the engine plays it.
pub fn position(points: &[Point], spec: &ParamSpec, tick: f64) -> Option<f32> {
    let i = points.partition_point(|q| q.tick as f64 <= tick);
    let unit = |q: &Point| spec.to_unit(q.value);
    let (Some(a), Some(b)) = (i.checked_sub(1).and_then(|i| points.get(i)), points.get(i)) else {
        return points.get(i.saturating_sub(1)).map(unit);
    };
    if holds(a, spec) {
        return Some(unit(a));
    }
    let t = ((tick - a.tick as f64) / (b.tick - a.tick).max(1) as f64) as f32;
    Some(unit(a) + (unit(b) - unit(a)) * bend(t, a.bend))
}

fn holds(q: &Point, spec: &ParamSpec) -> bool {
    use innards_engine::Curve;
    q.hold || matches!(spec.curve, Curve::Steps | Curve::Switch)
}

/// The part of a lane that values are drawn in, below the headers of blocks.
pub fn area(r: Rect) -> Rect {
    let top = blocks::HEADER + 5.0;
    rect(r.x, r.y + top, r.w, (r.h - top - 7.0).max(1.0))
}

pub fn y_of(area: Rect, unit: f32) -> f32 {
    area.bottom() - area.h * unit
}
pub fn unit_at(area: Rect, y: f32) -> f32 {
    ((area.bottom() - y) / area.h.max(1.0)).clamp(0.0, 1.0)
}

/// Bends are aimed at notes: whole semitones, unless asked for `free` ones.
pub fn whole(target: &Target, spec: &ParamSpec, unit: f32, free: bool) -> f32 {
    if *target != Target::Bend || free {
        return unit;
    }
    spec.to_unit(spec.from_unit(unit.clamp(0.0, 1.0)).round())
}

/// Lowest and highest chosen value and the time they span.
fn chosen_box(l: &Lane, spec: &ParamSpec, chosen: &BTreeSet<Tick>) -> Option<(f32, f32, Tick, Tick)> {
    let held: Vec<&Point> = l.points.iter().filter(|q| chosen.contains(&q.tick)).collect();
    if held.len() < 2 {
        return None;
    }
    let units = held.iter().map(|q| spec.to_unit(q.value));
    let (lo, hi) = units.fold((1.0f32, 0.0f32), |(a, b), u| (a.min(u), b.max(u)));
    Some((lo, hi, held[0].tick, held[held.len() - 1].tick))
}

pub fn pick(l: &Lane, spec: &ParamSpec, rest: f32, time: &Time, r: Rect, at: Vec2, chosen: Option<&BTreeSet<Tick>>) -> Grab {
    let a = area(r);
    let pos = |q: &Point| vec2(time.px(q.tick), y_of(a, spec.to_unit(q.value)));
    let reach = 9.0 + time.slack;
    let i = l.points.partition_point(|q| time.px(q.tick) < at.x - reach);
    let near = l.points[i..].iter().take_while(|q| time.px(q.tick) <= at.x + reach).enumerate();
    let near = near.map(|(k, q)| (i + k, pos(q).distance(at))).min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((i, _)) = near.filter(|n| n.1 < reach) {
        return Grab::Point(i);
    }
    if let Some((lo, hi, from, to)) = chosen.and_then(|c| chosen_box(l, spec, c))
        && at.x >= time.px(from) - 4.0
        && at.x <= time.px(to) + 4.0
    {
        let (top, bottom) = box_edges(a, lo, hi);
        let reach = 4.0 + time.slack * 0.5;
        if (at.y - top).abs() < reach {
            return Grab::Edge { top: true };
        }
        if (at.y - bottom).abs() < reach {
            return Grab::Edge { top: false };
        }
    }
    let tick = time.tick(at.x);
    let unit = position(&l.points, spec, tick).unwrap_or_else(|| spec.to_unit(rest));
    if (y_of(a, unit) - at.y).abs() > 8.0 {
        return Grab::Nothing;
    }
    let i = l.points.partition_point(|q| q.tick as f64 <= tick);
    if i == 0 || i >= l.points.len() { Grab::Rest } else { Grab::Segment(i - 1) }
}

fn box_edges(a: Rect, lo: f32, hi: f32) -> (f32, f32) {
    ((y_of(a, hi) - 8.0).max(a.y - 5.0), (y_of(a, lo) + 8.0).min(a.bottom() + 5.0))
}

/// The gesture that starts when `chosen` points are dragged by an edge.
pub fn scale_from(l: &Lane, spec: &ParamSpec, chosen: &BTreeSet<Tick>, top: bool) -> Option<PointEdit> {
    let (lo, hi, ..) = chosen_box(l, spec, chosen)?;
    let (pivot, edge) = if top { (lo, hi) } else { (hi, lo) };
    // All equal: stretch from the end of the range instead.
    let pivot = if (hi - lo) < 1e-3 { if top { 0.0 } else { 1.0 } } else { pivot };
    Some(PointEdit::Scale { held: indices(l, chosen), pivot, edge, by: 1.0 })
}

pub fn indices(l: &Lane, chosen: &BTreeSet<Tick>) -> Vec<usize> {
    let of = l.points.iter().enumerate().filter(|(_, q)| chosen.contains(&q.tick));
    of.map(|(i, _)| i).collect()
}

/// Change the points of a lane.
pub fn apply(p: &mut Project, track: u64, lane: usize, edit: &PointEdit) {
    let Some(t) = p.track_mut(track) else { return };
    let Some(target) = t.automation.get(lane).map(|l| l.target.clone()) else { return };
    let Some(spec) = self::spec(t, &target) else { return };
    let rest = spec.to_unit(resting(t, &target, &spec));
    let l = &mut t.automation[lane];
    let moved = |q: &Point, by: f32| spec.from_unit(spec.to_unit(q.value) + by);
    match edit {
        PointEdit::Move { held, by, .. } => {
            let mut lifted = Vec::new();
            for &i in held.iter().rev() {
                if i >= l.points.len() {
                    continue;
                }
                let mut q = l.points.remove(i);
                if by.1 != 0.0 {
                    q.value = moved(&q, by.1);
                }
                q.tick = (q.tick + by.0).max(0);
                lifted.push(q);
            }
            // Points pass over others; what they land on gives way.
            l.points.extend(lifted.into_iter().rev());
            sort_points(&mut l.points);
        }
        PointEdit::Add { tick, unit } => {
            let hand = matches!(target, Target::Bend | Target::Wheel | Target::Pressure);
            if hand && l.points.is_empty() && (unit - rest).abs() > ALIKE {
                // A first point alone is the value of the whole song. A fader
                // can be meant that way, a bent note never is.
                let sides = [tick - PPQ, tick + PPQ].map(|t| t.max(0));
                l.points.extend(sides.iter().filter(|t| *t != tick).map(|t| plain(*t, spec.from_unit(rest))));
            }
            l.points.push(Point { tick: *tick, value: spec.from_unit(*unit), bend: 0.0, hold: false });
            sort_points(&mut l.points);
        }
        PointEdit::Bend { index, bend, .. } => {
            if let Some(q) = l.points.get_mut(*index) {
                (q.bend, q.hold) = (*bend, false);
            }
        }
        PointEdit::Free { drawn, .. } => {
            draw_into(l, &spec, rest, drawn, false);
        }
        PointEdit::Scale { held, pivot, by, .. } => {
            for (_, q) in l.points.iter_mut().enumerate().filter(|(i, _)| held.contains(i)) {
                q.value = spec.from_unit(pivot + (spec.to_unit(q.value) - pivot) * by);
            }
        }
        PointEdit::Delete { held } => {
            let mut i = 0;
            l.points.retain(|_| (!held.contains(&i), i += 1).0);
        }
        PointEdit::Choose { .. } => {}
    }
}

/// Put a line drawn or played by hand into a lane, in place of what was
/// there. Around it the curve stays as it was; if it is `lasting`, its end
/// holds where nothing followed. `rest` is the knob's position without a lane.
pub fn draw_into(l: &mut Lane, spec: &ParamSpec, rest: f32, drawn: &BTreeMap<Tick, f32>, lasting: bool) {
    let (Some((&a, _)), Some((&b, _))) = (drawn.first_key_value(), drawn.last_key_value()) else { return };
    let ends = lasting && l.points.last().is_none_or(|q| q.tick <= b);
    let mut around = around(&mut l.points, spec, rest, drawn);
    around.retain(|q| !ends || q.tick <= b);
    l.points.retain(|q| q.tick < a || q.tick > b);
    l.points.extend(around);
    let line: Vec<(Tick, f32)> = drawn.iter().map(|(t, v)| (*t, *v)).collect();
    l.points.extend(simplify(&line).into_iter().map(|(tick, u)| plain(tick, spec.from_unit(u))));
    sort_points(&mut l.points);
}

/// Knob positions this close are the same.
const ALIKE: f32 = 0.01;

fn plain(tick: Tick, value: f32) -> Point {
    Point { tick, value, bend: 0.0, hold: false }
}

/// Points that keep what is before and after a drawing as it was: a curve
/// holds its first and last value, and leads from each point to the next.
fn around(points: &mut Vec<Point>, spec: &ParamSpec, rest: f32, drawn: &BTreeMap<Tick, f32>) -> Vec<Point> {
    let (Some((&a, &from)), Some((&b, &to))) = (drawn.first_key_value(), drawn.last_key_value()) else { return vec![] };
    let has = |points: &[Point], t: Tick| points.iter().any(|q| q.tick == t);
    // A drawing that goes on where another one ended joins it.
    let close = PPQ / 4;
    let (mut before, mut after) = (a > 0, true);
    if let Some(i) = points.iter().rposition(|q| q.tick < a).filter(|i| a - points[*i].tick <= close)
        && has(points, points[i].tick - 1)
    {
        points.remove(i);
        before = false;
    }
    if let Some(i) = points.iter().position(|q| q.tick > b).filter(|i| points[*i].tick - b <= close)
        && has(points, points[i].tick + 1)
    {
        points.remove(i);
        after = false;
    }
    let was = |t: Tick| position(points, spec, t as f64).unwrap_or(rest);
    let lead = |t: Tick| points.iter().rev().find(|q| q.tick <= t);
    let mut out = Vec::new();
    let (t, u) = (a - 1, was(a - 1));
    if before && (u - from).abs() > ALIKE && !has(points, t) && !lead(t).is_some_and(|q| holds(q, spec)) {
        out.push(plain(t, spec.from_unit(u)));
    }
    let (t, u) = (b + 1, was(b + 1));
    if after && (u - to).abs() > ALIKE && !has(points, t) {
        let (bend, hold) = lead(t).map_or((0.0, false), |q| (q.bend, q.hold));
        out.push(Point { bend, hold, ..plain(t, spec.from_unit(u)) });
    }
    out
}

/// Leave out points that lie on the line between their neighbours.
fn simplify(line: &[(Tick, f32)]) -> Vec<(Tick, f32)> {
    let [first, .., last] = line else { return line.to_vec() };
    let across = |q: &(Tick, f32)| {
        let t = (q.0 - first.0) as f32 / (last.0 - first.0).max(1) as f32;
        (q.1 - (first.1 + (last.1 - first.1) * t)).abs()
    };
    let far = line.iter().enumerate().map(|(i, q)| (i, across(q))).max_by(|a, b| a.1.total_cmp(&b.1));
    match far {
        Some((i, d)) if d > 0.012 && i > 0 && i + 1 < line.len() => {
            let mut left = simplify(&line[..=i]);
            left.pop();
            left.extend(simplify(&line[i..]));
            left
        }
        _ => vec![*first, *last],
    }
}

/// How a lane is to be shown.
pub struct Look<'a> {
    pub hue: Hue,
    pub time: Time,
    /// Song position, if it is playing.
    pub playing: Option<f64>,
    pub hover: Option<Grab>,
    pub chosen: Option<&'a BTreeSet<Tick>>,
    /// Knob position being drawn by hand or moved, for the readout.
    pub flag: Option<(Tick, f32)>,
    /// Time swept to choose points.
    pub sweep: Option<(f64, f64)>,
    /// Length of a bar, the pause that divides blocks.
    pub bar: Tick,
    pub marks: &'a blocks::Marks,
}

pub fn draw(ui: &mut Ui, t: &Track, l: &Lane, r: Rect, look: &Look) {
    let Some(spec) = spec(t, &l.target) else { return };
    blocks::draw(ui, l, &spec, r, look);
    if let Some((from, to)) = look.sweep {
        let (x0, x1) = (look.time.pxf(from), look.time.pxf(to));
        ui.p.plate(rect(x0, r.y + 2.0, x1 - x0, r.h - 4.0), 2.0, theme::DYE.alpha(0.08), 1.0, theme::DYE.alpha(0.6));
    }
    let (a, time, hue) = (area(r), &look.time, look.hue);
    let hair = ui.p.hair();
    let bipolar = spec.min < 0.0 && spec.max == -spec.min;
    let base = if bipolar { y_of(a, 0.5) } else { a.bottom() + 5.0 };
    if l.target == Target::Bend {
        semitones(ui, &spec, r);
    }
    if bipolar {
        ui.p.hline(r.x, r.right(), base, hair, theme::EDGE.alpha(0.9));
    } else if matches!(l.target, Target::Gain | Target::Send(_)) {
        // Where the signal passes unchanged.
        ui.p.line(vec2(r.x, y_of(a, spec.to_unit(0.0))), vec2(r.right(), y_of(a, spec.to_unit(0.0))), (hair, theme::EDGE.alpha(0.9)));
    }
    if l.points.is_empty() {
        let y = y_of(a, spec.to_unit(resting(t, &l.target, &spec)));
        let c = hue.base.alpha(if look.hover == Some(Grab::Rest) { 0.9 } else { 0.45 });
        ui.p.line(vec2(r.x, y), vec2(r.right(), y), Stroke::new(1.25, c).dashed(5.0, 4.0));
        if look.hover.is_some() && r.h >= 40.0 {
            let below = if y < r.center().y { y + 14.0 } else { y - 14.0 };
            let line = rect(r.x + 12.0, below - 8.0, r.w - 24.0, 16.0);
            ui.p.text_in(line, innards_ui::Align::Left, &ui.hands("Drag to draw how it moves, double-click for a point"), &theme::small());
        }
        return;
    }
    let line = outline(&l.points, &spec, time, a);
    if l.off {
        ui.p.polyline(&line, (1.25, hue.dim));
    } else {
        ui.p.area(&line, base, hue.base.alpha(0.22), hue.base.alpha(0.02));
        ui.p.with_glow(0.45, |p| p.polyline(&line, (1.5, hue.base)));
    }
    if let Some(c) = look.chosen {
        draw_chosen(ui, l, &spec, c, time, a, look.hover);
    }
    draw_points(ui, l, &spec, r, look);
    let at = look.playing.filter(|_| !l.off).and_then(|n| Some((n, position(&l.points, &spec, n)?)));
    if let Some((now, u)) = at {
        let c = vec2(time.pxf(now), y_of(a, u));
        if c.x >= r.x && c.x <= r.right() {
            ui.p.with_glow(1.6, |p| p.circle(c, 3.0, hue.bright));
        }
    }
    if let Some((tick, u)) = look.flag {
        let value = spec.from_unit(u);
        value_flag(ui, vec2(time.px(tick), y_of(a, u) - 9.0), &format(&l.target, &spec, value));
    }
}

/// A folded lane: only the line, small.
pub fn draw_slim(ui: &mut Ui, t: &Track, l: &Lane, r: Rect, hue: Hue, time: &Time) {
    let Some(spec) = spec(t, &l.target).filter(|_| !l.points.is_empty()) else { return };
    let line = outline(&l.points, &spec, time, r.inset_xy(0.0, 4.0));
    ui.p.polyline(&line, (1.0, if l.off { hue.dim.alpha(0.6) } else { hue.base.alpha(0.8) }));
}

/// Bends are aimed at notes: lines at the octave, the fifth and the whole
/// tones, as far as they fit.
fn semitones(ui: &mut Ui, spec: &ParamSpec, r: Rect) {
    let a = area(r);
    let hair = ui.p.hair();
    let one = a.h / (spec.max - spec.min);
    let every = if one >= 6.0 { 1 } else if one >= 3.0 { 2 } else { 12 };
    for n in spec.min as i32..=spec.max as i32 {
        let strong = n.abs() == 12 || n.abs() == 7;
        if n != 0 && (strong || n % every == 0) {
            ui.p.hline(r.x, r.right(), y_of(a, spec.to_unit(n as f32)), hair, theme::EDGE.alpha(if strong { 0.55 } else { 0.25 }));
        }
    }
}

/// The visible curve as points on screen.
pub fn outline(points: &[Point], spec: &ParamSpec, time: &Time, a: Rect) -> Vec<Vec2> {
    let (from, to) = time.visible();
    let first = points.partition_point(|q| (q.tick as f64) < from).saturating_sub(1);
    let last = (points.partition_point(|q| (q.tick as f64) <= to) + 1).min(points.len());
    let at = |q: &Point| vec2(time.px(q.tick), y_of(a, spec.to_unit(q.value)));
    let seen = &points[first..last];
    let mut out = Vec::with_capacity(seen.len() * 2 + 2);
    if let Some(q) = seen.first().filter(|_| first == 0) {
        out.push(vec2(time.x.min(at(q).x), at(q).y));
    }
    for (i, q) in seen.iter().enumerate() {
        let here = at(q);
        out.push(here);
        let Some(next) = seen.get(i + 1).map(at) else { break };
        if holds(q, spec) {
            out.push(vec2(next.x, here.y));
        } else if q.bend.abs() > 1e-3 {
            let n = ((next.x - here.x) / 3.0).clamp(8.0, 160.0) as usize;
            let mid = |k: usize| {
                let t = k as f32 / n as f32;
                vec2(here.x + (next.x - here.x) * t, here.y + (next.y - here.y) * bend(t, q.bend))
            };
            out.extend((1..n).map(mid));
        }
    }
    if let Some(q) = seen.last().filter(|_| last == points.len()) {
        out.push(vec2(time.right().max(at(q).x), at(q).y));
    }
    out
}

fn draw_chosen(ui: &mut Ui, l: &Lane, spec: &ParamSpec, chosen: &BTreeSet<Tick>, time: &Time, a: Rect, hover: Option<Grab>) {
    let Some((lo, hi, from, to)) = chosen_box(l, spec, chosen) else { return };
    let (top, bottom) = box_edges(a, lo, hi);
    let (x0, x1) = (time.px(from) - 4.0, time.px(to) + 4.0);
    ui.p.fill(rect(x0, top, x1 - x0, bottom - top), 2.0, theme::DYE.alpha(0.07));
    for (y, is_top) in [(top, true), (bottom, false)] {
        let on = hover == Some(Grab::Edge { top: is_top });
        ui.p.hline(x0, x1, y, if on { 2.0 } else { 1.0 }, theme::DYE.alpha(if on { 1.0 } else { 0.6 }));
    }
}

fn draw_points(ui: &mut Ui, l: &Lane, spec: &ParamSpec, r: Rect, look: &Look) {
    let a = area(r);
    let (from, to) = (look.time.tick(r.x - 8.0), look.time.tick(r.right() + 8.0));
    let i = l.points.partition_point(|q| (q.tick as f64) < from);
    let mut last = f32::MIN;
    for (k, q) in l.points[i..].iter().enumerate().take_while(|(_, q)| q.tick as f64 <= to) {
        let c = vec2(look.time.px(q.tick), y_of(a, spec.to_unit(q.value)));
        let lit = look.hover == Some(Grab::Point(i + k));
        let held = look.chosen.is_some_and(|c| c.contains(&q.tick));
        // Dense points are left to the line until one comes near.
        if c.x - last < 7.0 && !lit && !held {
            continue;
        }
        last = c.x;
        let edge = if held { theme::DYE } else if l.off { look.hue.dim } else { look.hue.bright };
        let size = if lit { 4.5 } else { 3.25 };
        ui.p.disc(c, size, if lit { edge } else { theme::FILM }, 1.25, edge);
    }
    if let Some(Grab::Segment(i)) = look.hover
        && let (Some(q), Some(n)) = (l.points.get(i), l.points.get(i + 1))
    {
        let mid = (q.tick + n.tick) as f64 * 0.5;
        if let Some(u) = position(&l.points, spec, mid) {
            ui.p.ring(vec2(look.time.pxf(mid), y_of(a, u)), 4.0, 1.0, theme::BONE);
        }
    }
}

/// Everything on a track that can be automated. Returns what was picked.
pub fn menu(m: &mut Menu, p: &Project, t: &Track) -> Option<Target> {
    let mut out = None;
    let mut one = |m: &mut Menu, target: Target, name: &str| {
        let used = t.lane(&target).is_some();
        if m.check(name, used) {
            out = Some(target);
        }
    };
    one(m, Target::Gain, "Volume");
    one(m, Target::Pan, "Pan");
    for i in 0..t.sends.len() {
        let target = Target::Send(i);
        let name = target_name(p, t, &target).0;
        one(m, target, &name);
    }
    if t.instrument.is_some() {
        one(m, Target::Wheel, "Mod wheel");
        one(m, Target::Bend, "Pitch bend");
        one(m, Target::Pressure, "Pressure");
    }
    if t.devices().next().is_some() {
        m.separator();
    }
    for d in t.devices() {
        m.submenu(&d.name, |m| knobs(m, d, &mut one));
    }
    out
}

fn knobs(m: &mut Menu, d: &Device, one: &mut impl FnMut(&mut Menu, Target, &str)) {
    let specs = d.param_specs();
    let target = |name: &str| Target::Param { device: d.id, name: name.into() };
    let known = |n: &&String| specs.iter().any(|s| s.name == **n);
    let sections: Vec<_> = d.patch.meta.sections.iter().filter(|s| s.params.iter().any(|n| known(&n))).collect();
    for s in &sections {
        m.submenu(&s.title, |m| {
            for n in s.params.iter().filter(known) {
                one(m, target(n), &proper_name(n));
            }
        });
    }
    let listed = |n: &String| sections.iter().any(|s| s.params.contains(n));
    let others: Vec<_> = specs.iter().filter(|s| !listed(&s.name)).collect();
    if others.len() > 18 {
        for (i, part) in others.chunks(18).enumerate() {
            m.submenu(&format!("More {}", i + 1), |m| part.iter().for_each(|s| one(m, target(&s.name), &proper_name(&s.name))));
        }
    } else {
        others.iter().for_each(|s| one(m, target(&s.name), &proper_name(&s.name)));
    }
}

/// What people mostly want to move on a track, most wanted first: how bright
/// its instrument sounds, its pitch and how loud and where it is.
pub fn usual(p: &Project, t: &Track) -> Vec<(Target, String)> {
    let filter = t.devices().find_map(|d| {
        let specs = d.param_specs();
        let known = ["cutoff", "tone", "brightness"].iter().find(|n| specs.iter().any(|s| s.name == **n))?;
        Some(Target::Param { device: d.id, name: known.to_string() })
    });
    let bend = t.instrument.is_some().then_some(Target::Bend);
    let all = filter.into_iter().chain(bend).chain([Target::Gain, Target::Pan]);
    all.map(|target| (target.clone(), target_name(p, t, &target).0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_song::PPQ;

    #[test]
    fn freehand_lines_become_few_points() {
        let line: Vec<(Tick, f32)> = (0..100).map(|i| (i * 60, if i < 50 { i as f32 / 50.0 } else { 1.0 })).collect();
        assert_eq!(simplify(&line).len(), 3);
    }

    #[test]
    fn the_curve_is_the_one_the_engine_plays() {
        let s = gain_spec();
        let mut points = vec![Point::new(0.0, -60.0), Point::new(4.0, 12.0)];
        assert!((position(&points, &s, 2.0 * PPQ as f64).unwrap() - 0.5).abs() < 1e-6);
        points[0].bend = 0.5;
        assert!(position(&points, &s, 2.0 * PPQ as f64).unwrap() < 0.3);
        points[0].hold = true;
        assert_eq!(position(&points, &s, 3.9 * PPQ as f64), Some(0.0));
        assert_eq!(position(&points, &s, 9.0 * PPQ as f64), Some(1.0));
        assert_eq!(position(&[], &s, 0.0), None);
    }
}
