//! Where the parts of a patch go when nobody has said so: composed for the
//! shape of the screen.
//!
//! Signal runs from left to right in layers, as short and as straight as
//! possible. A chain that would become a thread on the screen is folded into
//! rows, like a line of text, at places where few cables have to come along.
//! Several foldings are tried and the best picture wins. Everything is
//! deterministic.

use innards_ui::{Rect, Vec2, rect, vec2};

use super::route;

/// The shape a patch is composed for: a usual window without its frame.
pub const VIEW: Vec2 = Vec2 { x: 1360.0, y: 820.0 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Knobs, numbers, what a voice provides: small, wants to be near.
    Source,
    Op,
    Plate,
    In,
    Out,
}

#[derive(Clone, Debug)]
pub struct Part {
    pub size: Vec2,
    pub kind: Kind,
    /// Heights of the sockets.
    pub ins: Vec<f32>,
    pub outs: Vec<f32>,
}

#[derive(Clone, Copy, Debug)]
pub struct Link {
    pub from: usize,
    pub out: usize,
    pub to: usize,
    pub input: usize,
    /// Carries sound rather than a value.
    pub sound: bool,
    /// Closes a loop: it may run backwards.
    pub back: bool,
}

/// How much room things get.
#[derive(Clone, Copy)]
struct Air {
    x: f32,
    y: f32,
    /// Plates above each other in one layer before it is split.
    stack: f32,
    /// Plates that nothing feeds stand in one column, like the strings of a
    /// harp, however deep the sums are that they go to.
    abreast: bool,
}

/// The top left corner of every part.
pub fn arrange(parts: &[Part], links: &[Link]) -> Vec<Vec2> {
    if parts.is_empty() {
        return Vec::new();
    }
    let g = Graph::new(parts, links);
    let k = if parts.len() > 50 { 0.8 } else { 1.0 };
    let air = Air { x: k, y: k, stack: f32::MAX, abreast: false };
    let mut best: Option<(f32, Vec<usize>, Air, Vec<Vec2>)> = None;
    let attempt = |rows: Vec<usize>, air: Air, best: &mut Option<(f32, Vec<usize>, Air, Vec<Vec2>)>| {
        let at = g.compose(&rows, air);
        let looks = g.looks(&at, &rows);
        // Finding streets takes time: not for what can't win any more.
        if best.as_ref().is_some_and(|b| looks <= b.0) {
            return;
        }
        let score = looks - g.lost(&at);
        if best.as_ref().is_none_or(|b| score > b.0 + 1e-3) {
            *best = Some((score, rows, air, at));
        }
    };
    for rows in g.foldings(if parts.len() > 110 { 1 } else { 2 }) {
        if g.voices() > 2 {
            attempt(rows.clone(), Air { abreast: true, ..air }, &mut best);
        }
        attempt(rows, air, &mut best);
    }
    let shape = |at: &[Vec2]| {
        let size = g.bounds(at).size();
        (size.x / size.y.max(1.0)) / (VIEW.x / VIEW.y)
    };
    if let Some((_, rows, air, at)) = best.clone()
        && shape(&at) < 0.85
    {
        for stack in [VIEW.y * 1.3, VIEW.y * 0.9] {
            attempt(rows.clone(), Air { stack, ..air }, &mut best);
        }
    }
    let Some((score, rows, air, at)) = best else { return vec![Vec2::ZERO; parts.len()] };
    // Room left over goes between the parts.
    let shape = shape(&at);
    let more = if shape > 1.12 {
        Air { y: air.y * (1.0 + (shape - 1.0) * 1.4).min(2.2), ..air }
    } else if shape < 0.88 {
        Air { x: air.x * (1.0 + (1.0 / shape - 1.0) * 0.9).min(1.8), ..air }
    } else {
        return at;
    };
    let wide = g.compose(&rows, more);
    if g.looks(&wide, &rows) - g.lost(&wide) > score - 0.03 { wide } else { at }
}

struct Graph<'a> {
    parts: &'a [Part],
    links: Vec<Link>,
    /// Pull of each link: the main path wants to be straight.
    pull: Vec<f32>,
    /// Links that run forward.
    ahead: Vec<bool>,
    /// Width of the longest chain from the left edge of a part to the end.
    depth: Vec<f32>,
}

