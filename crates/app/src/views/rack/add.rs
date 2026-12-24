//! The list behind every "+": all devices and presets, by typing.

use std::path::PathBuf;
use std::sync::Arc;

use innards_devices::{Preset, blocks};
use innards_engine::Patch;
use innards_ui::theme;
use innards_ui::widgets::*;
use innards_ui::{Align, Icon, Id, Key, Placement, Rect, Ui, vec2};

use super::chain::{self, Spot};
use crate::desk::{Desk, Place, Room};
use crate::library::Saved;
use crate::parts::{category_icon, synonyms};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Purpose {
    Add { track: u64, spot: Spot },
    Replace { device: u64 },
}

#[derive(Default)]
pub struct Adder {
    purpose: Option<Purpose>,
    /// Of the popup. It is opened from deep inside a view and shown at the
    /// end of it, so it can't be derived from where we are.
    id: Option<Id>,
    query: String,
    row: usize,
    stock: Vec<Stock>,
    /// The user's own, and which of them are instruments.
    saved: Vec<(Saved, bool)>,
    /// Out of packs.
    given: Vec<Given>,
}

struct Given {
    pack: PathBuf,
    i: usize,
    name: String,
    from: String,
    instrument: bool,
}

struct Stock {
    id: &'static str,
    patch: Arc<Patch>,
    presets: Vec<Preset>,
}

#[derive(Clone)]
enum Line {
    Heading(String),
    Device(usize),
    Preset(usize, usize),
    Own(usize),
    Given(usize),
    /// Nothing yet: straight into its wiring.
    Scratch,
}

const SCRATCH: &str = "Empty, to wire yourself";

