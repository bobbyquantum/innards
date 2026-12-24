//! What the device shows on its front, as a list beside the wiring: its
//! sections with their pictures and knobs, to be named, ordered and filled.

use innards_engine::{NodeKind, Patch, Prim, Section, View};
use innards_ui::widgets::{Button, Dropdown, TextField};
use innards_ui::{Align, Cursor, Icon, Rect, Sense, Tip, Ui, rect, theme};

use super::inspector::Column;
use super::{Here, PatchView};
use crate::desk::Desk;
use crate::parts::plate::anatomy;

/// Pictures in the words of the list, the usual ones first.
const PICTURES: [(View, &str); 17] = [
    (View::Knobs, "Only knobs"),
    (View::Scope, "Wave"),
    (View::Spectrum, "Spectrum"),
    (View::Envelope, "Envelope"),
    (View::Selector, "Big choice"),
    (View::Filter, "Filter curve"),
    (View::Eq, "Equaliser"),
    (View::Reduction, "Loudness curve"),
    (View::Circuit, "Circuit"),
    (View::Steps, "Steps"),
    (View::Sample, "Recording"),
    (View::Pads, "Pads"),
    (View::Grains, "Grains"),
    (View::Space, "Room"),
    (View::Bands, "Bands"),
    (View::Pitch, "Pitch line"),
    (View::Voice, "Mouth"),
];

/// Lines of the list: a section, or a knob of the open one.
const ROW: f32 = 26.0;
const KNOB: f32 = 22.0;

/// The place of a line.
#[derive(Clone, Copy)]
struct Carried {
    section: usize,
    knob: Option<usize>,
}

/// A line on its way to another place, by the title of its section and the
/// name of its knob: the list may change meanwhile, for instance by undo.
struct InHand {
    title: String,
    knob: Option<String>,
}

impl InHand {
    fn place(&self, all: &[Section]) -> Option<Carried> {
        let section = all.iter().position(|s| s.title == self.title)?;
        let knob = match &self.knob {
            Some(k) => Some(all[section].params.iter().position(|p| p == k)?),
            None => None,
        };
        Some(Carried { section, knob })
    }
}

enum Change {
    Name(usize, String),
    Picture(usize, View),
    Source(usize, String),
    /// Take a section or knob, and put it before what is there now.
    Move(Carried, Carried),
    AddKnob(usize, String),
    Drop(Carried),
    Add,
}

/// Parts whose insides a picture can show, by their names from the outside in.
/// Only those that these names really lead to.
pub(super) fn sources(root: &Patch, view: View) -> Vec<String> {
    fn walk(root: &Patch, p: &Patch, above: &str, depth: usize, fits: &dyn Fn(&NodeKind) -> bool, out: &mut Vec<String>) {
        for n in p.nodes.iter().filter(|n| !n.label.is_empty() && !n.label.contains('/')) {
            let path = if above.is_empty() { n.label.clone() } else { format!("{above}/{}", n.label) };
            if fits(&n.kind) && !out.contains(&path) && anatomy::source(root, &path).is_some_and(|s| s.node == n.id) {
                out.push(path.clone());
            }
            if let NodeKind::Sub(inner) = &n.kind
                && depth > 0
            {
                walk(root, inner, &path, depth - 1, fits, out);
            }
        }
    }
    let kinds = anatomy::shown_by(view);
    let fits = |k: &NodeKind| match (view, k) {
        (View::Scope | View::Spectrum, NodeKind::Sub(_) | NodeKind::Prim(Prim::Kernel(_) | Prim::Circuit { .. })) => k.num_outputs() > 0,
        (View::Circuit, NodeKind::Prim(Prim::Circuit { .. })) => true,
        (_, NodeKind::Prim(Prim::Kernel(k))) => kinds.contains(&k.kind.as_str()),
        _ => false,
    };
    let mut out = Vec::new();
    walk(root, root, "", 3, &fits, &mut out);
    out
}

/// Pictures that need a part to look at; the others are drawn from the knobs.
fn looks_at_part(v: View) -> bool {
    !matches!(v, View::Knobs | View::Envelope | View::Selector)
}

