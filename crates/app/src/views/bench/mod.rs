//! Circuit bench: the deepest level. A schematic you can take apart while
//! it plays, in slow motion.

mod edit;
mod explain;
mod gallery;
mod inspector;
mod lab;
mod node;
mod palette;
mod scope;
mod stage;
#[cfg(test)]
mod tests;
mod twin;

use std::sync::Arc;

use innards_circuit::{Circuit, PartKind};
use innards_engine::NodeId;
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::{Button, Canvas, Segmented, TextArea, TextField, splitter};
use innards_ui::{Align, Command, Cursor, Icon, Placement, Rect, Sense, Tip, Ui, rect, vec2};

use crate::desk::Desk;
use crate::parts::schematic::{self, Board, tidy::tidy};
use edit::Picked;
use inspector::{Ask, Card};
use lab::{Lab, STOP, Setup};
use node::{Put, Site, Source};
use scope::{Probe, Scope};
use stage::{Gesture, Placing, Under};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tool {
    #[default]
    Select,
    Wire,
}

/// Something a menu asks for; done after the drawing.
enum Wish {
    Rotate,
    Mirror,
    Duplicate,
    Copy,
    Cut,
    Paste,
    Delete,
    All,
    Nudge([i32; 2]),
}

/// One circuit on the bench.
struct Open {
    site: Site,
    /// As it was when the bench was opened, for "Revert".
    opened: Arc<Circuit>,
    circuit: Arc<Circuit>,
    print: u64,
    oversample: u32,
    board: Board,
    canvas: Canvas,
    refit: bool,
    fitted: bool,
    /// What feeds each input port.
    sources: Vec<Source>,
    picked: Picked,
    probes: Vec<Probe>,
    under: Option<Under>,
    /// Net to emphasise because a warning points at it.
    marked: Option<usize>,
    /// Parts the warning under the pointer is about.
    complaints: Vec<u32>,
    gesture: Option<Gesture>,
    /// Counts gestures: each is an undo step of its own.
    stroke: u64,
    /// Part whose value is being typed, the text, just begun.
    typing: Option<(u32, String, bool)>,
    lab: Lab,
}

pub struct Bench {
    open: Option<Box<Open>>,
    tool: Tool,
    placing: Option<Placing>,
    /// The part was dragged out of the drawer and let go.
    drop_now: bool,
    /// Change identical boards of the patch together.
    both: bool,
    scope: Scope,
    scope_h: f32,
    gallery: gallery::Gallery,
    clipboard: Option<Circuit>,
    wish: Option<Wish>,
    /// Name and text of the circuit while they are written.
    label: Option<(String, String)>,
}

impl Default for Bench {
    fn default() -> Self {
        Self {
            open: None,
            tool: Tool::Select,
            placing: None,
            drop_now: false,
            both: true,
            scope: Scope::default(),
            scope_h: 190.0,
            gallery: gallery::Gallery::default(),
            clipboard: None,
            wish: None,
            label: None,
        }
    }
}

const STRIP: f32 = 44.0;

