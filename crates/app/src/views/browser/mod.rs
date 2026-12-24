//! Browser drawer: devices, presets, samples, files and demos, with one
//! search over all of them. Click to hear, double-click or Enter to add,
//! drag to a place.

mod shelf;
#[cfg(test)]
mod tests;
mod tryout;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use innards_content::factory;
use innards_content::songs::{self, Song};
use innards_dsp::Sample;
use innards_host::fs;
use innards_ui::theme::{self, Hue, NEUTRAL};
use innards_ui::widgets::{Button, Chip, ListRow, ScrollArea, TextField, TextStatus, list};
use innards_ui::{Align, Color, Icon, Key, Paint, Rect, Sense, Tip, Ui, rect, vec2};

use crate::desk::{Desk, Giving, Room, Wish, id_of};
use crate::library::Saved;
use crate::parts::payload::{DevicePayload, OrganPayload, SamplePayload, UserDevicePayload};
use crate::parts::{catalogue, category_icon, miniature, thumb};
use shelf::{Filter, Row, Section, Stock, Thing, common_tags};
use tryout::Tryout;

const STARS: &str = "favourites.txt";
const ROW: f32 = 27.0;
const CARD_H: f32 = 153.0;
/// Of the words about what is chosen.
const LINES: usize = 3;

pub struct Browser {
    pub songs: &'static [Song],
    filter: Filter,
    stars: Option<BTreeSet<String>>,
    chosen: Option<Thing>,
    tryout: Tryout,
    /// Play things as soon as they are clicked.
    listen: bool,
    folder: Folder,
    own: Vec<Saved>,
    looked: Option<f64>,
    rows: Vec<Row>,
    /// What `rows` were made from.
    made_from: u64,
    reveal: Option<usize>,
    /// Put the cursor into the search field.
    pub find: bool,
    /// Its cross was clicked.
    pub leave: bool,
    /// A file that is in the pool only because it is being dragged.
    guest: Option<String>,
}

impl Default for Browser {
    fn default() -> Self {
        Self {
            songs: songs::SONGS,
            filter: Filter::default(),
            stars: None,
            chosen: None,
            tryout: Tryout::default(),
            listen: true,
            folder: Folder::default(),
            own: Vec::new(),
            looked: None,
            rows: Vec::new(),
            made_from: 0,
            reveal: None,
            find: false,
            leave: false,
            guest: None,
        }
    }
}

/// The folder being looked at.
struct Folder {
    at: PathBuf,
    folders: Vec<PathBuf>,
    files: Vec<PathBuf>,
}

impl Default for Folder {
    fn default() -> Self {
        Self { at: innards_host::home().join("Music"), folders: Vec::new(), files: Vec::new() }
    }
}

impl Folder {
    fn read(&mut self) {
        let all = fs::read_dir(&self.at).into_iter().flatten().flatten().map(|e| e.path());
        let seen = |p: &PathBuf| !shelf::file_name(p).starts_with('.');
        let (folders, files): (Vec<_>, Vec<_>) = all.filter(seen).partition(|p| fs::is_folder(p));
        self.folders = folders;
        let wav = |p: &PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"));
        self.files = files.into_iter().filter(wav).collect();
        for v in [&mut self.folders, &mut self.files] {
            v.sort_by_key(|p| shelf::file_name(p).to_lowercase());
        }
    }
}

impl Browser {
    pub fn show_packs(&mut self) {
        self.filter.query.clear();
        self.go_to(Section::Packs);
        self.looked = None;
    }

    /// The keyboard belongs to the list: Enter adds, arrows move.
    pub fn wants_keys(&self, ui: &Ui) -> bool {
        ui.has_focus(self.list_id())
    }

