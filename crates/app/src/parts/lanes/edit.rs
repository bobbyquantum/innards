//! What the pointer does on a lane, wherever it is shown. Views keep the
//! [`PointEdit`] in progress and draw a copy of the song with it applied; the
//! song itself changes when the button comes up.

use std::collections::{BTreeMap, BTreeSet};

use innards_engine::ParamSpec;
use innards_song::{Lane, PPQ, Point, Project, Target, Tick, Track};
use innards_ui::widgets::{Menu, MenuRow};
use innards_ui::{Cursor, Icon, Mods, Rect, Vec2};

use super::{Chosen, Grab, Time, area, indices, pick, resting, scale_from, spec, unit_at, whole};
use crate::desk::{Desk, Grid};

/// Values are positions 0..1 on the knob.
#[derive(Clone, Debug)]
pub enum PointEdit {
    /// `held` are indices; `lead` is the one under the pointer.
    Move { held: Vec<usize>, lead: usize, from: (f64, f32), by: (Tick, f32) },
    Bend { index: usize, from: f32, start: f32, bend: f32 },
    /// Drawn by hand: (time, value), `last` is where the pointer was.
    Free { drawn: BTreeMap<Tick, f32>, last: (f64, f32) },
    /// A new point.
    Add { tick: Tick, unit: f32 },
    /// Stretch values away from `pivot`.
    Scale { held: Vec<usize>, pivot: f32, edge: f32, by: f32 },
    Delete { held: Vec<usize> },
    /// Choose points; changes nothing.
    Choose { from: f64, to: f64 },
}

impl PointEdit {
    /// Name of the undo step; `None` if it only selects.
    pub fn name(&self) -> Option<&'static str> {
        Some(match self {
            PointEdit::Choose { .. } => return None,
            PointEdit::Free { .. } => "Draw automation",
            PointEdit::Add { .. } => "Add point",
            PointEdit::Delete { held } if held.len() == 1 => "Delete point",
            PointEdit::Delete { .. } => "Delete points",
            _ => "Change automation",
        })
    }

    /// Does letting go now change anything?
    pub fn matters(&self) -> bool {
        match self {
            PointEdit::Move { by, .. } => *by != (0, 0.0),
            PointEdit::Bend { start, bend, .. } => start != bend,
            PointEdit::Scale { by, .. } => *by != 1.0,
            PointEdit::Choose { .. } => false,
            PointEdit::Delete { held } => !held.is_empty(),
            PointEdit::Free { .. } | PointEdit::Add { .. } => true,
        }
    }

    /// Readout beside the point being moved.
    pub fn flag(&self, p: &Project, track: u64, lane: usize) -> Option<(Tick, f32)> {
        let t = p.track(track)?;
        let l = t.automation.get(lane)?;
        let spec = spec(t, &l.target)?;
        match self {
            PointEdit::Move { lead, by, .. } => {
                let q = l.points.get(*lead)?;
                Some(((q.tick + by.0).max(0), (spec.to_unit(q.value) + by.1).clamp(0.0, 1.0)))
            }
            PointEdit::Add { tick, unit } => Some((*tick, *unit)),
            PointEdit::Free { last, .. } => Some((last.0 as Tick, last.1)),
            PointEdit::Scale { held, pivot, edge, by } => {
                let q = l.points.get(*held.first()?)?;
                Some((q.tick, (pivot + (edge - pivot) * by).clamp(0.0, 1.0)))
            }
            _ => None,
        }
    }

    /// The time swept to choose points.
    pub fn sweep(&self) -> Option<(f64, f64)> {
        match self {
            PointEdit::Choose { from, to } => Some((from.min(*to), from.max(*to))),
            _ => None,
        }
    }

    /// What is chosen once it is done.
    pub fn settle(&self, track: u64, lane: usize, chosen: &mut Chosen) {
        match self {
            PointEdit::Move { by, .. } => chosen.ticks = chosen.ticks.iter().map(|t| (t + by.0).max(0)).collect(),
            PointEdit::Add { tick, .. } => *chosen = Chosen { track, lane, ticks: [*tick].into() },
            PointEdit::Free { .. } | PointEdit::Delete { .. } => chosen.ticks.clear(),
            _ => {}
        }
    }
}

