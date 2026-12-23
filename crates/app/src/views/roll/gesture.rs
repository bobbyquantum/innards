//! What the pointer does on the grid.
//!
//! A gesture keeps the notes as they were ([`Hold::before`]) and computes the
//! result anew from the way so far, so nothing adds up and Esc can take it
//! back. All of it is one undo step.

use std::collections::BTreeSet;

use innards_song::{Note, Tick};
use innards_ui::widgets::value_flag;
use innards_ui::{Cursor, Id, Response, Sense, Ui, Vec2, vec2};

use super::scene::{Geo, Hit, Part, Rows, Scene};
use super::{Face, Roll};
use crate::views::arrange::ops;
use crate::desk::Desk;
use crate::notes::{Phrase, Pick, SHORTEST, harmony};

/// How far to drag for the full range of loudness.
const LEVEL_TRAVEL: f32 = 140.0;
/// A pencil stroke shorter than this leaves the usual length.
const SLACK: f32 = 5.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// The note under the pointer leads, the others go along.
    Move { lead: usize, copy: bool },
    Stretch { lead: usize, part: Part },
    /// A new note, its end following the pointer.
    Draw,
    Band { base: Pick },
    /// Loudness by moving up and down.
    Level,
    /// Drum steps: cells filled so far.
    Paint { key: u8, vel: f32, cells: BTreeSet<Tick> },
    /// A hit was pressed; the way the pointer goes decides.
    Hit { note: usize },
    Wipe { gone: Pick },
    /// Lower lane: velocities painted over the notes passed.
    Lane { last: Vec2 },
    LaneLine,
    LaneHead,
    /// Ends of the clip and its loop, on the ruler.
    ClipEnd,
    ClipStart,
    LoopEnd,
}

pub struct Hold {
    pub act: Act,
    pub name: &'static str,
    pub key: u64,
    pub before: Phrase,
    /// Where it began: pointer, time and row.
    pub at: Vec2,
    pub tick: Tick,
    pub row: i32,
    pub changed: bool,
    /// Key heard last.
    pub heard: u8,
}

/// The button went down on the grid; nothing has moved yet.
#[derive(Clone, Copy)]
pub struct Press {
    pub hit: Option<Hit>,
    /// It was picked before: a click then picks it alone.
    was_picked: bool,
    level: bool,
    copy: bool,
}

impl Roll {
    pub(super) fn drawing(&self, face: Face) -> bool {
        if face == Face::Drums { self.prefs.paint } else { self.prefs.pencil }
    }

    pub(super) fn begin(&mut self, act: Act, name: &'static str, s: &Scene, geo: &Geo, at: Vec2) {
        let key = self.next_gesture();
        let (tick, row) = (geo.tick(at.x), geo.row_at(at.y));
        self.tools.finish();
        self.hold = Some(Hold { act, name, key, before: self.phrase(s), at, tick, row, changed: false, heard: 255 });
    }

    /// Write the state of the running gesture.
    pub(super) fn show_hold(&mut self, desk: &mut Desk, p: Phrase) {
        let Some((name, key)) = self.hold.as_ref().map(|h| (h.name, h.key)) else { return };
        if self.put(desk, name, Some(key), p)
            && let Some(h) = &mut self.hold
        {
            h.changed = true;
        }
    }

    /// Esc, or something came in between: as if it never happened.
    pub(super) fn cancel(&mut self, desk: &mut Desk) {
        let Some(h) = self.hold.take() else { return };
        self.press = None;
        if h.changed {
            desk.abort();
        }
        if let Some(p) = self.picks.get_mut(&self.clip)
            && let Some(n) = desk.p.clip(self.clip).and_then(|c| c.1.notes())
        {
            p.notes = n.clone();
            p.pick = h.before.pick;
        }
    }