    fn list_id(&self) -> innards_ui::Id {
        innards_ui::Id::new("browser list")
    }

    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect) {
        self.look_around(ui, desk);
        self.tryout.update(ui, desk);
        self.release_guest(ui, desk);
        self.fill(desk);

        ui.interact(ui.id("ground"), r, Sense::BLOCK);
        ui.p.fill(r, 0.0, ground());
        let hair = ui.p.hair();
        ui.p.vline(r.x, r.y, r.bottom(), hair, theme::EDGE);
        let mut x = r;
        x.skip_top(10.0);
        let mut head = x.take_top(30.0).inset_xy(10.0, 0.0);
        let cross = Button::icon(Icon::Close).id("close browser").ghost().tip_key("Close the browser", "", "cmd+b");
        self.leave |= cross.show(ui, head.take_right(28.0)).clicked;
        head.take_right(4.0);
        self.search_field(ui, desk, head);
        x.skip_top(8.0);
        if !self.filter.searching() {
            self.sections(ui, x.take_top(32.0).inset_xy(10.0, 0.0));
            x.skip_top(8.0);
            self.chips(ui, desk, &mut x);
        }
        ui.p.hline(r.x, r.right(), x.y, hair, theme::EDGE);
        if r.h > 440.0 && self.chosen.as_ref().is_some_and(|t| !matches!(t, Thing::Folder(_))) {
            let card = x.take_bottom(CARD_H);
            self.card(ui, desk, card);
        }
        self.list(ui, desk, x);
    }

    // ---- what there is ------------------------------------------------------------------

    /// Folders may change behind our back.
    fn look_around(&mut self, ui: &Ui, desk: &mut Desk) {
        if self.stars.is_none() {
            self.stars = Some(desk.library.read(STARS).lines().map(str::to_string).collect());
        }
        if self.looked.is_none_or(|t| ui.time() - t > 2.0) {
            self.looked = Some(ui.time());
            self.own = desk.library.devices();
            desk.packs.look(&desk.library);
            if self.filter.section == Section::Files || self.filter.searching() {
                self.folder.read();
            }
        }
    }

    /// Make the rows if anything they depend on is different.
    fn fill(&mut self, desk: &Desk) {
        let stars = self.stars.get_or_insert_default();
        let mut pool = desk.p.samples.names();
        pool.retain(|n| !n.starts_with(innards_song::file::FACTORY) && self.guest.as_ref() != Some(n));
        let products = catalogue::ready();
        let f = &self.filter;
        let open = f.open.iter().fold(0, |h, id| h ^ id_of(id));
        let all = f.all_of.iter().fold(0, |h, s| h ^ id_of(s));
        let own: Vec<_> = self.own.iter().map(|s| &s.name).collect();
        let packs: Vec<_> = desk.packs.all().iter().map(Arc::as_ptr).collect();
        let folded = f.folded.iter().fold(0, |h, p| h ^ id_of(p));
        let packs = (packs, folded);
        let what = (&f.query, f.section, &f.category, &f.tag, f.favourites, open, all, &*stars);
        let made_from = id_of(&(what, &pool, products.is_some(), own, packs, &self.folder.at, &self.folder.files, &self.folder.folders));
        if self.made_from == made_from {
            return;
        }
        self.made_from = made_from;
        let stock = Stock {
            products,
            own: &self.own,
            packs: desk.packs.all(),
            pool,
            folders: &self.folder.folders,
            files: &self.folder.files,
            songs: self.songs,
        };
        self.rows = self.filter.rows(&stock, stars);
    }

    // ---- finding ------------------------------------------------------------------------

    fn search_field(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect) {
        let id = ui.id("search");
        // With fingers the keyboard would cover what there is to look at.
        if std::mem::take(&mut self.find) && !ui.is_touch() {
            ui.set_focus(id);
        }
        let step = if ui.has_focus(id) { ui.take_raw_key(Key::Down) } else { false };
        let field = TextField::with_id(id).icon(Icon::Search).clearable().placeholder("Search everything");
        let f = field.show(ui, r, &mut self.filter.query);
        ui.name("browser search", r);
        crate::parts::space_plays(desk, &mut self.filter.query);
        if f.changed() {
            self.filter.all_of.clear();
            self.looked = None;
            ui.request_redraw();
        }
        // On to the list, or take the first hit.
        if step || f.status == TextStatus::Submitted {
            // The same Enter shouldn't add it, too.
            ui.consume_key(Key::Enter);
            ui.set_focus(self.list_id());
            if let Some(i) = self.rows.iter().position(|r| matches!(r, Row::Thing { .. })) {
                self.choose(ui, desk, self.thing_at(i));
            }
        }
        if f.status == TextStatus::Cancelled {
            self.filter.query.clear();
        }
    }

    /// The names of the sections; icons where they don't fit, except for the
    /// chosen one.
    fn sections(&mut self, ui: &mut Ui, r: Rect) {
        ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.6), ui.p.hair(), theme::EDGE);
        let st = theme::strong().size(11.5);
        let names: Vec<f32> = Section::SHOWN.iter().map(|s| ui.p.text_width(s.name(), &st)).collect();
        let spare = (r.w - 4.0 - names.iter().sum::<f32>()) / names.len() as f32;
        if spare < 7.0 {
            return self.section_icons(ui, r);
        }
        let mut x = r.x + 2.0;
        for (&s, w) in Section::SHOWN.iter().zip(names) {
            let cell = rect(x, r.y + 2.0, w + spare, r.h - 4.0);
            x += cell.w;
            let on = self.filter.section == s;
            let id = ui.id(("section", s));
            let resp = ui.interact(id, cell, Sense::CLICK | Sense::TAB);
            ui.name(s.name(), cell);
            let (open, hover) = (ui.animate_bool(id.with("open"), on), ui.animate_bool(id.with("hover"), resp.hovered));
            ui.p.fill(cell, theme::R_CONTROL - 1.0, theme::BONE.alpha(0.10 * open + 0.05 * hover * (1.0 - open)));
            ui.p.text_in(cell, Align::Center, s.name(), &st.color(theme::BONE_DIM.mix(theme::BONE, open.max(hover))));
            self.section_pressed(ui, s, &resp, cell);
        }
    }

    fn section_pressed(&mut self, ui: &mut Ui, s: Section, resp: &innards_ui::Response, cell: Rect) {
        ui.focus_ring(resp, cell, theme::R_CONTROL);
        let key = resp.focused && (ui.key_pressed(Key::Enter) || ui.key_pressed(Key::Space));
        if resp.clicked {
            // The arrows go on in the list.
            ui.set_focus(self.list_id());
        }
        if resp.clicked || key {
            self.go_to(s);
        }
    }

    fn section_icons(&mut self, ui: &mut Ui, r: Rect) {
        let text = |ui: &mut Ui, s: Section| ui.p.text_width(s.name(), &theme::strong().size(12.0)) + 40.0;
        let small = 34.0;
        let wide = text(ui, self.filter.section);
        let n = Section::SHOWN.len() as f32;
        // What is left over goes to all of them.
        let spare = ((r.w - 4.0 - wide - small * (n - 1.0)) / n).max(0.0);
        let small = small.min((r.w - 4.0 - wide) / (n - 1.0));
        let mut x = r.x + 2.0;
        for &s in Section::SHOWN {
            let on = self.filter.section == s;
            let id = ui.id(("section", s));
            let open = ui.animate_bool(id.with("open"), on);
            let w = small + spare + (wide - small) * open;
            let cell = rect(x, r.y + 2.0, w, r.h - 4.0);
            x += w;
            let resp = ui.interact(id, cell, Sense::CLICK | Sense::TAB);
            ui.name(s.name(), cell);
            let hover = ui.animate_bool(id.with("hover"), resp.hovered);
            ui.p.fill(cell, theme::R_CONTROL - 1.0, theme::BONE.alpha(0.10 * open + 0.05 * hover * (1.0 - open)));
            let color = theme::BONE_DIM.mix(theme::BONE, open.max(hover));
            let shift = (cell.w - (wide - 18.0) * open - 16.0 * (1.0 - open)) / 2.0;
            let mid = vec2(cell.x + shift + 8.0, cell.center().y);
            ui.p.icon(section_icon(s), mid, 15.0, color);
            if open > 0.05 {
                let words = Rect { x: mid.x + 14.0, w: (cell.right() - mid.x - 14.0).max(0.0), ..cell };
                let st = theme::strong().size(12.0).color(color.alpha(open));
                ui.p.with_clip(cell, 0.0, |p| p.text_in(words, Align::Left, s.name(), &st));
            }
            if !on {
                ui.tooltip(&resp, || Tip::new(s.name()));
            }
            self.section_pressed(ui, s, &resp, cell);
        }
    }

    fn go_to(&mut self, s: Section) {
        if self.filter.section != s {
            self.filter.section = s;
            (self.filter.category, self.filter.tag, self.filter.favourites) = (None, None, false);
            self.looked = None;
            self.reveal = Some(0);
        }
    }

    fn chips(&mut self, ui: &mut Ui, desk: &mut Desk, x: &mut Rect) {
        match self.filter.section {
            Section::Instruments | Section::Effects => self.device_chips(ui, x),
            Section::Samples => {
                let tags = common_tags(factory::recipes().flat_map(|r| r.tags.iter().copied()), 18);
                if !tags.is_empty() {
                    self.filter_row(ui, x, "tags", &tags, false, true);
                }
            }
            Section::Files => self.places(ui, x),
            Section::Packs => {
                let mut line = x.take_top(26.0).inset_xy(10.0, 0.0);
                x.skip_top(8.0);
                let half = (line.w - 6.0) / 2.0;
                let open = Button::new("Open a pack…").tip("Open a pack", "A file that ends in .organ or .transplant. You can also drop it anywhere.");
                desk.wants_pack |= open.show(ui, line.take_left(half)).clicked;
                line.take_left(6.0);
                let make = Button::new("Make one…").enabled(desk.has_song()).tip("Make a pack", "Of instruments, effects and sounds of this song, or devices you saved.");
                if make.show(ui, line).clicked {
                    desk.giving = Some(Giving::Several);
                }
            }
            Section::Mine | Section::Demos => {}
        }
    }

    fn device_chips(&mut self, ui: &mut Ui, x: &mut Rect) {
        let effect = self.filter.section == Section::Effects;
        let all = || catalogue::ready().unwrap_or_default().iter().filter(|p| p.effect == effect);
        let categories = common_tags(all().map(|p| p.category.as_str()), 24);
        self.filter_row(ui, x, "categories", &categories, true, true);
        let within = |c: &String| self.filter.category.as_ref().is_none_or(|q| q == c);
        let tags = all().filter(|p| within(&p.category)).flat_map(|p| p.presets.iter().flat_map(|q| q.1.iter().copied()));
        let tags: Vec<String> = common_tags(tags, 18).into_iter().filter(|t| !categories.contains(t)).collect();
        if !tags.is_empty() {
            self.filter_row(ui, x, "tags", &tags, false, false);
        }
    }

    /// A line of filters that scrolls sideways.
    fn filter_row(&mut self, ui: &mut Ui, x: &mut Rect, id: &str, names: &[String], category: bool, star: bool) {
        let line = x.take_top(24.0);
        x.skip_top(6.0);
        let slot = if category { &mut self.filter.category } else { &mut self.filter.tag };
        let liked = &mut self.filter.favourites;
        let mut hidden = false;
        ScrollArea::new(id).horizontal().bare().show(ui, line, |ui, c| {
            let mut at = c.x + 10.0;
            if star {
                let r = rect(at, c.y + 1.0, 30.0, 22.0);
                let resp = Chip::new("").id("starred").selected(*liked).show(ui, r).response;
                ui.name("Only favourites", r);
                ui.p.icon(if *liked { Icon::StarFilled } else { Icon::Star }, r.center(), 12.0, theme::BONE_DIM.mix(theme::BONE, *liked as u8 as f32));
                ui.tooltip(&resp, || Tip::new("Only favourites"));
                if resp.clicked {
                    *liked = !*liked;
                }
                at += 35.0;
            }
            for n in names {
                let on = slot.as_ref() == Some(n);
                let name = innards_song::proper_name(n);
                let chip = Chip::new(&name).selected(on);
                let w = chip.width(ui);
                if chip.show(ui, rect(at, c.y + 1.0, w, 22.0)).response.clicked {
                    *slot = (!on).then(|| n.clone());
                }
                at += w + 5.0;
            }
            hidden = at > line.right() + 6.0;
            vec2(at + 5.0 - c.x, line.h)
        });
        if hidden {
            let edge = rect(line.right() - 30.0, line.y, 30.0, line.h);
            ui.p.fill(edge, 0.0, Paint::horizontal(ground().alpha(0.0), ground()));
        }
    }

    /// Where the files are, and the way up.
    fn places(&mut self, ui: &mut Ui, x: &mut Rect) {
        let mut line = x.take_top(24.0).inset_xy(10.0, 0.0);
        x.skip_top(6.0);
        let parent = self.folder.at.parent().map(Path::to_path_buf);
        let b = Button::icon(Icon::ChevronUp).id("up").enabled(parent.is_some()).tip("Folder above", "");
        if let (true, Some(p)) = (b.show(ui, line.take_left(24.0)).clicked, parent) {
            self.enter(p);
        }
        line.take_left(6.0);
        let home = innards_host::home();
        for name in ["Downloads", "Desktop", "Music"] {
            let place = home.join(name);
            let chip = Chip::new(name).selected(self.folder.at == place);
            let w = chip.width(ui);
            if line.w < w + 60.0 {
                break;
            }
            if chip.show(ui, line.take_right(w).centered(w, 22.0)).response.clicked {
                self.enter(place);
            }
            line.take_right(5.0);
        }
        let name = ui.p.ellipsize(&shelf::file_name(&self.folder.at), &theme::strong(), line.w);
        ui.p.text_in(line, Align::Left, &name, &theme::strong());
    }

    fn enter(&mut self, folder: PathBuf) {
        self.folder.at = folder;
        self.folder.read();
        self.chosen = None;
        self.reveal = Some(0);
    }

    // ---- the list -----------------------------------------------------------------------

    fn list(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect) {
        let inner = r.inset_xy(6.0, 0.0);
        let id = self.list_id();
        let ground = ui.interact(id, inner, Sense::TAB);
        self.keys(ui, desk, ground.focused);
        let show = self.reveal.take().map(|i| rect(0.0, ROW * i as f32, 1.0, ROW));
        let rows = std::mem::take(&mut self.rows);
        list(ui, ScrollArea::new("rows").scroll_to(show), inner, rows.len(), ROW, |ui, i, row| match &rows[i] {
            Row::Heading { text, count, more } => self.heading(ui, row, text, *count, *more),
            Row::Note(text) => {
                let st = theme::small().color(theme::BONE_DIM);
                let text = ui.p.ellipsize(text, &st, row.w - 20.0);
                ui.p.text_in(row.inset_xy(10.0, 0.0), Align::Left, &text, &st);
            }
            Row::Thing { .. } => self.thing(ui, desk, row, i, &rows[i]),
        });
        self.rows = rows;
    }

    fn heading(&mut self, ui: &mut Ui, r: Rect, text: &str, count: usize, more: Option<Section>) {
        let mut x = r.inset_xy(8.0, 0.0);
        x.y += 3.0;
        let w = ui.p.text_in(x, Align::Left, text, &theme::engraved().color(theme::BONE_DIM));
        x.take_left(w + 8.0);
        let Some(section) = more else {
            ui.p.text_in(x, Align::Left, &count.to_string(), &theme::engraved().color(theme::BONE_FAINT));
            return;
        };
        let label = format!("Show all {count}");
        let b = Button::new(&label).id(("all", section)).ghost();
        if b.show(ui, x.take_right(92.0).centered(92.0, 20.0)).clicked {
            self.filter.all_of.insert(section);
        }
    }

    fn thing(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, i: usize, row: &Row) {
        let Row::Thing { thing, text, detail, depth, expanded, hue } = row else { return };
        let mark = thing.mark();
        let starred = mark.as_ref().is_some_and(|m| self.stars.as_ref().is_some_and(|s| s.contains(m)));
        let chosen = self.chosen.as_ref() == Some(thing);
        // The star takes the place of the detail.
        let slot = rect(r.right() - 26.0, r.y, 24.0, r.h);
        let over = mark.is_some() && ui.hovers(("over", i), r);
        let detail = if over || starred { "" } else { detail.as_str() };
        let mut item = ListRow::new(text).id(thing).detail(detail).depth(*depth).selected(chosen).icon(icon_of(thing));
        if let Some(h) = hue {
            item = item.hue(theme::hue(*h));
        }
        if let Some(open) = expanded {
            item = item.expanded(*open);
        }
        let got = item.show(ui, r);
        let resp = got.response;
        if got.toggled && !resp.double_clicked {
            self.unfold(thing, None);
        } else if resp.double_clicked {
            self.add(desk, thing);
        } else if resp.clicked {
            ui.set_focus(self.list_id());
            self.choose(ui, desk, Some(thing.clone()));
            if matches!(thing, Thing::Folder(_)) {
                self.add(desk, thing);
            }
        }
        if resp.drag_started {
            self.drag(ui, desk, thing, text, hue.map_or(NEUTRAL, theme::hue));
        }
        if let Some(p) = device_of(thing) {
            ui.tooltip(&resp, || Tip::new(&p.name).text(p.blurb.as_str()).beside());
        }
        // Always there: a star that is being pressed takes the hover away
        // from its row, and must not vanish by that.
        if let Some(m) = mark {
            let star = ui.interact(ui.id("star"), slot, Sense::CLICK);
            if over || starred || star.hovered || star.held {
                ui.name(&format!("star {text}"), slot);
                let icon = if starred { Icon::StarFilled } else { Icon::Star };
                ui.p.icon(icon, slot.center(), 13.0, if star.hovered { theme::BONE } else { theme::BONE_DIM });
                ui.tooltip(&star, || Tip::new(if starred { "Take the star away" } else { "Make it a favourite" }));
            }
            if star.clicked {
                self.toggle_star(desk, m);
            }
        }
        self.menu(ui, desk, &resp, thing);
    }

    fn menu(&mut self, ui: &mut Ui, desk: &mut Desk, resp: &innards_ui::Response, thing: &Thing) {
        let mut act = None;
        let (add, swap) = add_text(desk, thing);
        ui.context_menu(resp, |m| {
            if m.item_with(Icon::Plus, &add, "enter") {
                act = Some(0);
            }
            if let Some(text) = &swap
                && m.item_with(Icon::Loop, text, "shift+enter")
            {
                act = Some(4);
            }
            let pack = matches!(thing, Thing::Pack(_) | Thing::Organ { .. } | Thing::Packed { .. });
            if pack && m.item_with(Icon::Organ, "About this pack…", "") {
                act = Some(5);
            }
            if !matches!(thing, Thing::Demo(_) | Thing::Folder(_) | Thing::Pack(_)) && m.item_with(Icon::Speaker, "Listen", "") {
                act = Some(1);
            }
            if thing.mark().is_some() && m.item_with(Icon::Star, "Favourite on / off", "") {
                act = Some(2);
            }
            if !innards_host::WEB && matches!(thing, Thing::Own { .. } | Thing::File(_) | Thing::Pack(_)) && m.item_with(Icon::Folder, "Show in Finder", "") {
                act = Some(3);
            }
        });
        match act {
            Some(0) => self.add(desk, thing),
            Some(4) => self.swap(desk, thing),
            Some(5) => {
                if let Thing::Pack(pack) | Thing::Organ { pack, .. } | Thing::Packed { pack, .. } = thing {
                    desk.arrived.push_back(pack.clone());
                }
            }
            Some(1) => {
                self.chosen = Some(thing.clone());
                self.tryout.ask(ui, desk, thing, false);
            }
            Some(2) => _ = thing.mark().map(|m| self.toggle_star(desk, m)),
            Some(3) => {
                if let Thing::Own { path, .. } | Thing::File(path) | Thing::Pack(path) = thing {
                    // If that fails there is nothing useful to say.
                    if !desk.is_offline() {
                        let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
                    }
                }
            }
            _ => {}
        }
    }

    fn keys(&mut self, ui: &mut Ui, desk: &mut Desk, focused: bool) {
        if !focused {
            return;
        }
        let here = self.chosen.as_ref().and_then(|c| self.rows.iter().position(|r| matches!(r, Row::Thing { thing, .. } if thing == c)));
        let is_thing = |i: &usize| matches!(self.rows[*i], Row::Thing { .. });
        let mut to = None;
        for (key, down) in [(Key::Down, true), (Key::Up, false)] {
            if ui.key_pressed(key) {
                ui.consume_key(key);
                to = if down {
                    (here.map_or(0, |h| h + 1)..self.rows.len()).find(is_thing)
                } else {
                    (0..here.unwrap_or(0)).rev().find(is_thing)
                };
            }
        }
        if let Some(i) = to {
            self.choose(ui, desk, self.thing_at(i));
            self.reveal = Some(i);
        }
        let Some(thing) = self.chosen.clone().filter(|_| here.is_some()) else { return };
        for (key, open) in [(Key::Right, true), (Key::Left, false)] {
            if ui.key_pressed(key) {
                ui.consume_key(key);
                self.unfold(&thing, Some(open));
            }
        }
        if ui.key_pressed(Key::Enter) {
            ui.consume_key(Key::Enter);
            if ui.mods().shift { self.swap(desk, &thing) } else { self.add(desk, &thing) }
        }
        if ui.key_pressed(Key::Escape) {
            ui.consume_key(Key::Escape);
            self.tryout.stop(desk);
            ui.clear_focus();
        }
    }

    // ---- doing things -------------------------------------------------------------------

    fn thing_at(&self, row: usize) -> Option<Thing> {
        match self.rows.get(row)? {
            Row::Thing { thing, .. } => Some(thing.clone()),
            _ => None,
        }
    }

    fn choose(&mut self, ui: &Ui, desk: &Desk, thing: Option<Thing>) {
        let Some(thing) = thing else { return };
        self.tryout.ask(ui, desk, &thing, !self.listen);
        self.chosen = Some(thing);
    }

    fn unfold(&mut self, thing: &Thing, open: Option<bool>) {
        if let Thing::Pack(p) | Thing::Organ { pack: p, .. } | Thing::Packed { pack: p, .. } = thing {
            if !open.unwrap_or(self.filter.folded.contains(p)) {
                self.filter.folded.insert(p.clone());
                self.chosen = Some(Thing::Pack(p.clone()));
            } else {
                self.filter.folded.remove(p);
            }
            return;
        }
        let Thing::Device { id, preset } = thing else { return };
        let is = self.filter.open.contains(id);
        if open.unwrap_or(!is) {
            self.filter.open.insert(id);
        } else {
            self.filter.open.remove(id);
            // Don't lose the place when folding from within.
            if preset.is_some() {
                self.chosen = Some(Thing::Device { id, preset: None });
            }
        }
    }

    fn toggle_star(&mut self, desk: &Desk, mark: String) {
        let stars = self.stars.get_or_insert_default();
        if !stars.remove(&mark) {
            stars.insert(mark);
        }
        let all: Vec<&str> = stars.iter().map(String::as_str).collect();
        desk.library.write(STARS, &all.join("\n"));
    }

    fn add(&mut self, desk: &mut Desk, thing: &Thing) {
        self.tryout.stop(desk);
        match thing {
            Thing::Device { id, preset } => desk.add_stock(id, *preset),
            Thing::Own { name, path } => desk.add_own(&Saved { name: name.clone(), path: path.clone() }),
            Thing::Sample(name) => desk.add_sample(name),
            Thing::File(path) => _ = desk.import(path, desk.sel.track, desk.cursor),
            Thing::Folder(path) => self.enter(path.clone()),
            Thing::Pack(path) => desk.arrived.push_back(path.clone()),
            Thing::Organ { pack, i } => desk.put_organ(pack, *i, Room::Free),
            Thing::Packed { pack, name } => match crate::packs::sound(pack, name) {
                Ok(s) => {
                    let name = innards_song::pack::take_sound(&mut desk.p, name, s);
                    desk.add_sample(&name);
                    desk.settle_guest(&name);
                }
                Err(e) => desk.complain(format!("Can't take it out of the pack: {e}")),
            },
            Thing::Demo(id) => desk.wishes.extend(self.songs.iter().find(|s| s.id == *id).map(Wish::Demo)),
        }
    }

    /// Let the selected track play this instrument; other things are added.
    fn swap(&mut self, desk: &mut Desk, thing: &Thing) {
        match thing {
            Thing::Device { id, preset } => desk.swap_stock(id, *preset),
            Thing::Own { name, path } => desk.swap_own(&Saved { name: name.clone(), path: path.clone() }),
            Thing::Organ { pack, i } => desk.put_organ(pack, *i, Room::Swap),
            _ => return self.add(desk, thing),
        }
        self.tryout.stop(desk);
    }

    fn drag(&mut self, ui: &mut Ui, desk: &mut Desk, thing: &Thing, label: &str, hue: Hue) {
        match thing {
            Thing::Device { id, preset } => {
                let payload = DevicePayload { id: id.to_string(), preset: preset.map(str::to_string) };
                ui.start_drag(payload, label, hue);
            }
            Thing::Own { path, .. } => ui.start_drag(UserDevicePayload(path.clone()), label, hue),
            Thing::Sample(name) => ui.start_drag(SamplePayload(name.clone()), label, hue),
            Thing::File(path) => match Sample::import_wav(path) {
                Ok(s) => {
                    let name = if desk.p.samples.get(label).is_some() { desk.fresh_sample_name(label) } else { label.into() };
                    // Whoever it is dropped on finds it in the pool.
                    desk.p.samples.insert(&name, Arc::new(s));
                    self.guest = Some(name.clone());
                    ui.start_drag(SamplePayload(name), label, hue);
                }
                Err(e) => desk.complain(format!("Can't read {label}: {e}")),
            },
            Thing::Organ { pack, i } => ui.start_drag(OrganPayload(pack.clone(), *i), label, hue),
            Thing::Packed { pack, name } => match crate::packs::sound(pack, name) {
                Ok(s) => {
                    let had = desk.p.samples.names();
                    let name = innards_song::pack::take_sound(&mut desk.p, name, s);
                    self.guest = (!had.contains(&name)).then(|| name.clone());
                    ui.start_drag(SamplePayload(name), label, hue);
                }
                Err(e) => desk.complain(format!("Can't take it out of the pack: {e}")),
            },
            Thing::Folder(_) | Thing::Demo(_) | Thing::Pack(_) => {}
        }
    }

    /// After dragging a file: it stays in the pool only if it found a place.
    fn release_guest(&mut self, ui: &Ui, desk: &mut Desk) {
        if ui.dragged::<SamplePayload>().is_some() {
            return;
        }
        if let Some(name) = self.guest.take() {
            desk.settle_guest(&name);
        }
    }

    // ---- what is chosen -----------------------------------------------------------------

    /// Picture, words and buttons for the chosen thing.
    fn card(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect) {
        let Some(thing) = self.chosen.clone() else { return };
        let hair = ui.p.hair();
        ui.p.fill(r, 0.0, theme::PLATE.alpha(0.7));
        ui.p.hline(r.x, r.right(), r.y, hair, theme::EDGE);
        let mut x = r.inset(10.0);
        let picture = x.take_top(58.0);
        self.picture(ui, desk, &thing, picture);
        x.skip_top(8.0);
        let mut line = x.take_top(24.0);
        let (text, swap) = add_text(desk, &thing);
        let add = Button::new(if matches!(thing, Thing::Demo(_) | Thing::Pack(_)) { "Open" } else { "Add" }).id("add").tip_key(&text, "", "enter");
        if add.show(ui, line.take_right(52.0)).clicked {
            self.add(desk, &thing);
        }
        line.take_right(4.0);
        if let Some(text) = swap {
            let b = Button::new("Swap").id("swap").tip_key(&text, "Its notes stay.", "shift+enter");
            if b.show(ui, line.take_right(54.0)).clicked {
                self.swap(desk, &thing);
            }
            line.take_right(4.0);
        }
        let icon = if self.listen { Icon::Speaker } else { Icon::Mute };
        let b = Button::icon(icon).id("listen").on(self.listen).tip("Hear things when they are clicked", "");
        if b.show(ui, line.take_right(26.0)).clicked {
            self.listen = !self.listen;
            self.tryout.stop(desk);
        }
        line.take_right(6.0);
        let (name, about) = self.words(desk, &thing);
        let name = ui.p.ellipsize(&name, &theme::strong(), line.w);
        ui.p.text_in(line, Align::Left, &name, &theme::strong());
        let st = theme::small().color(theme::BONE_DIM);
        let lines = ui.p.wrap(&about, &st, x.w);
        for (i, l) in lines.iter().take(LINES).enumerate() {
            let more = i + 1 == LINES && lines.len() > LINES;
            let l = if more { ui.p.ellipsize(&lines[i..].join(" "), &st, x.w) } else { l.clone() };
            ui.p.text_in(x.take_top(15.0), Align::Left, &l, &st);
        }
    }

    fn words(&self, desk: &Desk, thing: &Thing) -> (String, String) {
        let seconds = || self.tryout.sound(thing).map_or(String::new(), |s| format!("{:.2} s", s.sample.seconds()));
        match thing {
            Thing::Device { preset, .. } => {
                let p = device_of(thing);
                let (name, blurb) = p.map_or(("", ""), |p| (&p.name, &p.blurb));
                (preset.map_or(name.to_string(), |q| format!("{}, {name}", innards_song::proper_name(q))), blurb.to_string())
            }
            Thing::Own { name, .. } => (name.clone(), "Your own device.".into()),
            Thing::Sample(n) => (crate::parts::sample_name(n), seconds()),
            Thing::File(p) | Thing::Folder(p) => (shelf::file_name(p), seconds()),
            Thing::Demo(id) => {
                let s = self.songs.iter().find(|s| s.id == *id);
                s.map_or_else(Default::default, |s| (s.title.into(), s.blurb.into()))
            }
            Thing::Pack(p) => desk.packs.at(p).map_or_else(Default::default, |k| {
                let by = if k.card.maker.is_empty() { String::new() } else { format!("By {}. ", k.card.maker) };
                (k.card.name.clone(), format!("{by}{}", k.card.words))
            }),
            Thing::Organ { pack, i } => {
                let found = desk.packs.at(pack).and_then(|k| Some((k, k.organs.get(*i)?)));
                found.map_or_else(Default::default, |(k, o)| {
                    let blurb = o.chain.first().map_or("", |d| &d.patch.meta.blurb);
                    let words = if o.words.is_empty() { blurb } else { &o.words };
                    (o.name.clone(), format!("{words} From {}.", crate::packs::whose(&k.card)).trim().to_string())
                })
            }
            Thing::Packed { pack, name } => {
                let from = desk.packs.at(pack).map_or(String::new(), |k| format!("From {}. ", crate::packs::whose(&k.card)));
                (crate::parts::sample_name(name), format!("{from}{}", seconds()))
            }
        }
    }

    /// The sound's shape in front of the wiring; click to hear it again.
    fn picture(&mut self, ui: &mut Ui, desk: &Desk, thing: &Thing, r: Rect) {
        let hair = ui.p.hair();
        ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.8), hair, theme::EDGE);
        let resp = ui.interact(ui.id("picture"), r, Sense::CLICK);
        let product = device_of(thing);
        let organ = organ_of(desk, thing);
        let hue = product.map(|p| p.hue).or(organ.as_ref().map(|p| p.meta.hue)).map_or(theme::DYE_HUE, theme::hue);
        let wired = product.is_some() || organ.is_some();
        let inner = r.inset_xy(8.0, 5.0);
        let done = self.tryout.progress(thing, ui.time());
        if let Some(p) = product.and_then(|p| innards_devices::patch(p.id)).or(organ) {
            let k = if done.is_some() { 0.30 } else { 0.9 };
            let k = ui.animate(ui.id("wiring"), k);
            ui.opacity(k, |ui| thumb::patch(ui, &p, inner, hue));
        }
        if let Some(s) = self.tryout.sound(thing)
            && (!wired || done.is_some())
        {
            shape(ui, inner, &s.shape, hue, done);
            let text = miniature::duration(s.sample.seconds());
            ui.tooltip(&resp, || Tip::new("Hear it again").text(text));
        }
        if done.is_some() || self.tryout.is_loading(thing) {
            ui.request_redraw();
        }
        if resp.clicked {
            if done.is_some() {
                self.tryout.stop(desk);
            } else {
                self.tryout.ask(ui, desk, thing, false);
            }
        }
    }
}

