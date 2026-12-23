//! The palette of parts: search by name, by group or by what it does.

use std::collections::BTreeMap;
use std::sync::Arc;

use innards_engine::{Edge, NodeId, NodeKind, Patch, Port, Prim};
use innards_ui::theme;
use innards_ui::widgets::{TextField, fuzzy, list, ScrollArea};
use innards_ui::{Align, Icon, Key, Placement, Rect, Sense, Ui, Vec2, rect, vec2};

use super::{Here, Level, PatchView, edits};
use crate::desk::Desk;
use crate::parts::nodeface::{capital, explain, family, mini, title};

#[derive(Clone)]
pub(super) enum Pick {
    Kind(NodeKind),
    Stock(&'static str),
}

/// What the chosen part is for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Purpose {
    #[default]
    Place,
    /// To be wired to this port; `out` if it is an output.
    Wire { fixed: Port, out: bool },
    Insert(Edge),
    Swap(NodeId),
}

struct Entry {
    name: String,
    group: &'static str,
    doc: String,
    pick: Pick,
    ins: usize,
    outs: usize,
}

#[derive(Default)]
pub(super) struct Finder {
    all: Vec<Entry>,
    query: String,
    asked: Option<String>,
    /// Rows: a heading or an entry.
    rows: Vec<Result<usize, &'static str>>,
    chosen: usize,
    purpose: Purpose,
    at: Vec2,
    level: u64,
    /// The keyboard moved the choice: keep it in view.
    follow: bool,
    /// Opened in this frame.
    fresh: bool,
}

const SIZE: Vec2 = vec2(560.0, 440.0);

/// Order of the groups when nothing is searched for.
const GROUPS: [&str; 20] = [
    "Values", "Maths", "Voice", "Song", "Oscillator", "Physical", "Sampler", "Voice synthesis", "Filter", "Dynamics", "Time", "Space", "Pitch",
    "Spectral", "Modulation", "Utility", "Used in this device", "Circuits", "Instruments", "Effects",
];

fn group_name(group: &str) -> &'static str {
    match group {
        "oscillator" => "Oscillator",
        "physical" => "Physical",
        "sampler" => "Sampler",
        "filter" => "Filter",
        "time" => "Time",
        "dynamics" => "Dynamics",
        "space" => "Space",
        "pitch" => "Pitch",
        "spectral" => "Spectral",
        "voice" => "Voice synthesis",
        "modulation" => "Modulation",
        _ => "Utility",
    }
}

/// Every sub-patch somewhere in `p`, by name.
fn subs(p: &Patch, into: &mut BTreeMap<String, Arc<Patch>>) {
    for n in &p.nodes {
        if let NodeKind::Sub(s) = &n.kind {
            into.entry(s.name.clone()).or_insert_with(|| s.clone());
            subs(s, into);
        }
    }
}

fn entries(root: &Patch, here: &Patch) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut add = |name: String, group, doc, kind: NodeKind| {
        let (ins, outs) = (kind.num_inputs(), kind.num_outputs());
        out.push(Entry { name, group, doc, pick: Pick::Kind(kind), ins, outs });
    };
    for p in Prim::palette() {
        let group = family(&p);
        let kind = NodeKind::Prim(p);
        add(title(&kind), group, explain(&kind), kind);
    }
    for d in innards_dsp::registry() {
        add(d.title.into(), group_name(d.group), d.doc.into(), NodeKind::Prim(Prim::kernel(d.kind)));
    }
    let mut inside = BTreeMap::new();
    subs(root, &mut inside);
    for (name, s) in inside {
        // A patch can't contain itself.
        if s.name != here.name {
            add(name, "Used in this device", explain(&NodeKind::Sub(s.clone())), NodeKind::Sub(s));
        }
    }
    for c in innards_circuit::stock::all() {
        let doc = c.circuit.blurb.clone();
        let kind = NodeKind::Prim(Prim::Circuit { circuit: Arc::new(c.circuit), oversample: 2 });
        add(c.title.into(), "Circuits", doc, kind);
    }
    for d in innards_devices::devices() {
        let Some(p) = innards_devices::patch(d.id) else { continue };
        out.push(Entry {
            name: p.name.clone(),
            group: if p.inputs.is_empty() { "Instruments" } else { "Effects" },
            doc: p.meta.blurb.clone(),
            pick: Pick::Stock(d.id),
            ins: p.inputs.len(),
            outs: p.outputs.len(),
        });
    }
    let rank = |g: &str| GROUPS.iter().position(|x| *x == g).unwrap_or(99);
    out.sort_by_key(|e| rank(e.group));
    out
}