const GAP: f32 = 46.0;

/// One box, or a cable passing between boxes.
struct Slot {
    size: Vec2,
    below: f32,
    layer: usize,
    left: Vec<(usize, f32, f32, f32)>,
    right: Vec<(usize, f32, f32, f32)>,
}

impl<'a> Graph<'a> {
    fn new(parts: &'a [Part], links: &[Link]) -> Self {
        let links: Vec<Link> = links.to_vec();
        let ahead = forward(parts.len(), &links);
        let mut g = Graph { parts, pull: vec![1.0; links.len()], links, ahead, depth: Vec::new() };
        g.depth = g.longest(&|_| true);
        g.pull = g.pulls();
        g
    }

    /// How many plates start something of their own.
    fn voices(&self) -> usize {
        (0..self.parts.len()).filter(|i| self.starts(*i)).count()
    }
    fn starts(&self, i: usize) -> bool {
        let fed = |l: &Link| l.to == i && self.parts[l.from].kind != Kind::Source;
        self.parts[i].kind == Kind::Plate && !self.links.iter().any(fed)
    }

    /// Longest way in pixels to the end, among the parts that are `in_`.
    fn longest(&self, in_: &dyn Fn(usize) -> bool) -> Vec<f32> {
        let mut d: Vec<f32> = self.parts.iter().map(|p| p.size.x).collect();
        for _ in 0..self.parts.len() {
            let mut changed = false;
            for (l, _) in self.links.iter().zip(&self.ahead).filter(|(l, a)| **a && in_(l.from) && in_(l.to)) {
                let want = d[l.to] + GAP + self.parts[l.from].size.x;
                if d[l.from] < want - 0.01 {
                    d[l.from] = want;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        d
    }

    /// The way of the sound that has gone through the most is the spine.
    fn pulls(&self) -> Vec<f32> {
        let mut mass: Vec<f32> = self.parts.iter().map(|p| if p.kind == Kind::Plate { p.size.x * p.size.y } else { 900.0 }).collect();
        let own = mass.clone();
        let mut order: Vec<usize> = (0..self.parts.len()).collect();
        order.sort_by(|a, b| self.depth[*b].total_cmp(&self.depth[*a]).then(a.cmp(b)));
        let weigh = |mass: &[f32], l: &Link| mass[l.from] * if l.sound { 1.0 } else { 0.25 };
        for &i in &order {
            let up = (0..self.links.len()).filter(|k| self.ahead[*k] && self.links[*k].to == i);
            mass[i] = own[i] + up.map(|k| weigh(&mass, &self.links[k])).fold(0.0, f32::max);
        }
        let mut pull: Vec<f32> = self
            .links
            .iter()
            .map(|l| match (self.parts[l.from].kind, l.sound) {
                (Kind::Source, _) => 0.6,
                (_, true) => 2.0,
                _ => 1.0,
            })
            .collect();
        let ends = (0..self.parts.len()).filter(|i| self.parts[*i].kind == Kind::Out);
        let mut at = ends.min().or(order.last().copied());
        for _ in 0..self.parts.len() {
            let Some(i) = at else { break };
            let up = (0..self.links.len()).filter(|k| self.ahead[*k] && self.links[*k].to == i);
            let best = up.max_by(|a, b| weigh(&mass, &self.links[*a]).total_cmp(&weigh(&mass, &self.links[*b])).then(b.cmp(a)));
            if let Some(k) = best {
                pull[k] = 9.0;
            }
            at = best.map(|k| self.links[k].from);
        }
        pull
    }

    /// Ways to share out the parts among rows.
    fn foldings(&self, each: usize) -> Vec<Vec<usize>> {
        let n = self.parts.len();
        let mut out = vec![vec![0; n]];
        let total = self.depth.iter().copied().fold(0.0, f32::max);
        if total < VIEW.x * 0.95 || n < 5 {
            return out;
        }
        let mut cuts: Vec<f32> = self.depth.clone();
        cuts.sort_by(f32::total_cmp);
        cuts.dedup_by(|a, b| *a - *b < 12.0);
        // Cables that have to come along, for a cut left of depth `t`.
        let price: Vec<f32> = cuts
            .iter()
            .map(|t| {
                let cut = self.links.iter().zip(&self.ahead).filter(|(l, a)| **a && self.depth[l.from] > *t && self.depth[l.to] <= *t);
                self.toll(cut.map(|(l, _)| (l.from, l.out)))
            })
            .collect();
        let most = ((total / VIEW.x * 1.6).sqrt().ceil() as usize + 1).clamp(2, 6);
        for rows in 2..=most {
            for eager in [1.0, 0.25].into_iter().take(each) {
                let ideal = total / rows as f32;
                let uneven = |w: f32| (w / ideal - 1.0).powi(2) * 9.0 * eager;
                // cost[k][c]: the best way to fill k rows from the end up to cut c.
                let m = cuts.len();
                let mut cost: Vec<f32> = cuts.iter().zip(&price).map(|(t, p)| uneven(*t) + p).collect();
                let mut from: Vec<Vec<usize>> = Vec::new();
                for k in 1..rows {
                    let last = k == rows - 1;
                    let mut next = vec![f32::MAX; m];
                    let mut back = vec![0; m];
                    for c in 0..m {
                        for b in 0..c {
                            let v = cost[b] + uneven(cuts[c] - cuts[b]) + if last { 0.0 } else { price[c] };
                            if v < next[c] {
                                (next[c], back[c]) = (v, b);
                            }
                        }
                    }
                    cost = next;
                    from.push(back);
                }
                if cost[m - 1] == f32::MAX {
                    continue;
                }
                let mut at = m - 1;
                let mut limits = Vec::new();
                for b in from.iter().rev() {
                    at = b[at];
                    limits.push(cuts[at]);
                }
                let row: Vec<usize> = self.depth.iter().map(|d| limits.iter().filter(|t| *d <= **t + 0.01).count()).collect();
                for slack in [1.2, 1.5].into_iter().take(each) {
                    let mut row = row.clone();
                    self.gather(&mut row, ideal * slack);
                    if !out.contains(&row) {
                        out.push(row);
                    }
                }
            }
        }
        out
    }

    /// What it costs the eye to follow these cables to another row. Those
    /// from one part go as one ribbon.
    fn toll(&self, cables: impl Iterator<Item = (usize, usize)>) -> f32 {
        let mut seen: Vec<(usize, usize)> = cables.collect();
        seen.sort_unstable();
        seen.dedup();
        let first = |k: usize| k == 0 || seen[k - 1].0 != seen[k].0;
        let price = |k: usize| match first(k) {
            false => 0.25,
            true if self.parts[seen[k].0].kind == Kind::Source => 0.55,
            true => 1.0,
        };
        (0..seen.len()).map(price).sum()
    }

    /// What only serves a later row goes there, as long as it fits.
    fn gather(&self, row: &mut [usize], limit: f32) {
        for _ in 0..self.parts.len() {
            let mut moved = false;
            for i in 0..row.len() {
                let to = self.links.iter().zip(&self.ahead).filter(|(l, a)| **a && l.from == i).map(|(l, _)| row[l.to]);
                let Some(first) = to.min().filter(|f| *f > row[i]) else { continue };
                let old = row[i];
                row[i] = first;
                let snap = row.to_vec();
                let d = self.longest(&|k| snap[k] == first);
                if d[i] > limit {
                    row[i] = old;
                } else {
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
    }

    fn bounds(&self, at: &[Vec2]) -> Rect {
        let all = at.iter().zip(self.parts).map(|(q, p)| rect(q.x, q.y, p.size.x, p.size.y));
        all.reduce(|a, b| a.union(b)).unwrap_or(Rect::ZERO)
    }

    fn ends(&self, at: &[Vec2], l: &Link) -> (Vec2, Vec2) {
        let (a, b) = (&self.parts[l.from], &self.parts[l.to]);
        (at[l.from] + vec2(a.size.x, a.outs[l.out]), at[l.to] + vec2(0.0, b.ins[l.input]))
    }

    fn boxes(&self, at: &[Vec2]) -> Vec<Rect> {
        at.iter().zip(self.parts).map(|(q, p)| rect(q.x, q.y, p.size.x, p.size.y)).collect()
    }

    /// What it costs that cables run behind boxes.
    fn lost(&self, at: &[Vec2]) -> f32 {
        let wires: Vec<route::Wire> = self
            .links
            .iter()
            .map(|l| {
                let (a, b) = self.ends(at, l);
                route::Wire { a, b, from: l.from, to: l.to, out: l.out }
            })
            .collect();
        let (_, hidden) = route::lanes(&self.boxes(at), &wires);
        (hidden / 2500.0).min(0.6)
    }

    /// How good a picture it is: large on the screen, and easy to follow.
    fn looks(&self, at: &[Vec2], rows: &[usize]) -> f32 {
        let size = self.bounds(at).size();
        let zoom = (VIEW.x / size.x).min(VIEW.y / size.y).min(1.15);
        let boxes = self.boxes(at);
        let count = rows.iter().max().map_or(1, |m| m + 1);
        let mut folds = 0.0;
        let mut thin = 0.0;
        for r in 0..count {
            let into = self.links.iter().zip(&self.ahead).filter(|(l, a)| **a && rows[l.to] == r && rows[l.from] < r);
            folds += self.toll(into.map(|(l, _)| (l.from, l.out)));
            // A row for next to nothing looks lost.
            let mine = boxes.iter().zip(rows).filter(|b| *b.1 == r).map(|b| *b.0).reduce(|a, b| a.union(b));
            thin += (0.6 - mine.map_or(0.0, |m| m.w) / size.x).max(0.0);
        }
        let price = 0.07 / (1.0 + self.links.len() as f32 / 60.0);
        // Below this names can't be read.
        let small = (0.6 - zoom).max(0.0) * 1.2;
        // A thread or a tower leaves most of the screen empty.
        let empty = (((size.x / size.y) / (VIEW.x / VIEW.y)).ln().abs() - 0.25).max(0.0) * 0.16;
        zoom.ln() - small - empty - folds * price - (count - 1) as f32 * 0.07 - thin
    }

    /// Place everything, row by row.
    fn compose(&self, rows: &[usize], air: Air) -> Vec<Vec2> {
        let count = rows.iter().max().map_or(1, |m| m + 1);
        let mut at = vec![Vec2::ZERO; self.parts.len()];
        let mut spans: Vec<(Vec<usize>, Rect)> = Vec::new();
        for r in 0..count {
            let members: Vec<usize> = (0..rows.len()).filter(|i| rows[*i] == r).collect();
            if members.is_empty() {
                continue;
            }
            self.row(&members, r + 1 == count, air, &mut at);
            let b = members.iter().map(|&i| rect(at[i].x, at[i].y, self.parts[i].size.x, self.parts[i].size.y));
            let b = b.reduce(|a, b| a.union(b)).unwrap_or(Rect::ZERO);
            spans.push((members, b));
        }
        let full = spans.iter().map(|s| s.1.w).fold(0.0, f32::max);
        let mut y = 0.0;
        let last = spans.len() - 1;
        for (r, (members, b)) in spans.iter().enumerate() {
            // Rows are set flush, as far as that doesn't tear them apart.
            let tail = members.iter().map(|&i| self.parts[i].size.x).fold(0.0, f32::max).min(b.w * 0.5);
            let stretch = ((full - tail) / (b.w - tail).max(1.0)).clamp(1.0, 1.28);
            let wide = members.iter().map(|&i| (at[i].x - b.x) * stretch + self.parts[i].size.x).fold(0.0, f32::max);
            let indent = if r == last && r > 0 { full - wide } else { 0.0 };
            // Cables on their way down need a street.
            let mut street: Vec<(usize, usize)> = Vec::new();
            for l in &self.links {
                if rows[l.from] != rows[l.to] && members.contains(&l.to) && !street.contains(&(l.from, l.out)) {
                    street.push((l.from, l.out));
                }
            }
            if r > 0 {
                y += (34.0 + 12.0 * street.len().min(9) as f32) * (0.5 + 0.5 * air.y);
            }
            for &i in members {
                at[i] = vec2((indent + (at[i].x - b.x) * stretch).round(), (y + at[i].y - b.y).round());
            }
            y += b.h;
        }
        at
    }

    /// Every part at least one layer before what it feeds.
    fn push(&self, inside: &[usize], slot_of: &[usize], layer: &mut [usize]) {
        for _ in 0..layer.len() {
            let mut changed = false;
            for &k in inside {
                let (a, b) = (slot_of[self.links[k].from], slot_of[self.links[k].to]);
                if layer[a] < layer[b] + 1 {
                    layer[a] = layer[b] + 1;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// Plates that stand higher than `most` in one layer step back in turns.
    fn unstack(&self, members: &[usize], inside: &[usize], slot_of: &[usize], layer: &mut [usize], most: f32) {
        let mut at = 0;
        while layer.contains(&at) && at < 60 {
            let plates: Vec<usize> = (0..members.len()).filter(|k| layer[*k] == at && self.parts[members[*k]].kind == Kind::Plate).collect();
            let high: f32 = plates.iter().map(|k| self.parts[members[*k]].size.y + 30.0).sum();
            let ways = (high / most).ceil().min(4.0) as usize;
            if ways > 1 {
                for (n, k) in plates.iter().enumerate() {
                    layer[*k] += n % ways;
                }
                self.push(inside, slot_of, layer);
                // Those in front have been dealt with.
                at += ways - 1;
            }
            at += 1;
        }
    }

    /// One row as a layered graph; writes places relative to nothing.
    fn row(&self, members: &[usize], last: bool, air: Air, at: &mut [Vec2]) {
        let mut slot_of = vec![usize::MAX; self.parts.len()];
        for (k, i) in members.iter().enumerate() {
            slot_of[*i] = k;
        }
        let inside: Vec<usize> = (0..self.links.len())
            .filter(|k| self.ahead[*k] && slot_of[self.links[*k].from] != usize::MAX && slot_of[self.links[*k].to] != usize::MAX)
            .collect();
        // Layers counted from the right end, so that sources are next to
        // what they feed.
        let mut layer = vec![0usize; members.len()];
        let has_out = last && members.iter().any(|i| self.parts[*i].kind == Kind::Out);
        if has_out {
            for (k, i) in members.iter().enumerate() {
                layer[k] = (self.parts[*i].kind != Kind::Out) as usize;
            }
        }
        self.push(&inside, &slot_of, &mut layer);
        if air.abreast {
            let starts = |k: &usize| self.starts(members[*k]);
            let first = (0..members.len()).filter(starts).map(|k| layer[k]).max().unwrap_or(0);
            (0..members.len()).filter(starts).for_each(|k| layer[k] = first);
            self.push(&inside, &slot_of, &mut layer);
        }
        self.unstack(members, &inside, &slot_of, &mut layer, air.stack);
        let count = layer.iter().max().map_or(1, |m| m + 1);
        // Inputs belong to the left edge unless that is far away.
        for (k, i) in members.iter().enumerate() {
            if self.parts[*i].kind == Kind::In && count - 1 - layer[k] <= 3 {
                layer[k] = count - 1;
            }
        }
        let mut slots: Vec<Slot> = members
            .iter()
            .enumerate()
            .map(|(k, i)| {
                let p = &self.parts[*i];
                let below = match p.kind {
                    Kind::Source => 7.0,
                    Kind::In | Kind::Out => 9.0,
                    Kind::Op => 15.0,
                    Kind::Plate => 30.0,
                } * air.y;
                Slot { size: p.size, below, layer: count - 1 - layer[k], left: vec![], right: vec![] }
            })
            .collect();
        // Cables that pass a layer take part as thin boxes; those from the
        // same socket run together.
        let mut chains: Vec<((usize, usize), Vec<usize>)> = Vec::new();
        for &k in &inside {
            let l = &self.links[k];
            let (a, b) = (slot_of[l.from], slot_of[l.to]);
            let (from, to) = (slots[a].layer, slots[b].layer);
            let pull = self.pull[k];
            let (ay, by) = (self.parts[l.from].outs[l.out], self.parts[l.to].ins[l.input]);
            let c = match chains.iter().position(|c| c.0 == (l.from, l.out)) {
                Some(c) => c,
                None => {
                    chains.push(((l.from, l.out), vec![]));
                    chains.len() - 1
                }
            };
            while chains[c].1.len() + 1 < to - from {
                let before = chains[c].1.last().copied();
                let new = slots.len();
                slots.push(Slot { size: vec2(0.0, 8.0), below: 7.0, layer: from + chains[c].1.len() + 1, left: vec![], right: vec![] });
                let (u, uy, w) = before.map_or((a, ay, pull), |u| (u, 4.0, 3.5));
                slots[u].right.push((new, uy, 4.0, w));
                slots[new].left.push((u, uy, 4.0, w));
                chains[c].1.push(new);
            }
            let (u, uy) = if to - from > 1 { (chains[c].1[to - from - 2], 4.0) } else { (a, ay) };
            slots[u].right.push((b, uy, by, pull));
            slots[b].left.push((u, uy, by, pull));
        }
        let y = heights(&slots, count);

        // From right to left, every part as close to what it feeds as it can.
        let mut order: Vec<usize> = (0..members.len()).collect();
        order.sort_by(|a, b| slots[*b].layer.cmp(&slots[*a].layer).then(y[*a].total_cmp(&y[*b])));
        let mut x = vec![0.0f32; members.len()];
        let mut done: Vec<usize> = Vec::new();
        for &k in &order {
            let i = members[k];
            let p = &self.parts[i];
            let mut right = 0.0f32;
            let mut free = true;
            for &q in &inside {
                let l = &self.links[q];
                if l.from != i {
                    continue;
                }
                let b = slot_of[l.to];
                let climb = (y[k] + p.outs[l.out] - y[b] - self.parts[l.to].ins[l.input]).abs();
                let gap = if p.kind == Kind::Source { 30.0 } else { GAP - 8.0 } * air.x + (climb * 0.17).min(64.0);
                let r = x[b] - gap;
                right = if free { r } else { right.min(r) };
                free = false;
            }
            let slack = |q: usize| if self.parts[members[q]].kind == Kind::Plate { 14.0 } else { 4.0 };
            loop {
                let hit = done.iter().find(|&&j| {
                    let s = f32::max(slack(k), slack(j));
                    let w = &self.parts[members[j]].size;
                    y[j] < y[k] + p.size.y + s && y[k] < y[j] + w.y + s && x[j] < right + 24.0 && right - p.size.x < x[j] + w.x + 24.0
                });
                match hit {
                    Some(&j) => right = x[j] - 25.0,
                    None => break,
                }
            }
            x[k] = right - p.size.x;
            done.push(k);
        }
        // Inputs line up on the left.
        let edge = x.iter().copied().fold(0.0, f32::min);
        for (k, i) in members.iter().enumerate() {
            if self.parts[*i].kind == Kind::In && slots[k].layer == 0 {
                x[k] = edge;
            }
        }
        for (k, i) in members.iter().enumerate() {
            at[*i] = vec2(x[k], y[k]);
        }
    }
}

/// Order within the layers and height of every slot.
fn heights(slots: &[Slot], count: usize) -> Vec<f32> {
    let n = slots.len();
    let mut layers: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (i, s) in slots.iter().enumerate() {
        layers[s.layer].push(i);
    }
    let mut y = vec![0.0f32; n];
    for l in &layers {
        let total: f32 = l.iter().map(|&i| slots[i].size.y + slots[i].below).sum();
        let mut at = -total * 0.5;
        for &i in l {
            y[i] = at;
            at += slots[i].size.y + slots[i].below;
        }
    }
    let wish = |y: &[f32], i: usize, left: bool, right: bool| -> (f32, f32) {
        let s = &slots[i];
        let (mut sum, mut w) = (0.0, 0.0);
        if left {
            for &(j, there, here, p) in &s.left {
                sum += (y[j] + there - here) * p;
                w += p;
            }
        }
        if right {
            for &(j, here, there, p) in &s.right {
                sum += (y[j] + there - here) * p;
                w += p;
            }
        }
        if w > 0.0 { (sum / w, w) } else { (y[i], 0.2) }
    };
    let crossings = |layers: &[Vec<usize>], y: &[f32]| -> f32 {
        let mut c = 0.0;
        for l in layers {
            let ends: Vec<(f32, f32, f32)> =
                l.iter().flat_map(|&i| slots[i].right.iter().map(move |r| (i, r))).map(|(i, r)| (y[i] + r.1, y[r.0] + r.2, r.3.min(3.0))).collect();
            for (k, a) in ends.iter().enumerate() {
                for b in &ends[k + 1..] {
                    if (a.0 - b.0) * (a.1 - b.1) < -0.5 {
                        c += a.2 + b.2;
                    }
                }
            }
        }
        c
    };
    let mut best = (f32::MAX, layers.clone(), y.clone());
    for sweep in 0..18 {
        let rightwards = sweep % 2 == 1;
        for k in 0..count {
            let k = if rightwards { k } else { count - 1 - k };
            let mut want: Vec<(f32, f32, usize)> = layers[k]
                .iter()
                .map(|&i| {
                    let (v, w) = wish(&y, i, rightwards || sweep > 11, !rightwards || sweep > 11);
                    (v, w, i)
                })
                .collect();
            // By the middle, as boxes differ in height.
            want.sort_by(|a, b| (a.0 + slots[a.2].size.y * 0.5).total_cmp(&(b.0 + slots[b.2].size.y * 0.5)).then(a.2.cmp(&b.2)));
            layers[k] = want.iter().map(|w| w.2).collect();
            settle(&want, slots, &mut y);
        }
        let c = crossings(&layers, &y);
        if c < best.0 {
            best = (c, layers.clone(), y.clone());
        }
        if c == 0.0 && sweep > 5 {
            break;
        }
    }
    (_, layers, y) = best;
    // The order stands: now everything straight.
    for sweep in 0..16 {
        for k in 0..count {
            let k = if sweep % 2 == 1 { k } else { count - 1 - k };
            let want: Vec<(f32, f32, usize)> = layers[k]
                .iter()
                .map(|&i| {
                    let (v, w) = wish(&y, i, true, true);
                    (v, w, i)
                })
                .collect();
            settle(&want, slots, &mut y);
        }
    }
    y
}

/// Place a layer's boxes as close to their wishes as possible, keeping
/// their order, by merging boxes that touch into blocks.
fn settle(want: &[(f32, f32, usize)], slots: &[Slot], y: &mut [f32]) {
    struct Block {
        sum: f32,
        weight: f32,
        height: f32,
        first: usize,
    }
    let mut blocks: Vec<Block> = Vec::new();
    for (k, &(v, w, i)) in want.iter().enumerate() {
        blocks.push(Block { sum: v * w, weight: w, height: slots[i].size.y + slots[i].below, first: k });
        while let [.., a, b] = &mut blocks[..] {
            if a.sum / a.weight + a.height <= b.sum / b.weight {
                break;
            }
            a.sum += b.sum - b.weight * a.height;
            a.weight += b.weight;
            a.height += b.height;
            blocks.pop();
        }
    }
    let ends: Vec<usize> = blocks.iter().skip(1).map(|b| b.first).chain([want.len()]).collect();
    for (b, end) in blocks.iter().zip(ends) {
        let mut at = b.sum / b.weight;
        for &(_, _, i) in &want[b.first..end] {
            y[i] = at;
            at += slots[i].size.y + slots[i].below;
        }
    }
}

/// Which links run forward: a depth-first walk finds the others.
fn forward(n: usize, links: &[Link]) -> Vec<bool> {
    let mut ahead: Vec<bool> = links.iter().map(|l| !l.back && l.from != l.to).collect();
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut fed = vec![false; n];
    for (k, l) in links.iter().enumerate().filter(|(k, _)| ahead[*k]) {
        next[l.from].push(k);
        fed[l.to] = true;
    }
    let mut state = vec![0u8; n];
    for s in (0..n).filter(|i| !fed[*i]).chain(0..n) {
        if state[s] != 0 {
            continue;
        }
        let mut stack = vec![(s, 0)];
        state[s] = 1;
        while let Some((i, k)) = stack.pop() {
            let Some(&link) = next[i].get(k) else {
                state[i] = 2;
                continue;
            };
            stack.push((i, k + 1));
            let j = links[link].to;
            match state[j] {
                1 => ahead[link] = false,
                0 => {
                    state[j] = 1;
                    stack.push((j, 0));
                }
                _ => {}
            }
        }
    }
    ahead
}
