//! The picture: waveform, spectrogram or sung notes, and all that marks it.

use std::sync::Arc;

use innards_dsp::math::db_to_gain;
use innards_song::note_name;
use innards_ui::theme;
use innards_ui::widgets::progress;
use innards_ui::{Align, Color, Paint, Path, Rect, Ui, Vec2, rect, vec2};

use super::subject::Subject;
use super::{Geo, Marks, SampleView, clock, faint, gesture, spectro};
use crate::desk::Desk;
use crate::parts::peaks::Peaks;

/// How much light the waveform gets.
#[derive(Clone, Copy)]
struct Light {
    body: Color,
    core: Color,
    glow: f32,
}

impl SampleView {
    /// The places of the spectrogram and the waveform. On top of each other
    /// neither can be read.
    fn share(&self, mut r: Rect) -> (Rect, Rect) {
        if !self.prefs.spectrogram || self.prefs.pitch {
            return (r, r);
        }
        let sound = r.take_bottom((r.h * 0.26).round());
        (r, sound)
    }

    pub(super) fn draw(&mut self, ui: &mut Ui, desk: &Desk, s: &Subject, geo: &Geo, tall: f32) {
        let (ruler, map, small) = (geo.ruler, geo.map, geo.small);
        let r = geo.wave;
        let (from, to) = (geo.at(r.x), geo.at(r.right()));
        let patient = desk.is_offline();
        let marks = self.marks(s);
        ui.p.fill(rect(r.x, ruler.y, r.w, r.bottom() - ruler.y), 0.0, theme::FILM);
        let (heat, sound) = self.share(r);
        ui.clip(r, 0.0, |ui| {
            self.ground(ui, s, geo, &marks);
            if self.prefs.spectrogram {
                self.spectro.update(ui, &s.sample, s.flip(from), s.flip(to), patient);
                self.spectro.draw(&mut ui.p, heat, s.flip(from), s.flip(to), s.hue);
                if sound != r {
                    let hair = ui.p.hair();
                    ui.p.hline(r.x, r.right(), sound.y, hair, theme::EDGE);
                }
            }
            let behind = self.prefs.pitch;
            if behind {
                self.curve.update(ui, &s.sample, desk.p.key, patient);
                self.curve.grid(ui, r, desk.p.key);
            }
            self.sound(ui, s, geo, sound, tall, behind);
            if behind {
                let x = |seconds: f64| geo.px(s.flip(seconds * s.rate()));
                self.curve.draw(ui, r, desk.p.key, s.hue, x);
            }
        });
        self.time(ui, s, geo, ruler);
        self.strip_of_marks(ui, s, geo, &marks);
        if s.clip.is_some() {
            self.window(ui, s, geo);
        }
        self.overlays(ui, desk, s, geo, ruler);
        if self.prefs.pitch {
            let names = rect(geo.gutter.x, r.y, geo.gutter.w, r.h);
            ui.clip(names, 0.0, |ui| self.curve.names(ui, names, desk.p.key));
        }
        if !map.is_empty() {
            self.draw_map(ui, s, geo, map);
        }
        self.notes_on_top(ui, s, geo, small);
    }

    /// Slices alternate, the selection stands out, beats make a grid.
    fn ground(&self, ui: &mut Ui, s: &Subject, geo: &Geo, marks: &Marks) {
        let r = geo.wave;
        let span = |a: usize, b: usize| {
            let (a, b) = s.flip_range((a, b));
            Rect::from_points(vec2(geo.px(a), r.y), vec2(geo.px(b), r.bottom())).intersect(r)
        };
        let ends = marks.slices.iter().skip(1).copied().chain([s.len()]);
        for (i, (a, b)) in marks.slices.iter().copied().zip(ends).enumerate() {
            let lit = if self.slice == Some(i) { 0.05 } else if i % 2 == 0 { 0.022 } else { 0.0 };
            let part = span(a, b);
            if lit > 0.0 && part.w > 0.0 {
                ui.p.fill(part, 0.0, theme::BONE.alpha(lit));
            }
        }
        if let Some((a, b)) = self.pick {
            ui.p.fill(span(a, b), 0.0, theme::DYE.alpha(0.13));
        }
        let hair = ui.p.hair();
        if let Some(beat) = s.beat().filter(|b| b * geo.x.scale > 10.0) {
            let first = (geo.at(r.x) / beat).floor().max(0.0) as i64;
            let last = (geo.at(r.right()) / beat).ceil().min(s.len() as f64 / beat) as i64;
            for i in first..=last {
                let strong = i % 4 == 0;
                ui.p.vline(geo.px(i as f64 * beat), r.y, r.bottom(), hair, theme::EDGE.alpha(if strong { 0.9 } else { 0.4 }));
            }
        }
        for lane in lanes(self.share(r).1, s, self.prefs.pitch) {
            ui.p.hline(r.x, r.right(), lane.center().y, hair, theme::EDGE.alpha(0.8));
        }
    }

