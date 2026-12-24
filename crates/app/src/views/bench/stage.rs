//! The schematic under the hands: selecting, moving, wiring, turning.

use innards_circuit::model::Pt;
use innards_circuit::{Circuit, PartKind};
use innards_ui::theme;
use innards_ui::widgets::TextField;
use innards_ui::{Align, Color, Cursor, Icon, Rect, Response, Sense, Stroke, Tip, Ui, Vec2, rect, vec2};

use super::edit::{self, Picked};
use super::explain;
use super::node::Source;
use super::scope::{Probe, net_name};
use super::{Bench, Open, Tool};
use crate::desk::Desk;
use crate::parts::schematic::board::{Branch, grip, name_style, value_style};
use crate::parts::schematic::value::{self, reading};
use crate::parts::schematic::{self, GRID, Style, grid, symbols, world};

/// Something being done with the mouse button down.
pub enum Gesture {
    /// `changed` as soon as the project did, however far the hand is.
    Move { base: Circuit, picked: Picked, by: Pt, copy: Option<Circuit>, changed: bool },
    Slide { base: Circuit, wire: Vec<Pt>, segment: usize, by: Pt, changed: bool },
    /// A wire being drawn, from here on.
    Wire { from: Pt, to: Pt },
    Marquee { from: Vec2, before: Picked },
    /// Dragging over a value: where it started.
    Value { part: u32, start: PartKind, steps: i32, changed: bool },
    Turn { part: u32, start: f32 },
}

/// A part on its way from the drawer.
#[derive(Clone)]
pub struct Placing {
    pub kind: PartKind,
    pub rot: u8,
    pub flip: bool,
}

/// What the pointer is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Under {
    Part(usize),
    Wire { branch: usize, segment: usize },
    Pin { part: usize, terminal: usize },
}

impl Bench {
    /// The canvas with everything on it.
    pub(super) fn stage(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open, r: Rect) {
        let bounds = o.board.bounds;
        o.canvas.min_zoom = 0.3;
        o.canvas.max_zoom = 5.0;
        // Leave room for the card at the right.
        if o.refit || !o.fitted {
            let free = if r.w > 760.0 { rect(r.x, r.y, r.w - 40.0, r.h) } else { r };
            o.canvas.fit(free, bounds, 48.0, 2.2);
            o.canvas.center.x += (r.w - free.w) / 2.0 / o.canvas.zoom;
            (o.refit, o.fitted) = (false, true);
        }
        // Lettering of at least ten pixels, in a few sizes.
        let sizes = [1.0, 1.2, 1.45, 1.75, 2.1, 2.5];
        let size = sizes.into_iter().find(|s| 8.5 * s * o.canvas.zoom >= 9.9).unwrap_or(2.5);
        o.board.letter(size, &mut ui.p);
        let mut canvas = o.canvas;
        o.under = None;
        let zoom = canvas.zoom;
        let bg = canvas.show(ui, "stage", r, |ui, bg| {
            // The background answers in window pixels; the rest is in grid
            // space.
            let pointer = ui.pointer().unwrap_or(vec2(-1e6, -1e6));
            let bg = Response { pointer, drag: bg.drag / zoom, drag_total: bg.drag_total / zoom, ..*bg };
            self.world(ui, desk, o, &bg);
        });
        // Fitting asked for inside stays.
        o.canvas = canvas;
        ui.name("stage", r);
        self.background(ui, desk, o, r, &bg);
    }

    fn world(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open, bg: &Response) {
        paper(ui, o.canvas.zoom);
        self.hands_on_wires(ui, desk, o, bg);
        self.hands_on_parts(ui, desk, o);
        self.paint(ui, desk, o);
        self.hands_on_pins(ui, desk, o);
        self.hands_on_values(ui, desk, o);
        self.hands_on_wipers(ui, desk, o);
        self.unfinished(ui, desk, o);
    }

