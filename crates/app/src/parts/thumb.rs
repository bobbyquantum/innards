//! Tiny pictures of things: a song, a clip, a patch.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use innards_circuit::Circuit;
use innards_engine::{NodeKind, Patch, Prim, patch_at};
use innards_song::{Clip, Content, Project, Track};
use innards_ui::theme::{self, Hue};
use innards_ui::{Rect, Ui, Vec2, rect, vec2};

use super::xray::{self, Plan, Thing};
use crate::desk::{Desk, Place};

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
        Place::Home => {
            home(ui, r);
            true
        }
        Place::Mixer => {
            mixer(ui, desk, r);
            true
        }
        Place::Track(id) => match desk.p.track(*id) {
            Some(t) => {
                chain(ui, t, r);
                true
            }
            None => false,
        },
        Place::Circuit { device, path, node } => {
            let Some((t, d)) = desk.p.device(*device) else { return false };
            let kind = patch_at(&d.patch, path).and_then(|p| p.node(*node)).map(|n| &n.kind);
            let Some(NodeKind::Prim(Prim::Circuit { circuit, .. })) = kind else { return false };
            board(ui, circuit, r, theme::hue(t.hue));
            true
        }
        Place::Sample(name) => match desk.p.samples.get(name) {
            Some(s) => {
                wave(ui, &s.channels[0], r);
                true
            }
            None => false,
        },
    }
}

/// The jack over the "i": where everything begins.
fn home(ui: &mut Ui, r: Rect) {
    let c = r.center();
    let hue = theme::hue(0.555);
    ui.p.line(vec2(c.x, c.y - 2.0), vec2(c.x, c.y + 8.0), (2.0, theme::BONE));
    let base = c.y + 8.0;
    ui.p.line(vec2(r.x, base), vec2(c.x, base), (0.8, hue.base));
    ui.p.line(vec2(c.x, base), vec2(r.right(), base), (0.8, hue.dim));
    ui.p.ring(vec2(c.x, c.y - 7.0), 2.6, 1.3, hue.base);
}

/// Faders with their levels.
fn mixer(ui: &mut Ui, desk: &Desk, r: Rect) {
    let all: Vec<_> = desk.p.all_tracks().collect();
    let r = r.inset_xy(3.0, 2.0);
    let step = (r.w / all.len().max(1) as f32).min(7.0);
    let left = r.x + (r.w - step * all.len() as f32) / 2.0;
    for (i, t) in all.iter().enumerate() {
        let x = left + (i as f32 + 0.5) * step;
        let hue = theme::hue(t.hue);
        ui.p.line(vec2(x, r.y), vec2(x, r.bottom()), (0.6, theme::BONE_FAINT));
        let level = desk.level(t.id).peak[0].max(1e-4).log10() * 20.0;
        let up = |db: f32| r.bottom() - r.h * ((db + 48.0) / 60.0).clamp(0.0, 1.0);
        ui.p.line(vec2(x, r.bottom()), vec2(x, up(level)), (1.4, hue.base));
        let y = up(t.strip.gain_db);
        let w = (step * 0.36).max(1.0);
        ui.p.line(vec2(x - w, y), vec2(x + w, y), (1.4, theme::BONE));
    }
}

/// Instrument and effects on their wire.
fn chain(ui: &mut Ui, t: &Track, r: Rect) {
    let hue = theme::hue(t.hue);
    let n = (t.inserts.len() + 1).min(5) as f32;
    let y = r.center().y;
    ui.p.line(vec2(r.x, y), vec2(r.right(), y), (0.8, hue.dim));
    let step = r.w / n;
    let w = (step - 3.0).min(12.0);
    for i in 0..n as usize {
        let at = rect(r.x + step * (i as f32 + 0.5) - w / 2.0, y - 7.0, w, 14.0);
        let first = i == 0 && t.instrument.is_some();
        let fill = if first { hue.base } else { theme::FILM.mix(hue.ink, 0.7) };
        ui.p.plate(at, 1.5, fill, 0.8, hue.base);
    }
}