    fn sound(&self, ui: &mut Ui, s: &Subject, geo: &Geo, r: Rect, tall: f32, dim: bool) {
        let Some(outlines) = self.outlines_of(s) else { return };
        let hue = s.hue;
        let k = if dim { 0.3 } else { 1.0 };
        let bright = Light { body: hue.base.alpha(0.82 * k), core: hue.bright.alpha(k), glow: if dim { 0.0 } else { 0.55 } };
        let faint = Light { body: hue.dim.alpha(0.5 * k), core: hue.dim.alpha(0.8 * k), glow: 0.0 };
        let place = lanes(r, s, dim);
        // Behind other things, or in a flat strip, two channels are drawn as one.
        let shown = if place.len() == 1 { &outlines[outlines.len() - 1..] } else { outlines };
        for (lane, peaks) in place.iter().zip(shown) {
            let Some(w) = &s.clip else {
                trace(ui, s, geo, *lane, peaks, tall, None, bright);
                continue;
            };
            let part = Rect::from_points(vec2(geo.px(w.from), r.y), vec2(geo.px(w.to), r.bottom()));
            for out in [rect(r.x, r.y, part.x - r.x, r.h), rect(part.right(), r.y, r.right() - part.right(), r.h)] {
                if out.w > 0.0 {
                    ui.clip(out, 0.0, |ui| trace(ui, s, geo, *lane, peaks, tall, None, faint));
                }
            }
            let frames = |seconds: f32| (seconds as f64 * w.audio.rate * s.rate()).max(1.0);
            let (fade_in, fade_out) = (frames(w.audio.fade_in), frames(w.audio.fade_out));
            let gain = db_to_gain(w.audio.gain_db);
            let level = move |u: f64| innards_song::model::fade_at((u - w.from) / fade_in, (w.to - u) / fade_out, w.audio.round) * gain;
            let lit = if w.audio.gain_db <= -60.0 { faint } else { bright };
            ui.clip(part.intersect(r), 0.0, |ui| trace(ui, s, geo, *lane, peaks, tall, Some(&level), lit));
        }
    }

    /// Time along the top: beats if the sample has a tempo, seconds if not.
    fn time(&self, ui: &mut Ui, s: &Subject, geo: &Geo, r: Rect) {
        ui.p.fill(r, 0.0, theme::PLATE.alpha(0.6));
        let hair = ui.p.hair();
        let style = theme::number().size(10.0).color(theme::BONE_DIM);
        let (lo, hi) = (geo.at(r.x).max(0.0), geo.at(r.right()).min(s.len() as f64));
        const STEPS: [f64; 19] =
            [1e-5, 2e-5, 5e-5, 1e-4, 2e-4, 5e-4, 1e-3, 2e-3, 5e-3, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0];
        // Too near for beats, milliseconds tell more.
        let beat = s.beat().filter(|b| (3.0..1200.0).contains(&(b * geo.x.scale)));
        let (unit, step) = match beat {
            Some(b) => {
                let step = [0.25, 1.0, 4.0, 16.0, 64.0].into_iter().find(|k| k * b * geo.x.scale > 38.0).unwrap_or(256.0);
                (b, step)
            }
            None => {
                let per = s.rate() * geo.x.scale;
                let step = STEPS.into_iter().chain([30.0, 60.0, 300.0]).find(|k| k * per > 62.0).unwrap_or(600.0);
                (s.rate(), step)
            }
        };
        let (first, last) = ((lo / unit / step).ceil() as i64, (hi / unit / step).floor() as i64);
        ui.clip(r, 0.0, |ui| {
            for i in first..=last {
                let v = i as f64 * step;
                let x = geo.px(v * unit);
                ui.p.vline(x, r.bottom() - 5.0, r.bottom(), hair, theme::BONE_FAINT);
                let text = match beat {
                    Some(_) => {
                        let (bar, b) = ((v / 4.0).floor() as i64 + 1, (v % 4.0).floor() as i64 + 1);
                        match (step < 1.0 && v.fract() > 0.0, step >= 4.0) {
                            (true, _) => String::new(),
                            (_, true) => format!("{bar}"),
                            _ => format!("{bar}.{b}"),
                        }
                    }
                    None => clock(v, step),
                };
                ui.p.text_in(rect(x + 4.0, r.y, 60.0, r.h - 1.0), Align::Left, &text, &style);
            }
        });
    }

