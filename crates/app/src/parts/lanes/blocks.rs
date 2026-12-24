//! Movement as blocks. Wherever a curve moves, that stretch of time is a
//! block that can be moved, copied and stretched like a clip. Blocks aren't
//! stored: they are found in the points, a bar of stillness between them.
//! Only where movement goes on without a pause does a lane know cuts.

use std::collections::{BTreeMap, BTreeSet};

use innards_engine::{Curve, ParamSpec, Unit};
use innards_song::{Clip, Lane, PPQ, Point, Project, Target, Tick, Track};

use super::{Look, Time, format, holds, plain, position, resting, sort_points, spec};
use innards_ui::{Align, Rect, Ui, Vec2, rect, theme};

/// Two points this close with different values are a jump and not a slope.
const JUMP: Tick = PPQ / 16;
/// Knob positions this close are the same.
const SAME: f32 = 0.004;
/// A line that is slower than this in a bar stands still.
const DRIFT: f32 = 0.001;
/// Shortest block.
const LEAST: Tick = PPQ / 8;
/// Height of a block's header.
pub const HEADER: f32 = 12.0;

/// From where the curve begins to move to where it goes on as if nothing had
/// happened.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    pub from: Tick,
    pub to: Tick,
}

/// Names a block in a song: the lane and where it begins.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub track: u64,
    pub target: Target,
    pub from: Tick,
}

/// A slope, or a jump at `to`.
#[derive(Clone, Copy, Debug)]
struct Move {
    from: Tick,
    to: Tick,
    /// Knob positions before and after.
    was: f32,
    is: f32,
}

impl Move {
    fn is_jump(&self) -> bool {
        self.from == self.to
    }
}

fn is_jump(a: &Point, b: &Point, spec: &ParamSpec) -> bool {
    b.tick - a.tick <= JUMP && (spec.to_unit(a.value) - spec.to_unit(b.value)).abs() > 0.04
}

fn movements(points: &[Point], spec: &ParamSpec, bar: Tick) -> Vec<Move> {
    let mut out = Vec::new();
    for w in points.windows(2) {
        let (was, is) = (spec.to_unit(w[0].value), spec.to_unit(w[1].value));
        // Nobody takes a drift over many bars for movement.
        let bars = (w[1].tick - w[0].tick) as f32 / bar.max(1) as f32;
        if (was - is).abs() > SAME.max(DRIFT * bars) {
            let jump = holds(&w[0], spec) || is_jump(&w[0], &w[1], spec);
            out.push(Move { from: if jump { w[1].tick } else { w[0].tick }, to: w[1].tick, was, is });
        }
    }
    out
}

/// Movement with no bar of stillness in it, regardless of cuts.
fn spans(moves: &[Move], bar: Tick) -> Vec<Block> {
    struct Span {
        block: Block,
        was: f32,
        /// One jump and nothing else so far.
        lone: bool,
        /// It ends in a jump.
        open: bool,
    }
    // Where the curve is at rest, as far as one can tell.
    let rest = moves.first().map_or(0.0, |m| m.was);
    let mut out: Vec<Span> = Vec::new();
    for m in moves {
        if let Some(s) = out.last_mut() {
            // Somewhere else for a while and back again is one thing.
            let back = m.is_jump() && (s.lone && same(m.is, s.was) || s.open && same(m.is, rest));
            if m.from - s.block.to < bar || back {
                s.block.to = m.to;
                (s.lone, s.open) = (false, m.is_jump() && !same(m.is, rest));
                continue;
            }
        }
        out.push(Span { block: Block { from: m.from, to: m.to }, was: m.was, lone: m.is_jump(), open: m.is_jump() && !same(m.is, rest) });
    }
    let next: Vec<Tick> = out.iter().skip(1).map(|s| s.block.from).chain([Tick::MAX]).collect();
    for (s, next) in out.iter_mut().zip(next).filter(|(s, _)| s.block.from == s.block.to) {
        // A jump to stay takes no time, but has to be seen and held.
        s.block.to = (s.block.from + bar).min(next);
    }
    out.into_iter().map(|s| s.block).collect()
}

/// The blocks of a lane, in order.
pub fn blocks(l: &Lane, spec: &ParamSpec, bar: Tick) -> Vec<Block> {
    let moves = movements(&l.points, spec, bar);
    let mut out = Vec::new();
    for s in spans(&moves, bar) {
        let inside: Vec<Tick> = l.cuts.iter().copied().filter(|c| s.from < *c && *c < s.to).collect();
        if inside.is_empty() {
            out.push(s);
            continue;
        }
        let edges: Vec<Tick> = [s.from].into_iter().chain(inside).chain([s.to]).collect();
        let mut sloped = false;
        for w in edges.windows(2) {
            let flat = flat(&l.points, spec, w[0], w[1]);
            // A jump on a cut ends a slope before it, or else begins a step.
            let jumps = before(&l.points, spec, w[0]).is_some_and(|b| !same(b, at(&l.points, spec, w[0])));
            if !flat || jumps && !sloped {
                out.push(Block { from: w[0], to: w[1] });
            }
            sloped = !flat;
        }
    }
    out
}

fn same(a: f32, b: f32) -> bool {
    (a - b).abs() <= SAME
}

fn at(points: &[Point], spec: &ParamSpec, t: Tick) -> f32 {
    position(points, spec, t as f64).unwrap_or(0.0)
}

/// The curve stays where it is from `a` until just before `b`.
fn flat(points: &[Point], spec: &ParamSpec, a: Tick, b: Tick) -> bool {
    let u = at(points, spec, a);
    let last = before(points, spec, b).unwrap_or(u);
    same(u, last) && points.iter().filter(|q| q.tick > a && q.tick < b).all(|q| same(u, spec.to_unit(q.value)))
}

/// Where a curve stands just before `t`, or before the jump that ends there.
fn before(points: &[Point], spec: &ParamSpec, t: Tick) -> Option<f32> {
    let i = points.partition_point(|q| q.tick < t);
    let p = points.get(i.checked_sub(1)?)?;
    let jumps = points.get(i).is_some_and(|q| q.tick == t && (holds(p, spec) || is_jump(p, q, spec)));
    if jumps { Some(spec.to_unit(p.value)) } else { position(points, spec, (t - 1) as f64) }
}

