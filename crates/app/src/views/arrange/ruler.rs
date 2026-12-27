//! Above the tracks: the whole song in small, markers, tempo, bars with the
//! loop range. In the corner the tools of the view.

use innards_song::{PPQ, Project, Tick};
use innards_ui::theme;
use innards_ui::widgets::{Button, MenuRow, NumberField, Unit, ValueRange, value_flag};
use innards_ui::{Align, Cursor, Icon, Rect, Sense, Stroke, Tip, Ui, rect, vec2};

use super::acts::{self, Act};
use super::gesture::{Gesture, Part};
use super::layout::Time;
use super::ops::set_tempo;
use super::{Arrange, Named, song_end};
use crate::desk::{Desk, id_of};
use crate::parts::hue_of;

const OVERVIEW: f32 = 28.0;
const MARKS: f32 = 19.0;
const TEMPO: f32 = 20.0;
const BARS: f32 = 26.0;
/// The part of the bars that belongs to the loop range.
const LOOP: f32 = 9.0;

pub fn height(p: &Project) -> f32 {
    OVERVIEW + MARKS + BARS + if p.tempo.len() > 1 { TEMPO } else { 0.0 }
}

/// How the window in the overview is being dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pull {
    /// Pointer from the window's left edge.
    Whole(f32),
    Left,
    Right,
}

/// Choices of the grid, as parts of a whole note.
const GRIDS: [(&str, Tick); 11] = [
    ("Bar", 4 * PPQ),
    ("1/2", 2 * PPQ),
    ("1/4", PPQ),
    ("1/8", PPQ / 2),
    ("1/16", PPQ / 4),
    ("1/32", PPQ / 8),
    ("1/2 triplet", 4 * PPQ / 3),
    ("1/4 triplet", 2 * PPQ / 3),
    ("1/8 triplet", PPQ / 3),
    ("1/16 triplet", PPQ / 6),
    ("1/32 triplet", PPQ / 12),
];

fn grid_name(p: &Project, step: Tick) -> String {
    let bar = p.bar();
    if step % bar == 0 {
        let n = step / bar;
        return if n == 1 { "Bar".into() } else { format!("{n} bars") };
    }
    GRIDS[1..].iter().find(|g| g.1 == step).map_or_else(|| "Custom".into(), |g| g.0.replace(" triplet", "T"))
}

impl Arrange {
    pub(super) fn ruler(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, r: Rect, time: &Time) {
        let mut r = r;
        ui.p.fill(r, 0.0, theme::PLATE.alpha(0.7));
        let corner = r.take_left(self.head_w);
        self.corner(ui, desk, corner);
        ui.clip(r, 0.0, |ui| {
            let mut r = r;
            self.overview(ui, desk, p, r.take_top(OVERVIEW), time);
            self.marks(ui, desk, p, r.take_top(MARKS), time);
            if p.tempo.len() > 1 {
                self.tempo(ui, desk, p, r.take_top(TEMPO), time);
            }
            self.bars(ui, desk, p, r, time);
        });
        let hair = ui.p.hair();
        ui.p.hline(corner.x, r.right(), r.bottom(), hair, theme::EDGE);
    }

