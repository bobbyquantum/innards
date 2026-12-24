//! Packs coming and going: the dialog that makes one, and the card that
//! comes with everybody's.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use innards_dsp::SamplePool;
use innards_engine::Patch;
use innards_engine::graph::Origin;
use innards_host::fs;
use innards_song::file::FACTORY;
use innards_song::pack::{self, ALIKE, ALIKE_LICENCE, Card, DONATED, LICENCE, Opened, Organ, Pack, USUAL_TERMS};
use innards_song::{Device, Project, TrackKind};
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::{Button, HuePicker, ScrollArea, Switch, TextArea, TextField};
use innards_ui::{Align, Icon, Key, Paint, Rect, Sense, Ui, rect, vec2};

use super::Shell;
use crate::desk::{Desk, Giving, Room, title_of};
use crate::library::{Library, Saved};
use crate::packs;
use crate::parts::{sample_name, thumb, title};

const ROW: f32 = 27.0;
/// Two columns need this much.
const WIDE: f32 = 640.0;

#[derive(Default)]
pub struct Donor {
    making: Option<Making>,
    /// One that was put away without being saved, for the next time.
    draft: Option<Making>,
    /// The file panel asks where `making` should go.
    placing: bool,
    /// Another dialog has taken the place of the one for `making`.
    under: bool,
    shown: Option<Shown>,
}

#[cfg(test)]
impl Donor {
    /// What the pack in the making is called.
    pub fn name(&self) -> Option<&str> {
        self.making.as_ref().map(|m| m.card.name.as_str())
    }
}

struct Making {
    /// The song as it was then: another may open behind the dialog.
    p: Project,
    song: u64,
    giving: Giving,
    card: Card,
    items: Vec<Item>,
    /// Instruments go along with the effects behind them.
    effects: bool,
    /// What it is based on, for those who share alike.
    based: String,
}

/// What the work of others in a pack leaves to its maker.
#[derive(Clone, Copy, PartialEq)]
enum Leaves {
    /// There is none.
    All,
    /// All of it is shared alike, so this has to be, too.
    Alike,
    /// Somebody wants to be asked.
    Ask,
}

#[derive(PartialEq)]
enum What {
    /// An instrument of the song, with the effects of its track.
    Track(u64),
    Effect(u64),
    Own(Saved),
    Sound(String),
}

struct Item {
    what: What,
    name: String,
    detail: String,
    icon: Icon,
    hue: Hue,
    on: bool,
    /// Whose it is, if not only the user's; the second one with the effects.
    from: [Vec<Origin>; 2],
}

struct Shown {
    path: PathBuf,
    card: Card,
    organs: Vec<Organ>,
    sounds: Vec<String>,
    size: u64,
    /// In the library already.
    kept: bool,
    /// Another would make way for it.
    replaces: bool,
    /// Asked once whether it may go.
    leaving: bool,
}

/// The devices that go into a pack for an item, first the one to play.
fn chain(p: &Project, library: &Library, what: &What, effects: bool) -> Vec<Device> {
    let mut chain = match what {
        What::Track(id) => {
            let Some((t, d)) = p.device(*id) else { return Vec::new() };
            let behind = t.inserts.iter().filter(|_| effects);
            std::iter::once(d).chain(behind).cloned().collect()
        }
        What::Effect(id) => p.device(*id).map(|d| d.1.clone()).into_iter().collect(),
        What::Own(s) => library.load_device(s).ok().map(|p| Device::new(1, p)).into_iter().collect(),
        What::Sound(_) => Vec::new(),
    };
    for d in &mut chain {
        // In another song they follow that one's key.
        let key = |s: &&innards_engine::ParamSpec| crate::parts::asks_for_key(s);
        for s in d.param_specs().iter().filter(key) {
            let ours = if s.name == "key" { p.key.root } else { p.key.scale };
            if d.params.get(&s.name) == Some(&(ours as f32)) {
                d.params.remove(&s.name);
            }
        }
    }
    chain
}

