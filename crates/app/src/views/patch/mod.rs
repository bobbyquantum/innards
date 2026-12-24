//! The wiring of a device: boxes and living cables on an endless canvas, at
//! every depth.

mod actions;
mod canvas;
mod connect;
pub(super) mod edits;
mod finder;
mod front;
mod hints;
pub mod inside;
mod inspector;
mod probes;
pub mod problems;
mod words;
#[cfg(test)]
mod craft;
#[cfg(test)]
mod crossing;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use innards_engine::{Edge, NodeId, NodeKind, Patch, Port, Prim, Signal, level_key, node_key, patch_at};
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::{Button, Canvas, breadcrumbs};
use innards_ui::{Cable, Command, Icon, Key, Lane, Rect, Ui, Vec2, rect, vec2};

use crate::desk::{Desk, Place};
use crate::parts::nodeface::{self, Scene, Wire};
use crate::parts::{self, place_hue};

use actions::Do;
use finder::Finder;
use hints::Hint;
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
    /// Nodes where a note has just arrived, and how brightly they flash.
    struck: HashMap<NodeId, f32>,
    hints: hints::Hints,
    /// Knob settings of the device that parts were last copied from.
    copied: Option<(u64, std::collections::BTreeMap<String, f32>)>,
    /// A device that is too loud or ran away, and when that was last so.
    trouble: Option<problems::Trouble>,
    /// Where the canvas was last drawn.
    stage: Rect,
    keep: crate::parts::plate::Keep,
    /// Wants to be asked for a name, next to the tools.
    save: bool,
    /// How much further than a mouse the pointer reaches: more for fingers.
    slack: f32,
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
    /// When it was opened: its cables light up from the left.
    opened: f64,
    /// When it was last drawn.
    drawn: f64,
    /// How much there is to hear, 0..1: only then idle parts step back.
    awake: f32,
    /// Show everything as soon as the patch has changed.
    fit: bool,
    /// Other patches of the same name in this device that differ.
    unlike: usize,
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
        let Some((t, d)) = desk.p.device(self.device) else { return default };
        let set = d.params.get(name).copied().unwrap_or(default);
        if t.automation.is_empty() {
            return set;
        }
        // Drawn in the song: what it is right now.
        let lane = t.lane(&innards_song::Target::Param { device: self.device, name: name.into() });
        let spec = || d.param_specs().into_iter().find(|s| s.name == name);
        lane.and_then(|l| parts::plate::automated(l, &spec()?, desk.now(), desk.playing())).unwrap_or(set)
    }
    /// After an edit of this patch: pictures on the front go on looking at
    /// the same parts. See [`edits::follow`].
    fn follow(&self, desk: &mut Desk, moved: impl Fn(&[NodeId]) -> Option<Vec<NodeId>>) {
        if self.root.meta.sections.iter().any(|s| s.source.is_some()) {
            desk.extend(|p| {
                if let Some(d) = p.device_mut(self.device) {
                    edits::follow(&self.root, Arc::make_mut(&mut d.patch), moved);
                }
            });
        }
    }
    fn site(&self) -> connect::Site {
        connect::Site { root: self.path.is_empty(), instrument: self.root.inputs.is_empty() }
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
        self.probes.update(ui.time(), device, &mut desk.studio);
        // Signals move all the time.
        ui.request_redraw();
        if !l.find_places(&here) {
            // Next time: the dive has only just begun.
            self.levels.insert(address, l);
            return;
        }
        l.refresh(ui, &here);
        if std::mem::take(&mut l.fit) {
            l.canvas = overview(self.stage, l.scene.bounds);
        }
        let now = ui.time();
        if now - l.drawn > 0.4 || l.drawn == 0.0 {
            // Coming back up from inside is no news.
            let up = self.active.as_ref().is_some_and(|a| a.0 == device && a.1.len() > path.len() && a.1.starts_with(path));
            l.opened = if up { now - 60.0 } else { now };
        }
        l.drawn = now;

        // The view on top is drawn last during a dive.
        let current = *desk.place() == place;
        if current {
            self.active = Some(address.clone());
        }
        ui.scope(&address, |ui| {
            let mut stage = r;
            let side = self.inspector.width(ui);
            let panel = stage.take_right(side);
            self.stage = stage;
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
                match &d {
                    Do::Connect { .. } => self.hints.learned(&desk.library, Hint::Wire),
                    Do::Add | Do::AddFor(..) | Do::InsertOn(_) => self.hints.learned(&desk.library, Hint::Add),
                    _ => {}
                }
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

        if l.unlike > 0 {
            let n = l.unlike;
            let text = if n == 1 { "Change the other copy too".to_string() } else { format!("Change the {n} other copies too") };
            let q = rect(r.x + 12.0, r.y + 42.0, ui.p.text_width(&text, &theme::strong()) + 52.0, 26.0);
            let tip = format!("There are more patches called “{}” in this device. Each is its own: what you change here stays here, unless you say so.", here.patch().name);
            if Button::new(&text).with_icon(Icon::Duplicate).framed().tip("Copies", &tip).show(ui, q).clicked {
                todo.push(Do::Alike);
            }
        }

        let tools = rect(r.right() - 12.0 - 6.0 * 32.0, r.y + 10.0, 6.0 * 32.0, 28.0);
        ui.p.plate(tools.inset(-3.0), 6.0, theme::FILM.alpha(0.82), ui.p.hair(), theme::EDGE);
        let on = self.inspector.open;
        let all: [(Icon, &str, &str, &str, Do); 6] = [
            (Icon::Plus, "Add", "Oscillators, filters, maths, circuits, whole devices. Or double-click the canvas.", "a", Do::Add),
            (Icon::Magnet, "Tidy", "Arrange everything from left to right.", "t", Do::Tidy),
            (Icon::Fit, "Fit", "Show what is selected; again, or with nothing selected: the whole patch.", "z", Do::Fit),
            (Icon::Layers, "Group", "Put the selection into a patch of its own.", "cmd+g", Do::Group),
            (Icon::Save, "Save as my own device", "Keep this device for other tracks and songs.", "", Do::SaveDevice),
            (Icon::Info, "Inspector", "Everything about the selection.", "i", Do::Inspector),
        ];
        for (i, (icon, name, text, key, d)) in all.into_iter().enumerate() {
            let q = tools.col(i, 6, 4.0);
            let lit = i == 5 && on;
            let b = Button::icon(icon).ghost().on(lit).enabled(i != 3 || !l.sel.is_empty());
            if b.tip_key(name, text, key).show(ui, q).clicked {
                todo.push(d);
            }
        }
        if std::mem::take(&mut self.save)
            && let Some((_, d)) = desk.p.device(here.device)
        {
            self.keep.ask(ui, d, tools);
        }
        self.keep.show(ui, desk, here.device);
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
        let bare = here.patch().nodes.iter().all(|n| here.patch().is_boundary(n.id));
        if bare && !ui.any_popup_open() {
            // Above what there is.
            let top = l.canvas.transform(r).apply_rect(l.scene.bounds).y.min(r.center().y);
            let y0 = (top - 120.0).max(r.y + 60.0);
            let line = |y: f32| rect(r.x, y0 + 22.0 + y, r.w, 20.0);
            ui.p.text_in(line(-22.0), innards_ui::Align::Center, "Nothing in here yet", &theme::strong());
            ui.p.text_in(line(2.0), innards_ui::Align::Center, &ui.hands("Double-click to add a part, then drag from socket to socket."), &theme::body().color(theme::BONE_DIM));
            let site = here.site();
            if site.root && site.instrument && here.patch().outputs.len() == 2 {
                let b = rect(r.center().x - 105.0, y0 + 56.0, 210.0, 30.0);
                if Button::new("Start with a simple voice").primary().tip("A simple voice", "An oscillator, an envelope and an amplifier, wired and ready to play.").show(ui, b).clicked {
                    todo.push(Do::Start);
                }
            }
        }
        self.map(ui, r, here, l);
        let quiet = matches!(l.gesture, Gesture::None) && !ui.any_popup_open() && desk.studio.error(here.device).is_none();
        self.hints.show(ui, &desk.library, r, quiet);
        self.problem_bar(ui, desk, r, here, todo);
    }

    /// A small map of the whole patch while only part of it is visible.
    fn map(&mut self, ui: &mut Ui, r: Rect, here: &Here, l: &mut Level) {
        let world = l.scene.bounds.inset(-30.0);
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
                let c = l.scene.cable(w);
                let n = if c.lane.is_some() { 24 } else { 8 };
                let line: Vec<Vec2> = (0..=n).map(|i| to(c.point(i as f32 / n as f32))).collect();
                ui.p.polyline(&line, (0.6, here.hue.dim.alpha(0.6)));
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
        let deep = |k: &NodeKind| matches!(k, NodeKind::Sub(_) | NodeKind::Prim(Prim::Circuit { .. })) || parts::zones::is_sampler(k);
        let inner = node.is_some_and(|n| deep(&n.kind));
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
        on(ui, c("Save as my own device").icon(Icon::Save), Do::SaveDevice);
        on(ui, c("Inspector").shortcut("i").icon(Icon::Info), Do::Inspector);
        on(ui, c("Listen here").shortcut("h").icon(Icon::Headphones).enabled(one.is_some()), Do::ListenSelected);
        on(ui, c("Switch off").shortcut("m").icon(Icon::Power).enabled(some), Do::Bypass);
        on(ui, c("Make a knob of this input").shortcut("p").icon(Icon::Knob), Do::ExposeHere);
        on(ui, c("Rename part").shortcut("f2").icon(Icon::Pencil).enabled(node.is_some()), Do::Rename);
        on(ui, c("Swap for another").shortcut("s").icon(Icon::Link).enabled(some && one.is_some()), Do::Swap);
        on(ui, c("Look inside").shortcut("cmd+down").icon(Icon::DiveIn).enabled(inner), Do::DiveSelected);
        on(ui, c("Group into a patch").shortcut("cmd+g").icon(Icon::Layers).enabled(some), Do::Group);
        if here.root.inputs.is_empty() {
            let one = one.filter(|_| some);
            for (name, enter) in [("Move into the voice", true), ("Take out of the voice", false)] {
                on(ui, c(name).icon(if enter { Icon::Layers } else { Icon::Surface }).enabled(one.is_some()), Do::IntoVoice(one.unwrap_or(NodeId(0)), enter));
            }
        } else if desk.p.device(here.device).is_some_and(|(t, _)| t.instrument.is_some()) {
            on(ui, c("Move this effect into the voice").icon(Icon::Layers), Do::Fetch(here.device));
        }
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

    /// The first time, everything may still need a place. Returns `false`
    /// while that is being worked out.
    fn find_places(&mut self, here: &Here) -> bool {
        /// Enough for most, and still in time for this frame.
        const PATIENCE: Duration = Duration::from_millis(4);
        if self.root.is_none() && nodeface::unplaced(here.patch(), &self.auto) {
            let Some(places) = nodeface::layouts::places(here.patch(), PATIENCE) else { return false };
            self.auto = places;
        }
        true
    }

    /// Follow the patch when it has changed, and let things move.
    fn refresh(&mut self, ui: &mut Ui, here: &Here) {
        if !self.root.as_ref().is_some_and(|r| Arc::ptr_eq(r, &here.root)) {
            let p = here.patch();
            self.scene = Scene::new(p, &mut self.auto);
            self.root = Some(here.root.clone());
            self.unlike = if here.path.is_empty() { 0 } else { edits::unlike(&here.root, here.path, p) };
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

    /// Look a little to the side if `r` is not in view.
    fn reveal(&mut self, stage: Rect, r: Rect) {
        let seen = self.canvas.transform(stage).apply_rect(r);
        let area = stage.inset(24.0);
        let by = |lo: f32, hi: f32, a: f32, b: f32| if lo < a { lo - a } else { (hi - b).max(0.0).min(lo - a) };
        let d = vec2(by(seen.x, seen.right(), area.x, area.right()), by(seen.y, seen.bottom(), area.y + 34.0, area.bottom()));
        self.canvas.center += d / self.canvas.zoom;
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
    /// A cable at rest, following its ends while they move.
    fn cable(&self, w: &Wire) -> Cable<'static> {
        let c = self.scene.cable(w);
        let (a, b) = (self.offset(w.edge.from.node), self.offset(w.edge.to.node));
        let lane = c.lane.map(|l| Lane { x1: l.x1 + a.x, x2: l.x2 + b.x, y: l.y + (a.y + b.y) * 0.5 });
        Cable { from: c.from + a, to: c.to + b, lane, ..c }
    }
    /// 0..1 while what is at `x` lights up after opening.
    fn dawn(&self, x: f32, now: f64) -> f32 {
        let b = self.scene.bounds;
        let since = (now - self.opened) as f32;
        ((since - 0.12 - 0.5 * (x - b.x) / b.w.max(1.0)) / 0.36).clamp(0.0, 1.0)
    }
}

fn blank() -> Canvas {
    let mut c = Canvas::default();
    (c.min_zoom, c.max_zoom) = (0.08, 4.0);
    c
}

/// A few parts, as large as is useful.
fn close_up(stage: Rect, world: Rect) -> Canvas {
    let mut c = blank();
    c.fit(stage, world, 60.0, 1.6);
    c
}

/// The view that shows all of `world` in `stage`.
fn overview(stage: Rect, world: Rect) -> Canvas {
    let mut c = blank();
    // Room for the tools at the top.
    let margin = (stage.w.min(stage.h) * 0.045).clamp(18.0, 44.0);
    c.fit(stage, rect(world.x, world.y - 22.0, world.w, world.h + 22.0), margin, 1.25);
    c
}

impl PatchView {
    /// Go into a sub-patch or circuit from its picture. The small picture
    /// of a sub-patch lies exactly where its wiring will be, so that it
    /// grows into the real one.
    fn enter(&self, ui: &Ui, desk: &mut Desk, stage: Rect, here: &Here, l: &Level, id: NodeId) {
        let (Some(n), Some(i)) = (here.patch().node(id), l.scene.get(id)) else { return };
        let view = l.canvas.transform(stage);
        let mut path = here.path.to_vec();
        match &n.kind {
            NodeKind::Sub(s) => {
                path.push(id);
                let Some(world) = nodeface::outline_soon(s).map(|o| o.bounds) else {
                    // Not drawn up yet, so there's nothing to match.
                    return parts::dive(ui, desk, Place::Patch { device: here.device, path }, view.apply_rect(i.rect()));
                };
                let small = nodeface::glass(&n.label, &i.face, l.canvas.zoom).translate(i.at).inset_xy(8.0, 7.0);
                let k = nodeface::outline_scale(world, small);
                let inside = self.levels.get(&(here.device, path.clone())).map_or_else(|| overview(stage, world), |l| l.canvas);
                let size = stage.size() * (k / inside.zoom);
                let from = Rect::from_center(small.center() + (inside.center - world.center()) * k, size.x, size.y);
                parts::dive(ui, desk, Place::Patch { device: here.device, path }, view.apply_rect(from));
            }
            NodeKind::Prim(Prim::Circuit { .. }) => {
                parts::dive(ui, desk, Place::Circuit { device: here.device, path, node: id }, view.apply_rect(i.rect()));
            }
            k if parts::zones::is_sampler(k) => {
                parts::dive(ui, desk, Place::Zones { device: here.device, path, node: id }, view.apply_rect(i.rect()));
            }
            _ => {}
        }
    }
}
