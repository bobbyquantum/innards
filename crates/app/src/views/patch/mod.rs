//! The wiring of a device: boxes and living cables on an endless canvas, at
//! every depth.

mod actions;
mod canvas;
mod edits;
mod finder;
mod inspector;
mod probes;
mod problems;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use innards_engine::{Edge, NodeId, NodeKind, Patch, Port, Prim, Signal, level_key, node_key, patch_at};
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::{Button, Canvas, breadcrumbs};
use innards_ui::{Command, Icon, Key, Rect, Ui, Vec2, rect, vec2};

use crate::desk::{Desk, Place};
use crate::parts::nodeface::Scene;
use crate::parts::{self, place_hue};

use actions::Do;
use finder::Finder;
use probes::Probes;

type Address = (u64, Vec<NodeId>);

#[derive(Default)]
pub struct PatchView {
    levels: HashMap<Address, Level>,
    active: Option<Address>,
    probes: Probes,
    finder: Finder,
    inspector: inspector::Inspector,
    /// Outlines of samples, by name.
    samples: HashMap<String, Vec<f32>>,
}

/// What is remembered about one open patch.
#[derive(Default)]
struct Level {
    canvas: Canvas,
    /// The device's patch that `scene` was made from.
    root: Option<Arc<Patch>>,
    scene: Scene,
    /// Places of nodes that have none in the patch. Never saved by looking.
    auto: HashMap<NodeId, [f32; 2]>,
    sel: HashSet<NodeId>,
    /// The selected cable, by the input it goes into.
    cable: Option<Port>,
    gesture: Gesture,
    rename: Option<(NodeId, String)>,
    /// Nodes still on their way to a new place: how far they have to go.
    glide: HashMap<NodeId, Vec2>,
    /// Where the pointer was last, for pasting and adding.
    pointer: Vec2,
    /// Size of the view at the last frame.
    seen: Vec2,
    /// Selected as soon as it exists.
    expect: Option<HashSet<NodeId>>,
}

#[derive(Clone, Debug, Default)]
enum Gesture {
    #[default]
    None,
    /// Nodes in hand. `on` is the cable they'd be dropped on.
    Move { delta: Vec2, copy: bool, on: Option<Edge> },
    Wire(Loose),
    Marquee { from: Vec2, to: Vec2, before: HashSet<NodeId> },
}

/// A cable with one end in hand.
#[derive(Clone, Debug)]
struct Loose {
    /// The end that stays plugged in.
    fixed: Port,
    /// `fixed` is an output.
    out: bool,
    /// It was pulled out of here.
    was: Option<Edge>,
    at: Vec2,
    /// The socket it would snap into.
    target: Option<Port>,
}

/// The patch being shown.
struct Here<'a> {
    device: u64,
    path: &'a [NodeId],
    level: u64,
    root: Arc<Patch>,
    hue: Hue,
}

impl Here<'_> {
    fn patch(&self) -> &Patch {
        patch_at(&self.root, self.path).unwrap_or(&self.root)
    }
    fn key(&self, id: NodeId) -> u64 {
        node_key(self.level, id)
    }
    fn tap(&self, p: Port) -> probes::Key {
        (self.key(p.node), p.port)
    }
    /// What the engine does with a signal; `None` before it knows.
    fn signal(&self, desk: &Desk, p: Port) -> Option<innards_engine::Tap> {
        desk.studio.device(self.device)?.info().signals.get(&self.tap(p)).copied()
    }
    fn knob(&self, desk: &Desk, name: &str, default: f32) -> f32 {
        desk.p.device(self.device).and_then(|d| d.1.params.get(name).copied()).unwrap_or(default)
    }
    /// Change this patch as one undo step.
    fn edit<R>(&self, desk: &mut Desk, l: &Level, name: &str, f: impl FnOnce(&mut Patch) -> R) -> Option<R> {
        let places = l.scene.places();
        desk.rewire(name, self.device, self.path, |p| {
            edits::settle(p, &places);
            let r = f(p);
            edits::sweep(p);
            r
        })
    }
}