impl Adder {
    fn field(id: Id) -> TextField<'static> {
        TextField::with_id(id.with("search")).icon(Icon::Search).keep_focus()
    }

    pub fn open(&mut self, ui: &mut Ui, desk: &mut Desk, purpose: Purpose, anchor: Rect) {
        if self.stock.is_empty() {
            let stock = |d: &innards_devices::DeviceDef| Some(Stock { id: d.id, patch: innards_devices::patch(d.id)?, presets: (d.presets)() });
            self.stock = innards_devices::devices().filter_map(stock).collect();
        }
        let sort = |s: Saved| {
            let p = desk.library.load_device(&s).ok()?;
            Some((s, p.inputs.is_empty()))
        };
        self.saved = desk.library.devices().into_iter().filter_map(sort).collect();
        self.given.clear();
        // To replace something, one device has to do: see the browser.
        if matches!(purpose, Purpose::Add { .. }) {
            desk.packs.look(&desk.library);
            for k in desk.packs.all() {
                let given = |(i, o): (usize, &innards_song::pack::Organ)| Given {
                    pack: k.path.clone(),
                    i,
                    name: o.name.clone(),
                    from: k.card.name.clone(),
                    instrument: o.is_instrument(),
                };
                self.given.extend(k.organs.iter().enumerate().map(given));
            }
        }
        self.purpose = Some(purpose);
        self.query.clear();
        self.row = 0;
        let id = ui.id("add device");
        self.id = Some(id);
        ui.open_popup(id, anchor);
        ui.set_focus(Self::field(id).id(ui));
    }

    fn lines(&self, instruments: bool) -> Vec<Line> {
        let fits = |s: &Stock| s.patch.inputs.is_empty() == instruments;
        let mut out = Vec::new();
        if self.query.is_empty() {
            out.push(Line::Scratch);
            let own: Vec<_> = (0..self.saved.len()).filter(|i| self.saved[*i].1 == instruments).map(Line::Own).collect();
            if !own.is_empty() {
                out.push(Line::Heading("my own".into()));
                out.extend(own);
            }
            let given: Vec<_> = (0..self.given.len()).filter(|i| self.given[*i].instrument == instruments).map(Line::Given).collect();
            if !given.is_empty() {
                out.push(Line::Heading("from packs".into()));
                out.extend(given);
            }
            let mut last = "";
            for (i, s) in self.stock.iter().enumerate().filter(|s| fits(s.1)) {
                if s.patch.meta.category != last {
                    last = &s.patch.meta.category;
                    out.push(Line::Heading(last.into()));
                }
                out.push(Line::Device(i));
            }
            return out;
        }
        let mut found: Vec<(i32, Line)> = Vec::new();
        let mut look = |text: &str, bonus: i32, also: &str, line: Line| {
            let named = fuzzy(&self.query, text).map(|f| f.0);
            if let Some(score) = named.max(by_another_name(&self.query, also)) {
                found.push((score + bonus, line));
            }
        };
        // Whole devices come before presets that sound alike.
        const DEVICE: i32 = 80;
        look(SCRATCH, DEVICE, "scratch blank new init modular own build", Line::Scratch);
        for (i, (s, _)) in self.saved.iter().enumerate().filter(|s| s.1.1 == instruments) {
            look(&s.name, DEVICE, "", Line::Own(i));
        }
        for (i, g) in self.given.iter().enumerate().filter(|g| g.1.instrument == instruments) {
            look(&g.name, DEVICE, &g.from, Line::Given(i));
        }
        for (i, s) in self.stock.iter().enumerate().filter(|s| fits(s.1)) {
            look(&s.patch.name, DEVICE, &format!("{} {}", synonyms::of(s.id), s.patch.meta.category), Line::Device(i));
            for (k, p) in s.presets.iter().enumerate() {
                look(p.name, 0, "", Line::Preset(i, k));
            }
        }
        found.sort_by_key(|f| -f.0);
        out.extend(found.into_iter().take(60).map(|f| f.1));
        out
    }

    /// Call every frame.
    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk) {
        let Some(id) = self.id else { return };
        let Some(purpose) = self.purpose.filter(|_| ui.is_open(id)) else {
            self.purpose = None;
            return;
        };
        let instruments = match purpose {
            Purpose::Add { spot, .. } => spot == Spot::Instrument,
            Purpose::Replace { device } => desk.p.device(device).is_some_and(|d| d.1.patch.inputs.is_empty()),
        };
        let mut pick = None;
        ui.popup(id, vec2(320.0, 400.0), Placement::Below, |ui, r| {
            let mut r = r.inset(10.0);
            let hint = if instruments { "Search instruments" } else { "Search effects and presets" };
            let t = Self::field(id).placeholder(hint).show(ui, r.take_top(28.0), &mut self.query);
            crate::parts::space_plays(desk, &mut self.query);
            if t.changed() {
                self.row = 0;
            }
            r.take_top(8.0);
            let lines = self.lines(instruments);
            let real: Vec<usize> = (0..lines.len()).filter(|i| !matches!(lines[*i], Line::Heading(_))).collect();
            let step = ui.key_pressed(Key::Down) as i32 - ui.key_pressed(Key::Up) as i32;
            ui.consume_key(Key::Down);
            ui.consume_key(Key::Up);
            if real.is_empty() {
                let text = if instruments && self.query.is_empty() { "No instruments here yet." } else { "Nothing called that." };
                ui.p.text_in(r.take_top(32.0), Align::Left, text, &theme::small());
                return;
            }
            self.row = (self.row as i32 + step).rem_euclid(real.len() as i32) as usize;
            let current = real[self.row.min(real.len() - 1)];
            if t.submitted() {
                pick = Some(lines[current].clone());
            }
            const ROW: f32 = 26.0;
            let to = innards_ui::rect(0.0, current as f32 * ROW, 1.0, ROW);
            let area = ScrollArea::new("devices").scroll_to((step != 0).then_some(to));
            list(ui, area, r, lines.len(), ROW, |ui, i, row| {
                let line = &lines[i];
                let (name, detail, icon) = match line {
                    Line::Heading(h) => {
                        ui.p.text_in(row.inset_xy(8.0, 0.0).translate(vec2(0.0, 3.0)), Align::Left, h, &theme::engraved());
                        return;
                    }
                    Line::Device(k) => {
                        let m = &self.stock[*k].patch;
                        (m.name.clone(), if self.query.is_empty() { String::new() } else { m.meta.category.clone() }, category_icon(&m.meta.category))
                    }
                    Line::Preset(k, q) => (innards_song::proper_name(self.stock[*k].presets[*q].name), self.stock[*k].patch.name.clone(), Icon::Tag),
                    Line::Own(k) => (self.saved[*k].0.name.clone(), "my own".into(), Icon::Star),
                    Line::Given(k) => (self.given[*k].name.clone(), self.given[*k].from.clone(), Icon::Organ),
                    Line::Scratch => (SCRATCH.into(), String::new(), Icon::XRay),
                };
                let resp = ListRow::new(&name).id(("line", i)).detail(&detail).icon(icon).selected(i == current).show(ui, row).response;
                if let Line::Device(k) = line {
                    let blurb = &self.stock[*k].patch.meta.blurb;
                    ui.tooltip(&resp, || innards_ui::Tip::new(name.clone()).text(blurb.clone()));
                }
                if resp.clicked {
                    pick = Some(line.clone());
                }
            });
        });
        if let Some(line) = pick {
            self.take(desk, purpose, &line);
            ui.close_popup(id);
            self.purpose = None;
        }
    }

    fn take(&self, desk: &mut Desk, purpose: Purpose, line: &Line) {
        let (patch, preset) = match line {
            Line::Heading(_) => return,
            Line::Given(k) => {
                let (g, Purpose::Add { track, spot }) = (&self.given[*k], purpose) else { return };
                let at = if let Spot::Insert(i) = spot { i } else { 0 };
                return desk.put_organ(&g.pack, g.i, Room::At { track, at });
            }
            Line::Scratch => {
                let instrument = match purpose {
                    Purpose::Add { spot, .. } => spot == Spot::Instrument,
                    Purpose::Replace { device } => desk.p.device(device).is_some_and(|d| d.1.patch.inputs.is_empty()),
                };
                (if instrument { blocks::empty_instrument() } else { blocks::empty_effect() }, None)
            }
            Line::Device(i) => (self.stock[*i].patch.clone(), None),
            Line::Preset(i, k) => (self.stock[*i].patch.clone(), Some(&self.stock[*i].presets[*k])),
            Line::Own(i) => match desk.load_own(&self.saved[*i].0) {
                Ok(p) => (p, None),
                Err(e) => return desk.complain(format!("Can't open {}: {e}", self.saved[*i].0.name)),
            },
        };
        let open = match purpose {
            Purpose::Replace { device } => {
                crate::parts::plate::replace(desk, device, &patch, preset);
                Some(device)
            }
            Purpose::Add { track, spot } => {
                let at = match spot {
                    Spot::Insert(i) => i,
                    Spot::Instrument => 0,
                };
                let new = chain::add(desk, track, at, &patch, preset);
                if new.is_none() {
                    desk.complain("An instrument needs an instrument track.");
                }
                new
            }
        };
        if let Some(device) = open.filter(|_| matches!(line, Line::Scratch)) {
            desk.dive(Place::Patch { device, path: vec![] });
        }
    }
}