impl Making {
    fn new(desk: &mut Desk, giving: Giving) -> Self {
        desk.packs.look(&desk.library);
        let desk = &*desk;
        let theirs = desk.packs.not_ours(&desk.library);
        let mut items = Vec::new();
        let kind = |p: &Patch| crate::parts::category_icon(&p.meta.category);
        for t in desk.p.all_tracks() {
            if let Some(d) = t.instrument.as_ref().filter(|_| t.kind == TrackKind::Instrument) {
                let detail = match t.inserts.len() {
                    0 => title(&d.name),
                    1 => format!("{}, 1 effect", title(&d.name)),
                    n => format!("{}, {n} effects", title(&d.name)),
                };
                items.push((What::Track(d.id), t.name.clone(), detail, kind(&d.patch), d.patch.meta.hue));
            }
        }
        for t in desk.p.all_tracks() {
            for d in &t.inserts {
                items.push((What::Effect(d.id), title(&d.name), format!("on {}", t.name), kind(&d.patch), d.patch.meta.hue));
            }
        }
        for s in desk.library.devices() {
            let Ok(p) = desk.library.load_device(&s) else { continue };
            items.push((What::Own(s.clone()), s.name, "saved device".into(), kind(&p), p.meta.hue));
        }
        for n in desk.p.samples.names().into_iter().filter(|n| !n.starts_with(FACTORY)) {
            let Some(s) = desk.p.samples.get(&n) else { continue };
            let detail = format!("sound, {:.1} s", s.seconds());
            items.push((What::Sound(n.clone()), sample_name(&n), detail, Icon::Waveform, 0.0));
        }
        let item = |(what, name, detail, icon, hue): (What, String, String, Icon, f32)| {
            let on = match (giving, &what) {
                (Giving::One(id), What::Track(d) | What::Effect(d)) => *d == id,
                _ => false,
            };
            let hue = if matches!(what, What::Sound(_)) { theme::NEUTRAL } else { theme::hue(hue) };
            let from = [false, true].map(|effects| origins(desk, &theirs, &what, effects));
            Item { what, name, detail, icon, hue, on, from }
        };
        let items: Vec<Item> = items.into_iter().map(item).collect();
        let mut card = Card { maker: packs::maker(&desk.library), terms: USUAL_TERMS.into(), hue: 0.08, ..Default::default() };
        if let Some(i) = items.iter().find(|i| i.on) {
            let first = chain(&desk.p, &desk.library, &i.what, false).into_iter().next();
            (card.name, card.words, card.hue) = first.map_or(Default::default(), |d| (i.name.clone(), d.patch.meta.blurb.clone(), d.patch.meta.hue));
        } else {
            card.name = desk.p.name.clone();
        }
        Self { p: desk.p.clone(), song: desk.songs, giving, card, items, effects: true, based: String::new() }
    }

    /// Go on with what was put away, if it was about the same.
    fn resume(&mut self, draft: Self) {
        if (draft.song, draft.giving) != (self.song, self.giving) {
            return;
        }
        for i in &mut self.items {
            if let Some(was) = draft.items.iter().find(|d| d.what == i.what) {
                i.on = was.on;
            }
        }
        (self.card, self.effects, self.based) = (draft.card, draft.effects, draft.based);
    }

    /// Whose work is in it, besides the user's.
    fn from(&self) -> Vec<&Origin> {
        let mut all: Vec<&Origin> = self.items.iter().filter(|i| i.on).flat_map(|i| &i.from[self.effects as usize]).collect();
        all.sort();
        all.dedup();
        all
    }

    fn leaves(&self) -> Leaves {
        let from = self.from();
        match from.iter().all(|o| o.alike) {
            _ if from.is_empty() => Leaves::All,
            true => Leaves::Alike,
            false => Leaves::Ask,
        }
    }