    /// The button came up.
    pub(super) fn finish(&mut self, desk: &mut Desk, s: &Scene) {
        let Some(h) = self.hold.take() else { return };
        if h.changed {
            if matches!(h.act, Act::Move { .. } | Act::Stretch { .. } | Act::Draw | Act::Paint { .. }) {
                let mut p = self.phrase(s);
                p.tidy();
                self.put(desk, h.name, Some(h.key), p);
            }
            let same = desk.p.clip(self.clip).and_then(|c| c.1.notes()).is_some_and(|n| **n == h.before.notes);
            let on_clip = matches!(h.act, Act::ClipEnd | Act::ClipStart | Act::LoopEnd);
            if on_clip {
                let id = self.clip;
                desk.extend(|p| ops::settle(p, id));
            }
            desk.seal();
            if same && !on_clip {
                // Went out and came back: nothing to undo.
                desk.abort();
            }
        }
        if matches!(h.act, Act::Paint { .. }) {
            // Steps are painted, not chosen: the next tool is for all.
            self.set_pick(Pick::new());
        }
        if let (Act::Draw | Act::Stretch { .. }, Some(n)) = (&h.act, self.phrase(s).picked().next()) {
            self.prefs.len = n.len;
        }
    }

    pub(super) fn snap(&self, desk: &Desk, s: &Scene, t: Tick, free: bool) -> Tick {
        if free { t } else { desk.grid.snap(t + s.base()) - s.base() }
    }
    pub(super) fn floor(&self, desk: &Desk, s: &Scene, t: Tick) -> Tick {
        desk.grid.floor(t + s.base()) - s.base()
    }

    /// `way` ticks from `t`, landing on the grid. Small moves don't: a note
    /// off the grid stays there while it only changes its pitch.
    fn way(&self, desk: &Desk, s: &Scene, t: Tick, way: Tick, free: bool) -> Tick {
        if free || !desk.grid.on {
            return way;
        }
        if way.abs() * 2 < desk.grid.step { 0 } else { self.snap(desk, s, t + way, false) - t }
    }

    // ---- the grid -----------------------------------------------------------------------

    pub(super) fn grid_input(&mut self, ui: &mut Ui, desk: &mut Desk, geo: &Geo, face: Face, place: Id) {
        let Some(s) = Scene::of(&desk.p, self.clip) else { return };
        let id = ui.id("grid");
        // The ends of chosen notes follow a finger at once.
        let end = ui.pointer().filter(|_| ui.is_touch()).and_then(|at| geo.hit(&s, self.pick(), at)).is_some_and(|h| h.part != Part::Body);
        let resp = ui.interact(id, geo.grid, Sense::CLICK | if end { Sense::GRIP } else { Sense::DRAG } | Sense::SCROLL);
        ui.name("grid", geo.grid);
        self.pan(ui, id, &resp, geo, place, true);
        let stamping = self.tools.stamping();
        if resp.pressed {
            self.curves.let_go();
            self.press_grid(ui, desk, &s, geo, face, &resp);
        }
        if resp.drag_started && self.hold.is_none() {
            self.start_drag(ui, &s, geo, &resp);
        }
        if resp.dragging && self.hold.is_some() {
            self.auto_scroll(ui, geo, place, resp.pointer);
            self.pull(ui, desk, &s, geo, resp.pointer);
        }
        if resp.held && self.hold.as_ref().is_none_or(|h| matches!(h.act, Act::Move { .. } | Act::Draw)) {
            let sounding: Vec<u8> = desk.auditions(s.track.id).collect();
            for k in sounding {
                desk.sustain(s.track.id, k, 0.08);
            }
            ui.request_redraw();
        }
        if resp.released {
            let fresh = ui.time() - self.drew < 0.6;
            self.release_grid(desk, geo, &resp, stamping, fresh);
        }
        self.point(ui, &s, geo, face, &resp);
        self.grid_menu(ui, desk, &s, geo, &resp);
    }

