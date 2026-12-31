//! The canvas: cables, nodes, and what hands do to them.

use std::collections::HashSet;

use innards_engine::{Edge, NodeId, NodeKind, Port, Prim, Signal, level_key, node_key};
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::{Canvas, Unit, note_name, scope, scope_grid, to_db};
use innards_ui::{Align, Cable, CableKind, Cursor, Key, Rect, Response, Sense, Tip, Ui, Vec2, layer, rect, vec2};

use super::actions::Do;
use super::hints::Hint;
use super::{Gesture, Here, Level, Loose, PatchView, edits, inside, overview};
use crate::desk::{Desk, id_of};
use crate::parts::nodeface::{self, Live, Role, Shape, Style, Turned, brief, socket};

/// How near a cable end has to come to a socket to snap in, on screen.
const MAGNET: f32 = 26.0;

impl PatchView {
    pub(super) fn canvas(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, here: &Here, l: &mut Level, todo: &mut Vec<Do>) {
        l.seen = r.size();
        if l.canvas == Canvas::default() {
            l.canvas = overview(r, l.scene.bounds);
        }
        let mut canvas = l.canvas;
        let zoom = canvas.zoom;
        let mut tip: Option<(Port, Option<Port>)> = None;
        let mut background: Option<Response> = None;
        canvas.show(ui, "patch", r, |ui, bg| {
            grid(ui, zoom);
            l.pointer = ui.pointer().unwrap_or(l.pointer);
            self.slack = if ui.is_touch() { 9.0 } else { 0.0 };
            self.background(ui, l, bg, zoom, todo);
            let hot = self.cables(ui, desk, here, l, bg, zoom, todo);
            tip = hot.map(|e: Edge| (e.from, Some(e.to)));
            self.nodes(ui, desk, here, l, zoom, &mut tip, todo);
            self.hand(ui, here, l, zoom);
            background = Some(*bg);
        });
        l.canvas = canvas;
        if let Some(bg) = &background {
            // A cable under the pointer has a menu of its own.
            let mut empty = *bg;
            empty.secondary_clicked &= self.near_cable(l, l.pointer, zoom).is_none();
            self.background_menu(ui, desk, here, &empty, todo);
        }
        let busy = ui.pointer_down() || ui.any_popup_open();
        self.scope_tip(ui, desk, r, here, l, tip.filter(|_| !busy));
    }

    // ---- empty space -------------------------------------------------------------

    fn background(&mut self, ui: &mut Ui, l: &mut Level, bg: &Response, zoom: f32, todo: &mut Vec<Do>) {
        let at = l.pointer;
        if bg.drag_started && matches!(l.gesture, Gesture::None) {
            if ui.mods().alt {
                ui.set_cursor(Cursor::Grabbing);
            } else if self.near_cable(l, at - bg.drag_total / zoom, zoom).is_none() {
                let before = if ui.mods().shift { l.sel.clone() } else { HashSet::new() };
                l.gesture = Gesture::Marquee { from: at - bg.drag_total / zoom, to: at, before };
            } else if let Some(e) = self.near_cable(l, at - bg.drag_total / zoom, zoom) {
                // Pull a cable by its nearer end.
                let origin = at - bg.drag_total / zoom;
                let (a, b) = (l.output(e.from).unwrap_or(origin), l.input(e.to).unwrap_or(origin));
                let near_input = origin.distance(b) < origin.distance(a);
                l.gesture = Gesture::Wire(Loose {
                    fixed: if near_input { e.from } else { e.to },
                    out: near_input,
                    was: Some(e),
                    at,
                    target: None,
                });
            }
        }
        if bg.dragging && ui.mods().alt && matches!(l.gesture, Gesture::None) {
            ui.set_cursor(Cursor::Grabbing);
            l.canvas.center -= bg.drag / zoom;
        }
        if let Gesture::Marquee { from, to, before } = &mut l.gesture {
            *to = at;
            let area = Rect::from_points(*from, *to);
            let hit = l.scene.items.iter().filter(|i| i.rect().intersects(area)).map(|i| i.id);
            l.sel = hit.chain(before.iter().copied()).collect();
            l.cable = None;
            if !ui.pointer_down() {
                l.gesture = Gesture::None;
            }
        }
        if bg.clicked && !ui.mods().alt {
            if self.near_cable(l, at, zoom).is_none() {
                l.sel.clear();
                l.cable = None;
                l.rename = None;
            }
            ui.clear_focus();
        }
        if bg.double_clicked && self.near_cable(l, at, zoom).is_none() {
            todo.push(Do::Add);
        }
        // Devices dragged in from the browser.
        let d = ui.drop_target::<crate::parts::catalogue::Entry>("patch drop", ui.p.clip_bounds());
        if d.over.is_some() {
            ui.set_cursor(Cursor::Copy);
        }
        if let Some(e) = d.dropped
            && let crate::parts::catalogue::Entry::Device { id, .. } = &*e
        {
            todo.push(Do::Stock(id, d.pointer));
        }
    }

    fn background_menu(&mut self, ui: &mut Ui, desk: &Desk, here: &Here, bg: &Response, todo: &mut Vec<Do>) {
        let (root, side) = (here.path.is_empty(), here.root.inputs.len() == 2);
        let paste = matches!(desk.clipboard, crate::desk::Clipboard::Nodes(_));
        let behind = if root { inside::behind(&desk.p, here.device) } else { Vec::new() };
        ui.context_menu(bg, |m| {
            if m.item_with(innards_ui::Icon::Plus, "Add part…", "a") {
                todo.push(Do::Add);
            }
            if paste && m.item_with(innards_ui::Icon::Paste, "Paste", "cmd+v") {
                todo.push(Do::Paste);
            }
            if !root {
                m.separator();
                if m.item("Add an input") {
                    todo.push(Do::AddPort(true));
                }
                if m.item("Add an output") {
                    todo.push(Do::AddPort(false));
                }
            } else if side {
                m.separator();
                if m.item_with(innards_ui::Icon::Headphones, "Listen to another track", "") {
                    todo.push(Do::SideChain);
                }
            }
            if !behind.is_empty() {
                m.separator();
            }
            for (id, name) in &behind {
                if m.item_with(innards_ui::Icon::Layers, &format!("Move {name} into the voice"), "") {
                    todo.push(Do::Fetch(*id));
                }
            }
            m.separator();
            if m.item_with(innards_ui::Icon::Magnet, "Tidy", "t") {
                todo.push(Do::Tidy);
            }
            if m.item_with(innards_ui::Icon::Fit, "Fit", "z") {
                todo.push(Do::Fit);
            }
            if m.item_with(innards_ui::Icon::Layers, "Select all", "cmd+a") {
                todo.push(Do::SelectAll);
            }
        });
    }

