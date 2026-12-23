//! Voices: pitch against the scale, and the mouth that sings.

use innards_dsp::singer::phone::{Manner, Phone};
use innards_song::Key;
use innards_ui::theme;
use innards_ui::{Align, Cursor, Edit, Rect, Sense, Tip, Ui, Vec2, rect, vec2};

use super::super::Cx;
use super::super::anatomy::Section;
use super::{State, chip_kind, knob, name, number, screen, telemetry};
use crate::desk::Desk;
use crate::parts::head::{self, Pose};

const HISTORY: usize = 300;

/// Pitch over the last seconds on rows of notes; those of the scale are lit.
pub fn pitch(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect) {
    let area = screen(ui, r);
    let mut out = [0.0; 8];
    let t = telemetry(desk, cx, s.source.as_ref(), &mut out).to_vec();
    // Row: sung (0 = nothing), target, corrected.
    let row = match (chip_kind(s), &t[..]) {
        ("harmony", [lead, voiced, a, b, c]) if *voiced > 0.5 => [*lead, *a, *b, *c],
        ("autotune", [d, target, fixed, sure, voiced]) if *voiced > 0.5 && *sure > 0.2 => [*d, *target, *fixed, 0.0],
        _ => [0.0; 4],
    };
    if st.push(&row, HISTORY) && desk.playing() {
        ui.request_redraw();
    }
    let view = rect(area.x, area.y + 12.0, area.w, area.h - 12.0);
    // Follow the voice: an octave and a bit around where it sings.
    let heard: Vec<f32> = st.trace.iter().flat_map(|t| t[..4].iter().copied()).filter(|v| *v > 0.0).collect();
    // A slip of the tracker mustn't squeeze the rest.
    let mut heard = heard;
    heard.sort_by(f32::total_cmp);
    let at = |k: f32| heard.get((k * heard.len() as f32) as usize).copied();
    let (lo, hi) = (at(0.05).unwrap_or(56.0), at(0.95).unwrap_or(68.0));
    let mid = (lo + hi) * 0.5;
    let half = ((hi - lo) * 0.5 + 2.0).max(5.0);
    if st.smooth.len() < 2 {
        st.smooth = vec![mid, half];
    }
    for (v, to) in st.smooth.iter_mut().zip([mid, half]) {
        *v += (to - *v) * (1.0 - (-4.0 * ui.dt()).exp());
    }
    let (mid, half) = (st.smooth[0], st.smooth[1]);
    let y = |n: f32| view.y + view.h * (0.5 - (n - mid) / (2.0 * half));
    let row_h = view.h / (2.0 * half);
    let key = knob(cx, s, &["key"]).unwrap_or(desk.p.key.root as f32) as i32;
    let scale = s.params.iter().find(|i| cx.a.specs[**i].name == "scale").and_then(|i| {
        let spec = &cx.a.specs[*i];
        let name = spec.choices.get((cx.values[*i] - spec.min) as usize)?;
        innards_song::SCALES.iter().position(|s| s.0 == name)
    });
    let written = Key { root: key.rem_euclid(12) as u8, scale: scale.unwrap_or(0) as u8 };
    let scale = innards_song::SCALES[scale.unwrap_or(0)].1;
    ui.clip(r.inset(1.0), theme::R_CONTROL, |ui| {
        for n in (mid - half).floor() as i32..=(mid + half).ceil() as i32 {
            let step = (n - key).rem_euclid(12) as u8;
            let row = rect(r.x, y(n as f32) - row_h * 0.5, r.w, row_h);
            if scale.contains(&step) {
                ui.p.fill(row.inset_xy(0.0, 0.5), 0.0, theme::BONE.alpha(if step == 0 { 0.09 } else { 0.045 }));
                // Not where the title stands.
                if (row_h > 9.0 || step == 0) && row.center().y > r.y + 22.0 {
                    let text = written.note_name(n.clamp(0, 127) as u8);
                    ui.p.text_in(rect(r.x + 5.0, row.center().y - 6.0, 30.0, 12.0), Align::Left, &text, &theme::number().size(theme::T_TINY).color(theme::BONE_DIM));
                }
            }
        }
        let lines = if chip_kind(s) == "harmony" { 4 } else { 3 };
        for k in (0..lines).rev() {
            for piece in pieces(st, view, k, &y) {
                match (chip_kind(s), k) {
                    // What was sung, faint; what comes out, bright.
                    (_, 0) => ui.p.polyline(&piece, (1.0, theme::BONE_DIM)),
                    ("autotune", 1) => ui.p.polyline(&piece, (row_h.clamp(2.0, 7.0), cx.hue.base.alpha(0.16))),
                    _ => ui.p.with_glow(0.8, |p| p.polyline(&piece, (1.75, cx.hue.base))),
                }
            }
        }
    });
    name(ui, r, &s.title);
    if row[0] > 0.0 {
        let to = if chip_kind(s) == "autotune" { row[1] } else { row[0] };
        let cents = (row[0] - to) * 100.0;
        let note = written.note_name(to.round().clamp(0.0, 127.0) as u8);
        let text = if cents.abs() < 1.0 { note } else { format!("{note} {cents:+.0}").replace('-', "−") };
        number(ui, r, &text);
    }
}