    fn pack(&self, library: &Library) -> Pack {
        // As into a song: sounds of the same name get along there.
        let mut home = Project::default();
        let mut organs = Vec::new();
        let mut sounds = Vec::new();
        for i in self.items.iter().filter(|i| i.on) {
            if let What::Sound(n) = &i.what {
                if let Some(s) = self.p.samples.get(n) {
                    sounds.push(pack::take_sound(&mut home, n, s.clone()));
                }
                continue;
            }
            let organ = Organ { name: i.name.clone(), words: String::new(), chain: chain(&self.p, library, &i.what, self.effects) };
            let own = match &i.what {
                What::Own(s) => library.sounds_of(s),
                _ => self.p.samples.clone(),
            };
            let chain = pack::take_in(&mut home, &organ, |n| own.get(n).cloned());
            if !chain.is_empty() {
                organs.push(Organ { chain, ..organ });
            }
        }
        let mut card = self.card.clone();
        let leaves = self.leaves();
        card.donor &= leaves == Leaves::All;
        card.alike = leaves == Leaves::Alike || card.alike && !card.donor && leaves == Leaves::All;
        card.credits = self.from().into_iter().cloned().collect();
        if card.donor {
            card.terms.clear();
        } else if card.alike {
            card.terms = self.based.clone();
        }
        card.name = card.name.trim().to_string();
        card.maker = card.maker.trim().to_string();
        if let ([one], true) = (&mut organs[..], sounds.is_empty()) {
            (one.name, one.words) = (card.name.clone(), card.words.clone());
        }
        Pack { card, organs, sounds, samples: home.samples }
    }
}

fn origins(desk: &Desk, theirs: &[(Vec<Origin>, Opened)], what: &What, effects: bool) -> Vec<Origin> {
    let chain = chain(&desk.p, &desk.library, what, effects);
    let mut from = Vec::new();
    chain.iter().for_each(|d| packs::origins(&d.patch, &mut from));
    let mut names = Vec::new();
    chain.iter().for_each(|d| pack::mentioned(&d.patch, &mut names));
    if let What::Sound(n) = what {
        names.push(n.clone());
    }
    let own = if let What::Own(s) = what {
        let g = packs::own(&desk.library, s);
        from.extend(g.iter().flat_map(|g| &g.from).filter(|o| !from.contains(o)).cloned().collect::<Vec<_>>());
        g.map_or(SamplePool::default(), |g| g.samples)
    } else {
        packs::origins_of_sounds(&desk.p, &names, &mut from);
        desk.p.samples.clone()
    };
    if theirs.is_empty() {
        return from;
    }
    names.sort();
    names.dedup();
    for s in names.iter().filter(|n| !n.starts_with(FACTORY)).filter_map(|n| own.get(n)) {
        for who in theirs.iter().filter(|(_, pack)| pack.has(s)).flat_map(|t| &t.0) {
            if !from.contains(who) {
                from.push(who.clone());
            }
        }
    }
    from
}

impl Shell {
    pub(super) fn donor(&mut self, ui: &mut Ui) {
        if let Some(g) = self.desk.giving.take() {
            let mut m = Making::new(&mut self.desk, g);
            if let Some(d) = self.donor.draft.take() {
                m.resume(d);
            }
            self.donor.making = Some(m);
        }
        self.donor.draft.take_if(|d| d.song != self.desk.songs);
        if let Some(saved) = self.dialogs.pack_went.take() {
            self.donor.placing = false;
            self.donor.making.take_if(|_| saved);
        }
        if std::mem::take(&mut self.desk.wants_pack) {
            self.dialogs.open_pack(&self.desk, ui.waker());
        }
        // It waits for its turn: one dialog would put away the other.
        if self.donor.shown.is_none()
            && self.donor.making.is_none()
            && !ui.modal_open()
            && let Some(path) = self.desk.arrived.pop_front()
        {
            self.donor.shown = self.look_into(path);
        }
        self.make(ui);
        self.show_card(ui);
    }

    fn look_into(&mut self, path: PathBuf) -> Option<Shown> {
        let o = match Opened::at(&path) {
            Ok(o) => o,
            Err(e) => {
                self.desk.complain(format!("Can't open {}: {e}", title_of(&path)));
                return None;
            }
        };
        if innards_song::file::is_newer(&o.made_with) {
            self.desk.notice(format!("A newer innards ({}) made this pack. Something in it may not work here until you update", o.made_with));
        }
        self.desk.packs.look(&self.desk.library);
        let kept = self.desk.packs.at(&path).is_some();
        let replaces = !kept && self.desk.packs.earlier(&o.card).is_some();
        Some(Shown { size: o.size(), card: o.card, organs: o.organs, sounds: o.sounds, path, kept, replaces, leaving: false })
    }

    // ---- making one ---------------------------------------------------------------------