    fn press_grid(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, geo: &Geo, face: Face, resp: &Response) {
        let at = resp.pointer;
        let mods = ui.mods();
        let hit = geo.hit(s, self.pick(), at);
        let was_picked = hit.is_some_and(|h| self.pick().contains(&h.note));
        self.press = Some(Press { hit, was_picked, level: mods.cmd, copy: mods.alt });
        if let Some(h) = hit {
            let n = s.notes[h.note].clone();
            self.play(desk, s, &n, 0.15);
            if self.drawing(face) && geo.rows.drums() && !mods.cmd {
                self.begin(Act::Hit { note: h.note }, "Remove steps", s, geo, at);
                return;
            }
            if mods.shift {
                let mut pick = self.pick().clone();
                if !pick.remove(&h.note) {
                    pick.insert(h.note);
                }
                self.set_pick(pick);
            } else if !was_picked {
                self.set_pick([h.note].into());
            }
            return;
        }
        let Some(key) = geo.key_at(at.y) else { return };
        if self.tools.stamping() && !geo.rows.drums() {
            let t = self.floor(desk, s, geo.tick(at.x)).max(0);
            self.stamp_chord(desk, s, key, t);
        } else if self.drawing(face) && !mods.cmd {
            if geo.rows.drums() {
                let vel = if mods.shift { 1.0 } else if mods.alt { 0.3 } else { self.prefs.vel };
                self.begin(Act::Paint { key, vel, cells: BTreeSet::new() }, "Paint steps", s, geo, at);
                self.pull(ui, desk, s, geo, at);
                self.play(desk, s, &Note { key, vel, ..Default::default() }, 0.15);
            } else {
                self.begin(Act::Draw, "Draw note", s, geo, at);
                self.drew = ui.time();
                self.add_note(desk, s, geo, at);
            }
        }
    }

    /// The note that a stroke at `at` makes.
    fn new_note(&self, desk: &Desk, s: &Scene, geo: &Geo, at: Vec2) -> Option<Note> {
        let mut key = geo.key_at(at.y)?;
        if self.prefs.in_key && !geo.rows.drums() {
            key = harmony::snap(s.key, key);
        }
        let start = self.floor(desk, s, s.fold(geo.tick(at.x))).max(0);
        let len = if geo.rows.drums() { desk.grid.step.max(SHORTEST) } else { self.prefs.len };
        Some(Note { start, len, key, vel: self.prefs.vel, ..Default::default() })
    }

    fn add_note(&mut self, desk: &mut Desk, s: &Scene, geo: &Geo, at: Vec2) {
        let Some(n) = self.new_note(desk, s, geo, at) else { return };
        self.play(desk, s, &n, 0.2);
        let mut p = self.phrase(s);
        p.add([n]);
        self.show_hold(desk, p);
    }

    fn start_drag(&mut self, ui: &mut Ui, s: &Scene, geo: &Geo, resp: &Response) {
        let Some(press) = self.press else { return };
        if self.tools.stamping() && press.hit.is_none() {
            return;
        }
        let at = resp.drag_origin();
        let (act, name) = match press.hit {
            None => {
                let base = if ui.mods().shift { self.pick().clone() } else { Pick::new() };
                (Act::Band { base }, "")
            }
            Some(_) if press.level => (Act::Level, "Change velocity"),
            Some(h) if h.part == Part::Body => {
                (Act::Move { lead: h.note, copy: press.copy }, if press.copy { "Copy notes" } else { "Move notes" })
            }
            Some(h) => (Act::Stretch { lead: h.note, part: h.part }, "Resize notes"),
        };
        self.begin(act, name, s, geo, at);
    }

