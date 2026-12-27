//! Arrangement: the whole song as tracks over time.
//!
//! * [`layout`] — where everything is.
//! * [`ops`] — edits as plain functions on a project.
//! * [`gesture`] — drags, previewed on a copy until the button is released.
//! * [`input`] — what the pointer does on the stage.
//! * [`sound`] — handles on recordings: fades, level, stretching.
//! * [`acts`] — commands and context menus.
//! * [`ruler`], [`heads`], [`clips`] — drawing and their controls. Lanes are
//!   in `parts/lanes`, since the note editor shows them as well.

mod acts;
mod blocks;
mod clips;
mod gesture;
mod groups;
pub(crate) mod heads;
mod input;
mod layout;
mod light;
pub(crate) mod ops;
mod ruler;
mod sound;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use innards_song::{Target, PPQ, Project, Tick, TrackKind};
use innards_ui::theme;
use innards_ui::widgets::{Axis, Button, playhead};
use innards_ui::{Align, Cursor, Icon, Id, Key, Paint, Rect, Sense, Stroke, Tip, Ui, Vec2, ease_out_expo, rect, vec2};

use crate::desk::{Desk, Dock, Grid, id_of};
use crate::parts::{hue_of, lanes};
use clips::{Pictures, Scene};
use gesture::{Gesture, Press};
use input::Hit;
use lanes::Chosen;
use lanes::blocks::Spot;
use layout::{Class, Layout, Row, Time};
pub use ops::{add_sample, put};
pub(crate) use ruler::{add_tempo, time_slack};

/// Pixels per quarter note.
const ZOOM: std::ops::RangeInclusive<f64> = 0.15..=900.0;
const GLIDE_SECONDS: f64 = 0.3;

/// First tracks to choose from: name, picture, device, what it is.
type Begin = (&'static str, Icon, &'static str, &'static str);
const BEGIN: &[Begin] = &[
    ("Drums", Icon::Drum, "kit", "A drum kit and a grid to click a beat into."),
    ("Bass", Icon::Bass, "subline", "A deep synthesizer bass."),
    ("Keys", Icon::Piano, "tines", "An electric piano, for chords."),
    ("Synth", Icon::Synth, "prism", "A synthesizer for leads and pads."),
    ("Voice", Icon::Voice, "singer", "Sings the words you type onto notes."),
];

fn begin_tile(ui: &mut Ui, r: Rect, name: &str, icon: Icon, tip: &str) -> bool {
    let resp = ui.interact(ui.id(("begin", name)), r, Sense::CLICK);
    ui.name(name, r);
    let on = ui.animate_bool(resp.id.with("hover"), resp.hovered);
    ui.p.with_glow(on * 0.5, |p| p.plate(r, theme::R_PLATE, theme::PLATE.mix(theme::PLATE_HI, on), 1.0, theme::EDGE.mix(theme::BONE_DIM, on)));
    ui.p.icon(icon, vec2(r.center().x, r.y + 28.0), 24.0, theme::BONE_DIM.mix(theme::BONE, on));
    ui.p.text_in(rect(r.x, r.bottom() - 26.0, r.w, 18.0), Align::Center, name, &theme::strong());
    if resp.hovered {
        ui.set_cursor(Cursor::Pointer);
    }
    ui.tooltip(&resp, || Tip::new(name.to_string()).text(tip));
    resp.clicked
}

/// An empty clip of four bars at the cursor on the selected track, open for
/// writing. Drums get one bar, which is a pattern.
pub fn new_clip(desk: &mut Desk) {
    let Some(t) = desk.sel.track.and_then(|t| desk.p.track(t)).filter(|t| t.kind == TrackKind::Instrument) else { return };
    let drums = t.instrument.as_ref().is_some_and(|d| d.patch.meta.category == "drums");
    let (track, bar) = (t.id, desk.p.bar());
    let at = desk.cursor / bar * bar;
    // Up to the next clip.
    let room = t.clips.iter().filter(|c| c.end() > at).map(|c| c.start - at).min().unwrap_or(Tick::MAX);
    let len = if drums { bar } else { bar * 4 }.min(room);
    if len <= 0 {
        return desk.complain("There is a clip at the cursor already.");
    }
    let id = desk.edit("New clip", |p| ops::draw_clip(p, Some(track), at, at + len, 0.0));
    desk.sel.clips = [id].into();
    desk.dock = Dock::Clip;
}

/// What is being renamed in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    Track(u64),
    Group(u64),
    Clip(u64),
    Marker(usize),
}

pub struct Arrange {
    /// Counts quarter notes.
    axis: Axis,
    /// Where the view comes from while it glides to `axis`, and since when.
    glide: Option<(Axis, f64)>,
    scroll: f32,
    /// Vertical zoom.
    zoom: f32,
    head_w: f32,
    /// Heads with only a name, for narrow screens; the width of others.
    narrow: bool,
    wide_w: f32,
    /// Tracks picked with ⇧ or ⌘ besides the selected one.
    picked: Vec<u64>,
    /// The track whose controls are out, beside its narrow head.
    out: Option<u64>,
    /// The grid follows the zoom.
    adaptive: bool,
    /// The song shown last, to start afresh with another.
    song: Option<u64>,
    /// The user scrolled away from the playhead.
    strayed: bool,
    /// The view before zooming to fit.
    back: Option<(Axis, f32, f32)>,