/// A title no other section has: knobs find their section by it.
fn free_title(all: &[Section], i: usize, want: &str) -> String {
    let taken = |t: &str| all.iter().enumerate().any(|(k, s)| k != i && s.title == t);
    let numbered = (2..).map(|n| format!("{want} {n}"));
    std::iter::once(want.to_string()).chain(numbered).find(|t| !taken(t)).unwrap_or_default()
}

/// Do it, and say which section is open afterwards.
fn apply(p: &mut Patch, c: Change, open: Option<usize>) -> Option<usize> {
    let source = |p: &Patch, v: View| if looks_at_part(v) { sources(p, v).into_iter().next() } else { None };
    match c {
        Change::Name(i, t) => p.meta.sections[i].title = free_title(&p.meta.sections, i, &t),
        Change::Picture(i, v) => {
            let now = p.meta.sections[i].source.clone();
            let keep = now.filter(|s| looks_at_part(v) && sources(p, v).contains(s));
            p.meta.sections[i].source = keep.or_else(|| source(p, v));
            p.meta.sections[i].view = v;
        }
        Change::Source(i, s) => p.meta.sections[i].source = Some(s),
        Change::Move(from, to) => match from.knob {
            None => {
                let s = p.meta.sections.remove(from.section);
                let at = if to.section > from.section { to.section - 1 } else { to.section };
                p.meta.sections.insert(at, s);
                return open.map(|_| at);
            }
            Some(k) => {
                let name = p.meta.sections[from.section].params.remove(k);
                let into = &mut p.meta.sections[to.section].params;
                let mut at = to.knob.unwrap_or(into.len());
                if from.section == to.section && at > k {
                    at -= 1;
                }
                into.insert(at.min(into.len()), name);
            }
        },
        Change::AddKnob(i, name) => {
            for s in &mut p.meta.sections {
                s.params.retain(|n| *n != name);
            }
            p.meta.sections[i].params.push(name);
        }
        Change::Drop(Carried { section, knob: Some(k) }) => {
            p.meta.sections[section].params.remove(k);
        }
        Change::Drop(Carried { section, knob: None }) => {
            p.meta.sections.remove(section);
            return None;
        }
        Change::Add => {
            let i = p.meta.sections.len();
            let title = free_title(&p.meta.sections, i, "New section");
            p.meta.sections.push(Section { title, ..Default::default() });
            return Some(i);
        }
    }
    open
}

impl PatchView {
    /// The list, for the outermost level of a device.
    pub(super) fn front(&mut self, ui: &mut Ui, desk: &mut Desk, c: &mut Column, here: &Here) {
        c.section(ui, "Front");
        let root = here.root.clone();
        let all = &root.meta.sections;
        let open = self.inspector.front.filter(|(d, i)| *d == here.device && *i < all.len()).map(|f| f.1);
        let knobs: Vec<String> = desk.p.device(here.device).map_or(Vec::new(), |d| d.1.param_specs().into_iter().map(|s| s.name).collect());
        let mut change = None;
        let mut next = open;
        for (i, s) in all.iter().enumerate() {
            let r = c.row(ROW);
            let (clicked, gone) = self.head(ui, r, i, s, open == Some(i), &mut change);
            if clicked {
                next = if open == Some(i) { None } else { Some(i) };
            }
            if gone {
                change = Some(Change::Drop(Carried { section: i, knob: None }));
            }
            // A knob dropped on a section goes to its end, a section before it.
            self.landing(ui, r, all, Carried { section: i, knob: None }, &mut change);
            if open == Some(i) {
                fields(ui, c, here, &root, i, s, &knobs, &mut change);
                for (k, name) in s.params.iter().enumerate() {
                    let r = c.row(KNOB);
                    if knob_row(ui, r, i, k, (&s.title, name), here) {
                        change = Some(Change::Drop(Carried { section: i, knob: Some(k) }));
                    }
                    self.landing(ui, r, all, Carried { section: i, knob: Some(k) }, &mut change);
                }
                c.gap(10.0);
            }
        }
        // Behind the last one.
        let r = c.row(6.0);
        if !all.is_empty() {
            self.landing(ui, r, all, Carried { section: all.len(), knob: None }, &mut change);
        }
        let stray: Vec<&str> = knobs.iter().filter(|k| !all.iter().any(|s| s.params.contains(k))).map(String::as_str).collect();
        if !stray.is_empty() && !all.is_empty() {
            c.text(ui, &format!("In no section, so they stand under \u{201c}More\u{201d}: {}.", stray.join(", ")));
            c.gap(6.0);
        }
        if Button::new("Add a section").with_icon(Icon::Plus).framed().tip("Add a section", "A group of knobs on the front, with a picture if you like.").show(ui, c.row(26.0)).clicked {
            change = Some(Change::Add);
        }
        if let Some(what) = change {
            let name = match &what {
                Change::Name(..) => "Name section",
                Change::Picture(..) | Change::Source(..) => "Change picture",
                Change::Move(..) => "Order the front",
                Change::AddKnob(..) => "Move knob on the front",
                Change::Drop(Carried { knob: Some(_), .. }) => "Take knob out of section",
                Change::Drop(_) => "Remove section",
                Change::Add => "Add section",
            };
            next = desk.rewire(name, here.device, &[], |p| apply(p, what, open)).unwrap_or(next);
        }
        self.inspector.front = next.map(|i| (here.device, i));
    }