    fn paint(&mut self, ui: &mut Ui, desk: &Desk, o: &mut Open) {
        let net = o.net_under().or(o.marked);
        for w in &o.picked.wires {
            let points: Vec<Vec2> = w.iter().map(|p| world(*p)).collect();
            ui.p.polyline(&points, (6.0, theme::DYE.alpha(0.55)));
        }
        for p in o.board.circuit.parts.iter().filter(|p| o.picked.parts.contains(&p.id)) {
            let r = grip(p).inset(-3.0);
            ui.p.fill(r, 5.0, theme::DYE.alpha(0.10));
            ui.p.stroke(r, 5.0, 1.2, theme::DYE);
        }
        for id in &o.complaints {
            if let Some(p) = o.board.circuit.part(*id) {
                ui.p.stroke(grip(p).inset(-5.0), 6.0, 1.4, theme::WARN.alpha(0.8));
            }
        }
        let typing = o.typing.as_ref().and_then(|t| o.board.circuit.parts.iter().position(|p| p.id == t.0));
        let now = o.lab.now.fits(&o.board) && o.lab.broken.is_none();
        let now = now.then_some((&o.lab.now, &o.lab.motion));
        schematic::paint(&mut ui.p, &o.board, now, &Style { net, hide_label: typing, ..Default::default() });
        for probe in &o.probes {
            let Some(p) = o.board.circuit.part(probe.part) else { continue };
            let Some(at) = p.terminal_points().get(probe.terminal).map(|p| world(*p)) else { continue };
            probe_tip(ui, at, probe.hue().base);
        }
        for (i, p) in o.board.circuit.parts.iter().enumerate().filter(|p| p.1.is_control()) {
            let turn = o.lab.now.turns.get(i).copied().unwrap_or(schematic::turn(&p.kind));
            let c = match o.source(p.id) {
                Some(Source::Knob { .. }) => o.hue(desk).base,
                Some(Source::Signal { .. }) => theme::BONE_FAINT,
                _ => theme::BONE,
            };
            let at = symbols::place(p, world(p.at), handle(&p.kind, turn));
            ui.p.disc(at, 4.2, theme::FILM, 1.6, c);
        }
    }

    // ---- hands -----------------------------------------------------------------

    fn hands_on_parts(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open) {
        for i in 0..o.board.circuit.parts.len() {
            let part = &o.board.circuit.parts[i];
            let id = part.id;
            let resp = ui.interact(ui.id(("part", id)), grip(part), Sense::CLICK | Sense::DRAG);
            ui.name(&format!("part-{}", if part.label.is_empty() { id.to_string() } else { part.label.clone() }), grip(part));
            if resp.hovered && o.gesture.is_none() {
                o.under = Some(Under::Part(i));
                if self.tool == Tool::Select && self.placing.is_none() {
                    ui.set_cursor(Cursor::Move);
                }
            }
            if self.busy_placing(&resp) {
                continue;
            }
            let shift = ui.mods().shift;
            if resp.pressed && !shift && !o.picked.parts.contains(&id) {
                o.picked = Picked::part(id);
            }
            if resp.clicked {
                if !shift {
                    o.picked = Picked::part(id);
                } else if !o.picked.parts.remove(&id) {
                    o.picked.parts.insert(id);
                }
            }
            if resp.double_clicked && value::main_value(&o.board.circuit.parts[i].kind).is_some() {
                self.type_value(ui, o, i);
            }
            if resp.drag_started {
                if shift {
                    o.picked.parts.insert(id);
                }
                let copy = ui.mods().alt.then(|| edit::copy(&o.board.circuit, &o.picked));
                let (base, picked) = (o.board.circuit.clone(), o.picked.clone());
                o.gesture = Some(Gesture::Move { base, picked, by: [0, 0], copy, changed: false });
                o.stroke += 1;
            }
            if resp.dragging {
                self.drag_parts(desk, o, resp.drag_total);
            }
            if resp.drag_stopped {
                self.drop_parts(desk, o);
            }
            self.part_menu(ui, desk, o, &resp, i);
        }
    }