/// A waveform; what has been played glows.
fn shape(ui: &mut Ui, r: Rect, columns: &[(f32, f32)], hue: Hue, done: Option<f32>) {
    let n = columns.len() as f32;
    let step = r.w / n;
    let mid = r.center().y;
    let head = done.unwrap_or(0.0) * n;
    for (i, (lo, hi)) in columns.iter().enumerate() {
        let (top, bottom) = (mid - hi * r.h * 0.5, mid - lo * r.h * 0.5);
        let bar = rect(r.x + i as f32 * step, top, (step * 0.7).max(0.6), (bottom - top).max(1.0));
        let played = done.is_some() && (i as f32) < head;
        let near = if played { (1.0 - (head - i as f32) / 24.0).max(0.0) } else { 0.0 };
        let c = if played { hue.base.mix(hue.bright, near) } else { hue.dim.mix(hue.base, 0.35) };
        ui.p.with_glow(near, |p| p.fill(bar, 0.0, c));
    }
}

fn ground() -> Color {
    theme::FILM.mix(theme::PLATE, 0.55)
}

fn device_of(thing: &Thing) -> Option<&'static catalogue::Product> {
    match thing {
        Thing::Device { id, .. } => catalogue::ready()?.iter().find(|p| p.id == *id),
        _ => None,
    }
}