/// Where the button went down.
#[derive(Clone, Copy, Debug)]
pub struct Press {
    pub at: Vec2,
    pub tick: f64,
    pub shift: bool,
    pub alt: bool,
    pub cmd: bool,
}

impl Press {
    pub fn new(at: Vec2, tick: f64, m: Mods) -> Self {
        Self { at, tick, shift: m.shift, alt: m.alt, cmd: m.cmd }
    }
}

impl Grab {
    pub fn cursor(self, alt: bool) -> Cursor {
        match self {
            _ if alt => Cursor::Crosshair,
            Grab::Point(_) => Cursor::Move,
            Grab::Segment(_) | Grab::Edge { .. } | Grab::Rest => Cursor::ResizeY,
            Grab::Nothing => Cursor::Crosshair,
        }
    }
}

/// A lane on the screen, by its number on the track.
#[derive(Clone, Copy)]
pub struct Seat {
    pub track: u64,
    pub lane: usize,
    pub r: Rect,
    pub time: Time,
    pub grid: Grid,
}

impl Seat {
    fn lane<'p>(&self, p: &'p Project) -> Option<(&'p Track, &'p Lane, ParamSpec)> {
        let t = p.track(self.track)?;
        let l = t.automation.get(self.lane)?;
        Some((t, l, spec(t, &l.target)?))
    }

    fn is_chosen(&self, c: &Chosen) -> bool {
        (c.track, c.lane) == (self.track, self.lane)
    }

    /// What of the curve is at a place; `None` if its knob is gone.
    pub fn grab(&self, p: &Project, chosen: &Chosen, at: Vec2) -> Option<Grab> {
        let (t, l, spec) = self.lane(p)?;
        let rest = resting(t, &l.target, &spec);
        let chosen = self.is_chosen(chosen).then_some(&chosen.ticks);
        Some(pick(l, &spec, rest, &self.time, self.r, at, chosen))
    }

    fn point_at(&self, p: &Project, at: Vec2, free: bool) -> Option<PointEdit> {
        let (_, l, spec) = self.lane(p)?;
        let t = self.time.tick(at.x).round().max(0.0) as Tick;
        let tick = if free { t } else { self.grid.snap(t) };
        let unit = whole(&l.target, &spec, unit_at(area(self.r), at.y), free);
        Some(PointEdit::Add { tick, unit })
    }

    /// The button came up where it went down.
    pub fn click(&self, p: &Project, chosen: &mut Chosen, press: &Press, grab: Grab, first: bool) -> Option<PointEdit> {
        match grab {
            Grab::Segment(_) | Grab::Rest if first => return self.point_at(p, press.at, press.cmd),
            Grab::Point(i) => {
                let q = self.lane(p)?.1.points.get(i)?.tick;
                if !press.shift {
                    chosen.ticks.clear();
                }
                if !chosen.ticks.remove(&q) {
                    chosen.ticks.insert(q);
                }
            }
            _ => chosen.ticks.clear(),
        }
        None
    }

    /// `fresh`: a click has just added a point, and this is its second half.
    pub fn double_click(&self, p: &Project, press: &Press, grab: Grab, fresh: bool) -> Option<PointEdit> {
        match grab {
            Grab::Point(i) if !fresh => Some(PointEdit::Delete { held: vec![i] }),
            Grab::Nothing => self.point_at(p, press.at, press.cmd),
            _ => None,
        }
    }

    /// The pointer starts to move with the button down.
    pub fn begin(&self, p: &Project, chosen: &mut Chosen, press: &Press, grab: Grab) -> Option<PointEdit> {
        let at = (press.tick, unit_at(area(self.r), press.at.y));
        if press.alt {
            return Some(PointEdit::Free { drawn: BTreeMap::new(), last: at });
        }
        let (_, l, spec) = self.lane(p)?;
        Some(match grab {
            Grab::Point(i) => {
                let tick = l.points.get(i)?.tick;
                if !chosen.ticks.contains(&tick) {
                    chosen.ticks = [tick].into();
                }
                PointEdit::Move { held: indices(l, &chosen.ticks), lead: i, from: at, by: (0, 0.0) }
            }
            Grab::Segment(i) => {
                let bend = l.points.get(i)?.bend;
                PointEdit::Bend { index: i, from: press.at.y, start: bend, bend }
            }
            Grab::Edge { top } => scale_from(l, &spec, &chosen.ticks, top)?,
            Grab::Rest => self.point_at(p, press.at, press.cmd)?,
            // Nothing to choose yet, so it can only be meant as drawing.
            Grab::Nothing if l.points.is_empty() => PointEdit::Free { drawn: BTreeMap::new(), last: at },
            Grab::Nothing => {
                chosen.ticks.clear();
                PointEdit::Choose { from: press.tick, to: press.tick }
            }
        })
    }

    /// The pointer is at `at` now.
    pub fn pull(&self, p: &Project, edit: &mut PointEdit, chosen: &mut Chosen, at: Vec2, m: Mods) {
        let Some((_, l, spec)) = self.lane(p) else { return };
        let (grid, time, area) = (self.grid, &self.time, area(self.r));
        let (now, unit) = (time.tick(at.x), unit_at(area, at.y));
        match edit {
            PointEdit::Move { lead, held, from, by, .. } => {
                let Some(q) = l.points.get(*lead) else { return };
                let was = spec.to_unit(q.value);
                let to = whole(&l.target, &spec, was + unit - from.1, m.cmd);
                let mut d = (settle(grid, m.cmd, q.tick, now - from.0), to - was);
                if m.shift {
                    // One direction only: the one that was moved more.
                    let dx = (now - from.0).abs() * time.scale();
                    if dx > ((unit - from.1).abs() * area.h) as f64 { d.1 = 0.0 } else { d.0 = 0 }
                }
                // Together they go no further than the start of the song.
                let first = held.iter().filter_map(|i| l.points.get(*i)).map(|q| q.tick).min();
                d.0 = d.0.max(-first.unwrap_or(q.tick));
                *by = d;
            }
            PointEdit::Add { tick, unit: u } => {
                let t = now.round().max(0.0) as Tick;
                (*tick, *u) = (if m.cmd { t } else { grid.snap(t) }, whole(&l.target, &spec, unit, m.cmd));
            }
            PointEdit::Bend { index, from, start, bend } => {
                let rising = match (l.points.get(*index), l.points.get(*index + 1)) {
                    (Some(a), Some(b)) => b.value >= a.value,
                    _ => return,
                };
                let d = (at.y - *from) / area.h.max(1.0) * 2.0;
                *bend = (*start + if rising { d } else { -d }).clamp(-1.0, 1.0);
            }
            PointEdit::Free { drawn, last } => {
                draw_line(drawn, *last, (now, unit), free_step(grid, time));
                *last = (now, unit);
            }
            PointEdit::Scale { pivot, edge, by, .. } => {
                let span = *edge - *pivot;
                *by = if span.abs() < 1e-3 { 1.0 } else { ((unit - *pivot) / span).clamp(0.0, 20.0) };
            }
            PointEdit::Choose { from, to } => {
                *to = now;
                let (a, b) = (from.min(*to), from.max(*to));
                let inside = l.points.iter().map(|q| q.tick).filter(|t| (a..=b).contains(&(*t as f64)));
                *chosen = Chosen { track: self.track, lane: self.lane, ticks: inside.collect() };
            }
            PointEdit::Delete { .. } => {}
        }
    }
}

