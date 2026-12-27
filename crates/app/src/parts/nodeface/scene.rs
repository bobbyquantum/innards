//! Where everything in a patch is.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use innards_host::time::Instant;

use innards_engine::{Edge, NodeId, NodeKind, Patch, Port, Prim};
use innards_ui::theme::Hue;
use innards_ui::{Cable, Lane, Painter, Rect, Vec2, rect, vec2};

use super::arrange::{Kind, Link, Part, arrange};
use super::{Face, Role, Shape, docks, layouts, route};

pub struct Item {
    pub id: NodeId,
    pub face: Face,
    pub at: Vec2,
    /// It holds its signal back, so that a loop can close here.
    waits: bool,
}

impl Item {
    pub fn rect(&self) -> Rect {
        rect(self.at.x, self.at.y, self.face.size.x, self.face.size.y)
    }
    pub fn input(&self, i: usize) -> Vec2 {
        self.face.inputs.get(i).map_or(self.at, |s| self.at + s.at)
    }
    pub fn output(&self, i: usize) -> Vec2 {
        self.face.outputs.get(i).map_or(self.at, |s| self.at + s.at)
    }
}

/// A drawn cable, by index into [`Scene::items`].
#[derive(Clone, Copy, Debug)]
pub struct Wire {
    pub edge: Edge,
    pub from: usize,
    pub to: usize,
    /// The way around what is between its ends.
    pub lane: Option<Lane>,
}

#[derive(Default)]
pub struct Scene {
    pub items: Vec<Item>,
    pub index: HashMap<NodeId, usize>,
    /// Constants shown as the value of an input.
    pub docked: HashMap<NodeId, Port>,
    pub wires: Vec<Wire>,
    /// The cable in each input.
    pub into: HashMap<Port, usize>,
    /// All parts, and cables that swing out further.
    pub bounds: Rect,
}

impl Scene {
    /// Nodes without a position take the one in `places`, which grows by
    /// those that aren't in there yet. The patch itself is never touched.
    pub fn new(p: &Patch, places: &mut HashMap<NodeId, [f32; 2]>) -> Scene {
        let docked = docks(p);
        let source: HashMap<Port, Edge> = p.edges.iter().map(|e| (e.to, *e)).collect();
        let kinds: HashMap<NodeId, &NodeKind> = p.nodes.iter().map(|n| (n.id, &n.kind)).collect();
        let mut items = Vec::with_capacity(p.nodes.len());
        for n in p.nodes.iter().filter(|n| !docked.contains_key(&n.id)) {
            let rest = |i: usize| match source.get(&Port { node: n.id, port: i }) {
                None => Some(None),
                Some(e) if docked.contains_key(&e.from.node) => match kinds.get(&e.from.node) {
                    Some(NodeKind::Prim(Prim::Const(v))) => Some(Some((e.from.node, *v))),
                    _ => None,
                },
                Some(_) => None,
            };
            let waits = matches!(n.kind, NodeKind::Prim(Prim::Delay1));
            items.push(Item { id: n.id, face: Face::new(p, n, &rest), at: Vec2::ZERO, waits });
        }
        let index: HashMap<NodeId, usize> = items.iter().enumerate().map(|(i, x)| (x.id, i)).collect();
        // A broken patch may name sockets that do not exist: nothing to draw
        // there, and the problem bar tells.
        let wire = |e: &Edge| {
            let (from, to) = (*index.get(&e.from.node)?, *index.get(&e.to.node)?);
            items[from].face.outputs.get(e.from.port)?;
            items[to].face.inputs.get(e.to.port)?;
            Some(Wire { edge: *e, from, to, lane: None })
        };
        let wires: Vec<Wire> = p.edges.iter().filter_map(wire).collect();
        let into = wires.iter().enumerate().map(|(i, w)| (w.edge.to, i)).collect();
        let mut s = Scene { items, index, docked, wires, into, bounds: Rect::ZERO };
        s.settle(p, places);
        s.route();
        s.bounds = s.extent();
        s
    }

