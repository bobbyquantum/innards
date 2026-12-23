//! Tiny pictures of things: a song, a clip, a patch.

use innards_engine::{NodeKind, Patch, Prim, patch_at};
use innards_song::{Clip, Content, Project};
use innards_ui::theme::{self, Hue};
use innards_ui::{Rect, Ui, rect, vec2};

use crate::desk::{Desk, Place};
use crate::parts::schematic::{self, Detail};

/// Picture for the depth rail; false if there is none.
pub fn place(ui: &mut Ui, desk: &Desk, place: &Place, r: Rect) -> bool {
    match place {
        Place::Song => {
            song(ui, &desk.p, r);
            !desk.p.tracks.is_empty()
        }
        Place::Clip(id) => match desk.p.clip(*id) {
            Some((t, c)) => {
                notes(ui, c, r, theme::hue(t.hue).base);
                c.notes().is_some()
            }
            None => false,
        },
        Place::Patch { device, path } => {
            let Some((t, d)) = desk.p.device(*device) else { return false };
            let Some(p) = patch_at(&d.patch, path) else { return false };
            patch(ui, p, r, theme::hue(t.hue));
            true
        }
        Place::Circuit { device, path, node } => {
            let patch = desk.p.device(*device).and_then(|(_, d)| patch_at(&d.patch, path));
            let kind = patch.and_then(|p| p.node(*node)).map(|n| &n.kind);
            let Some(NodeKind::Prim(Prim::Circuit { circuit, .. })) = kind else { return false };
            ui.scope("circuit", |ui| schematic::draw(ui, circuit, r.inset(2.0), None, Detail::Sketch));
            !circuit.parts.is_empty()
        }
        _ => false,
    }
}

/// The arrangement as coloured strips.
pub fn song(ui: &mut Ui, p: &Project, r: Rect) {
    let tracks: Vec<_> = p.tracks.iter().filter(|t| !t.clips.is_empty()).collect();
    let end = p.end().max(1) as f32;
    let h = r.h / tracks.len().max(1) as f32;
    for (i, t) in tracks.iter().enumerate() {
        let hue = theme::hue(t.hue);
        for c in &t.clips {
            let x0 = r.x + r.w * c.start as f32 / end;
            let w = (r.w * c.len as f32 / end - 0.5).max(0.5);
            let color = if c.muted { hue.dim.alpha(0.4) } else { hue.base.alpha(0.85) };
            ui.p.fill(rect(x0, r.y + h * i as f32, w, (h - 0.5).max(0.5)), 0.0, color);
        }
    }
}

/// The notes of a clip, fitted into `r`, following its loop.
pub fn notes(ui: &mut Ui, c: &Clip, r: Rect, color: innards_ui::Color) {
    let Content::Notes(list) = &c.content else { return };
    let (lo, hi) = list.iter().fold((127, 0), |(l, h), n| (n.key.min(l), n.key.max(h)));
    if lo > hi || c.len <= 0 {
        return;
    }
    let span = (hi - lo).max(8) as f32 + 1.0;
    let h = (r.h / span).clamp(1.0, 4.0);
    let k = r.w / c.len as f32;
    for (start, len, i) in c.sounding() {
        let n = &list[i];
        let y = r.bottom() - h - (r.h - h) * (n.key - lo) as f32 / (span - 1.0);
        let x = r.x + (start - c.start) as f32 * k;
        if x > r.right() {
            continue;
        }
        let w = (len as f32 * k - 0.6).max(0.8);
        ui.p.fill(rect(x, y, w, h), 0.0, color.alpha(0.45 + 0.5 * n.vel));
    }
}

/// A patch as dots and lines.
pub fn patch(ui: &mut Ui, p: &Patch, r: Rect, hue: Hue) {
    let at: Vec<_> = p.nodes.iter().filter_map(|n| Some((n.id, n.pos?, matches!(n.kind, NodeKind::Sub(_))))).collect();
    let Some(first) = at.first() else { return };
    let mut b = [first.1[0], first.1[1], first.1[0], first.1[1]];
    for (_, q, _) in &at {
        b = [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])];
    }
    let inner = r.inset(3.0);
    let k = (inner.w / (b[2] - b[0]).max(1.0)).min(inner.h / (b[3] - b[1]).max(1.0));
    let mid = vec2((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
    let point = |q: [f32; 2]| inner.center() + (vec2(q[0], q[1]) - mid) * k;
    let find = |id| at.iter().find(|a| a.0 == id).map(|a| point(a.1));
    for e in &p.edges {
        if let (Some(a), Some(b)) = (find(e.from.node), find(e.to.node)) {
            ui.p.line(a, b, (0.6, hue.dim));
        }
    }
    for (_, q, sub) in &at {
        ui.p.circle(point(*q), if *sub { 1.8 } else { 1.0 }, hue.base);
    }
}