    /// Flags for the slices, and the loop's bar.
    fn strip_of_marks(&self, ui: &mut Ui, s: &Subject, geo: &Geo, marks: &Marks) {
        let (top, bar, r) = (geo.slices(), geo.bar(), geo.wave);
        let hair = ui.p.hair();
        ui.p.fill(geo.marks, 0.0, theme::PLATE.alpha(0.35));
        ui.p.hline(r.x, r.right(), geo.marks.bottom(), hair, theme::EDGE.alpha(0.7));
        ui.clip(rect(r.x, geo.marks.y, r.w, r.bottom() - geo.marks.y), 0.0, |ui| {
            let mut free = f32::MIN;
            let mut flags: Vec<(usize, f32)> = marks.slices.iter().map(|at| geo.px(s.flip(*at as f64))).enumerate().collect();
            flags.sort_by(|a, b| a.1.total_cmp(&b.1));
            for (i, x) in flags {
                if x < r.x - 30.0 || x > r.right() + 10.0 {
                    continue;
                }
                let on = self.slice == Some(i);
                let color = if on { theme::DYE } else { theme::BONE_DIM };
                ui.p.vline(x, top.y, r.bottom(), 1.0, color.alpha(if on { 0.9 } else { 0.38 }));
                let mut flag = Path::new();
                flag.move_to(vec2(x, top.y + 1.0)).line_to(vec2(x + 8.0, top.y + 1.0)).line_to(vec2(x + 8.0, top.y + 6.0));
                flag.line_to(vec2(x, top.y + 12.0)).close();
                ui.p.fill_path(&flag, color.alpha(if on { 1.0 } else { 0.8 }));
                if x > free {
                    let style = theme::number().size(10.0).color(if on { theme::BONE } else { theme::BONE_DIM });
                    let w = ui.p.text_in(rect(x + 11.0, top.y, 24.0, top.h), Align::Left, &format!("{}", i + 1), &style);
                    free = x + 14.0 + w;
                }
            }
            if let Some((a, b)) = marks.looped.filter(|_| s.clip.is_none()) {
                let (a, b) = (geo.px(a as f64), geo.px(b as f64));
                let body = rect(a, bar.y + 0.5, b - a, bar.h - 2.5);
                ui.p.fill(body, 2.0, s.hue.base.alpha(0.28));
                ui.p.with_glow(0.6, |p| p.stroke(body, 2.0, 1.0, s.hue.base));
                for x in [a, b] {
                    ui.p.vline(x, bar.y, r.bottom(), 1.0, s.hue.base.alpha(0.75));
                }
                if body.w > 60.0 {
                    let style = theme::small().size(10.0).color(theme::BONE);
                    ui.p.text_in(body.inset_xy(6.0, 0.0), Align::Left, "Loop", &style);
                }
            }
        });
    }