impl Bench {
    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, device: u64, path: &[NodeId], node: NodeId) {
        let site = Site { device, path: path.to_vec(), node };
        let Some((circuit, oversample)) = site.circuit(desk) else { return };
        if self.open.as_ref().is_none_or(|o| o.site != site) {
            self.open = Some(Box::new(Open::new(ui, site, circuit.clone(), oversample)));
            (self.tool, self.placing) = (Tool::Select, None);
        }
        let Some(mut o) = self.open.take() else { return };
        o.follow(ui, desk, circuit, oversample);
        self.keys(ui, desk, &mut o);
        o.run(ui, desk);

        let mut r = r;
        let strip = r.take_top(STRIP);
        let limits = 120.0..=(r.h - 160.0).max(121.0);
        self.scope_h = self.scope_h.clamp(*limits.start(), *limits.end());
        let below = r.take_bottom(self.scope_h);
        let gap = r.take_bottom(1.0);
        let drawer = r.take_left(palette::WIDTH);
        self.stage(ui, desk, &mut o, r);
        self.overlays(ui, desk, &mut o, r);
        if let Some(t) = palette::show(ui, drawer, self.placing.as_ref().map(|p| &p.kind)) {
            self.take_part(&t, r.contains(ui.pointer().unwrap_or_default()));
        }
        ui.p.fill(gap, 0.0, theme::EDGE);
        splitter(ui, "scope", gap, &mut self.scope_h, limits, true);
        let Open { board, lab, probes, .. } = &mut *o;
        self.scope.show(ui, below, board, lab, probes);
        self.strip(ui, desk, &mut o, strip);
        self.choose(ui, desk, &mut o);
        self.grant(ui, desk, &mut o);
        self.open = Some(o);
    }

    /// Esc lets go of something here before it leads upwards.
    pub fn wants_escape(&self) -> bool {
        let busy = |o: &Open| o.gesture.is_some() || !o.picked.is_empty() || o.typing.is_some();
        self.placing.is_some() || self.tool == Tool::Wire || self.gallery.open || self.open.as_ref().is_some_and(|o| busy(o))
    }

    // ---- changing ----------------------------------------------------------------

    /// The circuit is now `new`: one undo step.
    fn change(&mut self, desk: &mut Desk, o: &mut Open, name: &str, new: Circuit) {
        self.write(desk, o, name, None, new, Put::Edited);
    }

    /// Another circuit goes in its place.
    fn swap(&mut self, desk: &mut Desk, o: &mut Open, name: &str, new: Circuit) {
        self.write(desk, o, name, None, new, Put::Another);
    }

    fn change_in_gesture(&mut self, desk: &mut Desk, o: &mut Open, name: &str, new: Circuit) {
        let key = crate::desk::id_of(&("bench", o.stroke, name));
        self.write(desk, o, name, Some(key), new, Put::Edited);
        // Only now is there something that Esc has to take back.
        if let Some(Gesture::Move { changed, .. } | Gesture::Slide { changed, .. } | Gesture::Value { changed, .. }) = &mut o.gesture {
            *changed = true;
        }
    }

    fn write(&mut self, desk: &mut Desk, o: &mut Open, name: &str, key: Option<u64>, new: Circuit, put: Put) {
        let new = Arc::new(new);
        let nodes = self.boards(desk, o);
        let place = |p: &mut innards_engine::Patch| nodes.iter().for_each(|n| node::replace(p, *n, &new, put));
        let Site { device, path, .. } = &o.site;
        match key {
            Some(key) => desk.rewire_drag(name, key, *device, path, place),
            None => desk.rewire(name, *device, path, place),
        };
        o.circuit = new;
        o.stale();
    }

    /// The nodes an edit goes to.
    fn boards(&self, desk: &Desk, o: &Open) -> Vec<NodeId> {
        let twins = o.site.patch(desk).filter(|_| self.both).map(|p| node::siblings(p, o.site.node));
        std::iter::once(o.site.node).chain(twins.unwrap_or_default()).collect()
    }

    /// Give a part another value or model. Steps of one `gesture` are one
    /// undo step.
    fn set_kind(&mut self, desk: &mut Desk, o: &mut Open, part: u32, kind: PartKind, gesture: bool) {
        let mut new = o.board.circuit.clone();
        let Some(p) = new.part_mut(part).filter(|p| p.kind != kind) else { return };
        let what = if p.label.is_empty() { explain::name(&kind).to_lowercase() } else { p.label.clone() };
        p.kind = kind;
        let name = format!("Change {what}");
        if gesture { self.change_in_gesture(desk, o, &name, new) } else { self.change(desk, o, &name, new) }
    }

    /// Turn a pot: the device's knob if it is wired to one, else where it
    /// rests.
    fn turn(&mut self, desk: &mut Desk, o: &mut Open, part: u32, to: f32) {
        match o.source(part).cloned() {
            Some(Source::Knob { name, min, max, .. }) => desk.turn(o.site.device, &name, to.clamp(min, max)),
            Some(Source::Signal { .. }) => {}
            _ => {
                let mut new = o.board.circuit.clone();
                let Some(label) = new.part(part).map(|p| p.label.clone()) else { return };
                // Ganged pots turn together.
                for p in new.parts.iter_mut().filter(|p| p.id == part || (!label.is_empty() && p.label == label)) {
                    if let PartKind::Pot { set, .. } | PartKind::Rheostat { set, .. } = &mut p.kind {
                        *set = to as f64;
                    }
                }
                self.change_in_gesture(desk, o, "Turn", new);
            }
        }
    }

    fn take_part(&mut self, t: &palette::Taken, on_stage: bool) {
        if t.dropped {
            self.drop_now = on_stage;
            if !on_stage {
                self.placing = None;
            }
            return;
        }
        let again = self.placing.as_ref().is_some_and(|p| p.kind == t.kind);
        self.placing = (!again).then(|| {
            // Things that usually stand upright come that way.
            let upright = matches!(t.kind, PartKind::Resistor(_) | PartKind::Capacitor(_) | PartKind::Diode(_));
            Placing { kind: t.kind.clone(), rot: upright as u8, flip: false }
        });
        self.tool = Tool::Select;
    }

    // ---- keys --------------------------------------------------------------------

    fn keys(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open) {
        let c = |name| Command::new(name).category("Circuit");
        if ui.command(c("Select tool").shortcut("v").icon(Icon::Pointer)) {
            self.tool = Tool::Select;
        }
        if ui.command(c("Draw wires").shortcut("w").icon(Icon::Pencil)) {
            (self.tool, self.placing) = (Tool::Wire, None);
        }
        if ui.command(c("Stop or run time").shortcut("x").icon(Icon::Clock)) {
            let to = if o.lab.speed == STOP { o.lab.cruise } else { STOP };
            o.lab.set_speed(to);
        }
        if ui.command(c("Fit circuit to view").shortcut("0").icon(Icon::Fit)) {
            o.refit = true;
        }
        if ui.command(c("Stock circuits…").icon(Icon::Circuit)) {
            self.gallery.open = true;
        }
        if ui.command(c("Revert circuit").icon(Icon::Undo).enabled(*o.opened != *o.circuit)) {
            let as_opened = (*o.opened).clone();
            self.swap(desk, o, "Revert circuit", as_opened);
        }
        let some = !o.picked.is_empty();
        let turnable = some || self.placing.is_some();
        let wishes = [
            ("Rotate part", "t", Icon::Rotate, turnable, Wish::Rotate),
            ("Mirror part", "m", Icon::Mirror, turnable, Wish::Mirror),
            ("Duplicate parts", "cmd+d", Icon::Duplicate, some, Wish::Duplicate),
            ("Copy parts", "cmd+c", Icon::Copy, some, Wish::Copy),
            ("Cut parts", "cmd+x", Icon::Cut, some, Wish::Cut),
            ("Paste parts", "cmd+v", Icon::Paste, self.clipboard.is_some(), Wish::Paste),
            ("Delete parts", "backspace", Icon::Trash, some, Wish::Delete),
            ("Select all parts", "cmd+a", Icon::Circuit, true, Wish::All),
        ];
        for (name, key, icon, enabled, wish) in wishes {
            if ui.command(c(name).shortcut(key).icon(icon).enabled(enabled)) {
                self.wish = Some(wish);
            }
        }
        if ui.command(c("Delete").shortcut("delete").enabled(some).hidden()) {
            self.wish = Some(Wish::Delete);
        }
        for (key, by) in [("left", [-1, 0]), ("right", [1, 0]), ("up", [0, -1]), ("down", [0, 1])] {
            if ui.command(c(key).shortcut(key).enabled(some).repeats().hidden()) {
                self.wish = Some(Wish::Nudge(by));
            }
        }
        if !ui.is_typing() && !ui.any_popup_open() && self.wants_escape_now(o) && ui.key_pressed(innards_ui::Key::Escape) {
            ui.consume_key(innards_ui::Key::Escape);
            self.escape(desk, o);
        }
    }

    fn wants_escape_now(&self, o: &Open) -> bool {
        self.placing.is_some() || self.tool == Tool::Wire || o.gesture.is_some() || !o.picked.is_empty()
    }

    /// Let go of one thing, the most recent first.
    fn escape(&mut self, desk: &mut Desk, o: &mut Open) {
        match o.gesture.take() {
            // Without a change of its own it would undo the edit before.
            Some(Gesture::Move { changed, .. } | Gesture::Slide { changed, .. } | Gesture::Value { changed, .. }) => {
                if changed {
                    desk.abort();
                }
            }
            Some(Gesture::Turn { part, start }) => {
                self.turn(desk, o, part, start);
                desk.seal();
            }
            Some(_) => {}
            None if self.placing.is_some() => self.placing = None,
            None if self.tool == Tool::Wire => self.tool = Tool::Select,
            None => o.picked = Picked::default(),
        }
    }

    /// Do what keys and menus asked for.
    fn grant(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open) {
        let Some(wish) = self.wish.take() else { return };
        if let Some(p) = &mut self.placing {
            match wish {
                Wish::Rotate => p.rot = (p.rot + 1) % 4,
                Wish::Mirror => (p.flip, p.rot) = (!p.flip, (4 - p.rot) % 4),
                _ => self.placing = None,
            }
            return;
        }
        let c = o.board.circuit.clone();
        let picked = o.picked.clone();
        match wish {
            Wish::Rotate => self.change(desk, o, "Rotate", edit::rotate(&c, &picked)),
            Wish::Mirror => self.change(desk, o, "Mirror", edit::mirror(&c, &picked)),
            Wish::Delete => self.change(desk, o, "Delete", edit::delete(&c, &picked)),
            Wish::Copy => self.clipboard = Some(edit::copy(&c, &picked)),
            Wish::Cut => {
                self.clipboard = Some(edit::copy(&c, &picked));
                self.change(desk, o, "Cut", edit::delete(&c, &picked));
            }
            Wish::Duplicate => self.add_piece(desk, o, "Duplicate", &edit::copy(&c, &picked), [2, 2]),
            Wish::Paste => {
                let Some(piece) = self.clipboard.clone() else { return };
                self.add_piece(desk, o, "Paste", &piece, [2, 2]);
                // The next one goes further on.
                if let Some(p) = &mut self.clipboard {
                    *p = edit::shift(p, &Picked::everything(p), [2, 2]);
                }
            }
            Wish::All => o.picked = Picked::everything(&c),
            Wish::Nudge(by) => {
                o.stroke += 1;
                self.change(desk, o, "Move parts", edit::shift(&c, &picked, by));
            }
        }
        ui.request_redraw();
    }

    fn add_piece(&mut self, desk: &mut Desk, o: &mut Open, name: &str, piece: &Circuit, by: [i32; 2]) {
        if piece.parts.is_empty() {
            return;
        }
        let (new, picked) = edit::paste(&o.board.circuit, piece, by);
        self.change(desk, o, name, new);
        o.picked = picked;
    }

    // ---- around the stage ----------------------------------------------------------

    fn strip(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open, r: Rect) {
        ui.p.fill(r, 0.0, theme::PLATE.alpha(0.72));
        ui.p.hline(r.x, r.right(), r.bottom(), ui.p.hair(), theme::EDGE);
        let mut left = r.inset_xy(12.0, 8.0);
        let mut right = left;
        let mut tool = self.tool as usize;
        // Phones: signs without words.
        let narrow = r.w < 560.0;
        let button = |text: &'static str, icon| if narrow { Button::icon(icon).id(text) } else { Button::new(text).with_icon(icon) };
        let tools = left.take_left(if narrow { 96.0 } else { 140.0 });
        if Segmented::new("tool").show(ui, tools, &mut tool, &[(Icon::Pointer, "Select"), (Icon::Pencil, "Wire")]).changed() {
            self.tool = if tool == 1 { Tool::Wire } else { Tool::Select };
            self.placing = None;
        }
        ui.name("tools", tools);
        left.skip_left(8.0);
        let some = !o.picked.is_empty() || self.placing.is_some();
        for (icon, name, key, wish) in [
            (Icon::Rotate, "Rotate", "t", Wish::Rotate),
            (Icon::Mirror, "Mirror", "m", Wish::Mirror),
            (Icon::Trash, "Delete", "backspace", Wish::Delete),
        ] {
            if Button::icon(icon).ghost().enabled(some).tip_key(name, "Wires follow.", key).show(ui, left.take_left(28.0)).clicked {
                self.wish = Some(wish);
            }
            left.skip_left(2.0);
        }
        left.skip_left(12.0);

        let changed = *o.opened != *o.circuit;
        let b = button("Revert", Icon::Undo).enabled(changed).tip("Revert", "Back to the circuit as it was when you opened the bench.");
        let w = b.width(ui, 28.0);
        if b.show(ui, right.take_right(w)).clicked {
            let as_opened = (*o.opened).clone();
            self.swap(desk, o, "Revert circuit", as_opened);
        }
        right.take_right(8.0);
        let b = button("Stock circuits", Icon::Circuit).tip("Stock circuits", "Put another circuit in this place, or add one beside it.");
        let w = b.width(ui, 28.0);
        if b.show(ui, right.take_right(w)).clicked {
            self.gallery.open = true;
        }
        right.take_right(8.0);
        let twins = o.site.patch(desk).map(|p| {
            let all = node::siblings(p, o.site.node).into_iter().chain([o.site.node]);
            all.filter_map(|n| p.node(n)).map(|n| n.label.clone()).collect::<Vec<_>>()
        });
        if let Some(names) = twins.filter(|t| t.len() > 1) {
            let text = if names.len() == 2 { "Edit both".to_string() } else { format!("Edit all {}", names.len()) };
            let list = names.join(", ");
            let tip = format!("Changes go to every copy of this circuit in the device: {list}. Switch off to change only this one.");
            let b = if narrow { Button::icon(Icon::Link).id("both") } else { Button::new(&text).with_icon(Icon::Link) };
            let b = b.on(self.both).tip("Identical boards", &tip);
            let w = b.width(ui, 28.0);
            if b.show(ui, right.take_right(w)).clicked {
                self.both = !self.both;
            }
            right.take_right(8.0);
        }
        let mut middle = rect(left.x, left.y, right.right() - left.x, left.h);
        if middle.w > 120.0 {
            let name = crate::parts::sentence(&o.circuit.name);
            let w = ui.p.text_width(&name, &theme::strong()) + 10.0;
            ui.p.text_in(middle.take_left(w.min(middle.w)), Align::Left, &name, &theme::strong());
            let blurb = ui.p.ellipsize(&o.circuit.blurb, &theme::small(), middle.w);
            ui.p.text_in(middle, Align::Left, &blurb, &theme::small());
            // The whole of it, for as long as one cares to read.
            let about = rect(left.x, left.y, right.right() - left.x, left.h);
            let resp = ui.interact(ui.id("about"), about, Sense::CLICK);
            ui.name("about the circuit", about);
            if resp.hovered {
                ui.set_cursor(Cursor::Pointer);
            }
            ui.tooltip(&resp, || Tip::new(&name).text(if blurb == o.circuit.blurb { "Click to change its name and what it says." } else { &o.circuit.blurb }));
            if resp.clicked {
                self.label = Some((o.circuit.name.clone(), o.circuit.blurb.clone()));
                ui.open_popup(ui.id("circuit label"), rect(left.x, left.y, w.min(180.0), left.h));
            }
            self.write_label(ui, desk, o);
        }
    }

    /// Name and text of the circuit, over the place where they stand.
    fn write_label(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open) {
        let id = ui.id("circuit label");
        let Some((name, text)) = &mut self.label else { return };
        let mut done = !ui.is_open(id);
        ui.popover(id, vec2(320.0, 188.0), Placement::Below, |ui, r| {
            let mut r = r;
            let mut head = r.take_top(28.0);
            done |= Button::icon(Icon::Close).id("close label").ghost().tip_key("Close", "", "esc").show(ui, head.take_right(26.0)).clicked;
            head.take_right(6.0);
            ui.name("circuit name", head);
            done |= TextField::new("circuit name").placeholder("Name of the circuit").show(ui, head, name).submitted();
            r.take_top(8.0);
            ui.name("circuit text", r);
            TextArea::new("circuit text").placeholder("What it is and what it does").show(ui, r, text);
        });
        if !done {
            return;
        }
        ui.close_popup(id);
        let (name, text) = (name.trim().to_string(), text.trim().to_string());
        self.label = None;
        if name.is_empty() || (name == o.circuit.name && text == o.circuit.blurb) {
            return;
        }
        let mut new = (*o.circuit).clone();
        (new.name, new.blurb) = (name, text);
        self.change(desk, o, "Rename circuit", new);
    }

    fn overlays(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open, r: Rect) {
        self.warnings(ui, desk, o, r);
        let key = rect(r.right() - 132.0, r.bottom() - 34.0, 116.0, 22.0);
        if o.lab.now.fits(&o.board) && r.w > 500.0 {
            scope::legend(ui, key, o.lab.motion.scale);
            let resp = ui.interact(ui.id("legend"), key, Sense::HOVER);
            ui.tooltip(&resp, || Tip::new("Reading the picture").text("Wires take their colour from their voltage. The dots are the current: they run faster the more of it there is."));
        }
        let hovered = match o.under {
            Some(Under::Part(i)) => Some(i),
            _ => None,
        };
        let single = o.picked.parts.first().filter(|_| o.picked.parts.len() == 1);
        let single = single.and_then(|id| o.board.circuit.parts.iter().position(|p| p.id == *id));
        let Some(part) = hovered.filter(|_| o.gesture.is_none()).or(single) else { return };
        if self.placing.is_some() || part >= o.board.circuit.parts.len() || r.w < 420.0 {
            return;
        }
        let id = o.board.circuit.parts[part].id;
        let now = (o.lab.now.fits(&o.board) && o.lab.broken.is_none()).then_some(&o.lab.now);
        let card = Card { board: &o.board, now, part, source: o.source(id), hue: o.hue(desk), fixed: single == Some(part) };
        let ask = card.show(ui, r, o.canvas.transform(r));
        match ask {
            Some(Ask::Kind(k)) => self.set_kind(desk, o, id, k, false),
            Some(Ask::Rename(name)) => {
                let mut new = o.board.circuit.clone();
                if let Some(p) = new.part_mut(id) {
                    p.label = name;
                }
                self.change(desk, o, "Rename part", new);
            }
            Some(Ask::Turn { to, done }) => {
                self.turn(desk, o, id, to);
                if done {
                    desk.seal();
                    o.stroke += 1;
                }
            }
            Some(Ask::AddKnob) => {
                let nodes = self.boards(desk, o);
                node::add_knobs(desk, &o.site, &nodes, &[id]);
            }
            None => {}
        }
    }

    /// What is wrong with the circuit, in words; pointing at one shows where.
    fn warnings(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open, r: Rect) {
        o.complaints.clear();
        let mut lines: Vec<(Icon, innards_ui::Color, String, Vec<u32>)> = Vec::new();
        if let Some(why) = &o.lab.broken {
            lines.push((Icon::Warning, theme::HOT, format!("Silent: {why}"), vec![]));
        }
        let list = o.board.nets.warnings.iter();
        lines.extend(list.map(|w| (Icon::Warning, theme::WARN, w.message.clone(), w.parts.clone())));
        for (i, p) in o.board.circuit.parts.iter().enumerate() {
            if o.lab.motion.heat.get(i).is_some_and(|h| *h > 1.0) {
                lines.push((Icon::Warning, schematic::symbols::EMBER, format!("{} gets hot: a real one would burn", p.label), vec![p.id]));
            }
        }
        let free: Vec<u32> = (o.circuit.inputs().iter().zip(&o.sources))
            .filter(|(p, s)| p.min >= 0.0 && **s == Source::Free)
            .map(|(p, _)| p.part)
            .collect();
        let more = lines.len().saturating_sub(3);
        lines.truncate(3);
        let mut at = rect(r.x + 12.0, r.bottom() - 12.0, r.w * 0.55, 0.0);
        if !free.is_empty() && o.site.path.is_empty() {
            let text = if free.len() == 1 { "Put its knob on the front".into() } else { format!("Put its {} knobs on the front", free.len()) };
            let tip = "These pots are not wired to knobs of the device yet, so they stay where you leave them here.";
            let b = Button::new(&text).with_icon(Icon::Knob).tip("Unwired pots", tip);
            let w = b.width(ui, 28.0);
            at = rect(at.x, at.y - 28.0, at.w, 0.0);
            if b.show(ui, rect(at.x, at.y, w, 28.0)).clicked {
                let nodes = self.boards(desk, o);
                node::add_knobs(desk, &o.site, &nodes, &free);
            }
            at.y -= 6.0;
        }
        if more > 0 {
            lines.push((Icon::Info, theme::BONE_DIM, format!("and {more} more"), vec![]));
        }
        for (i, (icon, color, text, parts)) in lines.into_iter().enumerate().rev() {
            let w = (ui.p.text_width(&text, &theme::body()) + 40.0).min(at.w);
            let line = rect(at.x, at.y - 26.0, w, 24.0);
            at.y = line.y;
            let resp = ui.interact(ui.id(("warning", i)), line, Sense::CLICK);
            ui.p.fill(line, theme::R_CONTROL, theme::PLATE.alpha(0.88));
            ui.p.stroke(line, theme::R_CONTROL, ui.p.hair(), color.alpha(0.5));
            let mut inner = line.inset_xy(6.0, 0.0);
            ui.p.icon(icon, inner.take_left(16.0).center(), 14.0, color);
            inner.skip_left(6.0);
            let text = ui.p.ellipsize(&text, &theme::body(), inner.w);
            ui.p.text_in(inner, Align::Left, &text, &theme::body());
            if resp.hovered {
                o.complaints = parts.clone();
            }
            if resp.clicked && !parts.is_empty() {
                o.picked = Picked { parts: parts.into_iter().collect(), wires: vec![] };
            }
        }
    }

    fn choose(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open) {
        match self.gallery.show(ui) {
            Some(gallery::Choice::Replace(s)) => {
                // Its parts get numbers that neither this circuit nor the one
                // to revert to has.
                let highest = |c: &&Circuit| c.parts.iter().map(|p| p.id).max();
                let new = [&*o.opened, &o.board.circuit].into_iter().max_by_key(highest).map(|old| tidy(&s.circuit).renumbered_after(old));
                self.swap(desk, o, &format!("Load {}", s.title), new.unwrap_or_default());
                o.picked = Picked::default();
                o.probes = o.first_probes();
                o.refit = true;
            }
            Some(gallery::Choice::Add(s)) => {
                let piece = tidy(&s.circuit);
                let floor = |c: &Circuit, f: fn(i32, i32) -> i32, start: i32| c.parts.iter().map(|p| p.at[1]).fold(start, f);
                let below = floor(&o.board.circuit, i32::max, 0) - floor(&piece, i32::min, 0) + 8;
                self.add_piece(desk, o, &format!("Add {}", s.title), &piece, [0, below]);
                o.refit = true;
            }
            None => {}
        }
    }
}

