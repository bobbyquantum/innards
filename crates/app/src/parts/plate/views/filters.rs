//! Pictures over frequency: filter responses, equaliser, spectra.

use innards_dsp::filter::{EQ_CURVE_POINTS, eq_curve_hz};
use innards_engine::{NodeKind, ParamSpec, Prim, Port, Unit as Quantity, level_key, node_key, patch_at};
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::{SpectrumView, Unit, spectrum, value_flag};
use innards_ui::{Cursor, Edit, Rect, Sense, Tip, Ui, Vec2, vec2};

use super::super::anatomy::{Chip, Drive, Section, Source};
use super::super::controls::read;
use super::super::curves::{Pass, Shape, response};
use super::super::Cx;
use super::{State, chip_kind, name, number, peak, screen, telemetry};
use crate::desk::Desk;
use crate::parts::ear::Analyzer;

const N: usize = 2048;

/// Listen to up to two signals and turn them into a spectrum.
fn hear(ui: &Ui, desk: &mut Desk, cx: &Cx, signals: &[(u64, usize)], a: &mut Option<Analyzer>) -> bool {
    let mut l = [0.0; N];
    let mut r = [0.0; N];
    let Some(first) = signals.first() else { return false };
    if !desk.probe(cx.id, *first, &mut l) {
        return false;
    }
    match signals.get(1) {
        Some(s) if desk.probe(cx.id, *s, &mut r) => {}
        _ => r = l,
    }
    let quiet = peak(&l) < 1e-5 && peak(&r) < 1e-5;
    let a = a.get_or_insert_with(Analyzer::default);
    if quiet && a.db.iter().all(|d| *d < -100.0) {
        return false;
    }
    a.feed(&l, &r, ui.dt());
    true
}

/// The outputs that carry sound, not control values.
fn sound(s: &Source) -> &[(u64, usize)] {
    &s.outs[..s.outs.len().min(2)]
}

fn draw(ui: &mut Ui, r: Rect, a: &Option<Analyzer>, nyquist: f32, view: &SpectrumView, hue: Hue, strength: f32) {
    if let Some(a) = a {
        ui.p.with_opacity(strength, |p| spectrum(p, r, &a.db, nyquist, view, hue));
    }
}

/// What the filter behind a section is right now.
fn shape(cx: &Cx, s: &Section) -> Shape {
    let pass_of = |t: &str| {
        let has = |w: &str| t.contains(w);
        match () {
            _ if has("band") => Some(Pass::Band),
            _ if has("high") || has("hp") => Some(Pass::High),
            _ if has("notch") => Some(Pass::Notch),
            _ if has("low") || has("lp") => Some(Pass::Low),
            _ => None,
        }
    };
    let names = || cx.a.specs.iter().filter(|s| !s.choices.is_empty()).filter_map(|s| cx.choice(&s.name));
    // A choice on the plate says it, or the output that is used.
    let used = || s.source.as_ref().and_then(|s| cx.a.output(s));
    let pass = names().find_map(pass_of).or_else(|| pass_of(&used()?)).unwrap_or(Pass::Low);
    match names().find(|c| ["comb", "vowel", "clean"].contains(c)) {
        Some("comb") => return Shape::Comb,
        Some("vowel") => return Shape::Vowel,
        Some("clean") => return Shape::Clean(pass),
        _ => {}
    }
    match chip_kind(s) {
        "svf" => Shape::Clean(pass),
        "comb" => Shape::Comb,
        "formant" => Shape::Vowel,
        _ => Shape::Ladder(pass),
    }
}

const CUTOFF: [&str; 3] = ["cutoff", "freq", "hz"];
const RESONANCE: [&str; 2] = ["resonance", "res"];