    gesture: Option<Gesture>,
    press: Option<(Press, Hit)>,
    /// Under the pointer.
    hot: Hit,
    /// Where something held over the stage would go.
    aim: Option<input::Aim>,
    /// The sample being dragged in.
    held: Option<(String, std::sync::Arc<innards_dsp::Sample>)>,
    /// What the context menu is about.
    menu_on: (Hit, Tick),
    /// The very place, regardless of the grid.
    menu_at: Tick,
    rename: Option<(Named, String)>,
    /// The text field has had the focus.
    renamed: bool,
    chosen: Chosen,
    /// Chosen blocks of automation.
    blocks: Vec<Spot>,
    /// Clips take the automation under them along.
    along: bool,
    /// Chooses what a lane moves.
    picker: lanes::Picker,
    /// When a point was added by a click, so that the second click of a
    /// double-click doesn't remove it.
    added: f64,
    /// Tracks whose many lanes have been folded once.
    opened: BTreeSet<u64>,
    /// A lane just opened from elsewhere glows for a moment.
    lit: Option<(u64, Target, f64)>,
    /// When clips were last moved or transposed by key.
    nudged: f64,
    /// Track whose colour is being chosen.
    dyeing: u64,
    /// The window in the overview being dragged.
    pull: Option<ruler::Pull>,
    /// Until when tracks slide to new places instead of jumping.
    sliding: f64,

    stretcher: sound::Stretcher,
    pics: Pictures,
    light: light::Light,
    /// As drawn last, for file drops.
    layout: Layout,
    time: Time,
}

impl Default for Arrange {
    fn default() -> Self {
        let axis = Axis::new(24.0, *ZOOM.start(), *ZOOM.end());
        Self {
            axis,
            glide: None,
            scroll: 0.0,
            zoom: 1.0,
            head_w: 236.0,
            narrow: false,
            wide_w: 236.0,
            picked: Vec::new(),
            out: None,
            adaptive: true,
            song: None,
            strayed: false,
            back: None,
            gesture: None,
            press: None,
            hot: Hit::Nothing,
            aim: None,
            held: None,
            menu_on: (Hit::Nothing, 0),
            menu_at: 0,
            rename: None,
            renamed: false,
            chosen: Chosen::default(),
            blocks: Vec::new(),
            along: true,
            picker: lanes::Picker::default(),
            added: -1.0,
            opened: BTreeSet::new(),
            lit: None,
            nudged: -1.0,
            dyeing: 0,
            pull: None,
            sliding: -1.0,
            stretcher: sound::Stretcher::default(),
            pics: Pictures::default(),
            light: light::Light::default(),
            layout: Layout::default(),
            time: Time { x: 0.0, w: 1.0, axis, slack: 0.0 },
        }
    }
}

/// End of everything in the song, at least a few bars.
fn song_end(p: &Project) -> Tick {
    let marks = p.markers.iter().map(|m| m.tick).max().unwrap_or(0);
    let points = p.all_tracks().flat_map(|t| &t.automation).filter_map(|l| l.points.last()).map(|q| q.tick).max();
    p.finish().max(p.end()).max(marks).max(points.unwrap_or(0)).max(p.bar() * 8)
}

