//! Rooms: how they ring out.

use innards_ui::theme;
use innards_ui::{Align, Rect, Stroke, Ui, Vec2, rect, vec2};

use super::super::Cx;
use super::super::anatomy::Section;
use super::{State, chip_kind, knob, name, number, screen, telemetry};
use crate::desk::Desk;

pub fn space(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect) {
    let area = screen(ui, r);
    let mut out = [0.0; 64];
    let t = telemetry(desk, cx, s.source.as_ref(), &mut out).to_vec();
    let view = rect(area.x, area.y + 13.0, area.w, area.h - 13.0);
    let hair = ui.p.hair();
    ui.p.hline(view.x, view.right(), view.bottom(), hair, theme::EDGE);
    if desk.playing() {
        ui.request_redraw();
    }
    let text = match (chip_kind(s), t.len()) {
        ("spring", 1..) => {
            springs(ui, cx, st, view, &t);
            None
        }
        ("room", 3..) => {
            reflections(ui, cx, view, &t);
            Some(format!("{:.0} ms", t.chunks_exact(3).map(|c| c[0]).fold(0.0, f32::max) * 1000.0))
        }
        ("nonlin" | "convolve", 2..) => {
            shape(ui, cx, view, &t);
            None
        }
        ("plate" | "hall", 4..) => {
            decay(ui, cx, st, view, [t[0], t[1], t[2]], t[3]);
            Some(format!("{:.1} s", t[1]))
        }
        ("shimmer", 3..) => {
            decay(ui, cx, st, view, [t[0] * 1.1, t[0], t[0] * 0.8], t[1]);
            rising(ui, cx, view, st.smooth.get(1).copied().unwrap_or(0.0).max(t[2]));
            Some(format!("{:.1} s", t[0]))
        }
        _ => {
            let time = knob(cx, s, &["decay", "length", "time", "size"]).unwrap_or(1.5).max(0.05);
            decay(ui, cx, st, view, [time * 1.1, time, time * 0.6], 0.0);
            None
        }
    };
    name(ui, r, &s.title);
    if let Some(t) = text {
        number(ui, r, &t);
    }
}

/// Three curves for lows, middle and highs, lit from the left by what is in
/// the tank.
fn decay(ui: &mut Ui, cx: &Cx, st: &mut State, r: Rect, times: [f32; 3], tank: f32) {
    let level = st.needle(0, ((20.0 * tank.max(1e-6).log10() + 60.0) / 60.0).clamp(0.0, 1.0), ui.dt());
    let long = times.iter().copied().fold(0.1f32, f32::max);
    let span = (long * 1.05).log2().ceil().exp2().max(0.25);
    // −60 dB at the decay time, on a floor of −60.
    let line = |time: f32| -> Vec<Vec2> {
        (0..=60).map(|i| i as f32 / 60.0).map(|u| r.at(u, (u * span / time.max(0.02)).min(1.0))).collect()
    };
    let hair = ui.p.hair();
    let step = if span <= 1.0 { 0.25 } else if span <= 4.0 { 1.0 } else { span / 4.0 };
    let mut at = step;
    while at < span * 0.99 {
        let x = r.x + r.w * at / span;
        ui.p.vline(x, r.y, r.bottom(), hair, theme::EDGE);
        let text = if step < 1.0 { format!("{at:.2} s") } else { format!("{at:.0} s") };
        ui.p.text_in(rect(x + 3.0, r.y, 40.0, 11.0), Align::Left, &text, &theme::number().size(theme::T_TINY).color(theme::BONE_DIM));
        at += step;
    }
    let [low, mid, high] = times.map(line);
    ui.p.area(&low, r.bottom(), cx.hue.base.alpha(0.10), cx.hue.base.alpha(0.03));
    ui.p.area(&mid, r.bottom(), cx.hue.base.alpha(0.14), cx.hue.base.alpha(0.04));
    ui.p.area(&high, r.bottom(), cx.hue.base.alpha(0.18), cx.hue.base.alpha(0.05));
    ui.p.polyline(&low, (1.0, cx.hue.dim));
    ui.p.with_glow(0.4 + level, |p| p.polyline(&mid, (1.75, cx.hue.base)));
    ui.p.polyline(&high, (1.0, cx.hue.base.alpha(0.7)));
    let fill = rect(r.x, r.bottom() - r.h * level, 3.0, r.h * level);
    ui.p.with_glow(1.0, |p| p.fill(fill, 1.5, cx.hue.bright));
}