/// An input as it arrives at the chip, with all modulation; of several voices
/// it is the one that sounds.
fn moving(desk: &mut Desk, cx: &Cx, chip: Option<&Chip>, ports: &[&str]) -> Option<f32> {
    let drive = ports.iter().find_map(|p| cx.a.drive(chip?, p))?;
    let Drive::Moving(signal) = drive else { return None };
    let mut x = [0.0; 8];
    desk.probe(cx.id, signal, &mut x).then_some(x[7]).filter(|v| v.is_finite())
}

/// One of the two things that make the picture of a filter.
struct Say {
    /// The knob to turn it with.
    knob: Option<usize>,
    /// Where the knobs put it.
    steady: f32,
    /// The knob shows it itself.
    own: bool,
}

/// Mostly a knob is the cutoff itself. Pedals and the like only have a say
/// in it: then its value is worked out as the patch does.
fn say(cx: &Cx, s: &Section, chip: Option<&Chip>, names: &[&str], ports: &[&str], is: fn(&ParamSpec) -> bool) -> Option<Say> {
    let named = |i: &&usize| names.iter().any(|n| cx.a.specs[**i].name.contains(n)) && is(&cx.a.specs[**i]);
    if let Some(i) = s.params.iter().find(named) {
        return Some(Say { knob: Some(*i), steady: cx.values[*i], own: true });
    }
    let chip = chip?;
    let port = ports.iter().find(|p| cx.a.drive(chip, p).is_some())?;
    let steady = cx.a.at_rest(chip, port, &|i| cx.values[i])?;
    Some(Say { knob: cx.a.behind(chip, port, &s.params).first().copied(), steady, own: false })
}