    fn settle(&mut self, p: &Patch, places: &mut HashMap<NodeId, [f32; 2]>) {
        let known = |s: &Scene, places: &HashMap<NodeId, [f32; 2]>| -> Vec<Option<[f32; 2]>> {
            let own: HashMap<NodeId, Option<[f32; 2]>> = p.nodes.iter().map(|n| (n.id, n.pos)).collect();
            s.items.iter().map(|i| own.get(&i.id).copied().flatten().or(places.get(&i.id).copied())).collect()
        };
        let mut at = known(self, places);
        if at.iter().all(Option::is_none) {
            places.extend(self.arranged());
            at = known(self, places);
        }
        for (item, q) in self.items.iter_mut().zip(&at) {
            if let Some(q) = q {
                item.at = vec2(q[0], q[1]);
            }
        }
        // Newcomers: beside what they are wired to.
        for i in 0..self.items.len() {
            if at[i].is_some() {
                continue;
            }
            let size = self.items[i].face.size;
            let after = self.wires.iter().find(|w| w.from == i && at[w.to].is_some());
            let before = self.wires.iter().find(|w| w.to == i && at[w.from].is_some());
            let want = match (after, before) {
                (Some(w), _) => {
                    let to = &self.items[w.to];
                    vec2(to.at.x - size.x - 60.0, to.input(w.edge.to.port).y - size.y * 0.5)
                }
                (_, Some(w)) => {
                    let from = &self.items[w.from];
                    vec2(from.rect().right() + 60.0, from.output(w.edge.from.port).y - size.y * 0.5)
                }
                _ => vec2(0.0, self.bounds_of(&at).bottom() + 40.0),
            };
            let free = self.free_spot(want, size, &at);
            self.items[i].at = free;
            at[i] = Some([free.x, free.y]);
            places.insert(self.items[i].id, [free.x, free.y]);
        }
    }

    fn bounds_of(&self, at: &[Option<[f32; 2]>]) -> Rect {
        let placed = self.items.iter().zip(at).filter(|(_, a)| a.is_some()).map(|(i, _)| i.rect());
        placed.reduce(|a, b| a.union(b)).unwrap_or(Rect::ZERO)
    }

    fn free_spot(&self, want: Vec2, size: Vec2, at: &[Option<[f32; 2]>]) -> Vec2 {
        let hit = |p: Vec2| {
            let r = rect(p.x, p.y, size.x, size.y).inset(-5.0);
            self.items.iter().zip(at).any(|(i, a)| a.is_some() && i.rect().intersects(r))
        };
        let p = (0..60)
            .map(|k| vec2(want.x, want.y + (k as f32 / 2.0).ceil() * 22.0 * if k % 2 == 0 { 1.0 } else { -1.0 }))
            .find(|p| !hit(*p))
            .unwrap_or(want);
        vec2(p.x.round(), p.y.round())
    }

    /// Fresh positions for everything: signal runs from left to right, in
    /// rows if it is long.
    pub fn arranged(&self) -> HashMap<NodeId, [f32; 2]> {
        let parts: Vec<Part> = self
            .items
            .iter()
            .map(|i| Part {
                size: i.face.size,
                kind: match i.face.shape {
                    Shape::Knob | Shape::Tag | Shape::Number => Kind::Source,
                    Shape::Input => Kind::In,
                    Shape::Output => Kind::Out,
                    s if s.is_plate() => Kind::Plate,
                    _ => Kind::Op,
                },
                ins: i.face.inputs.iter().map(|s| s.at.y).collect(),
                outs: i.face.outputs.iter().map(|s| s.at.y).collect(),
            })
            .collect();
        let links: Vec<Link> = self
            .wires
            .iter()
            .map(|w| {
                let (out, input) = (w.edge.from.port, w.edge.to.port);
                let source = parts[w.from].kind == Kind::Source;
                let heard = |s: &super::Socket| s.role == Role::Audio;
                let sound = !source && heard(&self.items[w.from].face.outputs[out]) && heard(&self.items[w.to].face.inputs[input]);
                let back = self.items[w.to].waits && self.leads(w.to, w.from);
                Link { from: w.from, out, to: w.to, input, sound, back }
            })
            .collect();
        let at = arrange(&parts, &links);
        self.items.iter().zip(at).map(|(i, q)| (i.id, [q.x, q.y])).collect()
    }

    /// Does the signal of `a` arrive at `b`?
    fn leads(&self, a: usize, b: usize) -> bool {
        let mut seen = vec![false; self.items.len()];
        let mut todo = vec![a];
        while let Some(i) = todo.pop() {
            if i == b {
                return true;
            }
            if !std::mem::replace(&mut seen[i], true) {
                todo.extend(self.wires.iter().filter(|w| w.from == i).map(|w| w.to));
            }
        }
        false
    }