    fn drag_parts(&mut self, desk: &mut Desk, o: &mut Open, total: Vec2) {
        let to = grid(total);
        let Some(Gesture::Move { base, picked, by, copy, .. }) = &mut o.gesture else { return };
        if *by == to {
            return;
        }
        *by = to;
        let (new, picked) = match copy {
            Some(piece) if to == [0, 0] => (base.clone(), Picked { parts: Default::default(), wires: piece.wires.iter().map(|w| w.points.clone()).collect() }),
            Some(piece) => edit::paste(base, piece, to),
            None => {
                let wires = picked.wires.iter().map(|w| w.iter().map(|p| [p[0] + to[0], p[1] + to[1]]).collect());
                (edit::shift(base, picked, to), Picked { parts: picked.parts.clone(), wires: wires.collect() })
            }
        };
        let name = if copy.is_some() { "Duplicate parts" } else { "Move parts" };
        self.change_in_gesture(desk, o, name, new);
        o.picked = picked;
    }

    fn drop_parts(&mut self, desk: &mut Desk, o: &mut Open) {
        let Some(Gesture::Move { base, picked, by, copy, .. }) = o.gesture.take() else { return };
        // A loose part let go on a wire goes into it.
        if let (Some(id), 1, false) = (picked.parts.first(), picked.parts.len(), by == [0, 0])
            && copy.is_none()
            && edit::is_free(&base, *id)
        {
            let new = edit::splice(edit::shift(&base, &picked, by), *id);
            self.change_in_gesture(desk, o, "Move parts", crate::parts::schematic::tidy::tidy(&new));
        }
        desk.seal();
    }

    fn hands_on_wires(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open, bg: &Response) {
        let reach = (if ui.is_touch() { 14.0 } else { 6.0 }) / o.canvas.zoom.max(0.7);
        let at = ui.pointer().filter(|_| bg.hovered || bg.held);
        let Some(at) = at else { return };
        let drawing = self.tool == Tool::Wire;
        if o.gesture.is_none()
            && let Some(b) = o.board.branch_at(at, reach)
        {
            let segment = nearest_segment(&o.board.branches[b], at);
            o.under = Some(Under::Wire { branch: b, segment });
            if !drawing && self.placing.is_none() {
                let s = &o.board.branches[b].points[segment..];
                ui.set_cursor(if s[0].y == s[1].y { Cursor::ResizeY } else { Cursor::ResizeX });
            }
        }
        if drawing {
            ui.set_cursor(Cursor::Crosshair);
        }
        if self.busy_placing(bg) {
            return;
        }
        let origin = bg.drag_origin();
        let start = bg.drag_started.then(|| o.board.branch_at(origin, reach)).flatten();
        if bg.drag_started && drawing {
            o.gesture = Some(Gesture::Wire { from: grid(origin), to: grid(at) });
        } else if let Some(b) = start {
            let wire = o.board.circuit.wires[b].points.clone();
            let segment = nearest_segment(&o.board.branches[b], origin);
            o.gesture = Some(Gesture::Slide { base: o.board.circuit.clone(), wire, segment, by: [0, 0], changed: false });
            o.stroke += 1;
        } else if bg.drag_started {
            let before = if ui.mods().shift { o.picked.clone() } else { Picked::default() };
            o.gesture = Some(Gesture::Marquee { from: origin, before });
        }
        if bg.dragging {
            self.drag_ground(ui, desk, o, bg, at);
        }
        if bg.drag_stopped {
            match o.gesture.take() {
                Some(Gesture::Wire { from, to }) => self.finish_wire(desk, o, from, to, false),
                Some(Gesture::Slide { .. }) => desk.seal(),
                _ => {}
            }
        }
        if bg.clicked {
            self.click_ground(ui, desk, o, at);
        }
    }

    fn drag_ground(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open, bg: &Response, at: Vec2) {
        let total = grid(bg.drag_total);
        let mut new = None;
        match &mut o.gesture {
            Some(Gesture::Wire { to, .. }) => *to = grid(at),
            Some(Gesture::Slide { base, wire, segment, by, .. }) if *by != total => {
                *by = total;
                new = if total == [0, 0] { Some(base.clone()) } else { edit::slide(base, wire, *segment, total) };
            }
            Some(Gesture::Marquee { from, before }) => {
                let r = Rect::from_points(*from, at);
                let mut picked = before.clone();
                let all = &o.board.circuit;
                picked.parts.extend(all.parts.iter().filter(|p| r.contains(world(p.at))).map(|p| p.id));
                let inside = |w: &&innards_circuit::Wire| w.points.iter().all(|p| r.contains(world(*p)));
                picked.wires.extend(all.wires.iter().filter(inside).map(|w| w.points.clone()));
                o.picked = picked;
                ui.p.fill(r, 2.0, theme::DYE.alpha(0.07));
                ui.p.stroke(r, 2.0, 1.0 / o.canvas.zoom, theme::DYE.alpha(0.8));
            }
            _ => {}
        }
        if let Some(new) = new {
            self.change_in_gesture(desk, o, "Move wire", new);
        }
    }