pub fn filter(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect) {
    let area = screen(ui, r);
    let chip = s.source.as_ref().and_then(|s| s.chip.as_ref());
    let is_hz = |s: &ParamSpec| s.unit == Quantity::Hz;
    let Some(cut) = say(cx, s, chip, &["cutoff", "freq", "tone", "darkness"], &CUTOFF, is_hz) else {
        return name(ui, r, &s.title);
    };
    let res = say(cx, s, chip, &["resonance", "emphasis"], &RESONANCE, |_| true);
    let view = SpectrumView { min_db: -36.0, max_db: 24.0, db_per_octave: 0.0, ..Default::default() };
    let shape = shape(cx, s);
    let heard = s.source.as_ref().map(|s| sound(s)[..1].to_vec()).unwrap_or_default();
    hear(ui, desk, cx, &heard, &mut st.after);
    let nyquist = desk.studio.sample_rate() / 2.0;
    let sound_view = SpectrumView { min_db: -84.0, max_db: 0.0, ..view };
    ui.p.with_clip(r.inset(1.0), theme::R_CONTROL, |p| {
        let hair = p.hair();
        for hz in [100.0, 1000.0, 10_000.0] {
            p.vline(view.x(area, hz), r.y, r.bottom(), hair, theme::EDGE.alpha(0.8));
        }
        p.hline(r.x, r.right(), view.y(area, 0.0), hair, theme::EDGE);
    });
    ui.clip(r.inset(1.0), theme::R_CONTROL, |ui| draw(ui, area, &st.after, nyquist, &SpectrumView { db_per_octave: 3.0, ..sound_view }, cx.hue, 0.5));

    // Grab anywhere: sideways is cutoff, up is resonance.
    let resp = ui.interact(ui.id("filter"), r, Sense::CLICK | Sense::DRAG_NOW);
    ui.name(&s.title, r);
    if resp.hovered || resp.held {
        ui.set_cursor(Cursor::Move);
    }
    let fine = if ui.mods().shift { 0.2 } else { 1.0 };
    let edit = Edit { began: resp.drag_started, changed: resp.dragging && resp.drag != Vec2::ZERO, ended: resp.drag_stopped };
    if edit.changed || edit.ended {
        let turned = |knob: Option<usize>, by: f32| {
            let i = knob?;
            let (spec, v) = (&cx.a.specs[i], cx.values[i]);
            let to = match spec.unit {
                // The picture is as wide as three decades.
                Quantity::Hz => (v * (by * 1000f32.log2()).exp2()).clamp(spec.min, spec.max),
                _ => spec.from_unit(spec.to_unit(v) + by),
            };
            Some((spec.name.clone(), to))
        };
        let set = [turned(cut.knob, resp.drag.x / area.w * fine), turned(res.as_ref().and_then(|r| r.knob), -resp.drag.y / area.h * fine)];
        let id = cx.id;
        let key = crate::desk::id_of(&("filter", cx.id, &s.title));
        cx.hand.change(desk, "Move filter", key, edit, |p| {
            if let Some(d) = p.device_mut(id) {
                d.params.extend(set.into_iter().flatten());
            }
        });
    }
    let steady = cut.steady.clamp(view.low_hz, view.high_hz);
    let live = moving(desk, cx, chip, &CUTOFF).filter(|v| *v > 1.0);
    let resonance = res.map_or(0.0, |r| r.knob.filter(|_| r.own).map_or(r.steady, |i| cx.a.specs[i].to_unit(r.steady)));
    let hz = |v: f32| cut.knob.filter(|_| cut.own).map_or_else(|| Unit::Hz.format(v), |i| read(&cx.a.specs[i], v));
    let line = |cutoff: f32| -> Vec<Vec2> {
        let n = (area.w * 0.8) as usize + 2;
        (0..n)
            .map(|i| {
                let x = area.x + area.w * i as f32 / (n - 1) as f32;
                let db = response(shape, cutoff, resonance, view.hz(area, x));
                vec2(x, view.y(area, db).clamp(area.y, r.bottom() + 4.0))
            })
            .collect()
    };
    ui.clip(r.inset(1.0), theme::R_CONTROL, |ui| {
        let moved = live.filter(|l| (l / steady).log2().abs() > 0.02);
        if let Some(l) = moved {
            ui.p.polyline(&line(steady), (1.0, cx.hue.dim));
            let curve = line(l);
            ui.p.area(&curve, r.bottom(), cx.hue.base.alpha(0.22), cx.hue.base.alpha(0.02));
            ui.p.with_glow(0.9, |p| p.polyline(&curve, (1.75, cx.hue.base)));
        } else {
            let curve = line(steady);
            ui.p.area(&curve, r.bottom(), cx.hue.base.alpha(0.22), cx.hue.base.alpha(0.02));
            ui.p.with_glow(0.6, |p| p.polyline(&curve, (1.75, cx.hue.base)));
        }
        let at = vec2(view.x(area, steady), view.y(area, response(shape, steady, resonance, steady)).clamp(area.y + 3.0, area.bottom() - 3.0));
        handle(ui, at, resp.hovered || resp.held, cx.hue);
        if resp.held {
            value_flag(ui, at - vec2(0.0, 8.0), &hz(steady));
        }
    });
    name(ui, r, &s.title);
    number(ui, r, &hz(live.unwrap_or(steady)));
    ui.tooltip(&resp, || Tip::new("Filter").text("Drag sideways for the cutoff, up for the resonance."));
}

fn handle(ui: &mut Ui, at: Vec2, lit: bool, hue: Hue) {
    ui.p.circle(at, 5.5, theme::FILM);
    ui.p.with_glow(if lit { 1.2 } else { 0.5 }, |p| p.disc(at, if lit { 4.5 } else { 3.5 }, hue.ink, 1.5, hue.bright));
}

/// One thing to grab on the equaliser.
struct Band {
    label: &'static str,
    freq: Option<Drive>,
    gain: Option<Drive>,
    q: Option<Drive>,
    cut: bool,
}

