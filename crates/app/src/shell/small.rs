//! The frame on a phone: one thing at a time, chosen in a bar at the thumb.
//! The bar at the top keeps to what is always needed; the rest of it is in a
//! menu.

use innards_song::{MASTER, TrackKind};
use innards_ui::theme::{self, NEUTRAL};
use innards_ui::widgets::{Button, Level, Meter, Palette};
use innards_ui::{Align, Icon, Placement, Rect, Sense, Ui, rect, vec2};

use super::Shell;
use super::strip::{STRIP, cell_button};
use crate::desk::{Dock, Place};
use crate::parts::{hue_of, place_name, track_icon};

/// How the frame is laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    /// Arrangement, dock and browser beside each other.
    #[default]
    Full,
    /// A phone held upright: bars at the bottom.
    Tall,
    /// A phone on its side: bars at the sides.
    Wide,
}

impl Shape {
    /// Windows on a computer are never this small.
    pub fn of(w: Rect) -> Self {
        match (w.w >= 640.0 && w.h >= 480.0, w.h >= w.w) {
            (true, _) => Self::Full,
            (_, true) => Self::Tall,
            _ => Self::Wide,
        }
    }
}

const TOP: f32 = 46.0;
/// Height of the bar that chooses, or its width at the side.
const BAR: f32 = 54.0;
/// What a page says about itself above it.
const HEAD: f32 = 44.0;

const PAGES: [(&str, Icon, Option<Dock>); 5] = [
    ("Song", Icon::Arrangement, None),
    ("Devices", Icon::Synth, Some(Dock::Devices)),
    ("Clip", Icon::Note, Some(Dock::Clip)),
    ("Mixer", Icon::Mixer, Some(Dock::Mixer)),
    ("Home", Icon::Home, None),
];

impl Shell {
    pub(super) fn small_frame(&mut self, ui: &mut Ui, mut r: Rect) {
        // Another song begins with itself, not with the page of the last one.
        if std::mem::replace(&mut self.song_seen, self.desk.songs) != self.desk.songs {
            (self.paged, self.browser_open) = (false, false);
        }
        let inside = self.desk.depth().len() > 1;
        let tall = self.shape == Shape::Tall;
        let top = r.take_top(TOP);
        let strip = self.has_strip(ui);
        // The keyboard on the screen needs the room.
        let typing = ui.is_typing() && ui.is_touch() && r.h < 420.0;
        if (inside || self.desk.has_song()) && !typing {
            let bar = if tall { r.take_bottom(BAR) } else { r.take_left(BAR) };
            self.pages(ui, bar);
        }
        if strip {
            let at = if tall { r.take_bottom(STRIP) } else { r.take_right(STRIP) };
            self.strip(ui, at, true);
        }
        if tall {
            ui.toast_floor(r.bottom());
        }
        (self.stage_at, self.story_at) = (r, r);
        self.under = ui.window().bottom() - r.bottom();
        if self.keys.on && ui.is_touch() && inside {
            let at = r.take_bottom(super::keys::Keys::height(r));
            self.keys.piano(ui, &self.desk, at);
        }
        if self.browser_open && inside {
            ui.clip(r, 0.0, |ui| ui.scope("browser", |ui| self.views.browser.show(ui, &mut self.desk, r)));
            if std::mem::take(&mut self.views.browser.leave) {
                self.browser_open = false;
                ui.request_redraw();
            }
        } else {
            self.stage(ui, r);
        }
        self.small_top(ui, top);
    }

    /// The page we are on, by its place in [`PAGES`].
    fn page(&self) -> usize {
        match self.desk.place() {
            Place::Home => 4,
            Place::Song if !self.paged => 0,
            Place::Song => 1 + self.desk.dock as usize,
            Place::Clip(_) | Place::Sample(_) => 2,
            Place::Mixer => 3,
            _ => 1,
        }
    }

    fn pages(&mut self, ui: &mut Ui, r: Rect) {
        ui.interact(ui.id("pages"), r, Sense::BLOCK);
        ui.p.fill(r, 0.0, theme::FILM.alpha(0.9));
        let hair = ui.p.hair();
        let tall = r.w > r.h;
        if tall {
            ui.p.hline(r.x, r.right(), r.y, hair, theme::EDGE);
        } else {
            ui.p.vline(r.right(), r.y, r.bottom(), hair, theme::EDGE);
        }
        let here = self.page();
        let each = if tall { r.w } else { r.h } / PAGES.len() as f32;
        for (i, (name, icon, dock)) in PAGES.into_iter().enumerate() {
            let at = i as f32 * each;
            let cell = if tall { Rect { x: r.x + at, w: each, ..r } } else { Rect { y: r.y + at, h: each, ..r } };
            let on = i == here && !self.browser_open;
            if !cell_button(ui, cell, name, icon, on, true).clicked {
                continue;
            }
            self.browser_open = false;
            if name == "Home" {
                self.desk.surface_to(0);
                continue;
            }
            self.paged = dock.is_some();
            if let Some(d) = dock {
                self.desk.dock = d;
            }
            self.desk.go([]);
        }
    }