    fn click_ground(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open, at: Vec2) {
        if self.tool == Tool::Wire {
            match o.gesture.take() {
                Some(Gesture::Wire { from, .. }) => self.finish_wire(desk, o, from, grid(at), true),
                _ => o.gesture = Some(Gesture::Wire { from: grid(at), to: grid(at) }),
            }
        } else if let Some(Under::Wire { branch, .. }) = o.under {
            let wire = o.board.circuit.wires[branch].points.clone();
            if !ui.mods().shift {
                o.picked = Picked::default();
            }
            o.picked.wires.push(wire);
            o.toggle_probe(o.board.branches[branch].net, at);
        } else if !ui.mods().shift {
            o.picked = Picked::default();
        }
    }

    /// Lay the wire. With the wire tool clicking along, the next piece
    /// starts where this one ends, unless it arrived somewhere.
    fn finish_wire(&mut self, desk: &mut Desk, o: &mut Open, from: Pt, to: Pt, go_on: bool) {
        if from == to {
            return;
        }
        let arrived = o.board.terminal_at(world(to), 1.0).is_some() || o.board.branch_at(world(to), 1.0).is_some();
        let new = edit::add_wire(&o.board.circuit, edit::route(&o.board.circuit, from, to));
        self.change(desk, o, "Draw wire", new);
        if go_on && !arrived {
            o.gesture = Some(Gesture::Wire { from: to, to });
        }
    }

    /// Dragging from the end of a part draws a wire.
    fn hands_on_pins(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open) {
        if self.placing.is_some() {
            return;
        }
        let drawing = matches!(o.gesture, Some(Gesture::Wire { .. }));
        let pins: Vec<(usize, usize, Pt)> = (o.board.circuit.parts.iter().enumerate())
            .flat_map(|(i, p)| p.terminal_points().into_iter().enumerate().map(move |(t, at)| (i, t, at)))
            .collect();
        for (i, t, at) in pins {
            let part = o.board.circuit.parts[i].id;
            let area = Rect::from_center(world(at), 11.0, 11.0);
            // Those of a chosen part follow a finger at once.
            let drag = if o.picked.parts.contains(&part) { Sense::GRIP } else { Sense::DRAG };
            let resp = ui.interact(ui.id(("pin", part, t)), area, Sense::CLICK | drag);
            ui.name(&format!("pin-{part}-{t}"), area);
            if resp.hovered || (drawing && grid(ui.pointer().unwrap_or_default()) == at) {
                ui.p.with_glow(0.8, |p| p.ring(world(at), 5.0, 1.4, theme::BONE));
                if !drawing {
                    o.under = Some(Under::Pin { part: i, terminal: t });
                }
                ui.set_cursor(Cursor::Crosshair);
            }
            if resp.clicked {
                if let Some(Gesture::Wire { from, .. }) = o.gesture.take_if(|g| matches!(g, Gesture::Wire { .. })) {
                    self.finish_wire(desk, o, from, at, false);
                } else if self.tool == Tool::Wire {
                    o.gesture = Some(Gesture::Wire { from: at, to: at });
                } else {
                    o.toggle_probe(o.board.nets.terminals[i][t], world(at));
                }
            }
            if resp.drag_started {
                o.gesture = Some(Gesture::Wire { from: at, to: at });
            }
            if let (true, Some(Gesture::Wire { to, .. })) = (resp.dragging, &mut o.gesture) {
                *to = grid(resp.pointer);
            }
            if resp.drag_stopped
                && let Some(Gesture::Wire { from, to }) = o.gesture.take()
            {
                self.finish_wire(desk, o, from, to, false);
            }
        }
    }