    /// Cables go around what is in their way.
    fn route(&mut self) {
        let boxes: Vec<Rect> = self.items.iter().map(Item::rect).collect();
        let wires: Vec<route::Wire> = self
            .wires
            .iter()
            .map(|w| route::Wire {
                a: self.items[w.from].output(w.edge.from.port),
                b: self.items[w.to].input(w.edge.to.port),
                from: w.from,
                to: w.to,
                out: w.edge.from.port,
            })
            .collect();
        for (w, lane) in self.wires.iter_mut().zip(route::lanes(&boxes, &wires).0) {
            w.lane = lane;
        }
    }

    fn extent(&self) -> Rect {
        let loops = self.wires.iter().filter(|w| w.lane.is_some()).map(|w| self.cable(w).swept());
        self.items.iter().map(Item::rect).chain(loops).reduce(|a, b| a.union(b)).unwrap_or(rect(-200.0, -120.0, 400.0, 240.0))
    }
    /// Where everything is drawn, to be written into the patch.
    pub fn places(&self) -> HashMap<NodeId, [f32; 2]> {
        self.items.iter().map(|i| (i.id, [i.at.x, i.at.y])).collect()
    }
    /// The cable of a wire at rest.
    pub fn cable(&self, w: &Wire) -> Cable<'static> {
        let (a, b) = (self.items[w.from].output(w.edge.from.port), self.items[w.to].input(w.edge.to.port));
        Cable::new(a, b, innards_ui::theme::NEUTRAL).lane(w.lane)
    }
    pub fn get(&self, id: NodeId) -> Option<&Item> {
        self.index.get(&id).map(|i| &self.items[*i])
    }
}

/// A patch reduced to boxes and lines, for small pictures.
pub struct Outline {
    pub bounds: Rect,
    boxes: Vec<(Rect, bool)>,
    lines: Vec<Line>,
}

struct Line {
    points: Vec<Vec2>,
    /// The output it comes from.
    from: Port,
}

/// Where the patch is in memory, how big it is, and its name.
pub(super) type Key = (usize, usize, usize, String);

thread_local! {
    static OUTLINES: RefCell<HashMap<Key, Rc<Outline>>> = RefCell::default();
    /// When the last one was drawn up, and the time spent without a pause.
    static SPENT: Cell<Option<(Instant, f32)>> = const { Cell::new(None) };
}

/// The outline of a patch, unless enough of them were drawn up just now: a
/// device with many sub-patches opens at once and their insides follow within
/// a few frames.
pub fn outline_soon(p: &Patch) -> Option<Rc<Outline>> {
    /// Milliseconds of work in one go, and the pause that ends it.
    const MOST: f32 = 7.0;
    const PAUSE: f32 = 4.0;
    let known = OUTLINES.with_borrow(|all| all.get(&key(p)).cloned());
    if known.is_some() {
        return known;
    }
    let ms = |t: Instant| t.elapsed().as_secs_f32() * 1000.0;
    let (last, spent) = SPENT.get().filter(|s| ms(s.0) < PAUSE).unwrap_or((Instant::now(), 0.0));
    if spent > MOST {
        // Only the pause since the last one counts.
        SPENT.set(Some((last, spent)));
        return None;
    }
    let mut places = HashMap::new();
    if unplaced(p, &places) {
        places = layouts::places(p, Duration::ZERO)?;
    }
    let begun = Instant::now();
    let out = outline_at(p, places);
    SPENT.set(Some((Instant::now(), spent + ms(begun))));
    Some(out)
}

pub(super) fn key(p: &Patch) -> Key {
    let place = p.nodes.iter().filter_map(|n| n.pos).map(|p| p[0].to_bits() as usize ^ p[1].to_bits() as usize).sum();
    (p as *const Patch as usize, p.nodes.len() * 1000 + p.edges.len(), place, p.name.clone())
}

/// Does everything still need a place? Finding them takes a while.
pub fn unplaced(p: &Patch, places: &HashMap<NodeId, [f32; 2]>) -> bool {
    p.nodes.iter().all(|n| n.pos.is_none() && !places.contains_key(&n.id))
}