/// The trace broken where nothing is sung or the note leaps.
fn pieces(st: &State, r: Rect, k: usize, y: &impl Fn(f32) -> f32) -> Vec<Vec<Vec2>> {
    let n = st.trace.len();
    let step = r.w / (HISTORY - 1) as f32;
    let mut out: Vec<Vec<Vec2>> = Vec::new();
    let mut last = 0.0f32;
    for (i, t) in st.trace.iter().enumerate() {
        let v = t[k];
        if v > 0.0 {
            if last <= 0.0 || (v - last).abs() > 3.0 {
                out.push(Vec::new());
            }
            if let Some(p) = out.last_mut() {
                p.push(vec2(r.right() - step * (n - 1 - i) as f32, y(v)));
            }
        }
        last = v;
    }
    out.retain(|p| p.len() > 1);
    out
}

/// The head of a singer whose throat is open to everybody. Dragging in it
/// moves the tongue and the jaw.
fn head(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect) {
    let area = screen(ui, r);
    let mut out = [0.0; 16];
    let t = telemetry(desk, cx, s.source.as_ref(), &mut out).to_vec();
    let mut x = [0.0; 1024];
    if let Some(o) = s.source.as_ref().and_then(|s| s.outs.first()) {
        desk.probe(cx.id, *o, &mut x);
    }
    let level = (super::peak(&x) * 4.0).min(1.0);
    let wide = area.w > area.h * 1.45;
    // Beside its label, not under it.
    let place = if wide { rect(area.x + 38.0, area.y, area.h, area.h) } else { area };

    let mut to = Pose::read(&t, level).unwrap_or_default();
    let find = |name: &str| s.params.iter().copied().find(|i| cx.a.specs[*i].name == name);
    let (tongue, jaw) = (find("tongue"), find("jaw"));
    if level < 0.01 {
        // Nobody sings: show what the knobs do to the mouth at rest.
        to = Pose { tongue: 0.55 + 0.6 * tongue.map_or(0.0, |i| cx.now(i)), jaw: 0.3 + 0.6 * jaw.map_or(0.0, |i| cx.now(i)), ..Pose::default() };
    }
    let resp = ui.interact(ui.id("head"), place, Sense::CLICK | Sense::DRAG_NOW);
    let edit = Edit { began: resp.drag_started, changed: resp.dragging && resp.drag != Vec2::ZERO, ended: resp.drag_stopped };
    if edit.changed || edit.ended {
        let fine = if ui.mods().shift { 0.2 } else { 1.0 };
        let turned = |i: Option<usize>, by: f32| {
            let spec = &cx.a.specs[i?];
            Some((spec.name.clone(), (cx.values[i?] + by * fine).clamp(spec.min, spec.max)))
        };
        let set: Vec<_> = [turned(tongue, resp.drag.x / place.w * 5.0), turned(jaw, resp.drag.y / place.h * 5.0)].into_iter().flatten().collect();
        let (id, key) = (cx.id, crate::desk::id_of(&("head", cx.id)));
        cx.hand.change(desk, "Move the tongue", key, edit, |p| {
            if let Some(d) = p.device_mut(id) {
                d.params.extend(set);
            }
        });
    }
    if resp.hovered || resp.held {
        ui.set_cursor(Cursor::Move);
    }

    if st.smooth.len() < 6 {
        st.smooth = vec![to.jaw, to.tongue, to.lips, to.nose, to.shut, to.level];
    }
    let m = &st.smooth;
    let mut pose = Pose { jaw: m[0], tongue: m[1], lips: m[2], nose: m[3], shut: m[4], level: m[5] };
    pose.follow(to, 1.0 - (-28.0 * ui.dt()).exp());
    st.smooth = vec![pose.jaw, pose.tongue, pose.lips, pose.nose, pose.shut, pose.level];
    let time = ui.time() as f32;
    head::draw(&mut ui.p, place, &pose, cx.hue, time);
    if resp.hovered || resp.held {
        ui.p.with_glow(1.2, |p| p.circle(head::tongue_at(place, &pose), 4.0, cx.hue.bright));
    }
    if wide {
        let view = rect(place.right() + 10.0, area.y + 16.0, area.right() - place.right() - 14.0, area.h - 20.0);
        resonances(ui, &t, level, cx, view);
    }
    name(ui, r, &s.title);
    ui.tooltip(&resp, || Tip::new("Tongue and jaw").text("Drag sideways for the tongue, down to open the mouth. The knobs beside it do the same."));
    let moving = (to.tongue - pose.tongue).abs() + (to.jaw - pose.jaw).abs() > 0.004;
    if desk.playing() || level > 0.001 || moving {
        ui.request_redraw();
    }
}

