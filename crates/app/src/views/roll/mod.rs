//! The note editor: piano roll, drum grid and lyrics are three faces of it.
//!
//! [`Roll::show`] fills any rectangle, from the dock to the whole stage.
//! Per frame: controls and gestures first, then the notes as they are now.

mod commands;
mod curve;
mod draw;
mod gesture;
mod info;
mod keys;
mod lane;
mod others;
mod ruler;
mod scene;
mod sounds;
mod toolbar;
mod tools;
mod words;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;

use innards_song::{Content, Event, Note, PPQ, Tick};
use innards_ui::widgets::{Axis, Button, splitter};
use innards_ui::{Icon, Id, Key, Rect, Ui, theme};

use crate::desk::{Desk, Place};
use crate::notes::{Phrase, Pick, harmony};
use scene::{Geo, Rows, Scene};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Face {
    #[default]
    Notes,
    Drums,
    Words,
}

/// What is chosen in a clip.
struct Picked {
    /// The list that `pick` counts in.
    notes: Arc<Vec<Note>>,
    pick: Pick,
    /// Where paste, step input and chords go.
    cursor: Option<Tick>,
}

/// The visible part, for each place the clip is shown at.
#[derive(Clone, Copy)]
struct Look {
    x: Axis,
    /// Keys, and drum rows.
    y: [Axis; 2],
    /// Which of them were set up.
    fitted: [bool; 2],
    /// How high the grid was.
    h: f32,
    /// Moving there.
    goal: Option<(Axis, Axis)>,
    /// Scrolled away from the playhead by hand.
    away: bool,
}

/// Switches that stay as they are from clip to clip.
struct Prefs {
    /// Draw instead of select.
    pencil: bool,
    /// The pencil was taken up because there was nothing to select yet.
    eager: bool,
    /// The same for the drum grid, where it's the usual thing to do.
    paint: bool,
    /// Moves stay in the song's key.
    in_key: bool,
    /// Show the other tracks' notes.
    others: bool,
    /// Hear what is touched.
    hear: bool,
    /// Live notes are written at the cursor.
    step: bool,
    /// Height of the lower lane, full size and in the dock.
    lane: [f32; 2],
    tools: bool,
    /// Length and loudness of the next note.
    len: Tick,
    vel: f32,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            pencil: false,
            eager: false,
            paint: true,
            in_key: false,
            others: true,
            hear: true,
            step: false,
            lane: [104.0, 56.0],
            tools: false,
            len: PPQ / 2,
            vel: 0.8,
        }
    }
}

#[derive(Default)]
pub struct Roll {
    looks: HashMap<Id, Look>,
    picks: HashMap<u64, Picked>,
    /// By track, once the user chose one.
    faces: HashMap<u64, Face>,
    sounds: HashMap<u64, sounds::Sounds>,
    others: others::Others,
    prefs: Prefs,
    tools: tools::Tools,
    words: words::Words,
    curves: curve::Curves,
    info: info::Info,
    hold: Option<gesture::Hold>,
    press: Option<gesture::Press>,
    /// When the pencil went down last.
    drew: f64,
    /// Drum whose menu is open.
    menu_row: Option<u8>,
    /// The clip where one row is alone, and its notes before that.
    soloed: Option<(u64, Arc<Vec<Note>>)>,
    /// Key played on the drawn keyboard.
    keyed: Option<u8>,
    stepping: commands::Stepping,
    gestures: u64,
    /// Keys go here rather than to other views on the stage.
    keyboard: bool,
    was_down: bool,
    /// Fit asked for by a button or a key, done once the size is known.
    want_fit: bool,
    /// Grid that the open tool last worked with.
    live_step: Tick,
    /// Key of the look drawn last.
    shown: Option<Id>,
    clip: u64,
    /// Everything as drawn last, for tests.
    geo: Option<Geo>,
}

/// Where the parts are in this frame.
struct Plan {
    head: Rect,
    panel: Rect,
    words: Rect,
    /// Chooses what the lane shows.
    bar: Rect,
    lane: Rect,
    lane_head: Rect,
    ruler: Rect,
    corner: Rect,
    keys: Rect,
    grid: Rect,
    small: bool,
}