    fn make(&mut self, ui: &mut Ui) {
        // While it isn't shown itself, any dialog is another one.
        self.donor.under &= ui.modal_open();
        let mut open = self.donor.making.is_some() && !self.donor.placing && !self.donor.under;
        let shown = open;
        let w = ui.window().w;
        let size = if w < WIDE + 80.0 { vec2(420.0, 860.0) } else { vec2(780.0, 560.0) };
        let making = &mut self.donor.making;
        let done = ui.modal("Make a pack", size, &mut open, |ui, r| making.as_mut().map(|m| making_dialog(ui, m, r)));
        let (save, cancel) = done.flatten().unwrap_or_default();
        if let Some(m) = making.as_ref().filter(|_| save) {
            packs::sign_as(&self.desk.library, &m.card.maker);
            let pack = m.pack(&self.desk.library);
            self.dialogs.save_pack(&self.desk, ui.waker(), pack);
            // It is kept until it is written.
            self.donor.placing = true;
            ui.request_redraw();
        } else if cancel {
            *making = None;
        } else if shown && !open {
            if ui.modal_open() {
                self.donor.under = true;
            } else {
                self.donor.draft = making.take();
            }
        }
    }

    // ---- looking at one -----------------------------------------------------------------

    fn show_card(&mut self, ui: &mut Ui) {
        let mut open = self.donor.shown.is_some();
        let Some(mut s) = self.donor.shown.take() else {
            ui.modal("A pack", vec2(0.0, 0.0), &mut open, |_, _| ());
            return;
        };
        let song = self.desk.has_song();
        let act = ui.modal("A pack", vec2(520.0, 540.0), &mut open, |ui, r| card_dialog(ui, &mut s, r, song)).flatten();
        let Some(act) = act else {
            self.donor.shown = open.then_some(s);
            return;
        };
        ui.request_redraw();
        match act {
            Do::Away => {}
            Do::Add => {
                self.desk.put_organ(&s.path, 0, Room::Free);
                // From the start page there is nothing to see of it.
                if self.desk.depth().len() < 2 {
                    self.desk.go([]);
                }
            }
            Do::Keep => match self.desk.packs.keep(&self.desk.library, &s.path) {
                Ok(_) => {
                    if song {
                        self.browser_open = true;
                        self.views.browser.show_packs();
                        self.desk.notice(format!("Kept {}. It is in the browser, under Packs", packs::whose(&s.card)));
                    } else {
                        self.desk.notice(format!("Kept {}. Every song has it in the browser, under Packs", packs::whose(&s.card)));
                    }
                }
                Err(e) => self.desk.complain(format!("Can't keep it: {e}")),
            },
            Do::Remove => match self.desk.packs.remove(&self.desk.library, &s.path) {
                Ok(()) => self.desk.notice(format!("{} is gone. Songs that use it keep what they have", packs::whose(&s.card))),
                Err(e) => self.desk.complain(format!("Can't remove it: {e}")),
            },
        }
        if innards_host::WEB && !s.kept {
            let _ = fs::remove_file(&s.path);
        }
    }

    pub(super) fn is_pack(path: &Path) -> bool {
        pack::is_pack(path)
    }
}