/// Snap `start + by`, but let things that are off the grid stay there.
pub fn settle(grid: Grid, free: bool, start: Tick, by: f64) -> Tick {
    let raw = by.round() as Tick;
    if free || !grid.on {
        return raw;
    }
    let to = grid.snap(start + raw);
    if raw.abs() < (start + raw - to).abs() { 0 } else { to - start }
}

/// Steps of freehand drawing: fine, but on the grid.
fn free_step(grid: Grid, time: &Time) -> Tick {
    let mut step = if grid.on { grid.step } else { PPQ };
    while step > PPQ / 32 && time.width(step) > 8.0 {
        step /= 2;
    }
    step.max(1)
}

/// Values on every step between two pointer positions.
fn draw_line(drawn: &mut BTreeMap<Tick, f32>, a: (f64, f32), b: (f64, f32), step: Tick) {
    let at = |t: f64| (t.max(0.0) / step as f64).round() as Tick;
    let (from, to) = (at(a.0), at(b.0));
    let n = (to - from).abs();
    for i in 0..=n {
        let k = if n == 0 { 1.0 } else { i as f32 / n as f32 };
        let t = from + (to - from).signum() * i;
        drawn.insert(t * step, a.1 + (b.1 - a.1) * k);
    }
}

/// Sort points and drop doubles; of two at the same time the later stays.
pub fn sort_points(points: &mut Vec<Point>) {
    points.sort_by_key(|q| q.tick);
    points.reverse();
    points.dedup_by_key(|q| q.tick);
    points.reverse();
}

