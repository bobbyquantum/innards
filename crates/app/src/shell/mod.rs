//! The frame around the views: top bar, depth rail, stage with the dive
//! transition, dock, browser drawer, dialogs.

mod about;
#[cfg(any(test, target_family = "wasm"))]
mod check;
mod commands;
mod dialogs;
mod donor;
#[cfg(test)]
mod fingers;
mod kept;
mod keys;
mod news;
#[cfg_attr(target_family = "wasm", path = "panels_web.rs")]
mod panels;
pub(crate) mod pins;
mod sheet;
mod small;
mod steps;
mod strip;
mod stumble;
#[cfg(test)]
mod tests;
mod top;

use std::cell::RefCell;

use innards_ui::theme;
use innards_ui::widgets::{Depth, Dive, Palette, PaletteItem, RAIL_W, Tabs, depth_rail, splitter};
use innards_ui::{App, Icon, Rect, Toast, ToastKind, Ui, ease_out_expo};

use crate::desk::{Desk, Dock, Place};
use crate::parts::catalogue::Entry;
use crate::parts::ear::Ear;
use crate::views::Views;
use crate::views::show::Show;

const TOP_H: f32 = 44.0;
/// Opens and closes the visualiser.
const SHOW_KEY: &str = "cmd+shift+f";
/// The command for what a hand has put against its curve.
const KEEP: &str = "Keep my setting";
const DIVE_SECONDS: f64 = 0.34;

pub struct Shell {
    pub desk: Desk,
    pub(crate) views: Views,
    /// Takes the whole window while it is on.
    pub show: Show,
    ear: Ear,
    keys: keys::Keys,
    strip: strip::Strip,
    dialogs: dialogs::Dialogs,
    about: about::About,
    #[cfg(any(test, target_family = "wasm"))]
    check: check::Check,
    donor: donor::Donor,
    /// The field of the tempo, to type into.
    tempo_id: Option<innards_ui::Id>,
    picker: crate::parts::pick::Picker,
    pub(crate) bouncer: crate::parts::bounce::Bouncer,
    pub dock_open: bool,
    /// Once the user chose one; until then it goes by the window.
    dock_h: Option<f32>,
    /// Where it begins, as last drawn.
    dock_at: Option<f32>,
    /// How there is room for all this.
    shape: small::Shape,
    /// On phones: a page of the dock is shown, not the song.
    paged: bool,
    /// The song that was on show, by [`Desk::songs`].
    song_seen: u64,
    pub browser_open: bool,
    pub browser_w: f32,
    travel: Travel,
    stumbles: stumble::Stumbles,
    /// Get up after a stumble even without a person in front of it.
    pub(crate) forgiving: bool,
    #[cfg(test)]
    trip: bool,
    pub steps: steps::Steps,
    /// Times of the taps that set the tempo.
    taps: Vec<f64>,
    /// What the open palette offers besides commands.
    found: Option<(Vec<Entry>, Vec<PaletteItem>)>,
    /// Where the play, piano and search buttons were drawn.
    play_at: Option<Rect>,
    piano_at: Option<Rect>,
    search_at: Option<Rect>,
    /// The stage, and the part of it above the dock.
    stage_at: Rect,
    story_at: Rect,
    /// Height of the bars at the bottom, for what floats there.
    under: f32,
}

/// The way through the depths as last seen, and the move being animated.
#[derive(Default)]
struct Travel {
    moves: u64,
    /// Places from the top down, each with the rectangle it was opened from.
    way: Vec<(Place, Rect)>,
    moving: Option<Move>,
}

#[derive(Clone)]
struct Move {
    outer: Place,
    inner: Place,
    from: Rect,
    inward: bool,
    since: f64,
}