/// The wiring to show for one of a pack, or for a whole one: its first.
fn organ_of(desk: &Desk, thing: &Thing) -> Option<Arc<innards_engine::Patch>> {
    let (pack, i) = match thing {
        Thing::Organ { pack, i } => (pack, *i),
        Thing::Pack(p) => (p, 0),
        _ => return None,
    };
    Some(desk.packs.at(pack)?.organs.get(i)?.chain.first()?.patch.clone())
}

fn section_icon(s: Section) -> Icon {
    match s {
        Section::Instruments => Icon::Piano,
        Section::Effects => Icon::Fx,
        Section::Mine => Icon::Star,
        Section::Packs => Icon::Organ,
        Section::Samples => Icon::Waveform,
        Section::Files => Icon::Folder,
        Section::Demos => Icon::Play,
    }
}

fn icon_of(thing: &Thing) -> Icon {
    match thing {
        Thing::Device { preset: Some(_), .. } => Icon::Knob,
        Thing::Device { .. } => device_of(thing).map_or(Icon::Fx, |p| category_icon(&p.category)),
        Thing::Own { .. } => Icon::Chip,
        Thing::Sample(_) | Thing::File(_) => Icon::Waveform,
        Thing::Folder(_) => Icon::Folder,
        Thing::Demo(_) => Icon::Play,
        Thing::Pack(_) => Icon::Organ,
        Thing::Organ { .. } => Icon::Chip,
        Thing::Packed { .. } => Icon::Waveform,
    }
}

