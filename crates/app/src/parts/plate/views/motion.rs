//! Scopes. A chip that has something of its own to show gets its own
//! picture: spinning horns, a running tape, notches that sweep. Everything
//! else is an oscilloscope, or a slow trace for slow signals.

use std::f32::consts::TAU;

use innards_ui::theme;
use innards_ui::widgets::{SpectrumView, scope as wave, scope_grid, trigger};
use innards_ui::{Rect, Stroke, Ui, Vec2, rect, vec2};

use super::super::Cx;
use super::super::anatomy::Section;
use super::super::curves::duck;
use super::filters::{over_frequency, swirl};
use super::{State, chip_kind, knob, name, number, peak, screen, telemetry};
use crate::desk::Desk;

/// About four seconds.
const SLOW: usize = 240;

pub fn scope(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect) {
    let area = screen(ui, r);
    let mut out = [0.0; 24];
    let t = telemetry(desk, cx, s.source.as_ref(), &mut out).to_vec();
    let view = rect(area.x, area.y + 12.0, area.w, area.h - 12.0);
    match (chip_kind(s), t.len()) {
        ("rotary", 4..) => rotary(ui, cx, view, &t),
        ("vinyl", 2..) => record(ui, cx, view, &t),
        ("tape", 3..) => tape(ui, desk, cx, st, view, &t),
        ("phaser", 3..) => phaser(ui, cx, view, &t),
        ("echo", 5..) => echo(ui, cx, s, st, view, &t),
        ("duck", 2..) => ducking(ui, cx, s, view, &t),
        ("chorus" | "ensemble" | "flanger", 2..) => delays(ui, cx, st, view, &t),
        ("stutter", 4..) => {
            slices(ui, cx, view, &t);
        }
        ("lfo" | "follow" | "tremolo", 1..) => slow(ui, desk, cx, s, st, view, &t),
        ("slew", _) => gate(ui, desk, cx, s, st, view),
        _ => trace(ui, desk, cx, s, st, view),
    }
    name(ui, r, &s.title);
    let text = match chip_kind(s) {
        "echo" if t.len() > 1 => Some(format!("{:.0} ms", t[0] * 1000.0)),
        "sat" if !t.is_empty() && t[0] > -60.0 => Some(format!("{:+.0} dB", t[0])),
        "tape" if t.len() > 2 && t[2] < 0.9 => Some("dropout".into()),
        "follow" if !t.is_empty() && t[0] > -90.0 => Some(format!("{:.0} dB", t[0])),
        "rotary" if t.len() > 3 => Some(format!("{:.1} Hz", t[2])),
        "phaser" if !t.is_empty() => Some(format!("{:.0} Hz", t[0])),
        "stutter" if t.len() > 3 && t[0] > 0.5 => Some(format!("×{:.0}", t[2] + 1.0)),
        _ => None,
    };
    if let Some(text) = text {
        number(ui, r, &text);
    }
}

/// The signal itself, standing still.
fn trace(ui: &mut Ui, desk: &mut Desk, cx: &Cx, s: &Section, st: &mut State, r: Rect) {
    let mut x = [0.0; 2048];
    let there = s.source.as_ref().and_then(|s| s.outs.first()).is_some_and(|o| desk.probe(cx.id, *o, &mut x));
    scope_grid(&mut ui.p, r);
    if !there {
        return;
    }
    let from = trigger(&x);
    let mut x = x[from..from + 1024].to_vec();
    let top = peak(&x);
    if top < 1e-3 && !st.held.is_empty() {
        // Between drum hits the last one stays on the tube, without light.
        let step = r.w / (st.held.len() - 1) as f32;
        let points: Vec<Vec2> = st.held.iter().enumerate().map(|(i, v)| vec2(r.x + step * i as f32, r.center().y - v.clamp(-1.0, 1.0) * r.h * 0.5)).collect();
        ui.p.polyline(&points, (1.25, cx.hue.dim.alpha(0.6)));
        return;
    }
    if top > 1.0 {
        x.iter_mut().for_each(|v| *v /= top);
    } else if top > 0.0 {
        // Quiet things may still be seen, but look quieter.
        let k = 1.0 / (0.25 + 0.75 * top);
        x.iter_mut().for_each(|v| *v *= k);
    }
    if top >= 1e-3 {
        st.held.clear();
        st.held.extend(x.iter().step_by(4));
    }
    wave(&mut ui.p, r, &x, cx.hue);
}