impl PatchView {
    /// The view that has the focus holds a cable, a selection or such.
    pub fn wants_escape(&self) -> bool {
        self.active.as_ref().and_then(|a| self.levels.get(a)).is_some_and(|l| {
            !matches!(l.gesture, Gesture::None) || !l.sel.is_empty() || l.cable.is_some() || l.rename.is_some()
        })
    }

    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, device: u64, path: &[NodeId]) {
        let Some(d) = desk.p.device(device) else { return };
        let root = d.1.patch.clone();
        if patch_at(&root, path).is_none() {
            return;
        }
        let place = Place::Patch { device, path: path.to_vec() };
        let here = Here { device, path, level: level_key(path), hue: place_hue(desk, &place), root };
        let address = (device, path.to_vec());
        let mut l = self.levels.remove(&address).unwrap_or_default();
        self.probes.update(ui.time(), device, desk.studio.device_mut(device));
        // Signals move all the time.
        ui.request_redraw();
        l.refresh(ui, &here);

        // The view on top is drawn last during a dive.
        let current = *desk.place() == place;
        if current {
            self.active = Some(address.clone());
        }
        ui.scope(&address, |ui| {
            let mut stage = r;
            let side = self.inspector.width(ui);
            let panel = stage.take_right(side);
            let mut todo: Vec<Do> = Vec::new();
            self.canvas(ui, desk, stage, &here, &mut l, &mut todo);
            todo.extend(self.drop_wire(ui, &mut l));
            self.chrome(ui, desk, stage, &here, &mut l, &mut todo);
            if side > 1.0 {
                self.inspect(ui, desk, panel, &here, &mut l, &mut todo);
            }
            if current {
                self.commands(ui, desk, &here, &mut l, &mut todo);
            }
            for d in todo {
                self.run(ui, desk, stage, &here, &mut l, d);
            }
            // After the rest, so that it's there in the frame that opens it.
            self.find(ui, desk, &here, &mut l);
        });
        self.levels.insert(address, l);
        if self.levels.len() > 64 {
            // Patches of projects long closed.
            self.levels.retain(|a, _| desk.p.device(a.0).is_some());
        }
    }

    /// Everything around the canvas: the way here, tools, the map.
    fn chrome(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, here: &Here, l: &mut Level, todo: &mut Vec<Do>) {
        let device = desk.p.device(here.device).map_or(String::new(), |d| d.1.name.clone());
        let mut names = vec![device];
        for i in 0..here.path.len() {
            let n = patch_at(&here.root, &here.path[..i]).and_then(|p| p.node(here.path[i]));
            names.push(n.map_or(String::new(), |n| n.label.clone()));
        }
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        if names.len() > 1 {
            let bar = rect(r.x + 12.0, r.y + 10.0, (r.w - 260.0).max(100.0), 26.0);
            if let Some(i) = breadcrumbs(ui, bar, &names) {
                let to = Place::Patch { device: here.device, path: here.path[..i].to_vec() };
                match desk.depth().iter().position(|p| *p == to) {
                    Some(n) => desk.surface_to(n),
                    None => desk.go([to]),
                }
            }
        }

        let tools = rect(r.right() - 12.0 - 5.0 * 32.0, r.y + 10.0, 5.0 * 32.0, 28.0);
        ui.p.plate(tools.inset(-3.0), 6.0, theme::FILM.alpha(0.82), ui.p.hair(), theme::EDGE);
        let on = self.inspector.open;
        let all: [(Icon, &str, &str, &str, Do); 5] = [
            (Icon::Plus, "Add", "Oscillators, filters, maths, circuits, whole devices. Or double-click the canvas.", "a", Do::Add),
            (Icon::Magnet, "Tidy", "Arrange everything from left to right.", "t", Do::Tidy),
            (Icon::Fit, "Fit", "Show the whole patch, or what is selected.", "z", Do::Fit),
            (Icon::Layers, "Group", "Put the selection into a patch of its own.", "cmd+g", Do::Group),
            (Icon::Info, "Inspector", "Everything about the selection.", "i", Do::Inspector),
        ];
        for (i, (icon, name, text, key, d)) in all.into_iter().enumerate() {
            let q = tools.col(i, 5, 4.0);
            let lit = i == 4 && on;
            let b = Button::icon(icon).ghost().on(lit).enabled(i != 3 || !l.sel.is_empty());
            if b.tip_key(name, text, key).show(ui, q).clicked {
                todo.push(d);
            }
        }
        if let Some(to) = desk.listening().filter(|t| t.device == here.device).cloned() {
            let name = patch_at(&here.root, &to.path).map_or(String::new(), |p| {
                let label = p.node(to.port.node).map_or(String::new(), parts::nodeface::name_of);
                let many = p.node(to.port.node).is_some_and(|n| n.kind.num_outputs() > 1);
                if many { format!("{label} › {}", p.output_name(to.port)) } else { label }
            });
            let text = format!("Listening to {name}");
            let w = ui.p.text_width(&text, &theme::strong()) + 74.0;
            let q = rect(r.center().x - w * 0.5, r.y + 9.0, w, 30.0);
            ui.p.plate(q, 15.0, theme::FILM.alpha(0.95), 1.0, theme::DYE);
            ui.p.icon(Icon::Headphones, vec2(q.x + 18.0, q.center().y), 14.0, theme::DYE);
            ui.p.text_in(rect(q.x + 34.0, q.y, q.w, q.h), innards_ui::Align::Left, &text, &theme::strong());
            let x = rect(q.right() - 30.0, q.y + 3.0, 24.0, 24.0);
            if Button::icon(Icon::Close).ghost().tip("Stop listening", "Back to the device's own output.").show(ui, x).clicked {
                todo.push(Do::StopListening);
            }
        }
        if here.patch().nodes.iter().all(|n| here.patch().is_boundary(n.id)) {
            let line = |y: f32| rect(r.x, r.center().y + y, r.w, 20.0);
            ui.p.text_in(line(-22.0), innards_ui::Align::Center, "Nothing in here yet", &theme::strong());
            ui.p.text_in(line(2.0), innards_ui::Align::Center, "Double-click to add a part, then drag from socket to socket.", &theme::body().color(theme::BONE_DIM));
        }
        self.map(ui, r, here, l);
        self.problem_bar(ui, desk, r, here, todo);
    }

    /// A small map of the whole patch while only part of it is visible.
    fn map(&mut self, ui: &mut Ui, r: Rect, here: &Here, l: &mut Level) {
        let world = l.scene.bounds().inset(-30.0);
        let seen = Rect::from_points(l.canvas.to_world(r, r.min()), l.canvas.to_world(r, r.max()));
        let all = seen.intersect(world);
        let hidden = all.w < world.w * 0.92 || all.h < world.h * 0.92;
        let id = ui.id("map");
        let show = ui.animate_bool(id.with("shown"), hidden && r.w > 520.0 && r.h > 320.0);
        if show < 0.02 {
            return;
        }
        let k = (170.0 / world.w).min(110.0 / world.h);
        let size = vec2(world.w * k, world.h * k);
        let q = rect(r.right() - size.x - 14.0, r.bottom() - size.y - 14.0, size.x, size.y);
        ui.opacity(show, |ui| {
            ui.p.plate(q.inset(-4.0), 6.0, theme::FILM.alpha(0.86), ui.p.hair(), theme::EDGE);
            let to = |p: Vec2| q.min() + (p - world.min()) * k;
            for w in &l.scene.wires {
                let (a, b) = (&l.scene.items[w.from], &l.scene.items[w.to]);
                let (a, b) = (to(a.output(w.edge.from.port)), to(b.input(w.edge.to.port)));
                ui.p.line(a, b, (0.6, here.hue.dim.alpha(0.6)));
            }
            for i in &l.scene.items {
                let b = i.rect();
                let c = if l.sel.contains(&i.id) { theme::DYE } else { here.hue.dim };
                ui.p.fill(Rect::from_points(to(b.min()), to(b.max())), 1.0, c);
            }
            let view = Rect::from_points(to(seen.min()), to(seen.max())).intersect(q.inset(-3.0));
            ui.p.stroke(view, 2.0, 1.0, theme::BONE);
            let resp = ui.interact(id, q, innards_ui::Sense::CLICK | innards_ui::Sense::DRAG_NOW);
            if resp.held {
                l.canvas.center = world.min() + (resp.pointer - q.min()) / k;
            }
            ui.tooltip(&resp, || innards_ui::Tip::new("Map").text("Drag to look around."));
        });
    }

    fn commands(&mut self, ui: &mut Ui, desk: &mut Desk, here: &Here, l: &mut Level, todo: &mut Vec<Do>) {
        if !ui.any_popup_open() && ui.key_pressed(Key::Escape) && !ui.is_typing() {
            match &l.gesture {
                Gesture::None if l.sel.is_empty() => l.cable = None,
                Gesture::None => l.sel.clear(),
                _ => l.gesture = Gesture::None,
            }
        }
        let p = here.patch();
        let one = l.one();
        let node = one.and_then(|n| p.node(n));
        let some = l.sel.iter().any(|n| !p.is_boundary(*n));
        let sub = node.is_some_and(|n| matches!(n.kind, NodeKind::Sub(_)));
        let inner = node.is_some_and(|n| matches!(n.kind, NodeKind::Sub(_) | NodeKind::Prim(Prim::Circuit { .. })));
        let can_paste = matches!(desk.clipboard, crate::desk::Clipboard::Nodes(_));
        let c = |name| Command::new(name).category("Patch");
        let mut on = |ui: &mut Ui, c: Command, d: Do| {
            if ui.command(c) {
                todo.push(d);
            }
        };
        on(ui, c("Add part").shortcut("a").icon(Icon::Plus), Do::Add);
        on(ui, c("Tidy wiring").shortcut("t").icon(Icon::Magnet), Do::Tidy);
        on(ui, c("Fit patch").shortcut("z").icon(Icon::Fit), Do::Fit);
        on(ui, c("Inspector").shortcut("i").icon(Icon::Info), Do::Inspector);
        on(ui, c("Listen here").shortcut("h").icon(Icon::Headphones).enabled(one.is_some()), Do::ListenSelected);
        on(ui, c("Switch off").shortcut("m").icon(Icon::Power).enabled(some), Do::Bypass);
        on(ui, c("Rename part").shortcut("f2").icon(Icon::Pencil).enabled(node.is_some()), Do::Rename);
        on(ui, c("Swap for another").shortcut("s").icon(Icon::Link).enabled(some && one.is_some()), Do::Swap);
        on(ui, c("Look inside").shortcut("cmd+down").icon(Icon::DiveIn).enabled(inner), Do::DiveSelected);
        on(ui, c("Group into a patch").shortcut("cmd+g").icon(Icon::Layers).enabled(some), Do::Group);
        on(ui, c("Dissolve patch").shortcut("cmd+shift+g").enabled(sub), Do::Dissolve);
        if ui.is_typing() {
            return;
        }
        on(ui, c("Select all parts").shortcut("cmd+a"), Do::SelectAll);
        on(ui, c("Copy parts").shortcut("cmd+c").icon(Icon::Copy).enabled(some), Do::Copy);
        on(ui, c("Cut parts").shortcut("cmd+x").icon(Icon::Cut).enabled(some), Do::Cut_);
        on(ui, c("Paste parts").shortcut("cmd+v").icon(Icon::Paste).enabled(can_paste), Do::Paste);
        on(ui, c("Duplicate parts").shortcut("cmd+d").icon(Icon::Duplicate).enabled(some), Do::Duplicate);
        let any = !l.sel.is_empty() || l.cable.is_some();
        on(ui, c("Delete parts").shortcut("backspace").icon(Icon::Trash).enabled(any), Do::Delete);
        on(ui, c("Delete part").shortcut("delete").hidden().enabled(any), Do::Delete);
        if some {
            let step = if ui.mods().shift { 40.0 } else { 4.0 };
            for (k, d) in [("left", vec2(-1.0, 0.0)), ("right", vec2(1.0, 0.0)), ("up", vec2(0.0, -1.0)), ("down", vec2(0.0, 1.0))] {
                for k in [k.to_string(), format!("shift+{k}")] {
                    on(ui, c("Nudge").shortcut(&k).hidden().repeats(), Do::Nudge(d * step));
                }
            }
        }
    }

    fn listenable(desk: &Desk, here: &Here, p: Port) -> bool {
        here.signal(desk, p).is_some_and(|t| t.signal != Signal::Unused)
    }
}