    /// Values change by scrolling or dragging over them.
    fn hands_on_values(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open) {
        if self.placing.is_some() || self.tool == Tool::Wire || o.canvas.zoom < 0.55 {
            return;
        }
        if self.typing_field(ui, desk, o) {
            return;
        }
        for i in 0..o.board.circuit.parts.len() {
            let part = o.board.circuit.parts[i].clone();
            if value::main_value(&part.kind).is_none() {
                continue;
            }
            let Some(area) = o.board.labels[i].as_ref().map(|l| l.value_at.inset(-2.0)) else { continue };
            let id = ui.id(("value", part.id));
            let resp = ui.interact(id, area, Sense::CLICK | Sense::DRAG_NOW | Sense::NUDGE);
            ui.name(&format!("value-{}", part.label), area);
            if resp.hovered || resp.held {
                ui.set_cursor(Cursor::ResizeY);
                ui.p.stroke(area, 2.0, 0.8, theme::BONE_DIM);
                o.under = Some(Under::Part(i));
            }
            ui.tooltip(&resp, || {
                Tip::new(value::text(&part.kind)).text("Scroll or drag for the next standard value, with ⇧ in finer steps. Double-click to type, like 4k7 or 220n.")
            });
            let fine = ui.mods().shift;
            if resp.pressed {
                o.picked = Picked::part(part.id);
                o.gesture = Some(Gesture::Value { part: part.id, start: part.kind.clone(), steps: 0, changed: false });
                o.stroke += 1;
            }
            let mut to = None;
            if let (true, Some(Gesture::Value { part: p, start, steps, .. })) = (resp.dragging, &mut o.gesture)
                && *p == part.id
            {
                let n = (-resp.drag_total.y * o.canvas.zoom / 9.0) as i32;
                if n != *steps {
                    *steps = n;
                    to = value::nudge(start, n, fine);
                }
            }
            if resp.released || resp.drag_stopped {
                o.gesture = None;
                desk.seal();
            }
            let scroll = ui.scroll_on(id);
            let scroll = if scroll.y == 0.0 { scroll.x } else { scroll.y };
            let sum = ui.state::<f32>(id);
            *sum += scroll;
            let n = (*sum / 22.0) as i32;
            if n != 0 {
                *sum = 0.0;
                to = value::nudge(&part.kind, n, fine);
            }
            if let Some(v) = to {
                let mut kind = part.kind.clone();
                value::set_main(&mut kind, v);
                self.set_kind(desk, o, part.id, kind, true);
            }
            if resp.double_clicked {
                self.type_value(ui, o, i);
            }
        }
    }

    pub(super) fn type_value(&mut self, ui: &mut Ui, o: &mut Open, i: usize) {
        let part = &o.board.circuit.parts[i];
        let Some(m) = value::main_value(&part.kind) else { return };
        o.typing = Some((part.id, value::eng(m.value, m.unit), true));
        o.gesture = None;
        ui.request_redraw();
    }

    /// The value being typed, in place. True while it is open.
    fn typing_field(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open) -> bool {
        let Some((id, mut text, fresh)) = o.typing.take() else { return false };
        let Some(i) = o.board.circuit.parts.iter().position(|p| p.id == id) else { return false };
        let part = o.board.circuit.parts[i].clone();
        let (Some(l), Some(m)) = (&o.board.labels[i], value::main_value(&part.kind)) else { return false };
        let size = o.board.text;
        let area = rect(l.value_at.x - 5.0 * size, l.value_at.y - 4.0 * size, 70.0 * size, 19.0 * size);
        ui.p.text_in(l.name_at, Align::Center, &l.name, &name_style(o.board.text));
        let field = TextField::new(("typed", id)).style(value_style(o.board.text));
        if fresh {
            let id = field.id(ui);
            ui.set_focus(id);
        }
        let resp = field.show(ui, area, &mut text);
        ui.name("typing", area);
        if resp.finished() {
            match value::parse(&text, m.unit) {
                Some(v) => {
                    let mut kind = part.kind.clone();
                    value::set_main(&mut kind, v);
                    if kind != part.kind {
                        self.set_kind(desk, o, id, kind, false);
                    }
                }
                None => desk.complain(format!("“{text}” is no value. Try 4k7, 220n or 1M.")),
            }
        } else if resp.status != innards_ui::widgets::TextStatus::Cancelled {
            o.typing = Some((id, text, false));
        }
        true
    }

