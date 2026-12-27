//! Loudness: what a compressor, limiter or gate does to it.

use innards_ui::theme;
use innards_ui::{Align, Cursor, Edit, Rect, Sense, Tip, Ui, rect, vec2};

use super::super::Cx;
use super::super::anatomy::{Drive, Section};
use super::super::controls::read;
use super::super::curves::Transfer;
use super::{State, chip_kind, knob, name, number, screen, telemetry};
use crate::desk::Desk;

/// Frames of history: about four seconds.
const HISTORY: usize = 240;
const LOW: f32 = -60.0;

/// The curve of the chip as the knobs stand.
fn transfer(cx: &Cx, s: &Section) -> Option<Transfer> {
    let chip = s.source.as_ref()?.chip.as_ref()?;
    let port = |p: &str, or: f32| match cx.a.drive(chip, p) {
        Some(Drive::Knob(i)) => cx.values[i],
        Some(Drive::Fixed(v)) => v,
        _ => or,
    };
    Some(match chip.kind.as_str() {
        "comp" | "glue" => Transfer::Compress {
            threshold: port("threshold", knob(cx, s, &["threshold", "squeeze"]).unwrap_or(-20.0)),
            ratio: port("ratio", 4.0),
            knee: port("knee", 6.0),
        },
        "limiter" => Transfer::Limit { gain: port("gain", 0.0), ceiling: port("ceiling", -1.0) },
        "clipper" => Transfer::Clip { gain: port("drive", 0.0), ceiling: port("ceiling", 0.0), soft: port("soft", 0.0) },
        "gate" => Transfer::Gate { threshold: port("threshold", -40.0), ratio: port("ratio", 10.0), range: port("range", 60.0) },
        _ => return None,
    })
}

/// The knob that moves the corner of the curve.
fn corner(cx: &Cx, s: &Section) -> Option<usize> {
    let chip = s.source.as_ref()?.chip.as_ref()?;
    ["threshold", "gain", "drive"].iter().find_map(|p| match cx.a.drive(chip, p) {
        Some(Drive::Knob(i)) => Some(i),
        _ => None,
    })
}

pub fn reduction(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect) {
    let area = screen(ui, r);
    let mut out = [0.0; 4];
    let t = telemetry(desk, cx, s.source.as_ref(), &mut out).to_vec();
    let (gr, input, output) = match t[..] {
        [a, b, c, ..] => (a, b.max(-90.0), c.max(-90.0)),
        _ => (0.0, -90.0, -90.0),
    };
    if st.push(&[gr, input, output], HISTORY) && desk.playing() {
        ui.request_redraw();
    }
    let hair = ui.p.hair();
    let curve = transfer(cx, s);
    let side = if curve.is_some() { area.h.min(area.w * 0.46) } else { 0.0 };
    let mut rest = area;
    let square = rest.take_left(side);
    if let Some(c) = curve {
        rest.take_left(8.0);
        let at = |x: f32, y: f32| vec2(square.x + square.w * (x - LOW) / -LOW, square.bottom() - square.h * (y - LOW) / -LOW);
        let grab = corner(cx, s);
        let resp = ui.interact(ui.id("curve"), square, Sense::CLICK | Sense::DRAG_NOW);
        ui.name(&format!("{} curve", s.title), square);
        if let Some(k) = grab {
            if resp.hovered || resp.held {
                ui.set_cursor(Cursor::ResizeX);
            }
            // Pushing the corner right is a higher threshold, or less gain.
            let sign = if cx.a.specs[k].name.contains("thres") { 1.0 } else { -1.0 };
            let edit = Edit { began: resp.drag_started, changed: resp.dragging && resp.drag.x != 0.0, ended: resp.drag_stopped };
            let fine = if ui.mods().shift { 0.2 } else { 1.0 };
            let v = cx.values[k] + sign * resp.drag.x / square.w * -LOW * fine;
            let spec = &cx.a.specs[k];
            cx.turn(desk, k, v.clamp(spec.min, spec.max), edit);
            ui.tooltip(&resp, || Tip::new(&spec.name).value(read(spec, cx.values[k])).text("Drag sideways to move the corner."));
        }
        ui.clip(square.inset(-1.0), 0.0, |ui| {
            ui.p.line(at(LOW, LOW), at(0.0, 0.0), innards_ui::Stroke::new(hair, theme::BONE_FAINT));
            let line: Vec<_> = (0..=60).map(|i| LOW + i as f32).map(|x| at(x, c.out(x).max(LOW - 6.0))).collect();
            ui.p.area(&line, square.bottom(), cx.hue.base.alpha(0.16), cx.hue.base.alpha(0.02));
            ui.p.with_glow(0.5, |p| p.polyline(&line, (1.75, cx.hue.base)));
            if input > LOW {
                let dot = at(input.min(0.0), c.out(input).clamp(LOW, 0.0));
                ui.p.with_glow(1.2, |p| p.circle(dot, 3.0, cx.hue.bright));
            }
        });
        ui.p.vline(square.right() + 4.0, area.y, area.bottom(), hair, theme::EDGE);
    }
    // History: the level in, faintly, and what is taken off from above.
    let history = rect(rest.x, rest.y + 14.0, rest.w, rest.h - 14.0);
    let deepest = st.trace.iter().map(|t| t[0].abs()).fold(6.0f32, f32::max).min(36.0);
    let n = HISTORY as f32;
    let x = |i: usize| history.right() - history.w * (st.trace.len() - 1 - i) as f32 / (n - 1.0);
    if st.trace.len() > 1 {
        let level: Vec<_> = st.trace.iter().enumerate().map(|(i, t)| vec2(x(i), history.bottom() - history.h * ((t[1] - LOW) / -LOW).clamp(0.0, 1.0))).collect();
        ui.p.area(&level, history.bottom(), theme::BONE.alpha(0.10), theme::BONE.alpha(0.03));
        let cut: Vec<_> = st.trace.iter().enumerate().map(|(i, t)| vec2(x(i), history.y + history.h * (t[0].abs() / deepest).min(1.0))).collect();
        ui.p.area(&cut, history.y, cx.hue.base.alpha(0.30), cx.hue.base.alpha(0.10));
        ui.p.with_glow(0.7, |p| p.polyline(&cut, (1.5, cx.hue.base)));
    }
    name(ui, r, &s.title);
    let shown = st.needle(0, gr.abs(), ui.dt()).max(gr.abs());
    let louder = gr < -0.05;
    number(ui, r, &format!("{}{:.1} dB", if louder { "+" } else if shown > 0.05 { "−" } else { "" }, shown));
}

