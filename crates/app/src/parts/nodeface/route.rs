//! Ways for cables that would run behind boxes or backwards: along a free
//! street, like on a circuit board.

use innards_ui::{Cable, Lane, Rect, Vec2, theme};

#[derive(Clone, Copy, Debug)]
pub struct Wire {
    pub a: Vec2,
    pub b: Vec2,
    /// The boxes at its ends.
    pub from: usize,
    pub to: usize,
    /// Which socket of `from`.
    pub out: usize,
}

/// Space kept from boxes.
const CLEAR: f32 = 7.0;
/// Between streets of different signals.
const APART: f32 = 11.0;

/// The street of every wire that needs one, and how much of all wires is
/// hidden behind boxes in the end.
pub fn lanes(boxes: &[Rect], wires: &[Wire]) -> (Vec<Option<Lane>>, f32) {
    let mut out: Vec<Option<Lane>> = vec![None; wires.len()];
    let mut taken: Vec<(Lane, usize)> = Vec::new();
    let mut hidden = 0.0;
    // Short ones first: they have the least choice.
    let mut order: Vec<usize> = (0..wires.len()).collect();
    order.sort_by(|a, b| wires[*a].a.distance(wires[*a].b).total_cmp(&wires[*b].a.distance(wires[*b].b)).then(a.cmp(b)));
    for i in order {
        let w = &wires[i];
        let ahead = w.b.x > w.a.x + 8.0;
        let straight = Cable::new(w.a, w.b, theme::NEUTRAL);
        let blocked = cost(&straight, w, boxes);
        if ahead && blocked < 1.0 {
            continue;
        }
        let mut best = (if ahead { blocked * 6.0 + w.a.distance(w.b) } else { f32::MAX }, blocked, None);
        for lane in choices(w, boxes, ahead) {
            let lane = beside(lane, w, &taken);
            let c = Cable { lane: Some(lane), ..straight };
            let long = (lane.x1 - w.a.x).abs() + (lane.x2 - lane.x1).abs() + (w.b.x - lane.x2).abs();
            let climb = (lane.y - w.a.y).abs() + (lane.y - w.b.y).abs();
            // A street of a few steps is only a kink.
            let kink = if ahead { (60.0 - (lane.x2 - lane.x1)).max(0.0) } else { 0.0 };
            let least = long + climb * 1.3 + kink;
            if least >= best.0 {
                continue;
            }
            let hide = cost(&c, w, boxes);
            let all = least + hide * 6.0;
            if all < best.0 {
                best = (all, hide, Some(lane));
            }
        }
        hidden += best.1;
        out[i] = best.2;
        if let Some(l) = best.2 {
            taken.push((l, w.from * 64 + w.out));
        }
    }
    (out, hidden)
}

/// Streets worth trying: just above and below everything in between.
fn choices(w: &Wire, boxes: &[Rect], ahead: bool) -> Vec<Lane> {
    let (left, right) = (w.a.x.min(w.b.x) - 10.0, w.a.x.max(w.b.x) + 10.0);
    let near = |r: &Rect| r.x < right && r.right() > left;
    let mut ys: Vec<f32> = boxes.iter().filter(|r| near(r)).flat_map(|r| [r.y - CLEAR - 8.0, r.bottom() + CLEAR + 8.0]).collect();
    if ahead {
        // Straight out and then over, or over and straight in.
        ys.extend([w.a.y, w.b.y]);
    } else {
        ys.push((w.a.y + w.b.y) * 0.5);
    }
    // The nearest ones are enough.
    let far = |y: f32| (y - w.a.y).abs() + (y - w.b.y).abs();
    ys.sort_by(|a, b| far(*a).total_cmp(&far(*b)).then(a.total_cmp(b)));
    ys.dedup_by(|a, b| (*a - *b).abs() < 3.0);
    ys.truncate(26);
    let mut out = Vec::new();
    for y in ys {
        if ahead {
            // On the street for as long as something is in the way.
            let span = w.b.x - w.a.x;
            let block = boxes.iter().enumerate().filter(|(i, r)| {
                *i != w.from && *i != w.to && near(r) && r.y - CLEAR < w.a.y.max(w.b.y).max(y) && r.bottom() + CLEAR > w.a.y.min(w.b.y).min(y)
            });
            let (lo, hi) = block.fold((f32::MAX, f32::MIN), |m, (_, r)| (m.0.min(r.x), m.1.max(r.right())));
            let rise = |d: f32| (d.abs() * 0.55).clamp(26.0, 120.0);
            let (r1, r2) = (rise(y - w.a.y).min(span * 0.4), rise(y - w.b.y).min(span * 0.4));
            let x1 = (lo - 6.0).clamp(w.a.x + r1, (w.b.x - r2).max(w.a.x + r1));
            let x2 = (hi + 6.0).clamp(x1, (w.b.x - r2).max(x1));
            out.push(Lane { x1, x2, y });
            out.push(Lane { x1: w.a.x + r1, x2: (w.b.x - r2).max(w.a.x + r1), y });
        } else {
            out.push(Lane { x1: w.a.x + 4.0, x2: w.b.x - 4.0, y });
        }
    }
    out
}

/// Out of the way of streets that others already use.
fn beside(mut lane: Lane, w: &Wire, taken: &[(Lane, usize)]) -> Lane {
    let me = w.from * 64 + w.out;
    let away = if lane.y > (w.a.y + w.b.y) * 0.5 { 1.0 } else { -1.0 };
    for _ in 0..12 {
        let (lo, hi) = (lane.x1.min(lane.x2) - 8.0, lane.x1.max(lane.x2) + 8.0);
        let hit = taken.iter().any(|(t, who)| {
            *who != me && (t.y - lane.y).abs() < APART - 0.5 && t.x1.min(t.x2) < hi && t.x1.max(t.x2) > lo
        });
        if !hit {
            break;
        }
        lane.y += APART * away;
    }
    lane
}

/// Length of a cable that lies behind boxes.
fn cost(c: &Cable, w: &Wire, boxes: &[Rect]) -> f32 {
    let area = c.reaches();
    let near: Vec<(usize, Rect)> = boxes
        .iter()
        .enumerate()
        .map(|(i, r)| (i, if i == w.from || i == w.to { r.inset(3.0) } else { r.inset(-CLEAR) }))
        .filter(|(_, r)| r.intersects(area))
        .collect();
    if near.is_empty() {
        return 0.0;
    }
    let steps = ((area.w + area.h) / 16.0).clamp(12.0, 90.0) as usize;
    let mut sum = 0.0;
    let mut last = c.from;
    for k in 1..steps {
        let q = c.point(k as f32 / steps as f32);
        if near.iter().any(|(_, r)| r.contains(q)) {
            sum += q.distance(last);
        }
        last = q;
    }
    sum
}