    // ---- cables --------------------------------------------------------------------

    fn near_cable(&self, l: &Level, at: Vec2, zoom: f32) -> Option<Edge> {
        let reach = (5.0 + self.slack) / zoom.min(1.0) + 1.5;
        let mut best = (reach, None);
        for w in &l.scene.wires {
            let c = l.cable(w);
            if c.reaches().inset(-reach).contains(at) {
                let d = c.distance(at);
                if d < best.0 {
                    best = (d, Some(w.edge));
                }
            }
        }
        best.1
    }

    /// Draws all cables; returns the one under the pointer.
    #[allow(clippy::too_many_arguments)]
    fn cables(&mut self, ui: &mut Ui, desk: &mut Desk, here: &Here, l: &mut Level, bg: &Response, zoom: f32, todo: &mut Vec<Do>) -> Option<Edge> {
        let free = matches!(l.gesture, Gesture::None) && !ui.any_popup_open();
        let hot = if bg.hovered && free && !ui.pointer_down() { self.near_cable(l, l.pointer, zoom) } else { None };
        if hot.is_some() {
            ui.set_cursor(if ui.mods().alt { Cursor::Crosshair } else { Cursor::Pointer });
        }
        let p = here.patch();
        let id = ui.id("cable menu");
        if bg.clicked && let Some(e) = self.near_cable(l, l.pointer, zoom) {
            if ui.mods().alt {
                todo.push(Do::Cut(e.to));
            } else {
                l.sel.clear();
                l.cable = Some(e.to);
            }
        }
        if bg.double_clicked && let Some(e) = self.near_cable(l, l.pointer, zoom) {
            todo.push(Do::InsertOn(e));
        }
        if bg.secondary_clicked && let Some(e) = self.near_cable(l, l.pointer, zoom) {
            l.sel.clear();
            l.cable = Some(e.to);
            // Instead of the menu of the empty canvas.
            ui.close_all_popups();
            ui.open_popup(id, rect(l.pointer.x, l.pointer.y, 0.0, 0.0));
        }
        if let Some(e) = l.cable.and_then(|c| p.edge_into(c)) {
            ui.menu(id, |m| {
                if m.item_with(innards_ui::Icon::Plus, "Insert…", "") {
                    todo.push(Do::InsertOn(e));
                }
                if m.item("Insert one-sample delay") {
                    todo.push(Do::InsertKind(e, NodeKind::Prim(Prim::Delay1)));
                }
                if m.item_with(innards_ui::Icon::Headphones, "Listen here", "") {
                    todo.push(Do::Listen(e.from));
                }
                m.separator();
                if m.item_with(innards_ui::Icon::Cut, "Cut cable", "backspace") {
                    todo.push(Do::Cut(e.to));
                }
            });
        }

        // The path through a hovered or selected cable, or around a node.
        let focus = hot.map(|e| e.to).or(l.cable);
        let lit: Option<HashSet<Port>> = focus.and_then(|c| p.edge_into(c)).map(|e| edits::path_of(p, e));
        let held = match &l.gesture {
            Gesture::Wire(w) => w.was,
            _ => None,
        };
        let on = match &l.gesture {
            Gesture::Move { on, .. } => *on,
            _ => None,
        };
        let view = ui.p.clip_bounds();
        let crowd = l.scene.wires.len();
        let now = ui.time();
        self.struck.clear();
        let voices = desk.studio.device(here.device).map_or(0, |d| d.sounding_voices());
        let strands = if voices == 0 { 3 } else { voices.clamp(2, 5) as usize };
        let heard = l.scene.wires.iter().filter_map(|w| self.probes.get(here.tap(w.edge.from)));
        let heard = heard.filter(|t| t.sound > 0.5).map(|t| t.loud).fold(0.0, f32::max);
        l.awake = ui.animate(ui.id("awake"), if heard > 0.05 { 1.0 } else { 0.0 });
        let awake = l.awake;
        for strong in [false, true] {
            for w in &l.scene.wires {
                let e = w.edge;
                if held == Some(e) {
                    continue;
                }
                let chosen = Some(e.to) == focus || on == Some(e);
                let on_path = lit.as_ref().is_some_and(|l| l.contains(&e.to));
                let around = lit.is_none() && (l.sel.contains(&e.from.node) || l.sel.contains(&e.to.node));
                if (chosen || on_path || around) != strong {
                    continue;
                }
                let cable = l.cable(w);
                if !cable.reaches().inset(-24.0).intersects(view) {
                    continue;
                }
                let key = here.tap(e.from);
                let (from, to) = (&l.scene.items[w.from].face, &l.scene.items[w.to].face);
                let from_knob = matches!(from.shape, Shape::Knob | Shape::Number);
                // Gates and triggers are events, whatever they are wired to.
                let event = from.outputs[e.from.port].role == Role::Trigger || to.inputs[e.to.port].role == Role::Trigger;
                let tap = here.signal(desk, e.from).map(|t| t.signal);
                let trace = self.probes.get(key);
                let sound = if event { 0.0 } else { trace.map_or(0.0, |t| t.sound) };
                let priority = if chosen { 10.0 } else if strong { 6.0 } else if from_knob { 1.0 } else if event { 3.5 } else { 2.0 + sound };
                let kind = match tap {
                    Some(Signal::Const) => CableKind::Constant,
                    Some(Signal::Unused) => CableKind::Unused,
                    _ if event => CableKind::Event(trace.is_some_and(|t| t.value > 0.5 && t.light > 0.1)),
                    Some(Signal::Poly) => CableKind::Poly,
                    _ => CableKind::Mono,
                };
                let slow = sound < 0.5;
                let light = trace.map_or(0.0, |t| t.light);
                let loud = trace.map_or(0.0, |t| t.loud * t.light);
                let empty: &[f32] = &[];
                let signal = trace.filter(|t| t.light > 0.03 && !event).map_or(empty, |t| &t.shape);
                let faded: Vec<f32>;
                let signal = if light < 0.97 && !signal.is_empty() {
                    faded = signal.iter().map(|v| v * light).collect();
                    &faded
                } else {
                    signal
                };
                // Values are thin and calm, sound is thick and alive.
                let (width, swing) = match (slow, from_knob) {
                    (_, true) => (0.9, 1.5),
                    (true, _) => (1.15, 2.5),
                    (false, _) => (1.7 + 0.9 * loud, if crowd > 80 { 5.0 } else { 7.5 }),
                };
                // A far away cable must not thin out to nothing, but between
                // the strands of a rope there has to stay some dark.
                let most = if kind == CableKind::Poly { 1.7 } else { 2.6 };
                let width = width * (0.8 / zoom).clamp(1.0, most);
                let strands = if slow { strands.min(3) } else { strands };
                let rest = match kind {
                    CableKind::Unused => 1.0,
                    _ if from_knob => 0.42,
                    _ if slow => 0.55 + 0.3 * loud,
                    _ => 0.5 + 0.7 * loud,
                };
                let dim = if lit.is_some() && !on_path && !chosen { 0.3 } else if strong { 1.0 } else { 1.0 + (rest.min(1.0) - 1.0) * awake.max(if from_knob { 0.6 } else { 0.0 }) };
                // A struck note runs along the cable as a bead of light.
                let tells = event || matches!(from.shape, Shape::Tag);
                let travel = (cable.from.distance(cable.to) / 1900.0).clamp(0.14, 0.5) as f64;
                let mut beads = [(9.0f32, 0.0f32); 4];
                if let Some(t) = trace.filter(|_| tells) {
                    for (b, (at, k)) in beads.iter_mut().zip(t.strikes.iter().rev()) {
                        let since = now - at;
                        *b = ((since / travel) as f32, *k * if event { 1.0 } else { 0.6 });
                        if event && since > travel {
                            let flash = (-(since - travel) / 0.16).exp() as f32 * k;
                            let old = self.struck.entry(e.to.node).or_default();
                            *old = old.max(flash);
                        }
                    }
                }
                let dawn = l.dawn(cable.from.x, now);
                let cable = Cable { hue: here.hue, ..cable }.kind(kind).signal(signal).swing(swing).width(width).lit(chosen || on_path || around);
                let cable = cable.reach(if slow { 640.0 } else { 420.0 }).strands(strands).beads(&beads).grown(dawn);
                if dawn > 0.0 {
                    ui.p.with_opacity(dim, |p| cable.draw(p));
                }
                if on == Some(e) {
                    let c = cable.point(0.5);
                    ui.p.with_glow(1.0, |p| p.ring(c, 9.0, 1.5, theme::DYE));
                }
                self.probes.want(key, priority);
            }
        }
        hot
    }