    /// Pots are turned by their arrow.
    fn hands_on_wipers(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open) {
        if self.placing.is_some() || self.tool == Tool::Wire {
            return;
        }
        for i in 0..o.board.circuit.parts.len() {
            let part = o.board.circuit.parts[i].clone();
            if !part.is_control() {
                continue;
            }
            let source = o.source(part.id).cloned();
            let turn = o.lab.now.turns.get(i).copied().unwrap_or(schematic::turn(&part.kind));
            let at = symbols::place(&part, world(part.at), handle(&part.kind, turn));
            let area = Rect::from_center(at, 15.0, 15.0);
            let id = ui.id(("wiper", part.id));
            let resp = ui.interact(id, area, Sense::DRAG_NOW | Sense::NUDGE);
            ui.name(&format!("wiper-{}", part.label), area);
            let driven = matches!(source, Some(Source::Signal { .. }));
            if resp.hovered || resp.held {
                o.under = Some(Under::Part(i));
                ui.set_cursor(if driven { Cursor::NotAllowed } else { Cursor::Grab });
                let hue = if matches!(source, Some(Source::Knob { .. })) { o.hue(desk).base } else { theme::BONE };
                ui.p.with_glow(1.0, |p| p.disc(at, 5.6, hue, 1.0, theme::BONE));
                let text = format!("{:.0} %", turn * 100.0);
                let flag = at + vec2(0.0, 19.0);
                ui.p.text_in(Rect::from_center(flag, 50.0, 12.0), Align::Center, &text, &value_style(o.board.text));
            }
            ui.tooltip(&resp, || match &source {
                Some(Source::Knob { name, .. }) => Tip::new(part.label.clone()).text(format!("Drag to turn. This is the knob “{name}” on the front of the device.")),
                Some(Source::Signal { name, .. }) => Tip::new(part.label.clone()).text(format!("Moved by the signal of “{name}”.")),
                _ => Tip::new(part.label.clone()).text("Drag to turn. No knob on the front moves it; the card can add one."),
            });
            if driven {
                continue;
            }
            if resp.pressed {
                o.picked = Picked::part(part.id);
                o.gesture = Some(Gesture::Turn { part: part.id, start: turn });
                o.stroke += 1;
            }
            if let (true, Some(Gesture::Turn { start, .. })) = (resp.dragging, &o.gesture) {
                // Along the body, whichever way the part lies; and up is
                // always more.
                let a = symbols::place(&part, Vec2::ZERO, (-1.0, 0.0));
                let along = resp.drag_total.dot(a) / GRID;
                let across = if a.x.abs() > a.y.abs() { -resp.drag_total.y } else { 0.0 };
                let sign = if matches!(part.kind, PartKind::Pot { .. }) { 1.0 } else { -1.0 };
                let to = start + (sign * along + across) / (2.0 * GRID);
                self.turn(desk, o, part.id, to.clamp(0.0, 1.0));
            }
            if resp.released || resp.drag_stopped {
                o.gesture = None;
                desk.seal();
            }
            let scroll = ui.scroll_on(id).y;
            if scroll != 0.0 {
                self.turn(desk, o, part.id, (turn + scroll * 0.003).clamp(0.0, 1.0));
            }
        }
    }

    // ---- unfinished business -----------------------------------------------------