    fn release_grid(&mut self, desk: &mut Desk, geo: &Geo, resp: &Response, stamping: bool, fresh: bool) {
        let press = self.press.take();
        // What was drawn last is what counts now.
        let Some(s) = Scene::of(&desk.p, self.clip) else { return };
        let act = self.hold.as_ref().map(|h| h.act.clone());
        if let Some(Act::Hit { note }) = act {
            let mut p = self.phrase(&s);
            p.pick = [note].into();
            p.delete();
            self.show_hold(desk, p);
        }
        self.finish(desk, &s);
        let Some(press) = press.filter(|_| resp.clicked && !stamping) else { return };
        match (press.hit, resp.double_clicked) {
            (Some(Hit { note, .. }), false) if press.was_picked && !press.level && act.is_none() => {
                self.set_pick([note].into());
            }
            (None, false) if act.is_none() => {
                self.set_pick(Pick::new());
                let t = self.floor(desk, &s, s.fold(geo.tick(resp.pointer.x)));
                self.set_cursor(Some(t));
            }
            // The first click of the two drew it: both meant "a note here".
            (Some(_), true) if act.is_none() && fresh && !s.sings() => {}
            (Some(Hit { note, .. }), true) if act.is_none() => {
                if self.faces.get(&s.track.id).copied().unwrap_or_default() == Face::Words || s.sings() {
                    self.words.edit(note, &s);
                } else {
                    let mut p = self.phrase(&s);
                    p.pick = [note].into();
                    p.delete();
                    self.put(desk, "Delete note", None, p);
                }
            }
            (None, true) if act.is_none() => {
                let Some(n) = self.new_note(desk, &s, geo, resp.pointer) else { return };
                self.play(desk, &s, &n, 0.25);
                let mut p = self.phrase(&s);
                p.add([n]);
                p.tidy();
                self.put(desk, "Draw note", None, p);
            }
            _ => {}
        }
    }

    // ---- while it lasts -------------------------------------------------------------------

    fn pull(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, geo: &Geo, to: Vec2) {
        let Some(h) = &self.hold else { return };
        let free = ui.mods().cmd;
        let raw = geo.tick(to.x) - h.tick;
        let d = to - h.at;
        let act = h.act.clone();
        match act {
            Act::Move { lead, copy } => {
                let Some(first) = h.before.notes.get(lead).cloned() else { return };
                let (mut dt, mut rows) = (self.way(desk, s, first.start, raw, free), geo.row_at(to.y) - h.row);
                if ui.mods().shift {
                    // Straight along one way.
                    if d.x.abs() > d.y.abs() { rows = 0 } else { dt = 0 }
                }
                let mut p = h.before.clone();
                if copy {
                    let from = p.span().map_or(0, |s| s.0);
                    let notes = p.copy();
                    p.paste(&notes, from);
                }
                let key = self.shift_rows(&mut p, s, &geo.rows, first.key, dt, rows);
                self.show_hold(desk, p);
                self.hear_move(desk, s, Note { key, ..first });
            }
            Act::Stretch { lead, part } => {
                let Some(first) = h.before.notes.get(lead) else { return };
                let mut p = h.before.clone();
                if part == Part::Start {
                    p.move_starts(self.way(desk, s, first.start, raw, free));
                } else {
                    p.move_ends(self.way(desk, s, first.end(), raw, free));
                }
                self.show_hold(desk, p);
            }
            Act::Draw => {
                let mut p = self.phrase(s);
                let Some(start) = p.picked().next().map(|n| n.start) else { return };
                let step = if free || !desk.grid.on { SHORTEST } else { desk.grid.step };
                // Counted from where the stroke began, which may be in a repeat.
                let from = self.floor(desk, s, h.tick);
                let end = if free { geo.tick(to.x) } else { self.floor(desk, s, geo.tick(to.x)) + step };
                let len = if d.x.abs() < SLACK { self.prefs.len } else { end - from };
                let len = len.clamp(step, (s.room() - start).max(step));
                p.each(|n| n.len = len);
                self.show_hold(desk, p);
            }
            Act::Band { base } => {
                let (a, b) = (h.tick.min(geo.tick(to.x)), h.tick.max(geo.tick(to.x)));
                let (lo, hi) = (h.row.min(geo.row_at(to.y)), h.row.max(geo.row_at(to.y)));
                let inside = |n: &Note| {
                    let row = geo.rows.row(n.key).is_some_and(|r| (lo..=hi).contains(&r));
                    row && n.start < b && n.end() > a
                };
                let mut pick = base;
                pick.extend(s.notes.iter().enumerate().filter(|(_, n)| inside(n)).map(|(i, _)| i));
                self.set_pick(pick);
            }
            Act::Level => {
                let by = -d.y / LEVEL_TRAVEL * if ui.mods().shift { 0.2 } else { 1.0 };
                let mut p = h.before.clone();
                p.louder(by);
                let now = p.picked().map(|n| n.vel).fold(0.0, f32::max);
                self.show_hold(desk, p);
                value_flag(ui, to - vec2(0.0, 12.0), &format!("{:.0} %", now * 100.0));
            }
            Act::Hit { note } => {
                if d.len() < 4.0 {
                    return;
                }
                let sideways = d.x.abs() > d.y.abs();
                let picked = h.before.pick.contains(&note);
                let Some(h) = &mut self.hold else { return };
                if sideways {
                    h.act = Act::Wipe { gone: [note].into() };
                } else {
                    (h.act, h.name) = (Act::Level, "Change velocity");
                    if !picked {
                        h.before.pick = [note].into();
                    }
                }
                self.pull(ui, desk, s, geo, to);
            }
            Act::Paint { key, vel, mut cells } => {
                let step = desk.grid.step.max(SHORTEST);
                let cell = |x: f32| (geo.tick(x) + s.base()).div_euclid(step) * step - s.base();
                let (a, b) = (cell(h.at.x.min(to.x)), cell(h.at.x.max(to.x)));
                let mut t = a;
                while t <= b {
                    cells.insert(s.fold(t));
                    t += step;
                }
                let mut p = h.before.clone();
                let busy = |t: Tick| h.before.notes.iter().any(|n| n.key == key && (n.start - t).abs() < step / 2);
                let new: Vec<Note> = cells
                    .iter()
                    .filter(|t| **t >= 0 && !busy(**t))
                    .map(|t| Note { start: *t, len: step, key, vel, ..Default::default() })
                    .collect();
                p.add(new);
                if let Some(Hold { act: Act::Paint { cells: c, .. }, .. }) = &mut self.hold {
                    *c = cells;
                }
                self.show_hold(desk, p);
            }
            Act::Wipe { mut gone } => {
                let (a, b) = (h.at.x.min(to.x), h.at.x.max(to.x));
                let Some(key) = geo.rows.key(h.row) else { return };
                for (i, n) in h.before.notes.iter().enumerate().filter(|(_, n)| n.key == key) {
                    let shifts = std::iter::once(0).chain(s.repeats(geo.tick(a), geo.tick(b)));
                    if shifts.filter_map(|d| geo.note(n, d)).any(|r| r.x < b && r.right() > a) {
                        gone.insert(i);
                    }
                }
                let mut p = h.before.clone();
                p.pick = gone.clone();
                p.delete();
                if let Some(h) = &mut self.hold {
                    h.act = Act::Wipe { gone };
                }
                self.show_hold(desk, p);
            }
            _ => {}
        }
    }