impl Travel {
    fn update(&mut self, desk: &mut Desk, stage: Rect, now: f64) {
        if self.way.is_empty() {
            self.way = desk.depth().iter().map(|p| (p.clone(), middle(stage))).collect();
        }
        if desk.moves == self.moves {
            return;
        }
        self.moves = desk.moves;
        let from = desk.dive_from.take().unwrap_or(middle(stage));
        let new = desk.depth();
        let shared = new.iter().zip(&self.way).take_while(|(a, b)| **a == b.0).count();
        let old = self.way.last().map(|w| w.0.clone()).unwrap_or(Place::Home);
        let here = desk.place().clone();
        self.moving = if shared == new.len() {
            let (_, from) = self.way.get(shared).cloned().unwrap_or((Place::Home, from));
            Some(Move { outer: here, inner: old, from, inward: false, since: now })
        } else {
            Some(Move { outer: old, inner: here, from, inward: true, since: now })
        };
        self.way.truncate(shared);
        self.way.extend(new[shared..].iter().map(|p| (p.clone(), from)));
    }

    /// The transition to draw now, if any.
    fn moment(&mut self, stage: Rect, now: f64) -> Option<(Dive, Place, Place)> {
        let m = self.moving.as_ref()?;
        let done = ((now - m.since) / DIVE_SECONDS) as f32;
        if done >= 1.0 {
            self.moving = None;
            return None;
        }
        let e = ease_out_expo(done);
        let t = if m.inward { e } else { 1.0 - e };
        Some((Dive { from: m.from, to: stage, t }, m.outer.clone(), m.inner.clone()))
    }
}

fn middle(stage: Rect) -> Rect {
    stage.centered(stage.w * 0.6, stage.h * 0.6)
}

impl Shell {
    pub fn new(desk: Desk) -> Self {
        Self {
            steps: steps::Steps::new(desk.is_live()),
            taps: Vec::new(),
            found: None,
            play_at: None,
            piano_at: None,
            search_at: None,
            stage_at: Rect::default(),
            story_at: Rect::default(),
            under: 0.0,
            desk,
            views: Views::default(),
            show: Show::default(),
            ear: Ear::default(),
            keys: keys::Keys::default(),
            strip: Default::default(),
            dialogs: dialogs::Dialogs::default(),
            about: about::About::default(),
            #[cfg(any(test, target_family = "wasm"))]
            check: Default::default(),
            donor: donor::Donor::default(),
            tempo_id: None,
            picker: Default::default(),
            bouncer: Default::default(),
            dock_open: true,
            dock_h: None,
            dock_at: None,
            shape: Default::default(),
            paged: false,
            song_seen: 0,
            browser_open: false,
            browser_w: 300.0,
            travel: Travel::default(),
            stumbles: Default::default(),
            forgiving: false,
            #[cfg(test)]
            trip: false,
        }
    }

    /// Skip the transition in progress (pictures).
    pub fn arrive(&mut self) {
        self.travel.moving = None;
    }

    /// Offer other demos than the real ones (pictures, tests).
    pub fn show_demos(&mut self, songs: &'static [innards_content::songs::Song]) {
        self.views.home.songs = songs;
        self.views.browser.songs = songs;
    }

    /// Nothing that is on screen is still being made (pictures).
    pub fn settled(&self) -> bool {
        let shelf = !self.browser_open || crate::parts::catalogue::ready().is_some();
        shelf && (*self.desk.place() != Place::Home || self.views.home.is_ready())
    }

    /// What the next file panel will say (pictures, tests: there is nobody
    /// to ask).
    pub fn answer(&mut self, path: std::path::PathBuf) {
        self.dialogs.answers.push_back(path);
    }

    /// Where we are, in words (scripted sessions).
    pub fn state(&self) -> String {
        let d = &self.desk;
        let way: Vec<String> = d.depth().iter().map(|p| crate::parts::place_name(d, p)).collect();
        let track = d.sel.track.and_then(|t| d.p.track(t)).map(|t| t.name.as_str());
        let bar = d.p.bar() as f64;
        let clip = |c: &std::sync::Arc<innards_song::Clip>| {
            format!("{} {}+{}", c.name, c.start as f64 / bar + 1.0, c.len as f64 / bar)
        };
        let tracks = d.p.tracks.iter().filter(|t| d.p.tracks.len() < 9 || d.sel.track == Some(t.id));
        let clips = tracks.map(|t| format!("\n  {}: {}", t.name, t.clips.iter().map(clip).collect::<Vec<_>>().join(", ")));
        format!(
            "{} | dock {:?} | track {track:?} | {} clips selected | playing {} at {:.2} | undo {:?}{}",
            way.join(" > "),
            d.dock,
            d.sel.clips.len(),
            d.playing(),
            d.now() / bar + 1.0,
            d.can_undo(),
            clips.collect::<String>(),
        )
    }