/// The end of a jump that is going on at `t`, so that a stretch of time takes
/// all of it or nothing.
fn snug(points: &[Point], spec: &ParamSpec, t: Tick) -> Tick {
    let i = points.partition_point(|q| q.tick <= t);
    match (i.checked_sub(1).and_then(|i| points.get(i)), points.get(i)) {
        (Some(a), Some(b)) if !holds(a, spec) && is_jump(a, b, spec) => b.tick,
        _ => t,
    }
}

/// A piece of a curve, apart from any lane.
#[derive(Clone, Debug)]
pub struct Piece {
    pub len: Tick,
    /// What it was taken from: for others only the knob positions count.
    target: Target,
    /// Times from its start, with knob positions.
    points: Vec<(Point, f32)>,
    /// The first of them was there, and not only made to cut the curve.
    begins: bool,
    /// Borders of blocks in it.
    edges: BTreeSet<Tick>,
    /// It leads to another level, which held afterwards.
    lasting: bool,
}

impl Piece {
    fn flat(len: Tick, target: &Target, value: f32, unit: f32, lasting: bool) -> Self {
        Self { len, target: target.clone(), points: vec![(plain(0, value), unit)], begins: false, edges: BTreeSet::new(), lasting }
    }

    /// Longer or shorter. Jumps stay jumps.
    fn scaled(&self, len: Tick) -> Self {
        let k = len as f64 / self.len.max(1) as f64;
        let to = |t: Tick| (t as f64 * k).round() as Tick;
        let mut points = self.points.clone();
        for (i, (q, _)) in points.iter_mut().enumerate() {
            q.tick = to(q.tick);
            let next = self.points.get(i + 1);
            if let Some((n, u)) = next.filter(|n| n.0.tick - self.points[i].0.tick <= JUMP)
                && (u - self.points[i].1).abs() > 0.04
            {
                q.tick = q.tick.max(to(n.tick) - (n.tick - self.points[i].0.tick));
            }
        }
        for i in 1..points.len() {
            points[i].0.tick = points[i].0.tick.max(points[i - 1].0.tick + 1);
        }
        points.retain(|q| q.0.tick <= len);
        Self { len, points, edges: self.edges.iter().map(|e| to(*e)).collect(), ..self.clone() }
    }

    /// Its beginning.
    fn head(&self, len: Tick, spec: &ParamSpec) -> Self {
        if len >= self.len {
            return self.clone();
        }
        let mut points: Vec<Point> = self.points.iter().map(|q| q.0).collect();
        split_at(&mut points, spec, 0.0, len);
        points.retain(|q| q.tick <= len);
        Self { len, points: points.into_iter().map(|q| (q, spec.to_unit(q.value))).collect(), ..self.clone() }
    }
}

/// Put a point at `t` without changing the curve. A bent line falls into two
/// of the same kind.
fn split_at(points: &mut Vec<Point>, spec: &ParamSpec, rest: f32, t: Tick) {
    let i = points.partition_point(|q| q.tick < t);
    if points.get(i).is_some_and(|q| q.tick == t) {
        return;
    }
    let (a, b) = (i.checked_sub(1).map(|i| points[i]), points.get(i).copied());
    let new = match (a, b) {
        (None, None) => plain(t, rest),
        (None, Some(q)) => plain(t, q.value),
        (Some(q), None) => Point { tick: t, bend: 0.0, ..q },
        (Some(q), Some(_)) if holds(&q, spec) => Point { tick: t, ..q },
        (Some(q), Some(n)) => {
            let k = (t - q.tick) as f32 / (n.tick - q.tick).max(1) as f32;
            points[i - 1].bend = q.bend * k;
            let unit = {
                let u = [q, n].map(|q| spec.to_unit(q.value));
                u[0] + (u[1] - u[0]) * innards_song::score::bend(k, q.bend)
            };
            Point { tick: t, value: spec.from_unit(unit), bend: q.bend * (1.0 - k), hold: false }
        }
    };
    points.insert(i, new);
}

/// A lane being worked on. What is taken and what is put somewhere is given
/// as stretches of time; the curve around them stays exactly as it is.
struct Bench<'a> {
    lane: &'a mut Lane,
    spec: ParamSpec,
    /// The value of the knob without a curve.
    rest: f32,
    bar: Tick,
    /// Points somebody made; others may go again if they say nothing.
    known: BTreeSet<Tick>,
    edges: BTreeSet<Tick>,
}

/// Work on the lane of a control, which is made if there is none.
fn on_lane<R>(p: &mut Project, track: u64, target: &Target, f: impl FnOnce(&mut Bench) -> R) -> Option<R> {
    let bar = p.bar();
    let t = p.track_mut(track)?;
    let spec = spec(t, target)?;
    let rest = resting(t, target, &spec);
    let mut b = Bench::new(t.lane_mut(target.clone()), spec, rest, bar);
    let r = f(&mut b);
    b.done();
    Some(r)
}

/// Only look at a lane.
fn read<R>(p: &Project, track: u64, target: &Target, f: impl FnOnce(&Bench) -> R) -> Option<R> {
    let t = p.track(track)?;
    let spec = spec(t, target)?;
    let rest = resting(t, target, &spec);
    let mut lane = t.lane(target)?.clone();
    Some(f(&Bench::new(&mut lane, spec, rest, p.bar())))
}

impl<'a> Bench<'a> {
    fn new(lane: &'a mut Lane, spec: ParamSpec, rest: f32, bar: Tick) -> Self {
        // Songs can have two points at the same time; the later one counts.
        sort_points(&mut lane.points);
        let known = lane.points.iter().map(|q| q.tick).collect();
        let edges = blocks(lane, &spec, bar).iter().flat_map(|b| [b.from, b.to]).chain(lane.cuts.iter().copied()).collect();
        Self { lane, spec, rest, bar, known, edges }
    }

    fn unit(&self, t: Tick) -> f32 {
        position(&self.lane.points, &self.spec, t as f64).unwrap_or_else(|| self.spec.to_unit(self.rest))
    }

    /// The first time from `t` on at which the curve moves.
    fn next_move(&self, t: Tick) -> Option<Tick> {
        let i = self.lane.points.partition_point(|q| q.tick < t);
        movements(&self.lane.points[i..], &self.spec, self.bar).first().map(|m| m.from)
    }