    /// The line of a section: whether it was clicked, and whether it goes.
    fn head(&mut self, ui: &mut Ui, r: Rect, i: usize, s: &Section, open: bool, change: &mut Option<Change>) -> (bool, bool) {
        let mut x = r.inset_xy(0.0, 1.0);
        let gone = open && {
            let q = x.take_right(24.0);
            let tip = "Its knobs stay, under \u{201c}More\u{201d}.";
            Button::icon(Icon::Trash).id(("remove section", i)).ghost().tip("Remove the section", tip).show(ui, q.centered(22.0, 22.0)).clicked
        };
        let grip = if open { x.take_left(20.0) } else { x };
        let resp = ui.interact(ui.id(("front section", i)), grip, Sense::CLICK | Sense::DRAG);
        ui.name(&format!("section {}", s.title), grip);
        let c = ui.hover_mix(&resp, theme::BONE_DIM, theme::BONE);
        if resp.hovered && !open {
            ui.p.fill(x, theme::R_CONTROL, theme::BONE.alpha(0.06));
        }
        let mark = if open { x.x - 20.0 } else { x.x };
        ui.p.icon(if open { Icon::ChevronDown } else { Icon::ChevronRight }, rect(mark, x.y, 18.0, x.h).center(), 10.0, c);
        if open {
            let id = ui.id(("section title", i));
            ui.name("section title", x);
            if let Some(t) = self.inspector.entry(id, &s.title, |t| TextField::new(("section title", i)).show(ui, x, t)).filter(|t| !t.is_empty()) {
                *change = Some(Change::Name(i, t));
            }
        } else {
            let picture = PICTURES.iter().find(|p| p.0 == s.view).map_or("", |p| p.1);
            let text = x.inset_xy(6.0, 0.0);
            let w = if s.view == View::Knobs { 0.0 } else { ui.p.text_in(text, Align::Right, picture, &theme::small().color(theme::BONE_FAINT)) };
            ui.p.text_in(rect(text.x + 14.0, text.y, text.w - 22.0 - w, text.h), Align::Left, &s.title, &theme::body().size(12.5).color(c.mix(theme::BONE, 0.5)));
        }
        if resp.drag_started {
            ui.start_drag(InHand { title: s.title.clone(), knob: None }, s.title.clone(), theme::NEUTRAL);
        }
        ui.tooltip(&resp, || Tip::new(s.title.clone()).value(s.params.join(", ")).text("Click for its name, picture and knobs. Drag to change the order."));
        (resp.clicked, gone)
    }