    fn unfinished(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open) {
        if let Some(Gesture::Wire { from, to }) = &mut o.gesture {
            if let (true, Some(p)) = (self.tool == Tool::Wire && !ui.pointer_down(), ui.pointer()) {
                *to = grid(p);
            }
            let (from, to) = (*from, *to);
            ui.p.circle(world(from), 3.0, theme::DYE);
            if from != to {
                let way: Vec<Vec2> = edit::route(&o.board.circuit, from, to).into_iter().map(world).collect();
                ui.p.with_glow(0.6, |p| p.polyline(&way, Stroke::new(1.6, theme::DYE)));
                ui.p.ring(world(to), 4.5, 1.2, theme::DYE);
            }
        }
        let Some(placing) = self.placing.clone() else { return };
        let Some(p) = ui.pointer() else { return };
        let at = grid(p);
        let part = innards_circuit::Part { id: 0, label: String::new(), kind: placing.kind.clone(), at, rot: placing.rot, flip: placing.flip };
        ui.p.with_opacity(0.85, |p| {
            symbols::draw(p, &part, world(at), symbols::Ink::plain(theme::DYE.mix(theme::BONE, 0.45), 1.5));
            for t in part.terminal_points() {
                p.ring(world(t), 3.0, 1.0, theme::DYE);
            }
        });
        ui.set_cursor(Cursor::Copy);
        if std::mem::take(&mut self.drop_now) {
            self.put_down(desk, o, at, false);
        }
    }

    /// Put the part from the drawer here.
    pub(super) fn put_down(&mut self, desk: &mut Desk, o: &mut Open, at: Pt, more: bool) {
        let Some(p) = self.placing.clone() else { return };
        let (new, id) = edit::add(&o.board.circuit, p.kind.clone(), at, p.rot, p.flip);
        self.change(desk, o, &format!("Add {}", explain::name(&p.kind).to_lowercase()), new);
        o.picked = Picked::part(id);
        if !more {
            self.placing = None;
        }
    }

    /// While a part is on its way, clicks put it down.
    fn busy_placing(&self, _resp: &Response) -> bool {
        self.placing.is_some()
    }

    fn background(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open, r: Rect, bg: &Response) {
        if self.placing.is_some() {
            // Everything on the stage is now a place to put it.
            let resp = ui.interact(ui.id("place"), r, Sense::CLICK);
            if resp.clicked {
                let at = grid(o.canvas.to_world(r, resp.pointer));
                self.put_down(desk, o, at, ui.mods().shift);
            }
            if resp.secondary_clicked {
                self.placing = None;
            }
            return;
        }
        if o.board.circuit.parts.is_empty() {
            let text = "An empty board. Take parts from the left, or start from a stock circuit.";
            if innards_ui::widgets::empty_state(ui, r, Icon::Circuit, text, "Stock circuits") {
                self.gallery.open = true;
            }
        }
        let under = o.under;
        ui.context_menu(bg, |m| {
            if let Some(Under::Wire { branch, .. }) = under {
                let Some(b) = o.board.branches.get(branch) else { return };
                let (net, points) = (b.net, o.board.circuit.wires[branch].points.clone());
                if m.item_with(Icon::Eye, "Pin to the scope", "") {
                    o.toggle_probe(net, b.points[0]);
                }
                if m.item_with(Icon::Trash, "Delete wire", "backspace") {
                    let new = edit::delete(&o.board.circuit, &Picked { wires: vec![points], ..Default::default() });
                    self.change(desk, o, "Delete wire", new);
                }
            } else {
                if m.item_with(Icon::Paste, "Paste", "cmd+v") {
                    self.wish = Some(super::Wish::Paste);
                }
                if m.item_with(Icon::Fit, "Fit to view", "0") {
                    o.refit = true;
                }
                if m.item_with(Icon::Circuit, "Stock circuits…", "") {
                    self.gallery.open = true;
                }
            }
        });
        if let (true, Some(Under::Wire { branch, .. })) = (bg.hovered && o.gesture.is_none(), under) {
            let net = o.board.branches[branch].net;
            let v = o.lab.now.volts.get(net).copied().unwrap_or(0.0);
            let name = net_name(&o.board, net);
            ui.tooltip(bg, || Tip::new(name).value(reading(v as f64, "V")).text("Click to pin it to the scope, drag to move the wire."));
        }
    }