    fn stage(&mut self, ui: &mut Ui, stage: Rect) {
        let now = ui.time();
        self.travel.update(&mut self.desk, stage, now);
        let moment = self.travel.moment(stage, now);
        if let Some((dive, outer, inner)) = moment {
            ui.request_redraw();
            let me = RefCell::new(&mut *self);
            dive.show(
                ui,
                |ui| me.borrow_mut().place(ui, stage, &outer),
                |ui| me.borrow_mut().place(ui, stage, &inner),
            );
        } else {
            let here = self.desk.place().clone();
            // Home has the whole window behind it.
            let visible = if here == Place::Home { ui.window() } else { stage };
            ui.clip(visible, 0.0, |ui| self.place(ui, stage, &here));
        }
    }

    fn place(&mut self, ui: &mut Ui, r: Rect, place: &Place) {
        ui.scope(format!("{place:?}"), |ui| match place {
            Place::Song => self.song(ui, r),
            other => self.views.show(ui, &mut self.desk, r, other),
        });
    }

    /// The part of the stage above the dock.
    fn song_room(&self, r: Rect) -> Rect {
        let h = if self.dock_open { self.dock_at.map_or(r.h, |y| y - r.y) } else { r.h };
        Rect { h, ..r }
    }

    /// Arrangement and dock.
    fn song(&mut self, ui: &mut Ui, mut r: Rect) {
        if self.shape != small::Shape::Full {
            return self.small_song(ui, r);
        }
        if !self.dock_open {
            // Its tabs stay: whoever closed it can see how to get it back.
            let bar = r.take_bottom(30.0);
            ui.toast_floor(bar.y);
            self.closed_dock(ui, bar);
        }
        if self.dock_open {
            let most = (r.h - 160.0).max(120.0);
            // Low windows keep room for tracks.
            let mut h = self.dock_h.unwrap_or((r.h * 0.38).clamp(250.0, 312.0)).clamp(120.0, most);
            let before = h;
            let dock = r.take_bottom(h);
            let gap = r.take_bottom(5.0);
            splitter(ui, "dock", gap, &mut h, 120.0..=most, true);
            if h != before {
                self.dock_h = Some(h);
            }
            self.dock_at = Some(gap.y);
            // Messages stay off its knobs.
            ui.toast_floor(gap.y);
            self.dock(ui, dock);
        }
        ui.clip(r, 0.0, |ui| ui.scope("arrange", |ui| self.views.arrange.show(ui, &mut self.desk, r)));
    }

    fn dock(&mut self, ui: &mut Ui, mut r: Rect) {
        let mut head = r.take_top(30.0);
        let mut i = self.desk.dock as usize;
        head.take_left(8.0);
        let tabs = head.take_left(260.0);
        if Tabs::new("dock").show(ui, tabs, &mut i, &["Devices", "Clip", "Mixer"]).changed() {
            self.desk.dock = [Dock::Devices, Dock::Clip, Dock::Mixer][i];
        }
        let close = head.take_right(30.0);
        let b = innards_ui::widgets::Button::icon(Icon::ChevronDown).tip_key("Close dock", "", "cmd+j");
        if b.show(ui, close).clicked {
            self.dock_open = false;
        }
        ui.clip(r.union(head), 0.0, |ui| self.views.dock(ui, &mut self.desk, r, head));
    }