fn slow(ui: &mut Ui, desk: &mut Desk, cx: &Cx, s: &Section, st: &mut State, r: Rect, t: &[f32]) {
    let v = match chip_kind(s) {
        "lfo" => [t[1], 0.0],
        "follow" => [((t[0] + 60.0) / 30.0 - 1.0).clamp(-1.0, 1.0), 0.0],
        _ => [t[0] * 2.0 - 1.0, t[1] * 2.0 - 1.0],
    };
    if st.push(&v, SLOW) && desk.playing() {
        ui.request_redraw();
    }
    scope_grid(&mut ui.p, r);
    let lines = if chip_kind(s) == "tremolo" { 2 } else { 1 };
    for k in (0..lines).rev() {
        let points = history(st, r, |t| r.center().y - t[k] * r.h * 0.46);
        let c = if k == 0 { cx.hue.base } else { cx.hue.dim };
        ui.p.with_glow(0.7 * (1 - k) as f32, |p| p.polyline(&points, (1.5, c)));
        if let Some(p) = points.last().filter(|_| k == 0) {
            ui.p.with_glow(1.2, |q| q.circle(*p, 2.5, cx.hue.bright));
        }
    }
}

fn history(st: &State, r: Rect, y: impl Fn(&[f32]) -> f32) -> Vec<Vec2> {
    let n = st.trace.len();
    let step = r.w / (SLOW - 1) as f32;
    st.trace.iter().enumerate().map(|(i, t)| vec2(r.right() - step * (n - 1 - i) as f32, y(t).clamp(r.y, r.bottom()))).collect()
}

/// A gate or chopper: its value over the last seconds.
fn gate(ui: &mut Ui, desk: &mut Desk, cx: &Cx, s: &Section, st: &mut State, r: Rect) {
    let mut x = [0.0; 4];
    if let Some(o) = s.source.as_ref().and_then(|s| s.outs.first()) {
        desk.probe(cx.id, *o, &mut x);
    }
    if st.push(&[x[3]], SLOW) && desk.playing() {
        ui.request_redraw();
    }
    let hair = ui.p.hair();
    ui.p.hline(r.x, r.right(), r.bottom(), hair, theme::EDGE);
    let points = history(st, r, |t| r.bottom() - t[0].clamp(0.0, 1.0) * r.h * 0.9);
    ui.p.area(&points, r.bottom(), cx.hue.base.alpha(0.3), cx.hue.base.alpha(0.08));
    ui.p.with_glow(0.7, |p| p.polyline(&points, (1.5, cx.hue.base)));
}

/// The two horns from above, turning.
fn rotary(ui: &mut Ui, cx: &Cx, r: Rect, t: &[f32]) {
    ui.request_redraw();
    let radius = (r.h * 0.5 - 2.0).min(r.w * 0.24);
    for (i, (angle, k)) in [(t[0], 1.0), (t[1], 0.72)].into_iter().enumerate() {
        let c = vec2(r.x + r.w * (0.28 + 0.44 * i as f32), r.center().y);
        let hair = ui.p.hair();
        ui.p.disc(c, radius, theme::PLATE.alpha(0.5), hair, theme::BONE_FAINT);
        let a = angle * TAU;
        let d = vec2(a.cos(), a.sin());
        let n = vec2(-d.y, d.x);
        // Bell on one side, counterweight on the other.
        let (tip, throat) = (c + d * radius * 0.86 * k, c + d * radius * 0.2);
        let w = radius * 0.34 * k;
        let bell = [throat - n * w * 0.25, tip - n * w, tip + n * w, throat + n * w * 0.25];
        ui.p.with_glow(0.7, |p| p.polygon(&bell, cx.hue.base.alpha(0.75)));
        ui.p.line(c, c - d * radius * 0.6 * k, Stroke::new(1.5, theme::BONE_DIM));
        ui.p.circle(c, 2.5, theme::BONE);
        // Motion trails, longer when it spins faster.
        let speed = t[2 + i].abs();
        let sweep = (speed * 0.14).min(0.8);
        ui.p.arc(c, radius * 0.94, a - sweep * TAU * 0.5, a, (1.5, cx.hue.base.alpha(0.6)));
    }
}