    /// Where something being carried would go: before this line.
    fn landing(&mut self, ui: &mut Ui, r: Rect, all: &[Section], to: Carried, change: &mut Option<Change>) {
        let drop = ui.drop_target::<InHand>(("front", to.section, to.knob), r);
        let fits = |c: &InHand| match (&c.knob, to.knob) {
            (None, None) => true,
            (Some(_), _) => r.h > 10.0,
            _ => false,
        };
        if drop.over.as_deref().is_some_and(fits) {
            let whole = drop.over.as_deref().is_some_and(|c| c.knob.is_some()) && to.knob.is_none();
            ui.p.with_glow(0.8, |p| match whole {
                true => p.stroke(r, theme::R_CONTROL, 1.0, theme::DYE),
                false => p.fill(rect(r.x, r.y - 1.0, r.w, 2.0), 1.0, theme::DYE),
            });
            ui.set_cursor(Cursor::Grabbing);
        }
        if let Some(from) = drop.dropped.as_deref().filter(|c| fits(c)).and_then(|c| c.place(all)) {
            *change = Some(Change::Move(from, to));
        }
    }
}

/// Picture, part and a way to fetch knobs, for the open section.
#[allow(clippy::too_many_arguments)]
fn fields(ui: &mut Ui, c: &mut Column, here: &Here, root: &Patch, i: usize, s: &Section, knobs: &[String], change: &mut Option<Change>) {
    let line = |ui: &mut Ui, c: &mut Column, name: &str| {
        let r = c.row(30.0);
        ui.p.text_in(rect(r.x + 20.0, r.y, 64.0, r.h), Align::Left, name, &theme::small().color(theme::BONE_DIM));
        rect(r.x + 84.0, r.y + 2.0, r.w - 84.0, 26.0)
    };
    // Only pictures that would show something.
    let offered: Vec<(View, &str)> = PICTURES
        .iter()
        .copied()
        .filter(|(v, _)| *v == s.view || !looks_at_part(*v) || !sources(root, *v).is_empty())
        .filter(|(v, _)| *v == s.view || *v != View::Envelope || s.params.len() >= 4)
        .collect();
    let names: Vec<&str> = offered.iter().map(|p| p.1).collect();
    let mut k = offered.iter().position(|p| p.0 == s.view).unwrap_or(0);
    let r = line(ui, c, "Picture");
    if Dropdown::new("Picture").id(("picture", i)).hue(here.hue).show(ui, r, &mut k, &names).edit.changed {
        *change = Some(Change::Picture(i, offered[k].0));
    }
    if looks_at_part(s.view) {
        let mut parts = sources(root, s.view);
        // The one it has may be written shorter, or found by itself.
        match &s.source {
            Some(p) if !parts.contains(p) => parts.insert(0, p.clone()),
            None => parts.insert(0, String::new()),
            _ => {}
        }
        let mut k = parts.iter().position(|p| Some(p) == s.source.as_ref()).unwrap_or(0);
        let shown: Vec<String> = parts.iter().map(|p| if p.is_empty() { "Whatever fits".into() } else { p.replace('/', " \u{203a} ") }).collect();
        let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
        let r = line(ui, c, "Looks at");
        if Dropdown::new("Looks at").id(("looks at", i)).hue(here.hue).show(ui, r, &mut k, &shown).edit.changed && !parts[k].is_empty() {
            *change = Some(Change::Source(i, parts[k].clone()));
        }
    }
    let others: Vec<&String> = knobs.iter().filter(|k| !s.params.contains(k)).collect();
    if !others.is_empty() {
        let mut names = vec!["Add a knob\u{2026}"];
        names.extend(others.iter().map(|k| k.as_str()));
        let r = line(ui, c, "Knobs");
        let mut k = 0;
        if Dropdown::new("Add a knob").id(("add a knob", i)).show(ui, r, &mut k, &names).edit.changed && k > 0 {
            *change = Some(Change::AddKnob(i, others[k - 1].clone()));
        }
    }
    if s.view == View::Envelope {
        c.text(ui, "The first four knobs are attack, decay, sustain and release.");
    }
}