/// Cached; works for patches that have never been laid out.
pub fn outline(p: &Patch) -> Rc<Outline> {
    outline_at(p, HashMap::new())
}

fn outline_at(p: &Patch, mut places: HashMap<NodeId, [f32; 2]>) -> Rc<Outline> {
    OUTLINES.with_borrow_mut(|all| {
        if all.len() > 2000 {
            all.clear();
        }
        all.entry(key(p))
            .or_insert_with(|| Rc::new(Outline::of(&Scene::new(p, &mut places))))
            .clone()
    })
}

/// Use this one for `p` from now on.
pub fn keep_outline(p: &Patch, o: Outline) {
    OUTLINES.with_borrow_mut(|all| all.insert(key(p), Rc::new(o)));
}

/// The inside of a patch, faintly: as if seen through its case. `light` is
/// how much runs through a cable, 0..1, by the output it comes from.
pub fn xray(p: &mut Painter, patch: &Arc<Patch>, r: Rect, hue: Hue, strength: f32, light: &dyn Fn(Port) -> f32) {
    if let Some(o) = outline_soon(patch) {
        o.draw(p, r, hue, strength, light);
    }
}

/// How much smaller an outline of `world` is drawn in `r`.
pub fn outline_scale(world: Rect, r: Rect) -> f32 {
    (r.w / world.w.max(1.0)).min(r.h / world.h.max(1.0)).min(0.6)
}

impl Outline {
    pub fn of(s: &Scene) -> Self {
        let boxes = s.items.iter().map(|i| (i.rect(), i.face.shape.is_plate())).collect();
        let line = |w: &Wire| {
            let c = s.cable(w);
            let n = if c.lane.is_some() { 90 } else { 16 };
            Line { points: (0..=n).map(|i| c.point(i as f32 / n as f32)).collect(), from: w.edge.from }
        };
        Self { bounds: s.bounds, boxes, lines: s.wires.iter().map(line).collect() }
    }

    /// The outputs its cables come from.
    pub fn signals(&self) -> impl Iterator<Item = Port> + '_ {
        self.lines.iter().map(|l| l.from)
    }

    /// So small that only the shape of the whole is left.
    pub fn dots(&self, p: &mut Painter, r: Rect, hue: Hue) {
        let b = self.bounds;
        let k = outline_scale(b, r);
        let to = |q: Vec2| r.center() + (q - b.center()) * k;
        for l in &self.lines {
            let line: Vec<Vec2> = l.points.iter().step_by(3).chain(l.points.last()).map(|q| to(*q)).collect();
            p.polyline(&line, (0.5, hue.dim));
        }
        for (q, plate) in &self.boxes {
            let q = Rect::from_points(to(q.min()), to(q.max()));
            let q = Rect::from_center(q.center(), q.w.max(1.4), q.h.max(1.4));
            p.fill(q, 0.8, if *plate { hue.base } else { hue.base.alpha(0.6) });
        }
    }

    pub fn draw(&self, p: &mut Painter, r: Rect, hue: Hue, strength: f32, light: &dyn Fn(Port) -> f32) {
        let b = self.bounds;
        let k = outline_scale(b, r);
        let to = |q: Vec2| r.center() + (q - b.center()) * k;
        let w = 1.0f32.min(0.4 + k * 2.0);
        let mut points = Vec::with_capacity(91);
        for l in &self.lines {
            points.clear();
            points.extend(l.points.iter().map(|q| to(*q)));
            let lit = light(l.from).clamp(0.0, 1.0);
            if lit > 0.02 {
                let c = hue.base.mix(hue.bright, lit * 0.7).alpha((0.45 + 0.55 * lit) * strength.max(lit));
                p.with_glow(lit * 1.3, |p| p.polyline(&points, (w * (1.0 + 0.7 * lit), c)));
            } else {
                p.polyline(&points, (w, hue.base.alpha(0.42 * strength)));
            }
        }
        for (q, plate) in &self.boxes {
            let (a, z) = (to(q.min()), to(q.max()));
            let q = Rect::from_points(a, z);
            let round = (8.0 * k).max(1.0).min(q.h * 0.5);
            let edge = hue.base.alpha(if *plate { 0.75 } else { 0.45 } * strength);
            p.plate(q, round, innards_ui::theme::PLATE.alpha(0.7), p.hair().max(0.6), edge);
        }
    }
}