const BANDS: [(&str, &str, &str, &str); 8] = [
    ("Low cut", "low cut", "", ""),
    ("Lows", "low freq", "low gain", ""),
    ("Bell 1", "freq 1", "gain 1", "q 1"),
    ("Bell 2", "freq 2", "gain 2", "q 2"),
    ("Bell 3", "freq 3", "gain 3", "q 3"),
    ("Bell 4", "freq 4", "gain 4", "q 4"),
    ("Highs", "high freq", "high gain", ""),
    ("High cut", "high cut", "", ""),
];

pub fn eq(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect) {
    let area = screen(ui, r);
    let view = SpectrumView { min_db: -18.0, max_db: 18.0, db_per_octave: 0.0, ..Default::default() };
    let nyquist = desk.studio.sample_rate() / 2.0;
    if let Some(src) = &s.source {
        hear(ui, desk, cx, sound(src), &mut st.after);
    }
    ui.clip(r.inset(1.0), theme::R_CONTROL, |ui| {
        let grid = SpectrumView { min_db: -18.0, max_db: 18.0, ..view };
        let hair = ui.p.hair();
        for hz in [100.0, 1000.0, 10_000.0] {
            let x = grid.x(area, hz);
            ui.p.vline(x, r.y, r.bottom(), hair, theme::EDGE.alpha(0.9));
        }
        for db in [-12.0, -6.0, 6.0, 12.0] {
            ui.p.hline(r.x, r.right(), grid.y(area, db), hair, theme::EDGE.alpha(0.5));
        }
        ui.p.hline(r.x, r.right(), grid.y(area, 0.0), hair, theme::BONE_FAINT);
        draw(ui, rect_of(area, r), &st.after, nyquist, &SpectrumView::default(), theme::NEUTRAL, 0.55);
    });
    let mut out = [0.0; EQ_CURVE_POINTS];
    let curve = telemetry(desk, cx, s.source.as_ref(), &mut out).to_vec();
    if curve.len() > 2 {
        let points: Vec<Vec2> = smooth(&curve, 4)
            .iter()
            .enumerate()
            .map(|(i, db)| {
                let t = i as f32 / (4 * (curve.len() - 1)) as f32;
                let hz = eq_curve_hz(0) * (eq_curve_hz(EQ_CURVE_POINTS - 1) / eq_curve_hz(0)).powf(t);
                vec2(view.x(area, hz), view.y(area, *db).clamp(r.y - 4.0, r.bottom() + 4.0))
            })
            .collect();
        ui.clip(r.inset(1.0), theme::R_CONTROL, |ui| {
            // The light goes on to the edges.
            let ends = |x: f32, p: Option<&Vec2>| p.map(|p| vec2(x, p.y));
            let lit: Vec<Vec2> =
                ends(r.x, points.first()).into_iter().chain(points.iter().copied()).chain(ends(r.right(), points.last())).collect();
            ui.p.area(&lit, view.y(area, 0.0), cx.hue.base.alpha(0.22), cx.hue.base.alpha(0.06));
            ui.p.with_glow(0.7, |p| p.polyline(&points, (1.75, cx.hue.base)));
        });
    }
    view.numbers(&mut ui.p, Rect { h: r.h, y: r.y, ..area });
    name(ui, r, &s.title);
    bands(ui, desk, cx, s, st, r, area, &view, &curve);
}

fn rect_of(area: Rect, r: Rect) -> Rect {
    Rect { y: area.y + area.h * 0.1, h: r.bottom() - area.y - area.h * 0.1, ..area }
}

/// Catmull-Rom, `k` points per step.
fn smooth(v: &[f32], k: usize) -> Vec<f32> {
    let at = |i: isize| v[i.clamp(0, v.len() as isize - 1) as usize];
    let mut out = Vec::with_capacity(k * v.len());
    for i in 0..v.len() as isize - 1 {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        for j in 0..k {
            let t = j as f32 / k as f32;
            out.push(b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a))));
        }
    }
    out.extend(v.last());
    out
}