    /// Move picked notes by ticks and rows. Returns where `lead` ends up.
    pub(super) fn shift_rows(&self, p: &mut Phrase, s: &Scene, rows: &Rows, lead: u8, dt: Tick, by: i32) -> u8 {
        match rows {
            Rows::Keys(_) if self.prefs.in_key && by != 0 => {
                let to = harmony::snap(s.key, (lead as i32 + by).clamp(0, 127) as u8);
                let steps = harmony::degree(s.key, to) - harmony::degree(s.key, lead);
                p.shift(dt, 0);
                p.transpose_in(s.key, steps);
                harmony::step(s.key, lead, steps)
            }
            Rows::Keys(_) => {
                let (lo, hi) = p.keys().unwrap_or((lead, lead));
                p.shift(dt, by);
                (lead as i32 + by.clamp(-(lo as i32), 127 - hi as i32)) as u8
            }
            Rows::Sounds(_) => {
                p.shift(dt, 0);
                let at = |k: u8| rows.row(k).unwrap_or(0);
                let lo = p.picked().map(|n| at(n.key)).min().unwrap_or(0);
                let hi = p.picked().map(|n| at(n.key)).max().unwrap_or(0);
                let by = by.clamp(-lo, rows.count() as i32 - 1 - hi);
                let to = |k: u8| rows.key(at(k) + by).unwrap_or(k);
                p.each(|n| n.key = to(n.key));
                to(lead)
            }
        }
    }