    fn take(&self, a: Tick, b: Tick) -> Piece {
        let (l, spec) = (&*self.lane, &self.spec);
        let (was, is) = (before(&l.points, spec, a).filter(|_| a > 0), self.unit(b));
        let mut points = l.points.clone();
        split_at(&mut points, spec, self.rest, a);
        let i = points.partition_point(|q| q.tick < b);
        let jumps = matches!((i.checked_sub(1).map(|i| points[i]), points.get(i)), (Some(p), Some(q)) if holds(&p, spec) || q.tick == b && is_jump(&p, q, spec));
        if !jumps {
            split_at(&mut points, spec, self.rest, b);
        }
        points.retain(|q| q.tick >= a && (q.tick < b || q.tick == b && !jumps));
        let inside = |b: &Block, t: Tick| b.from < t && t < b.to;
        let blocks = blocks(l, spec, self.bar);
        let mut edges: BTreeSet<Tick> = self.edges.range(a..=b).map(|e| e - a).collect();
        edges.extend([a, b].into_iter().filter(|t| blocks.iter().any(|b| inside(b, *t))).map(|t| t - a));
        let still = self.next_move(b).is_none_or(|n| n > b);
        Piece {
            len: b - a,
            target: l.target.clone(),
            points: points.into_iter().map(|q| (Point { tick: q.tick - a, hold: holds(&q, spec), ..q }, spec.to_unit(q.value))).collect(),
            begins: self.known.contains(&a),
            edges,
            // A jump at its end, back or elsewhere, stays with what follows.
            lasting: still && was.is_some_and(|w| !same(w, is)) && before(&l.points, spec, b).is_some_and(|e| same(e, is)),
        }
    }

    /// Put a piece at `c`, in place of what is there. If it leads to another
    /// level and `lasting` is wanted, the stillness after it is at that level.
    fn put(&mut self, piece: &Piece, c: Tick, lasting: bool) {
        let (a, d) = (c, c + piece.len);
        let spec = self.spec.clone();
        let points = &mut self.lane.points;
        // The curve after it begins with a point, and the one before ends in one.
        split_at(points, &spec, self.rest, d);
        let i = points.partition_point(|q| q.tick < a);
        let jumps = matches!((i.checked_sub(1).map(|i| points[i]), points.get(i)), (Some(p), Some(q)) if q.tick == a && is_jump(&p, q, &spec));
        if a > 0 && !jumps {
            split_at(points, &spec, self.rest, a - 1);
        }
        points.retain(|q| q.tick < a || q.tick >= d);
        self.known.retain(|k| *k < a || *k >= d);
        let mine = piece.target == self.lane.target;
        let value = |q: &(Point, f32)| if mine { q.0.value } else { spec.from_unit(q.1) };
        let after = points.iter().find(|q| q.tick == d).map_or(0.0, |q| spec.to_unit(q.value));
        let (mut end, mut held) = (0.0, false);
        for q in &piece.points {
            let tick = a + q.0.tick;
            (end, held) = (value(q), q.0.hold && tick < d);
            if tick < d {
                points.push(Point { tick, value: end, ..q.0 });
                if tick > a || piece.begins {
                    self.known.insert(tick);
                }
            }
        }
        // It holds its last value up to where the old curve goes on.
        let last = piece.points.last().map_or(0, |q| q.0.tick);
        let close = last < piece.len && piece.len - last <= JUMP;
        if !held && !close && (spec.to_unit(end) - after).abs() > 1e-4 && d - 1 > a {
            points.retain(|q| q.tick != d - 1);
            points.push(plain(d - 1, end));
        }
        sort_points(points);
        if lasting && piece.lasting {
            self.level_from(d, end);
        }
        self.edges.retain(|e| *e <= a || *e >= d);
        self.edges.extend(piece.edges.iter().map(|e| a + e));
    }

    /// The stillness that begins at `d` is at another value.
    fn level_from(&mut self, d: Tick, value: f32) {
        let next = self.next_move(d);
        let i = self.lane.points.partition_point(|q| q.tick < d);
        let slope = movements(&self.lane.points[i..], &self.spec, self.bar).first().is_some_and(|m| !m.is_jump());
        for q in self.lane.points[i..].iter_mut().filter(|q| next.is_none_or(|n| q.tick < n)) {
            (q.value, q.bend) = (value, 0.0);
        }
        if let Some(n) = next.filter(|n| slope && *n - 1 > d) {
            self.lane.insert(plain(n - 1, value));
        }
    }

    /// Take a stretch away: the value from before it stays. At the start of a
    /// song there is no such value, so the one after it counts. If something
    /// else ended just there with a jump back, that jump stays too.
    fn lift(&mut self, a: Tick, b: Tick, lasting: bool) {
        let after = self.unit(b);
        let was = before(&self.lane.points, &self.spec, a).filter(|_| a > 0).unwrap_or(after);
        let start = self.unit(a);
        let was = if !same(was, after) && same(start, after) { start } else { was };
        let flat = Piece::flat(b - a, &self.lane.target.clone(), self.spec.from_unit(was), was, !same(was, after));
        self.put(&flat, a, lasting);
    }

    fn done(self) {
        let (l, spec) = (self.lane, &self.spec);
        // Points that only repeat what is said on both sides.
        let mut i = 0;
        while i < l.points.len() && l.points.len() > 1 {
            let q = l.points[i];
            let like = |o: Option<&Point>| o.is_none_or(|o| (spec.to_unit(o.value) - spec.to_unit(q.value)).abs() < 1e-4);
            let (a, b) = (i.checked_sub(1).and_then(|i| l.points.get(i)), l.points.get(i + 1));
            if !self.known.contains(&q.tick) && like(a) && like(b) {
                l.points.remove(i);
            } else {
                i += 1;
            }
        }
        // Cuts are only needed where nothing else divides.
        let spans = spans(&movements(&l.points, spec, self.bar), self.bar);
        l.cuts = self.edges.into_iter().filter(|e| spans.iter().any(|s| s.from < *e && *e < s.to)).collect();
    }
}

// ---- what can be done with blocks -----------------------------------------------------

/// The block at a spot, if it is still there.
pub fn find(p: &Project, s: &Spot) -> Option<Block> {
    let t = p.track(s.track)?;
    let l = t.lane(&s.target)?;
    let all = blocks(l, &spec(t, &s.target)?, p.bar());
    all.into_iter().filter(|b| (b.from - s.from).abs() <= JUMP).min_by_key(|b| (b.from - s.from).abs())
}

/// First start and last end.
pub fn extent(p: &Project, spots: &[Spot]) -> Option<(Tick, Tick)> {
    let all: Vec<Block> = spots.iter().filter_map(|s| find(p, s)).collect();
    Some((all.iter().map(|b| b.from).min()?, all.iter().map(|b| b.to).max()?))
}