impl Roll {
    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, clip: u64) {
        self.frame(ui, desk, r, None, clip);
    }

    /// In the dock, with the controls in `head` beside the tabs.
    pub fn dock(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, head: Rect, clip: u64) {
        self.frame(ui, desk, r, Some(head), clip);
    }

    /// The middle of a key's row at a time, for tests elsewhere.
    #[cfg(test)]
    pub fn place_of(&self, t: innards_song::Tick, key: u8) -> Option<innards_ui::Vec2> {
        let g = self.geo.as_ref()?;
        Some(innards_ui::vec2(g.px(t), g.row_y(g.rows.row(key)?) + g.row_h() * 0.5))
    }

    /// Esc has something to do here before it goes up a level.
    pub fn wants_escape(&self) -> bool {
        self.hold.is_some()
            || self.tools.is_busy()
            || self.curves.is_busy()
            || (self.prefs.pencil && !self.prefs.eager)
            || self.prefs.step
            || self.picks.get(&self.clip).is_some_and(|p| !p.pick.is_empty())
    }

    fn frame(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, head: Option<Rect>, clip: u64) {
        let Some(s) = Scene::of(&desk.p, clip) else {
            self.hold = None;
            return;
        };
        self.keep_up(desk, &s);
        // Whoever works in a clip doesn't want to lose it to the playhead.
        if self.find_keyboard(ui, desk, r, head) && desk.sel.clips.is_empty() {
            desk.sel.clips = [clip].into();
        }
        let kit = self.sounds.entry(clip).or_default().look(&s.track, &s.notes);
        let own = match (kit, s.sings()) {
            (true, _) => Face::Drums,
            (_, true) => Face::Words,
            _ => Face::Notes,
        };
        let mut face = self.faces.get(&s.track.id).copied().unwrap_or(own);
        let plan = self.plan(ui, r, head, face);
        let free = self.toolbar(ui, desk, &s, plan.head, plan.small, &mut face);
        self.elsewhere(ui, desk, &s, free, head.is_some());
        if self.keyboard {
            self.escape(ui, desk);
            self.commands(ui, desk, &s, face);
        } else if self.offer_quantise(ui, desk, &s) {
            self.keyboard = true;
        }
        let place = ui.id(("roll", clip));
        self.shown = Some(place);
        let Some(s) = Scene::of(&desk.p, clip) else { return };
        let geo = self.look(ui, desk, &s, place, &plan, face);
        if std::mem::take(&mut self.want_fit) {
            self.fit(&s, plan.grid.w, plan.grid.h, place, face, plan.small, ui.is_touch());
            ui.request_redraw();
        }
        self.step_input(desk, &s);
        if self.prefs.tools {
            self.panel(ui, desk, &geo, plan.panel, face, plan.small);
        }
        if face == Face::Words {
            self.words_strip(ui, desk, plan.words);
        }
        ui.scope(place, |ui| {
            self.grid_input(ui, desk, &geo, face, place);
            self.ruler_input(ui, desk, &geo, plan.ruler, place);
            self.curve_bar(ui, desk, &s, plan.bar);
            let shown = self.curves.shown(&s.track).cloned();
            match &shown {
                Some(target) => self.curve_input(ui, desk, &geo, plan.lane, place, target),
                None => self.lane_input(ui, desk, &geo, plan.lane, place),
            }
            let Some(s) = Scene::of(&desk.p, clip) else { return };
            self.keep_up(desk, &s);
            // Gestures may have scrolled.
            let geo = self.geometry(&s, place, &plan, face, desk.grid.step);
            self.draw(ui, desk, &s, &geo, &plan, face);
            self.syllable(ui, desk, &s, &geo);
            self.keys(ui, desk, &s, &geo, &plan, place);
            self.geo = Some(geo);
        });
    }

    fn plan(&mut self, ui: &mut Ui, r: Rect, head: Option<Rect>, face: Face) -> Plan {
        let small = r.h < 420.0;
        let mut r = r;
        let head = head.unwrap_or_else(|| r.take_top(40.0));
        let panel = if self.prefs.tools { r.take_right(if small { 232.0 } else { 244.0 }) } else { Rect::ZERO };
        let words = if face == Face::Words { r.take_bottom(if small { 30.0 } else { 36.0 }) } else { Rect::ZERO };
        let side = match (face, small) {
            (Face::Drums, false) => 148.0,
            (Face::Drums, true) => 132.0,
            (_, false) => 56.0,
            (_, true) => 48.0,
        };
        let h = &mut self.prefs.lane[small as usize];
        const BAR: f32 = 22.0;
        let most = (r.h - 90.0 - BAR).max(30.0);
        *h = h.clamp(30.0, most);
        let mut lane = r.take_bottom(*h);
        let bar = r.take_bottom(BAR);
        let gap = r.take_bottom(5.0);
        splitter(ui, ("lane", small), gap, h, 30.0..=most, true);
        let lane_head = lane.take_left(side);
        let mut ruler = r.take_top(if small { 20.0 } else { 24.0 });
        let corner = ruler.take_left(side);
        let keys = r.take_left(side);
        Plan { head, panel, words, bar, lane, lane_head, ruler, corner, keys, grid: r, small }
    }

    // ---- selection --------------------------------------------------------------------

    /// Follow changes made elsewhere: undo, other views.
    fn keep_up(&mut self, desk: &mut Desk, s: &Scene) {
        if self.clip != s.id {
            if self.clip != 0 {
                desk.seal();
            }
            self.hold = None;
            self.press = None;
            self.tools.leave();
            self.words.leave();
            self.curves.let_go();
            self.info.leave();
            self.clip = s.id;
            // In an empty clip there is nothing to do but draw.
            if s.notes.is_empty() {
                self.prefs.eager |= !self.prefs.pencil;
                self.prefs.pencil = true;
            } else if std::mem::take(&mut self.prefs.eager) {
                self.prefs.pencil = false;
            }
        }
        let fresh = || Picked { notes: s.notes.clone(), pick: Pick::new(), cursor: None };
        let p = self.picks.entry(s.id).or_insert_with(fresh);
        if !Arc::ptr_eq(&p.notes, &s.notes) {
            p.pick = follow(&p.notes, &p.pick, &s.notes);
            p.notes = s.notes.clone();
            self.tools.note_change();
        }
    }

    fn pick(&self) -> &Pick {
        static NONE: Pick = Pick::new();
        self.picks.get(&self.clip).map_or(&NONE, |p| &p.pick)
    }
    fn set_pick(&mut self, pick: Pick) {
        if let Some(p) = self.picks.get_mut(&self.clip)
            && p.pick != pick
        {
            p.pick = pick;
            // Tools begin anew with the new choice.
            self.tools.note_change();
        }
    }
    fn phrase(&self, s: &Scene) -> Phrase {
        Phrase::new(s.notes.to_vec(), self.pick().clone())
    }

    /// Put changed notes into the clip: part of the gesture `key`, or a step
    /// of its own. Returns whether anything is different.
    fn put(&mut self, desk: &mut Desk, name: &str, key: Option<u64>, p: Phrase) -> bool {
        self.put_with(desk, name, key, p, |_| {})
    }

    fn put_with(
        &mut self,
        desk: &mut Desk,
        name: &str,
        key: Option<u64>,
        p: Phrase,
        also: impl FnOnce(&mut innards_song::Clip),
    ) -> bool {
        let clip = self.clip;
        let Some(old) = desk.p.clip(clip).and_then(|c| c.1.notes().cloned()) else { return false };
        let Some(picked) = self.picks.get_mut(&clip) else { return false };
        picked.pick = p.pick;
        if *old == p.notes {
            return false;
        }
        let notes = Arc::new(p.notes);
        picked.notes = notes.clone();
        drop(old);
        // A tool that is open goes on from these; it doesn't take them back.
        self.tools.note_change();
        let change = |p: &mut innards_song::Project| {
            if let Some(c) = p.clip_mut(clip) {
                c.content = Content::Notes(notes);
                also(c);
            }
        };
        match key {
            Some(k) => desk.drag(name, k, change),
            None => desk.edit(name, change),
        }
        true
    }

    fn next_gesture(&mut self) -> u64 {
        self.gestures += 1;
        crate::desk::id_of(&("roll", self.gestures))
    }

    /// Where pasted and played notes go: the cursor, or behind the last note.
    fn cursor(&self, s: &Scene) -> Tick {
        let set = self.picks.get(&s.id).and_then(|p| p.cursor);
        set.unwrap_or_else(|| {
            let end = s.notes.iter().map(|n| n.end()).max();
            end.map_or(s.window().0, |e| (e + s.base() + s.bar - 1).div_euclid(s.bar) * s.bar - s.base())
        })
    }
    fn set_cursor(&mut self, t: Option<Tick>) {
        if let Some(p) = self.picks.get_mut(&self.clip) {
            p.cursor = t.map(|t| t.max(0));
        }
    }

    // ---- sound -------------------------------------------------------------------------

    /// Let a note be heard, sung if it has words.
    fn play(&self, desk: &mut Desk, s: &Scene, n: &Note, seconds: f32) {
        if !self.prefs.hear || s.track.instrument.is_none() {
            return;
        }
        let syllable = match n.lyric.as_str() {
            "" | "-" => 0,
            w => innards_dsp::syllable_ids(&[w]).first().copied().unwrap_or(0),
        };
        let on = Event::NoteOn { key: s.sounding(n.key), velocity: n.vel, syllable, slide: false };
        desk.strike(s.track.id, on, seconds);
    }

    /// The editor stays with the clip one works on. When the song has moved on
    /// to another one of the track, that is a click away.
    fn elsewhere(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, mut free: Rect, docked: bool) {
        let now = desk.now() as Tick;
        let on = |c: &innards_song::Clip| c.start <= now && now < c.end();
        if !desk.playing() || desk.is_recording() || on(&s.clip) || free.w < 110.0 {
            return;
        }
        let Some(c) = s.track.clips.iter().find(|c| on(c) && c.notes().is_some()) else { return };
        let text = format!("Playing: {}", c.name);
        let b = Button::new(&text).id("elsewhere").with_icon(Icon::Play).hue(s.hue);
        let b = b.tip("Go along", "Shows the clip that plays now. The editor stays with a clip once you click into it.");
        free.take_right(8.0);
        let w = b.width(ui, free.h).min(free.w - 8.0);
        if b.show(ui, free.take_right(w)).clicked {
            if docked {
                // With no clip chosen the dock follows the song.
                desk.sel.clips.clear();
            } else {
                desk.go([Place::Clip(c.id)]);
            }
        }
    }

    // ---- keys and focus -----------------------------------------------------------------

    /// In the dock, keys belong to the view that was clicked last. Returns
    /// whether the dock's editor was clicked just now.
    fn find_keyboard(&mut self, ui: &mut Ui, desk: &Desk, r: Rect, head: Option<Rect>) -> bool {
        let mut touched = false;
        let down = ui.pointer_down();
        if head.is_none() || desk.dock_alone {
            self.keyboard = true;
        } else if down && !self.was_down && !ui.any_popup_open() && !desk.is_aside(ui.pointer()) {
            let inside = |p| r.contains(p) || head.is_some_and(|h| h.contains(p));
            self.keyboard = ui.pointer().is_some_and(inside);
            touched = ui.pointer().is_some_and(|p| r.contains(p));
        }
        self.was_down = down;
        touched
    }

    fn escape(&mut self, ui: &mut Ui, desk: &mut Desk) {
        if ui.any_popup_open() || ui.is_typing() || !self.wants_escape() || !ui.key_pressed(Key::Escape) {
            return;
        }
        ui.consume_key(Key::Escape);
        ui.request_redraw();
        if self.hold.is_some() {
            self.cancel(desk);
        } else if self.curves.is_busy() {
            self.curves.escape();
        } else if self.tools.is_busy() {
            self.revert_tool(desk);
        } else if self.prefs.pencil {
            self.prefs.pencil = false;
        } else if !self.pick().is_empty() {
            self.set_pick(Pick::new());
        } else {
            self.prefs.step = false;
        }
    }

    // ---- the visible part --------------------------------------------------------------

    fn look(&mut self, ui: &mut Ui, desk: &Desk, s: &Scene, place: Id, plan: &Plan, face: Face) -> Geo {
        let which = (face == Face::Drums) as usize;
        let rows = self.rows(s, face);
        let grid = plan.grid;
        let look = self.looks.entry(place).or_insert_with(|| Look {
            x: fit_time(s, grid.w),
            y: [Axis::new(14.0, 5.0, 40.0), Axis::new(24.0, 14.0, 72.0)],
            fitted: [false; 2],
            h: grid.h,
            goal: None,
            away: false,
        });
        if !look.fitted[which] {
            look.fitted[which] = true;
            look.y[which] = fit_rows(look.y[which], s, &rows, grid.h, plan.small, ui.is_touch());
        }
        // A splitter moved or a tablet was turned: what was in the middle stays.
        if look.h != grid.h && which == 0 {
            let shift = |y: &mut Axis| y.start += (look.h - grid.h) as f64 / y.scale / 2.0;
            shift(&mut look.y[0]);
            look.goal.iter_mut().for_each(|g| shift(&mut g.1));
        }
        look.h = grid.h;
        if let Some((x, y)) = look.goal {
            let k = 1.0 - (-18.0 * ui.dt() as f64).exp();
            let near = glide(&mut look.x, &x, k) & glide(&mut look.y[which], &y, k);
            if near {
                look.goal = None;
            }
            ui.request_redraw();
        }
        self.follow(desk, s, place, grid.w);
        let geo = self.geometry(s, place, plan, face, desk.grid.step);
        Geo { slack: crate::views::arrange::time_slack(ui), ..geo }
    }

    fn rows(&self, s: &Scene, face: Face) -> Rows {
        match (face, self.sounds.get(&s.id)) {
            (Face::Drums, Some(d)) => Rows::Sounds(d.rows()),
            _ => Rows::Keys(s.key),
        }
    }

    /// The view kept within what there is to see.
    fn geometry(&mut self, s: &Scene, place: Id, plan: &Plan, face: Face, cell: Tick) -> Geo {
        let which = (face == Face::Drums) as usize;
        let rows = self.rows(s, face);
        let grid = plan.grid;
        let Some(look) = self.looks.get_mut(&place) else {
            return Geo { grid, x: Axis::new(0.1, 0.01, 2.0), y: Axis::new(14.0, 5.0, 40.0), rows, cell, slack: 0.0 };
        };
        let (a, b) = s.window();
        let last = s.notes.iter().map(|n| n.end()).max().unwrap_or(0).max(b);
        let margin = 14.0 / look.x.scale;
        let end = (last + s.bar) as f64 + margin;
        look.x.min_scale = (grid.w as f64 / (end + margin) * 0.9).min(0.05);
        look.x.limit(grid.w, a.min(0) as f64 - margin, end);
        let n = rows.count() as f64;
        let y = &mut look.y[which];
        let empty = grid.h as f64 / y.scale - n;
        if empty > 0.0 {
            // Few rows hang from the top.
            y.start = -empty;
        } else {
            y.limit(grid.h, 0.0, n);
        }
        Geo { grid, x: look.x, y: *y, rows, cell, slack: 0.0 }
    }

    /// Turn the page when the playhead leaves it.
    fn follow(&mut self, desk: &Desk, s: &Scene, place: Id, w: f32) {
        let Some(look) = self.looks.get_mut(&place) else { return };
        let now = desk.now() - s.base() as f64;
        let x = look.x.px(now);
        if !desk.playing() || (0.0..w * 0.97).contains(&x) {
            look.away = false;
            return;
        }
        let (a, b) = s.window();
        let outside = now < a as f64 || now >= b as f64;
        if !desk.follow || self.hold.is_some() || outside || look.away || look.goal.is_some() {
            return;
        }
        let mut to = look.x;
        to.start = now - 14.0 / to.scale;
        // Straight back at a loop; gliding would never catch up otherwise.
        look.x.start = to.start;
    }

    /// Show the whole loop or clip with all its notes.
    #[allow(clippy::too_many_arguments)]
    fn fit(&mut self, s: &Scene, plan_w: f32, plan_h: f32, place: Id, face: Face, small: bool, finger: bool) {
        let which = (face == Face::Drums) as usize;
        let rows = self.rows(s, face);
        let Some(look) = self.looks.get_mut(&place) else { return };
        let (a, b) = s.window();
        let mut x = look.x;
        let pad = 28.0;
        x.scale = ((plan_w - pad) as f64 / (b - a).max(1) as f64).clamp(x.min_scale, x.max_scale);
        x.start = a as f64 - 0.5 * pad as f64 / x.scale;
        let y = fit_rows(look.y[which], s, &rows, plan_h, small, finger);
        look.goal = Some((x, y));
    }

    // ---- drawing -----------------------------------------------------------------------

    fn draw(&mut self, ui: &mut Ui, desk: &Desk, s: &Scene, geo: &Geo, plan: &Plan, face: Face) {
        let hair = ui.p.hair();
        self.draw_grid(ui, desk, s, geo, face);
        self.draw_ruler(ui, s, geo, plan);
        match self.curves.shown(&s.track).cloned() {
            Some(target) => self.draw_curve(ui, desk, s, geo, plan, &target),
            None => self.draw_lane(ui, desk, s, geo, plan),
        }
        for (top, bottom) in [(plan.ruler.y, plan.keys.bottom()), (plan.lane.y, plan.lane.bottom())] {
            ui.p.vline(plan.keys.right(), top, bottom, hair, theme::EDGE);
        }
        ui.p.hline(plan.bar.x, plan.bar.right(), plan.lane.y, hair, theme::EDGE);
        ui.p.hline(plan.corner.x, plan.ruler.right(), plan.ruler.bottom(), hair, theme::EDGE);
        if desk.playing() {
            ui.request_redraw();
        }
    }
}