impl Open {
    fn new(ui: &mut Ui, site: Site, circuit: Arc<Circuit>, oversample: u32) -> Self {
        let board = Board::new(&circuit, &mut ui.p);
        let mut o = Self {
            site,
            opened: circuit.clone(),
            print: 0,
            circuit,
            oversample,
            board,
            canvas: Canvas::default(),
            refit: false,
            fitted: false,
            sources: vec![],
            picked: Picked::default(),
            probes: vec![],
            under: None,
            marked: None,
            complaints: vec![],
            gesture: None,
            stroke: 0,
            typing: None,
            lab: Lab::default(),
        };
        o.probes = o.first_probes();
        o
    }

    /// The input and the first output are what one wants to see first.
    fn first_probes(&self) -> Vec<Probe> {
        let c = &self.board.circuit;
        let input = c.inputs().first().filter(|p| p.min < 0.0).map(|p| p.part);
        let output = c.outputs().first().map(|o| o.0);
        let ends = input.into_iter().chain(output).enumerate();
        ends.map(|(color, part)| Probe { part, terminal: 0, color }).collect()
    }

    /// The board no longer shows the circuit.
    fn stale(&mut self) {
        self.print = 0;
    }

    /// Keep up with the project: undo and other views change it too.
    fn follow(&mut self, ui: &mut Ui, desk: &Desk, circuit: Arc<Circuit>, oversample: u32) {
        self.oversample = oversample;
        let same = Arc::ptr_eq(&circuit, &self.circuit) || *circuit == *self.circuit;
        if !same || self.print == 0 {
            self.redraw(ui, circuit);
        }
        self.picked.retain(&self.board.circuit);
        self.probes.retain(|p| p.net(&self.board).is_some());
        if let Some(p) = self.site.patch(desk) {
            let ports = self.circuit.inputs().len();
            self.sources = (0..ports).map(|i| node::source(p, self.site.node, i)).collect();
        }
    }

    fn redraw(&mut self, ui: &mut Ui, circuit: Arc<Circuit>) {
        // Whatever it is that differs: edits start from the board.
        self.board = Board::new(&circuit, &mut ui.p);
        let print = schematic::fingerprint(&circuit).max(1);
        if print != self.print {
            self.print = print;
            // Start the colour scale anew rather than let it drift there.
            self.lab.motion.scale = 0.0;
        }
        self.circuit = circuit;
    }

    fn run(&mut self, ui: &mut Ui, desk: &mut Desk) {
        let trigger = self.probes.first().and_then(|p| p.net(&self.board));
        let setup = Setup {
            site: &self.site,
            board: &self.board,
            circuit: &self.circuit,
            print: self.print,
            oversample: self.oversample,
            sources: &self.sources,
            trigger,
        };
        self.lab.update(ui, desk, &setup);
    }

    fn source(&self, part: u32) -> Option<&Source> {
        self.sources.get(node::port_of(&self.circuit, part)?)
    }

    fn hue(&self, desk: &Desk) -> Hue {
        desk.p.device(self.site.device).map_or(theme::NEUTRAL, |d| theme::hue(d.0.hue))
    }
}