/// A piece with its place.
#[derive(Clone, Debug)]
pub struct Held {
    pub track: u64,
    pub target: Target,
    pub from: Tick,
    pub piece: Piece,
}

/// Copies of blocks.
pub fn pick_up(p: &Project, spots: &[Spot]) -> Vec<Held> {
    let mut out: Vec<Held> = Vec::new();
    for s in spots {
        let Some(b) = find(p, s) else { continue };
        let piece = read(p, s.track, &s.target, |l| l.take(b.from, b.to));
        out.extend(piece.map(|piece| Held { track: s.track, target: s.target.clone(), from: b.from, piece }));
    }
    out.sort_by_key(|h| h.from);
    out
}

fn lift(p: &mut Project, held: &[Held], lasting: bool) {
    for h in held {
        on_lane(p, h.track, &h.target, |l| l.lift(h.from, h.from + h.piece.len, lasting && h.piece.lasting));
    }
}

fn put(p: &mut Project, held: &[Held], lasting: bool) -> Vec<Spot> {
    for h in held {
        on_lane(p, h.track, &h.target, |l| l.put(&h.piece, h.from, lasting));
    }
    held.iter().map(|h| Spot { track: h.track, target: h.target.clone(), from: h.from }).collect()
}

/// Move or copy blocks in time.
pub fn shift(p: &mut Project, spots: &[Spot], by: Tick, copy: bool) -> Vec<Spot> {
    let mut held = pick_up(p, spots);
    let by = by.max(-held.first().map_or(0, |h| h.from));
    if by == 0 && !copy {
        return spots.to_vec();
    }
    if !copy {
        lift(p, &held, true);
    }
    held.iter_mut().for_each(|h| h.from += by);
    put(p, &held, true)
}

/// Copies right after the originals, on the next beat. A jump back at the
/// very end doesn't count.
pub fn duplicate(p: &mut Project, spots: &[Spot]) -> Vec<Spot> {
    let Some((a, b)) = extent(p, spots) else { return vec![] };
    shift(p, spots, ((b - a - JUMP).max(1) + PPQ - 1) / PPQ * PPQ, true)
}

pub fn delete(p: &mut Project, spots: &[Spot]) {
    // From the last to the first, since each leaves the value before it.
    let mut held = pick_up(p, spots);
    held.reverse();
    lift(p, &held, true);
}

/// How far the right edge of a block can go.
pub fn pull_limit(b: Block, by: Tick, repeat: bool) -> Tick {
    by.max(if repeat { 0 } else { LEAST.min(b.to - b.from) - (b.to - b.from) })
}

/// Pull the right edge: slower or faster, or again and again.
pub fn pull(p: &mut Project, s: &Spot, by: Tick, repeat: bool) {
    let Some(b) = find(p, s) else { return };
    let len = b.to - b.from + pull_limit(b, by, repeat);
    on_lane(p, s.track, &s.target, |l| {
        let piece = l.take(b.from, b.to);
        if repeat {
            let mut at = 0;
            while at < len {
                let one = piece.head(len - at, &l.spec.clone());
                l.put(&one, b.from + at, at + piece.len >= len);
                at += piece.len;
            }
            l.edges.retain(|e| *e <= b.from || *e >= b.from + len);
            return;
        }
        let after = l.unit(b.to);
        let flat = Piece::flat(b.to - b.from, &s.target, l.spec.from_unit(after), after, false);
        l.put(&flat, b.from, false);
        l.put(&piece.scaled(len), b.from, true);
    });
}

/// Cut blocks in two. Returns the right halves.
pub fn cut(p: &mut Project, spots: &[Spot], at: Tick) -> Vec<Spot> {
    let mut out = Vec::new();
    for s in spots {
        if !find(p, s).is_some_and(|b| b.from < at && at < b.to) {
            continue;
        }
        if let Some(l) = p.track_mut(s.track).and_then(|t| t.automation.iter_mut().find(|l| l.target == s.target)) {
            l.cuts.push(at);
            l.cuts.sort();
            out.push(Spot { from: at, ..s.clone() });
        }
    }
    out
}

/// Make one block of several that touch.
pub fn join(p: &mut Project, spots: &[Spot]) -> Result<Vec<Spot>, &'static str> {
    let mut all: Vec<(Spot, Block)> = spots.iter().filter_map(|s| Some((s.clone(), find(p, s)?))).collect();
    all.sort_by_key(|a| a.1.from);
    let Some((first, _)) = all.first().cloned().filter(|_| all.len() > 1) else { return Err("Select two or more blocks to join") };
    if all.iter().any(|(s, _)| (s.track, &s.target) != (first.track, &first.target)) {
        return Err("Only blocks of the same lane can be joined");
    }
    if all.windows(2).any(|w| w[0].1.to != w[1].1.from) {
        return Err("Only blocks that touch can be joined");
    }
    let seams: Vec<Tick> = all[1..].iter().map(|a| a.1.from).collect();
    if let Some(l) = p.track_mut(first.track).and_then(|t| t.automation.iter_mut().find(|l| l.target == first.target)) {
        l.cuts.retain(|c| !seams.contains(c));
    }
    Ok(vec![first])
}

/// Paste blocks whose starts are relative to `at`. Those of a single lane go
/// to `onto`, if there is one.
pub fn paste(p: &mut Project, held: &[Held], at: Tick, onto: Option<(u64, Target)>) -> Vec<Spot> {
    let one = held.windows(2).all(|w| (w[0].track, &w[0].target) == (w[1].track, &w[1].target));
    let mut new = Vec::new();
    for h in held {
        let (track, target) = onto.clone().filter(|_| one).unwrap_or((h.track, h.target.clone()));
        if p.track(track).and_then(|t| spec(t, &target)).is_some() {
            new.push(Held { track, target, from: h.from + at, piece: h.piece.clone() });
        }
    }
    put(p, &new, true)
}

/// What was copied is put into another song: the devices and buses there are
/// others, only what every track has is the same.
pub fn leave_devices(held: &mut Vec<Held>) {
    held.retain(|h| !matches!(h.target, Target::Param { .. } | Target::Send(_)));
}

// ---- time itself --------------------------------------------------------------------