#[derive(Clone, Debug, PartialEq)]
pub enum LaneAct {
    Add(Target),
    /// Make it slim, or as high as the others again.
    Fold,
    /// The same for all lanes of the track.
    FoldAll(bool),
    Remove,
    Clear,
    TurnOff,
    Straight,
    Hold,
    /// The chosen ones.
    DeletePoints,
}

/// What a right-click on a lane offers.
pub fn rows(m: &mut Menu, l: &Lane, grab: Grab, any_chosen: bool) -> Option<LaneAct> {
    let mut out = None;
    let mut row = |m: &mut Menu, act: LaneAct, row: MenuRow| {
        if m.row(row) {
            out = Some(act);
        }
    };
    let plain = |text, on: bool| MenuRow { text, disabled: !on, ..Default::default() };
    if let Grab::Point(i) | Grab::Segment(i) = grab
        && let Some(q) = l.points.get(i)
    {
        row(m, LaneAct::Hold, MenuRow { checked: Some(q.hold), ..plain("Hold until the next point", true) });
        row(m, LaneAct::Straight, plain("Straighten", q.hold || q.bend != 0.0));
    }
    let delete = MenuRow { shortcut: "backspace", icon: Some(Icon::Trash), ..plain("Delete chosen points", any_chosen) };
    row(m, LaneAct::DeletePoints, delete);
    m.separator();
    row(m, LaneAct::TurnOff, MenuRow { checked: Some(l.off), ..plain("Turn off", true) });
    row(m, LaneAct::Clear, plain("Clear", !l.points.is_empty()));
    row(m, LaneAct::Remove, MenuRow { icon: Some(Icon::Trash), ..plain("Remove this automation", true) });
    out
}

/// Do one of [`rows`] to a lane; `grab` is what was clicked.
pub fn act(desk: &mut Desk, track: u64, lane: usize, grab: Grab, act: LaneAct) {
    if act == LaneAct::Remove
        && let Some((t, l)) = desk.p.track(track).and_then(|t| Some((t, t.automation.get(lane)?)))
    {
        let (name, _) = super::target_name(&desk.p, t, &l.target);
        desk.notice(format!("Removed the automation of {name}. Undo brings it back."));
    }
    let name = match act {
        LaneAct::Remove => "Remove automation",
        LaneAct::Clear => "Clear automation",
        _ => "Change automation",
    };
    desk.edit(name, |p| {
        let Some(t) = p.track_mut(track).filter(|t| lane < t.automation.len()) else { return };
        if act == LaneAct::Remove {
            t.automation.remove(lane);
            return;
        }
        let l = &mut t.automation[lane];
        let at = match grab {
            Grab::Point(i) | Grab::Segment(i) => l.points.get_mut(i),
            _ => None,
        };
        match (act, at) {
            (LaneAct::Clear, _) => l.points.clear(),
            (LaneAct::TurnOff, _) => l.off = !l.off,
            (LaneAct::Straight, Some(q)) => (q.bend, q.hold) = (0.0, false),
            (LaneAct::Hold, Some(q)) => q.hold = !q.hold,
            _ => {}
        }
    });
}

/// Delete the chosen points.
pub fn delete(desk: &mut Desk, chosen: &mut Chosen) {
    let ticks: BTreeSet<Tick> = std::mem::take(&mut chosen.ticks);
    let (track, lane) = (chosen.track, chosen.lane);
    let held = desk.p.track(track).and_then(|t| t.automation.get(lane)).map(|l| indices(l, &ticks)).unwrap_or_default();
    let edit = PointEdit::Delete { held };
    if let Some(name) = edit.name().filter(|_| edit.matters()) {
        desk.edit(name, |p| super::apply(p, track, lane, &edit));
    }
}
