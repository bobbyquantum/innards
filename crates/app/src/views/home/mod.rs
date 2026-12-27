//! Start screen: the word, places to begin, recent songs and the demos, in
//! front of a real device that lives its life in the background.

mod backdrop;
mod capture;
mod films;
mod minis;
mod starts;
mod word;

use std::path::{Path, PathBuf};

use innards_content::factory;
use innards_content::songs::{self, Song};
use innards_song::Project;
use innards_ui::theme::{self, Hue, NEUTRAL};
use innards_ui::widgets::{Button, ScrollArea, progress};
use innards_ui::{Align, Cursor, Icon, Id, Key, Rect, Response, Sense, Tip, Ui, Vec2, rect, smoothstep, vec2};

use crate::desk::{Desk, Wish, title_of};
use crate::news::{self, News};
use crate::parts::catalogue;
use crate::parts::miniature::{Miniature, duration};
use backdrop::{Backdrop, Look};
use films::Film;
use minis::Minis;
pub use minis::FILE as PICTURES;
pub use starts::STARTS;
use word::Word;

/// The signal in the word.
const LIGHT: f32 = 0.555;
/// Seconds without a movement of the pointer until the machine comes to rest.
const REST: f64 = 90.0;

pub struct Home {
    /// The demos to offer.
    pub songs: &'static [Song],
    backdrop: Backdrop,
    word: Word,
    minis: Minis,
    recent: Recent,
    /// Seconds the machine has been running.
    clock: f64,
    moved: f64,
    /// Hue of the film looked at last, and whether it still is.
    tint: (Hue, bool),
    focus: Option<Id>,
    reveal: Option<Rect>,
    scrolled: f32,
}

impl Default for Home {
    fn default() -> Self {
        Self {
            songs: songs::SONGS,
            backdrop: Backdrop::default(),
            word: Word::default(),
            minis: Minis::default(),
            recent: Recent::default(),
            clock: 0.0,
            moved: 0.0,
            tint: (theme::hue(LIGHT), false),
            focus: None,
            reveal: None,
            scrolled: 0.0,
        }
    }
}

/// The recent songs, looked up now and then.
#[derive(Default)]
struct Recent {
    songs: Vec<Known>,
    looked: Option<f64>,
}

#[derive(Clone)]
struct Known {
    path: PathBuf,
    /// Its own name, or that of its file until it is known.
    name: String,
    stamp: u64,
}

impl Recent {
    fn update(&mut self, desk: &Desk, now: f64) {
        if self.looked.is_some_and(|t| now - t < 2.0) {
            return;
        }
        self.looked = Some(now);
        let known = |path: PathBuf| Known {
            name: path.file_stem().map_or(String::new(), |s| s.to_string_lossy().into()),
            stamp: innards_song::file::saved(&path).map_or(0, seconds),
            path,
        };
        self.songs = desk.library.recent().into_iter().map(known).collect();
    }
}

fn modified(p: &Path) -> u64 {
    let time = innards_host::fs::metadata(p).and_then(|m| m.modified()).ok();
    time.map_or(0, seconds)
}