/// Whether to save it, and whether to leave.
fn making_dialog(ui: &mut Ui, m: &mut Making, mut r: Rect) -> (bool, bool) {
    let small = theme::small().color(theme::BONE_DIM);
    let mut buttons = r.take_bottom(30.0);
    r.take_bottom(14.0);
    let wide = r.w >= WIDE;
    let (mut left, mut right) = if wide {
        let left = r.take_left((r.w - 24.0) * 0.46);
        r.take_left(24.0);
        (left, r)
    } else {
        let top = r.take_top(420.0);
        (top, r)
    };

    let field = |ui: &mut Ui, r: &mut Rect, what: &str, hint: &str, text: &mut String| {
        let mut row = r.take_top(28.0);
        ui.p.text_in(row.take_left(52.0), Align::Left, what, &small);
        ui.name(&format!("pack {}", what.to_lowercase()), row);
        TextField::new(("pack", what)).placeholder(hint).show(ui, row, text);
        r.take_top(8.0);
    };
    field(ui, &mut left, "Name", "What is it called?", &mut m.card.name);
    field(ui, &mut left, "By", "Your name, or none", &mut m.card.maker);
    ui.name("pack words", Rect { h: 64.0, ..left });
    TextArea::new("pack words").placeholder("What is it good for? What should people try first?").show(ui, left.take_top(64.0), &mut m.card.words);
    left.take_top(8.0);
    HuePicker::new("pack colour").show(ui, left.take_top(22.0), &mut m.card.hue);
    left.take_top(12.0);

    terms(ui, m, left);

    let mut head = right.take_top(28.0);
    Switch::new("With their effects").tip("Instruments bring the effects behind them on their tracks.").show(ui, head.take_right(156.0), &mut m.effects);
    ui.p.text_in(head, Align::Left, "What goes in it", &theme::strong());
    right.take_top(6.0);
    ui.p.plate(right, theme::R_CONTROL, theme::FILM.alpha(0.6), ui.p.hair(), theme::EDGE);
    let inner = right.inset(4.0);
    if m.items.is_empty() {
        ui.p.paragraph(inner.inset(8.0), Align::Left, "This song has no instruments, effects or sounds of its own yet.", &small);
    }
    let height = ROW * m.items.len() as f32;
    ScrollArea::new("pack items").show(ui, inner, |ui, at| {
        for (i, item) in m.items.iter_mut().enumerate() {
            tick(ui, Rect { y: at.y + ROW * i as f32, h: ROW, ..at }, i, item);
        }
        vec2(at.w, height)
    });

    let on = m.items.iter().filter(|i| i.on);
    let (sounds, organs): (Vec<&Item>, Vec<&Item>) = on.partition(|i| matches!(i.what, What::Sound(_)));
    let leaves = m.leaves();
    // Who wants to be named needs a name.
    let nameless = m.card.maker.trim().is_empty() && (leaves == Leaves::Alike || leaves == Leaves::All && m.card.alike && !m.card.donor);
    let empty = sounds.is_empty() && organs.is_empty();
    let ok = !(empty || nameless || m.card.name.trim().is_empty());
    let save = Button::new("Save it…").primary().enabled(ok).show(ui, buttons.take_right(96.0)).clicked;
    buttons.take_right(8.0);
    let cancel = Button::new("Cancel").show(ui, buttons.take_right(88.0)).clicked;
    let single = organs.len() == 1 && sounds.is_empty();
    let text = match (organs.len() + sounds.len(), single) {
        (0, _) => "Nothing is ticked yet.".to_string(),
        _ if nameless => "Say who made it, to be named.".to_string(),
        (_, true) => format!("One organ: {}.{}", packs::file_name(&m.card.name), pack::ORGAN),
        (n, _) => format!("{n} things: {}.{}", packs::file_name(&m.card.name), pack::TRANSPLANT),
    };
    let text = ui.p.ellipsize(&text, &small, buttons.w - 8.0);
    ui.p.text_in(buttons, Align::Left, &text, &small);
    (save, cancel)
}