impl Arrange {
    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect) {
        if r.w < 80.0 || r.h < 80.0 {
            return;
        }
        self.pics.tidy();
        self.light.listen(desk);
        let mut below = r;
        let top = below.take_top(ruler::height(&desk.p));
        self.narrow = r.w < 600.0;
        if self.narrow {
            self.head_w = heads::NARROW;
        } else {
            self.wide_w = self.wide_w.clamp(150.0, (r.w * 0.5).max(150.0));
            self.head_w = self.wide_w;
        }
        if self.song != Some(desk.songs) {
            self.opened.clear();
            self.blocks.clear();
            // A song of one's own is as one left it.
            let new = desk.p.all_tracks().filter(|t| desk.path.is_none() && t.show_automation);
            for t in new.map(|t| t.id).collect::<Vec<_>>() {
                self.tidy_lanes(desk, t);
            }
            self.start_afresh(desk, below);
        }
        self.follow(ui, desk);
        self.stretcher.poll(ui, desk);
        if ui.key_pressed(Key::Escape) && self.gesture.is_none() && self.stretcher.stop() {
            ui.consume_key(Key::Escape);
        }

        let mut lay = self.lay_out(&desk.p, below);
        if desk.show_lane.is_some() {
            self.show_lane(ui, desk, &lay);
            lay = self.lay_out(&desk.p, below);
        }
        let drag = if self.on_handle(ui, desk, &lay) { Sense::GRIP } else { Sense::DRAG };
        let stage = ui.interact(ui.id("stage"), lay.stage(), Sense::CLICK | drag | Sense::SCROLL);
        self.navigate(ui, desk, &lay);
        let lay = self.lay_out(&desk.p, below);
        let time = self.now_shown(ui, lay.lanes);
        self.stage_input(ui, desk, &lay, &time, &stage);
        self.carry_on(ui, desk, &lay, &time);
        self.stage_menu(ui, desk, &stage);
        self.commands(ui, desk);
        let dropped = self.drops(ui, desk, &lay, &time);

        // From here on only the outcome of the gesture is drawn.
        let (p, selected) = self.preview(desk, dropped);
        let mut lay = self.lay_out(&p, below);
        self.slide(ui, &mut lay);
        let time = self.now_shown(ui, lay.lanes);
        ui.p.fill(lay.stage(), 0.0, theme::FILM.alpha(0.25));
        self.draw_stage(ui, desk, &p, &lay, &time, &selected);
        self.group_strips(ui, desk, &p, &lay, &time);
        self.heads(ui, desk, &p, &lay);
        self.ruler(ui, desk, &p, top, &time);
        self.rename_clip(ui, desk, &p, &lay, &time);
        self.draw_playhead(ui, desk, &lay, &time);
        self.empty(ui, desk, &p, &lay);
        self.invite(ui, desk, &p, &lay);
        self.offer_controls(ui, desk, &p, &lay);
        self.edge_of_heads(ui, r);
        (self.layout, self.time) = (lay, time);
    }

    /// Track and time at a point of the window.
    pub fn at(&self, desk: &Desk, p: Vec2) -> Option<(Option<u64>, Tick)> {
        let l = &self.layout;
        if !l.heads.union(l.lanes).contains(p) {
            return None;
        }
        let track = l.row_at(p.y).filter(|r| r.class != Class::Master).map(|r| r.track);
        let tick = if p.x < l.lanes.x { desk.cursor } else { self.grid(desk).snap(self.time.tick(p.x) as Tick).max(0) };
        Some((track.filter(|t| desk.p.track(*t).is_some()), tick))
    }

    fn start_afresh(&mut self, desk: &Desk, below: Rect) {
        *self = Self { head_w: self.head_w, narrow: self.narrow, wide_w: self.wide_w, adaptive: self.adaptive, ..Self::default() };
        self.song = Some(desk.songs);
        let lay = self.lay_out(&desk.p, below);
        let n = desk.p.tracks.len();
        if n > 0 {
            // Few tracks fill the height, many are made lower.
            let titles: f32 = lay.groups.iter().filter(|g| !g.folded).map(|g| g.main.h).sum();
            let fixed = lay.add.h + lay.buses.map_or(0.0, |b| b.h) + titles;
            self.zoom = ((lay.lanes.h - fixed) / (lay.height - fixed).max(1.0)).clamp(0.62, 1.35);
        }
        self.axis.fit(lay.lanes.w - 24.0, 0.0, song_end(&desk.p) as f64 / PPQ as f64);
        // Long songs start at a zoom where one can still read them.
        let least = 7.0 * PPQ as f64 / desk.p.bar() as f64;
        self.axis.scale = self.axis.scale.max(least);
    }

    fn lay_out(&self, p: &Project, below: Rect) -> Layout {
        Layout::new(p, below, self.head_w, self.zoom, self.scroll.round())
    }

    /// The part of the song on screen, which may still be gliding.
    fn now_shown(&mut self, ui: &mut Ui, lanes: Rect) -> Time {
        let mut axis = self.axis;
        if let Some((from, since)) = self.glide {
            let t = ((ui.time() - since) / GLIDE_SECONDS) as f32;
            if t < 1.0 {
                let e = ease_out_expo(t.max(0.0)) as f64;
                let w = lanes.w.max(1.0) as f64;
                let mix = |a: f64, b: f64| a + (b - a) * e;
                axis.start = mix(from.start, axis.start);
                let end = mix(from.start + w / from.scale, self.axis.start + w / self.axis.scale);
                axis.scale = w / (end - axis.start).max(1e-6);
                ui.request_redraw();
            } else {
                self.glide = None;
            }
        }
        Time { x: lanes.x, w: lanes.w, axis, slack: time_slack(ui) }
    }

    /// Go somewhere smoothly.
    fn glide_to(&mut self, ui: &mut Ui, to: Axis) {
        let from = self.now_shown(ui, self.layout.lanes).axis;
        self.axis = to;
        self.glide = Some((from, ui.time()));
        ui.request_redraw();
    }

    // ---- getting around ------------------------------------------------------

    fn navigate(&mut self, ui: &mut Ui, desk: &Desk, lay: &Layout) {
        // A finger that scrolls points at nothing.
        let at = ui.scroll_point(lay.lanes);
        let ids = [ui.id("stage"), ui.id("heads"), ui.id("bars"), ui.id("marks"), ui.id("overview"), ui.id("tempo")];
        let (mut d, mut pinch) = (Vec2::ZERO, 1.0);
        for id in ids {
            d += ui.scroll_on(id);
            pinch *= ui.pinch_on(id);
        }
        d += ui.middle_drag(ids[0]);
        if d != Vec2::ZERO || pinch != 1.0 {
            let mods = ui.mods();
            let x = (at.x - lay.lanes.x).max(0.0);
            let upright = pinch != 1.0 && ui.is_pinch_upright();
            if upright {
                self.zoom_height(at.y - lay.lanes.y, pinch);
            }
            if (mods.cmd || pinch != 1.0) && !ui.is_touch() {
                let k = pinch * if mods.cmd { (d.y * 0.006).exp() } else { 1.0 };
                self.zoom_time(x, k);
            } else if mods.alt && !ui.is_touch() {
                self.zoom_height(at.y - lay.lanes.y, (d.y * 0.005).exp());
            } else {
                // Two fingers move and zoom at once.
                if pinch != 1.0 && !upright {
                    self.zoom_time(x, pinch);
                }
                if mods.shift && d.x == 0.0 && !ui.is_touch() {
                    d = vec2(d.y, 0.0);
                }
                if d.x != 0.0 {
                    self.settle();
                    self.axis.scroll(d.x);
                }
                self.scroll -= d.y;
            }
            self.back = None;
            self.strayed |= d.x != 0.0 || pinch != 1.0 || mods.cmd;
            ui.request_redraw();
        }
        self.keep_inside(desk, lay);
    }

    /// Direct movement ends a glide where it was going.
    fn settle(&mut self) {
        self.glide = None;
    }

    /// Zoom the tracks, keeping what is `y` below their top in place.
    fn zoom_height(&mut self, y: f32, k: f32) {
        let zoom = (self.zoom * k).clamp(0.3, 3.0);
        self.scroll = (self.scroll + y) * zoom / self.zoom - y;
        self.zoom = zoom;
    }

    fn zoom_time(&mut self, x: f32, k: f32) {
        self.settle();
        self.axis.zoom_at(x, k);
    }

    fn keep_inside(&mut self, desk: &Desk, lay: &Layout) {
        let end = song_end(&desk.p) as f64 / PPQ as f64;
        // Room after the end to work in, more when zoomed in.
        let room = (lay.lanes.w as f64 * 0.75 / self.axis.scale).max(16.0);
        self.axis.limit(lay.lanes.w, 0.0, end + room);
        let depth = Layout::new(&desk.p, lay.heads.union(lay.floor), self.head_w, self.zoom, 0.0).depth();
        self.scroll = self.scroll.clamp(0.0, depth);
    }

    fn follow(&mut self, ui: &mut Ui, desk: &Desk) {
        if !desk.follow || !desk.playing() {
            self.strayed = false;
            return;
        }
        let w = self.layout.lanes.w;
        if w <= 0.0 || self.gesture.is_some() {
            return;
        }
        let now = desk.now() / PPQ as f64;
        let x = self.axis.px(now);
        let seen = (0.0..w).contains(&x);
        if self.strayed {
            // Pick it up again when it comes by.
            self.strayed = !(seen && x < w * 0.85);
            return;
        }
        let bars = w as f64 / self.axis.scale * PPQ as f64 / desk.p.bar() as f64;
        let mut to = self.axis;
        if bars < 2.5 {
            // Too close for turning pages: the film runs past the playhead.
            to.start = (now - w as f64 * 0.35 / to.scale).max(0.0);
            let far = (to.start - self.axis.start).abs() * to.scale;
            if far > w as f64 * 0.3 && self.glide.is_none() {
                self.glide_to(ui, to);
            } else if self.glide.is_none() || far < 40.0 {
                self.axis = to;
            }
        } else if !(0.0..w * 0.94).contains(&x) {
            to.start = (now - w as f64 * 0.06 / to.scale).max(0.0);
            self.glide_to(ui, to);
        }
    }

    /// Bring a stretch of time into view if it isn't.
    fn reveal(&mut self, ui: &mut Ui, a: Tick, b: Tick) {
        let w = self.layout.lanes.w;
        let (x0, x1) = (self.axis.px(a as f64 / PPQ as f64), self.axis.px(b as f64 / PPQ as f64));
        if x0 >= 0.0 && x1 <= w || w <= 0.0 {
            return;
        }
        let mut to = self.axis;
        let by = if x0 < 0.0 || x1 - x0 > w { x0 - w * 0.1 } else { x1 - w * 0.9 };
        to.start = (to.start + by as f64 / to.scale).max(0.0);
        self.glide_to(ui, to);
    }

    /// Show a range, or go back if it is already shown.
    fn zoom_to(&mut self, ui: &mut Ui, desk: &Desk, a: Tick, b: Tick, tracks: bool) {
        if let Some((axis, zoom, scroll)) = self.back.take() {
            (self.zoom, self.scroll) = (zoom, scroll);
            return self.glide_to(ui, axis);
        }
        self.back = Some((self.axis, self.zoom, self.scroll));
        let w = self.layout.lanes.w;
        let (a, b) = (a as f64 / PPQ as f64, b as f64 / PPQ as f64);
        let mut to = self.axis;
        let margin = 24.0 * (b - a) / w.max(1.0) as f64;
        to.fit(w, (a - margin).max(0.0), b + margin);
        if tracks {
            let l = Layout::new(&desk.p, self.layout.heads.union(self.layout.floor), self.head_w, 1.0, 0.0);
            let fixed = l.add.h + l.buses.map_or(0.0, |b| b.h);
            self.zoom = ((l.lanes.h - fixed) / (l.height - fixed).max(1.0)).clamp(0.3, 1.35);
            self.scroll = 0.0;
        }
        self.glide_to(ui, to);
    }

    /// The grid things snap to now.
    fn grid(&self, desk: &Desk) -> Grid {
        if !desk.grid.on || !self.adaptive {
            return desk.grid;
        }
        let bar = desk.p.bar();
        let wide = |t: &Tick| *t as f64 / PPQ as f64 * self.axis.scale >= 14.0;
        let fine = [PPQ / 8, PPQ / 4, PPQ / 2, PPQ, bar].into_iter().find(wide);
        let coarse = || (1..10).map(|i| bar << i).find(wide).unwrap_or(bar * 512);
        Grid { step: fine.unwrap_or_else(coarse), on: true }
    }

    /// Tracks changing places glide there.
    fn slide(&mut self, ui: &mut Ui, lay: &mut Layout) {
        if matches!(self.gesture, Some(Gesture::Reorder { .. } | Gesture::MoveGroup { .. })) {
            self.sliding = ui.time() + 0.4;
        }
        let on = ui.time() < self.sliding;
        let origin = lay.lanes.y - self.scroll.round();
        for row in lay.rows.iter_mut().filter(|r| r.class != Class::Master) {
            let id = track_id(ui, row.track, "y");
            let to = row.main.y - origin;
            if !on {
                ui.set_animation(id, to);
                continue;
            }
            let by = vec2(0.0, ui.animate(id, to) - to);
            row.main = row.main.translate(by);
            row.lanes.iter_mut().for_each(|l| *l = l.translate(by));
        }
        for g in &mut lay.groups {
            let id = track_id(ui, g.id, "y");
            let to = g.main.y - origin;
            if !on {
                ui.set_animation(id, to);
                continue;
            }
            let by = ui.animate(id, to) - to;
            g.main = g.main.translate(vec2(0.0, by));
            g.bottom += by;
        }
    }

    // ---- the outcome of a gesture ----------------------------------------------

    fn preview(&self, desk: &Desk, dropped: Option<input::Dropping>) -> (Project, BTreeSet<u64>) {
        let mut p = desk.p.clone();
        let mut selected = desk.sel.clips.clone();
        self.stretcher.preview(&mut p);
        if let Some(g) = &self.gesture
            && let Some(s) = g.apply(&mut p)
        {
            selected = s;
        }
        if let Some(d) = dropped {
            selected = [d.apply(&mut p)].into();
        }
        (p, selected)
    }

    // ---- drawing -----------------------------------------------------------------

    fn draw_stage(&mut self, ui: &mut Ui, desk: &Desk, p: &Project, lay: &Layout, time: &Time, selected: &BTreeSet<u64>) {
        let tempo = p.tempo_map();
        let playing = desk.playing().then(|| desk.now());
        let scene = Scene { p, tempo: &tempo, time: *time, playing };
        let any_solo = p.tracks.iter().any(|t| t.strip.solo);
        ui.clip(lay.lanes, 0.0, |ui| {
            self.grid_lines(ui, desk, lay.lanes, time);
            self.draw_groups(ui, &scene, lay, any_solo);
            for row in lay.rows.iter().filter(|r| r.class != Class::Master) {
                if row.all().intersects(lay.lanes) {
                    self.draw_row(ui, desk, &scene, row, selected, any_solo);
                }
            }
            self.draw_take(ui, desk, lay, time);
        });
        let floor = rect(lay.lanes.x, lay.floor.y, lay.lanes.w, lay.floor.h);
        ui.clip(floor, 0.0, |ui| {
            ui.p.fill(floor, 0.0, theme::PLATE.alpha(0.8));
            self.grid_lines(ui, desk, floor, time);
            for row in lay.rows.iter().filter(|r| r.class == Class::Master) {
                self.draw_row(ui, desk, &scene, row, selected, any_solo);
            }
        });
        let stage = lay.stage();
        ui.clip(stage, 0.0, |ui| self.draw_ranges(ui, desk, p, stage, time));
        self.draw_band(ui, lay, time);
        self.draw_hints(ui, desk, p, lay, time);
    }

    fn grid_lines(&self, ui: &mut Ui, desk: &Desk, r: Rect, time: &Time) {
        let bar = desk.p.bar();
        let beat = bar / desk.p.signature.0.max(1) as Tick;
        let wide = |t: Tick, px: f32| time.width(t) >= px;
        let hair = ui.p.hair();
        let grid = self.grid(desk);
        // Coarsest first; each finer kind is fainter.
        let bars = (0..12).map(|i| bar << i).find(|t| wide(*t, 9.0)).unwrap_or(bar << 12);
        let mut steps = vec![(bars, 0.42)];
        if wide(beat, 11.0) {
            steps.push((beat, 0.24));
        }
        if grid.on && grid.step < beat && wide(grid.step, 9.0) {
            steps.push((grid.step, 0.14));
        }
        let (from, to) = time.visible();
        for (k, (step, alpha)) in steps.iter().enumerate() {
            let mut t = (from.max(0.0) as Tick).div_euclid(*step) * step;
            while (t as f64) <= to {
                let coarser = steps[..k].iter().any(|s| t % s.0 == 0);
                if !coarser {
                    // Every fourth line of the coarsest kind stands out.
                    let a = if k == 0 && t % (step * 4) == 0 { 0.75 } else { *alpha };
                    ui.p.vline(time.px(t), r.y, r.bottom(), hair, theme::EDGE.alpha(a));
                }
                t += step;
            }
        }
        // Before the beginning there is nothing.
        let zero = time.px(0);
        if zero > r.x {
            ui.p.fill(rect(r.x, r.y, zero - r.x, r.h), 0.0, theme::FILM.alpha(0.6));
        }
    }

    fn draw_row(&mut self, ui: &mut Ui, desk: &Desk, s: &Scene, row: &Row, selected: &BTreeSet<u64>, any_solo: bool) {
        let Some(t) = s.p.track(row.track).cloned() else { return };
        let hue = hue_of(&t);
        let hair = ui.p.hair();
        if desk.sel.track == Some(t.id) {
            ui.p.fill(row.all(), 0.0, hue.base.alpha(0.035));
        }
        if row.lanes.is_empty() {
            self.hint(ui, s, &t, row.body());
        }
        let heard = !t.strip.mute && (!any_solo || t.strip.solo || row.class != Class::Track);
        if row.class != Class::Track {
            self.light.draw(ui, row, &s.time, hue, heard);
        } else {
            let rows = self.pics.rows(&t).with(self.live(desk, t.id));
            let body = row.body();
            let lifted = self.gesture.as_ref().is_some_and(|g| matches!(g, Gesture::Move { .. }));
            // Selected clips last, so that their edges are complete.
            for pass in [false, true] {
                for c in t.clips.iter().filter(|c| selected.contains(&c.id) == pass && s.time.sees(c.start, c.end())) {
                    let r = clips::place(c, &s.time, body);
                    let look = clips::Look {
                        hue,
                        rows,
                        selected: pass,
                        heard,
                        // Fingers don't hover: what is chosen shows its handles.
                        hover: self.hovered_zone(c.id).or((pass && ui.is_touch()).then_some(clips::Zone::Body)),
                        finger: pass && ui.is_touch(),
                        lifted: lifted && pass,
                        busy: self.stretcher.is_on(c.id),
                        nameless: self.rename.as_ref().is_some_and(|n| n.0 == Named::Clip(c.id)),
                    };
                    clips::draw(ui, &mut self.pics, s, c, r, &look);
                    if cfg!(test) {
                        ui.name(&format!("clip {}", c.id), r);
                    }
                }
            }
            for (a, b) in ops::overlaps(&t) {
                if s.time.sees(b.start, a.end()) {
                    clips::crossing(ui, &mut self.pics, s, (a, b), body, hue, heard);
                }
            }
        }
        for (i, r) in row.lanes.iter().enumerate() {
            self.draw_lane(ui, desk, s, &t, i, *r, heard, selected);
        }
        ui.p.hline(row.main.x, row.main.right(), row.bottom() - hair, hair, theme::EDGE.alpha(0.8));
    }

    /// Folded lanes shimmer behind the clips: something moves here. The two
    /// that move the most have to do, more would be a thicket.
    fn hint(&self, ui: &mut Ui, s: &Scene, t: &innards_song::Track, r: Rect) {
        for l in lanes::liveliest(t, 2).into_iter().map(|i| &t.automation[i]) {
            let Some(spec) = lanes::spec(t, &l.target) else { continue };
            let line = lanes::outline(&l.points, &spec, &s.time, r.inset_xy(0.0, 4.0));
            ui.p.polyline(&line, (1.0, hue_of(t).base.alpha(0.45)));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_lane(&mut self, ui: &mut Ui, desk: &Desk, s: &Scene, t: &innards_song::Track, i: usize, r: Rect, heard: bool, selected: &BTreeSet<u64>) {
        let hue = hue_of(t);
        let hair = ui.p.hair();
        ui.p.fill(r, 0.0, theme::FILM.alpha(0.45));
        ui.p.hline(r.x, r.right(), r.y, hair, theme::EDGE.alpha(0.55));
        // The clips as a faint backdrop.
        for c in t.clips.iter().filter(|c| s.time.sees(c.start, c.end())) {
            let c = clips::place(c, &s.time, r.inset_xy(0.0, 3.0));
            ui.p.fill(c, 2.0, hue.ink.alpha(0.16));
        }
        let Some(l) = t.automation.get(i) else { return };
        if l.folded {
            return lanes::draw_slim(ui, t, l, r, hue, &s.time);
        }
        if let Some((track, target, since)) = &self.lit
            && (*track, target) == (t.id, &l.target)
        {
            let k = 1.0 - ((ui.time() - since) / 1.6) as f32;
            if k > 0.0 {
                ui.p.fill(r, 0.0, hue.base.alpha(0.16 * k));
                ui.request_redraw();
            }
        }
        let mine = self.chosen.track == t.id && self.chosen.lane == i;
        let (mut flag, mut sweep) = (None, None);
        if let Some(Gesture::Points { track, lane, edit }) = &self.gesture
            && (*track, *lane) == (t.id, i)
        {
            (flag, sweep) = (edit.flag(&desk.p, *track, *lane), edit.sweep());
        }
        let hover = match self.hover() {
            Hit::Lane { track, lane, grab } if (track, lane) == (t.id, i) => Some(grab),
            _ => None,
        };
        let carried = matches!(self.gesture, Some(Gesture::Move { along: true, .. }));
        let carried = t.clips.iter().filter(|c| carried && selected.contains(&c.id)).map(|c| (c.start, c.end())).collect();
        let look = lanes::Look {
            hue,
            time: s.time,
            playing: s.playing.filter(|_| heard),
            hover,
            chosen: mine.then_some(&self.chosen.ticks),
            flag,
            sweep,
            bar: s.p.bar(),
            marks: &self.block_marks(t, i, carried),
        };
        lanes::draw(ui, t, l, r, &look);
    }

    /// A clip near the middle of what is to be seen, to point at.
    pub fn clip_in_view(&self, desk: &Desk) -> Option<Rect> {
        let lanes = self.layout.lanes;
        let to = vec2(lanes.center().x, lanes.y + lanes.h * 0.3);
        let clips = self.layout.rows.iter().filter_map(|row| Some((row.body(), desk.p.track(row.track)?)));
        let clips = clips.flat_map(|(body, t)| t.clips.iter().map(move |c| clips::place(c, &self.time, body)));
        let seen = clips.filter(|r| r.w > 40.0 && lanes.contains(r.center()) && r.bottom() < lanes.bottom());
        let far = |r: &Rect| (r.center() - to).len();
        seen.min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// The notes being played into a track.
    fn live<'a>(&self, desk: &'a Desk, track: u64) -> &'a [innards_song::Note] {
        desk.being_played().filter(|t| t.0 == track).map_or(&[], |t| t.1)
    }

    /// Notes or sound being recorded right now.
    fn draw_take(&mut self, ui: &mut Ui, desk: &Desk, lay: &Layout, time: &Time) {
        let Some((track, from)) = desk.recording_on() else { return };
        let Some(row) = lay.row(track) else { return };
        let b = row.body();
        let sound = desk.being_sung().map(|s| s.1);
        let (x0, x1) = match sound.as_ref().and_then(|s| s.round()) {
            Some((a, b)) => (time.pxf(a), time.pxf(b)),
            // The loop went back to its start before where this began.
            None if desk.now() < from as f64 && desk.p.loop_on => (time.px(desk.p.loop_range.0), time.pxf(desk.now())),
            None => (time.px(from), time.pxf(desk.now())),
        };
        if x1 > x0 {
            let r = rect(x0, b.y, x1 - x0, b.h);
            let fill = Paint::horizontal(theme::DYE.alpha(0.10), theme::DYE.alpha(0.24));
            ui.p.fill(r, theme::R_CONTROL, fill);
            ui.p.stroke(r, theme::R_CONTROL, 1.0, theme::DYE.alpha(0.8));
        }
        if let (Some(s), Some(t)) = (sound, desk.p.track(track)) {
            ui.clip(lay.lanes, 0.0, |ui| clips::growing(ui, &s, time, b, (x0, x1), hue_of(t)));
        }
        let live = self.live(desk, track);
        if let Some(t) = desk.p.track(track).filter(|_| !live.is_empty()) {
            let rows = self.pics.rows(t).with(live);
            ui.clip(lay.lanes, 0.0, |ui| clips::live(ui, live, time, b, rows, hue_of(t)));
        }
    }

    fn draw_playhead(&self, ui: &mut Ui, desk: &Desk, lay: &Layout, time: &Time) {
        let x = time.pxf(desk.now());
        let r = lay.stage();
        if x >= r.x - 1.0 && x <= r.right() + 80.0 {
            playhead(&mut ui.p, r, x, if desk.playing() { 72.0 } else { 0.0 });
        }
    }

    fn rename_clip(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, lay: &Layout, time: &Time) {
        let Some((Named::Clip(id), _)) = self.rename else { return };
        let place = p.clip(id).and_then(|(t, c)| Some(clips::place(c, time, lay.row(t.id)?.body())));
        let Some(r) = place.filter(|r| r.intersects(lay.lanes)) else {
            self.rename = None;
            return;
        };
        let x = (r.x + 6.0).max(lay.lanes.x + 6.0);
        self.rename_here(ui, desk, Named::Clip(id), rect(x, r.y + 2.0, (r.right() - x - 6.0).max(90.0), 16.0));
    }

    /// An empty song invites to begin.
    fn empty(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, lay: &Layout) {
        if !p.tracks.is_empty() || self.aim.is_some() {
            return;
        }
        let c = lay.lanes.center();
        let box_ = Rect::from_center(c - vec2(0.0, 10.0), 520.0f32.min(lay.lanes.w - 24.0), 168.0);
        let line = rect(box_.x, box_.y, box_.w, 24.0);
        ui.p.text_in(line, Align::Center, "What do you start with?", &theme::title());
        let mut run = None;
        let mut tiles = rect(box_.x, box_.y + 40.0, box_.w, 74.0);
        let w = (tiles.w + 8.0) / BEGIN.len() as f32;
        for (name, icon, device, tip) in BEGIN {
            let r = tiles.take_left(w);
            if begin_tile(ui, rect(r.x, r.y, w - 8.0, r.h), name, *icon, tip) {
                run = Some(acts::Act::Begin(device));
            }
        }
        let line = rect(box_.x, box_.y + 134.0, box_.w, theme::H_CONTROL);
        let text = "or drop a sound here, or";
        let st = theme::body().size(12.5).color(theme::BONE_DIM);
        let b = Button::new("Browse all sounds").with_icon(Icon::Search).tip_key("Browser", "Instruments, effects, samples and demos.", "cmd+b");
        let (tw, bw) = (ui.p.text_width(text, &st), b.width(ui, theme::H_CONTROL));
        let x = c.x - (tw + 12.0 + bw) * 0.5;
        ui.p.text_in(rect(x, line.y, tw + 1.0, line.h), Align::Left, text, &st);
        if b.show(ui, rect(x + tw + 12.0, line.y, bw, line.h)).clicked {
            run = Some(acts::Act::Shell("Browser"));
        }
        if let Some(a) = run {
            self.run(ui, desk, a);
        }
    }

    /// A lane with nothing in it says how to fill it, as long as its track is
    /// the selected one.
    fn invite(&self, ui: &mut Ui, desk: &Desk, p: &Project, lay: &Layout) {
        let Some(t) = desk.sel.track.and_then(|t| p.track(t)).filter(|t| t.clips.is_empty()) else { return };
        if self.gesture.is_some() || self.aim.is_some() || desk.is_recording() {
            return;
        }
        let text = match t.kind {
            TrackKind::Instrument if t.instrument.is_none() => "Choose an instrument below, or double-click to write notes",
            TrackKind::Instrument => "Double-click to write notes here, or press R to record",
            TrackKind::Audio if innards_host::WEB => "Drop a sound here",
            TrackKind::Audio => "Drop a sound here, or press R to record",
            _ => return,
        };
        let Some(r) = lay.row(t.id).map(|r| r.body()) else { return };
        ui.clip(lay.lanes, 0.0, |ui| {
            let line = rect(lay.lanes.x + 16.0, r.y, lay.lanes.w - 24.0, r.h);
            ui.p.text_in(line, Align::Left, &ui.hands(text), &theme::body().size(12.5).color(theme::BONE_DIM));
        });
    }

    /// Where automation is shown but none chosen yet, the usual controls are
    /// one click away; the menu on the left has all of them.
    fn offer_controls(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, lay: &Layout) {
        let mut picked = None;
        for row in &lay.rows {
            let track = p.track(row.track).filter(|t| t.automation.is_empty());
            let (Some(t), Some(r)) = (track, row.lanes.first()) else { continue };
            let bounds = if row.class == Class::Master { lay.floor } else { lay.lanes };
            ui.clip(bounds, 0.0, |ui| {
                let mut line = rect(bounds.x + 16.0, r.center().y - 12.0, bounds.w - 24.0, 24.0);
                let st = theme::body().size(12.5).color(theme::BONE_DIM);
                let w = ui.p.text_in(line, Align::Left, "Automate", &st);
                line.skip_left(w + 10.0);
                for (target, name) in lanes::usual(p, t) {
                    let b = Button::new(&name).id((t.id, "usual", &name)).framed().tip(&name, "Draw how it moves over time.");
                    let at = line.take_left(b.width(ui, line.h));
                    line.skip_left(6.0);
                    ui.name(&format!("automate {name}"), at);
                    if b.show(ui, at).clicked {
                        picked = Some((t.id, target));
                    }
                }
            });
        }
        if let Some((track, target)) = picked {
            desk.select_track(track);
            self.run(ui, desk, acts::Act::Lane(lanes::LaneAct::Add(target)));
        }
    }

    /// Loop range and swept time, over all tracks.
    fn draw_ranges(&self, ui: &mut Ui, desk: &Desk, p: &Project, r: Rect, time: &Time) {
        let hair = ui.p.hair();
        if p.loop_on {
            for t in [p.loop_range.0, p.loop_range.1] {
                ui.p.vline(time.px(t), r.y, r.bottom(), hair, theme::BONE.alpha(0.28));
            }
        }
        if let Some(end) = p.ends_at {
            // What comes after it isn't in the export.
            let x = time.px(end).max(r.x);
            ui.p.fill(rect(x, r.y, (r.right() - x).max(0.0), r.h), 0.0, theme::FILM.alpha(0.45));
            ui.p.vline(time.px(end), r.y, r.bottom(), hair, theme::BONE.alpha(0.45));
        }
        for m in &p.markers {
            ui.p.line(vec2(time.px(m.tick), r.y), vec2(time.px(m.tick), r.bottom()), Stroke::new(hair, theme::BONE.alpha(0.2)).dashed(2.0, 4.0));
        }
        if let Some((a, b)) = desk.sel.range.filter(|_| !matches!(self.gesture, Some(Gesture::Band { .. }))) {
            let (x0, x1) = (time.px(a), time.px(b));
            ui.p.fill(rect(x0, r.y, x1 - x0, r.h), 0.0, theme::DYE.alpha(0.045));
            for x in [x0, x1] {
                ui.p.vline(x, r.y, r.bottom(), hair, theme::DYE.alpha(0.55));
            }
        }
        // Where paste, split and play happen, if the playhead is elsewhere.
        if (desk.now() - desk.cursor as f64).abs() > 1.0 {
            let x = time.px(desk.cursor);
            ui.p.line(vec2(x, r.y), vec2(x, r.bottom()), Stroke::new(1.0, theme::BONE.alpha(0.3)).dashed(3.0, 3.0));
        }
    }

    fn draw_band(&self, ui: &mut Ui, lay: &Layout, time: &Time) {
        let Some(Gesture::Band { from, to, .. }) = &self.gesture else { return };
        let y = |v: f32| v - self.scroll + lay.lanes.y;
        let a = vec2(time.pxf(from.0), y(from.1));
        let b = vec2(time.pxf(to.0), y(to.1));
        let r = Rect::from_points(a, b).intersect(lay.lanes);
        ui.p.plate(r, 2.0, theme::DYE.alpha(0.07), 1.0, theme::DYE.alpha(0.75));
    }

    fn edge_of_heads(&mut self, ui: &mut Ui, r: Rect) {
        if self.narrow {
            return;
        }
        // Left of the edge, to leave clips at the very beginning their own.
        let gap = rect(r.x + self.head_w - 3.0, r.y, 1.0, r.h);
        let most = (r.w * 0.5).max(150.0);
        innards_ui::widgets::splitter(ui, "heads", gap, &mut self.wide_w, 150.0..=most, false);
    }
}

/// Stable id for things of a track.
fn track_id(ui: &Ui, track: u64, what: &str) -> Id {
    ui.id(id_of(&(track, what)))
}