fn record(ui: &mut Ui, cx: &Cx, r: Rect, t: &[f32]) {
    ui.request_redraw();
    let radius = r.h * 0.5 - 1.0;
    let c = vec2(r.center().x - radius * 0.3, r.center().y);
    let hair = ui.p.hair();
    ui.p.disc(c, radius, theme::FILM, hair.max(1.0), theme::BONE_DIM);
    for i in 1..7 {
        ui.p.ring(c, radius * (0.38 + 0.09 * i as f32), hair, theme::EDGE);
    }
    let a = t[0] * TAU;
    ui.p.with_glow(0.4, |p| p.circle(c, radius * 0.3, cx.hue.base.alpha(0.8)));
    let mark = c + vec2(a.cos(), a.sin()) * radius * 0.2;
    ui.p.circle(mark, 2.0, theme::FILM);
    ui.p.circle(c, 1.5, theme::FILM);
    // Light sweeps over the grooves.
    for k in [0.0, 0.5] {
        let b = a + k * TAU;
        ui.p.arc(c, radius * 0.72, b, b + 0.35, (radius * 0.42, theme::BONE.alpha(0.06)));
    }
    let base = vec2(c.x + radius * 1.45, r.y + 5.0);
    let needle = c + vec2(0.62, 0.3) * radius;
    ui.p.line(base, needle, Stroke::new(1.5, theme::BONE));
    ui.p.circle(base, 3.5, theme::BONE_DIM);
    ui.p.with_glow(0.6 + 3.0 * t[1].min(1.0), |p| p.circle(needle, 2.5, cx.hue.bright));
}

fn tape(ui: &mut Ui, desk: &mut Desk, cx: &Cx, st: &mut State, r: Rect, t: &[f32]) {
    if st.push(&[t[0], t[1], t[2]], SLOW) || desk.playing() {
        ui.request_redraw();
    }
    let radius = (r.h * 0.42).min(r.w * 0.16);
    let y = r.y + radius + 1.0;
    let turn = if desk.playing() { ui.time() as f32 * 1.4 } else { 0.0 };
    let hair = ui.p.hair();
    let reels = [r.x + radius + 4.0, r.right() - radius - 4.0];
    let low = r.bottom() - 6.0;
    // Tape runs down from both reels and past the head.
    let path = [vec2(reels[0] - radius * 0.6, y + radius * 0.5), vec2(r.x + r.w * 0.3, low), vec2(r.x + r.w * 0.7, low), vec2(reels[1] + radius * 0.6, y + radius * 0.5)];
    ui.p.polyline(&path, (1.0, theme::BONE_DIM));
    for x in reels {
        let c = vec2(x, y);
        ui.p.disc(c, radius, theme::PLATE, hair.max(1.0), theme::BONE_DIM);
        ui.p.ring(c, radius * 0.72, hair, theme::BONE_FAINT);
        for k in 0..3 {
            let a = turn + k as f32 * TAU / 3.0;
            ui.p.line(c + vec2(a.cos(), a.sin()) * radius * 0.25, c + vec2(a.cos(), a.sin()) * radius * 0.62, Stroke::new(3.0, theme::BONE_FAINT));
        }
        ui.p.circle(c, 2.0, theme::BONE);
    }
    // Wow and flutter between the reels.
    let mid = rect(reels[0] + radius + 6.0, r.y, reels[1] - reels[0] - 2.0 * radius - 12.0, low - r.y - 8.0);
    let far = st.trace.iter().map(|t| t[0].abs()).fold(0.5f32, f32::max);
    let points = history(st, mid, |t| mid.center().y - t[0] / far * mid.h * 0.4);
    ui.p.with_glow(0.6, |p| p.polyline(&points, (1.25, cx.hue.base)));
    let head = Rect::from_center(vec2(r.center().x, low), 14.0, 7.0);
    let glow = t[1].abs().min(1.0);
    ui.p.with_glow(glow * 1.5, |p| p.plate(head, 2.0, theme::PLATE.mix(cx.hue.base, glow), 1.0, theme::BONE));
}

/// Notches that move through the spectrum.
fn phaser(ui: &mut Ui, cx: &Cx, r: Rect, t: &[f32]) {
    let view = SpectrumView { min_db: -30.0, max_db: 6.0, db_per_octave: 0.0, ..Default::default() };
    let hair = ui.p.hair();
    ui.p.hline(r.x, r.right(), view.y(r, 0.0), hair, theme::EDGE);
    for (hz, c, glow) in [(t[1], cx.hue.dim, 0.0), (t[0], cx.hue.base, 0.8)] {
        let line = over_frequency(r, &view, r.bottom(), |f| swirl(f, hz, t[2].max(2.0)));
        ui.p.with_glow(glow, |p| p.polyline(&line, (1.5, c)));
    }
}

