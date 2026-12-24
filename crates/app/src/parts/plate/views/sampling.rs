//! Recorded sound: waveforms with playheads, pads, grains and steps.

use std::collections::BTreeMap;

use innards_dsp::kernel::{Config, Zone};
use innards_engine::{Event, NodeKind, Prim, patch_at, patch_at_mut};
use innards_song::{Project, note_name};
use innards_ui::theme;
use innards_ui::widgets::{StepBars, step_numbers};
use innards_ui::{Align, Cursor, Icon, Rect, Response, Sense, Tip, Ui, rect};

use super::super::Cx;
use super::super::anatomy::{Section, Source};
use super::{State, chip_kind, knob, name, number, screen, telemetry};
use crate::desk::{Desk, id_of};
use crate::parts::drums::{self, Sound};
use crate::parts::payload::SamplePayload;
use crate::parts::pick::Wish;
use crate::parts::zones::{self, At, Sampler, Seat};

/// Settings of the section's chip.
fn config<'a>(cx: &'a Cx, s: Option<&Source>) -> Option<&'a Config> {
    let c = s?.chip.as_ref()?;
    match &patch_at(&cx.a.patch, &c.path)?.node(c.node)?.kind {
        NodeKind::Prim(Prim::Kernel(k)) => Some(&k.config),
        _ => None,
    }
}

fn sampler(cx: &Cx, s: &Section) -> Option<Sampler> {
    let c = s.source.as_ref()?.chip.as_ref()?;
    Some(Sampler { device: cx.id, path: c.path.clone(), node: c.node })
}

/// Another sound can be dropped on `r`: from the browser or as a file.
fn takes_sounds(ui: &mut Ui, desk: &mut Desk, to: &Seat, r: Rect) {
    let target = ui.drop_target::<SamplePayload>("drop", r);
    let files = ui.files_hovering() && ui.pointer().is_some_and(|p| r.contains(p));
    if target.over.is_some() || files {
        ui.p.stroke(r, theme::R_CONTROL, 1.5, theme::DYE);
    }
    if let Some(sound) = target.dropped.and_then(|p| zones::known(desk, &p.0)) {
        zones::put(desk, to, &[sound]);
    }
    let files = ui.files_dropped_on(r, zones::may_be_sound);
    if !files.is_empty() {
        zones::put_files(desk, to, &files);
    }
}

/// What can be done with the sound of a place, on right-click.
fn sound_menu(ui: &mut Ui, desk: &mut Desk, resp: &Response, to: &Seat, r: Rect) {
    let mut pick = false;
    ui.context_menu(resp, |m| {
        pick = m.item_with(Icon::Waveform, "Replace sound…", "");
        if m.item_with(Icon::Folder, "Sound from a file…", "") {
            desk.wants_file = Some(to.clone());
        }
    });
    if pick {
        desk.pick = Some(Wish { to: to.clone(), near: ui.p.to_window().apply_rect(r) });
    }
}

fn sample_name(c: &Config) -> Option<&str> {
    c.sample.as_deref().or_else(|| c.zones.first().map(|z| z.sample.as_str())).filter(|n| !n.is_empty())
}

fn waveform<'a>(p: &Project, st: &'a mut State, name: &str, w: f32) -> &'a [[f32; 2]] {
    let columns = (w * 1.5) as u32;
    // Nothing yet: the sound may still be on its way.
    if !st.peaks.as_ref().is_some_and(|(n, c, p)| n == name && *c == columns && !p.is_empty()) {
        let peaks = p.samples.get(name).map_or(Vec::new(), |s| {
            s.overview(0, s.len(), columns as usize).into_iter().map(|(a, b)| [a, b]).collect()
        });
        st.peaks = Some((name.to_string(), columns, peaks));
    }
    st.peaks.as_ref().map_or(&[], |p| &p.2)
}