    fn corner(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect) {
        let end = desk.p.finish();
        if end > 0 {
            let seconds = desk.p.tempo_map().seconds(end as f64).round() as u32;
            let line = if self.narrow { rect(r.x + 8.0, r.y + 8.0, r.w - 14.0, 14.0) } else { rect(r.x + 14.0, r.y + 8.0, r.w - 24.0, 14.0) };
            let bars = (end + desk.p.bar() - 1) / desk.p.bar();
            if !self.narrow {
            ui.p.text_in(line, Align::Left, &format!("{bars} bar{}", if bars == 1 { "" } else { "s" }), &theme::number().size(10.5).color(theme::BONE_DIM));
            }
            ui.p.text_in(line, if self.narrow { Align::Left } else { Align::Right }, &format!("{}:{:02}", seconds / 60, seconds % 60), &theme::number().size(10.5).color(theme::BONE_DIM));
        }
        if self.narrow {
            return self.corner_menu(ui, desk, r);
        }
        let mut line = rect(r.x + 8.0, r.bottom() - 30.0, r.w - 16.0, theme::H_SMALL + 2.0);
        let mut next = |w: f32| {
            let r = line.take_left(w);
            line.take_left(1.0);
            r
        };
        let at = next(24.0);
        let add = Button::icon(Icon::Plus).id("add").tip_key("Add a track", "Instrument, audio or bus", "cmd+t").show(ui, at);
        self.add_menu(ui, desk, &add, at);
        let fit = Button::icon(Icon::Fit).tip_key("Show the whole song", "Again to go back", acts::keys_of(&Act::ZoomAll));
        // Narrow heads leave it to its key.
        if r.w >= 200.0 && fit.show(ui, next(24.0)).clicked {
            self.run(ui, desk, Act::ZoomAll);
        }
        let on = Self::shows_automation(&desk.p);
        let at = next(24.0);
        let all = Button::icon(Icon::Automation).id("all automation").on(on).hue(theme::NEUTRAL);
        let text = if on { "Folds the automation of all tracks away." } else { "Opens the automation of all tracks." };
        if all.tip_key(if on { "Hide all automation" } else { "Show all automation" }, text, acts::keys_of(&Act::AllAutomation)).show(ui, at).clicked {
            self.run(ui, desk, Act::AllAutomation);
        }
        ui.name("all automation", at);
        let at = line.take_right(24.0);
        line.take_right(2.0);
        let along = Button::icon(Icon::Link).id("along").on(self.along).hue(theme::NEUTRAL);
        if along.tip("Automation moves with clips", "Clips that are moved, copied or pasted take the automation under them along.").show(ui, at).clicked {
            self.run(ui, desk, Act::Along);
        }
        ui.name("along", at);
        self.grid_menu(ui, desk, line);
    }

    /// Narrow: the same in one menu.
    fn corner_menu(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect) {
        let mut row = rect(r.x, r.bottom() - 34.0, r.w, 34.0);
        let at = row.take_left(r.w * 0.5);
        let add = Button::icon(Icon::Plus).id("add").tip("Add a track", "Instrument, audio or bus").show(ui, at);
        self.add_menu(ui, desk, &add, at);
        let more = Button::icon(Icon::More).id("view").tip("View", "Zoom, grid and automation.").show(ui, row);
        ui.name("arrangement menu", row);
        if more.clicked {
            ui.toggle_popup(more.id, row);
        }
        let mut act = None;
        let (all, grid) = (Self::shows_automation(&desk.p), desk.grid.step);
        ui.menu(more.id, |m| {
            if m.item_with(Icon::Fit, "Show the whole song", "") {
                act = Some(Act::ZoomAll);
            }
            if m.check("Follow the playhead", desk.follow) {
                desk.follow = !desk.follow;
            }
            if m.check("Show all automation", all) {
                act = Some(Act::AllAutomation);
            }
            if m.check("Automation moves with clips", self.along) {
                act = Some(Act::Along);
            }
            m.separator();
            m.submenu("Grid", |m| {
                if m.check("Adaptive", desk.grid.on && self.adaptive) {
                    (desk.grid.on, self.adaptive) = (true, true);
                }
                if m.check("Off", !desk.grid.on) {
                    desk.grid.on = false;
                }
                for (i, (name, step)) in GRIDS.iter().enumerate() {
                    let step = if i == 0 { desk.p.bar() } else { *step };
                    if m.check(name, desk.grid.on && !self.adaptive && grid == step) {
                        (desk.grid.on, self.adaptive, desk.grid.step) = (true, false, step);
                    }
                }
            });
        });
        if let Some(a) = act {
            self.run(ui, desk, a);
        }
    }

    fn grid_menu(&mut self, ui: &mut Ui, desk: &mut Desk, room: Rect) {
        let step = self.grid(desk).step;
        let text = match (desk.grid.on, self.adaptive) {
            (false, _) => "Off".to_string(),
            (_, _) => grid_name(&desk.p, step),
        };
        let b = Button::new(&text).id("grid").with_icon(Icon::Magnet).ghost().menu_arrow();
        let b = b.on(desk.grid.on).tip_key("Grid", "What things snap to. Hold ⌘ to move freely.", acts::keys_of(&Act::ToggleGrid));
        let w = b.width(ui, room.h).min(room.w);
        let at = rect(room.right() - w, room.y, w, room.h);
        let resp = b.show(ui, at);
        ui.name("grid", at);
        if resp.clicked {
            ui.toggle_popup(resp.id, at);
        }
        let (on, adaptive, now) = (desk.grid.on, self.adaptive, desk.grid.step);
        let mut picked = None;
        ui.menu(resp.id, |m| {
            if m.check("Adaptive", on && adaptive) {
                picked = Some((None, true));
            }
            if m.check("Off", !on) {
                picked = Some((None, false));
            }
            for (i, (name, step)) in GRIDS.iter().enumerate() {
                if i == 0 || i == 6 {
                    m.separator();
                }
                let step = if i == 0 { desk.p.bar() } else { *step };
                if m.check(name, on && !adaptive && now == step) {
                    picked = Some((Some(step), true));
                }
            }
        });
        if let Some((step, on)) = picked {
            desk.grid.on = on;
            if on {
                self.adaptive = step.is_none();
            }
            if let Some(s) = step {
                desk.grid.step = s;
            }
        }
    }