    // ---- nodes -----------------------------------------------------------------------

    /// What a socket gets right now.
    pub(super) fn value_at(&self, desk: &Desk, here: &Here, from: Port) -> f32 {
        if let Some(t) = here.signal(desk, from)
            && t.signal == Signal::Const
        {
            return t.value;
        }
        if let Some(t) = self.probes.get(here.tap(from)) {
            return t.value;
        }
        match here.patch().node(from.node).map(|n| &n.kind) {
            Some(NodeKind::Prim(Prim::Const(v))) => *v,
            Some(NodeKind::Prim(Prim::Param(s))) => here.knob(desk, &s.name, s.default),
            _ => 0.0,
        }
    }

    fn sample_outline(&mut self, desk: &Desk, name: &str) {
        if self.samples.contains_key(name) {
            return;
        }
        let Some(s) = desk.p.samples.get(name) else { return };
        let v: Vec<f32> = s.overview(0, s.len(), 160).into_iter().map(|(a, b)| a.abs().max(b.abs())).collect();
        let peak = v.iter().copied().fold(1e-3, f32::max);
        self.samples.insert(name.into(), v.iter().map(|x| x / peak).collect());
    }

    #[allow(clippy::too_many_arguments)]
    fn nodes(
        &mut self,
        ui: &mut Ui,
        desk: &mut Desk,
        here: &Here,
        l: &mut Level,
        zoom: f32,
        tip: &mut Option<(Port, Option<Port>)>,
        todo: &mut Vec<Do>,
    ) {
        let p = here.patch();
        let nodes: std::collections::HashMap<NodeId, &innards_engine::Node> = p.nodes.iter().map(|n| (n.id, n)).collect();
        let faults = self.faults(desk, here);
        let view = ui.p.clip_bounds().inset(-20.0);
        // Selected ones are on top, and drawn last.
        let mut order: Vec<usize> = (0..l.scene.items.len()).collect();
        order.sort_by_key(|i| l.sel.contains(&l.scene.items[*i].id));
        for i in order {
            let item = &l.scene.items[i];
            let id = item.id;
            let Some(n) = nodes.get(&id) else { continue };
            let at = item.at + l.offset(id);
            let r = item.rect().translate(at - item.at);
            if !r.intersects(view) {
                continue;
            }
            let face = item.face.clone();
            ui.scope(id, |ui| {
                let grab = ui.interact(ui.id("node"), r, Sense::CLICK | Sense::DRAG);
                ui.name(&n.label, r);
                self.grab(ui, here, l, &grab, id, r, todo);
                self.node_menu(ui, desk, here, l, n, &grab, todo);
                if matches!(face.shape, Shape::Math | Shape::Function | Shape::Rows | Shape::Tag | Shape::Input | Shape::Output) {
                    let of = if face.outputs.is_empty() { None } else { Some(Port { node: id, port: 0 }) };
                    let v = of.map(|o| self.value_at(desk, here, o)).filter(|_| self.probes.get(here.tap(of.unwrap_or(Port { node: id, port: 0 }))).is_some());
                    ui.tooltip(&grab, || {
                        let t = Tip::new(nodeface::title(&n.kind)).text(nodeface::explain(&n.kind));
                        v.map_or(t.clone(), |v| t.value(brief(Unit::None, v)))
                    });
                }

                // What it is doing.
                let key = here.key(id);
                let plate = face.shape.is_plate();
                let near = if l.sel.contains(&id) { 9.0 } else if grab.hovered { 8.0 } else { 3.0 };
                if plate && zoom > 0.14 {
                    self.probes.want_watch(key, near * 100.0 + r.w * r.h * 1e-4);
                    for o in 0..face.outputs.len() {
                        self.probes.want((key, o), near + if o == 0 { 1.0 } else { 0.0 });
                    }
                } else if matches!(face.shape, Shape::Tag) {
                    self.probes.want((key, 0), 2.5);
                }
                let values: Vec<f32> = (0..face.inputs.len())
                    .map(|k| match &face.inputs[k].rest {
                        Some(rest) => rest.value,
                        None => p.edge_into(Port { node: id, port: k }).map_or(0.0, |e| self.value_at(desk, here, e.from)),
                    })
                    .collect();
                let knob = match &n.kind {
                    NodeKind::Prim(Prim::Param(s)) => here.knob(desk, &s.name, s.default),
                    _ => 0.0,
                };
                let sample = match &n.kind {
                    NodeKind::Prim(Prim::Kernel(k)) => k.config.sample.clone().or(k.config.zones.first().map(|z| z.sample.clone())),
                    _ => None,
                };
                if let Some(s) = &sample {
                    self.sample_outline(desk, s);
                }
                let empty: &[f32] = &[];
                // What its miniature wiring glows with: taken in turns.
                let inner = level_key(&[here.path, &[id]].concat());
                if let NodeKind::Sub(s) = &n.kind
                    && zoom > 0.2
                    && let Some(o) = nodeface::outline_soon(s)
                {
                    for q in o.signals() {
                        self.probes.want((node_key(inner, q.node), q.port), 0.5);
                    }
                }
                let inside = |q: Port| self.probes.get((node_key(inner, q.node), q.port)).map_or(0.0, |t| t.loud);
                // Idle parts step back while others sound.
                let outs = (0..face.outputs.len()).filter_map(|o| self.probes.get((key, o)));
                let busy = match face.shape {
                    Shape::Output | Shape::Input => 1.0,
                    Shape::Knob | Shape::Number => 0.45,
                    _ => outs.map(|t| t.loud).reduce(f32::max).map_or(0.6, |v| (v * 5.0).min(1.0)),
                };
                let dawn = l.dawn(r.x, ui.time());
                let present = (1.0 - 0.32 * l.awake * (1.0 - busy)).max(if grab.hovered || l.sel.contains(&id) { 1.0 } else { 0.0 }) * (0.25 + 0.75 * dawn);
                let struck = self.struck.get(&id).copied().unwrap_or(0.0);
                let turned = {
                    let live = Live {
                        inside: Some(&inside),
                        values,
                        knob,
                        telemetry: self.probes.telemetry(key),
                        outs: (0..face.outputs.len()).map(|o| self.probes.get((key, o)).map(|t| if t.sound > 0.5 { t.raw.as_slice() } else { t.history.as_slice() })).collect(),
                        history: self.probes.get((key, 0)).map_or(empty, |t| &t.history),
                        sample: sample.as_ref().and_then(|s| self.samples.get(s)).map_or(empty, |v| v),
                        time: ui.time() as f32,
                    };
                    let style = Style {
                        hue: here.hue,
                        zoom,
                        selected: l.sel.contains(&id),
                        hovered: grab.hovered || grab.held,
                        fault: faults.contains(&id),
                        struck,
                    };
                    if present < 0.99 {
                        // Nothing shines through a part that steps back.
                        ui.p.fill(r, if face.shape.is_plate() { theme::R_PLATE } else { r.h * 0.5 }, theme::FILM);
                    }
                    ui.opacity(present, |ui| nodeface::draw(ui, n, &face, at, &live, &style))
                };
                if let Some(t) = turned {
                    self.turn(desk, here, l, n, t);
                }
                self.sockets(ui, here, l, n, &face, at, zoom, tip, todo);
                if l.rename.as_ref().is_some_and(|r| r.0 == id) {
                    rename_field(ui, l, r, plate, todo);
                }
            });
        }
        if let Gesture::Move { delta, copy: true, .. } = &l.gesture {
            for i in l.scene.items.iter().filter(|i| l.sel.contains(&i.id)) {
                let r = i.rect().translate(*delta);
                ui.p.plate(r, theme::R_PLATE.min(r.h * 0.5), theme::PLATE.alpha(0.6), 1.5, theme::DYE);
            }
        }
    }