/// What adding a thing does, and what swapping it in does if that is
/// something else.
fn add_text(desk: &Desk, thing: &Thing) -> (String, Option<String>) {
    let name = |t: u64| desk.p.track(t).map_or(String::new(), |t| format!("“{}”", t.name));
    let device = match thing {
        Thing::Device { .. } => device_of(thing).map(|p| (p.name.as_str(), p.effect)),
        // What is in the file shows when it is opened.
        Thing::Own { .. } => return ("Add my device".into(), None),
        Thing::Sample(_) | Thing::File(_) => return ("Add at the cursor".into(), None),
        Thing::Folder(_) => return ("Open folder".into(), None),
        Thing::Demo(_) => return ("Open demo".into(), None),
        Thing::Pack(_) => return ("Open its card".into(), None),
        Thing::Packed { .. } => return ("Add at the cursor".into(), None),
        Thing::Organ { pack, i } => {
            let organ = desk.packs.at(pack).and_then(|k| k.organs.get(*i));
            organ.and_then(|o| Some((o.chain.first()?.patch.name.as_str(), !o.is_instrument())))
        }
    };
    match (device, desk.sel.track) {
        (Some((_, true)), t) => (format!("Add to {}", name(t.unwrap_or(innards_song::MASTER))), None),
        (Some((device, false)), t) => match (desk.seat(device), t.and_then(|t| desk.p.track(t))) {
            (Some(t), _) => (format!("Play {} with it", name(t)), None),
            (None, Some(t)) if t.kind == innards_song::TrackKind::Instrument => {
                ("Add on a new track".into(), Some(format!("Swap it into “{}”", t.name)))
            }
            _ => ("Add on a new track".into(), None),
        },
        (None, _) => ("Add".into(), None),
    }
}