/// Vertical bars with what they are, from telemetry.
pub fn bands(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect) {
    let area = screen(ui, r);
    let mut out = [0.0; 64];
    let t = telemetry(desk, cx, s.source.as_ref(), &mut out).to_vec();
    let area = rect(area.x, area.y + 14.0, area.w, area.h - 14.0);
    let hair = ui.p.hair();
    if chip_kind(s) == "multiband" {
        // Three bands: level below, gain change from the middle.
        for (i, label) in ["low", "mid", "high"].iter().enumerate() {
            let c = area.col(i, 3, 8.0);
            let foot = rect(c.x, c.bottom() - 11.0, c.w, 11.0);
            let c = rect(c.x, c.y, c.w, c.h - 14.0);
            ui.p.fill(c, 2.0, theme::BONE.alpha(0.04));
            let gain = t.get(i).copied().unwrap_or(0.0);
            let level = t.get(i + 3).copied().unwrap_or(-90.0);
            let k = st.needle(i, ((level + 60.0) / 60.0).clamp(0.0, 1.0), ui.dt());
            ui.p.fill(rect(c.x, c.bottom() - c.h * k, c.w, c.h * k), 2.0, cx.hue.base.alpha(0.18));
            let mid = c.center().y;
            ui.p.hline(c.x, c.right(), mid, hair, theme::BONE_FAINT);
            let h = (gain / 24.0).clamp(-1.0, 1.0) * c.h * 0.5;
            let bar = rect(c.x + 3.0, if h > 0.0 { mid - h } else { mid }, c.w - 6.0, h.abs().max(1.0));
            ui.p.with_glow(0.8, |p| p.fill(bar, 1.0, cx.hue.base));
            ui.p.text_in(foot, Align::Center, label, &theme::engraved());
            if c.w > 34.0 {
                let text = format!("{gain:+.0}").replace('-', "−");
                ui.p.text_in(rect(c.x, c.y + 1.0, c.w, 12.0), Align::Center, &text, &theme::number().size(theme::T_TINY));
            }
        }
    } else {
        // Vocoder levels are linear and small; gate gains are 0..1.
        let gains = chip_kind(s) == "spectral.gate";
        let n = t.len().max(24);
        for i in 0..n {
            let c = area.col(i, n, 1.5);
            let v = t.get(i).copied().unwrap_or(0.0);
            let k = if gains { v } else { ((20.0 * v.max(1e-5).log10() + 66.0) / 60.0).clamp(0.0, 1.0) };
            let k = st.needle(i, k, ui.dt());
            ui.p.fill(c, 1.0, theme::BONE.alpha(0.04));
            let bar = rect(c.x, c.bottom() - c.h * k, c.w, c.h * k);
            ui.p.with_glow(0.3 * k, |p| p.fill(bar, 1.0, cx.hue.base.alpha(0.35 + 0.65 * k)));
        }
    }
    name(ui, r, &s.title);
}