    // ---- the whole song ----------------------------------------------------------------

    fn overview(&mut self, ui: &mut Ui, desk: &Desk, p: &Project, r: Rect, time: &Time) {
        ui.p.fill(r, 0.0, theme::FILM.alpha(0.7));
        let inner = r.inset_xy(0.0, 4.0);
        let end = song_end(p).max(time.visible().1.min(song_end(p) as f64 * 1.25) as Tick) as f32;
        let k = r.w / end;
        let x = |t: f64| r.x + t as f32 * k;
        let n = p.tracks.iter().filter(|t| !super::ops::is_bus(t)).count().max(1);
        let h = (inner.h / n as f32).min(5.0);
        let top = inner.center().y - h * n as f32 * 0.5;
        for (i, t) in p.tracks.iter().filter(|t| !super::ops::is_bus(t)).enumerate() {
            let hue = hue_of(t);
            let y = top + h * i as f32;
            for c in &t.clips {
                let a = if c.muted || t.strip.mute { 0.2 } else if h > 2.0 { 0.55 } else { 0.8 };
                let w = (c.len as f32 * k - 0.75).max(0.75);
                ui.p.fill(rect(x(c.start as f64), y, w, if h > 2.0 { h - 0.75 } else { h }), 0.0, hue.base.alpha(a));
            }
        }
        let (a, b) = time.visible();
        let window = rect(x(a), r.y + 1.5, ((b - a) as f32 * k).max(6.0), r.h - 3.0);
        self.pull_window(ui, r, window, end, k);
        let hair = ui.p.hair();
        let shade = theme::FILM.alpha(0.5);
        ui.p.fill(rect(r.x, r.y, (window.x - r.x).max(0.0), r.h), 0.0, shade);
        ui.p.fill(rect(window.right(), r.y, (r.right() - window.right()).max(0.0), r.h), 0.0, shade);
        let lit = ui.animate_bool(ui.id("window lit"), self.pull.is_some());
        ui.p.plate(window, theme::R_CONTROL, theme::BONE.alpha(0.03 + 0.04 * lit), 1.0, theme::BONE.alpha(0.42 + 0.4 * lit));
        let now = x(desk.now());
        ui.p.with_glow(0.5, |p| p.vline(now, r.y + 2.0, r.bottom() - 2.0, 1.0, theme::BONE));
        ui.p.hline(r.x, r.right(), r.bottom() - hair, hair, theme::EDGE);
    }

    fn pull_window(&mut self, ui: &mut Ui, r: Rect, window: Rect, end: f32, k: f32) {
        let resp = ui.interact(ui.id("overview"), r, Sense::CLICK | Sense::DRAG_NOW | Sense::SCROLL);
        ui.name("overview", r);
        let px = resp.pointer.x;
        let near = |x: f32| (px - x).abs() < 5.0 + time_slack(ui);
        let over = if near(window.x) && window.w > 14.0 {
            Pull::Left
        } else if near(window.right()) && window.w > 14.0 {
            Pull::Right
        } else {
            Pull::Whole(if px >= window.x && px <= window.right() { px - window.x } else { window.w * 0.5 })
        };
        if resp.pressed {
            self.pull = Some(over);
            self.back = None;
            self.strayed = true;
        }
        if !resp.held {
            self.pull = None;
        }
        if resp.hovered || resp.held {
            ui.set_cursor(match self.pull.unwrap_or(over) {
                Pull::Whole(_) if resp.held => Cursor::Grabbing,
                Pull::Whole(_) => Cursor::Grab,
                _ => Cursor::ResizeX,
            });
            ui.tooltip(&resp, || Tip::new("The whole song").text("Drag the frame to move, its edges to zoom."));
        }
        let Some(pull) = self.pull else { return };
        // Quarter notes at a place in the strip.
        let at = |x: f32| ((x - r.x) / k).clamp(0.0, end) as f64 / PPQ as f64;
        let w = r.w;
        let last = self.axis.at(w);
        self.glide = None;
        match pull {
            Pull::Whole(grab) => self.axis.start = at(px - grab),
            Pull::Left => self.axis.fit(w, at(px).min(last - 0.5), last),
            Pull::Right => {
                let start = self.axis.start;
                self.axis.fit(w, start, at(px).max(start + 0.5));
            }
        }
        if !resp.pressed {
            ui.request_redraw();
        }
    }