/// Repeats over time, left up and right down, as loud as they come back.
fn echo(ui: &mut Ui, cx: &Cx, s: &Section, st: &mut State, r: Rect, t: &[f32]) {
    let feedback = knob(cx, s, &["feedback", "repeats", "regen"]).unwrap_or(0.4).clamp(0.0, 0.98);
    let (l, rt) = (t[0].max(0.01), t[1].max(0.01));
    let span = (l.max(rt) * 6.0).clamp(0.3, 6.0);
    let hair = ui.p.hair();
    let mid = r.center().y;
    ui.p.hline(r.x, r.right(), mid, hair, theme::EDGE);
    let wet = [st.needle(0, t[3], ui.dt()), st.needle(1, t[4], ui.dt())];
    ui.p.vline(r.x + 1.0, r.y + 2.0, r.bottom() - 2.0, 1.5, theme::BONE_DIM);
    for (side, time) in [(-1.0, l), (1.0, rt)] {
        let mut gain = 1.0f32;
        let level = wet[if side < 0.0 { 0 } else { 1 }].clamp(0.0, 1.0);
        for k in 1..40 {
            let x = r.x + r.w * time * k as f32 / span;
            if x > r.right() || gain < 0.02 {
                break;
            }
            let h = r.h * 0.46 * gain;
            let bar = if side < 0.0 { rect(x - 1.25, mid - h, 2.5, h) } else { rect(x - 1.25, mid, 2.5, h) };
            ui.p.with_glow(2.0 * level * gain, |p| p.fill(bar, 1.0, cx.hue.base.alpha((0.3 + 0.7 * gain) * (0.55 + 0.45 * level))));
            gain *= feedback;
        }
    }
}

fn ducking(ui: &mut Ui, cx: &Cx, s: &Section, r: Rect, t: &[f32]) {
    let get = |names: &[&str], or| knob(cx, s, names).unwrap_or(or);
    let (depth, length, curve) = (get(&["depth", "amount"], 1.0), get(&["length"], 0.8), get(&["curve", "shape"], 0.0));
    let line: Vec<_> = (0..=80).map(|i| i as f32 / 80.0).map(|u| r.at(u, 1.0 - 0.94 * duck(u, depth, length, curve))).collect();
    ui.p.area(&line, r.bottom(), cx.hue.base.alpha(0.24), cx.hue.base.alpha(0.03));
    ui.p.with_glow(0.6, |p| p.polyline(&line, (1.75, cx.hue.base)));
    let x = r.x + r.w * t[1].clamp(0.0, 1.0);
    let hair = ui.p.hair();
    ui.p.vline(x, r.y, r.bottom(), hair, theme::BONE_DIM);
    ui.p.with_glow(1.2, |p| p.circle(vec2(x, r.bottom() - 0.94 * r.h * t[0].clamp(0.0, 1.0)), 3.0, cx.hue.bright));
}

/// Moving taps on a line of time.
fn delays(ui: &mut Ui, cx: &Cx, st: &mut State, r: Rect, t: &[f32]) {
    let far = t.iter().copied().fold(1.0f32, f32::max);
    // A scale that doesn't jitter: the next power of two of milliseconds.
    let span = (far * 1.1).log2().ceil().exp2().max(4.0);
    let hair = ui.p.hair();
    ui.p.vline(r.x + 2.0, r.y, r.bottom(), 1.5, theme::BONE_DIM);
    let n = t.len();
    if st.smooth.len() < n {
        st.smooth = t.to_vec();
    }
    for (i, v) in t.iter().enumerate() {
        let y = r.y + r.h * (i as f32 + 0.5) / n as f32;
        ui.p.hline(r.x, r.right(), y, hair, theme::EDGE);
        let x = r.x + 2.0 + (r.w - 6.0) * v / span;
        let before = r.x + 2.0 + (r.w - 6.0) * st.smooth[i] / span;
        st.smooth[i] += (v - st.smooth[i]) * (1.0 - (-5.0 * ui.dt()).exp());
        ui.p.line(vec2(before, y), vec2(x, y), Stroke::new(2.0, cx.hue.base.alpha(0.1)).to(cx.hue.base));
        ui.p.with_glow(1.0, |p| p.circle(vec2(x, y), 2.75, cx.hue.bright));
    }
}

fn slices(ui: &mut Ui, cx: &Cx, r: Rect, t: &[f32]) {
    let active = t[0] > 0.5;
    let n = 8;
    let now = t[2].max(0.0) as usize % n;
    for i in 0..n {
        let c = r.col(i, n, 3.0);
        let on = active && i == now;
        ui.p.fill(c, 2.0, cx.hue.base.alpha(if active && i < now { 0.22 } else { 0.07 }));
        if on {
            let fill = rect(c.x, c.y, c.w * t[1].clamp(0.0, 1.0), c.h);
            ui.p.with_glow(1.0, |p| p.fill(fill, 2.0, cx.hue.base));
        }
    }
}