/// What others may do with it: two ways that everybody knows, or the maker's
/// own words.
fn terms(ui: &mut Ui, m: &mut Making, mut r: Rect) {
    let small = theme::small().color(theme::BONE_DIM);
    let hue = theme::hue(m.card.hue);
    let leaves = m.leaves();
    let mut donor = m.card.donor && leaves == Leaves::All;
    let mut alike = leaves == Leaves::Alike || m.card.alike && !donor && leaves == Leaves::All;
    let was = (donor, alike);
    let rows = [r.take_top(26.0), r.take_top(26.0)];
    ui.disabled(leaves != Leaves::All, |ui| {
        Switch::new("I'm an organ donor.").show(ui, rows[0], &mut donor);
        Switch::new("Free, if they name me and share alike.").show(ui, rows[1], &mut alike);
    });
    if (donor, alike) != was {
        // One or the other.
        (m.card.donor, m.card.alike) = (donor && !was.0, alike && !was.1);
        ui.request_redraw();
    }
    r.take_top(6.0);
    let lawyers = |ui: &mut Ui, r: &mut Rect, licence: &str| {
        let mut row = r.take_top(18.0);
        ui.p.icon(Icon::Organ, vec2(row.x + 8.0, row.center().y), 15.0, hue.bright);
        row.take_left(24.0);
        ui.p.text_in(row, Align::Left, &format!("In the words of lawyers: {}", licence.split(" (").next().unwrap_or(licence)), &small);
        r.take_top(6.0);
    };
    if was.0 {
        let text = "Everybody may use it, change it and pass it on, also in music they sell, and nobody has to ask you or name you. \
                    You can't take that back later. Only give away what you made yourself.";
        let h = ui.p.paragraph(r, Align::Left, text, &theme::small());
        r.take_top(h + 8.0);
        return lawyers(ui, &mut r, LICENCE);
    }
    let from = || m.from().iter().map(|o| o.work.as_str()).collect::<Vec<_>>().join(" and ");
    let (text, st) = match leaves {
        Leaves::Ask => (format!("{} has a say in it. Ask before you share it, or leave it out.", from()), theme::small().color(theme::WARN)),
        Leaves::Alike => (format!("It has to be like this, because {} is in it, who will be named along with you.", from()), theme::small()),
        Leaves::All if was.1 => ("Everybody may use and change it, and their music is theirs. Who passes it on names you and does it in the same way.".into(), theme::small()),
        Leaves::All => (String::new(), theme::small()),
    };
    if !text.is_empty() {
        let h = ui.p.paragraph(r, Align::Left, &text, &st);
        r.take_top(h + 6.0);
    }
    if was.1 {
        lawyers(ui, &mut r, ALIKE_LICENCE);
    }
    let label = if was.1 { "Is it based on something of others?" } else { "What may others do with it?" };
    ui.p.text_in(r.take_top(20.0), Align::Left, label, &small);
    let r = Rect { h: 64.0f32.min(r.h), ..r };
    ui.name("pack terms", r);
    if was.1 {
        TextArea::new("pack based on").placeholder("Whose, what, where it is, and its licence").show(ui, r, &mut m.based);
    } else {
        TextArea::new("pack terms").placeholder("In your own words").show(ui, r, &mut m.card.terms);
    }
}

/// A line of the list, with a box to tick.
fn tick(ui: &mut Ui, r: Rect, i: usize, item: &mut Item) {
    let resp = ui.interact(ui.id(("item", i)), r, Sense::CLICK | Sense::TAB);
    ui.name(&format!("pack item {}", item.name), r);
    if resp.clicked || resp.focused && ui.key_pressed(Key::Space) {
        item.on = !item.on;
    }
    let hover = ui.animate_bool(resp.id.with("hover"), resp.hovered);
    ui.p.fill(r, theme::R_CONTROL, theme::BONE.alpha(0.05 * hover));
    ui.focus_ring(&resp, r, theme::R_CONTROL);
    let mut x = r.inset_xy(8.0, 0.0);
    let slot = x.take_left(16.0).centered(16.0, 16.0);
    ui.p.fill(slot, 4.0, if item.on { item.hue.base } else { theme::FILM });
    let hair = ui.p.hair();
    ui.p.stroke(slot, 4.0, hair, if item.on { item.hue.bright } else { theme::BONE_FAINT });
    if item.on {
        ui.p.icon(Icon::Check, slot.center(), 12.0, theme::FILM);
    }
    x.take_left(8.0);
    ui.p.icon(item.icon, vec2(x.x + 8.0, x.center().y), 14.0, item.hue.base);
    x.take_left(24.0);
    let st = theme::body().color(if item.on { theme::BONE } else { theme::BONE_DIM });
    let name = ui.p.ellipsize(&item.name, &st, x.w * 0.6);
    let w = ui.p.text_in(x, Align::Left, &name, &st);
    x.take_left(w + 10.0);
    let st = theme::small().color(theme::BONE_FAINT);
    let detail = ui.p.ellipsize(&item.detail, &st, x.w);
    ui.p.text_in(x, Align::Right, &detail, &st);
}

enum Do {
    Keep,
    Add,
    Remove,
    Away,
}