/// Take a point away if the curve is the same without it. A bent line that was
/// cut there becomes one again.
fn drop_idle(points: &mut Vec<Point>, spec: &ParamSpec, t: Tick) {
    let Some(i) = points.iter().position(|q| q.tick == t).filter(|_| points.len() > 1) else { return };
    let u = |q: &Point| spec.to_unit(q.value);
    let (q, a, b) = (points[i], i.checked_sub(1).map(|i| points[i]), points.get(i + 1).copied());
    let near = |x: f32, y: f32| (x - y).abs() < 1e-3;
    let (idle, bend) = match (a, b) {
        (Some(a), None) => (near(u(&a), u(&q)), 0.0),
        (None, Some(b)) => (near(u(&b), u(&q)), 0.0),
        (Some(a), Some(_)) if holds(&a, spec) || holds(&q, spec) => {
            (holds(&a, spec) == holds(&q, spec) && near(u(&a), u(&q)), a.bend)
        }
        (Some(a), Some(b)) => {
            let (k, bend) = ((t - a.tick) as f32 / (b.tick - a.tick).max(1) as f32, a.bend + q.bend);
            let there = u(&a) + (u(&b) - u(&a)) * innards_song::score::bend(k, bend);
            // Along a level line it doesn't matter how it is bent.
            let level = near(u(&a), u(&q)) && near(u(&q), u(&b));
            (level || near(there, u(&q)) && near(a.bend, bend * k), if level { a.bend } else { bend })
        }
        (None, None) => return,
    };
    if idle {
        points.remove(i);
        if let Some(a) = i.checked_sub(1) {
            points[a].bend = bend;
        }
    }
}

/// The curves of a track, each with what its values mean, if its knob is
/// still there.
fn curves(t: &mut Track) -> Vec<(usize, Option<ParamSpec>)> {
    t.automation.iter_mut().for_each(|l| sort_points(&mut l.points));
    t.automation.iter().enumerate().map(|(i, l)| (i, spec(t, &l.target))).collect()
}

/// The time from `from` until `to` is taken out of a track: its curves are as
/// they were before it, and go on with what they had come to by then.
pub fn close_time(t: &mut Track, from: Tick, to: Tick) {
    let within = |t: Tick| t >= from && t < to;
    for (i, spec) in curves(t) {
        let l = &mut t.automation[i];
        let points = &mut l.points;
        if points.first().is_some_and(|q| q.tick < to) {
            match &spec {
                Some(s) => {
                    split_at(points, s, 0.0, to);
                    if from > 0 && points.first().is_some_and(|q| q.tick < from) {
                        split_at(points, s, 0.0, from - 1);
                    }
                }
                None if points.iter().all(|q| q.tick != to) => {
                    let i = points.partition_point(|q| q.tick < to);
                    points.insert(i, Point { tick: to, ..points[i - 1] });
                }
                None => {}
            }
        }
        points.retain(|q| !within(q.tick));
        points.iter_mut().filter(|q| q.tick >= to).for_each(|q| q.tick -= to - from);
        if let Some(s) = &spec {
            drop_idle(points, s, from - 1);
            drop_idle(points, s, from);
        }
        l.cuts.retain(|c| !within(*c));
        l.cuts.iter_mut().filter(|c| **c >= to).for_each(|c| *c -= to - from);
    }
}

/// A gap of `len` opens on a track: its curves hold still in it.
pub fn open_time(t: &mut Track, at: Tick, len: Tick) {
    for (i, spec) in curves(t) {
        let l = &mut t.automation[i];
        let points = &mut l.points;
        let both = points.first().is_some_and(|q| q.tick < at) && points.last().is_some_and(|q| q.tick >= at);
        let mut still = None;
        if let Some(s) = spec.as_ref().filter(|_| both) {
            let i = points.partition_point(|q| q.tick < at);
            let (a, there) = (points[i - 1], points[i]);
            still = if there.tick == at && holds(&a, s) {
                None
            } else if there.tick == at && is_jump(&a, &there, s) {
                // It still jumps where the music goes on.
                Some(Point { tick: a.tick + len, bend: 0.0, ..a })
            } else {
                split_at(points, s, 0.0, at);
                Some(Point { bend: 0.0, ..points[i] })
            };
        }
        points.iter_mut().filter(|q| q.tick >= at).for_each(|q| q.tick += len);
        l.cuts.iter_mut().filter(|c| **c >= at).for_each(|c| *c += len);
        if let (Some(q), Some(s)) = (still, &spec) {
            points.push(q);
            sort_points(points);
            drop_idle(points, s, q.tick);
            drop_idle(points, s, at + len);
        }
    }
}

// ---- in company of clips ------------------------------------------------------------

/// What moves on a track within some stretches of time.
pub fn under(p: &Project, track: u64, ranges: &[(Tick, Tick)]) -> Vec<Held> {
    let Some(t) = p.track(track) else { return vec![] };
    let targets: Vec<Target> = t.automation.iter().filter(|l| spec(t, &l.target).is_some()).map(|l| l.target.clone()).collect();
    let mut out = Vec::new();
    for target in targets {
        for &(a, b) in ranges {
            let piece = read(p, track, &target, |l| {
                let (a, b) = (snug(&l.lane.points, &l.spec, a.max(0)), snug(&l.lane.points, &l.spec, b));
                let moves = movements(&l.lane.points, &l.spec, l.bar);
                let any = moves.iter().any(|m| if m.is_jump() { m.to >= a.max(1) && m.to < b } else { m.from < b && m.to > a });
                (any && b > a).then(|| (a, l.take(a, b)))
            });
            if let Some((from, piece)) = piece.flatten() {
                out.push(Held { track, target: target.clone(), from, piece });
            }
        }
    }
    out
}

/// The same control on another track; the knobs of its devices are others.
fn counterpart(p: &Project, from: u64, to: u64, target: &Target) -> Option<Target> {
    if from == to {
        return Some(target.clone());
    }
    let there = p.track(to)?;
    let target = match target {
        Target::Param { .. } => return None,
        Target::Send(i) => {
            let bus = p.track(from)?.sends.get(*i)?.to;
            Target::Send(there.sends.iter().position(|s| s.to == bus)?)
        }
        Target::Wheel | Target::Bend | Target::Pressure if there.instrument.is_none() => return None,
        other => other.clone(),
    };
    Some(target)
}

