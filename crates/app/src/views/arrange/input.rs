//! What the pointer does on the stage: selecting, dragging, drawing,
//! dropping. Drags are described by a [`Gesture`]; here they are started,
//! kept up to date and finished.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use innards_dsp::Sample;
use innards_song::{AudioClip, Clip, Content, MASTER, PPQ, Project, Tick, TrackKind};
use innards_ui::theme;
use innards_ui::widgets::value_flag;
use innards_ui::{Align, Cursor, Icon, Key, Mods, Rect, Response, Stroke, Ui, Vec2, rect, vec2};

use super::clips::{self, Zone};
use super::gesture::{Gesture, Part, PointEdit, Press};
use super::lanes::{self, Chosen, Grab};
use super::layout::{BUS_SHARE, Class, Layout, Row, Time};
use super::ops::{self, Across};
use super::sound;
use super::Arrange;
use crate::desk::{Desk, Dock, Grid, Place};
use crate::library::Saved;
use crate::parts::payload::{DevicePayload, SamplePayload, UserDevicePayload};

/// What is under the pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Hit {
    #[default]
    Nothing,
    /// Free space on a track, or below all of them.
    Empty(Option<u64>),
    Clip { track: u64, id: u64, zone: Zone },
    Lane { track: u64, lane: usize, grab: Grab },
}

/// A sample held over the stage.
pub struct Dropping {
    track: Option<u64>,
    at: Tick,
    name: String,
    sample: Arc<Sample>,
    hue: f32,
}

impl Dropping {
    /// Returns the new clip.
    pub fn apply(&self, p: &mut Project) -> u64 {
        ops::add_sample(p, self.track, self.at, &self.name, &self.sample, self.hue).1
    }
}

/// Snap `start + by`, but let things that are off the grid stay there.
fn settle(grid: Grid, free: bool, start: Tick, by: f64) -> Tick {
    let raw = by.round() as Tick;
    if free || !grid.on {
        return raw;
    }
    let to = grid.snap(start + raw);
    if raw.abs() < (start + raw - to).abs() { 0 } else { to - start }
}

/// Lines of the grid draw things near them without forcing them there.
fn magnet(grid: Grid, time: &Time, t: f64) -> f64 {
    let line = grid.snap(t.round() as Tick) as f64;
    if grid.on && ((line - t) * time.scale()).abs() < 4.0 { line } else { t }
}

/// Bar, beat and sixteenth, as in "5.2.3"; what is zero at the end is left out.
pub fn place_text(p: &Project, t: Tick) -> String {
    let (bar, beat) = (p.bar(), p.bar() / p.signature.0.max(1) as Tick);
    let (b, rest) = (t.div_euclid(bar) + 1, t.rem_euclid(bar));
    let (q, s) = (rest / beat + 1, rest % beat / (PPQ / 4) + 1);
    match (q, s) {
        (1, 1) => format!("{b}"),
        (_, 1) => format!("{b}.{q}"),
        _ => format!("{b}.{q}.{s}"),
    }
}

/// A length in bars and beats.
fn length_text(p: &Project, t: Tick) -> String {
    let bars = t as f64 / p.bar() as f64;
    let (n, unit) = if bars >= 1.0 { (bars, "bar") } else { (t as f64 / PPQ as f64, "beat") };
    let text = format!("{n:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} {unit}{}", if text == "1" { "" } else { "s" })
}

/// What shift-clicking `id` adds: the clip, and all between it and the
/// nearest one on its track that is selected. A second click on one of them
/// takes it out again, so every choice can be made.
fn up_to(p: &Project, chosen: &BTreeSet<u64>, id: u64) -> Vec<u64> {
    let Some((track, clip)) = p.clip(id) else { return vec![] };
    let others = track.clips.iter().filter(|c| chosen.contains(&c.id));
    let nearest = others.min_by_key(|c| (c.start - clip.start).abs()).map_or(clip.start, |c| c.start);
    let (a, b) = (nearest.min(clip.start), nearest.max(clip.start));
    track.clips.iter().filter(|c| (a..=b).contains(&c.start)).map(|c| c.id).collect()
}

impl Arrange {
    /// What the pointer is on, or was on when the button went down.
    pub(super) fn hover(&self) -> Hit {
        self.press.map_or(self.hot, |p| p.1)
    }

    pub(super) fn hovered_zone(&self, clip: u64) -> Option<Zone> {
        match self.hover() {
            Hit::Clip { id, zone, .. } if id == clip => Some(zone),
            _ => None,
        }
    }