/// Shifted sound climbing out of the tail.
fn rising(ui: &mut Ui, cx: &Cx, r: Rect, level: f32) {
    let k = (level * 4.0).clamp(0.15, 1.0);
    for i in 0..4 {
        let x = r.x + r.w * (0.2 + 0.18 * i as f32);
        let y = r.bottom() - r.h * (0.25 + 0.16 * i as f32);
        let step = [vec2(x, y + 8.0), vec2(x, y), vec2(x + r.w * 0.1, y)];
        ui.p.with_glow(k, |p| p.polyline(&step, (1.5, cx.hue.bright.alpha(0.3 + 0.7 * k))));
    }
}

/// Early reflections: when, how loud, from which side.
fn reflections(ui: &mut Ui, cx: &Cx, r: Rect, t: &[f32]) {
    let far = t.chunks_exact(3).map(|c| c[0]).fold(0.01f32, f32::max) * 1.1;
    let hair = ui.p.hair();
    let mid = r.center().y;
    ui.p.hline(r.x, r.right(), mid, hair, theme::EDGE);
    ui.p.vline(r.x + 1.0, r.y, r.bottom(), 1.5, theme::BONE_DIM);
    let top = t.chunks_exact(3).map(|c| c[1].abs()).fold(1e-3f32, f32::max);
    for c in t.chunks_exact(3) {
        let x = r.x + r.w * c[0] / far;
        let h = r.h * 0.46 * (c[1].abs() / top);
        let pan = c[2].clamp(-1.0, 1.0);
        let (up, down) = (h * (0.5 - 0.5 * pan), h * (0.5 + 0.5 * pan));
        let k = c[1].abs() / top;
        ui.p.with_glow(k * 0.8, |p| p.line(vec2(x, mid - up), vec2(x, mid + down), Stroke::new(2.0, cx.hue.base.alpha(0.35 + 0.65 * k))));
        ui.p.circle(vec2(x, mid - up + (up + down) * (0.5 + 0.5 * pan)), 2.0, cx.hue.bright);
    }
}

fn shape(ui: &mut Ui, cx: &Cx, r: Rect, t: &[f32]) {
    let n = t.len();
    let line: Vec<_> = t.iter().enumerate().map(|(i, v)| r.at(i as f32 / (n - 1) as f32, 1.0 - 0.94 * v.clamp(0.0, 1.0))).collect();
    ui.p.area(&line, r.bottom(), cx.hue.base.alpha(0.3), cx.hue.base.alpha(0.05));
    ui.p.with_glow(0.7, |p| p.polyline(&line, (1.75, cx.hue.base)));
}

/// Coils that tremble with their level.
fn springs(ui: &mut Ui, cx: &Cx, st: &mut State, r: Rect, t: &[f32]) {
    let n = t.len().min(4);
    let hair = ui.p.hair();
    for (i, v) in t.iter().take(n).enumerate() {
        let level = st.needle(i, (v * 2.0).clamp(0.0, 1.0), ui.dt());
        let y = r.y + r.h * (i as f32 + 0.5) / n as f32;
        let turns = 22 + i * 4;
        let amp = (r.h / n as f32 * 0.32).min(6.0);
        let time = ui.time() as f32;
        let points: Vec<Vec2> = (0..=turns * 8)
            .map(|k| {
                let u = k as f32 / (turns * 8) as f32;
                let a = u * turns as f32 * std::f32::consts::TAU;
                let shake = level * 3.0 * (time * 23.0 + u * 31.0 + i as f32).sin();
                vec2(r.x + 10.0 + (r.w - 20.0) * u + a.cos() * 1.5, y + a.sin() * amp + shake * (u * std::f32::consts::PI).sin())
            })
            .collect();
        ui.p.with_glow(level * 0.4, |p| p.polyline(&points, (1.0, cx.hue.base.alpha(0.55 + 0.45 * level))));
        for x in [r.x + 6.0, r.right() - 6.0] {
            ui.p.disc(vec2(x, y), 2.5, theme::PLATE, hair.max(0.75), theme::BONE_DIM);
        }
    }
}