impl Finder {
    pub fn open(&mut self, ui: &mut Ui, _desk: &Desk, p: &Patch, here: &Here, purpose: Purpose, l: &Level, at: Vec2) {
        self.all = entries(&here.root, p);
        self.query.clear();
        self.asked = None;
        self.purpose = purpose;
        self.at = at;
        self.level = here.level;
        self.fresh = true;
        if let Purpose::Swap(id) = purpose {
            // Kin first: the group of what is there now.
            if let Some(NodeKind::Prim(Prim::Kernel(k))) = p.node(id).map(|n| &n.kind)
                && let Some(d) = k.def()
            {
                let g = group_name(d.group);
                self.all.sort_by_key(|e| e.group != g);
                self.all.retain(|e| !matches!(&e.pick, Pick::Kind(NodeKind::Prim(Prim::Kernel(x))) if x.kind == k.kind));
            }
        }
        let anchor = l.canvas.transform(Rect::from_points(Vec2::ZERO, l.seen)).apply(at);
        let _ = anchor;
        let q = ui.pointer().unwrap_or(ui.window().center());
        let id = Self::id();
        ui.close_popup(id);
        ui.open_popup(id, rect(q.x + 6.0, q.y - 20.0, 0.0, 0.0));
        ui.set_focus(Self::field().id(ui));
    }

    pub fn id() -> innards_ui::Id {
        innards_ui::Id::new("patch finder")
    }

    fn field<'a>() -> TextField<'a> {
        TextField::with_id(Self::id().with("words")).icon(Icon::Search)
    }

    fn fits(&self, e: &Entry) -> bool {
        match self.purpose {
            Purpose::Place => true,
            Purpose::Wire { out, .. } => if out { e.ins > 0 } else { e.outs > 0 },
            Purpose::Insert(_) | Purpose::Swap(_) => e.ins > 0 && e.outs > 0 || matches!(self.purpose, Purpose::Swap(_)),
        }
    }

    fn search(&mut self) {
        if self.asked.as_ref() == Some(&self.query) {
            return;
        }
        self.asked = Some(self.query.clone());
        let mut rows = Vec::new();
        let q = self.query.trim().to_lowercase();
        if q.is_empty() {
            let mut last = "";
            for (i, e) in self.all.iter().enumerate().filter(|(_, e)| self.fits(e)) {
                if e.group != last {
                    rows.push(Err(e.group));
                    last = e.group;
                }
                rows.push(Ok(i));
            }
        } else {
            let mut hits: Vec<(f32, usize)> = Vec::new();
            for (i, e) in self.all.iter().enumerate().filter(|(_, e)| self.fits(e)) {
                let name = fuzzy(&q, &e.name).map(|s| s.0 as f32 + 100.0 + if e.name.to_lowercase().starts_with(&q) { 200.0 } else { 0.0 });
                let id = match &e.pick {
                    Pick::Kind(NodeKind::Prim(p)) if p.name() == q => Some(400.0),
                    _ => None,
                };
                let group = e.group.to_lowercase().starts_with(&q).then_some(60.0);
                let doc = e.doc.to_lowercase().contains(&q).then_some(20.0);
                if let Some(s) = [name, id, group, doc].into_iter().flatten().reduce(f32::max) {
                    hits.push((s, i));
                }
            }
            hits.sort_by(|a, b| b.0.total_cmp(&a.0));
            rows.extend(hits.into_iter().take(80).map(|h| Ok(h.1)));
        }
        self.rows = rows;
        self.chosen = self.rows.iter().position(Result::is_ok).unwrap_or(0);
    }

    fn step(&mut self, by: i32) {
        let n = self.rows.len() as i32;
        let mut i = self.chosen as i32;
        for _ in 0..n {
            i = (i + by).rem_euclid(n);
            if self.rows[i as usize].is_ok() {
                self.chosen = i as usize;
                self.follow = true;
                return;
            }
        }
    }
}