/// Where the picked notes of `old` are in `new`. What is nowhere to be found
/// was changed: then the notes that are new are the ones.
fn follow(old: &[Note], pick: &Pick, new: &[Note]) -> Pick {
    if pick.is_empty() {
        return Pick::new();
    }
    type Place = (Tick, u8, Tick);
    let place = |n: &Note| -> Place { (n.start, n.key, n.len) };
    let mut at: HashMap<Place, Vec<usize>> = HashMap::new();
    for (i, n) in new.iter().enumerate().rev() {
        at.entry(place(n)).or_default().push(i);
    }
    let mut out = Pick::new();
    let mut lost = false;
    for i in pick {
        let found = old.get(*i).and_then(|n| at.get_mut(&place(n))).and_then(|v| v.pop());
        lost |= found.is_none();
        out.extend(found);
    }
    if lost {
        let had: std::collections::HashSet<Place> = old.iter().map(place).collect();
        out.extend(new.iter().enumerate().filter(|(_, n)| !had.contains(&place(n))).map(|(i, _)| i));
    }
    out
}

/// The loop or clip, but no more than four bars, with a glimpse of what
/// follows.
fn fit_time(s: &Scene, w: f32) -> Axis {
    let mut x = Axis::new(0.1, 0.01, 2.0);
    let (a, b) = s.focus();
    let full = b - a;
    let shown = full.min(4 * s.bar).max(s.beat);
    let more = if shown < s.clip.len { 1.12 } else { 1.0 };
    x.scale = ((w - 28.0).max(50.0) as f64 / (shown as f64 * more)).clamp(x.min_scale, x.max_scale);
    x.start = a as f64 - 14.0 / x.scale;
    x
}