/// Let automation go along with clips that went by `by`; `to` says which
/// track those of a track are on now.
pub fn follow(p: &mut Project, held: &[Held], by: Tick, copy: bool, to: impl Fn(u64) -> u64) {
    let mut goes: Vec<(Held, u64, Target)> = Vec::new();
    for h in held {
        let track = to(h.track);
        if let Some(target) = counterpart(p, h.track, track, &h.target) {
            goes.push((h.clone(), track, target));
        }
    }
    if !copy {
        lift(p, &goes.iter().map(|g| g.0.clone()).collect::<Vec<_>>(), false);
        // A little earlier: what it led to holds already where it has been.
        for (h, track, _) in goes.iter().filter(|g| by < 0 && g.0.piece.lasting && g.0.piece.len > -by && g.0.track == g.1) {
            let end = h.from + h.piece.len;
            on_lane(p, *track, &h.target, |l| {
                let u = l.unit(end);
                l.put(&Piece::flat(-by, &h.target, l.spec.from_unit(u), u, false), end + by, false);
            });
        }
    }
    let new: Vec<Held> = goes.into_iter().map(|(h, track, target)| Held { track, target, from: (h.from + by).max(0), ..h }).collect();
    put(p, &new, false);
}

/// The automation under clips, for each stretch of time that they cover.
pub fn under_clips<'c>(p: &Project, clips: impl IntoIterator<Item = &'c (u64, Clip)>) -> Vec<Held> {
    let mut covered: BTreeMap<u64, Vec<(Tick, Tick)>> = BTreeMap::new();
    for (track, c) in clips {
        let ranges = covered.entry(*track).or_default();
        match ranges.last_mut() {
            Some(last) if c.start <= last.1 => last.1 = last.1.max(c.end()),
            _ => ranges.push((c.start, c.end())),
        }
    }
    covered.into_iter().flat_map(|(track, ranges)| under(p, track, &ranges)).collect()
}

// ---- on screen ---------------------------------------------------------------------

/// Where a block is drawn.
pub fn place(b: &Block, time: &Time, r: Rect) -> Rect {
    let (x0, x1) = (time.px(b.from), time.px(b.to));
    rect(x0, r.y + 1.0, (x1 - x0).max(4.0), r.h - 2.0)
}

/// The block whose header is at a place, and whether it is its right edge.
pub fn header_at(t: &Track, l: &Lane, bar: Tick, time: &Time, r: Rect, at: Vec2) -> Option<(Block, bool)> {
    if at.y > r.y + 1.0 + HEADER + time.slack * 0.5 || l.points.len() < 2 {
        return None;
    }
    let all = blocks(l, &spec(t, &l.target)?, bar);
    let b = all.into_iter().rev().find(|b| {
        let r = place(b, time, r);
        at.x >= r.x - 1.0 && at.x < r.x + (r.w + time.slack * 0.5).max(8.0 + time.slack)
    })?;
    let r = place(&b, time, r);
    Some((b, at.x > r.right() - (r.w * 0.25).min(7.0 + time.slack)))
}

/// Blocks that stand out.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    /// Where the chosen ones begin.
    pub picked: Vec<Tick>,
    pub hover: Option<Tick>,
    /// Stretches of time that are being carried along with clips.
    pub along: Vec<(Tick, Tick)>,
}

/// The plates behind the curve.
pub fn draw(ui: &mut Ui, l: &Lane, spec: &ParamSpec, r: Rect, look: &Look) {
    let (time, hue, marks) = (&look.time, look.hue, look.marks);
    for b in blocks(l, spec, look.bar).iter().filter(|b| time.sees(b.from, b.to)) {
        let near = |t: &Tick| (t - b.from).abs() <= JUMP;
        let picked = marks.picked.iter().any(near);
        let along = marks.along.iter().any(|a| a.0 < b.to && b.from < a.1);
        let hover = marks.hover.as_ref().is_some_and(near);
        let on = if l.off { 0.45 } else { 1.0 };
        let r = place(b, time, r);
        ui.p.fill(r, theme::R_CONTROL, hue.ink.alpha(on * if picked || along { 0.8 } else { 0.55 }));
        let head = rect(r.x, r.y, r.w, HEADER);
        ui.p.fill(head, theme::R_CONTROL, hue.dim.alpha(on * if picked || along { 0.6 } else if hover { 0.5 } else { 0.32 }));
        let (width, edge) = match () {
            _ if picked => (1.25, theme::BONE),
            _ if along || hover => (1.0, hue.base.alpha(0.8)),
            _ => (ui.p.hair(), hue.dim.alpha(0.7 * on)),
        };
        ui.p.stroke(r, theme::R_CONTROL, width, edge);
        if picked && ui.is_touch() && r.w > 18.0 {
            crate::parts::pull_tab(&mut ui.p, innards_ui::vec2(r.right(), head.center().y), r.h);
        }
        // The name stays in view while any of the block is.
        let x = r.x.max(time.x) + 5.0;
        let room = rect(x, head.y, head.right() - 4.0 - x, head.h);
        if room.w < 14.0 {
            continue;
        }
        let st = theme::small().size(9.5).color(if picked { theme::BONE } else { hue.base.alpha(on) });
        if let Some(text) = labels(l, spec, b).into_iter().find(|s| ui.p.text_width(s, &st) <= room.w) {
            ui.p.text_in(room, Align::Left, &text, &st);
        }
    }
}