#[allow(clippy::too_many_arguments)]
fn bands(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect, area: Rect, view: &SpectrumView, curve: &[f32]) {
    let Some(chip) = s.source.as_ref().and_then(|s| s.chip.as_ref()) else { return };
    let all: Vec<Band> = BANDS
        .iter()
        .map(|(label, f, g, q)| {
            let drive = |p: &str| if p.is_empty() { None } else { cx.a.drive(chip, p) };
            Band { label, freq: drive(f), gain: drive(g), q: drive(q), cut: g.is_empty() }
        })
        .collect();
    let value = |d: &Option<Drive>, desk: &mut Desk| match d {
        Some(Drive::Knob(i)) => cx.values[*i],
        Some(Drive::Fixed(v)) => *v,
        Some(Drive::Moving(s)) => {
            let mut x = [0.0; 4];
            desk.probe(cx.id, *s, &mut x);
            x[3]
        }
        None => 0.0,
    };
    // Every band with a knob, however indirect, gets a handle.
    let places: Vec<Option<Vec2>> = all
        .iter()
        .map(|b| {
            let loose = [&b.freq, &b.gain].iter().any(|d| matches!(d, Some(Drive::Knob(_) | Drive::Moving(_))));
            let hz = value(&b.freq, desk).clamp(view.low_hz, view.high_hz);
            let y = match b.cut {
                false => view.y(area, value(&b.gain, desk).clamp(-18.0, 18.0)),
                // Cuts sit on the curve's knee.
                true => {
                    let t = (hz / 20.0).ln() / 1000f32.ln() * (curve.len().max(1) - 1) as f32;
                    let db = curve.get(t.round() as usize).copied().unwrap_or(0.0);
                    view.y(area, db.clamp(-12.0, 12.0))
                }
            };
            loose.then(|| vec2(view.x(area, hz), y))
        })
        .collect();
    let resp = ui.interact(ui.id("eq"), r, Sense::CLICK | Sense::DRAG_NOW | Sense::NUDGE);
    ui.name(&s.title, r);
    if (!resp.held && !resp.released) || resp.pressed {
        let near = places.iter().enumerate().filter_map(|(i, p)| Some((i, p.as_ref()?.distance(resp.pointer))));
        st.grab = near.min_by(|a, b| a.1.total_cmp(&b.1)).filter(|(_, d)| *d < 16.0).map(|n| n.0);
    }
    let grab = st.grab.filter(|_| resp.hovered || resp.held);
    if let Some(i) = grab {
        let b = &all[i];
        let mut set: Vec<(usize, f32)> = Vec::new();
        let mut edit = Edit { began: resp.drag_started, changed: false, ended: resp.drag_stopped };
        let fine = if ui.mods().shift { 0.2 } else { 1.0 };
        let mut push = |k: usize, v: f32| set.push((k, v.clamp(cx.a.specs[k].min, cx.a.specs[k].max)));
        if resp.dragging && resp.drag != Vec2::ZERO {
            if let Some(Drive::Knob(k)) = b.freq {
                push(k, cx.values[k] * (resp.drag.x / area.w * 1000f32.log2() * fine).exp2());
            }
            if let Some(Drive::Knob(k)) = b.gain {
                push(k, cx.values[k] - resp.drag.y / area.h * 36.0 * fine);
            }
        }
        if let Some(Drive::Knob(k)) = b.q {
            let turn = ui.scroll_on(resp.id).y;
            if turn != 0.0 {
                push(k, cx.values[k] * (turn * 0.01).exp2());
            }
        }
        if resp.double_clicked {
            edit = Edit::ONCE;
            for d in [&b.gain, if b.cut { &b.freq } else { &None }].into_iter().flatten() {
                if let Drive::Knob(k) = d {
                    push(*k, cx.a.specs[*k].default);
                }
            }
        }
        edit.changed = !set.is_empty();
        let free = [&b.freq, &b.gain].map(|d| matches!(d, Some(Drive::Knob(_))));
        ui.set_cursor(match free {
            [true, true] => Cursor::Move,
            [true, false] => Cursor::ResizeX,
            [false, true] => Cursor::ResizeY,
            _ => Cursor::Default,
        });
        if edit.changed || edit.ended {
            let names: Vec<(String, f32)> = set.iter().map(|(k, v)| (cx.a.specs[*k].name.clone(), *v)).collect();
            let id = cx.id;
            cx.hand.change(desk, &format!("Move {}", b.label.to_lowercase()), crate::desk::id_of(&("eq", id, i)), edit, |p| {
                if let Some(d) = p.device_mut(id) {
                    d.params.extend(names);
                }
            });
        }
        if let Some(at) = places[i]
            && resp.held
        {
            let texts: Vec<String> = [&b.freq, &b.gain, &b.q]
                .into_iter()
                .filter_map(|d| match d {
                    Some(Drive::Knob(k)) => Some(read(&cx.a.specs[*k], cx.values[*k])),
                    _ => None,
                })
                .collect();
            value_flag(ui, at - vec2(0.0, 8.0), &texts.join("  "));
        }
        let text = if b.q.is_some() { "Drag it; scroll for its width; double-click to flatten." } else { "Drag it; double-click to let go." };
        ui.tooltip(&resp, || Tip::new(b.label).text(text));
    }
    for (i, p) in places.iter().enumerate() {
        if let Some(p) = p {
            handle(ui, *p, grab == Some(i), cx.hue);
        }
    }
}