fn seconds(t: innards_host::time::SystemTime) -> u64 {
    t.duration_since(innards_host::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Something that can be chosen.
#[derive(Clone, Copy, Debug, PartialEq, Hash)]
enum Item {
    /// The song that is open anyway.
    Back,
    Start(usize),
    Open,
    /// Make a program of this page.
    Install,
    /// What is new since the last visit.
    News,
    Recent(usize),
    Film(usize),
    /// The place after the last film.
    Blank,
}

/// Where everything is, relative to the top left of the content.
struct Plan {
    base: Vec2,
    size: f32,
    tagline: Rect,
    recent: Option<Rect>,
    films: Option<Rect>,
    items: Vec<(Item, Rect)>,
    height: f32,
}

const GAP: f32 = 16.0;

impl Plan {
    fn new(view: Vec2, starts: &[usize], back: bool, install: bool, news: bool, recent: usize, films: usize) -> Self {
        // Phones have room for one thing beside another at most.
        let slim = view.x < 560.0;
        let margin = if slim { 16.0 } else { (view.x * 0.045).clamp(28.0, 96.0) };
        let w = view.x - 2.0 * margin;
        let size = (view.x * 0.056).clamp(48.0, 128.0).min(view.y * 0.115);
        let mut y = (view.y * 0.085).clamp(28.0, 110.0) + word::RISE * size;
        let base = vec2(margin, y);
        y += size * 0.62 + 6.0;
        let tagline = rect(margin, y, w, 28.0);
        y += 28.0 + (view.y * 0.045).clamp(20.0, 52.0);
        let mut items = Vec::new();

        let mut row: Vec<Item> = back.then_some(Item::Back).into_iter().collect();
        row.extend(starts.iter().map(|i| Item::Start(*i)));
        row.push(Item::Open);
        row.extend(install.then_some(Item::Install));
        let n = row.len() as f32;
        // In one row where there is room, else in as many as it takes.
        let columns = match view.x {
            _ if slim => 2.0,
            x if x < 900.0 || view.y < 480.0 => ((w + 10.0) / 190.0).floor().min(n),
            _ => n,
        };
        let each = ((w - (columns - 1.0) * 10.0) / columns).min(if slim { w } else { 252.0 });
        let h = match each {
            // Phones: only what it is.
            _ if slim => 48.0,
            // What it does takes a third line.
            w if w < 204.0 => START_H + 16.0,
            _ => START_H,
        };
        for (i, item) in row.into_iter().enumerate() {
            let (c, l) = (i % columns as usize, i / columns as usize);
            items.push((item, rect(margin + c as f32 * (each + 10.0), y + l as f32 * (h + 10.0), each, h)));
        }
        y += (n / columns).ceil() * (h + 10.0);
        if news {
            // As wide as the cards above it.
            items.push((Item::News, rect(margin, y, columns * (each + 10.0) - 10.0, NEWS_H)));
            y += NEWS_H + 10.0;
        }
        y += 30.0;

        let heading = |y: &mut f32| {
            let r = rect(margin, *y, w, 20.0);
            *y += 20.0 + 12.0;
            r
        };
        let mut recent_at = None;
        if recent > 0 {
            recent_at = Some(heading(&mut y));
            let columns = (((w + 12.0) / 232.0) as usize).max(1);
            let each = (w - (columns - 1) as f32 * 12.0) / columns as f32;
            // One below the other they would push the demos far away.
            let rows = if columns == 1 { recent.min(3) } else { 1 };
            for i in 0..recent.min(columns * rows) {
                let at = vec2(margin + (i % columns) as f32 * (each + 12.0), y + (i / columns) as f32 * (RECENT_H + 12.0));
                items.push((Item::Recent(i), rect(at.x, at.y, each, RECENT_H)));
            }
            y += rows as f32 * (RECENT_H + 12.0) + 24.0;
        }
        let mut films_at = None;
        if films > 0 {
            films_at = Some(heading(&mut y));
            let columns = (((w + GAP) / 400.0) as usize).clamp(1, 5);
            let each = ((w - (columns - 1) as f32 * GAP) / columns as f32).round();
            let h = films::height(each);
            for i in 0..films {
                let (c, l) = (i % columns, i / columns);
                let at = vec2(margin + c as f32 * (each + GAP), y + l as f32 * (h + GAP));
                items.push((Item::Film(i), rect(at.x, at.y, each, h)));
            }
            // A gap in the last row is an invitation.
            if !films.is_multiple_of(columns) {
                let (c, l) = (films % columns, films / columns);
                items.push((Item::Blank, rect(margin + c as f32 * (each + GAP), y + l as f32 * (h + GAP), each, h)));
            }
            y += films.div_ceil(columns) as f32 * (h + GAP) + 24.0;
        }
        Self { base, size, tagline, recent: recent_at, films: films_at, items, height: y }
    }

    /// The closest item in a direction.
    fn next(&self, from: usize, dir: Vec2) -> Option<usize> {
        let a = self.items[from].1.center();
        let far = |i: usize| {
            let d = self.items[i].1.center() - a;
            let ahead = d.x * dir.x + d.y * dir.y;
            let aside = (d.x * dir.y).abs() + (d.y * dir.x).abs();
            (ahead > 4.0 && (dir.y != 0.0 || aside < 4.0)).then_some(ahead * 4.0 + aside)
        };
        let all = (0..self.items.len()).filter_map(|i| Some((i, far(i)?)));
        all.min_by(|a, b| a.1.total_cmp(&b.1)).map(|a| a.0)
    }
}

const START_H: f32 = 86.0;
const RECENT_H: f32 = 104.0;
const NEWS_H: f32 = 38.0;

impl Home {
    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect) {
        self.minis.update(ui, &desk.library, desk.opening().is_none());
        self.recent.update(desk, ui.time());
        self.ask_for_pictures(ui);
        self.advance(ui);
        if desk.opening().is_none() {
            desk.dive_from = None;
        }

        let shelf = catalogue::ready();
        let possible = |i: &usize| shelf.is_none_or(|s| (STARTS[*i].possible)(s));
        let starts: Vec<usize> = (0..STARTS.len()).filter(possible).collect();
        let news = desk.news.is_fresh();
        if news {
            News::shown(&desk.library);
        }
        let plan = Plan::new(r.size(), &starts, desk.has_song(), ui.can_install(), news, self.recent.songs.len(), self.songs.len());

        if desk.has_song() && !ui.any_popup_open() && ui.key_pressed(Key::Escape) {
            ui.consume_key(Key::Escape);
            desk.go([]);
        }
        let away = smoothstep(0.0, r.h * 0.7, self.scrolled);
        let plug = self.machine(ui, r, away);
        self.hero(ui, Rect { y: r.y - self.scrolled, ..r }, &plan, plug);
        let reveal = self.reveal.take();
        ScrollArea::new("home").scroll_to(reveal).show(ui, r, |ui, content| {
            self.scrolled = r.y - content.y;
            self.headings(ui, content, &plan);
            self.items(ui, desk, r, content, &plan);
            vec2(r.w, plan.height)
        });
    }

    /// Wait for what is made in the background (pictures).
    pub fn is_ready(&self) -> bool {
        self.backdrop.ready() && self.minis.is_idle()
    }

    fn ask_for_pictures(&mut self, ui: &Ui) {
        // Demos change when the program does.
        static STAMP: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        let stamp = *STAMP.get_or_init(|| std::env::current_exe().map_or(0, |p| modified(&p)));
        for k in &self.recent.songs {
            let dir = k.path.clone();
            // A browser would stand still meanwhile.
            let sound = if innards_host::WEB { factory::at_hand } else { factory::get };
            let load = move || innards_song::file::load(&dir, sound).ok();
            self.minis.want(ui, &k.path.to_string_lossy(), k.stamp, Some(&k.path), load);
        }
        for s in self.songs {
            let build: fn() -> Project = s.build;
            self.minis.want(ui, s.id, stamp, None, move || Some(build()));
        }
        for k in &mut self.recent.songs {
            if let Some(n) = self.minis.name(&k.path.to_string_lossy()) {
                k.name.clone_from(n);
            }
        }
    }

    /// Let time pass; slower when nobody is there.
    fn advance(&mut self, ui: &mut Ui) {
        let now = ui.time();
        if ui.pointer_moved() || !ui.key_events().is_empty() || self.clock == 0.0 {
            self.moved = now;
        }
        let idle = now - self.moved;
        let pace = 1.0 - smoothstep(REST as f32 - 4.0, REST as f32, idle as f32);
        self.clock += (ui.dt().min(0.05) * pace) as f64;
        if idle < 3.0 {
            ui.request_redraw();
        } else if idle < REST {
            ui.request_redraw_after(1.0 / 30.0);
        }
    }

    /// The backdrop; returns where the word's cable goes.
    fn machine(&mut self, ui: &mut Ui, r: Rect, away: f32) -> Option<Vec2> {
        // It fills the window, bar and rail included.
        let all = ui.window();
        let lit = ui.animate(ui.id("tint"), if self.tint.1 { 0.8 } else { 0.0 });
        let width = (r.h * 0.95).min(r.w * 0.62);
        let look = Look {
            at: vec2(r.right() - r.w * 0.045 - width * 0.46, r.y + r.h * 0.47 - self.scrolled * 0.4),
            width,
            strength: 1.0 - 0.7 * away,
            tint: (lit > 0.01).then_some((self.tint.0, lit)),
        };
        self.backdrop.show(ui, all, self.clock, &look)
    }

    fn hero(&mut self, ui: &mut Ui, content: Rect, plan: &Plan, plug: Option<Vec2>) {
        let now = self.clock;
        let b = &self.backdrop;
        let base = content.min() + plan.base;
        self.word.show(ui, base, plan.size, theme::hue(LIGHT), plug, |d| b.output(now, d));
        let st = if content.w < 1200.0 { theme::title() } else { theme::large() };
        let mut st = st.color(theme::BONE_DIM.mix(theme::BONE, 0.35));
        let text = "Music studio with guts.";
        let at = plan.tagline.translate(content.min());
        // The narrowest phones.
        while ui.p.text_width(text, &st) > at.w && st.size > 10.0 {
            st = st.size(st.size - 0.5);
        }
        ui.p.text_in(at, Align::Left, text, &st);
    }

    fn headings(&self, ui: &mut Ui, content: Rect, plan: &Plan) {
        let heading = |ui: &mut Ui, at: Rect, text: &str, more: &str| {
            let mut r = at.translate(content.min());
            let w = ui.p.text_in(r, Align::Left, text, &theme::engraved().color(theme::BONE));
            r.take_left(w + 14.0);
            // As much of it as there is room for.
            let short = more.split_inclusive(". ").next().unwrap_or(more).trim_end();
            let st = theme::small().color(theme::BONE_DIM);
            let more = [more, short, ""].into_iter().find(|t| ui.p.text_width(t, &st) <= r.w - 14.0).unwrap_or("");
            let w = ui.p.text_in(r, Align::Left, more, &st);
            r.take_left(w + 14.0);
            let hair = ui.p.hair();
            ui.p.hline(r.x, r.right(), r.center().y, hair, theme::EDGE);
        };
        if let Some(at) = plan.recent {
            heading(ui, at, "Recent", "");
        }
        if let Some(at) = plan.films {
            heading(ui, at, "Demos", "Press one to hear it. Everything in it can be opened and changed.");
        }
    }

    fn items(&mut self, ui: &mut Ui, desk: &mut Desk, view: Rect, content: Rect, plan: &Plan) {
        let opening = desk.opening().map(str::to_string);
        let faded = ui.animate_bool(ui.id("faded"), opening.is_some());
        let ids: Vec<Id> = plan.items.iter().map(|(i, _)| ui.id(i)).collect();
        self.arrows(ui, plan, &ids);
        let mut looked_at = None;
        for ((item, at), id) in plan.items.iter().zip(&ids) {
            let r = at.translate(content.min());
            let resp = ui.interact(*id, r, Sense::CLICK | Sense::TAB);
            if resp.focused && self.focus != Some(*id) {
                self.reveal = Some(at.inset(-20.0));
                ui.request_redraw();
            }
            let chosen = resp.clicked || resp.focused && (ui.key_pressed(Key::Enter) || ui.key_pressed(Key::Space));
            let mine = opening.as_deref().is_some_and(|t| match item {
                Item::Recent(i) => t == title_of(&self.recent.songs[*i].path),
                _ => t == self.title(*item),
            });
            if mine {
                desk.dive_from = Some(ui.p.to_window().apply_rect(r));
            }
            if !view.inset(-30.0).intersects(r) {
                continue;
            }
            if resp.hovered {
                ui.set_cursor(Cursor::Pointer);
            }
            let on = (resp.hovered || resp.focused) && opening.is_none();
            let lit = ui.animate_bool(id.with("lit"), on);
            let fade = if mine { 0.0 } else { faded };
            match item {
                Item::Film(i) => {
                    if on || mine {
                        looked_at = Some(self.songs[*i].hue);
                    }
                    let film = Film { song: &self.songs[*i], number: i + 1, lit, opening: mine, faded: fade };
                    film.draw(ui, r, &self.minis);
                }
                Item::Recent(i) => self.recent_card(ui, r, &self.recent.songs[*i], &resp, lit, mine, fade),
                Item::Blank => blank(ui, r, self.songs.len() + 1, lit, fade),
                Item::News => {
                    if news_line(ui, r, lit, fade) {
                        desk.news.put_away();
                        ui.request_redraw();
                    }
                }
                other => self.start_card(ui, desk, r, *other, &resp, lit, mine, fade),
            }
            ui.focus_ring(&resp, r, theme::R_PLATE);
            if chosen && opening.is_none() {
                ui.consume_key(Key::Enter);
                ui.consume_key(Key::Space);
                desk.dive_from = Some(ui.p.to_window().apply_rect(r));
                match item {
                    Item::Install => ui.request_install(),
                    _ => self.choose(desk, *item),
                }
            }
        }
        self.focus = ids.iter().copied().find(|i| ui.has_focus(*i));
        self.tint = (looked_at.map_or(self.tint.0, theme::hue), looked_at.is_some());
    }

    /// Arrow keys go from item to item.
    fn arrows(&mut self, ui: &mut Ui, plan: &Plan, ids: &[Id]) {
        let now = ids.iter().position(|i| ui.has_focus(*i));
        for (key, dir) in [
            (Key::Left, vec2(-1.0, 0.0)),
            (Key::Right, vec2(1.0, 0.0)),
            (Key::Up, vec2(0.0, -1.0)),
            (Key::Down, vec2(0.0, 1.0)),
        ] {
            if !ui.key_pressed(key) {
                continue;
            }
            ui.consume_key(key);
            // The first one leads to the first demo.
            let first = || plan.items.iter().position(|i| matches!(i.0, Item::Film(_))).unwrap_or(0);
            let to = now.map_or_else(|| Some(first()), |n| plan.next(n, dir));
            if let Some(to) = to {
                ui.set_focus(ids[to]);
            }
        }
    }

    fn title(&self, item: Item) -> &str {
        match item {
            Item::Film(i) => self.songs[i].title,
            Item::Recent(i) => &self.recent.songs[i].name,
            Item::Start(i) => STARTS[i].name,
            Item::Back | Item::Open | Item::Install | Item::News | Item::Blank => "",
        }
    }

    fn choose(&mut self, desk: &mut Desk, item: Item) {
        match item {
            Item::Install => {}
            Item::News => desk.news.read(),
            Item::Back => desk.go([]),
            Item::Blank => desk.wishes.push(Wish::New(STARTS[0].name, STARTS[0].build)),
            Item::Start(i) => desk.wishes.push(Wish::New(STARTS[i].name, STARTS[i].build)),
            Item::Open => desk.wishes.push(Wish::Browse),
            Item::Recent(i) => desk.wishes.push(Wish::File(self.recent.songs[i].path.clone())),
            Item::Film(i) => desk.wishes.push(Wish::Demo(&self.songs[i])),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn start_card(&self, ui: &mut Ui, desk: &Desk, r: Rect, item: Item, resp: &Response, lit: f32, opening: bool, faded: f32) {
        let (name, what, icon) = match item {
            Item::Start(i) => (STARTS[i].name, STARTS[i].what.to_string(), STARTS[i].icon),
            Item::Back => ("Back to your song", format!("“{}” is still open.", desk.p.name), Icon::DiveIn),
            Item::Install => ("Install", "A window of its own, like any other program.".to_string(), Icon::Install),
            _ => ("Open…", if innards_host::WEB { "A song you saved here, or a file." } else { "A song you saved." }.to_string(), Icon::Folder),
        };
        ui.name(name, r);
        let key = match item {
            Item::Start(0) => Some("cmd+n"),
            Item::Open => Some("cmd+o"),
            Item::Back => Some("escape"),
            _ => None,
        };
        if let Some(k) = key {
            ui.tooltip(resp, || Tip::new(name).shortcut(k));
        }
        ui.opacity(1.0 - 0.72 * faded, |ui| {
            card(ui, r, NEUTRAL, lit);
            let mut x = r.inset_xy(14.0, 0.0);
            x.skip_top(13.0);
            let mut line = x.take_top(20.0);
            let bone = theme::BONE_DIM.mix(theme::BONE, 0.3 + 0.7 * lit);
            let at = line.take_left(18.0).center();
            ui.p.with_glow(0.5 * lit, |p| p.icon(icon, at, 16.0, bone));
            line.take_left(8.0);
            let name = ui.p.ellipsize(name, &theme::strong(), line.w);
            ui.p.text_in(line, Align::Left, &name, &theme::strong());
            x.skip_top(7.0);
            let st = theme::small().color(theme::BONE_DIM);
            for l in ui.p.wrap(&what, &st, x.w).iter().take((x.h / 16.0) as usize) {
                let row = x.take_top(16.0);
                let l = ui.p.ellipsize(l, &st, row.w);
                ui.p.text_in(row, Align::Left, &l, &st);
            }
            if opening {
                progress(ui, rect(r.x + 1.0, r.bottom() - 4.0, r.w - 2.0, 4.0), None, theme::hue(LIGHT));
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn recent_card(&self, ui: &mut Ui, r: Rect, song: &Known, resp: &Response, lit: f32, opening: bool, faded: f32) {
        ui.name(&song.name, r);
        ui.tooltip(resp, || Tip::new(&song.name).text(song.path.display().to_string()));
        let key = song.path.to_string_lossy();
        let mini: Option<&Miniature> = self.minis.get(&key).map(|s| &s.mini);
        ui.opacity(1.0 - 0.72 * faded, |ui| {
            card(ui, r, NEUTRAL, lit);
            let mut x = r.inset(1.0);
            let picture = x.take_top(66.0);
            ui.p.fill(picture, 0.0, theme::FILM.alpha(0.6));
            let hair = ui.p.hair();
            ui.p.hline(r.x, r.right(), picture.bottom(), hair, theme::EDGE);
            ui.clip(picture, 0.0, |ui| self.minis.paint(ui, &key, picture.inset_xy(8.0, 6.0), 0.8 + 0.4 * lit));
            let mut line = x.inset_xy(11.0, 0.0);
            if let Some(m) = mini {
                let w = ui.p.text_in(line, Align::Right, &duration(m.seconds), &theme::number().size(11.0).color(theme::BONE_DIM));
                line.take_right(w + 8.0);
            }
            let name = ui.p.ellipsize(&song.name, &theme::body(), line.w);
            ui.p.text_in(line, Align::Left, &name, &theme::body().color(theme::BONE_DIM.mix(theme::BONE, 0.5 + 0.5 * lit)));
            if opening {
                progress(ui, rect(r.x, picture.bottom() - 2.0, r.w, 4.0), None, theme::hue(LIGHT));
            }
        });
    }
}

/// One line about what is new; a click on it tells all. True if it is to go.
fn news_line(ui: &mut Ui, r: Rect, lit: f32, faded: f32) -> bool {
    ui.name("New in", r);
    let mut away = false;
    ui.opacity(1.0 - 0.72 * faded, |ui| {
        card(ui, r, theme::hue(LIGHT), lit);
        let mut x = r.inset_xy(14.0, 0.0);
        let side = NEWS_H - 6.0;
        let cross = rect(r.right() - side - 3.0, r.y + 3.0, side, side);
        let b = Button::icon(Icon::Close).id("put news away").ghost();
        away = b.tip("Put it away", "It stays in the settings, under “What's new”.").show(ui, cross).clicked;
        x.take_right(side);
        let at = x.take_left(18.0).center();
        ui.p.with_glow(0.5 * lit, |p| p.icon(Icon::Bell, at, 16.0, theme::hue(LIGHT).base));
        x.take_left(8.0);
        let head = format!("New in {}", news::VERSION);
        let w = ui.p.text_in(x, Align::Left, &head, &theme::strong().color(theme::BONE_DIM.mix(theme::BONE, 0.5 + 0.5 * lit)));
        x.take_left(w + 12.0);
        let all = news::all();
        let short: Vec<&str> = all.first().into_iter().flat_map(|c| &c.points).map(|p| p.0.as_str()).collect();
        let st = theme::small().color(theme::BONE_DIM);
        let text = ui.p.ellipsize(&short.join("  ·  "), &st, x.w);
        ui.p.text_in(x, Align::Left, &text, &st);
    });
    away
}

/// A film nobody has exposed yet.
fn blank(ui: &mut Ui, r: Rect, number: usize, lit: f32, faded: f32) {
    ui.name("The next one is yours", r);
    ui.opacity(1.0 - 0.72 * faded, |ui| {
        ui.p.frosted(r, theme::R_PLATE, theme::FILM.alpha(0.35 + 0.25 * lit), theme::EDGE.alpha(0.6));
        ui.p.stroke(r, theme::R_PLATE, ui.p.hair(), theme::BONE_DIM.alpha(0.5 * lit));
        let edge = rect(r.x + 12.0, r.y, r.w - 24.0, 24.0);
        ui.p.text_in(edge, Align::Left, &format!("{number:02}"), &theme::engraved().color(theme::BONE_DIM));
        let c = r.center() - vec2(0.0, 12.0);
        // A wire without a signal, until somebody comes near.
        let wide = r.w * (0.12 + 0.3 * lit);
        let hue = theme::hue(LIGHT);
        let wire = theme::BONE_FAINT.mix(hue.base, lit);
        ui.p.with_glow(0.8 * lit, |p| {
            p.hline(c.x - wide, c.x - 16.0, c.y, 1.0, wire);
            p.hline(c.x + 16.0, c.x + wide, c.y, 1.0, wire);
            p.ring(c, 14.0, 1.0, wire);
            p.icon(Icon::Plus, c, 14.0, theme::BONE_DIM.mix(theme::BONE, lit));
        });
        let line = rect(r.x, c.y + 26.0, r.w, 20.0);
        ui.p.text_in(line, Align::Center, "The next one is yours", &theme::strong().color(theme::BONE_DIM.mix(theme::BONE, 0.5 + 0.5 * lit)));
    });
}

fn card(ui: &mut Ui, r: Rect, hue: Hue, lit: f32) {
    let hair = ui.p.hair();
    let ground = theme::PLATE.mix(theme::PLATE_HI, lit).alpha(0.62 + 0.2 * lit);
    ui.p.frosted(r, theme::R_PLATE, ground, theme::EDGE);
    ui.p.stroke(r, theme::R_PLATE, hair, hue.base.alpha(0.55 * lit));
}
