//! The list behind "Replace sound…": every recording of the song and the
//! factory. A click puts it in its place and plays it, so that one can go
//! through them until it fits; all of that is one undo step.

use std::sync::Arc;

use innards_content::factory;
use innards_song::file::FACTORY;
use innards_song::proper_name;
use innards_ui::theme;
use innards_ui::widgets::{Button, ListRow, ScrollArea, TextField, fuzzy, list};
use innards_ui::{Align, Icon, Id, Key, Placement, Rect, Ui, rect, vec2};

use super::jobs::{Job, Poll};
use super::zones::{self, At, Seat, Sound};
use super::{sample_name, space_plays};
use crate::desk::{Desk, id_of};

const ROW: f32 = 26.0;

/// The wish to choose a sound for a place, with where on the window it was
/// asked for. Leave it in [`Desk::pick`].
pub struct Wish {
    pub to: Seat,
    pub near: Rect,
}

#[derive(Default)]
pub struct Picker {
    to: Option<Seat>,
    query: String,
    /// The name of the row that is chosen.
    now: Option<String>,
    making: Option<Job<Option<Sound>>>,
}

enum Line {
    Heading(String),
    Sound { name: String, group: String },
}

/// What fits the search; without one, everything in its groups.
fn lines(desk: &Desk, query: &str) -> Vec<Line> {
    let own = desk.p.samples.names().into_iter().filter(|n| !n.starts_with(FACTORY)).map(|n| (n, "In this song".to_string()));
    let made = factory::recipes().map(|r| {
        let group = r.name.rsplit_once('/').map_or("other", |g| g.0);
        (format!("{FACTORY}{}", r.name), proper_name(&group.replace('/', ", ")))
    });
    let all = own.chain(made);
    if !query.is_empty() {
        let score = |(name, group): (String, String)| {
            let s = fuzzy(query, &format!("{} {group}", sample_name(&name)))?.0;
            Some((s, Line::Sound { name, group }))
        };
        let mut found: Vec<(i32, Line)> = all.filter_map(score).collect();
        found.sort_by_key(|f| -f.0);
        return found.into_iter().take(80).map(|f| f.1).collect();
    }
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for (name, group) in all {
        match groups.iter_mut().find(|g| g.0 == group) {
            Some(g) => g.1.push(name),
            None => groups.push((group, vec![name])),
        }
    }
    let of = |(group, names): (String, Vec<String>)| {
        let sounds = names.into_iter().map(|name| Line::Sound { name, group: String::new() });
        std::iter::once(Line::Heading(group)).chain(sounds).collect::<Vec<_>>()
    };
    groups.into_iter().flat_map(of).collect()
}

/// What plays there now.
fn playing(desk: &Desk, to: &Seat) -> Option<String> {
    let c = to.sampler.config(&desk.p)?;
    if !to.sampler.has_zones(&desk.p) {
        return c.sample.clone();
    }
    let zone = match to.at {
        At::Zone(i) => c.zones.get(i),
        At::Pad(key) => super::drums::loudest(&c.zones.iter().filter(|z| z.lo == key).collect::<Vec<_>>()),
        At::Whole => c.zones.first(),
        At::Gap(..) => return None,
    };
    zone.map(|z| z.sample.clone()).or(c.sample.clone())
}