    fn part_menu(&mut self, ui: &mut Ui, desk: &mut Desk, o: &mut Open, resp: &Response, i: usize) {
        if resp.secondary_clicked && !o.picked.parts.contains(&o.board.circuit.parts[i].id) {
            o.picked = Picked::part(o.board.circuit.parts[i].id);
        }
        let part = o.board.circuit.parts[i].clone();
        let mut kind = None;
        ui.context_menu(resp, |m| {
            use super::Wish;
            for (icon, text, key, wish) in [
                (Icon::Rotate, "Rotate", "t", Wish::Rotate),
                (Icon::Mirror, "Mirror", "m", Wish::Mirror),
                (Icon::Duplicate, "Duplicate", "cmd+d", Wish::Duplicate),
                (Icon::Copy, "Copy", "cmd+c", Wish::Copy),
                (Icon::Trash, "Delete", "backspace", Wish::Delete),
            ] {
                if m.item_with(icon, text, key) {
                    self.wish = Some(wish);
                }
            }
            let models = explain::models(&part.kind);
            if !models.is_empty() {
                m.separator();
                m.heading(if part.is_control() { "Taper" } else { "Model" });
                for (name, k) in models {
                    if m.check(name, k == part.kind) {
                        kind = Some(k);
                    }
                }
            }
        });
        if let Some(k) = kind {
            self.set_kind(desk, o, part.id, k, false);
        }
    }
}

/// Where a pot is held: the tail of its arrow.
fn handle(k: &PartKind, turn: f32) -> (f32, f32) {
    match k {
        PartKind::Pot { .. } => (0.99 * (1.0 - 2.0 * turn), 1.25),
        _ => (-0.75, 0.85),
    }
}

fn nearest_segment(b: &Branch, p: Vec2) -> usize {
    let far = |s: &[Vec2]| schematic::board::distance(p, s[0], s[1]);
    let all = b.points.windows(2).map(far).enumerate();
    all.min_by(|a, b| a.1.total_cmp(&b.1)).map_or(0, |x| x.0)
}

/// A faint grid that thins out when zoomed away.
fn paper(ui: &mut Ui, zoom: f32) {
    let r = ui.p.clip_bounds();
    let step = if zoom < 0.8 { GRID * 4.0 } else { GRID * 2.0 };
    let c = theme::BONE_FAINT.alpha(0.22);
    let (x0, y0) = ((r.x / step).ceil() as i32, (r.y / step).ceil() as i32);
    let (x1, y1) = ((r.right() / step) as i32, (r.bottom() / step) as i32);
    let size = 1.1 / zoom;
    for y in y0..=y1 {
        // A dotted line is one shape for a whole row.
        let y = y as f32 * step;
        let (a, b) = (vec2(x0 as f32 * step - size / 2.0, y), vec2(x1 as f32 * step + size, y));
        ui.p.line(a, b, Stroke::new(size, c).dashed(size, step - size).butt());
    }
}

/// A test clip on a wire.
fn probe_tip(ui: &mut Ui, at: Vec2, c: Color) {
    let to = at + vec2(9.0, -11.0);
    ui.p.with_glow(0.8, |p| {
        p.line(at, to, (1.3, c));
        p.circle(at, 2.6, c);
        p.disc(to + vec2(2.6, -3.2), 4.0, theme::FILM, 1.5, c);
    });
}

impl Open {
    pub fn net_under(&self) -> Option<usize> {
        match self.under? {
            Under::Wire { branch, .. } => self.board.branches.get(branch).map(|b| b.net),
            Under::Pin { part, terminal } => self.board.nets.terminals.get(part)?.get(terminal).copied(),
            Under::Part(_) => None,
        }
    }

    /// Pin a net to the scope or take it off; the oldest makes room.
    pub fn toggle_probe(&mut self, net: usize, at: Vec2) {
        if let Some(i) = self.probes.iter().position(|p| p.net(&self.board) == Some(net)) {
            self.probes.remove(i);
            return;
        }
        let parts = self.board.circuit.parts.iter().zip(&self.board.nets.terminals);
        let pins = parts.flat_map(|(p, n)| {
            let all = p.terminal_points().into_iter().zip(n).enumerate();
            all.filter(|(_, (_, n))| **n == net).map(|(t, (at, _))| (p.id, t, world(at))).collect::<Vec<_>>()
        });
        let Some((part, terminal, _)) = pins.min_by(|a, b| a.2.distance(at).total_cmp(&b.2.distance(at))) else { return };
        if self.probes.len() == 4 {
            self.probes.remove(0);
        }
        let color = (0..4).find(|c| self.probes.iter().all(|p| p.color != *c)).unwrap_or(0);
        self.probes.push(Probe { part, terminal, color });
    }
}