    /// The edges, fades and bar of a clip.
    fn window(&self, ui: &mut Ui, s: &Subject, geo: &Geo) {
        let Some(w) = &s.clip else { return };
        let (r, bar) = (geo.wave, geo.bar());
        let (a, b) = (geo.px(w.from), geo.px(w.to));
        ui.clip(rect(r.x, bar.y, r.w, r.bottom() - bar.y), 0.0, |ui| {
            for out in [rect(r.x, r.y, a - r.x, r.h), rect(b, r.y, r.right() - b, r.h)] {
                if out.w > 0.0 {
                    ui.p.fill(out, 0.0, theme::FILM.alpha(0.45));
                }
            }
            let body = rect(a, bar.y + 0.5, b - a, bar.h - 2.5);
            ui.p.fill(body, 2.0, s.hue.base.alpha(0.35));
            ui.p.stroke(body, 2.0, 1.0, s.hue.base.alpha(0.9));
            let style = theme::small().size(10.0).color(theme::BONE);
            // In sight, wherever the view is.
            let text = body.intersect(r.translate(vec2(0.0, bar.y - r.y))).inset_xy(6.0, 0.0);
            if text.w > 50.0 {
                ui.p.text_in(text, Align::Left, if w.repeats { "Clip, repeating" } else { "Clip" }, &style);
            }
            for x in [a, b] {
                ui.p.vline(x, bar.y, r.bottom(), 1.0, s.hue.bright.alpha(0.85));
            }
            let Some([i, o]) = gesture::fade_handles(s, geo) else { return };
            let hovering = |ui: &Ui, at: Vec2| ui.pointer().is_some_and(|p| p.distance(at) < 8.0);
            for (at, x) in [(i, a), (o, b)] {
                let curve = [vec2(x, r.bottom()), at];
                ui.p.polyline(&curve, (1.0, theme::BONE.alpha(0.5)));
                ui.p.hline(at.x.min(x), at.x.max(x), at.y, 1.0, theme::BONE.alpha(0.25));
                let lit = hovering(ui, at);
                ui.p.disc(at, if lit { 5.5 } else { 4.5 }, theme::FILM, 1.5, if lit { theme::BONE } else { theme::BONE_DIM });
            }
        });
    }

    /// Cursor, playheads, and the edges of the selection.
    fn overlays(&self, ui: &mut Ui, desk: &Desk, s: &Subject, geo: &Geo, ruler: Rect) {
        let r = geo.wave;
        let top = geo.marks.y;
        ui.clip(rect(r.x, ruler.y, r.w, r.bottom() - ruler.y), 0.0, |ui| {
            match self.pick {
                Some(p) => {
                    let (a, b) = s.flip_range(p);
                    for x in [geo.px(a), geo.px(b)] {
                        ui.p.vline(x, r.y, r.bottom(), 1.0, theme::DYE);
                    }
                }
                None => {
                    let x = geo.px(s.flip(self.cursor as f64));
                    ui.p.vline(x, top, r.bottom(), 1.0, theme::BONE.alpha(0.55));
                    ui.p.polygon(&[vec2(x - 4.0, ruler.bottom() - 5.0), vec2(x + 4.0, ruler.bottom() - 5.0), vec2(x, ruler.bottom())], theme::BONE_DIM);
                }
            }
            let mut heads: Vec<f32> = self.player.position(s).map(|f| geo.px(s.flip(f))).into_iter().collect();
            heads.extend(song_head(desk, s).map(|u| geo.px(u)));
            for x in heads {
                let trail = Paint::Linear { from: theme::BONE.alpha(0.0), to: theme::BONE.alpha(0.09), angle: 0.0 };
                ui.p.fill(rect(x - 46.0, r.y, 46.0, r.h), 0.0, trail);
                ui.p.with_glow(0.8, |p| p.vline(x, top, r.bottom(), 1.5, theme::BONE));
            }
        });
    }