pub fn sample(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect) {
    let area = screen(ui, r);
    let resp = ui.interact(ui.id("sample"), r, Sense::CLICK);
    ui.name(&s.title, r);
    let view = rect(area.x, area.y + 12.0, area.w, area.h - 12.0);
    let mut out = [0.0; 96];
    let t = telemetry(desk, cx, s.source.as_ref(), &mut out);
    // Others play one recording; a slicer tells which slice.
    let zoned = chip_kind(s) == "sampler";
    let file = config(cx, s.source.as_ref()).and_then(|c| {
        // Of an instrument with many recordings, the loudest one playing.
        let loud = t.chunks_exact(3).filter(|z| z[2] > 1e-3).max_by(|a, b| a[2].total_cmp(&b[2]));
        st.key = loud.map(|z| z[0] as u8).or(st.key).filter(|_| zoned);
        let sounding = st.key.and_then(|z| c.zones.get(z as usize)).map(|z| z.sample.as_str());
        sounding.or_else(|| sample_name(c)).map(str::to_string)
    });
    // Of several, the one that was heard last and is shown.
    let zones = config(cx, s.source.as_ref()).map_or(0, |c| c.zones.len());
    let at = st.key.map(|z| z as usize).filter(|z| *z < zones).map_or(At::Whole, At::Zone);
    let Some(file) = file else {
        swaps(ui, desk, cx, s, at, &resp, r);
        let line = rect(r.x, r.y, r.w, r.h);
        ui.p.text_in(line, Align::Center, "Drop a sound here", &theme::small());
        name(ui, r, &s.title);
        return;
    };
    let hair = ui.p.hair();
    ui.p.hline(view.x, view.right(), view.center().y, hair, theme::EDGE);
    let peaks = waveform(&desk.p, st, &file, view.w).to_vec();
    ui.p.wave(view, &peaks, cx.hue.base.alpha(0.35), cx.hue.base.alpha(0.9));
    if peaks.is_empty() {
        let text = if desk.supply.making(&file) { "Making the sound…" } else { "This sound is missing. Drop another one here." };
        ui.p.text_in(view, Align::Center, text, &theme::small());
    }
    let start = knob(cx, s, &["start"]).unwrap_or(0.0).clamp(0.0, 1.0);
    if start > 0.0 {
        ui.p.fill(rect(view.x, view.y, view.w * start, view.h), 0.0, theme::FILM.alpha(0.7));
        ui.p.vline(view.x + view.w * start, view.y, view.bottom(), 1.0, theme::BONE_DIM);
    }
    if let Some(sm) = desk.p.samples.get(&file).filter(|_| chip_kind(s) == "slicer") {
        let len = sm.len().max(1) as f32;
        for at in &sm.slices {
            ui.p.vline(view.x + view.w * *at as f32 / len, view.y, view.bottom(), hair, theme::BONE_DIM);
        }
    }
    let heads: Vec<(f32, f32)> = match chip_kind(s) {
        "tapedeck" => t.first().map(|p| (*p, 1.0)).into_iter().collect(),
        "granular" => t.first().map(|p| (*p, 1.0)).into_iter().collect(),
        _ => t.chunks_exact(3).filter(|z| st.key.is_none_or(|k| k as f32 == z[0])).map(|z| (z[1], z[2])).collect(),
    };
    for (at, level) in heads.into_iter().filter(|h| h.1 > 1e-4) {
        let x = view.x + view.w * at.clamp(0.0, 1.0);
        ui.p.with_glow(1.0, |p| p.vline(x, view.y, view.bottom(), 1.25, theme::BONE.alpha(0.4 + 0.6 * level.min(1.0))));
    }
    name(ui, r, &s.title);
    let short = &crate::parts::sample_name(&file);
    if ui.p.text_width(short, &theme::number()) < r.w * 0.55 {
        number(ui, r, short);
    }
    ui.tooltip(&resp, || {
        let text = if zones > 1 { "One of the sounds in here. Drop another on it, or right-click." } else { "Drop another sound here to swap it, or right-click." };
        Tip::new(short.to_string()).text(text)
    });
    swaps(ui, desk, cx, s, at, &resp, r);
}

fn swaps(ui: &mut Ui, desk: &mut Desk, cx: &Cx, s: &Section, at: At, resp: &Response, r: Rect) {
    let Some(to) = sampler(cx, s).map(|s| s.at(at)) else { return };
    takes_sounds(ui, desk, &to, r);
    sound_menu(ui, desk, resp, &to, r);
}

/// The key of every pad and what it is called, from the lowest up.
fn pad_names(zones: &[Zone], kit: bool) -> Vec<(u8, String)> {
    let mut layers: BTreeMap<u8, Vec<&Zone>> = BTreeMap::new();
    for z in zones {
        layers.entry(z.lo).or_default().push(z);
    }
    let name = |key: u8, z: &Zone| match kit {
        true => drums::called(key, &z.sample),
        false => crate::parts::sample_name(&z.sample).trim_end_matches(".wav").to_string(),
    };
    let named = |(key, l): (u8, Vec<&Zone>)| Some(Sound { key, name: name(key, drums::loudest(&l)?) });
    let mut sounds: Vec<Sound> = layers.into_iter().filter_map(named).collect();
    if kit {
        drums::tell_apart(&mut sounds);
    }
    sounds.into_iter().map(|s| (s.key, s.name)).collect()
}