    fn hit(&self, p: &Project, lay: &Layout, time: &Time, at: Vec2, selected: &BTreeSet<u64>) -> Hit {
        let Some(row) = lay.row_at(at.y) else { return Hit::Empty(None) };
        let Some(t) = p.track(row.track) else { return Hit::Nothing };
        if let Some((lane, r)) = row.lanes.iter().enumerate().find(|(_, r)| at.y >= r.y && at.y < r.bottom()) {
            let Some(l) = t.automation.get(lane) else { return Hit::Nothing };
            let Some(spec) = lanes::spec(t, &l.target) else { return Hit::Nothing };
            let mine = self.chosen.track == t.id && self.chosen.lane == lane;
            let rest = lanes::resting(t, &l.target, &spec);
            let grab = lanes::pick(l, &spec, rest, time, *r, at, mine.then_some(&self.chosen.ticks));
            return Hit::Lane { track: t.id, lane, grab };
        }
        let body = row.body();
        let on = |c: &&Arc<Clip>| {
            let r = clips::place(c, time, body);
            at.x >= r.x - 1.0 && at.x < r.right() + 1.0
        };
        // The selected one of two neighbours is easier to grab.
        let mine = t.clips.iter().filter(|c| selected.contains(&c.id)).find(on);
        // Where two sounds cross, both have an end that can be pulled.
        let ends = |c: &&Arc<Clip>| {
            let r = clips::place(c, time, body);
            c.notes().is_none() && on(c) && (at.x - r.right()).abs() < 5.0 && at.y > r.y + r.h * 0.45
        };
        let crossed = t.clips.iter().filter(|c| c.notes().is_none() && on(c)).count() > 1;
        let mine = t.clips.iter().find(ends).filter(|_| crossed).or(mine);
        match mine.or_else(|| t.clips.iter().rev().find(on)) {
            Some(c) => {
                let r = clips::place(c, time, body);
                let handles = clips::handles(c, &p.tempo_map(), time, r);
                Hit::Clip { track: t.id, id: c.id, zone: clips::zone(r, at.x, at.y, handles.as_ref()) }
            }
            None => Hit::Empty(Some(t.id)),
        }
    }

    pub(super) fn stage_input(&mut self, ui: &mut Ui, desk: &mut Desk, lay: &Layout, time: &Time, stage: &Response) {
        let at = stage.pointer;
        self.hot = if stage.hovered { self.hit(&desk.p, lay, time, at, &desk.sel.clips) } else { Hit::Nothing };
        if !ui.pointer_down() && !stage.released {
            self.press = None;
        }
        if stage.pressed {
            let m = ui.mods();
            let press = Press { at, tick: time.tick(at.x), shift: m.shift, alt: m.alt, cmd: m.cmd };
            self.press = Some((press, self.hot));
            self.pressed(ui, desk, press);
        }
        if stage.secondary_clicked {
            self.menu_on = (self.hot, self.grid(desk).snap(time.tick(at.x) as Tick).max(0));
            self.choose_for_menu(desk);
        }
        if let Some((press, hit)) = self.press {
            if stage.drag_started && self.gesture.is_none() {
                self.gesture = self.begin(desk, lay, time, press, hit);
            }
            if stage.clicked && self.gesture.as_ref().is_none_or(|g| !g.matters(&desk.p)) {
                self.clicked(ui, desk, time, press, hit);
            }
            if stage.double_clicked {
                self.double_clicked(ui, desk, lay, time, press, hit);
            }
        }
        self.cursor(ui, stage);
    }

    fn cursor(&self, ui: &mut Ui, stage: &Response) {
        if !stage.hovered && !stage.held {
            return;
        }
        let m = ui.mods();
        let c = match (&self.gesture, self.hover()) {
            (Some(Gesture::Move { copy: true, .. }), _) => Cursor::Copy,
            (Some(Gesture::Move { .. }), _) => Cursor::Grabbing,
            (Some(Gesture::Draw { .. }), _) => Cursor::ResizeX,
            (Some(Gesture::Points { edit: PointEdit::Free { .. }, .. }), _) => Cursor::Crosshair,
            (_, Hit::Clip { .. }) if m.cmd && self.gesture.is_none() => Cursor::Crosshair,
            (_, Hit::Clip { zone: Zone::Body, .. }) => Cursor::Default,
            (_, Hit::Clip { zone: Zone::Level, .. }) => Cursor::ResizeY,
            (_, Hit::Clip { .. }) => Cursor::ResizeX,
            (_, Hit::Lane { .. }) if m.alt => Cursor::Crosshair,
            (_, Hit::Lane { grab: Grab::Point(_), .. }) => Cursor::Move,
            (_, Hit::Lane { grab: Grab::Segment(_) | Grab::Edge { .. } | Grab::Rest, .. }) => Cursor::ResizeY,
            (_, Hit::Lane { .. }) => Cursor::Crosshair,
            _ => return,
        };
        ui.set_cursor(c);
    }

    // ---- pressing ------------------------------------------------------------------

    fn pressed(&mut self, ui: &mut Ui, desk: &mut Desk, press: Press) {
        if ui.is_typing() {
            ui.clear_focus();
        }
        match self.hot {
            Hit::Clip { track, id, .. } => {
                desk.select_track(track);
                self.chosen = Chosen::default();
                if !press.shift && !press.cmd && !desk.sel.clips.contains(&id) {
                    desk.sel.clips = [id].into();
                    desk.sel.range = None;
                }
            }
            Hit::Lane { track, lane, .. } => {
                desk.select_track(track);
                if (self.chosen.track, self.chosen.lane) != (track, lane) {
                    self.chosen = Chosen { track, lane, ticks: BTreeSet::new() };
                }
            }
            Hit::Empty(track) if ui.click_count() == 2 => {
                let kind = track.and_then(|t| desk.p.track(t)).map(|t| t.kind);
                if matches!(kind, None | Some(TrackKind::Instrument)) {
                    // Hold and drag to make it longer.
                    let from = press.tick.max(0.0) as Tick / desk.p.bar() * desk.p.bar();
                    let (a, b) = self.gap(&desk.p, track, from, press.tick as Tick);
                    self.gesture = Some(Gesture::Draw { track, a, b, from, hue: desk.next_hue() });
                }
            }
            _ => {}
        }
    }