/// The mouth of whoever sings into the microphone, as far as one can hear it.
fn heard(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect) {
    let area = screen(ui, r);
    let mut out = [0.0; 16];
    let t = telemetry(desk, cx, s.source.as_ref(), &mut out).to_vec();
    let wide = area.w > area.h * 1.45;
    let place = if wide { rect(area.x + 38.0, area.y, area.h, area.h) } else { area };
    let mut to = Pose { tongue: 0.55, jaw: 0.2, ..Pose::default() };
    let mut level = 0.0;
    if let [_, voice, f1, f2, _, breath, shut, ..] = t[..]
        && t.iter().all(|v| v.is_finite())
    {
        level = voice.max(breath).clamp(0.0, 1.0);
        if level > 0.05 {
            to.jaw = ((f1 - 250.0) / 600.0).clamp(0.0, 1.0);
            to.tongue = ((f2 - 700.0) / 1700.0).clamp(0.0, 1.0);
            to.shut = shut.clamp(0.0, 1.0);
        }
    }
    to.level = level;
    let mut pose = match st.smooth[..] {
        [jaw, tongue, lips, nose, shut, level] => Pose { jaw, tongue, lips, nose, shut, level },
        _ => to,
    };
    pose.follow(to, 1.0 - (-28.0 * ui.dt()).exp());
    st.smooth = vec![pose.jaw, pose.tongue, pose.lips, pose.nose, pose.shut, pose.level];
    let time = ui.time() as f32;
    head::draw(&mut ui.p, place, &pose, cx.hue, time);
    if wide && level > 0.05 {
        let view = rect(place.right() + 10.0, area.y + 16.0, area.right() - place.right() - 14.0, area.h - 20.0);
        resonances(ui, &t[2..5], level, cx, view);
    }
    name(ui, r, &s.title);
    if level > 0.001 || desk.playing() {
        ui.request_redraw();
    }
}

/// The resonances of a throat over the overtones that ring in them.
fn resonances(ui: &mut Ui, t: &[f32], level: f32, cx: &Cx, r: Rect) {
    let peaks: Vec<f32> = t.iter().take(5).copied().filter(|f| *f > 50.0 && f.is_finite()).collect();
    if r.w < 40.0 || peaks.is_empty() {
        return;
    }
    let height = |f: f32| peaks.iter().enumerate().map(|(i, p)| 0.95 / (1.0 + ((f / p).log2() * 7.0).powi(2)) / (1.0 + i as f32 * 0.22)).fold(0.03, f32::max);
    let line: Vec<Vec2> = (0..=120)
        .map(|i| i as f32 / 120.0)
        .map(|u| vec2(r.x + r.w * u, r.bottom() - r.h * height(200.0 * 25f32.powf(u))))
        .collect();
    let mut fill = line.clone();
    fill.extend([vec2(r.right(), r.bottom()), vec2(r.x, r.bottom())]);
    ui.p.polygon(&fill, cx.hue.base.alpha(0.08 + 0.16 * level));
    ui.p.with_glow(0.25 + 0.6 * level, |p| p.polyline(&line, (1.25, cx.hue.base)));
    for f in peaks.iter().take(3) {
        let x = r.x + r.w * ((f / 200.0).ln() / 25f32.ln()).clamp(0.0, 1.0);
        ui.p.line(vec2(x, r.bottom()), vec2(x, r.bottom() - r.h * height(*f)), innards_ui::Stroke::new(1.0, cx.hue.base.alpha(0.35)));
    }
}