fn card_dialog(ui: &mut Ui, s: &mut Shown, mut r: Rect, song: bool) -> Option<Do> {
    let mut act = None;
    let mut buttons = r.take_bottom(30.0);
    r.take_bottom(14.0);
    face(ui, r.take_top(148.0), &s.card, &s.organs);
    r.take_top(12.0);
    let small = theme::small().color(theme::BONE_DIM);
    let hue = theme::hue(s.card.hue);
    let free = s.card.donor || s.card.alike;
    let text = match (s.card.donor, s.card.alike) {
        (true, _) => DONATED.to_string(),
        (_, true) => format!("{ALIKE} {ALIKE_LICENCE}"),
        _ => s.card.may().to_string(),
    };
    let lines = ui.p.wrap(&text, &theme::small(), r.w - 26.0);
    let h = (lines.len().min(4) as f32 * 17.0).max(18.0);
    let mut row = r.take_top(h);
    let icon = if free { Icon::Organ } else { Icon::Info };
    ui.p.icon(icon, vec2(row.x + 8.0, row.y + 9.0), 15.0, if free { hue.bright } else { theme::BONE_DIM });
    row.take_left(26.0);
    for l in lines.iter().take(4) {
        ui.p.text_in(row.take_top(17.0), Align::Left, l, &theme::small());
    }
    r.take_top(12.0);
    if s.replaces {
        let row = r.take_bottom(20.0);
        ui.p.text_in(row, Align::Left, "You have an earlier one of this name. This one takes its place.", &theme::small().color(theme::WARN));
    }

    // What is in it.
    ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.6), ui.p.hair(), theme::EDGE);
    let said = said(&s.card);
    let words = ui.p.wrap(&said, &small, r.w - 32.0);
    let tall = |l: &String| if l.is_empty() { 8.0 } else { 17.0 };
    let above = if said.is_empty() { 0.0 } else { words.iter().map(tall).sum::<f32>() + 10.0 };
    let height = above + ROW * (s.organs.len() + s.sounds.len()) as f32;
    ScrollArea::new("pack contents").show(ui, r.inset(6.0), |ui, at| {
        let mut x = Rect { h: height, ..at }.inset_xy(8.0, 0.0);
        for l in &words {
            let row = x.take_top(tall(l));
            ui.p.text_in(row, Align::Left, l, &small);
        }
        if above > 0.0 {
            x.take_top(10.0);
        }
        let organ = |o: &Organ| {
            let meta = o.chain.first().map(|d| &d.patch.meta);
            let kind = meta.map(|m| m.category.as_str()).filter(|c| !c.is_empty()).unwrap_or("device");
            let detail = match o.chain.len() {
                0 | 1 => kind.to_string(),
                2 => format!("{kind}, with an effect"),
                n => format!("{kind}, with {} effects", n - 1),
            };
            (o.name.clone(), detail, crate::parts::category_icon(kind), theme::hue(meta.map_or(0.0, |m| m.hue)))
        };
        let sound = |n: &String| (sample_name(n), "sound".to_string(), Icon::Waveform, theme::NEUTRAL);
        for (name, detail, icon, hue) in s.organs.iter().map(organ).chain(s.sounds.iter().map(sound)) {
            let mut row = x.take_top(ROW);
            ui.p.icon(icon, vec2(row.x + 8.0, row.center().y), 14.0, hue.base);
            row.take_left(26.0);
            let name = ui.p.ellipsize(&name, &theme::body(), row.w * 0.6);
            ui.p.text_in(row, Align::Left, &name, &theme::body());
            ui.p.text_in(row, Align::Right, &detail, &small);
        }
        vec2(at.w, height)
    });

    if s.kept {
        let done = Button::new("Done").primary().show(ui, buttons.take_right(88.0)).clicked;
        let b = Button::new(if s.leaving { "Yes, remove it" } else { "Remove it" }).id("remove pack");
        let b = if s.leaving { b } else { b.ghost() };
        if b.tip("Remove this pack from your library", "Songs that use it keep what they have.").show(ui, buttons.take_left(128.0)).clicked {
            if s.leaving { act = Some(Do::Remove) } else { s.leaving = true }
        }
        if done || ui.key_pressed(Key::Enter) {
            act = Some(Do::Away);
        }
    } else {
        let keep = Button::new("Keep it").primary().tip("Keep it in your library", "It is in the browser from then on, for all your songs.");
        let keep = keep.show(ui, buttons.take_right(88.0)).clicked;
        buttons.take_right(8.0);
        if Button::new("Not now").show(ui, buttons.take_right(88.0)).clicked {
            act = Some(Do::Away);
        }
        if song && s.organs.len() == 1 && s.sounds.is_empty() && Button::new("Only add it here").tip("Add it to this song", "Without keeping it for others.").show(ui, buttons.take_left(140.0)).clicked {
            act = Some(Do::Add);
        }
        // Last, as Enter may belong to one of the others.
        if keep || ui.key_pressed(Key::Enter) {
            act = Some(Do::Keep);
        }
    }
    let size = if s.size < 50_000 { String::new() } else { format!("{:.1} MB of sound", s.size as f32 / 1e6) };
    if buttons.w > 120.0 {
        ui.p.text_in(buttons.inset_xy(10.0, 0.0), Align::Left, &size, &small);
    }
    act
}