    /// Select, move, open.
    #[allow(clippy::too_many_arguments)]
    fn grab(&mut self, ui: &mut Ui, here: &Here, l: &mut Level, g: &Response, id: NodeId, r: Rect, todo: &mut Vec<Do>) {
        let mods = ui.mods();
        if g.pressed {
            l.cable = None;
            if mods.shift || mods.cmd {
                if !l.sel.remove(&id) {
                    l.sel.insert(id);
                }
            } else if !l.sel.contains(&id) {
                l.sel = [id].into();
            }
        }
        if g.clicked && !mods.shift && !mods.cmd {
            l.sel = [id].into();
        }
        if g.double_clicked {
            let kind = here.patch().node(id).map(|n| &n.kind);
            match kind {
                Some(NodeKind::Sub(_) | NodeKind::Prim(Prim::Circuit { .. })) => todo.push(Do::DiveSelected),
                _ => todo.push(Do::ShowInspector),
            }
        }
        if g.hovered && matches!(l.gesture, Gesture::None) {
            ui.set_cursor(Cursor::Grab);
        }
        if g.drag_started {
            l.sel.insert(id);
            l.gesture = Gesture::Move { delta: Vec2::ZERO, copy: mods.alt, on: None };
        }
        if g.dragging || g.drag_stopped {
            let single = l.sel.len() == 1;
            let unplugged = {
                let p = here.patch();
                let first = Port { node: id, port: 0 };
                let docked = |e: Edge| l.scene.docked.contains_key(&e.from.node);
                p.node(id).is_some_and(|n| n.kind.num_inputs() > 0 && n.kind.num_outputs() > 0)
                    && p.edge_into(first).is_none_or(docked)
                    && !p.edges.iter().any(|e| e.from.node == id)
            };
            let base = l.scene.get(id).map_or(Vec2::ZERO, |i| i.at);
            let on = if single && unplugged { self.near_cable(l, r.center() , 0.5) } else { None };
            let others: Vec<Rect> = l.scene.items.iter().filter(|i| !l.sel.contains(&i.id)).map(|i| i.rect()).collect();
            if let Gesture::Move { delta, on: o, .. } = &mut l.gesture {
                ui.set_cursor(Cursor::Grabbing);
                let free = base + g.drag_total;
                // Line up with neighbours, else with the grid.
                let snap = |v: f32, edges: &mut dyn Iterator<Item = f32>| {
                    edges.map(|e| (e - v).abs()).zip(0..).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|m| m.0 < 5.0).map(|m| m.1)
                };
                let close: Vec<&Rect> = others.iter().filter(|q| q.center().distance(free + r.size() * 0.5) < 700.0).collect();
                let x = snap(free.x, &mut close.iter().map(|q| q.x)).map(|i: usize| close[i].x);
                let y = snap(free.y, &mut close.iter().map(|q| q.y)).map(|i: usize| close[i].y);
                let to = if mods.cmd { free } else { vec2(x.unwrap_or((free.x / 4.0).round() * 4.0), y.unwrap_or((free.y / 4.0).round() * 4.0)) };
                *delta = to - base;
                *o = on;
                if g.dragging && !mods.cmd {
                    let v = ui.p.clip_bounds();
                    let c = theme::DYE.alpha(0.5);
                    let hair = 1.0 / l.canvas.zoom;
                    if let Some(x) = x {
                        ui.p.vline(x, v.y, v.bottom(), hair, c);
                    }
                    if let Some(y) = y {
                        ui.p.hline(v.x, v.right(), y, hair, c);
                    }
                }
            }
        }
        if g.drag_stopped
            && let Gesture::Move { delta, copy, on } = std::mem::take(&mut l.gesture)
            && delta != Vec2::ZERO
        {
            todo.push(if copy { Do::CopyBy(delta) } else { Do::MoveBy(delta, on.map(|e| (id, e))) });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn node_menu(&mut self, ui: &mut Ui, desk: &Desk, here: &Here, l: &mut Level, n: &innards_engine::Node, g: &Response, todo: &mut Vec<Do>) {
        use innards_ui::Icon;
        if g.secondary_clicked && !l.sel.contains(&n.id) {
            l.sel = [n.id].into();
        }
        let boundary = here.patch().is_boundary(n.id);
        let many = l.sel.len() > 1;
        let paste = matches!(desk.clipboard, crate::desk::Clipboard::Nodes(_));
        ui.context_menu(g, |m| {
            let deep = matches!(n.kind, NodeKind::Sub(_) | NodeKind::Prim(Prim::Circuit { .. })) || crate::parts::zones::is_sampler(&n.kind);
            if deep && !many && m.item_with(Icon::DiveIn, "Look inside", "cmd+down") {
                todo.push(Do::DiveSelected);
            }
            let knob = matches!(n.kind, NodeKind::Prim(Prim::Param(_)));
            if knob && !many && m.item_with(Icon::Tag, "Turn into a number", "") {
                todo.push(Do::KnobToNumber(n.id));
            }
            if let (NodeKind::Prim(Prim::Param(s)), Some(all), false) = (&n.kind, &desk.spares, many) {
                let there = innards_song::param_specs(&here.root);
                if let Some(act) = crate::parts::spares::row(m, all, &s.name, |n| there.iter().any(|t| t.name == n)) {
                    todo.push(Do::Spare(s.name.clone(), act));
                }
                m.separator();
            }
            if !many && n.kind.num_outputs() > 0 && m.item_with(Icon::Headphones, "Listen here", "h") {
                todo.push(Do::Listen(Port { node: n.id, port: 0 }));
            }
            if !many && m.item_with(Icon::Pencil, "Rename", "f2") {
                todo.push(Do::Rename);
            }
            if boundary {
                if !many && m.item_with(Icon::Trash, "Remove", "backspace") {
                    todo.push(Do::Delete);
                }
                return;
            }
            if !many && m.item_with(Icon::Link, "Swap for…", "s") {
                todo.push(Do::Swap);
            }
            if m.item_with(Icon::Power, if n.off { "Switch on" } else { "Switch off" }, "m") {
                todo.push(Do::Bypass);
            }
            m.separator();
            for (icon, name, key, d) in [
                (Icon::Cut, "Cut", "cmd+x", Do::Cut_),
                (Icon::Copy, "Copy", "cmd+c", Do::Copy),
                (Icon::Duplicate, "Duplicate", "cmd+d", Do::Duplicate),
            ] {
                if m.item_with(icon, name, key) {
                    todo.push(d);
                }
            }
            if paste && m.item_with(Icon::Paste, "Paste", "cmd+v") {
                todo.push(Do::Paste);
            }
            m.separator();
            if m.item_with(Icon::Layers, "Group into a patch", "cmd+g") {
                todo.push(Do::Group);
            }
            if !many && matches!(n.kind, NodeKind::Sub(_)) && m.item_with(Icon::XRay, "Dissolve", "cmd+shift+g") {
                todo.push(Do::Dissolve);
            }
            match if many { None } else { inside::inside(&here.root, here.path, n.id) } {
                Some(true) if m.item_with(Icon::Surface, "Take out of the voice", "") => todo.push(Do::IntoVoice(n.id, false)),
                Some(false) if m.item_with(Icon::Layers, "Move into the voice", "") => todo.push(Do::IntoVoice(n.id, true)),
                _ => {}
            }
            if !many && matches!(n.kind, NodeKind::Sub(_)) && m.item_with(Icon::Star, "Keep as my own part", "") {
                todo.push(Do::Keep(n.id));
            }
            m.separator();
            if m.item_with(Icon::Trash, "Delete", "backspace") {
                todo.push(Do::Delete);
            }
        });
    }

    /// A value on a node was turned.
    pub(super) fn turn(&mut self, desk: &mut Desk, here: &Here, l: &Level, n: &innards_engine::Node, t: Turned) {
        if let NodeKind::Prim(Prim::Param(s)) = &n.kind {
            if t.edit.changed {
                desk.turn(here.device, &s.name, t.value);
            }
            if t.edit.ended {
                desk.seal();
            }
            return;
        }
        if t.edit.changed {
            let key = id_of(&(here.device, here.level, n.id, t.input));
            let to = t.input.map(|port| Port { node: n.id, port });
            // Double-click puts the resting value back.
            let rest = t.edit.began && t.edit.ended;
            let default = to.and_then(|to| l.scene.get(to.node)?.face.inputs.get(to.port)?.rest.as_ref().map(|r| r.default));
            desk.rewire_drag(if to.is_some() { "Set value" } else { "Change number" }, key, here.device, here.path, |p| match to {
                Some(to) if rest && default == Some(t.value) => edits::clear_input(p, to),
                Some(to) => edits::set_input(p, to, t.value),
                None => edits::set_number(p, n.id, t.value),
            });
        }
        if t.edit.ended {
            desk.seal();
        }
    }

    // ---- sockets -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn sockets(
        &mut self,
        ui: &mut Ui,
        here: &Here,
        l: &mut Level,
        n: &innards_engine::Node,
        face: &nodeface::Face,
        at: Vec2,
        zoom: f32,
        tip: &mut Option<(Port, Option<Port>)>,
        todo: &mut Vec<Do>,
    ) {
        let p = here.patch();
        let small = zoom < 0.3;
        for (output, list) in [(false, &face.inputs), (true, &face.outputs)] {
            for (i, s) in list.iter().enumerate() {
                let c = at + s.at;
                let port = Port { node: n.id, port: i };
                let edge = if output { None } else { l.scene.into.get(&port).map(|w| l.scene.wires[*w].edge) };
                let plugged = if output { p.edges.iter().any(|e| e.from == port) } else { edge.is_some() };
                let source = if output { Some(port) } else { edge.map(|e| e.from) };
                let level = source.and_then(|s| self.probes.get(here.tap(s))).map_or(0.0, |t| {
                    if t.sound > 0.5 { t.level.sqrt().min(1.0) } else { (t.value.abs() * 0.7).min(0.7) }
                });
                // The loose end's possible homes light up.
                let mut reach = 0.0;
                let mut fade = 1.0;
                if let Gesture::Wire(w) = &l.gesture {
                    let fits = w.out != output && w.fixed.node != n.id;
                    reach = if w.target == Some(port) && w.out != output { 1.4 } else if fits { 0.35 } else { 0.0 };
                    fade = if fits || w.fixed == port { 1.0 } else { 0.35 };
                }
                if !small {
                    let id = ui.id((if output { "out" } else { "in" }, i));
                    // Generous towards the outside, where nothing else is.
                    let tall = (nodeface::ROW * 0.5).min(if face.shape.is_plate() { 10.0 } else { 9.0 });
                    let hit = if output { rect(c.x - 7.0, c.y - tall, 23.0, tall * 2.0) } else { rect(c.x - 16.0, c.y - tall, 23.0, tall * 2.0) };
                    // Those of a chosen part follow a finger at once.
                    let drag = if l.sel.contains(&n.id) { Sense::GRIP } else { Sense::DRAG };
                    let resp = ui.interact(id, hit, Sense::CLICK | drag);
                    ui.name(&format!("{}.{}", n.label, s.name), Rect::from_center(c, 8.0, 8.0));
                    if resp.hovered && matches!(l.gesture, Gesture::None) {
                        ui.set_cursor(Cursor::Crosshair);
                        reach = 0.8;
                        if let Some(from) = source {
                            *tip = Some((from, edge.map(|e| e.to)));
                        } else {
                            ui.tooltip(&resp, || {
                                let v = s.rest.as_ref().map_or(String::new(), |r| r.text());
                                let doc = nodeface::about(s);
                                Tip::new(nodeface::capital(&s.name)).value(v).text(doc + "Drag a cable from here.")
                            });
                        }
                    }
                    if resp.clicked && ui.mods().alt && let Some(e) = edge {
                        todo.push(Do::Cut(e.to));
                    }
                    if resp.drag_started {
                        l.sel.clear();
                        l.cable = None;
                        l.gesture = Gesture::Wire(match edge {
                            Some(e) => Loose { fixed: e.from, out: true, was: Some(e), at: l.pointer, target: None },
                            None => Loose { fixed: port, out: output, was: None, at: l.pointer, target: None },
                        });
                    }
                    self.socket_menu(ui, here, n, port, output, s, &resp, todo);
                }
                let hue = here.hue;
                ui.p.with_opacity(fade, |p| socket(p, c, s.role, hue, plugged, level, reach));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn socket_menu(
        &mut self,
        ui: &mut Ui,
        here: &Here,
        n: &innards_engine::Node,
        port: Port,
        output: bool,
        s: &nodeface::Socket,
        resp: &Response,
        todo: &mut Vec<Do>,
    ) {
        use innards_ui::Icon;
        let edge = here.patch().edge_into(port).filter(|_| !output);
        ui.context_menu(resp, |m| {
            m.heading(&s.name);
            if output {
                if m.item_with(Icon::Headphones, "Listen here", "") {
                    todo.push(Do::Listen(port));
                }
                if m.item_with(Icon::Plus, "Connect to a new part…", "") {
                    todo.push(Do::AddFor(port, true));
                }
                return;
            }
            let known = s.scale.is_some() && !matches!(n.kind, NodeKind::Output(_));
            if known && m.item_with(Icon::Knob, "Make a knob on the front", "p") {
                todo.push(Do::Expose(port));
            }
            if m.item_with(Icon::Plus, "Feed from a new part…", "") {
                todo.push(Do::AddFor(port, false));
            }
            match &s.rest {
                Some(r) if r.node.is_some() => {
                    if m.item_with(Icon::Tag, "Show as a number box", "") {
                        todo.push(Do::FreeNumber(port));
                    }
                    if m.item("Back to the default") {
                        todo.push(Do::ResetInput(port));
                    }
                }
                _ => {}
            }
            if let Some(e) = edge.filter(|_| s.rest.is_none()) {
                if m.item_with(Icon::Headphones, "Listen here", "") {
                    todo.push(Do::Listen(e.from));
                }
                if m.item_with(Icon::Cut, "Cut cable", "") {
                    todo.push(Do::Cut(port));
                }
            }
        });
    }

    /// The cable in hand and the marquee.
    fn hand(&mut self, ui: &mut Ui, here: &Here, l: &mut Level, zoom: f32) {
        if let Gesture::Marquee { from, to, .. } = &l.gesture {
            let r = Rect::from_points(*from, *to);
            ui.p.plate(r, 2.0, theme::DYE.alpha(0.06), 1.0 / zoom, theme::DYE.alpha(0.8));
        }
        let Gesture::Wire(w) = &l.gesture else { return };
        ui.set_cursor(Cursor::Crosshair);
        let mut w = w.clone();
        w.at = l.pointer;
        // The nearest socket of the right kind pulls it in.
        let mut best = (MAGNET / zoom.min(1.2), None);
        for i in &l.scene.items {
            let list = if w.out { &i.face.inputs } else { &i.face.outputs };
            if i.id == w.fixed.node || !i.rect().inset(-best.0).contains(w.at) {
                continue;
            }
            for (k, s) in list.iter().enumerate() {
                // The whole row of an input counts.
                let c = i.at + s.at;
                let row = w.out && i.face.shape.is_plate() && (w.at.y - c.y).abs() < 10.0 && w.at.x > c.x && w.at.x < c.x + i.face.column;
                let d = if row { (w.at.y - c.y).abs() } else { c.distance(w.at) };
                if d < best.0 {
                    best = (d, Some(Port { node: i.id, port: k }));
                }
            }
        }
        w.target = best.1;
        let fixed = if w.out { l.output(w.fixed) } else { l.input(w.fixed) };
        let end = match w.target {
            Some(t) if w.out => l.input(t),
            Some(t) => l.output(t),
            None => Some(w.at),
        };
        if let (Some(a), Some(b)) = (fixed, end) {
            let (a, b) = if w.out { (a, b) } else { (b, a) };
            let source = if w.out { Some(w.fixed) } else { w.target };
            if let Some(s) = source {
                self.probes.want(here.tap(s), 10.0);
            }
            let trace = source.and_then(|s| self.probes.get(here.tap(s))).map_or(vec![], |t| t.shape.clone());
            Cable::new(a, b, here.hue).signal(&trace).swing(7.0).width(2.0).lit(true).draw(&mut ui.p);
            if w.target.is_none() {
                let c = w.at;
                let h: Hue = here.hue;
                ui.p.disc(c, 5.0, theme::FILM, 1.5, h.base);
            }
        }
        l.gesture = Gesture::Wire(w);
    }

    /// Drop the cable in hand once the button is up.
    pub(super) fn drop_wire(&mut self, ui: &Ui, l: &mut Level) -> Option<Do> {
        if ui.pointer_down() {
            return None;
        }
        let Gesture::Wire(_) = &l.gesture else { return None };
        let Gesture::Wire(w) = std::mem::take(&mut l.gesture) else { return None };
        Some(match (w.target, w.was) {
            (Some(t), was) => {
                let (from, to) = if w.out { (w.fixed, t) } else { (t, w.fixed) };
                if was == Some(Edge { from, to }) {
                    return None;
                }
                Do::Connect { from, to, was: was.map(|e| e.to) }
            }
            (None, Some(e)) => Do::Cut(e.to),
            (None, None) => Do::AddFor(w.fixed, w.out),
        })
    }

    // ---- looking at a signal ---------------------------------------------------------------

    /// A little oscilloscope beside the pointer.
    fn scope_tip(&mut self, ui: &mut Ui, desk: &Desk, r: Rect, here: &Here, l: &Level, at: Option<(Port, Option<Port>)>) {
        let id = ui.id("scope tip");
        let since = ui.state::<Option<(Port, f64)>>(id);
        let Some((from, to)) = at else {
            *since = None;
            return;
        };
        let now = ui.time();
        let since = ui.state::<Option<(Port, f64)>>(id);
        let begun = match since {
            Some((p, t)) if *p == from => *t,
            _ => {
                *since = Some((from, now));
                now
            }
        };
        let shown = (((now - begun) as f32 - 0.18) / 0.12).clamp(0.0, 1.0);
        self.probes.want(here.tap(from), 12.0);
        if shown <= 0.0 || ui.is_key_down(Key::Escape) {
            return;
        }
        if shown >= 1.0 {
            self.hints.learned(&desk.library, Hint::Look);
        }
        let p = here.patch();
        let label = p.node(from.node).map_or(String::new(), nodeface::name_of);
        let many = p.node(from.node).is_some_and(|n| n.kind.num_outputs() > 1);
        let mut name = if many { format!("{label} › {}", p.output_name(from)) } else { label.trim_start_matches("in:").to_string() };
        if let Some(to) = to {
            let n = p.node(to.node).map_or(String::new(), nodeface::name_of);
            name = format!("{name} → {}", if matches!(p.node(to.node).map(|n| &n.kind), Some(NodeKind::Output(_))) { p.input_name(to) } else { format!("{n} › {}", p.input_name(to)) });
        }
        let pointer = l.canvas.transform(r).apply(l.pointer);
        let size = vec2(264.0, 138.0);
        let mut q = rect(pointer.x + 18.0, pointer.y + 18.0, size.x, size.y);
        if q.right() > r.right() - 6.0 {
            q.x = pointer.x - size.x - 14.0;
        }
        if q.bottom() > r.bottom() - 6.0 {
            q.y = pointer.y - size.y - 14.0;
        }
        let signal = here.signal(desk, from);
        let rate = desk.studio.sample_rate();
        let trace = self.probes.get(here.tap(from));
        let hue = here.hue;
        ui.overlay(layer::TOOLTIP, |ui| {
            ui.opacity(shown, |ui| {
                ui.p.frosted(q, 6.0, theme::PLATE.alpha(0.86), theme::BONE_FAINT);
                let mut inner = q.inset(10.0);
                let head = inner.take_top(16.0);
                let shown = ui.p.ellipsize(&name, &theme::strong().size(12.0), head.w);
                ui.p.text_in(head, Align::Left, &shown, &theme::strong().size(12.0));
                inner.skip_top(6.0);
                let foot = inner.take_bottom(18.0);
                inner.take_bottom(4.0);
                ui.p.plate(inner, 3.0, theme::FILM, ui.p.hair(), theme::EDGE);
                let facts = read(trace, signal, rate);
                ui.clip(inner, 3.0, |ui| {
                    let view = inner.inset_xy(1.0, 5.0);
                    scope_grid(&mut ui.p, view);
                    if let Some(t) = trace {
                        draw_trace(ui, view, t, hue);
                    }
                });
                for (i, (k, v)) in facts.iter().enumerate() {
                    let c = foot.col(i, facts.len().max(1), 8.0);
                    let w = ui.p.text_in(c, Align::Left, k, &theme::small().size(10.0).color(theme::BONE_DIM));
                    ui.p.text_in(rect(c.x + w + 5.0, c.y, c.w, c.h), Align::Left, v, &theme::number().size(11.0));
                }
            });
        });
    }
}

/// The signal of a trace, filling `r`: sound as a standing wave, values as
/// their course over the last seconds.
pub(super) fn draw_trace(ui: &mut Ui, r: Rect, t: &super::probes::Trace, hue: Hue) {
    if t.sound > 0.5 {
        let from = innards_ui::widgets::trigger(&t.raw);
        let s = &t.raw[from..(from + 1024).min(t.raw.len())];
        let k = 0.92 / t.level.max(0.02);
        let mean = s.iter().sum::<f32>() / s.len().max(1) as f32;
        let s: Vec<f32> = s.iter().map(|v| (v - mean) * k).collect();
        return scope(&mut ui.p, r, &s, hue);
    }
    let h = &t.history;
    let (lo, hi) = h.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    let span = (hi - lo).max(hi.abs().max(lo.abs()) * 0.02).max(1e-4);
    let mid = (hi + lo) * 0.5;
    let n = h.len().max(2) - 1;
    let line: Vec<Vec2> = h
        .iter()
        .enumerate()
        .map(|(i, v)| vec2(r.x + r.w * i as f32 / n as f32, r.center().y - (v - mid) / span * r.h * 0.84))
        .collect();
    if line.len() > 1 {
        innards_ui::widgets::draw_curve(&mut ui.p, &line, r.bottom(), hue);
    }
}

/// What can be said about a signal: names and values.
pub(super) fn read(trace: Option<&super::probes::Trace>, tap: Option<innards_engine::Tap>, rate: f32) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    match (tap.map(|t| (t.signal, t.value)), trace) {
        (Some((Signal::Const, v)), _) => out.push(("always", brief(Unit::None, v))),
        (Some((Signal::Unused, _)), _) => out.push(("", "reaches no output".into())),
        (_, Some(t)) if t.sound > 0.5 => {
            out.push(("peak", Unit::Db.format(to_db(t.level))));
            if let Some(hz) = t.pitch(rate) {
                let note = 69.0 + 12.0 * (hz / 440.0).log2();
                let name = if (0.0..127.0).contains(&note) { note_name(note.round() as u8) } else { String::new() };
                out.push(("pitch", format!("{} {name}", Unit::Hz.format(hz))));
            }
        }
        (_, Some(t)) => {
            out.push(("now", brief(Unit::None, t.value)));
            let (lo, hi) = t.history.iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
            if hi - lo > 1e-3 * hi.abs().max(1e-3) {
                out.push(("range", format!("{} to {}", brief(Unit::None, lo), brief(Unit::None, hi))));
            }
        }
        _ => out.push(("", "measuring…".into())),
    }
    out
}

fn rename_field(ui: &mut Ui, l: &mut Level, r: Rect, plate: bool, todo: &mut Vec<Do>) {
    let Some((id, mut text)) = l.rename.take() else { return };
    let h = 24.0;
    let q = if plate { rect(r.x + 30.0, r.y + 5.0, r.w - 40.0, h) } else { rect(r.center().x - 70.0, r.center().y - h * 0.5, 140.0, h) };
    let field = innards_ui::widgets::TextField::new("rename");
    let fid = field.id(ui);
    let first = ui.state::<bool>(fid.with("asked"));
    if !*first {
        *first = true;
        ui.set_focus(fid);
    }
    let resp = field.show(ui, q, &mut text);
    if resp.finished() {
        *ui.state::<bool>(fid.with("asked")) = false;
        todo.push(Do::NameIt(id, text));
    } else if resp.status == innards_ui::widgets::TextStatus::Cancelled {
        *ui.state::<bool>(fid.with("asked")) = false;
    } else {
        l.rename = Some((id, text));
    }
}

/// Registration marks: enough to feel the movement.
fn grid(ui: &mut Ui, zoom: f32) {
    let vis = ui.p.clip_bounds();
    let mut step = 80.0;
    while step * zoom < 44.0 {
        step *= 2.0;
    }
    let c = theme::BONE_FAINT.alpha(0.4);
    let len = 3.0 / zoom;
    let (x0, y0) = ((vis.x / step).floor() as i32, (vis.y / step).floor() as i32);
    let (nx, ny) = ((vis.w / step) as i32 + 2, (vis.h / step) as i32 + 2);
    for i in x0..x0 + nx {
        for j in y0..y0 + ny {
            let p = vec2(i as f32 * step, j as f32 * step);
            ui.p.hline(p.x - len, p.x + len, p.y, 1.0 / zoom, c);
            ui.p.vline(p.x, p.y - len, p.y + len, 1.0 / zoom, c);
        }
    }
}