/// A mouth from the front: jaw from the first formant, lips from the second.
pub fn mouth(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect) {
    if chip_kind(s) == "throat" {
        return head(ui, desk, cx, s, st, r);
    }
    if chip_kind(s) == "mimic" {
        return heard(ui, desk, cx, s, st, r);
    }
    let area = screen(ui, r);
    let mut out = [0.0; 16];
    let t = telemetry(desk, cx, s.source.as_ref(), &mut out).to_vec();
    let mut level = 0.0;
    let (mut open, mut wide, mut teeth, mut air) = (0.12, 0.5, false, 0.0);
    let mut label = String::new();
    if chip_kind(s) == "singer" && t.len() > 10 {
        let phone = Phone::from_index(t[0].max(0.0) as usize);
        if t[10] > 0.5 {
            level = t[7].clamp(0.0, 1.0).max(0.3);
            open = ((t[2] - 250.0) / 600.0).clamp(0.05, 1.0);
            wide = ((t[3] - 700.0) / 1700.0).clamp(0.0, 1.0);
            air = (t[8] + t[9]).clamp(0.0, 1.0);
            label = phone.name().to_lowercase();
            match phone.manner() {
                Manner::Fricative | Manner::Affricate => (open, teeth) = (0.15, true),
                Manner::Nasal | Manner::Stop => open = 0.02,
                _ => {}
            }
        }
        if t[10] > 0.5 || desk.playing() {
            ui.request_redraw();
        }
    } else if let Some(o) = s.source.as_ref().and_then(|s| s.outs.first()) {
        // No singer inside: open with the sound.
        let mut x = [0.0; 1024];
        desk.probe(cx.id, *o, &mut x);
        level = (super::peak(&x) * 1.6).clamp(0.0, 1.0);
        open = 0.05 + 0.8 * level;
        let throat = knob(cx, s, &["throat", "formant"]).unwrap_or(0.0);
        wide = (0.5 + throat / 24.0).clamp(0.1, 0.95);
        if desk.playing() {
            ui.request_redraw();
        }
    }
    let k = 1.0 - (-18.0 * ui.dt()).exp();
    if st.smooth.len() < 3 {
        st.smooth = vec![open, wide, level];
    }
    for (v, to) in st.smooth.iter_mut().zip([open, wide, level]) {
        *v += (to - *v) * k;
    }
    let (open, wide, level) = (st.smooth[0], st.smooth[1], st.smooth[2]);
    let c = vec2(area.center().x, area.center().y + 5.0);
    let size = (area.h * 0.5).min(area.w * 0.26);
    let (w, h) = (size * (0.75 + 0.65 * wide), size * (0.04 + 0.62 * open));
    let lip = size * 0.2;
    let outline = |w: f32, up: f32, down: f32| -> Vec<Vec2> {
        let side = |sign: f32, h: f32, bow: f32| {
            (0..=24).map(move |i| {
                let u = i as f32 / 12.0 - 1.0;
                let cupid = bow * (-(u * 5.0).powi(2)).exp();
                vec2(c.x + sign * u * w, c.y - sign * (h * (1.0 - u * u).max(0.0).powf(0.7) - cupid))
            })
        };
        side(1.0, up, lip * 0.35).chain(side(-1.0, down, 0.0)).collect()
    };
    let glow = 0.25 + level;
    // Seen through, like everything here: outlines, and light inside them.
    let outer = outline(w + lip, h + lip * 1.1, h + lip * 1.35);
    ui.p.polygon(&outer, cx.hue.base.alpha(0.08 + 0.14 * level));
    let mut rim = outer;
    rim.extend(rim.first().copied());
    ui.p.with_glow(glow * 0.5, |p| p.polyline(&rim, (1.25, cx.hue.base.alpha(0.8))));
    let inner = outline(w, h, h);
    ui.p.polygon(&inner, theme::FILM);
    if teeth {
        ui.p.line(vec2(c.x - w * 0.6, c.y), vec2(c.x + w * 0.6, c.y), innards_ui::Stroke::new(1.0, theme::BONE));
    }
    let mut edge = inner;
    edge.extend(edge.first().copied());
    ui.p.with_glow(glow, |p| p.polyline(&edge, (1.25, cx.hue.bright)));
    // Breath and hiss leave the mouth as fine lines.
    for i in 0..5 {
        let y = c.y + (i as f32 - 2.0) * size * 0.16;
        let x = c.x + w + lip + 8.0 + (i % 2) as f32 * 4.0;
        ui.p.line(vec2(x, y), vec2(x + 16.0 * air, y), innards_ui::Stroke::new(1.0, theme::BONE.alpha(air)));
    }
    name(ui, r, &s.title);
    if !label.is_empty() {
        let line = rect(r.x + 8.0, r.bottom() - 20.0, r.w - 16.0, 14.0);
        ui.p.text_in(line, Align::Left, &label, &theme::strong());
    }
}