    // ---- markers -----------------------------------------------------------------------

    fn marks(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, r: Rect, time: &Time) {
        let lane = ui.interact(ui.id("marks"), r, Sense::CLICK | Sense::DRAG | Sense::SCROLL);
        ui.name("markers", r);
        let here = self.grid(desk).snap(time.tick(lane.pointer.x) as Tick).max(0);
        if lane.double_clicked {
            self.run(ui, desk, Act::MarkerAt(here));
        }
        if p.markers.is_empty() {
            let text = &ui.hands("Double-click to add a marker");
            let x = time.px(0).max(r.x) + 8.0;
            let c = theme::BONE_DIM.alpha(0.75 + 0.25 * ui.animate_bool(lane.id.with("lit"), lane.hovered));
            ui.p.text_in(rect(x, r.y, r.right() - x, r.h), Align::Left, text, &theme::small().size(10.5).color(c));
        }
        ui.context_menu(&lane, |_| {});
        let moving = match self.gesture {
            Some(Gesture::Marker { index, .. }) => Some(index),
            _ => None,
        };
        for (i, m) in p.markers.iter().enumerate() {
            let next = p.markers.iter().map(|n| n.tick).filter(|t| *t > m.tick).min();
            let x = time.px(m.tick);
            let end = next.map_or(r.right(), |t| time.px(t)).min(r.right());
            // The name stays while any of the part is visible.
            let left = x.max(r.x);
            if end <= r.x + 4.0 || x > r.right() {
                continue;
            }
            self.flag_of(ui, desk, i, m, rect(left, r.y, end - left, r.h), x, moving == Some(i));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn flag_of(&mut self, ui: &mut Ui, desk: &mut Desk, i: usize, m: &innards_song::Marker, room: Rect, x: f32, moving: bool) {
        let st = theme::small().size(10.5).color(theme::BONE);
        let naming = self.rename.as_ref().is_some_and(|n| n.0 == Named::Marker(i));
        // Without room for a name there is a plain flag; pointing at it tells.
        let name = ui.p.shorten(&m.name, &st, room.w - 9.0);
        let w = name.as_ref().map_or(9.0, |n| ui.p.text_width(n, &st) + 13.0);
        let r = rect(room.x, room.y + 2.0, if naming { w.max(110.0) } else { w.min(room.w - 1.0).max(6.0) }, room.h - 4.0);
        let resp = ui.interact(ui.id(("marker", i)), r, Sense::CLICK | Sense::DRAG);
        ui.name(&format!("marker {}", m.name), r);
        let lit = ui.animate_bool(resp.id.with("lit"), resp.hovered || moving);
        // The whole part, very faintly, then the flag.
        ui.p.fill(rect(room.x, room.y + 2.0, room.w - 1.0, room.h - 4.0), 1.5, theme::BONE.alpha(0.035));
        // An empty tag would look like something is missing in it.
        if name.is_some() || naming || lit > 0.0 {
            ui.p.fill(r, 1.5, theme::BONE.alpha(if name.is_some() { 0.11 } else { 0.0 } + 0.1 * lit));
        }
        ui.p.vline(x, room.y + 1.0, room.bottom(), 1.25, theme::BONE.alpha(0.8));
        if self.rename_here(ui, desk, Named::Marker(i), r.inset_xy(6.0, 0.0)) {
            return;
        }
        if let Some(n) = name {
            ui.p.text_in(rect(r.x + 6.0, r.y, r.w, r.h), Align::Left, &n, &st);
        }
        if resp.hovered || resp.held {
            ui.set_cursor(if resp.dragging { Cursor::Grabbing } else { Cursor::Pointer });
        }
        if resp.drag_started && self.gesture.is_none() {
            self.gesture = Some(Gesture::Marker { index: i, from: self.time.tick(resp.drag_origin().x), tick: m.tick });
        }
        if resp.clicked {
            desk.locate(m.tick);
        }
        if resp.double_clicked {
            self.start_rename(ui, Named::Marker(i), m.name.clone());
        }
        ui.tooltip(&resp, || Tip::new(&m.name).text("Click to go there, drag to move, double-click to rename."));
        let mut act = 0;
        ui.context_menu(&resp, |menu| {
            for (n, icon, text) in [(1, Icon::Pencil, "Rename"), (2, Icon::Loop, "Loop this part"), (3, Icon::Trash, "Delete marker")] {
                if menu.item_with(icon, text, "") {
                    act = n;
                }
            }
        });
        match act {
            1 => self.start_rename(ui, Named::Marker(i), m.name.clone()),
            2 => {
                let next = desk.p.markers.iter().map(|n| n.tick).filter(|t| *t > m.tick).min();
                let range = (m.tick, next.unwrap_or(desk.p.end().max(m.tick + desk.p.bar())));
                desk.edit("Set loop range", |p| (p.loop_range, p.loop_on) = (range, true));
            }
            3 => desk.edit("Delete marker", |p| {
                if i < p.markers.len() {
                    p.markers.remove(i);
                }
            }),
            _ => {}
        }
    }

    // ---- tempo --------------------------------------------------------------------------

    fn tempo(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, r: Rect, time: &Time) {
        let lane = ui.interact(ui.id("tempo"), r, Sense::CLICK | Sense::SCROLL);
        ui.name("tempo", r);
        let hair = ui.p.hair();
        ui.p.hline(r.x, r.right(), r.y, hair, theme::EDGE.alpha(0.6));
        let here = self.grid(desk).snap(time.tick(lane.pointer.x) as Tick).max(0);
        if lane.double_clicked {
            add_tempo(desk, here);
        }
        if lane.secondary_clicked {
            self.menu_on.1 = here;
        }
        let mut add = false;
        ui.context_menu(&lane, |m| add = m.item_with(Icon::Tempo, "Change tempo here", ""));
        if add {
            add_tempo(desk, self.menu_on.1);
        }
        // How fast it goes is how high the line runs.
        let (low, high) = p.tempo.iter().fold((f64::MAX, f64::MIN), |(l, h), q| (l.min(q.bpm), h.max(q.bpm)));
        let y = |bpm: f64| {
            let u = if high > low { (bpm - low) / (high - low) } else { 0.5 };
            r.bottom() - 4.0 - u as f32 * (r.h - 8.0)
        };
        let mut line = Vec::new();
        for (i, q) in p.tempo.iter().enumerate() {
            let (a, b) = (time.px(q.tick), p.tempo.get(i + 1).map_or(r.right(), |n| time.px(n.tick)));
            if b >= r.x && a <= r.right() {
                let end = p.tempo.get(i + 1).filter(|_| q.glide).map_or(q.bpm, |n| n.bpm);
                let at = |x: f32| y(q.bpm + (end - q.bpm) * ((x - a) / (b - a).max(1.0)) as f64);
                let (left, right) = (a.max(r.x - 2.0), b.min(r.right() + 2.0));
                line.extend([vec2(left, at(left)), vec2(right, at(right))]);
            }
        }
        ui.p.polyline(&line, (1.0, theme::BONE_DIM));
        let (mut gone, mut glide) = (None, None);
        let mut before = f32::MIN;
        for (i, q) in p.tempo.iter().enumerate() {
            let next = p.tempo.get(i + 1).map_or(r.right(), |n| time.px(n.tick)).min(r.right());
            let x = time.px(q.tick);
            let left = x.max(r.x);
            // Many changes in a row are one curve, not a row of points.
            let crowded = (x - before).min(next - x) < 16.0;
            before = x;
            if next <= r.x || x > r.right() {
                continue;
            }
            let reach = if crowded { ((next - x) * 0.5).clamp(1.0, 4.0) } else { 4.0 };
            let grip = rect(x - reach, r.y, reach * 2.0 + 1.0, r.h);
            let resp = ui.interact(ui.id(("tempo point", i)), grip, Sense::CLICK | Sense::DRAG);
            let lit = resp.hovered || resp.held;
            if (lit || !crowded) && x >= r.x - 4.0 {
                let m = vec2(x, y(q.bpm));
                let c = if lit { theme::BONE } else { theme::BONE_DIM };
                ui.p.polygon(&[m + vec2(-3.5, 0.0), m + vec2(0.0, -3.5), m + vec2(3.5, 0.0), m + vec2(0.0, 3.5)], c);
            }
            if lit && i > 0 {
                ui.set_cursor(Cursor::ResizeX);
            }
            if lit && crowded {
                value_flag(ui, vec2(x, r.y), &Unit::Bpm.format(q.bpm as f32));
            }
            if resp.drag_started && i > 0 && self.gesture.is_none() {
                self.gesture = Some(Gesture::Tempo { index: i, from: time.tick(resp.drag_origin().x), tick: q.tick });
            }
            ui.name(&format!("tempo point {i}"), grip);
            ui.tooltip(&resp, || {
                let to = p.tempo.get(i + 1).filter(|_| q.glide).map(|n| format!(" → {}", Unit::Bpm.format(n.bpm as f32)));
                let tip = Tip::new("Tempo").value(format!("{}{}", Unit::Bpm.format(q.bpm as f32), to.unwrap_or_default()));
                tip.text(if i > 0 { "Drag to move it, right-click to let it glide or to delete it." } else { "Right-click to let it glide to the next one." })
            });
            let last = i + 1 == p.tempo.len();
            ui.context_menu(&resp, |m| {
                if m.row(MenuRow { text: "Glide to the next", checked: Some(q.glide && !last), disabled: last, ..Default::default() }) {
                    glide = Some(i);
                }
                if m.row(MenuRow { text: "Delete tempo change", icon: Some(Icon::Trash), disabled: i == 0, ..Default::default() }) {
                    gone = Some(i);
                }
            });
            self.bpm(ui, desk, i, q.bpm, rect(left + 7.0, y(q.bpm).clamp(r.y + 8.0, r.bottom() - 8.0) - 7.0, next - left - 12.0, 14.0));
        }
        if let Some(i) = glide {
            desk.edit("Glide tempo", |p| {
                if let Some(q) = p.tempo.get_mut(i) {
                    q.glide = !q.glide;
                }
            });
        }
        if let Some(i) = gone.filter(|i| *i > 0) {
            desk.edit("Delete tempo change", |p| {
                if i < p.tempo.len() {
                    p.tempo.remove(i);
                }
            });
        }
    }

    fn bpm(&self, ui: &mut Ui, desk: &mut Desk, i: usize, bpm: f64, r: Rect) {
        let st = theme::number().size(10.5);
        let w = ui.p.text_width(&Unit::Bpm.format(bpm as f32), &st) + 13.0;
        if r.w < w {
            return;
        }
        // Written into the line, as heights are on maps.
        let r = rect(r.x, r.y, w, r.h);
        ui.p.fill(r, 2.0, theme::PLATE);
        let mut v = bpm as f32;
        let f = NumberField::new("").id(("bpm", i)).range(ValueRange::linear(20.0, 300.0)).unit(Unit::Bpm);
        let resp = f.align(Align::Left).style(st).tip("Tempo from here on, in beats per minute").show(ui, r, &mut v);
        if resp.edit.changed {
            desk.drag("Change tempo", id_of(&("tempo", i)), |p| {
                if let Some(q) = p.tempo.get_mut(i) {
                    q.bpm = v as f64;
                }
            });
        }
        if resp.edit.ended {
            desk.seal();
        }
    }

    // ---- bars ----------------------------------------------------------------------------

    fn bars(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, r: Rect, time: &Time) {
        // Fingers scroll here too, but the ends of the loop follow them.
        let on_end = ui.pointer().is_some_and(|at| matches!(loop_part(p, time, rect(r.x, r.y + 1.0, r.w, LOOP), at.x, at.y), Part::Start | Part::End));
        let drag = if on_end { Sense::GRIP } else { Sense::DRAG };
        let resp = ui.interact(ui.id("bars"), r, Sense::CLICK | drag | Sense::SCROLL);
        ui.name("bars", r);
        let strip = rect(r.x, r.y + 1.0, r.w, LOOP);
        self.loop_strip(ui, p, strip, time, &resp);
        numbers(ui, p, rect(r.x, r.y + LOOP, r.w, r.h - LOOP), time);
        let at = resp.pointer;
        let part = loop_part(p, time, strip, at.x, at.y);
        if resp.hovered || resp.held {
            let c = match part {
                Part::Start | Part::End => Cursor::ResizeX,
                Part::All if resp.dragging => Cursor::Grabbing,
                Part::All => Cursor::Grab,
                Part::New => Cursor::Default,
            };
            ui.set_cursor(c);
            ui.tooltip(&resp, || Tip::new("Click to go there").text("Drag to set the loop range."));
        }
        if resp.drag_started && self.gesture.is_none() {
            let from = resp.drag_origin();
            let part = loop_part(p, time, strip, from.x, from.y);
            let tick = time.tick(from.x);
            self.gesture = Some(Gesture::Loop { part, start: p.loop_range, from: tick, now: p.loop_range });
        }
        let snapped = self.grid(desk).snap(time.tick(at.x) as Tick).max(0);
        if resp.clicked {
            desk.locate(snapped);
        }
        if resp.secondary_clicked {
            self.menu_on.1 = snapped;
        }
        self.bars_menu(ui, desk, &resp);
        self.end_flag(ui, desk, p, rect(r.x, r.y + LOOP, r.w, r.h - LOOP), time);
        if let Some(Gesture::Loop { now: (a, b), .. }) = self.gesture
            && b > a
        {
            let n = (b - a) as f64 / p.bar() as f64;
            let text = if n.fract() == 0.0 { format!("{n} bar{}", if n == 1.0 { "" } else { "s" }) } else { format!("{n:.2} bars") };
            let x = ((time.px(a) + time.px(b)) * 0.5).clamp(r.x + 30.0, r.right() - 30.0);
            value_flag(ui, vec2(x, r.y - 1.0), &text);
        }
    }

    fn bars_menu(&mut self, ui: &mut Ui, desk: &mut Desk, resp: &innards_ui::Response) {
        let at = self.menu_on.1;
        let mut act = None;
        let (mut tempo, mut ends) = (false, false);
        ui.context_menu(resp, |m| {
            if m.item_with(Icon::Marker, "Add marker here", "") {
                act = Some(Act::MarkerAt(at));
            }
            tempo = m.item_with(Icon::Tempo, "Change tempo here", "");
            ends = m.item_with(Icon::Export, "End the song here", "");
            m.separator();
            if m.check("Loop", desk.p.loop_on) {
                act = Some(Act::Shell("Loop on / off"));
            }
            if m.item_with(Icon::Loop, "Loop the selection", acts::keys_of(&Act::LoopSelection)) {
                act = Some(Act::LoopSelection);
            }
        });
        if tempo {
            add_tempo(desk, at);
        }
        if ends && at > 0 {
            desk.edit("Set the end", |p| p.ends_at = Some(at));
        }
        if let Some(a) = act {
            self.run(ui, desk, a);
        }
    }

    /// Where an export ends: faint as long as that is up to the last clip and
    /// its echoes, and to be dragged where somebody wants it.
    fn end_flag(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, r: Rect, time: &Time) {
        let (at, set) = (p.finish(), p.ends_at.is_some());
        let x = time.px(at);
        if at <= 0 || x < r.x || x > r.right() + 1.0 {
            return;
        }
        let st = theme::engraved().size(8.5);
        let w = ui.p.text_width("END", &st) + 10.0;
        // Before its line: after it is the number of a bar.
        let left = if x - w < r.x { x } else { x - w };
        let tag = rect(left, r.y + 1.0, w, r.h - 3.0);
        let drag = if ui.is_touch() { Sense::GRIP } else { Sense::DRAG };
        let resp = ui.interact(ui.id("song end"), tag, Sense::CLICK | drag);
        ui.name("song end", tag);
        let held = matches!(self.gesture, Some(Gesture::End { .. }));
        let lit = ui.animate_bool(resp.id.with("lit"), resp.hovered || held);
        let c = theme::BONE.alpha(if set { 1.0 } else { 0.55 + 0.3 * lit });
        ui.p.fill(tag, 1.5, theme::PLATE);
        ui.p.fill(tag, 1.5, theme::BONE.alpha(if set { 0.2 } else { 0.06 } + 0.12 * lit));
        ui.p.vline(x, r.y, r.bottom(), 1.25, c);
        ui.p.text_in(tag, Align::Center, "END", &st.color(c));
        if resp.hovered || resp.held {
            ui.set_cursor(Cursor::ResizeX);
        }
        if resp.drag_started && self.gesture.is_none() {
            self.gesture = Some(Gesture::End { start: at, from: time.tick(resp.drag_origin().x), tick: at });
        }
        if resp.clicked {
            desk.locate(at);
        }
        let text = if set {
            "An export stops here. Drag to move it; right-click to let the song ring out by itself again."
        } else {
            "An export goes on until nothing is heard any more. Drag this to say where it stops."
        };
        ui.tooltip(&resp, || Tip::new("End of the song").text(text));
        let mut free = false;
        ui.context_menu(&resp, |m| {
            free = m.row(MenuRow { text: "End when it has rung out", checked: Some(!set), disabled: !set, ..Default::default() });
        });
        if free {
            desk.edit("End when it has rung out", |p| p.ends_at = None);
        }
        if held {
            let map = p.tempo_map();
            let (now, last) = (map.seconds(at as f64), map.seconds(p.end() as f64));
            let whole = now.round() as u32;
            let by = now - last;
            let side = if by < 0.0 { "before" } else { "after" };
            let text = format!("{}:{:02}, {:.1} s {side} the end of the last clip", whole / 60, whole % 60, by.abs());
            value_flag(ui, vec2(x.clamp(r.x + 110.0, (r.right() - 110.0).max(r.x + 110.0)), r.y - LOOP - 1.0), &text);
        }
    }

    fn loop_strip(&self, ui: &mut Ui, p: &Project, r: Rect, time: &Time, resp: &innards_ui::Response) {
        let (a, b) = p.loop_range;
        ui.p.fill(r, 0.0, theme::FILM.alpha(0.35));
        if b <= a {
            return;
        }
        let bar = rect(time.px(a), r.y + 1.0, time.width(b - a), r.h - 2.0);
        let hot = resp.hovered && loop_part(p, time, r, resp.pointer.x, resp.pointer.y) != Part::New;
        let hot = hot || matches!(self.gesture, Some(Gesture::Loop { .. }));
        let t = ui.animate_bool(resp.id.with("loop"), p.loop_on);
        let c = theme::BONE.alpha(0.12 + 0.3 * t + if hot { 0.2 } else { 0.0 });
        ui.p.with_glow(0.35 * t, |p| p.fill(bar, 2.0, c));
        for x in [bar.x + 3.0, bar.right() - 3.0] {
            ui.p.vline(x, bar.y + 1.5, bar.bottom() - 1.5, 1.0, theme::FILM.alpha(0.7));
        }
    }
}

/// How much further than a mouse fingers reach on a time axis.
pub(crate) fn time_slack(ui: &Ui) -> f32 {
    ui.reach(7.0) - 7.0
}

pub(crate) fn add_tempo(desk: &mut Desk, at: Tick) {
    let bpm = desk.p.tempo_map().bpm_at(at as f64);
    // Tempo starts at the beginning; so does the first change after it.
    let at = if at == 0 { desk.p.bar() } else { at };
    desk.edit("Change tempo", |p| set_tempo(p, at, bpm));
}

fn loop_part(p: &Project, time: &Time, strip: Rect, x: f32, y: f32) -> Part {
    let (a, b) = p.loop_range;
    if b <= a || y > strip.bottom() + 1.0 + time.slack {
        return Part::New;
    }
    let (x0, x1) = (time.px(a), time.px(b));
    let edge = ((x1 - x0) * 0.3).clamp(2.0, 7.0) + time.slack;
    match x {
        _ if (x - x0).abs() < edge => Part::Start,
        _ if (x - x1).abs() < edge => Part::End,
        _ if x > x0 && x < x1 => Part::All,
        _ => Part::New,
    }
}

/// Bar numbers, and beats when there is room.
fn numbers(ui: &mut Ui, p: &Project, r: Rect, time: &Time) {
    let bar = p.bar();
    let beats = p.signature.0.max(1) as Tick;
    let beat = bar / beats;
    let every = (0..14).map(|i| bar << i).find(|t| time.width(*t) >= 46.0).unwrap_or(bar << 14);
    let small = if time.width(beat) >= 7.0 { beat } else { (0..14).map(|i| bar << i).find(|t| time.width(*t) >= 7.0).unwrap_or(every) };
    let named_beats = time.width(beat) >= 46.0;
    let hair = ui.p.hair();
    let (from, to) = time.visible();
    let mut t = (from as Tick).max(0).div_euclid(small) * small;
    // One earlier: its number may reach into view.
    t = (t - every).max(0).div_euclid(small) * small;
    while (t as f64) <= to {
        let x = time.px(t);
        let big = t % every == 0;
        let on_bar = t % bar == 0;
        let h = if big { r.h } else if on_bar { 6.0 } else { 3.5 };
        let c = if big { theme::BONE_FAINT } else { theme::EDGE };
        ui.p.line(vec2(x, r.bottom() - h), vec2(x, r.bottom()), Stroke::new(hair.max(0.75), c));
        let label = rect(x + 5.0, r.y, 60.0, r.h - 1.0);
        if big {
            ui.p.text_in(label, Align::Left, &(t / bar + 1).to_string(), &theme::number().size(11.0).color(theme::BONE.alpha(0.82)));
        } else if named_beats && t % beat == 0 {
            let text = format!("{}.{}", t / bar + 1, t % bar / beat + 1);
            ui.p.text_in(label, Align::Left, &text, &theme::number().size(10.0).color(theme::BONE_DIM));
        }
        t += small;
    }
}