/// What a block does, from the longest way of saying it to the shortest.
pub fn labels(l: &Lane, spec: &ParamSpec, b: &Block) -> Vec<String> {
    let was = before(&l.points, spec, b.from).unwrap_or_else(|| at(&l.points, spec, b.from));
    let ends = [at(&l.points, spec, b.from), before(&l.points, spec, b.to).unwrap_or(was)];
    let inside = l.points.iter().filter(|q| q.tick >= b.from && q.tick < b.to).map(|q| spec.to_unit(q.value));
    let far = inside.chain(ends).max_by(|x, y| (x - was).abs().total_cmp(&(y - was).abs())).unwrap_or(was);
    let (from, to) = (spec.from_unit(was), spec.from_unit(far));
    if l.target == Target::Bend || spec.unit == Unit::Semitones {
        let by = ((to - from) * 10.0).round() / 10.0;
        return vec![format!("{}{} st", if by < 0.0 { "−" } else { "+" }, by.abs())];
    }
    let say = |v: f32| format(&l.target, spec, v);
    if matches!(spec.curve, Curve::Steps | Curve::Switch) {
        return vec![say(to)];
    }
    vec![format!("{} → {}", say(from), say(to)), say(to)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_song::TrackKind;

    const BAR: Tick = 4 * PPQ;

    /// A song with a volume lane; times in bars.
    fn song(points: &[(f64, f32)]) -> (Project, u64) {
        let mut p = Project::new("t", 120.0);
        let t = p.add_track("a", TrackKind::Instrument, 0.0);
        p.track_mut(t).unwrap().lane_mut(Target::Gain).points = points.iter().map(|q| Point::new(q.0 * 4.0, q.1)).collect();
        (p, t)
    }
    fn lane(p: &Project, t: u64) -> &Lane {
        p.track(t).unwrap().lane(&Target::Gain).unwrap()
    }
    fn found(p: &Project, t: u64) -> Vec<(f64, f64)> {
        let l = lane(p, t);
        blocks(l, &innards_song::score::gain_spec(), BAR).iter().map(|b| [b.from, b.to].map(|t| (t as f64 / BAR as f64 * 100.0).round() / 100.0)).map(|b| (b[0], b[1])).collect()
    }
    fn db(p: &Project, t: u64, bar: f64) -> f32 {
        let s = innards_song::score::gain_spec();
        s.from_unit(position(&lane(p, t).points, &s, bar * BAR as f64).unwrap())
    }
    fn spot(t: u64, bar: f64) -> Spot {
        Spot { track: t, target: Target::Gain, from: (bar * BAR as f64) as Tick }
    }
    /// Up from -20 to 0 dB over bars 4 to 6 and back at once.
    const RISE: [(f64, f32); 5] = [(0.0, -20.0), (4.0, -20.0), (6.0, 0.0), (6.001, -20.0), (20.0, -20.0)];

    #[test]
    fn blocks_are_where_it_moves() {
        let (p, t) = song(&RISE);
        assert_eq!(found(&p, t), [(4.0, 6.0)]);
        // Less than a bar of rest belongs to it, a bar divides.
        let (p, t) = song(&[(1.0, 0.0), (2.0, -9.0), (2.9, -9.0), (4.0, 0.0), (5.0, 0.0), (6.0, -9.0)]);
        assert_eq!(found(&p, t), [(1.0, 4.0), (5.0, 6.0)]);
        // On for six bars is one block, a jump to stay is as long as a bar.
        let (mut p, t) = song(&[(0.0, 0.0), (2.0, -9.0), (8.0, 0.0), (12.0, -3.0)]);
        p.track_mut(t).unwrap().automation[0].points.iter_mut().for_each(|q| q.hold = true);
        assert_eq!(found(&p, t), [(2.0, 8.0), (12.0, 13.0)]);
        // Off and on again: what is on is the block, however close they are.
        let on = [(1.0, 0.0), (1.5, -9.0), (2.0, 0.0), (6.0, -9.0), (8.0, 0.0), (11.0, -9.0)];
        let (mut p, t) = song(&[&[(0.0, -9.0)], &on[..]].concat());
        p.track_mut(t).unwrap().automation[0].points.iter_mut().for_each(|q| q.hold = true);
        assert_eq!(found(&p, t), [(1.0, 6.0), (8.0, 11.0)]);
        // Still lines have none.
        assert_eq!(found(&song(&[(0.0, -3.0), (9.0, -3.0)]).0, 2), []);
    }

    #[test]
    fn moving_leaves_everything_else_alone() {
        let (p, t) = song(&RISE);
        let mut q = p.clone();
        let new = shift(&mut q, &[spot(t, 4.0)], 6 * BAR, false);
        assert_eq!(found(&q, t), [(10.0, 12.0)]);
        assert_eq!(find(&q, &new[0]).unwrap().from, 10 * BAR);
        for (bar, v) in [(3.0, -20.0), (5.0, -20.0), (5.99, -20.0), (9.99, -20.0), (11.0, -10.0), (12.5, -20.0), (30.0, -20.0)] {
            assert!((db(&q, t, bar) - v).abs() < 0.2, "{bar}: {} {:?}", db(&q, t, bar), lane(&q, t).points);
        }
        // There and back again, nothing has changed.
        shift(&mut q, &new, -6 * BAR, false);
        for i in 0..80 {
            let bar = i as f64 * 0.25;
            assert!((db(&q, t, bar) - db(&p, t, bar)).abs() < 0.05, "{bar}");
        }
        assert!(lane(&q, t).points.len() <= RISE.len() + 1, "{:?}", lane(&q, t).points);
        // A copy, right after it: two blocks, though without a pause.
        let mut q = p.clone();
        let new = duplicate(&mut q, &[spot(t, 4.0)]);
        assert_eq!(found(&q, t).len(), 2, "{:?}", found(&q, t));
        assert_eq!(new[0].from, 6 * BAR);
        assert!((db(&q, t, 5.0) + 10.0).abs() < 0.2);
        // Deleted: the value from before.
        delete(&mut q, &new);
        delete(&mut q, &[spot(t, 4.0)]);
        assert_eq!(found(&q, t), []);
        assert!((db(&q, t, 5.5) + 20.0).abs() < 0.01);
        assert!(lane(&q, t).cuts.is_empty());
    }

    #[test]
    fn a_change_of_level_takes_the_rest_along() {
        // A fade out at 4, and something else at 12.
        let (p, t) = song(&[(0.0, 0.0), (4.0, 0.0), (6.0, -40.0), (12.0, -40.0), (13.0, -10.0)]);
        assert_eq!(found(&p, t), [(4.0, 6.0), (12.0, 13.0)]);
        let mut later = p.clone();
        shift(&mut later, &[spot(t, 4.0)], 3 * BAR, false);
        for (bar, v) in [(5.0, 0.0), (6.9, 0.0), (8.0, -20.0), (9.5, -40.0), (11.9, -40.0), (12.5, -25.0), (14.0, -10.0)] {
            assert!((db(&later, t, bar) - v).abs() < 0.3, "{bar}: {}", db(&later, t, bar));
        }
        let mut sooner = p.clone();
        shift(&mut sooner, &[spot(t, 4.0)], -3 * BAR, false);
        for (bar, v) in [(0.5, 0.0), (2.0, -20.0), (3.5, -40.0), (5.0, -40.0), (12.5, -25.0)] {
            assert!((db(&sooner, t, bar) - v).abs() < 0.3, "{bar}: {}", db(&sooner, t, bar));
        }
        let mut gone = p.clone();
        delete(&mut gone, &[spot(t, 4.0)]);
        assert_eq!(found(&gone, t).len(), 1);
        assert!(db(&gone, t, 11.0).abs() < 0.01 && (db(&gone, t, 12.5) + 25.0).abs() < 0.3);
    }

    #[test]
    fn bent_lines_are_cut_exactly() {
        let (mut p, t) = song(&[(0.0, -40.0), (4.0, 0.0), (9.0, 0.0)]);
        p.track_mut(t).unwrap().automation[0].points[0].bend = 0.7;
        let was = p.clone();
        let right = cut(&mut p, &[spot(t, 0.0)], 3 * BAR);
        assert_eq!(found(&p, t), [(0.0, 3.0), (3.0, 4.0)]);
        shift(&mut p, &right, 10 * BAR, true);
        for i in 0..40 {
            let k = i as f64 / 40.0;
            assert!((db(&p, t, k * 4.0) - db(&was, t, k * 4.0)).abs() < 0.02);
            assert!((db(&p, t, 13.0 + k) - db(&was, t, 3.0 + k)).abs() < 0.05, "{k}");
        }
        // Together again.
        let both = [spot(t, 0.0), spot(t, 3.0)];
        assert_eq!(join(&mut p, &both).unwrap(), [spot(t, 0.0)]);
        assert_eq!(found(&p, t)[0], (0.0, 4.0));
        assert!(join(&mut p, &[spot(t, 0.0), spot(t, 13.0)]).is_err());
    }

    #[test]
    fn slower_faster_and_again() {
        let (p, t) = song(&RISE);
        let mut q = p.clone();
        pull(&mut q, &spot(t, 4.0), 2 * BAR, false);
        assert_eq!(found(&q, t), [(4.0, 8.0)]);
        assert!((db(&q, t, 6.0) + 10.0).abs() < 0.2 && (db(&q, t, 8.01) + 20.0).abs() < 0.01);
        pull(&mut q, &spot(t, 4.0), -3 * BAR, false);
        assert_eq!(found(&q, t), [(4.0, 5.0)]);
        assert!((db(&q, t, 4.5) + 10.0).abs() < 0.2 && (db(&q, t, 6.0) + 20.0).abs() < 0.01);
        // Two and a half times.
        let mut q = p.clone();
        pull(&mut q, &spot(t, 4.0), 3 * BAR, true);
        assert_eq!(found(&q, t).len(), 1, "{:?}", found(&q, t));
        for (bar, v) in [(5.0, -10.0), (7.0, -10.0), (8.5, -15.0), (9.5, -20.0)] {
            assert!((db(&q, t, bar) - v).abs() < 0.3, "{bar}: {}", db(&q, t, bar));
        }
    }

    /// Whatever the curve, what goes along with clips arrives as it was, and
    /// around it nothing changes.
    #[test]
    fn travelling_changes_nothing_else() {
        let mut dice = crate::desk::torture::Dice(7);
        let s = innards_song::score::gain_spec();
        for round in 0..400 {
            let (mut p, t) = song(&[]);
            let l = &mut p.track_mut(t).unwrap().automation[0];
            for _ in 0..1 + dice.below(12) {
                let tick = dice.below(16 * 16) as Tick * PPQ / 4;
                let bend = [0.0, 0.0, 0.6, -0.8][dice.below(4)];
                l.points.push(Point { tick, value: dice.below(60) as f32 - 50.0, bend, hold: dice.chance(4) });
            }
            sort_points(&mut l.points);
            let was = p.clone();
            let (a, len) = (dice.below(40) as Tick * PPQ, (1 + dice.below(24)) as Tick * PPQ);
            let (by, copy) = ((dice.below(60) as Tick * PPQ - 20 * PPQ).max(-a), dice.chance(2));
            let held = under(&p, t, &[(a, a + len)]);
            follow(&mut p, &held, by, copy, |t| t);
            let unit = |p: &Project, tick: Tick| position(&lane(p, t).points, &s, tick as f64).unwrap();
            for tick in (0..100 * PPQ).step_by(PPQ as usize / 8) {
                let there = tick >= a + by && tick < a + by + len;
                let left = !copy && tick >= a && tick < a + len;
                let from = if held.is_empty() || !there && !left { tick } else if there { tick - by } else { continue };
                let (x, y) = (unit(&p, tick), unit(&was, from));
                assert!((x - y).abs() < 2e-3, "round {round}: at {tick} {x} and not {y}; {a}+{len} by {by}, {copy}\n{:?}\n{:?}", lane(&was, t).points, lane(&p, t).points);
            }
            assert!(lane(&p, t).points.windows(2).all(|w| w[0].tick < w[1].tick), "round {round}");
        }
    }

    #[test]
    fn on_another_knob_the_position_counts() {
        let (mut p, t) = song(&RISE);
        let mut held = pick_up(&p, &[spot(t, 4.0)]);
        held[0].from = 0;
        paste(&mut p, &held, 2 * BAR, Some((t, Target::Pan)));
        let track = p.track(t).unwrap();
        let (pan, spec) = (track.lane(&Target::Pan).unwrap(), spec(track, &Target::Pan).unwrap());
        // -20 and 0 dB of -60 to 12, on the way from left to right.
        let unit = |bar: f64| position(&pan.points, &spec, bar * BAR as f64).unwrap();
        assert!((unit(1.0) - 0.5).abs() < 0.01 && (unit(5.0) - 0.5).abs() < 0.01, "{:?}", pan.points);
        assert!((unit(2.0) - 40.0 / 72.0).abs() < 0.01 && (unit(3.99) - 60.0 / 72.0).abs() < 0.01);
    }

    #[test]
    fn blocks_say_what_they_do() {
        let s = innards_song::score::gain_spec();
        let (p, t) = song(&RISE);
        let l = lane(&p, t);
        let b = blocks(l, &s, BAR)[0];
        assert!(labels(l, &s, &b)[0].contains('→') && labels(l, &s, &b)[1].contains('0'));
        let mut p = p.clone();
        let l = p.track_mut(t).unwrap().lane_mut(Target::Bend);
        l.points = vec![Point::new(0.0, 0.0), Point::new(4.0, 7.0), Point::new(8.0, 7.0)];
        let l = p.track(t).unwrap().lane(&Target::Bend).unwrap();
        let s = spec(p.track(t).unwrap(), &Target::Bend).unwrap();
        assert_eq!(labels(l, &s, &blocks(l, &s, BAR)[0]), ["+7 st"]);
    }
}