impl Picker {
    fn field(id: Id) -> TextField<'static> {
        TextField::with_id(id.with("search")).icon(Icon::Search).placeholder("Search sounds").keep_focus()
    }

    /// Call every frame, in window coordinates.
    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk) {
        let id = ui.id("pick a sound");
        let mut fresh = false;
        if let Some(w) = desk.pick.take() {
            self.query.clear();
            self.now = playing(desk, &w.to);
            self.to = Some(w.to);
            ui.open_popup(id, w.near);
            ui.set_focus(Self::field(id).id(ui));
            fresh = true;
        }
        self.arrive(ui, desk);
        if !ui.is_open(id) {
            if self.to.is_some() && self.making.is_none() {
                self.to = None;
                desk.studio.audition(None);
                desk.seal();
            }
            return;
        }
        let mut pick = None;
        let mut close = false;
        let shown = ui.popup(id, vec2(300.0, 380.0), Placement::Below, |ui, r| {
            let mut r = r.inset(10.0);
            let mut head = r.take_top(28.0);
            let cross = head.take_right(26.0);
            close = Button::icon(Icon::Close).id("close sounds").ghost().tip_key("Close", "", "esc").show(ui, cross).clicked;
            head.take_right(6.0);
            let t = Self::field(id).show(ui, head, &mut self.query);
            space_plays(desk, &mut self.query);
            r.take_top(8.0);
            let mut foot = r.take_bottom(28.0);
            r.take_bottom(8.0);
            let file = Button::new("From a file…").with_icon(Icon::Folder).tip("From a file", if innards_host::WEB { "A WAV file from your disk. You can also drop one here from a folder." } else { "A WAV file from your disk. You can also drop one here from the Finder." });
            let w = file.width(ui, 28.0);
            if file.show(ui, foot.take_left(w)).clicked {
                desk.wants_file = self.to.clone();
                close = true;
            }
            ui.p.text_in(foot, Align::Right, "↑ ↓ to try", &theme::small().color(theme::BONE_DIM));

            let lines = lines(desk, self.query.trim());
            let is = |l: &Line, now: &Option<String>| matches!(l, Line::Sound { name, .. } if Some(name) == now.as_ref());
            let current = lines.iter().position(|l| is(l, &self.now));
            let step = ui.key_pressed(Key::Down) as i32 - ui.key_pressed(Key::Up) as i32;
            ui.consume_key(Key::Down);
            ui.consume_key(Key::Up);
            let sounds: Vec<usize> = (0..lines.len()).filter(|i| matches!(lines[*i], Line::Sound { .. })).collect();
            if sounds.is_empty() {
                ui.p.text_in(r.take_top(32.0), Align::Left, "Nothing is called that.", &theme::small());
                return;
            }
            let mut to = current.filter(|_| fresh);
            if step != 0 {
                let at = current.and_then(|c| sounds.iter().position(|s| *s == c));
                let i = at.map_or(0, |i| (i as i32 + step).rem_euclid(sounds.len() as i32) as usize);
                pick = Some(sounds[i]);
                to = pick;
            }
            if t.submitted() {
                // Something was looked for: the best of it, or this one is it.
                match current {
                    Some(_) => close = true,
                    None => pick = sounds.first().copied(),
                }
            }
            let part = to.map(|i| rect(0.0, (i as f32 - 2.0).max(0.0) * ROW, 1.0, 5.0 * ROW));
            list(ui, ScrollArea::new("sounds").scroll_to(part), r, lines.len(), ROW, |ui, i, row| match &lines[i] {
                Line::Heading(h) => {
                    ui.p.text_in(row.inset_xy(8.0, 0.0).translate(vec2(0.0, 3.0)), Align::Left, h, &theme::engraved());
                }
                Line::Sound { name, group } => {
                    let on = Some(name) == self.now.as_ref();
                    let title = sample_name(name);
                    let icon = if on { Icon::Check } else { Icon::Waveform };
                    let row = ListRow::new(&title).id(("sound", name)).detail(group).icon(icon).selected(on).show(ui, row);
                    if row.response.clicked {
                        pick = Some(i);
                    }
                    close |= row.response.double_clicked;
                }
            });
            if let Some(Line::Sound { name, .. }) = pick.and_then(|i| lines.get(i)) {
                self.choose(ui, desk, name.clone());
            }
        });
        if close || shown.is_none() {
            ui.close_popup(id);
        }
    }

    fn choose(&mut self, ui: &Ui, desk: &Desk, name: String) {
        self.now = Some(name.clone());
        let pool = desk.p.samples.get(&name).cloned();
        self.making = Some(Job::new(ui.waker(), ui.time(), move || {
            let s = pool.or_else(|| factory::get(&name))?;
            Some((name, s))
        }));
    }

    /// Making a factory sound may have taken a moment.
    fn arrive(&mut self, ui: &mut Ui, desk: &mut Desk) {
        let Some(job) = &mut self.making else { return };
        let sound = match job.poll(desk.is_offline()) {
            Poll::Working => return ui.request_redraw(),
            Poll::Done(s) => s,
            Poll::Failed => None,
        };
        self.making = None;
        let (Some(sound), Some(to)) = (sound, &mut self.to) else { return };
        let key = id_of(&("sound", &to.sampler));
        if let Some(at) = desk.drag("Swap sound", key, |p| zones::place(p, to, &sound)) {
            to.at = at;
        }
        desk.studio.audition(Some(Arc::clone(&sound.1)));
    }
}