    /// The song, or one of the pages that are docked under it elsewhere.
    pub(super) fn small_song(&mut self, ui: &mut Ui, mut r: Rect) {
        // Someone wants to see how a knob moves.
        self.paged &= self.desk.show_lane.is_none();
        if !self.paged {
            return ui.clip(r, 0.0, |ui| ui.scope("arrange", |ui| self.views.arrange.show(ui, &mut self.desk, r)));
        }
        let mut head = r;
        if self.desk.dock != Dock::Mixer {
            head = r.take_top(HEAD);
            let hair = ui.p.hair();
            ui.p.hline(r.x, r.right(), r.y, hair, theme::EDGE);
            let at = head.take_left((head.w * 0.42).clamp(120.0, 220.0));
            self.track_choice(ui, at);
        }
        ui.clip(r.union(head), 0.0, |ui| self.views.dock(ui, &mut self.desk, r, head));
    }

    /// Whose devices or clip these are, and those of the other tracks.
    fn track_choice(&mut self, ui: &mut Ui, r: Rect) {
        let track = self.desk.sel.track.and_then(|t| self.desk.p.track(t)).cloned();
        let id = ui.id("track choice");
        let resp = ui.interact(id, r, Sense::CLICK);
        ui.name("track choice", r);
        let mut x = r.inset_xy(10.0, 0.0);
        let hue = track.as_ref().map_or(NEUTRAL, |t| hue_of(t));
        if let Some(t) = &track {
            ui.p.icon(track_icon(t), x.take_left(18.0).center(), 16.0, hue.base);
            x.take_left(8.0);
        }
        ui.p.icon(Icon::ChevronDown, x.take_right(12.0).center(), 9.0, theme::BONE_DIM);
        x.take_right(4.0);
        let name = track.as_ref().map_or("Choose a track", |t| t.name.as_str());
        let name = ui.p.ellipsize(name, &theme::strong(), x.w);
        ui.p.text_in(x, Align::Left, &name, &theme::strong());
        if resp.clicked {
            ui.toggle_popup(id, r);
        }
        let mut to = None;
        ui.menu(id, |m| {
            for t in self.desk.p.tracks.iter().filter(|t| t.kind != TrackKind::Bus || self.desk.dock == Dock::Devices) {
                if m.check(&t.name, self.desk.sel.track == Some(t.id)) {
                    to = Some(t.id);
                }
            }
            if self.desk.dock == Dock::Devices && m.check("Master", self.desk.sel.track == Some(MASTER)) {
                to = Some(MASTER);
            }
        });
        if let Some(t) = to {
            self.desk.select_track(t);
            // Its clip, not the one of the track before.
            self.desk.sel.clips.clear();
        }
    }

    fn small_top(&mut self, ui: &mut Ui, r: Rect) {
        let home = self.desk.depth().len() < 2;
        if home {
            // Cards pass below it.
            ui.p.fill(r, 0.0, theme::FILM.alpha(0.8));
            return self.right_side(ui, r, true, 0.0);
        }
        ui.p.fill(r, 0.0, theme::FILM.alpha(0.85));
        let hair = ui.p.hair();
        ui.p.hline(r.x, r.right(), r.bottom(), hair, theme::EDGE);
        let mut x = r.inset_xy(4.0, 0.0);
        let square = |r: Rect| r.centered(40.0, 40.0);
        if self.desk.depth().len() > 2 {
            let b = Button::icon(Icon::ChevronLeft).id("back").tip("Back", "");
            if b.show(ui, square(x.take_left(38.0))).clicked {
                self.desk.surface();
            }
        }
        let playing = self.desk.playing();
        let at = square(x.take_left(42.0));
        self.play_at = Some(at);
        let play = Button::icon(if playing { Icon::Stop } else { Icon::Play }).id("play").on(playing);
        if play.tip("Play / stop", "Stops where it started.").show(ui, at).clicked {
            self.desk.toggle_play();
        }
        ui.name("Play / stop", at);
        let at = square(x.take_left(42.0));
        self.record_button(ui, at);
        self.clock(ui, x.take_left(92.0));

        let at = square(x.take_right(42.0));
        let b = Button::icon(Icon::Menu).id("small menu button").tip("More", "");
        let more = b.show(ui, at);
        ui.name("Menu", at);
        // The narrowest phones do without: a tap with two fingers does it too.
        if x.w > 42.0 + 56.0 {
            let undo = self.desk.can_undo().is_some();
            let at = square(x.take_right(42.0));
            if Button::icon(Icon::Undo).enabled(undo).tip("Undo", "Also a tap with two fingers.").show(ui, at).clicked {
                self.desk.undo();
            }
            ui.name("Undo", at);
        }
        // Lying on its side a phone has room for it; else it is in the menu.
        if x.w > 360.0 {
            let at = square(x.take_right(42.0));
            if Button::icon(Icon::Save).id("save song").tip("Save the song", "").show(ui, at).clicked {
                self.dialogs.save(&mut self.desk, ui.waker());
            }
            ui.name("Save song", at);
        }
        x = x.inset_xy(6.0, 0.0);
        let name = match self.desk.place() {
            Place::Song => self.desk.p.name.clone(),
            place => place_name(&self.desk, place),
        };
        let resp = ui.interact(ui.id("song name"), x, Sense::CLICK);
        ui.name("song name", x);
        let st = theme::strong();
        let shown = ui.p.ellipsize(&name, &st, x.w - 8.0);
        let w = ui.p.text_in(x, Align::Left, &shown, &st);
        if self.desk.is_dirty() {
            ui.p.circle(vec2(x.x + w + 6.0, x.center().y), 2.2, theme::BONE_DIM);
        }
        self.about.name_at = Some(x);
        self.about.open |= resp.clicked;
        self.small_menu(ui, more.clicked, r);
    }