    /// Sound the leading note whenever its pitch changes.
    fn hear_move(&mut self, desk: &mut Desk, s: &Scene, n: Note) {
        let Some(h) = &mut self.hold else { return };
        let was = if h.heard == 255 {
            match h.act {
                Act::Move { lead, .. } => h.before.notes.get(lead).map_or(n.key, |n| n.key),
                _ => n.key,
            }
        } else {
            h.heard
        };
        h.heard = n.key;
        if was != n.key {
            desk.let_go(s.track.id, s.sounding(was));
            self.play(desk, s, &n, 0.15);
        }
    }

    // ---- moving the view --------------------------------------------------------------------

    /// Scroll, ⌘-scroll and pinch (time), ⌥-scroll (rows).
    pub(super) fn pan(&mut self, ui: &mut Ui, id: Id, resp: &Response, geo: &Geo, place: Id, both: bool) {
        let mut d = ui.scroll_on(id) + ui.middle_drag(id);
        let pinch = ui.pinch_on(id);
        let mods = ui.mods();
        if d == Vec2::ZERO && pinch == 1.0 {
            return;
        }
        let which = geo.rows.drums() as usize;
        let Some(look) = self.looks.get_mut(&place) else { return };
        look.goal = None;
        look.away = true;
        let x = resp.pointer.x - geo.grid.x;
        let y = geo.grid.bottom() - resp.pointer.y;
        let turn = (if d.y != 0.0 { d.y } else { d.x } * 0.006).exp();
        if pinch != 1.0 && ui.is_pinch_upright() {
            look.y[which].zoom_at(y, pinch);
        } else if pinch != 1.0 {
            look.x.zoom_at(x, pinch);
        }
        if ui.is_touch() {
            // The switches in place of keys are for what is dragged.
            look.x.scroll(d.x);
            look.y[which].scroll(-d.y);
        } else if mods.alt {
            look.y[which].zoom_at(y, turn);
        } else if mods.cmd {
            look.x.zoom_at(x, turn);
        } else {
            if (mods.shift || !both) && d.x == 0.0 {
                d = vec2(d.y, 0.0);
            }
            look.x.scroll(d.x);
            look.y[which].scroll(-d.y);
        }
        ui.request_redraw();
    }

    /// Dragging beyond the edge brings more into view.
    fn auto_scroll(&mut self, ui: &mut Ui, geo: &Geo, place: Id, p: Vec2) {
        let over = |v: f32, lo: f32, hi: f32| if v < lo { v - lo } else if v > hi { v - hi } else { 0.0 };
        let g = geo.grid;
        let d = vec2(over(p.x, g.x, g.right()), over(p.y, g.y, g.bottom()));
        if d == Vec2::ZERO {
            return;
        }
        let k = 12.0 * ui.dt();
        let limit = |v: f32| v.clamp(-90.0, 90.0) * k;
        let which = geo.rows.drums() as usize;
        if let Some(look) = self.looks.get_mut(&place) {
            look.x.scroll(-limit(d.x));
            look.y[which].scroll(limit(d.y));
        }
        ui.request_redraw();
    }

    fn point(&mut self, ui: &mut Ui, s: &Scene, geo: &Geo, face: Face, resp: &Response) {
        let mods = ui.mods();
        let shape = match &self.hold {
            Some(h) if resp.held => match h.act {
                Act::Move { copy: true, .. } => Cursor::Copy,
                Act::Move { .. } => Cursor::Grabbing,
                Act::Stretch { .. } | Act::Draw => Cursor::ResizeX,
                Act::Level => Cursor::ResizeY,
                _ => Cursor::Crosshair,
            },
            _ if !resp.hovered => return,
            _ => match geo.hit(s, self.pick(), resp.pointer) {
                Some(_) if self.drawing(face) && geo.rows.drums() => Cursor::Pointer,
                Some(_) if mods.cmd => Cursor::ResizeY,
                Some(h) if h.part != Part::Body => Cursor::ResizeX,
                Some(_) if mods.alt => Cursor::Copy,
                Some(_) => Cursor::Grab,
                None if self.drawing(face) || self.tools.stamping() => Cursor::Crosshair,
                None => Cursor::Default,
            },
        };
        ui.set_cursor(shape);
    }
}