/// Basses are written two octaves further down.
fn plays_low(t: &innards_song::Track) -> bool {
    let bass = |s: &str| s.to_lowercase().contains("bass");
    let device = |d: &innards_song::Device| bass(&d.patch.meta.category) || bass(&d.name) || d.preset.as_deref().is_some_and(bass);
    t.instrument.as_ref().is_some_and(device)
}

/// All rows that have notes, at a comfortable height: more for a finger.
fn fit_rows(mut y: Axis, s: &Scene, rows: &Rows, h: f32, small: bool, finger: bool) -> Axis {
    if rows.drums() {
        let n = rows.count().max(1) as f64;
        let least = if finger { 26.0 } else if small { 16.0 } else { 22.0 };
        y.scale = (h as f64 / n).clamp(least, if small { 30.0 } else { 64.0 });
        // If there isn't room for all, those that are played.
        let last = s.notes.iter().filter_map(|n| rows.row(n.key)).max().filter(|_| finger);
        let seen = h as f64 / y.scale;
        y.start = last.map_or(0.0, |l| (l as f64 + 1.5 - seen).min(n - seen).max(0.0));
        return y;
    }
    let lo = s.notes.iter().map(|n| n.key).min();
    let hi = s.notes.iter().map(|n| n.key).max();
    let middle = harmony::nearest_tone(s.key, if plays_low(&s.track) { 36 } else { 60 }, 0);
    let (lo, hi) = (lo.unwrap_or(middle.saturating_sub(5)) as f64, hi.unwrap_or(middle + 12) as f64 + 1.0);
    let least = if finger { 14.0 } else if small { 7.0 } else { 13.0 };
    y.scale = (h as f64 / (hi - lo + 5.0)).clamp(least, if small && !finger { 15.0 } else { 20.0 }).round();
    y.start = (lo + hi) / 2.0 - h as f64 / y.scale / 2.0;
    if (hi - lo) * y.scale > h as f64 {
        // Too much for the view: from the first notes on.
        let first = s.notes.iter().min_by_key(|n| n.start).map_or(lo, |n| n.key as f64);
        y.start = (first - h as f64 / y.scale / 2.0).clamp(lo - 2.0, hi + 2.0 - h as f64 / y.scale);
    }
    y
}

/// A step towards `to`; true when arrived.
fn glide(a: &mut Axis, to: &Axis, k: f64) -> bool {
    a.start += (to.start - a.start) * k;
    a.scale = (a.scale.ln() + (to.scale.ln() - a.scale.ln()) * k).exp();
    let near = ((a.start - to.start) * to.scale).abs() < 0.3 && (a.scale / to.scale - 1.0).abs() < 5e-4;
    if near {
        (a.start, a.scale) = (to.start, to.scale);
    }
    near
}