    fn draw_map(&self, ui: &mut Ui, s: &Subject, geo: &Geo, r: Rect) {
        let Some(outlines) = self.outlines_of(s) else { return };
        let Some(all) = outlines.last() else { return };
        ui.p.fill(r, 0.0, theme::PLATE.alpha(0.5));
        let hair = ui.p.hair();
        ui.p.hline(r.x, r.right(), r.bottom(), hair, theme::EDGE);
        let n = s.len() as f64;
        let inner = r.inset_xy(0.0, 5.0);
        let cols = all.columns(s.flip(0.0), s.flip(n), (r.w / hair) as usize);
        ui.p.wave(inner, &cols, s.hue.dim.alpha(0.7), s.hue.base.alpha(0.7));
        let x = |u: f64| r.x + (u / n.max(1.0)).clamp(0.0, 1.0) as f32 * r.w;
        if let Some(p) = self.pick {
            let (a, b) = s.flip_range(p);
            ui.p.fill(rect(x(a), r.y, (x(b) - x(a)).max(1.0), r.h), 0.0, theme::DYE.alpha(0.25));
        }
        let (a, b) = (x(geo.at(geo.wave.x)), x(geo.at(geo.wave.right())));
        if b - a < r.w - 1.0 {
            let shade = theme::FILM.alpha(0.6);
            ui.p.fill(rect(r.x, r.y, a - r.x, r.h), 0.0, shade);
            ui.p.fill(rect(b, r.y, r.right() - b, r.h), 0.0, shade);
            ui.p.stroke(rect(a, r.y + 1.0, (b - a).max(4.0), r.h - 2.0), 3.0, 1.0, theme::BONE_DIM);
        }
    }

    /// Words over the picture: what is under the pointer, and work going on.
    fn notes_on_top(&self, ui: &mut Ui, s: &Subject, geo: &Geo, small: bool) {
        let r = geo.wave;
        let mut busy = vec![];
        if let Some(w) = &self.work {
            busy.push((w.op.doing(), w.job.since, true));
        }
        if let Some((_, job)) = &self.search {
            busy.push(("Listening", job.since, false));
        }
        if self.tracing.is_some() {
            busy.push(("Drawing", f64::MAX, false));
        }
        if self.prefs.spectrogram && self.spectro.working() {
            busy.push(("Drawing", f64::MAX, false));
        }
        if self.prefs.pitch && self.curve.working() {
            busy.push(("Following the voice", f64::MAX, false));
        }
        if let Some((what, since, stops)) = busy.first() {
            let plate = Rect::from_center(vec2(r.center().x, r.y + 28.0), 260.0f32.min(r.w - 20.0), 36.0);
            ui.p.frosted(plate, theme::R_PLATE, theme::PLATE.alpha(0.86), theme::EDGE);
            let mut inner = plate.inset_xy(12.0, 5.0);
            let line = inner.take_bottom(6.0);
            let gone = ui.time() - since;
            let text = if gone > 1.0 { format!("{what}, {gone:.0} s") } else { format!("{what}…") };
            ui.p.text_in(inner, Align::Left, &text, &theme::small().color(theme::BONE));
            if *stops {
                ui.p.text_in(inner, Align::Right, "Esc stops", &faint());
            }
            progress(ui, line, None, s.hue);
            return;
        }
        if self.prefs.pitch && self.curve.is_empty() {
            let line = rect(r.x, r.y + 12.0, r.w, 18.0);
            ui.p.text_in(line, Align::Center, "No voice or single notes in here to follow.", &faint());
        }
        let Some(p) = ui.pointer().filter(|p| r.contains(*p) && !small) else { return };
        let u = geo.at(p.x);
        if !(0.0..=s.len() as f64).contains(&u) || self.hold.is_some() && self.pick.is_none() {
            return;
        }
        let seconds = s.flip(u) / s.rate();
        let step = 1.0 / (geo.x.scale * s.rate());
        let mut text = format!("{} s", clock(seconds, step));
        if let Some((a, b)) = self.pick {
            text = format!("{text}   selected {} s", clock((b - a) as f64 / s.rate(), 0.001));
        }
        if self.prefs.pitch {
            if let Some(n) = self.curve.at(seconds as f32) {
                let cents = ((n - n.round()) * 100.0).round() as i32;
                text = format!("{text}   {} {cents:+} cents", note_name(n.round().clamp(0.0, 127.0) as u8));
            }
        } else if let Some(r) = Some(self.share(r).0).filter(|r| self.prefs.spectrogram && r.contains(p)) {
            let top = (0.499 * s.sample.sample_rate).min(20_000.0);
            let hz = 20.0 * (top / 20.0).powf((r.bottom() - p.y) / r.h);
            debug_assert!((spectro::height(hz, s.sample.sample_rate) - (p.y - r.y) / r.h).abs() < 1e-2);
            text = if hz < 1000.0 { format!("{text}   {hz:.0} Hz") } else { format!("{text}   {:.1} kHz", hz / 1000.0) };
        }
        let style = theme::number().size(11.0).color(theme::BONE_DIM);
        let w = ui.p.text_width(&text, &style) + 16.0;
        let at = rect(r.right() - w - 8.0, r.bottom() - 26.0, w, 18.0);
        ui.p.fill(at, theme::R_CONTROL, theme::FILM.alpha(0.75));
        ui.p.text_in(at, Align::Center, &text, &style);
    }
}