impl Level {
    /// The only selected node.
    fn one(&self) -> Option<NodeId> {
        (self.sel.len() == 1).then(|| self.sel.iter().next().copied()).flatten()
    }

    /// Follow the patch when it has changed, and let things move.
    fn refresh(&mut self, ui: &mut Ui, here: &Here) {
        if !self.root.as_ref().is_some_and(|r| Arc::ptr_eq(r, &here.root)) {
            let p = here.patch();
            self.scene = Scene::new(p, &mut self.auto);
            self.root = Some(here.root.clone());
            if let Some(e) = self.expect.take() {
                self.sel = e;
            }
            self.sel.retain(|n| self.scene.index.contains_key(n));
            self.cable = self.cable.filter(|c| self.scene.into.contains_key(c));
            self.glide.retain(|n, _| self.scene.index.contains_key(n));
            self.rename = self.rename.take().filter(|r| self.scene.index.contains_key(&r.0));
            let known = |p: &Port| self.scene.index.contains_key(&p.node);
            if matches!(&self.gesture, Gesture::Wire(w) if !known(&w.fixed)) {
                self.gesture = Gesture::None;
            }
        }
        let k = (-ui.dt() * 13.0).exp();
        self.glide.retain(|_, d| {
            *d = *d * k;
            d.len() > 0.3
        });
    }