    /// The bar at `from`, without what other clips on the track already use.
    fn gap(&self, p: &Project, track: Option<u64>, from: Tick, at: Tick) -> (Tick, Tick) {
        let (mut a, mut b) = (from, from + p.bar());
        for c in track.and_then(|t| p.track(t)).iter().flat_map(|t| &t.clips) {
            if c.end() <= at {
                a = a.max(c.end());
            } else if c.start > at {
                b = b.min(c.start);
            }
        }
        (a, b)
    }

    fn choose_for_menu(&mut self, desk: &mut Desk) {
        match self.hot {
            Hit::Clip { track, id, .. } => {
                desk.select_track(track);
                if !desk.sel.clips.contains(&id) {
                    desk.sel.clips = [id].into();
                    desk.sel.range = None;
                }
            }
            Hit::Lane { track, .. } | Hit::Empty(Some(track)) => desk.select_track(track),
            _ => {}
        }
    }

    // ---- clicks ----------------------------------------------------------------------

    fn clicked(&mut self, ui: &mut Ui, desk: &mut Desk, time: &Time, press: Press, hit: Hit) {
        let snapped = self.grid(desk).snap(press.tick as Tick).max(0);
        match hit {
            Hit::Clip { id, .. } if press.cmd => {
                let at = if press.alt { press.tick as Tick } else { snapped };
                let ids = if desk.sel.clips.contains(&id) { desk.sel.clips.clone() } else { [id].into() };
                self.split(desk, &ids, at);
            }
            Hit::Clip { id, .. } if press.shift => {
                let more = up_to(&desk.p, &desk.sel.clips, id);
                if desk.sel.clips.contains(&id) {
                    desk.sel.clips.remove(&id);
                } else {
                    desk.sel.clips.extend(more);
                }
            }
            Hit::Clip { id, .. } => {
                desk.sel.clips = [id].into();
                desk.sel.range = None;
                if desk.dock == Dock::Devices {
                    desk.dock = Dock::Clip;
                }
            }
            Hit::Lane { track, lane, grab } => match grab {
                Grab::Segment(_) | Grab::Rest if ui.click_count() == 1 => self.add_point(ui, desk, track, lane, press, time),
                Grab::Point(i) => {
                    let Some(q) = point(desk, track, lane, i) else { return };
                    if !press.shift {
                        self.chosen.ticks.clear();
                    }
                    if !self.chosen.ticks.remove(&q) {
                        self.chosen.ticks.insert(q);
                    }
                }
                _ => self.chosen.ticks.clear(),
            },
            Hit::Empty(track) if ui.click_count() == 1 => {
                if !press.shift {
                    desk.sel.clips.clear();
                }
                desk.sel.range = None;
                self.chosen = Chosen::default();
                if let Some(t) = track {
                    desk.select_track(t);
                }
                if desk.playing() {
                    // Don't interrupt: this is where it starts next time.
                    desk.cursor = snapped;
                } else {
                    desk.locate(snapped);
                }
            }
            _ => {}
        }
    }

    fn double_clicked(&mut self, ui: &mut Ui, desk: &mut Desk, lay: &Layout, time: &Time, press: Press, hit: Hit) {
        match hit {
            Hit::Clip { id, zone: Zone::FadeIn | Zone::FadeOut | Zone::Level, .. } => self.reset_handle(desk, id, hit),
            Hit::Clip { track, id, .. } if !press.cmd && !press.shift => {
                let (Some(row), Some((_, c))) = (lay.row(track), desk.p.clip(id)) else { return };
                let r = clips::place(c, time, row.body()).intersect(lay.stage());
                desk.sel.clips = [id].into();
                crate::parts::dive(ui, desk, Place::Clip(id), r);
            }
            Hit::Lane { track, lane, grab: Grab::Point(i) } if ui.time() - self.added > 0.6 => {
                desk.edit("Delete point", |p| {
                    if let Some(l) = p.track_mut(track).and_then(|t| t.automation.get_mut(lane)).filter(|l| i < l.points.len()) {
                        l.points.remove(i);
                    }
                });
                self.chosen.ticks.clear();
            }
            Hit::Lane { track, lane, grab: Grab::Nothing } => self.add_point(ui, desk, track, lane, press, time),
            _ => {}
        }
    }

    /// A double-click on a handle puts back what it was at first.
    fn reset_handle(&mut self, desk: &mut Desk, id: u64, hit: Hit) {
        let Hit::Clip { zone, .. } = hit else { return };
        let (ids, new) = (BTreeSet::from([id]), AudioClip::default());
        match zone {
            Zone::FadeIn => desk.edit("Reset fade in", |p| sound::set_fade(p, &ids, false, new.fade_in)),
            Zone::FadeOut => desk.edit("Reset fade out", |p| sound::set_fade(p, &ids, true, new.fade_out)),
            _ => desk.edit("Reset clip level", |p| sound::set_level(p, &ids, new.gain_db)),
        }
    }

    fn add_point(&mut self, ui: &Ui, desk: &mut Desk, track: u64, lane: usize, press: Press, time: &Time) {
        let Some(edit) = self.point_here(desk, track, lane, press.at, time, press.cmd) else { return };
        if let PointEdit::Add { tick, .. } = edit {
            self.chosen = Chosen { track, lane, ticks: [tick].into() };
        }
        desk.edit("Add point", |p| lanes::apply(p, track, lane, &edit));
        self.added = ui.time();
    }