/// The maker's words, and who else has to be named.
fn said(c: &Card) -> String {
    let mut all = vec![c.words.clone()];
    if c.alike && !c.terms.is_empty() {
        all.push(format!("Based on: {}", c.terms));
    }
    let more = |o: &Origin| if o.words.is_empty() { String::new() } else { format!(". {}", o.words) };
    all.extend(c.credits.iter().map(|o| format!("With work from {}{}", o.work, more(o))));
    all.retain(|t| !t.is_empty());
    all.join("\n\n")
}

/// The donor card: whose it is, over the insides of what is in it.
fn face(ui: &mut Ui, r: Rect, c: &Card, organs: &[Organ]) {
    let hue = theme::hue(c.hue);
    let hair = ui.p.hair();
    ui.name("donor card", r);
    ui.p.with_clip(r, theme::R_PLATE, |p| {
        p.fill(r, theme::R_PLATE, Paint::horizontal(theme::PLATE_HI.mix(hue.dim, 0.7), theme::PLATE.mix(hue.dim, 0.25)));
    });
    // The wirings, from the right, fading under the words.
    let shown: Vec<(&Arc<Patch>, Hue)> = organs.iter().filter_map(|o| Some((&o.chain.first()?.patch, theme::hue(o.chain[0].patch.meta.hue)))).take(6).collect();
    if !shown.is_empty() {
        let half = Rect { x: r.x + r.w * 0.44, w: r.w * 0.56, ..r }.inset(12.0);
        let columns = match shown.len() {
            1 => 1,
            2..=4 => 2,
            _ => 3,
        };
        let rows = shown.len().div_ceil(columns);
        let (w, h) = (half.w / columns as f32, half.h / rows as f32);
        for (i, (p, hue)) in shown.iter().enumerate() {
            let cell = rect(half.x + w * (i % columns) as f32, half.y + h * (i / columns) as f32, w, h);
            ui.opacity(0.85, |ui| thumb::patch(ui, p, cell.inset(4.0), *hue));
        }
    }
    let shade = Rect { w: r.w * 0.62, ..r };
    ui.p.fill(shade, theme::R_PLATE, Paint::horizontal(theme::PLATE.mix(hue.dim, 0.5), theme::PLATE.mix(hue.dim, 0.5).alpha(0.0)));
    ui.p.stroke(r, theme::R_PLATE, hair.max(1.0), hue.dim);
    let mut x = r.inset(16.0);
    let foot = x.take_bottom(20.0);
    x.w *= 0.6;
    let big = theme::title().size(24.0);
    for l in ui.p.wrap(&c.name, &big, x.w).iter().take(2) {
        let l = ui.p.ellipsize(l, &big, x.w);
        ui.p.text_in(x.take_top(29.0), Align::Left, &l, &big);
    }
    if !c.maker.is_empty() {
        x.take_top(4.0);
        let by = ui.p.ellipsize(&format!("by {}", c.maker), &theme::body(), x.w);
        ui.p.text_in(x.take_top(20.0), Align::Left, &by, &theme::body().color(theme::BONE_DIM));
    }
    if c.donor || c.alike {
        let text = if c.donor { "I'm an organ donor." } else { "Share alike" };
        ui.p.with_glow(0.5, |p| p.icon(Icon::Organ, vec2(foot.x + 9.0, foot.center().y), 18.0, hue.bright));
        ui.p.text_in(foot.translate(vec2(26.0, 0.0)), Align::Left, text, &theme::strong().color(hue.bright));
    }
}