/// One lane per channel, if there is height for it and nothing else to see.
fn lanes(r: Rect, s: &Subject, behind: bool) -> Vec<Rect> {
    let n = if r.h > 190.0 && !behind { s.sample.channels.len().clamp(1, 2) } else { 1 };
    (0..n).map(|i| r.row(i, n, 2.0).inset_xy(0.0, (r.h * 0.03).min(12.0) / n as f32)).collect()
}

/// Where the song plays this clip, as played.
fn song_head(desk: &Desk, s: &Subject) -> Option<f64> {
    let w = s.clip.as_ref().filter(|_| desk.playing())?;
    let into = desk.p.tempo_map().seconds(desk.now()) - w.start;
    if !(0.0..w.seconds).contains(&into) {
        return None;
    }
    let frames = into * w.audio.rate * s.rate();
    Some(w.from + if w.repeats { frames % (w.to - w.from).max(1.0) } else { frames })
}

/// Draw one channel over the whole view; `level` is what fades leave of it.
#[allow(clippy::too_many_arguments)]
fn trace(ui: &mut Ui, s: &Subject, geo: &Geo, lane: Rect, peaks: &Arc<Peaks>, tall: f32, level: Option<&dyn Fn(f64) -> f32>, light: Light) {
    let clip = ui.p.clip_bounds();
    let (x0, x1) = (geo.px(0.0).max(clip.x - 1.0), geo.px(s.len() as f64).min(clip.right() + 1.0));
    if x1 <= x0 {
        return;
    }
    let px = ui.p.hair();
    let (u0, u1) = (geo.at(x0), geo.at(x1));
    let scale = |u: f64| level.map_or(1.0, |f| f(u)) * tall;
    // From about two pixels per frame on, the line itself is there to see.
    if geo.x.scale > 1.5 {
        let y = |v: f32| lane.center().y - v.clamp(-1.0, 1.0) * lane.h / 2.0;
        let (a, b) = (u0.floor().max(0.0) as usize, (u1.ceil() as usize + 1).min(s.len()));
        // Reversed, frame i sounds between the boundaries n - i - 1 and n - i.
        let points: Vec<Vec2> = (a..b)
            .map(|u| {
                let f = if s.flip(0.0) == 0.0 { u } else { s.len() - 1 - u };
                let v = peaks.span(f as f64, f as f64);
                vec2(geo.px(u as f64 + 0.5), y(v[0] * scale(u as f64)))
            })
            .collect();
        ui.p.with_glow(light.glow, |p| p.polyline(&points, (1.5, light.core)));
        if geo.x.scale > 8.0 {
            points.iter().for_each(|q| ui.p.circle(*q, 2.25, light.core));
        }
        return;
    }
    let n = ((x1 - x0) / px).round().max(1.0) as usize;
    let mut cols = peaks.columns(s.flip(u0), s.flip(u1), n);
    if level.is_some() || tall != 1.0 {
        let step = (u1 - u0) / n as f64;
        for (i, c) in cols.iter_mut().enumerate() {
            let k = scale(u0 + step * (i as f64 + 0.5));
            *c = c.map(|v| (v * k).clamp(-1.0, 1.0));
        }
    }
    let area = rect(x0, lane.y, x1 - x0, lane.h);
    ui.p.with_glow(light.glow, |p| p.wave(area, &cols, light.body, light.core));
}