fn board(ui: &mut Ui, c: &Circuit, r: Rect, hue: Hue) {
    let b = xray::board(c);
    let k = (r.w / b.w).min(r.h / b.h);
    let place = |x: f32, y: f32| r.center() + (vec2(x, y) - b.center()) * k;
    for w in &c.wires {
        let pts: Vec<Vec2> = w.points.iter().map(|q| place(q[0] as f32, q[1] as f32)).collect();
        ui.p.polyline(&pts, (0.8, hue.base));
    }
    for part in &c.parts {
        xray::symbol(&mut ui.p, part, &place, theme::BONE.alpha(0.85));
    }
}

fn wave(ui: &mut Ui, x: &[f32], r: Rect) {
    let n = r.w as usize;
    for i in 0..n {
        let part = &x[i * x.len() / n..(i + 1) * x.len() / n];
        let step = (part.len() / 60).max(1);
        let peak = part.iter().step_by(step).fold(0.0_f32, |m, v| m.max(v.abs())).min(1.0);
        let h = (peak * r.h * 0.5).max(0.4);
        ui.p.fill(rect(r.x + i as f32, r.center().y - h, 0.7, 2.0 * h), 0.0, theme::BONE.alpha(0.8));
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
    for (start, end, i) in c.sounding() {
        let n = &list[i];
        let y = r.bottom() - h - (r.h - h) * (n.key - lo) as f32 / (span - 1.0);
        let x = r.x + (start - c.start) as f32 * k;
        if x > r.right() {
            continue;
        }
        let w = ((end - start) as f32 * k - 0.6).max(0.8);
        ui.p.fill(rect(x, y, w, h), 0.0, color.alpha(0.45 + 0.5 * n.vel));
    }
}

thread_local! {
    /// Layouts of patches nobody has arranged by hand, by address and size.
    static PLANS: RefCell<HashMap<(usize, usize, usize), Rc<Plan>>> = RefCell::default();
}

/// The wiring on the outermost level.
fn plan(p: &Patch) -> Rc<Plan> {
    let key = (std::ptr::from_ref(p) as usize, p.nodes.len(), p.edges.len());
    PLANS.with_borrow_mut(|plans| {
        if plans.len() > 200 {
            plans.clear();
        }
        plans.entry(key).or_insert_with(|| Rc::new(xray::plan(p, 0))).clone()
    })
}

/// A patch as dots and lines. Large enough, one can tell the parts.
pub fn patch(ui: &mut Ui, p: &Patch, r: Rect, hue: Hue) {
    let plan = plan(p);
    let inner = r.inset(3.0);
    let k = (inner.w / plan.size.x.max(1.0)).min(inner.h / plan.size.y.max(1.0));
    let mut place = |f: &dyn Fn(Vec2) -> Vec2, w: f32| {
        for l in &plan.wires {
            let (a, b) = (f(l.from), f(l.to));
            let bend = vec2((b.x - a.x).abs() * 0.5, 0.0);
            ui.p.bezier(a, a + bend, b - bend, b, (w, hue.dim));
        }
        for q in &plan.parts {
            let at = Rect::from_points(f(q.at.min()), f(q.at.max()));
            match &q.thing {
                Thing::Frame(_) | Thing::Board(_) | Thing::Chip(_) if at.w > 5.0 => {
                    ui.p.plate(at, 1.5, theme::FILM.mix(hue.ink, 0.6), ui.p.hair(), hue.base);
                    if let (Thing::Chip(icon), true) = (&q.thing, at.w.min(at.h) > 13.0) {
                        ui.p.icon(*icon, at.center(), 11.0, hue.base);
                    }
                }
                Thing::Frame(_) => ui.p.circle(at.center(), 1.8, hue.base),
                Thing::Port => {}
                _ => ui.p.circle(at.center(), if w > 0.8 { 1.6 } else { 1.0 }, hue.base),
            }
        }
    };
    // Wide patches may be squeezed a little rather than become a thread.
    let stretch = (inner.h / (plan.size.y * k).max(1.0)).min(2.2);
    let mid = plan.size * 0.5;
    let to = |q: Vec2| inner.center() + vec2((q.x - mid.x) * k, (q.y - mid.y) * k * stretch);
    place(&to, if r.w > 100.0 { 1.0 } else { 0.7 });
}