/// Before (faint) and after (bright).
pub fn spectra(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect) {
    let area = screen(ui, r);
    let view = SpectrumView::default();
    let nyquist = desk.studio.sample_rate() / 2.0;
    let inputs = arriving(cx, s);
    let was = hear(ui, desk, cx, &inputs, &mut st.before);
    let is = s.source.as_ref().is_some_and(|src| hear(ui, desk, cx, sound(src), &mut st.after));
    ui.clip(r.inset(1.0), theme::R_CONTROL, |ui| {
        view.grid(&mut ui.p, area);
        if was {
            draw(ui, area, &st.before, nyquist, &view, theme::NEUTRAL, 0.4);
        }
        if is {
            draw(ui, area, &st.after, nyquist, &view, cx.hue, 1.0);
        }
        view.numbers(&mut ui.p, area);
    });
    name(ui, r, &s.title);
}

/// What goes into the section's chip or box: the first two inputs.
pub fn arriving(cx: &Cx, s: &Section) -> Vec<(u64, usize)> {
    let Some(src) = &s.source else { return Vec::new() };
    let Some(p) = patch_at(&cx.a.patch, &src.path) else { return Vec::new() };
    let level = level_key(&src.path);
    (0..2)
        .filter_map(|port| p.edge_into(Port { node: src.node, port }))
        .filter(|e| !matches!(p.node(e.from.node).map(|n| &n.kind), Some(NodeKind::Prim(Prim::Param(_) | Prim::Const(_)))))
        .map(|e| (node_key(level, e.from.node), e.from.port))
        .collect()
}

/// Notches of a phaser: gain over frequency for a chain of allpasses.
pub fn swirl(hz: f32, centre: f32, stages: f32) -> f32 {
    let turn = 2.0 * stages * (hz / centre.max(1.0)).atan();
    20.0 * (0.5 * turn).cos().abs().max(0.02).log10()
}

/// Same scale as the filter picture, for others that draw responses.
pub fn over_frequency(area: Rect, view: &SpectrumView, bottom: f32, f: impl Fn(f32) -> f32) -> Vec<Vec2> {
    let n = area.w as usize + 2;
    let at = |i: usize| {
        let x = area.x + area.w * i as f32 / (n - 1) as f32;
        vec2(x, view.y(area, f(view.hz(area, x))).clamp(area.y, bottom))
    };
    (0..n).map(at).collect()
}