    /// Where a node is drawn right now, relative to its place.
    fn offset(&self, id: NodeId) -> Vec2 {
        let hand = match &self.gesture {
            Gesture::Move { delta, copy: false, .. } if self.sel.contains(&id) => *delta,
            _ => Vec2::ZERO,
        };
        hand + self.glide.get(&id).copied().unwrap_or(Vec2::ZERO)
    }
    fn input(&self, w: Port) -> Option<Vec2> {
        self.scene.get(w.node).map(|i| i.input(w.port) + self.offset(w.node))
    }
    fn output(&self, w: Port) -> Option<Vec2> {
        self.scene.get(w.node).map(|i| i.output(w.port) + self.offset(w.node))
    }
}

/// Go into a sub-patch or circuit from its picture.
fn enter(ui: &Ui, desk: &mut Desk, here: &Here, id: NodeId, r: Rect) {
    let mut path = here.path.to_vec();
    let to = match here.patch().node(id).map(|n| &n.kind) {
        Some(NodeKind::Sub(_)) => {
            path.push(id);
            Place::Patch { device: here.device, path }
        }
        Some(NodeKind::Prim(Prim::Circuit { .. })) => Place::Circuit { device: here.device, path, node: id },
        _ => return,
    };
    parts::dive(ui, desk, to, r);
}
