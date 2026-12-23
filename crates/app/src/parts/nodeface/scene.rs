//! Where everything in a patch is.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use innards_engine::{Edge, NodeId, NodeKind, Patch, Port, Prim, layout_spaced};
use innards_ui::theme::Hue;
use innards_ui::{Cable, Painter, Rect, Vec2, rect, vec2};

use super::{Face, Shape, docks};

pub struct Item {
    pub id: NodeId,
    pub face: Face,
    pub at: Vec2,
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
            items.push(Item { id: n.id, face: Face::new(p, n, &rest), at: Vec2::ZERO });
        }
        let index: HashMap<NodeId, usize> = items.iter().enumerate().map(|(i, x)| (x.id, i)).collect();
        // A broken patch may name sockets that do not exist: nothing to draw
        // there, and the problem bar tells.
        let wire = |e: &Edge| {
            let (from, to) = (*index.get(&e.from.node)?, *index.get(&e.to.node)?);
            items[from].face.outputs.get(e.from.port)?;
            items[to].face.inputs.get(e.to.port)?;
            Some(Wire { edge: *e, from, to })
        };
        let wires: Vec<Wire> = p.edges.iter().filter_map(wire).collect();
        let into = wires.iter().enumerate().map(|(i, w)| (w.edge.to, i)).collect();
        let mut s = Scene { items, index, docked, wires, into };
        s.settle(p, places);
        s
    }

    fn settle(&mut self, p: &Patch, places: &mut HashMap<NodeId, [f32; 2]>) {
        let known = |s: &Scene, places: &HashMap<NodeId, [f32; 2]>| -> Vec<Option<[f32; 2]>> {
            let own: HashMap<NodeId, Option<[f32; 2]>> = p.nodes.iter().map(|n| (n.id, n.pos)).collect();
            s.items.iter().map(|i| own.get(&i.id).copied().flatten().or(places.get(&i.id).copied())).collect()
        };
        let mut at = known(self, places);
        if at.iter().all(Option::is_none) {
            places.extend(self.arranged(p));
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

    /// Fresh positions for everything: signal runs from left to right.
    pub fn arranged(&self, p: &Patch) -> HashMap<NodeId, [f32; 2]> {
        let face = |id: NodeId| self.index.get(&id).map(|i| &self.items[*i].face);
        let crowd = self.items.len() > 60;
        let mut places = layout_spaced(
            p,
            &|n| face(n.id).map(|f| [f.size.x, f.size.y]),
            &|n, port, input| {
                let f = face(n.id);
                let s = f.and_then(|f| if input { f.inputs.get(port) } else { f.outputs.get(port) });
                s.map_or(0.0, |s| s.at.y)
            },
            if crowd { 72.0 } else { 104.0 },
            &|n| match face(n.id).map(|f| f.shape) {
                Some(Shape::Knob | Shape::Tag | Shape::Number) => 6.0,
                Some(s) if s.is_plate() => 32.0,
                _ => 16.0,
            },
        );
        self.snug(&mut places, if crowd { 40.0 } else { 52.0 });
        places
    }

    /// Columns are as wide as their widest node, which leaves small ones
    /// with long cables. Pull every node towards what it feeds.
    fn snug(&self, places: &mut HashMap<NodeId, [f32; 2]>, gap: f32) {
        let mut at: Vec<Vec2> =
            self.items.iter().map(|i| places.get(&i.id).map_or(Vec2::ZERO, |p| vec2(p[0], p[1]))).collect();
        let was: Vec<f32> = at.iter().map(|p| p.x).collect();
        let boxed = |i: usize, at: &[Vec2]| rect(at[i].x, at[i].y, self.items[i].face.size.x, self.items[i].face.size.y);
        // Room between two boxes above each other, and beside each other.
        let slack = |i: usize| -> f32 { if self.items[i].face.shape.is_plate() { 12.0 } else { 3.0 } };
        let mut order: Vec<usize> = (0..at.len()).collect();
        order.sort_by(|a, b| was[*b].total_cmp(&was[*a]));
        let mut done: Vec<usize> = Vec::new();
        for &i in &order {
            let size = self.items[i].face.size;
            // A steep cable needs more room to turn.
            let reach = |w: &Wire| {
                let y0 = at[w.from].y + self.items[w.from].face.outputs[w.edge.from.port].at.y;
                let y1 = at[w.to].y + self.items[w.to].face.inputs[w.edge.to.port].at.y;
                at[w.to].x - gap - ((y1 - y0).abs() * 0.16).min(60.0)
            };
            let ahead = self.wires.iter().filter(|w| w.from == i && was[w.to] > was[i] + 1.0);
            let Some(mut right) = ahead.map(reach).reduce(f32::min) else {
                done.push(i);
                continue;
            };
            for _ in 0..self.items.len() {
                let r = rect(right - size.x, at[i].y, size.x, size.y);
                let hit = done.iter().find(|j| {
                    let s = f32::max(slack(i), slack(**j));
                    let q = boxed(**j, &at);
                    q.y < r.bottom() + s && r.y < q.bottom() + s && q.x < r.right() + 24.0 && r.x < q.right() + 24.0
                });
                match hit {
                    Some(j) => right = at[*j].x - 25.0,
                    None => break,
                }
            }
            at[i].x = right - size.x;
            done.push(i);
        }
        self.clear_cables(&mut at);
        for (i, item) in self.items.iter().enumerate() {
            places.insert(item.id, [at[i].x.round(), at[i].y.round()]);
        }
    }

    /// Boxes in the way of cables that only pass by move up or down.
    #[allow(clippy::type_complexity)]
    fn clear_cables(&self, at: &mut Vec<Vec2>) {
        let (n, w) = (self.items.len(), self.wires.len());
        if w == 0 || n < 3 {
            return;
        }
        let mut budget = (15_000_000 / (n * w * 20)).clamp(4, 260);
        let boxed = |i: usize, at: &[Vec2]| rect(at[i].x, at[i].y, self.items[i].face.size.x, self.items[i].face.size.y);
        let ends = |w: &Wire, at: &[Vec2]| {
            let a = at[w.from] + self.items[w.from].face.outputs[w.edge.from.port].at;
            let b = at[w.to] + self.items[w.to].face.inputs[w.edge.to.port].at;
            (a, b)
        };
        // How much of all cables is hidden, by the box that hides it, and
        // how far they climb.
        let look = |at: &[Vec2]| {
            let boxes: Vec<Rect> = (0..n).map(|i| boxed(i, at).inset(-5.0)).collect();
            let (mut cost, mut hides) = (0.0f32, vec![(0.0f32, 0.0f32); n]);
            for w in &self.wires {
                let (a, b) = ends(w, at);
                let cable = Cable::new(a, b, innards_ui::theme::NEUTRAL);
                cost += (a.y - b.y).abs();
                let steps = (a.distance(b) / 30.0).clamp(6.0, 60.0) as usize;
                let part = a.distance(b) / steps as f32;
                for k in 1..steps {
                    let q = cable.point(k as f32 / steps as f32);
                    for (i, r) in boxes.iter().enumerate() {
                        if r.contains(q) && i != w.from && i != w.to {
                            hides[i].0 += part;
                            hides[i].1 += q.y * part;
                            cost += part * 3.0;
                        }
                    }
                }
            }
            let all = boxes.iter().copied().reduce(|a, b| a.union(b)).unwrap_or(Rect::ZERO);
            (cost + all.h * 0.6, hides)
        };
        // What only feeds a box goes along with it.
        let company = |i: usize| {
            let mut with = vec![false; n];
            with[i] = true;
            for _ in 0..12 {
                let before = with.clone();
                for (j, with) in with.iter_mut().enumerate() {
                    let mut out = self.wires.iter().filter(|w| w.from == j).peekable();
                    *with |= out.peek().is_some() && out.all(|w| before[w.to]);
                }
                if with == before {
                    break;
                }
            }
            with
        };
        let shifted = |at: &[Vec2], who: &[bool], dy: f32| {
            let mut now = at.to_vec();
            let mut moved: Vec<usize> = (0..n).filter(|i| who[*i]).collect();
            for i in &moved {
                now[*i].y += dy;
            }
            // Others make room in the same direction.
            let mut k = 0;
            while k < moved.len() && moved.len() < n * 3 {
                let r = boxed(moved[k], &now);
                for j in 0..n {
                    let q = boxed(j, &now);
                    if !moved.contains(&j) && q.inset(-6.0).intersects(r) {
                        now[j].y = if dy < 0.0 { r.y - q.h - 14.0 } else { r.bottom() + 14.0 };
                        moved.push(j);
                    }
                }
                k += 1;
            }
            now
        };
        let clash = |at: &[Vec2]| (0..n).any(|i| (0..i).any(|j| boxed(i, at).intersects(boxed(j, at))));
        let (mut cost, mut hides) = look(at);
        let mut stuck = vec![false; n];
        while budget > 0 {
            let worst = (0..n).filter(|i| hides[*i].0 > 1.0 && !stuck[*i]).max_by(|a, b| hides[*a].0.total_cmp(&hides[*b].0));
            let Some(i) = worst else { break };
            let r = boxed(i, at);
            let y = hides[i].1 / hides[i].0;
            let (up, down) = (y - r.bottom() - 16.0, y - r.y + 16.0);
            let mut alone = vec![false; n];
            alone[i] = true;
            let mut best: Option<(f32, Vec<Vec2>, Vec<(f32, f32)>)> = None;
            // Or the ends of the cables behind it move instead.
            let mut plans: Vec<(Vec<bool>, [f32; 4])> = Vec::new();
            for who in [alone, company(i)] {
                plans.push((who, [up, down, up - 34.0, down + 34.0]));
            }
            for w in self.wires.iter().filter(|w| w.from != i && w.to != i) {
                let (a, b) = ends(w, at);
                let cable = Cable::new(a, b, innards_ui::theme::NEUTRAL);
                if plans.len() < 6 && (1..24).any(|k| r.contains(cable.point(k as f32 / 24.0))) {
                    let over = r.y - 16.0;
                    let under = r.bottom() + 16.0;
                    plans.push((company(w.from), [over - a.y, under - a.y, over - a.y - 20.0, under - a.y + 20.0]));
                    let mut to = vec![false; n];
                    to[w.to] = true;
                    plans.push((to, [over - b.y, under - b.y, over - b.y - 20.0, under - b.y + 20.0]));
                }
            }
            for (who, by) in plans {
                for dy in by {
                    let now = shifted(at, &who, dy);
                    budget = budget.saturating_sub(1);
                    if clash(&now) {
                        continue;
                    }
                    let (c, h) = look(&now);
                    if c < cost - 4.0 && best.as_ref().is_none_or(|b| c < b.0) {
                        best = Some((c, now, h));
                    }
                }
            }
            match best {
                Some((c, now, h)) => {
                    (*at, cost, hides) = (now, c, h);
                    stuck.fill(false);
                }
                None => stuck[i] = true,
            }
        }
    }

    pub fn bounds(&self) -> Rect {
        self.items.iter().map(Item::rect).reduce(|a, b| a.union(b)).unwrap_or(rect(-200.0, -120.0, 400.0, 240.0))
    }
    /// Where everything is drawn, to be written into the patch.
    pub fn places(&self) -> HashMap<NodeId, [f32; 2]> {
        self.items.iter().map(|i| (i.id, [i.at.x, i.at.y])).collect()
    }
    pub fn get(&self, id: NodeId) -> Option<&Item> {
        self.index.get(&id).map(|i| &self.items[*i])
    }
}

/// A patch reduced to boxes and lines, for small pictures.
pub struct Outline {
    bounds: Rect,
    boxes: Vec<(Rect, bool)>,
    lines: Vec<(Vec2, Vec2)>,
}

/// Where the patch is in memory, how big it is, and its name.
type Key = (usize, usize, usize, String);

thread_local! {
    static OUTLINES: RefCell<HashMap<Key, Rc<Outline>>> = RefCell::default();
}

/// Cached; works for patches that have never been laid out.
pub fn outline(p: &Patch) -> Rc<Outline> {
    let place: usize = p.nodes.iter().filter_map(|n| n.pos).map(|p| p[0].to_bits() as usize ^ p[1].to_bits() as usize).sum();
    let key = (p as *const Patch as usize, p.nodes.len() * 1000 + p.edges.len(), place, p.name.clone());
    OUTLINES.with_borrow_mut(|all| {
        if all.len() > 300 {
            all.clear();
        }
        all.entry(key)
            .or_insert_with(|| {
                let s = Scene::new(p, &mut HashMap::new());
                let boxes = s.items.iter().map(|i| (i.rect(), i.face.shape.is_plate())).collect();
                let line = |w: &Wire| (s.items[w.from].output(w.edge.from.port), s.items[w.to].input(w.edge.to.port));
                Rc::new(Outline { bounds: s.bounds(), boxes, lines: s.wires.iter().map(line).collect() })
            })
            .clone()
    })
}

/// The inside of a patch, faintly: as if seen through its case.
pub fn xray(p: &mut Painter, patch: &Arc<Patch>, r: Rect, hue: Hue, strength: f32) {
    outline(patch).draw(p, r, hue, strength);
}

impl Outline {
    pub fn draw(&self, p: &mut Painter, r: Rect, hue: Hue, strength: f32) {
        let b = self.bounds;
        let k = (r.w / b.w.max(1.0)).min(r.h / b.h.max(1.0)).min(0.6);
        let to = |q: Vec2| r.center() + (q - b.center()) * k;
        let w = 1.0f32.min(0.4 + k * 2.0);
        for &(a, b) in &self.lines {
            let (a, b) = (to(a), to(b));
            let reach = vec2(((b.x - a.x) * 0.5).abs().max(3.0), 0.0);
            p.bezier(a, a + reach, b - reach, b, (w, hue.base.alpha(0.5 * strength)));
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