/// A knob of the open section; `true` when it goes.
fn knob_row(ui: &mut Ui, r: Rect, i: usize, k: usize, (title, name): (&str, &str), here: &Here) -> bool {
    let mut x = rect(r.x + 20.0, r.y, r.w - 20.0, r.h);
    let q = x.take_right(24.0);
    let resp = ui.interact(ui.id(("front knob", i, k)), x, Sense::DRAG);
    ui.name(&format!("front knob {name}"), x);
    if resp.hovered {
        ui.set_cursor(Cursor::Grab);
        ui.p.fill(x, theme::R_CONTROL, theme::BONE.alpha(0.06));
    }
    let c = ui.hover_mix(&resp, theme::BONE_FAINT, theme::BONE);
    ui.p.icon(Icon::Grip, rect(x.x, x.y, 18.0, x.h).center(), 10.0, c);
    ui.p.text_in(rect(x.x + 20.0, x.y, x.w - 20.0, x.h), Align::Left, name, &theme::small().color(theme::BONE));
    if resp.drag_started {
        ui.start_drag(InHand { title: title.into(), knob: Some(name.into()) }, name.to_string(), here.hue);
    }
    ui.tooltip(&resp, || Tip::new(name.to_string()).text("Drag it to another place or section."));
    let tip = "It stays a knob, under \u{201c}More\u{201d}.";
    Button::icon(Icon::Close).id(("out", i, k)).ghost().tip("Take it out of the section", tip).show(ui, q.centered(20.0, 20.0)).clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_has_a_name() {
        let all = innards_devices::devices().filter_map(|d| innards_devices::patch(d.id));
        for p in all {
            for s in &p.meta.sections {
                assert!(PICTURES.iter().any(|x| x.0 == s.view), "{:?}", s.view);
            }
        }
    }

    /// Undo can take away the line that is on its way.
    #[test]
    fn what_is_in_hand_is_found_by_its_name() {
        let sec = |t: &str, p: &[&str]| Section { title: t.into(), params: p.iter().map(|s| s.to_string()).collect(), ..Default::default() };
        let hand = InHand { title: "b".into(), knob: Some("4".into()) };
        let place = |all: &[Section]| hand.place(all).map(|c| (c.section, c.knob));
        assert_eq!(place(&[sec("a", &["1"]), sec("b", &["3", "4"])]), Some((1, Some(1))));
        assert_eq!(place(&[sec("b", &["4"])]), Some((0, Some(0))));
        assert_eq!(place(&[sec("b", &["3"])]), None);
        assert_eq!(place(&[sec("a", &["4"])]), None);
    }

    #[test]
    fn moving_keeps_everything() {
        let sec = |t: &str, p: &[&str]| Section { title: t.into(), params: p.iter().map(|s| s.to_string()).collect(), ..Default::default() };
        let mut p = Patch::default();
        p.meta.sections = vec![sec("a", &["1", "2", "3"]), sec("b", &["4"]), sec("c", &[])];
        let at = |section, knob| Carried { section, knob };
        let shape = |p: &Patch| p.meta.sections.iter().map(|s| format!("{}{}", s.title, s.params.concat())).collect::<Vec<_>>().join(" ");
        assert_eq!(apply(&mut p, Change::Move(at(0, None), at(3, None)), Some(0)), Some(2));
        assert_eq!(shape(&p), "b4 c a123");
        apply(&mut p, Change::Move(at(2, Some(0)), at(2, Some(2))), None);
        assert_eq!(shape(&p), "b4 c a213");
        apply(&mut p, Change::Move(at(0, Some(0)), at(2, Some(0))), None);
        assert_eq!(shape(&p), "b c a4213");
        apply(&mut p, Change::Move(at(2, Some(3)), at(1, None)), None);
        assert_eq!(shape(&p), "b c3 a421");
        apply(&mut p, Change::Name(0, "a".into()), None);
        assert_eq!(shape(&p), "a 2 c3 a421");
    }
}