    /// What is left of the dock when it is closed: a click opens it.
    fn closed_dock(&mut self, ui: &mut Ui, r: Rect) {
        let hair = ui.p.hair();
        ui.p.hline(r.x, r.right(), r.y, hair, theme::EDGE);
        let mut head = r;
        head.take_left(8.0);
        let tabs = head.take_left(260.0);
        // Nothing is chosen, so that a click on any of them says something.
        let mut i = usize::MAX;
        if Tabs::new("closed dock").show(ui, tabs, &mut i, &["Devices", "Clip", "Mixer"]).changed() {
            if let Some(dock) = [Dock::Devices, Dock::Clip, Dock::Mixer].get(i) {
                self.desk.dock = *dock;
            }
            self.dock_open = true;
        }
        let open = head.take_right(30.0);
        let b = innards_ui::widgets::Button::icon(Icon::ChevronUp).tip_key("Open dock", "", "cmd+j");
        if b.show(ui, open).clicked {
            self.dock_open = true;
        }
    }

    fn rail(&mut self, ui: &mut Ui, r: Rect) {
        let mut depth: Vec<Place> = self.desk.depth().to_vec();
        let here = depth.len() - 1;
        if here == 0 {
            if !self.desk.has_song() {
                return;
            }
            // The song is still open, and the way back to it is where it was.
            depth.push(Place::Song);
        }
        let names: Vec<String> = depth.iter().map(|p| crate::parts::place_name(&self.desk, p)).collect();
        let levels: Vec<Depth> = depth
            .iter()
            .zip(&names)
            .map(|(p, label)| Depth {
                label,
                hue: crate::parts::place_hue(&self.desk, p),
                icon: crate::parts::place_icon(&self.desk, p),
            })
            .collect();
        let inner = Rect { y: r.y + 14.0, h: r.h - 14.0, ..r };
        let desk = &self.desk;
        let rail = depth_rail(ui, inner, &levels, here, |ui, i, r| crate::parts::thumb::place(ui, desk, &depth[i], r));
        match rail.picked {
            Some(i) if i > here => {
                self.desk.dive_from = Some(ui.p.to_window().apply_rect(rail.tiles[i].1));
                self.desk.go([]);
            }
            Some(i) => self.desk.surface_to(i),
            None => ui.scope("pins", |ui| self.pins(ui, r, &rail, &depth)),
        }
        let hair = ui.p.hair();
        ui.p.vline(r.right(), r.y, r.bottom(), hair, theme::EDGE);
    }

    fn first_steps(&mut self, ui: &mut Ui, stage: Rect) {
        let scene = steps::Scene {
            playing: self.desk.playing(),
            depth: self.desk.depth().len(),
            palette: Palette::is_open(ui),
            keys: self.keys.on,
            play: self.play_at,
            piano: self.piano_at,
            stage,
            clip: self.views.arrange.clip_in_view(&self.desk),
            search: self.search_at,
        };
        self.steps.show(ui, &self.desk.library, &scene);
    }

    fn full_frame(&mut self, ui: &mut Ui, mut r: Rect) {
        let top = r.take_top(TOP_H);
        if self.has_strip(ui) {
            let at = r.take_bottom(strip::STRIP);
            self.strip(ui, at, false);
            ui.toast_floor(at.y);
        }
        if self.keys.on && ui.is_touch() && self.desk.depth().len() > 1 {
            let at = r.take_bottom(keys::Keys::height(r));
            self.keys.piano(ui, &self.desk, at);
        }
        self.under = ui.window().bottom() - r.bottom();
        let rail = r.take_left(RAIL_W);
        if self.browser_open && self.desk.depth().len() > 1 {
            let drawer = r.take_right(self.browser_w);
            let gap = r.take_right(5.0);
            splitter(ui, "browser", gap, &mut self.browser_w, 220.0..=520.0, true);
            ui.clip(drawer, 0.0, |ui| ui.scope("browser", |ui| self.views.browser.show(ui, &mut self.desk, drawer)));
            if std::mem::take(&mut self.views.browser.leave) {
                self.browser_open = false;
                ui.request_redraw();
            }
        }
        self.stage(ui, r);
        #[cfg(test)]
        assert!(!self.trip || self.desk.depth().len() < 3, "tripped");
        self.rail(ui, rail);
        self.top(ui, top);
        (self.stage_at, self.story_at) = (r, self.song_room(r));
    }