/// Playable pads, one per zone from the lowest key up.
pub fn pads(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect) {
    let zones: Vec<Zone> = config(cx, s.source.as_ref()).map_or(Vec::new(), |c| c.zones.clone());
    let kit = desk.p.device(cx.id).is_some_and(|d| d.1.patch.meta.category == "drums");
    let mut keys = pad_names(&zones, kit);
    // No zones: still a keyboard of sixteen to play.
    let chip = s.source.as_ref().and_then(|s| s.chip.as_ref()).map(|c| c.key);
    if keys.is_empty() {
        keys = (36..52).map(|k| (k, note_name(k))).collect();
    }
    let mut out = [0.0; 96];
    let n = chip.map_or(0, |k| desk.watch(cx.id, k, &mut out));
    let mut lit = vec![0.0f32; keys.len()];
    for z in out[..n].chunks_exact(3) {
        let key = zones.get(z[0] as usize).map(|z| z.lo);
        if let Some(i) = keys.iter().position(|k| Some(k.0) == key) {
            lit[i] = lit[i].max(z[2]);
        }
    }
    let shown = keys.len().min(16);
    let (columns, rows) = if shown > 8 { (4, shown.div_ceil(4)) } else { (4.min(shown), shown.div_ceil(4)) };
    let gap = 5.0;
    let mut down = None;
    for (i, (key, label)) in keys.iter().take(16).enumerate() {
        // Lowest at the bottom left, as on the machines everybody knows.
        let (cx_, cy) = (i % columns, rows - 1 - i / columns);
        let c = rect(
            r.x + (r.w + gap) * cx_ as f32 / columns as f32,
            r.y + (r.h + gap) * cy as f32 / rows as f32,
            (r.w - gap * (columns - 1) as f32) / columns as f32,
            (r.h - gap * (rows - 1) as f32) / rows as f32,
        );
        let resp = ui.interact(ui.id(("pad", i)), c, Sense::CLICK | Sense::DRAG_NOW);
        ui.name(&format!("pad {}", note_name(*key)), c);
        if resp.hovered {
            ui.set_cursor(Cursor::Pointer);
        }
        if resp.held {
            down = Some(*key);
        }
        let glow = st.needle(i, lit[i].min(1.0), ui.dt()).max(if resp.held { 0.8 } else { 0.0 });
        let hair = ui.p.hair();
        // The light runs around the edge: on the pad it would hide the name.
        ui.p.fill(c, 4.0, theme::PLATE_HI.mix(cx.hue.ink, 0.4 + 0.6 * glow).mix(cx.hue.base, 0.06 + 0.16 * glow));
        let edge = theme::BONE_FAINT.mix(cx.hue.bright, (glow * 1.6).min(1.0));
        ui.p.with_glow(glow * 0.9, |p| p.stroke(c, 4.0, hair.max(0.75) + 1.25 * glow, edge));
        let color = theme::BONE;
        let text = c.inset_xy(5.0, 3.0);
        let small = theme::small().size(theme::T_TINY).color(color);
        // Up to two lines, sitting on the bottom edge.
        let h = ui.p.paragraph_height(text.w, label, &small).min(26.0);
        ui.p.with_clip(c, 0.0, |p| {
            p.paragraph(rect(text.x, text.bottom() - h, text.w, h), Align::Left, label, &small);
            if c.h > h + 18.0 {
                p.text_in(rect(text.x, text.y, text.w, 12.0), Align::Right, &note_name(*key), &small.color(color.alpha(0.6)));
            }
        });
        ui.tooltip(&resp, || Tip::new(label.clone()).value(note_name(*key)).text("Click to play. Drop a sound on it to swap it, or right-click."));
        if let Some(to) = sampler(cx, s).map(|s| s.at(At::Pad(*key))) {
            ui.scope(("pad", i), |ui| takes_sounds(ui, desk, &to, c));
            sound_menu(ui, desk, &resp, &to, c);
        }
    }
    if st.key != down {
        if let Some(k) = st.key {
            desk.studio.live(cx.track, Event::off(k));
        }
        if let Some(k) = down {
            desk.studio.live(cx.track, Event::on(k, 0.9));
        }
        st.key = down;
        ui.request_redraw();
    }
}