impl PatchView {
    pub(super) fn find(&mut self, ui: &mut Ui, desk: &mut Desk, here: &Here, l: &mut Level) {
        if self.finder.level != here.level || !ui.is_open(Finder::id()) {
            return;
        }
        let f = &mut self.finder;
        let mut done = None;
        for (key, by) in [(Key::Down, 1), (Key::Up, -1)] {
            if ui.take_raw_key(key) {
                f.step(by);
            }
        }
        let hue = here.hue;
        ui.popup(Finder::id(), SIZE, Placement::At, |ui, r| {
            let mut r = r.inset(12.0);
            let head = r.take_top(32.0);
            let hint = match f.purpose {
                Purpose::Place => "Find a part, or say what it should do".to_string(),
                Purpose::Wire { fixed, out } => {
                    let p = here.patch();
                    let n = p.node(fixed.node).map_or("", |n| n.label.as_str());
                    if out { format!("Where should {n} go?") } else { format!("What should feed {}?", p.input_name(fixed)) }
                }
                Purpose::Insert(_) => "What should go into this cable?".into(),
                Purpose::Swap(_) => "Swap for which part? Matching cables stay.".into(),
            };
            let resp = Finder::field().placeholder(&hint).keep_focus().show(ui, head, &mut f.query);
            if std::mem::take(&mut f.fresh) {
                // The letter that opened it isn't part of the search.
                f.query.clear();
            }
            f.search();
            if resp.submitted() {
                done = f.rows.get(f.chosen).and_then(|r| r.ok());
            }
            r.skip_top(8.0);
            let side = r.take_right(216.0);
            r.take_right(12.0);
            if f.rows.is_empty() {
                let st = theme::body().color(theme::BONE_DIM);
                ui.p.paragraph(r.inset(8.0), Align::Left, "Nothing of that name. Try what it does: warm, echo, pitch…", &st);
            }
            const ROW: f32 = 30.0;
            let area = std::mem::take(&mut f.follow).then(|| rect(0.0, f.chosen as f32 * ROW, 10.0, ROW));
            let mut pointed = None;
            let rows = &f.rows;
            let (all, chosen) = (&f.all, f.chosen);
            let time = ui.time() as f32;
            let searching = !f.query.trim().is_empty();
            list(ui, ScrollArea::new("parts").scroll_to(area), r, rows.len(), ROW, |ui, i, q| match rows[i] {
                Err(group) => {
                    ui.p.text_in(rect(q.x + 6.0, q.y + 6.0, q.w, q.h - 6.0), Align::Left, group, &theme::engraved());
                }
                Ok(k) => {
                    let e = &all[k];
                    let resp = ui.interact(ui.id(("part", k)), q, Sense::CLICK);
                    ui.name(&format!("part {}", e.name), q);
                    if resp.hovered && ui.pointer_moved() {
                        pointed = Some(i);
                    }
                    if resp.clicked {
                        done = Some(k);
                    }
                    if i == chosen {
                        ui.p.fill(q, 4.0, theme::BONE.alpha(0.08));
                        ui.p.fill(rect(q.x, q.y + 6.0, 2.0, q.h - 12.0), 1.0, theme::DYE);
                    }
                    let face = rect(q.x + 8.0, q.y + 4.0, 40.0, q.h - 8.0);
                    face_of(ui, &e.pick, face, hue, time);
                    let text = rect(face.right() + 10.0, q.y, q.right() - face.right() - 16.0, q.h);
                    let st = if i == chosen { theme::strong() } else { theme::body() };
                    ui.p.text_in(text, Align::Left, &e.name, &st);
                    if searching {
                        ui.p.text_in(text, Align::Right, &e.group.to_lowercase(), &theme::small().size(10.0).color(theme::BONE_FAINT));
                    }
                }
            });
            if let Some(i) = pointed {
                f.chosen = i;
            }
            let Some(Ok(k)) = f.rows.get(f.chosen).copied() else { return };
            let e = &f.all[k];
            let mut side = side;
            ui.p.vline(side.x - 6.0, side.y, side.bottom(), ui.p.hair(), theme::EDGE);
            let pic = side.take_top(118.0).inset_xy(4.0, 0.0);
            ui.p.plate(pic, theme::R_CONTROL, theme::FILM, ui.p.hair(), theme::EDGE);
            face_of(ui, &e.pick, pic.inset_xy(12.0, 12.0), hue, time);
            side.skip_top(12.0);
            let mut side = side.inset_xy(4.0, 0.0);
            ui.p.text_in(side.take_top(20.0), Align::Left, &e.name, &theme::title());
            side.skip_top(4.0);
            let h = ui.p.paragraph(side, Align::Left, &e.doc, &theme::small().color(theme::BONE_DIM.mix(theme::BONE, 0.3)));
            side.skip_top(h + 10.0);
            let kind = match &e.pick {
                Pick::Kind(k) => Some(k.clone()),
                Pick::Stock(id) => innards_devices::patch(id).map(NodeKind::Sub),
            };
            let Some(kind) = kind else { return };
            let ins = match &kind {
                NodeKind::Prim(p) => p.input_names(),
                NodeKind::Sub(p) => p.inputs.clone(),
                _ => vec![],
            };
            for (what, names) in [("In", ins), ("Out", edits::outputs(&kind))] {
                if names.is_empty() || side.h < 34.0 {
                    continue;
                }
                let st = theme::small().size(10.5).color(theme::BONE_DIM);
                ui.p.text_in(rect(side.x, side.y, 30.0, 14.0), Align::Left, what, &st.color(hue.base));
                let mut lines = ui.p.wrap(&names.join(", "), &st, side.w - 30.0);
                let lh = ui.p.line_height(&st);
                let fit = ((side.h - 4.0) / lh) as usize;
                if lines.len() > fit {
                    lines.truncate(fit);
                }
                for (i, line) in lines.iter().enumerate() {
                    ui.p.text_in(rect(side.x + 30.0, side.y + i as f32 * lh, side.w - 30.0, 14.0), Align::Left, line, &st);
                }
                side.skip_top(lines.len() as f32 * lh + 8.0);
            }
        });
        if let Some(k) = done {
            let pick = f.all[k].pick.clone();
            let (purpose, at) = (f.purpose, f.at);
            ui.close_popup(Finder::id());
            ui.clear_focus();
            self.place(desk, here, l, pick, purpose, at);
        }
        let _ = capital;
    }
}

fn face_of(ui: &mut Ui, pick: &Pick, r: Rect, hue: theme::Hue, time: f32) {
    match pick {
        Pick::Kind(k) => mini(ui, k, r, hue, time),
        Pick::Stock(id) => match innards_devices::patch(id) {
            Some(p) => mini(ui, &NodeKind::Sub(p), r, hue, time),
            None => ui.p.icon(Icon::Fx, r.center(), 14.0, theme::BONE_DIM),
        },
    }
}