    fn point_here(&self, desk: &Desk, track: u64, lane: usize, at: Vec2, time: &Time, free: bool) -> Option<PointEdit> {
        let r = *self.layout.row(track)?.lanes.get(lane)?;
        let t = time.tick(at.x).round().max(0.0) as Tick;
        let tick = if free { t } else { self.grid(desk).snap(t) };
        let track = desk.p.track(track)?;
        let target = &track.automation.get(lane)?.target;
        let unit = lanes::whole(target, &lanes::spec(track, target)?, lanes::unit_at(lanes::area(r), at.y), free);
        Some(PointEdit::Add { tick, unit })
    }

    // ---- drags -------------------------------------------------------------------------

    fn begin(&mut self, desk: &mut Desk, lay: &Layout, time: &Time, press: Press, hit: Hit) -> Option<Gesture> {
        let from = press.tick;
        match hit {
            Hit::Clip { id, zone, .. } => {
                if !desk.sel.clips.contains(&id) {
                    if !press.shift {
                        desk.sel.clips.clear();
                    }
                    desk.sel.clips.insert(id);
                }
                let ids = desk.sel.clips.clone();
                let sound = desk.p.clip(id).and_then(|(_, c)| match &c.content {
                    Content::Audio(a) => Some(a),
                    Content::Notes(_) => None,
                });
                if let Some(a) = sound {
                    let fade = |out, start| Gesture::Fade { ids: ids.clone(), lead: id, out, start, seconds: start };
                    match zone {
                        Zone::FadeIn => return Some(fade(false, a.fade_in)),
                        Zone::FadeOut => return Some(fade(true, a.fade_out)),
                        Zone::Level => {
                            return Some(Gesture::Level { ids, lead: id, from: press.at.y, start: a.gain_db, db: a.gain_db });
                        }
                        Zone::Stretch => return Some(Gesture::Stretch { ids: [id].into(), lead: id, from, by: 0 }),
                        Zone::Right if press.alt => return Some(Gesture::Stretch { ids: [id].into(), lead: id, from, by: 0 }),
                        _ => {}
                    }
                }
                Some(match zone {
                    Zone::Left => Gesture::Edge { ids, lead: id, left: true, looped: false, from, by: 0 },
                    Zone::Right | Zone::Loop => {
                        Gesture::Edge { ids, lead: id, left: false, looped: zone == Zone::Loop, from, by: 0 }
                    }
                    _ => Gesture::Move { ids, lead: id, from, by: 0, across: Across::Same, copy: press.alt },
                })
            }
            Hit::Empty(_) => {
                let y = press.at.y - lay.lanes.y + self.scroll;
                let before = if press.shift { desk.sel.clips.clone() } else { BTreeSet::new() };
                self.chosen = Chosen::default();
                Some(Gesture::Band { from: (from, y), to: (from, y), before })
            }
            Hit::Lane { track, lane, grab } => {
                let edit = self.begin_points(desk, lay, time, press, track, lane, grab)?;
                Some(Gesture::Points { track, lane, edit })
            }
            Hit::Nothing => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn begin_points(
        &mut self,
        desk: &mut Desk,
        lay: &Layout,
        time: &Time,
        press: Press,
        track: u64,
        lane: usize,
        grab: Grab,
    ) -> Option<PointEdit> {
        let r = *lay.row(track)?.lanes.get(lane)?;
        let unit = lanes::unit_at(lanes::area(r), press.at.y);
        let at = (press.tick, unit);
        if press.alt {
            return Some(PointEdit::Free { drawn: Default::default(), last: at });
        }
        let t = desk.p.track(track)?;
        let l = t.automation.get(lane)?;
        Some(match grab {
            Grab::Point(i) => {
                let tick = l.points.get(i)?.tick;
                if !self.chosen.ticks.contains(&tick) {
                    self.chosen.ticks = [tick].into();
                }
                PointEdit::Move { held: lanes::indices(l, &self.chosen.ticks), lead: i, from: at, by: (0, 0.0) }
            }
            Grab::Segment(i) => {
                let bend = l.points.get(i)?.bend;
                PointEdit::Bend { index: i, from: press.at.y, start: bend, bend }
            }
            Grab::Edge { top } => lanes::scale_from(l, &lanes::spec(t, &l.target)?, &self.chosen.ticks, top)?,
            Grab::Rest => self.point_here(desk, track, lane, press.at, time, press.cmd)?,
            // Nothing to choose yet, so it can only be meant as drawing.
            Grab::Nothing if l.points.is_empty() => PointEdit::Free { drawn: Default::default(), last: at },
            Grab::Nothing => {
                desk.sel.clips.clear();
                self.chosen.ticks.clear();
                PointEdit::Choose { from: press.tick, to: press.tick }
            }
        })
    }

    /// Bring the gesture up to date, or finish it if the button is up.
    pub(super) fn carry_on(&mut self, ui: &mut Ui, desk: &mut Desk, lay: &Layout, time: &Time) {
        let Some(mut g) = self.gesture.take() else { return };
        if ui.key_pressed(Key::Escape) {
            ui.consume_key(Key::Escape);
            if let Gesture::Band { before, .. } = g {
                desk.sel.clips = before;
                desk.sel.range = None;
            }
            return;
        }
        if g.clips().is_some_and(|ids| ids.iter().any(|c| desk.p.clip(*c).is_none())) {
            return;
        }
        if let Some(at) = ui.pointer() {
            self.pull_view(ui, lay, at, &g);
            self.update(&mut g, desk, lay, time, at, ui.mods());
        }
        if ui.pointer_down() {
            self.gesture = Some(g);
        } else {
            self.finish(ui, desk, g);
        }
        ui.request_redraw();
    }

    /// Scroll while something is dragged past the edge.
    fn pull_view(&mut self, ui: &mut Ui, lay: &Layout, at: Vec2, g: &Gesture) {
        let speed = |low: f32, high: f32, v: f32| (v - high).max(0.0) + (v - low).min(0.0);
        let dt = ui.dt() * 9.0;
        let sideways = !matches!(g, Gesture::Height { .. } | Gesture::Reorder { .. });
        if sideways {
            let dx = speed(lay.lanes.x, lay.lanes.right() - 4.0, at.x).clamp(-120.0, 120.0);
            self.axis.scroll(-dx * dt);
        }
        if matches!(g, Gesture::Move { .. } | Gesture::Band { .. } | Gesture::Reorder { .. }) {
            let dy = speed(lay.lanes.y, lay.lanes.bottom(), at.y).clamp(-60.0, 60.0);
            self.scroll += dy * dt;
        }
    }

    fn update(&mut self, g: &mut Gesture, desk: &mut Desk, lay: &Layout, time: &Time, at: Vec2, m: Mods) {
        let grid = self.grid(desk);
        let now = time.tick(at.x);
        let p = &desk.p;
        let free = m.cmd;
        let snap = |t: f64| if m.cmd { t.round() as Tick } else { grid.snap(t.round() as Tick) }.max(0);
        match g {
            Gesture::Move { ids, lead, from, by, across, copy } => {
                let Some((home, c)) = p.clip(*lead) else { return };
                let first = ops::extent(p, ids).map_or(0, |e| e.0);
                *by = settle(grid, m.cmd, c.start, now - *from).max(-first);
                *copy = m.alt;
                *across = across_to(p, lay, home.id, at.y);
            }
            Gesture::Edge { lead, left, from, by, .. } => {
                let Some((_, c)) = p.clip(*lead) else { return };
                let edge = if *left { c.start } else { c.end() };
                *by = settle(grid, m.cmd, edge, now - *from);
            }
            Gesture::Fade { lead, out, seconds, .. } => {
                let Some((_, c)) = p.clip(*lead) else { return };
                *seconds = sound::fade_to(&p.tempo_map(), c, *out, if m.cmd { now } else { magnet(grid, time, now) });
            }
            Gesture::Level { from, start, db, .. } => *db = sound::pulled(*start, *from - at.y),
            Gesture::Stretch { lead, from, by, .. } => {
                let Some((_, c)) = p.clip(*lead) else { return };
                *by = sound::pull_limit(c, settle(grid, m.cmd, c.end(), now - *from));
            }
            Gesture::Draw { track, a, b, from, .. } => {
                let (a0, b0) = self.gap(p, *track, *from, *from);
                *a = a0.min(snap(now)).max(0);
                *b = b0.max(snap(now));
            }
            Gesture::Band { from, to, before } => {
                *to = (now, at.y - lay.lanes.y + self.scroll);
                let (a, b) = (from.0.min(to.0), from.0.max(to.0));
                let y = |v: f32| v - self.scroll + lay.lanes.y;
                let (top, bottom) = (y(from.1.min(to.1)), y(from.1.max(to.1)));
                let mut hit = before.clone();
                for row in lay.rows.iter().filter(|r| r.class == Class::Track && r.body().bottom() > top && r.body().y < bottom) {
                    let clips = p.track(row.track).into_iter().flat_map(|t| &t.clips);
                    hit.extend(clips.filter(|c| (c.start as f64) < b && c.end() as f64 > a).map(|c| c.id));
                }
                let range = (snap(a), snap(b));
                desk.sel.clips = hit;
                desk.sel.range = Some(range).filter(|r| r.1 > r.0);
            }
            Gesture::Loop { part, start, from, now: new } => {
                let (a, b) = *start;
                *new = match part {
                    Part::New => (snap(from.min(now)), snap(from.max(now))),
                    Part::Start => (snap(now).min(b - 1), b),
                    Part::End => (a, snap(now).max(a + 1)),
                    Part::All => {
                        let by = settle(grid, m.cmd, a, now - *from).max(-a);
                        (a + by, b + by)
                    }
                };
            }
            Gesture::Marker { index, from, tick } => {
                let Some(m) = p.markers.get(*index) else { return };
                *tick = (m.tick + settle(grid, free, m.tick, now - *from)).max(0);
            }
            Gesture::Tempo { index, from, tick } => {
                let Some(q) = p.tempo.get(*index) else { return };
                *tick = (q.tick + settle(grid, free, q.tick, now - *from)).max(1);
            }
            Gesture::Reorder { track, to } => *to = place_at(lay, *track, at.y),
            Gesture::Height { track, start, from, h } => {
                let k = match lay.row(*track).map(|r| r.class) {
                    Some(Class::Master) => 1.0,
                    Some(Class::Bus) => self.zoom * BUS_SHARE,
                    _ => self.zoom,
                };
                *h = (*start + (at.y - *from) / k).clamp(24.0, 320.0).round();
            }
            Gesture::Points { track, lane, edit } => self.update_points(edit, desk, lay, *track, *lane, (now, at), m, time),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn update_points(
        &mut self,
        edit: &mut PointEdit,
        desk: &Desk,
        lay: &Layout,
        track: u64,
        lane: usize,
        (now, at): (f64, Vec2),
        m: Mods,
        time: &Time,
    ) {
        let Some(area) = lay.row(track).and_then(|r| r.lanes.get(lane)).map(|r| lanes::area(*r)) else { return };
        let Some(t) = desk.p.track(track) else { return };
        let Some((l, spec)) = t.automation.get(lane).and_then(|l| Some((l, lanes::spec(t, &l.target)?))) else { return };
        let grid = self.grid(desk);
        let unit = lanes::unit_at(area, at.y);
        match edit {
            PointEdit::Move { lead, from, by, .. } => {
                let Some(q) = l.points.get(*lead) else { return };
                let was = spec.to_unit(q.value);
                let to = lanes::whole(&l.target, &spec, was + unit - from.1, m.cmd);
                let mut d = (settle(grid, m.cmd, q.tick, now - from.0), to - was);
                if m.shift {
                    // One direction only: the one that was moved more.
                    let dx = (now - from.0).abs() * time.scale();
                    if dx > ((unit - from.1).abs() * area.h) as f64 { d.1 = 0.0 } else { d.0 = 0 }
                }
                *by = d;
            }
            PointEdit::Add { tick, unit: u } => {
                let t = now.round().max(0.0) as Tick;
                (*tick, *u) = (if m.cmd { t } else { grid.snap(t) }, lanes::whole(&l.target, &spec, unit, m.cmd));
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
                self.chosen = Chosen { track, lane, ticks: inside.collect() };
            }
        }
    }

    fn finish(&mut self, ui: &mut Ui, desk: &mut Desk, g: Gesture) {
        let Some(name) = g.name().filter(|_| g.matters(&desk.p)) else { return };
        if let Gesture::Stretch { lead, by, .. } = g {
            // Making the sound takes a while; the song changes when it's done.
            self.stretcher.begin(ui, desk, lead, by);
            return self.stretcher.poll(ui, desk);
        }
        if let Some(clips) = desk.edit(name, |p| g.apply(p)) {
            desk.sel.clips = clips;
        }
        match &g {
            Gesture::Move { lead, .. } => {
                desk.sel.range = None;
                let on = |c: &u64| desk.p.clip(*c).map(|c| c.0.id);
                if let Some(t) = on(lead).filter(|_| desk.sel.clips.contains(lead)).or_else(|| desk.sel.clips.first().and_then(on)) {
                    desk.select_track(t);
                }
            }
            Gesture::Draw { .. } => {
                let new = desk.sel.clips.first().and_then(|c| desk.p.clip(*c)).map(|(t, c)| (t.id, c.start));
                if let Some((t, start)) = new {
                    desk.select_track(t);
                    // To hear it from the beginning, not from the click.
                    if !desk.playing() {
                        desk.locate(start);
                    }
                }
                if desk.dock == Dock::Devices {
                    desk.dock = Dock::Clip;
                }
            }
            Gesture::Points { track, lane, edit } => match edit {
                PointEdit::Move { by, .. } => {
                    self.chosen.ticks = self.chosen.ticks.iter().map(|t| (t + by.0).max(0)).collect();
                }
                PointEdit::Add { tick, .. } => {
                    self.chosen = Chosen { track: *track, lane: *lane, ticks: [*tick].into() };
                }
                PointEdit::Free { .. } => self.chosen.ticks.clear(),
                _ => {}
            },
            _ => {}
        }
    }

    // ---- things dropped here --------------------------------------------------------------

    /// Payloads held over the stage or the heads. Samples are shown as the
    /// clip they will become.
    pub(super) fn drops(&mut self, ui: &mut Ui, desk: &mut Desk, lay: &Layout, time: &Time) -> Option<Dropping> {
        let r = lay.heads.union(lay.stage());
        self.aim = None;
        if ui.files_hovering()
            && let Some(at) = ui.pointer().filter(|p| r.contains(*p))
        {
            self.aim = Some(Aim { row: aimed(lay, at.y, |c| c != Class::Master), tick: Some(self.drop_tick(desk, lay, time, at)), text: "Drop audio here" });
        }
        self.device_drops(ui, desk, lay, r);
        let d = ui.drop_target::<SamplePayload>("sample", r);
        let held = d.dropped.clone().or(d.over.clone())?;
        let sample = self.sample(desk, &held.0)?;
        let track = lay.row_at(d.pointer.y).filter(|r| r.class == Class::Track).map(|r| r.track);
        let at = self.drop_tick(desk, lay, time, d.pointer);
        let new = Dropping { track, at, name: held.0.clone(), sample, hue: desk.next_hue() };
        if d.dropped.is_none() {
            return Some(new);
        }
        let id = desk.edit("Add audio", |p| new.apply(p));
        desk.sel.clips = [id].into();
        if let Some(t) = desk.p.clip(id).map(|c| c.0.id) {
            desk.select_track(t);
        }
        None
    }

    fn drop_tick(&self, desk: &Desk, lay: &Layout, time: &Time, at: Vec2) -> Tick {
        if at.x < lay.lanes.x { desk.cursor } else { self.grid(desk).snap(time.tick(at.x) as Tick).max(0) }
    }

    /// From the project's pool or the factory; the last one is kept.
    fn sample(&mut self, desk: &Desk, name: &str) -> Option<Arc<Sample>> {
        if let Some(s) = desk.p.samples.get(name) {
            return Some(s.clone());
        }
        if self.held.as_ref().is_none_or(|h| h.0 != name) {
            self.held = innards_content::factory::get(name).map(|s| (name.to_string(), s));
        }
        self.held.as_ref().map(|h| h.1.clone())
    }

    fn device_drops(&mut self, ui: &mut Ui, desk: &mut Desk, lay: &Layout, r: Rect) {
        let d = ui.drop_target::<DevicePayload>("device", r);
        let mine = ui.drop_target::<UserDevicePayload>("own device", r);
        let effect = |id: &str| innards_devices::find(id).is_some_and(|d| d.is_effect());
        if let Some(p) = &d.over {
            self.aim = Some(device_aim(desk, lay, d.pointer.y, effect(&p.id)));
        }
        if mine.over.is_some() {
            self.aim = Some(device_aim(desk, lay, mine.pointer.y, false));
        }
        if let Some(p) = d.dropped {
            let fx = effect(&p.id);
            let aim = device_aim(desk, lay, d.pointer.y, fx);
            if fx && aim.row.is_none() {
                return desk.complain("Drop effects onto a track");
            }
            desk.sel.track = None;
            if let Some(t) = aim.row {
                desk.select_track(t);
            }
            desk.swap_stock(&p.id, p.preset.as_deref());
        }
        if let Some(p) = mine.dropped {
            self.drop_own(desk, lay, mine.pointer.y, p.0.clone());
        }
    }

    fn drop_own(&mut self, desk: &mut Desk, lay: &Layout, y: f32, path: PathBuf) {
        let name = path.file_stem().map_or(String::new(), |s| s.to_string_lossy().to_string());
        let own = Saved { name, path };
        let fx = desk.library.load_device(&own).is_ok_and(|p| !p.inputs.is_empty());
        let aim = device_aim(desk, lay, y, fx);
        if fx && aim.row.is_none() {
            return desk.complain("Drop effects onto a track");
        }
        desk.sel.track = None;
        if let Some(t) = aim.row {
            desk.select_track(t);
        }
        desk.swap_own(&own);
    }

    // ---- hints while something is going on ---------------------------------------------------

    pub(super) fn draw_hints(&mut self, ui: &mut Ui, desk: &Desk, p: &Project, lay: &Layout, time: &Time) {
        self.draw_aim(ui, lay, time);
        self.draw_scissors(ui, desk, lay, time);
        let lead_row = |id: u64| p.clip(id).and_then(|c| lay.row(c.0.id));
        match &self.gesture {
            Some(Gesture::Move { lead, by, copy, .. }) if *by != 0 || *copy => {
                let Some((home, c)) = desk.p.clip(*lead) else { return };
                let start = c.start + by;
                let row = if *copy { None } else { lead_row(*lead) }.or_else(|| lay.row(home.id));
                self.flag(ui, lay, time, row, start, &place_text(p, start));
            }
            Some(Gesture::Edge { lead, left, .. }) => {
                let Some((t, c)) = p.clip(*lead) else { return };
                let at = if *left { c.start } else { c.end() };
                let text = format!("{}  {}", place_text(p, at), length_text(p, c.len));
                self.flag(ui, lay, time, lay.row(t.id), at, &text);
            }
            Some(Gesture::Draw { a, b, .. }) => {
                let row = self.gesture_row(p, lay);
                self.flag(ui, lay, time, row, *b, &length_text(p, b - a));
            }
            Some(Gesture::Stretch { lead, by, .. }) => {
                let (Some((t, c)), Some(k)) = (p.clip(*lead), sound::ratio(&desk.p, *lead, *by)) else { return };
                let text = format!("{}  {:.0} %", length_text(p, c.len), k * 100.0);
                self.flag(ui, lay, time, lay.row(t.id), c.end(), &text);
            }
            Some(Gesture::Fade { lead, out, .. }) => {
                self.handle_flag(ui, p, lay, time, *lead, if *out { Zone::FadeOut } else { Zone::FadeIn });
            }
            Some(Gesture::Level { lead, .. }) => self.handle_flag(ui, p, lay, time, *lead, Zone::Level),
            None if self.press.is_none() => {
                if let Hit::Clip { id, zone, .. } = self.hot {
                    self.handle_flag(ui, p, lay, time, id, zone);
                }
            }
            _ => {}
        }
    }

    /// What a handle on a recording is set to, above it.
    #[allow(clippy::too_many_arguments)]
    fn handle_flag(&self, ui: &mut Ui, p: &Project, lay: &Layout, time: &Time, id: u64, zone: Zone) {
        let Some((t, c)) = p.clip(id) else { return };
        let (Content::Audio(a), Some(row)) = (&c.content, lay.row(t.id)) else { return };
        let r = clips::place(c, time, row.body());
        let (Some(h), Some(text)) = (clips::handles(c, &p.tempo_map(), time, r), sound::says(a, zone)) else { return };
        let at = sound::flag_place(&h, zone, r);
        let x = at.x.clamp(lay.lanes.x + 50.0, lay.lanes.right() - 50.0);
        value_flag(ui, vec2(x, (r.y - 1.0).max(lay.lanes.y + 22.0)), &text);
    }

    fn gesture_row<'l>(&self, p: &Project, lay: &'l Layout) -> Option<&'l Row> {
        let Some(Gesture::Draw { track, .. }) = &self.gesture else { return None };
        let new = || p.tracks.iter().rev().find(|t| t.kind == TrackKind::Instrument).map(|t| t.id);
        lay.row(track.or_else(new)?)
    }

    fn flag(&self, ui: &mut Ui, lay: &Layout, time: &Time, row: Option<&Row>, at: Tick, text: &str) {
        let Some(row) = row else { return };
        let x = time.px(at);
        let y = row.main.y.max(lay.lanes.y + 24.0);
        if x < lay.lanes.x - 1.0 || x > lay.lanes.right() + 1.0 {
            return;
        }
        ui.p.vline(x, lay.lanes.y, row.main.y, ui.p.hair(), theme::BONE.alpha(0.5));
        value_flag(ui, vec2(x.clamp(lay.lanes.x + 40.0, lay.lanes.right() - 40.0), y - 2.0), text);
    }

    fn draw_scissors(&self, ui: &mut Ui, desk: &Desk, lay: &Layout, time: &Time) {
        let m = ui.mods();
        let (Hit::Clip { track, .. }, true, None) = (self.hot, m.cmd, &self.gesture) else { return };
        let (Some(at), Some(row)) = (ui.pointer(), lay.row(track)) else { return };
        let t = time.tick(at.x) as Tick;
        let x = time.px(if m.alt { t } else { self.grid(desk).snap(t) });
        let b = row.body();
        ui.p.line(vec2(x, b.y - 2.0), vec2(x, b.bottom() + 2.0), Stroke::new(1.25, theme::DYE).dashed(3.0, 2.0));
        ui.p.icon(Icon::Scissors, vec2(x + 11.0, b.y + 9.0), 13.0, theme::DYE);
    }

    fn draw_aim(&self, ui: &mut Ui, lay: &Layout, time: &Time) {
        let Some(aim) = &self.aim else { return };
        let r = match aim.row.and_then(|t| lay.row(t)) {
            Some(row) => rect(lay.heads.x, row.main.y, lay.heads.w + lay.lanes.w, row.main.h),
            None => lay.add,
        };
        ui.p.plate(r.inset(1.0), theme::R_CONTROL, theme::DYE.alpha(0.08), 1.25, theme::DYE.alpha(0.9));
        if let Some(t) = aim.tick {
            ui.p.vline(time.px(t), r.y, r.bottom(), 1.5, theme::DYE);
        }
        let st = theme::small().color(theme::BONE);
        let w = ui.p.text_width(aim.text, &st) + 20.0;
        let label = rect(r.right() - w - 10.0, r.center().y - 11.0, w, 22.0);
        ui.p.fill(label, theme::R_CONTROL, theme::PLATE_HI.alpha(0.92));
        ui.p.text_in(label, Align::Center, aim.text, &st);
    }
}

/// Where something from the browser or the Finder would go.
#[derive(Clone, Copy, Debug)]
pub struct Aim {
    row: Option<u64>,
    tick: Option<Tick>,
    text: &'static str,
}

fn aimed(lay: &Layout, y: f32, ok: impl Fn(Class) -> bool) -> Option<u64> {
    lay.row_at(y).filter(|r| ok(r.class)).map(|r| r.track)
}

fn device_aim(desk: &Desk, lay: &Layout, y: f32, effect: bool) -> Aim {
    if effect {
        let row = aimed(lay, y, |_| true);
        return Aim { row, tick: None, text: if row.is_some() { "Add effect" } else { "Drop effects onto a track" } };
    }
    let plays = |t: &u64| desk.p.track(*t).is_some_and(|t| t.kind == TrackKind::Instrument && t.id != MASTER);
    let row = aimed(lay, y, |c| c == Class::Track).filter(plays);
    Aim { row, tick: None, text: if row.is_some() { "Play this track with it" } else { "New track" } }
}

fn point(desk: &Desk, track: u64, lane: usize, i: usize) -> Option<Tick> {
    Some(desk.p.track(track)?.automation.get(lane)?.points.get(i)?.tick)
}

/// Which track clips from `home` go to with the pointer at `y`.
fn across_to(p: &Project, lay: &Layout, home: u64, y: f32) -> Across {
    let Some(kind) = p.track(home).map(|t| t.kind) else { return Across::Same };
    if y > lay.add.y && y < lay.add.bottom() {
        return Across::New;
    }
    let like: Vec<u64> = p.tracks.iter().filter(|t| t.kind == kind).map(|t| t.id).collect();
    // The nearest track of the kind, so that others are skipped over.
    let far = |t: &u64| {
        let r = lay.row(*t).map(|r| r.all()).unwrap_or(Rect::ZERO);
        (y - y.clamp(r.y, r.bottom())).abs()
    };
    let near = (0..like.len()).min_by(|a, b| far(&like[*a]).total_cmp(&far(&like[*b])));
    let from = like.iter().position(|t| *t == home);
    match (from, near) {
        (Some(a), Some(b)) if a != b => Across::By(b as i32 - a as i32),
        _ => Across::Same,
    }
}

/// Number among its like that a dragged track gets at height `y`.
fn place_at(lay: &Layout, track: u64, y: f32) -> usize {
    let Some(class) = lay.row(track).map(|r| r.class) else { return 0 };
    let others = lay.rows.iter().filter(|r| r.class == class && r.track != track);
    others.filter(|r| y > (r.main.y + r.bottom()) * 0.5).count()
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
fn draw_line(drawn: &mut std::collections::BTreeMap<Tick, f32>, a: (f64, f32), b: (f64, f32), step: Tick) {
    let at = |t: f64| (t.max(0.0) / step as f64).round() as Tick;
    let (from, to) = (at(a.0), at(b.0));
    let n = (to - from).abs();
    for i in 0..=n {
        let k = if n == 0 { 1.0 } else { i as f32 / n as f32 };
        let t = from + (to - from).signum() * i;
        drawn.insert(t * step, a.1 + (b.1 - a.1) * k);
    }
}
