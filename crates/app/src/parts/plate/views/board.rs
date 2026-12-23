//! A circuit in miniature, coloured by its voltages.

use innards_circuit::{Part, PartKind};
use innards_ui::theme;
use innards_ui::{Color, Cursor, Rect, Sense, Stroke, Tip, Ui, Vec2, vec2};

use super::super::Cx;
use super::super::anatomy::Source;
use super::{name, screen};
use crate::desk::{Desk, Place};

pub fn board(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, src: Option<&Source>, title: &str, r: Rect) {
    let area = screen(ui, r);
    let Some(b) = src.and_then(|s| s.board.clone()) else { return name(ui, r, title) };
    let resp = ui.interact(ui.id("board"), r, Sense::CLICK);
    ui.name(title, r);
    if resp.hovered {
        ui.set_cursor(Cursor::Pointer);
    }
    ui.tooltip(&resp, || Tip::new(crate::parts::sentence(&b.circuit.name)).text("Double-click to open the circuit."));
    if resp.double_clicked {
        let path = b.path.clone();
        crate::parts::dive(ui, desk, Place::Circuit { device: cx.id, path, node: b.node }, r);
    }
    let mut v = [0.0; 256];
    let n = desk.watch(cx.id, b.key, &mut v);
    if n > 0 && desk.playing() {
        ui.request_redraw();
    }
    let mut lo = [i32::MAX; 2];
    let mut hi = [i32::MIN; 2];
    let mut reach = |p: [i32; 2]| {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    };
    for p in &b.circuit.parts {
        let h = p.kind.half_size();
        reach([p.at[0] - h[0].max(h[1]), p.at[1] - h[0].max(h[1])]);
        reach([p.at[0] + h[0].max(h[1]), p.at[1] + h[0].max(h[1])]);
    }
    b.circuit.wires.iter().flat_map(|w| &w.points).for_each(|p| reach(*p));
    if lo[0] > hi[0] {
        return name(ui, r, title);
    }
    let view = Rect { y: area.y + 10.0, h: area.h - 10.0, ..area };
    let k = (view.w / (hi[0] - lo[0]).max(1) as f32).min(view.h / (hi[1] - lo[1]).max(1) as f32);
    let mid = [(lo[0] + hi[0]) as f32 * 0.5, (lo[1] + hi[1]) as f32 * 0.5];
    let at = |p: [i32; 2]| vec2(view.center().x + (p[0] as f32 - mid[0]) * k, view.center().y + (p[1] as f32 - mid[1]) * k);
    // Recent peaks come after the voltages and the currents: they glow
    // steadily where the voltages themselves would flicker.
    let count = b.nets.count;
    let peaks = v[..n].get(count + b.circuit.parts.len()..).unwrap_or(&[]);
    let top = peaks.iter().take(count).fold(0.05f32, |m, v| m.max(v.abs()));
    let tint = |net: usize| -> (Color, f32) {
        let live = (peaks.get(net).copied().unwrap_or(0.0).abs() / top).clamp(0.0, 1.0).sqrt();
        // Ground is grey; the further from it, the brighter.
        (theme::BONE_FAINT.mix(cx.hue.base, live), live)
    };
    let w = (k * 0.18).clamp(0.75, 1.5);
    ui.clip(r.inset(1.0), theme::R_CONTROL, |ui| {
        for (i, wire) in b.circuit.wires.iter().enumerate() {
            let (c, live) = tint(b.nets.wires.get(i).copied().unwrap_or(0));
            let points: Vec<Vec2> = wire.points.iter().map(|p| at(*p)).collect();
            ui.p.with_glow(live * 0.8, |p| p.polyline(&points, (w, c)));
        }
        for (i, part) in b.circuit.parts.iter().enumerate() {
            let nets = b.nets.terminals.get(i);
            symbol(ui, part, &at, k, w, |t| tint(nets.and_then(|n| n.get(t)).copied().unwrap_or(0)).0);
        }
    });
    name(ui, r, title);
}