/// Clouds of grains over the last seconds, or over the sample.
pub fn grains(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, st: &mut State, r: Rect) {
    let area = screen(ui, r);
    let view = rect(area.x, area.y + 12.0, area.w, area.h - 12.0);
    let kind = chip_kind(s).to_string();
    let mut out = [0.0; 128];
    let t = telemetry(desk, cx, s.source.as_ref(), &mut out).to_vec();
    let hair = ui.p.hair();
    ui.p.hline(view.x, view.right(), view.center().y, hair, theme::EDGE);
    // (across 0..1, pan, size, level)
    let mut dots: Vec<(f32, f32, f32, f32)> = Vec::new();
    if kind == "cloud" {
        // Now is on the right; the oldest grain sets how far back we look.
        let oldest = t.chunks_exact(3).map(|g| g[0]).fold(0.25f32, f32::max);
        let span = st.needle(0, oldest * 1.15, ui.dt()).max(oldest);
        dots = t.chunks_exact(3).map(|g| (1.0 - (g[0] / span).clamp(0.0, 1.0), g[1], 1.0, g[2])).collect();
    } else {
        if let Some(file) = config(cx, s.source.as_ref()).and_then(sample_name).map(str::to_string) {
            let peaks = waveform(&desk.p, st, &file, view.w).to_vec();
            ui.p.wave(view, &peaks, cx.hue.base.alpha(0.14), cx.hue.base.alpha(0.3));
        }
        if let Some((head, rest)) = t.split_first() {
            let x = view.x + view.w * head.clamp(0.0, 1.0);
            ui.p.vline(x, view.y, view.bottom(), hair.max(1.0), theme::BONE_DIM);
            dots.extend(rest.chunks_exact(4).map(|g| (g[0], g[1], (g[2] * std::f32::consts::PI).sin(), g[3])));
        }
    }
    for (x, pan, size, level) in dots.into_iter().filter(|g| g.3 > 1e-3) {
        let at = view.at(x.clamp(0.0, 1.0), 0.5 + 0.44 * pan.clamp(-1.0, 1.0));
        let k = level.min(1.0).sqrt();
        ui.p.with_glow(0.5 + k, |p| p.circle(at, (1.5 + 4.0 * k * size).min(6.0), cx.hue.base.mix(cx.hue.bright, k).alpha(0.35 + 0.65 * k)));
    }
    if desk.playing() {
        ui.request_redraw();
    }
    name(ui, r, &s.title);
}

/// Bars that can be drawn, with the current one lit.
pub fn steps(ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, s: &Section, r: Rect) {
    let area = screen(ui, r);
    let mut out = [0.0; 4];
    let now = telemetry(desk, cx, s.source.as_ref(), &mut out).first().copied().filter(|v| *v >= 0.0).map(|v| v as usize);
    let points = config(cx, s.source.as_ref()).map_or(Vec::new(), |c| c.points.clone());
    if points.is_empty() {
        ui.p.text_in(r, Align::Center, "No steps yet", &theme::small());
        return name(ui, r, &s.title);
    }
    let mut v: Vec<f32> = points.iter().map(|p| p[0]).collect();
    let bipolar = v.iter().any(|v| *v < 0.0);
    let bars = rect(area.x, area.y + 12.0, area.w, area.h - 24.0);
    let b = StepBars::new("steps").hue(cx.hue).group(4).current(now);
    let b = if bipolar { b.bipolar() } else { b };
    let resp = b.show(ui, bars, &mut v);
    ui.name(&s.title, bars);
    step_numbers(ui, rect(bars.x, bars.bottom() + 1.0, bars.w, 11.0), v.len());
    let edit = resp.edit;
    if (edit.changed || edit.ended)
        && let Some(c) = s.source.as_ref().and_then(|s| s.chip.clone())
    {
        let key = id_of(&("steps", cx.id, c.key));
        let id = cx.id;
        cx.hand.change(desk, "Draw steps", key, edit, |p| {
            let patch = p.device_mut(id).and_then(|d| patch_at_mut(&mut d.patch, &c.path));
            if let Some(n) = patch.and_then(|p| p.nodes.iter_mut().find(|n| n.id == c.node))
                && let NodeKind::Prim(Prim::Kernel(k)) = &mut n.kind
            {
                k.config.points.iter_mut().zip(&v).for_each(|(p, v)| p[0] = *v);
            }
        });
    }
    name(ui, r, &s.title);
}