    /// Everything the bar at the top has on larger screens.
    fn small_menu(&mut self, ui: &mut Ui, toggle: bool, under: Rect) {
        const ROW: f32 = 44.0;
        const ENTRIES: [(&str, &str, Icon); 9] = [
            ("Redo", "Redo", Icon::Redo),
            ("Save", "Save", Icon::Save),
            ("Visualiser", "Visualiser", Icon::Eye),
            ("Browser", "Browser", Icon::Sampler),
            ("", "Find…", Icon::Search),
            ("About this song", "About", Icon::Info),
            ("Export audio…", "Export…", Icon::Export),
            ("Download song", "Download", Icon::File),
            ("Settings", "Settings", Icon::Settings),
        ];
        let id = ui.id("small menu");
        if toggle {
            ui.toggle_popup(id, Rect { x: under.right(), w: 0.0, ..under });
        }
        let commands: Vec<(String, innards_ui::Id)> = ui.commands().iter().map(|c| (c.name.clone(), c.id)).collect();
        let there = |name: &str| commands.iter().find(|c| c.0 == name).map(|c| c.1);
        // On a computer a song is a folder already, and the strip has redo.
        let entries = ENTRIES.into_iter().filter(|e| (e.0 != "Download song" || innards_host::WEB) && (e.0 != "Redo" || !ui.is_touch()));
        let mut entries: Vec<(String, String, Icon)> = entries.map(|(c, t, i)| (c.into(), t.into(), i)).collect();
        // There is no bar at the side with the pins.
        let room = ((ui.window().h - 60.0 - 142.0 - 24.0) / ROW).max(0.0) as usize * 2;
        entries.extend(self.pin_entries().into_iter().take(room.saturating_sub(entries.len())));
        let rows = entries.len().div_ceil(2);
        let size = vec2(354.0f32.min(ui.window().w - 16.0), 24.0 + 2.0 * 46.0 + 26.0 + rows as f32 * ROW);
        let mut chosen = None;
        ui.popover(id, size, Placement::Below, |ui, mut r| {
            let mut row = r.take_top(46.0).flow_x(6.0);
            self.transport_buttons(ui, &mut |w| row.next_centered(w + 6.0, 38.0));
            let line = r.take_top(46.0);
            self.readout(ui, line.centered(line.w.min(super::top::readout_w(4)), 34.0), 4);
            let mut line = r.take_top(26.0);
            self.load(ui, line.take_right(40.0));
            line.take_right(10.0);
            let m = self.desk.level(MASTER);
            let channels = [0, 1].map(|c| Level { peak: m.peak[c], rms: m.rms[c] });
            Meter::new("master").graded().horizontal().show(ui, line.centered(line.w, 10.0), &channels);
            let w = r.w * 0.5;
            for (i, (command, text, icon)) in entries.into_iter().enumerate() {
                let at = rect(r.x + (i % 2) as f32 * w, r.y + (i / 2) as f32 * ROW, w, ROW).inset(2.0);
                let does = there(&command);
                let find = command.is_empty();
                let b = Button::new(&text).id(("menu", &text)).with_icon(icon).ghost().align(Align::Left).enabled(find || does.is_some());
                if b.show(ui, at).clicked {
                    chosen = Some(does);
                }
                ui.name(&format!("menu {text}"), at);
            }
        });
        if let Some(does) = chosen {
            ui.close_popup(id);
            match does {
                Some(c) => ui.invoke(c),
                None => Palette::open(ui),
            }
        }
    }
}