/// Small, simplified symbols: enough to recognise the circuit.
fn symbol(ui: &mut Ui, part: &Part, at: &impl Fn([i32; 2]) -> Vec2, k: f32, w: f32, color: impl Fn(usize) -> Color) {
    use PartKind::*;
    let terminals: Vec<Vec2> = part.terminal_points().into_iter().map(at).collect();
    let c = at(part.at);
    let ink = theme::BONE.alpha(0.85);
    let line = |ui: &mut Ui, a: Vec2, b: Vec2, col: Color| ui.p.line(a, b, Stroke::new(w, col));
    let two = |ui: &mut Ui, body: f32| {
        let (a, b) = (terminals[0], terminals[1]);
        let d = (b - a).normalized() * body;
        line(ui, a, c - d, color(0));
        line(ui, c + d, b, color(1));
        d
    };
    match &part.kind {
        Resistor(_) | Rheostat { .. } | Pot { .. } | Inductor(_) => {
            let other = if matches!(part.kind, Pot { .. }) { 2 } else { 1 };
            let (a, b) = (terminals[0], terminals[other]);
            let d = (b - a).normalized();
            let n = vec2(-d.y, d.x) * k * 0.45;
            line(ui, a, c - d * k * 1.1, color(0));
            line(ui, c + d * k * 1.1, b, color(other));
            let zig: Vec<Vec2> = (0..=6)
                .map(|i| c + d * k * (i as f32 / 3.0 - 1.0) * 1.1 + n * if i == 0 || i == 6 { 0.0 } else if i % 2 == 0 { 1.0 } else { -1.0 })
                .collect();
            ui.p.polyline(&zig, (w, ink));
            if other == 2 {
                line(ui, terminals[1], c + (terminals[1] - c) * 0.35, color(1));
            }
        }
        Capacitor(_) => {
            let d = two(ui, k * 0.3);
            let n = vec2(-d.y, d.x) * 2.6;
            line(ui, c - d - n, c - d + n, ink);
            line(ui, c + d - n, c + d + n, ink);
        }
        Diode(_) => {
            let d = two(ui, k * 0.6);
            let n = vec2(-d.y, d.x);
            ui.p.polygon(&[c - d - n, c - d + n, c + d], ink);
            line(ui, c + d - n, c + d + n, ink);
        }
        OpAmp { .. } | Ota { .. } => {
            let d = (terminals[2] - c).normalized();
            let n = vec2(-d.y, d.x);
            let body = [c - d * k * 2.0 - n * k * 2.0, c - d * k * 2.0 + n * k * 2.0, c + d * k * 2.0];
            for (i, t) in terminals.iter().enumerate().take(3) {
                line(ui, *t, if i == 2 { body[2] } else { *t + d * k }, color(i));
            }
            ui.p.polygon(&body, theme::PLATE);
            ui.p.polyline(&[body[0], body[1], body[2], body[0]], (w, ink));
        }
        Ground => {
            let d = (c - terminals[0]).normalized();
            let n = vec2(-d.y, d.x);
            for i in 0..3 {
                let q = terminals[0] + d * k * (0.5 + 0.35 * i as f32);
                line(ui, q - n * k * (0.9 - 0.3 * i as f32), q + n * k * (0.9 - 0.3 * i as f32), theme::BONE_DIM);
            }
        }
        Input { .. } | Output { .. } | Rail(_) => {
            line(ui, terminals[0], c, color(0));
            ui.p.circle(c, (k * 0.55).max(1.75), color(0));
        }
        _ => {
            // Transistors, tubes, transformers: a round body with its legs.
            for (i, t) in terminals.iter().enumerate() {
                line(ui, *t, c + (*t - c) * 0.45, color(i));
            }
            ui.p.disc(c, k * 1.3, theme::PLATE.alpha(0.9), w, ink);
        }
    }
}