    fn notices(&mut self, ui: &mut Ui) {
        for n in std::mem::take(&mut self.desk.notices) {
            let kind = if n.bad { ToastKind::Error } else { ToastKind::Ok };
            ui.toast(Toast::new(n.text).kind(kind));
        }
        if let Some(text) = self.desk.went_back() {
            ui.toast(Toast::new(text).action(KEEP, "Edit", KEEP));
        }
    }

    fn title(&self, ui: &mut Ui) {
        let dot = if self.desk.is_dirty() { " •" } else { "" };
        ui.set_title(format!("{}{dot}", self.desk.p.name));
    }
}

impl App for Shell {
    fn frame(&mut self, ui: &mut Ui) {
        self.desk.tick(ui.dt());
        if !ui.pointer_down() && self.desk.no_button(ui.dt()) {
            ui.request_redraw_after(0.1);
        }
        self.ear.listen(&self.desk, ui.dt());
        self.keys.play(ui, &self.desk);
        self.show.keys(ui, &self.desk);
        crate::parts::links::escape(ui, &mut self.desk);
        self.commands(ui);

        let r = ui.window();
        ui.p.film(r);
        self.shape = small::Shape::of(r);
        self.desk.dock_alone = self.shape != small::Shape::Full;
        if self.show.is_on(&self.desk) {
            (self.under, self.piano_at) = (0.0, None);
            ui.scope("show", |ui| self.show.show(ui, &mut self.desk, &self.ear));
        } else if self.desk.dock_alone {
            self.small_frame(ui, r);
        } else {
            self.full_frame(ui, r);
        }
        self.picker.show(ui, &mut self.desk);
        let up = self.under + if self.desk.exporting().is_some() { 66.0 } else { 0.0 };
        self.bouncer.show(ui, &mut self.desk, up);
        self.dialogs(ui);
        self.donor(ui);
        crate::parts::links::card(ui, &mut self.desk, TOP_H);
        self.palette(ui);
        self.about(ui);
        // One thing at a time.
        #[cfg(any(test, target_family = "wasm"))]
        let checks = !self.show.is_on(&self.desk) && self.check(ui, self.story_at);
        #[cfg(not(any(test, target_family = "wasm")))]
        let checks = false;
        if !checks && !self.show.is_on(&self.desk) && !self.story(ui, self.story_at) {
            self.first_steps(ui, self.stage_at);
        }
        if let Some(at) = self.piano_at.filter(|_| self.desk.has_song()) {
            self.keys.lesson(ui, &self.desk, at);
        }
        self.notices(ui);
        self.title(ui);

        if self.desk.playing() || self.ear.hears() || self.desk.exporting().is_some() || self.desk.opening().is_some() || self.desk.saving().is_some() || self.desk.hearing().is_some() || self.desk.is_turned() {
            ui.request_redraw();
        } else {
            // Notice MIDI playing and unplugged sound cards.
            ui.request_redraw_after(0.1);
        }
    }

    fn recovered(&mut self) -> bool {
        // Tests and pictures should fail loudly.
        (self.desk.is_live() || self.forgiving) && self.get_up()
    }

    fn close_requested(&mut self) -> bool {
        self.dialogs.may_close(&mut self.desk)
    }

    fn files_dropped(&mut self, files: &[std::path::PathBuf], at: innards_ui::Vec2) {
        self.views.files_dropped(&mut self.desk, files, Some(at));
    }

    fn files_opened(&mut self, files: &[std::path::PathBuf]) {
        self.views.files_dropped(&mut self.desk, files, None);
    }
}

impl Shell {
    fn palette(&mut self, ui: &mut Ui) {
        if !Palette::is_open(ui) {
            self.found = None;
            return;
        }
        // Made once when it opens: nothing changes behind it.
        let found = match self.found.take() {
            Some(f) => f,
            None => {
                self.desk.packs.look(&self.desk.library);
                let entries = crate::parts::catalogue::entries(&self.desk);
                let items = entries.iter().map(|e| e.item()).collect();
                (entries, items)
            }
        };
        if let Some(i) = Palette::show(ui, &found.1) {
            found.0[i].run(&mut self.desk);
        }
        self.found = Some(found);
    }
}
