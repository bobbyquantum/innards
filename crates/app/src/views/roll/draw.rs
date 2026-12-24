//! The grid and the notes on it.

use innards_dsp::singer::Idea;
use innards_song::{Note, PPQ, Tick};
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::{is_black, playhead};
use innards_ui::{Align, Color, Paint, Painter, Rect, Stroke, TextStyle, Ui, Vec2, rect, vec2};

use super::gesture::Act;
use super::scene::{Geo, Rows, Scene};
use super::words::{self, Intent};
use super::{Face, Roll};
use crate::desk::Desk;
use crate::notes::harmony;

/// How a note stands out.
#[derive(Clone, Copy, Default)]
struct Mark {
    picked: bool,
    /// 1 when struck, falling.
    lit: f32,
    /// A repeat of the real one.
    ghost: bool,
    /// Beyond the loop or the clip: never heard.
    lost: bool,
}

/// 1 when a note is struck, a calm light while it lasts, then an afterglow.
pub fn light(now: f64, n: &Note, shift: Tick) -> f32 {
    let age = now - (n.start + shift) as f64;
    if age < 0.0 || n.muted {
        return 0.0;
    }
    let strike = (-age / 420.0).exp() as f32;
    let over = age - n.len as f64;
    let level = if over < 0.0 { strike.max(0.42) } else { (strike.max(0.42)) * (-over / 130.0).exp() as f32 };
    if level < 0.02 { 0.0 } else { level * (0.45 + 0.55 * n.vel) }
}

impl Roll {
    pub(super) fn draw_grid(&mut self, ui: &mut Ui, desk: &Desk, s: &Scene, geo: &Geo, face: Face) {
        let g = geo.grid;
        if self.prefs.others && !geo.rows.drums() {
            self.others.look(&desk.p, s);
        }
        let now = if desk.playing() { desk.now() - s.base() as f64 } else { f64::MIN };
        let hover = self.hover_note(ui, desk, s, geo, face);
        let hot = ui.pointer().filter(|p| g.contains(*p) && self.hold.is_none()).and_then(|p| geo.hit(s, self.pick(), p));
        ui.clip(g, 0.0, |ui| {
            let p = &mut ui.p;
            rows(p, s, geo);
            if geo.rows.drums() {
                steps(p, s, geo);
            }
            lines(p, s, geo, desk.grid.step);
            if self.prefs.others && !geo.rows.drums() {
                self.draw_others(p, s, geo);
            }
            if face == Face::Words {
                intent(p, s, geo, self.words.intent(&desk.p, s));
            }
            bounds(p, s, geo);
            let (from, to) = geo.visible();
            for shift in s.repeats(from - s.period().unwrap_or(0), to) {
                let (_, end) = s.window();
                for n in s.notes.iter().filter(|n| s.is_heard(n) && n.start + shift < end) {
                    if let Some(r) = geo.note(n, shift).filter(|r| r.intersects(g)) {
                        let mark = Mark { ghost: true, lit: light(now, n, shift), ..Default::default() };
                        bar(p, r, s.hue, n, mark, geo.rows.drums());
                    }
                }
            }
            if !geo.rows.drums() {
                slides(p, s, geo, now);
            }
            let pick = self.pick();
            for on in [false, true] {
                for (_, n) in s.notes.iter().enumerate().filter(|(i, _)| pick.contains(i) == on) {
                    let Some(r) = geo.note(n, 0).filter(|r| r.intersects(g)) else { continue };
                    let heard = s.is_heard(n);
                    let lit = if heard && n.start >= s.window().0 { light(now, n, 0) } else { 0.0 };
                    bar(p, r, s.hue, n, Mark { picked: on, lit, ghost: false, lost: !heard }, geo.rows.drums());
                    if !geo.rows.drums() {
                        self.label(p, r, s, n, face);
                        if on && geo.slack > 0.0 && r.w > 14.0 {
                            crate::parts::pull_tab(p, vec2(r.right(), r.center().y), r.h);
                        }
                    } else if geo.row_h() > 22.0 && r.w > 34.0 && on {
                        let st = theme::number().size(10.0).color(s.hue.ink);
                        p.text_in(r, Align::Center, &format!("{:.0}", n.vel * 100.0), &st);
                    }
                }
            }
            // What is being recorded on this track, as it is played.
            for n in desk.being_played().filter(|t| t.0 == s.track.id).map_or(&[][..], |t| t.1) {
                let here = Note { start: n.start - s.base(), ..n.clone() };
                if let Some(r) = geo.note(&here, 0).filter(|r| r.intersects(g)) {
                    bar(p, r, s.hue, &here, Mark { lit: light(now, &here, 0).max(0.2), ..Default::default() }, geo.rows.drums());
                }
            }
            if let Some(r) = hot.and_then(|h| geo.note(&s.notes[h.note], h.shift)) {
                p.stroke(r.inset(-0.5), 3.0, 1.0, theme::BONE.alpha(0.75));
            }
            self.tools.draw_before(p, s, geo);
            for n in &hover {
                if let Some(r) = geo.note(n, 0) {
                    p.plate(r, 3.0, s.hue.base.alpha(0.22), 1.0, s.hue.base.alpha(0.85));
                    if let Rows::Keys(key) = geo.rows
                        && r.h >= 12.0
                    {
                        let st = theme::number().size(10.0).color(s.hue.bright);
                        p.text_in(rect(r.x + 5.0, r.y, 40.0, r.h), Align::Left, &key.note_name(n.key), &st);
                    }
                }
            }
            if let Some(super::gesture::Hold { act: Act::Band { .. }, tick, at, .. }) = &self.hold
                && let Some(to) = ui.pointer()
            {
                // The corner stays on its time when the view scrolls.
                let r = Rect::from_points(vec2(geo.px(*tick), at.y), to);
                ui.p.plate(r, 1.0, theme::DYE.alpha(0.08), 1.0, theme::DYE.alpha(0.8));
            }
        });
        self.draw_cursors(ui, desk, s, geo);
        if face == Face::Words {
            self.draw_words(ui, s, geo);
        }
        if s.notes.is_empty() && !desk.is_recording() && self.hold.is_none() && hover.is_empty() {
            self.empty(ui, geo, face);
        }
    }

    fn draw_others(&self, p: &mut Painter, s: &Scene, geo: &Geo) {
        let (from, to) = geo.visible();
        let base = s.base();
        let h = geo.row_h();
        // They come sorted by key and time: from afar they join up.
        let (mut key, mut end) = (255, 0.0);
        for n in self.others.notes.iter().filter(|n| n.from - base < to && n.to - base > from) {
            if n.key != key {
                (key, end) = (n.key, f32::MIN);
            }
            // Where a note would be written to sound the same.
            let row = n.key as i32 - s.clip.transpose as i32;
            let x = geo.px(n.from - base).max(end);
            let w = geo.px(n.to - base) - x - 1.0;
            if w < 0.75 && end > f32::MIN {
                continue;
            }
            let r = rect(x, geo.row_y(row) + h * 0.3, w.max(1.5), h * 0.4);
            end = r.right() + 0.5;
            p.fill(r, h * 0.2, n.hue.base.alpha(0.2));
        }
    }

    /// What a click would put here.
    fn hover_note(&self, ui: &Ui, desk: &Desk, s: &Scene, geo: &Geo, face: Face) -> Vec<Note> {
        let Some(at) = ui.pointer().filter(|p| geo.grid.contains(*p)) else { return Vec::new() };
        let busy = self.hold.is_some() || ui.any_popup_open() || ui.pointer_down() || geo.hit(s, self.pick(), at).is_some();
        if busy {
            return Vec::new();
        }
        let (Some(key), t) = (geo.key_at(at.y), geo.tick(at.x)) else { return Vec::new() };
        let start = self.floor(desk, s, t).max(0);
        if self.tools.stamping() && !geo.rows.drums() {
            return self.tools.stamp(s, key, start);
        }
        if !self.drawing(face) || ui.mods().cmd {
            return Vec::new();
        }
        let key = if self.prefs.in_key && !geo.rows.drums() { harmony::snap(s.key, key) } else { key };
        vec![Note { start, len: self.prefs.len, key, vel: self.prefs.vel, ..Default::default() }]
    }

    /// Name or word on a note.
    fn label(&self, p: &mut Painter, r: Rect, s: &Scene, n: &Note, face: Face) {
        if r.h < 11.0 || r.w < 16.0 {
            return;
        }
        let words = face == Face::Words;
        let st = if words { word_style(r.h) } else { theme::number().size(10.0) };
        let dark = n.vel > 0.35 && !n.muted;
        let st = st.color(if dark { s.hue.ink } else { s.hue.bright });
        let inner = rect(r.x + 5.0, r.y, r.w - 8.0, r.h);
        if !n.lyric.is_empty() {
            let shown = if n.lyric == "-" { "–" } else { &n.lyric };
            // A word that doesn't fit stands above its note instead.
            if !words || fits(p, r, shown, &st) {
                p.text_in(inner, Align::Left, shown, &st);
            }
        } else if !words && r.w > 27.0 {
            p.text_in(inner, Align::Left, &s.key.note_name(n.key), &st);
        }
    }

    /// What doesn't fit on the notes, and how it is pronounced.
    fn draw_words(&mut self, ui: &mut Ui, s: &Scene, geo: &Geo) {
        let mut phones = self.words.phones(&s.notes).to_vec();
        for (said, n) in phones.iter_mut().zip(s.notes.iter()).filter(|(said, _)| *said == words::UNREAD) {
            if self.words.is_new(&n.lyric) {
                said.clear();
            }
        }
        let g = geo.grid;
        let strong = word_style(geo.row_h());
        let mut seen: Vec<(Rect, &Note, &str)> =
            s.notes.iter().zip(&phones).filter_map(|(n, said)| Some((geo.note(n, 0).filter(|r| r.intersects(g))?, n, said.as_str()))).collect();
        seen.sort_by_key(|(_, n, _)| n.start);
        ui.clip(g, 0.0, |ui| {
            // Syllables follow each other closely: nothing is written over
            // what stands there already, and words come before sounds.
            let mut taken: Vec<Rect> = Vec::new();
            let near = |i: usize| i.saturating_sub(8)..(i + 9).min(seen.len());
            let over_note = |i: usize, at: Rect| near(i).any(|k| k != i && seen[k].0.intersects(at));
            for (i, &(r, n, _)) in seen.iter().enumerate() {
                if n.lyric.is_empty() {
                    ui.p.text(r.x + 5.0, r.y - 4.0, "·", &theme::small());
                    continue;
                }
                if r.h >= 11.0 && fits(&mut ui.p, r, &n.lyric, &strong) {
                    continue;
                }
                let st = theme::strong().size(12.0).color(s.hue.bright);
                let w = ui.p.text_width(&n.lyric, &st) + 4.0;
                let places = [r.y - 4.0, r.y - 17.0, r.bottom() + 12.0].map(|y| (y, rect(r.x, y - 10.0, w, 12.0)));
                let free = |at: Rect| !taken.iter().rev().take(8).any(|t| t.intersects(at));
                let clear = places.iter().find(|(_, at)| free(*at) && !over_note(i, *at));
                if let Some(&(y, at)) = clear.or_else(|| places[..2].iter().find(|(_, at)| free(*at))) {
                    taken.push(at);
                    ui.p.text(r.x + 1.0, y, &n.lyric, &st);
                }
            }
            for (i, &(r, n, said)) in seen.iter().enumerate() {
                let st = theme::number().size(10.0).color(s.hue.base.alpha(0.62));
                let w = ui.p.text_width(said, &st);
                let at = rect(r.x + 3.0, r.bottom() + 2.0, w + 5.0, 10.0);
                if said.is_empty() || n.lyric == "-" || w > r.w + 24.0 || over_note(i, at) || taken.iter().any(|t| t.intersects(at)) {
                    continue;
                }
                taken.push(at);
                ui.p.text(r.x + 5.0, r.bottom() + 11.0, said, &st);
            }
        });
    }

    fn draw_cursors(&self, ui: &mut Ui, desk: &Desk, s: &Scene, geo: &Geo) {
        let g = geo.grid;
        let here = self.picks.get(&s.id).and_then(|p| p.cursor);
        let cursor = if self.prefs.step { Some(self.cursor(s)) } else { here };
        if let Some(t) = cursor {
            let x = geo.px(t);
            if self.prefs.step {
                let w = (desk.grid.step as f64 * geo.x.scale) as f32;
                let r = rect(x, g.y, w, g.h).intersect(g);
                if !r.is_empty() {
                    ui.p.fill(r, 0.0, theme::DYE.alpha(0.1));
                    ui.p.fill(rect(r.x, r.y, 1.5, r.h), 0.0, theme::DYE);
                }
            } else if (g.x..g.right()).contains(&x) {
                let line = Stroke::new(1.0, theme::BONE_DIM.alpha(0.55)).dashed(3.0, 3.0);
                ui.p.line(vec2(x, g.y), vec2(x, g.bottom()), line);
            }
        }
        let x = geo.px(0) + ((desk.now() - s.base() as f64) * geo.x.scale) as f32;
        if (g.x - 1.0..g.right() + 40.0).contains(&x) {
            ui.clip(rect(g.x, g.y - 8.0, g.w, g.h + 8.0), 0.0, |ui| {
                playhead(&mut ui.p, g, x, if desk.playing() { 48.0 } else { 0.0 });
            });
        }
    }

    fn empty(&self, ui: &mut Ui, geo: &Geo, face: Face) {
        let text = match face {
            Face::Drums => "Click a step to place a hit; drag to paint a row.",
            _ if self.prefs.step => "Play notes on the letter keys or a keyboard: they are written at the red line.",
            Face::Words if self.prefs.pencil => "Drag to draw notes, or just type the words below.",
            _ if self.prefs.pencil => "Drag to draw a note, as long as you like.",
            _ => "Double-click to add a note, or press B and draw.",
        };
        let text = &ui.hands(text);
        let r = geo.grid;
        let st = theme::body().color(theme::BONE_DIM);
        // On phones it takes more than one line.
        let lines = ui.p.wrap(text, &st, r.w - 28.0);
        let w = lines.iter().map(|l| ui.p.text_width(l, &st)).fold(0.0, f32::max) + 28.0;
        let h = lines.len() as f32 * 20.0;
        let mut at = r.centered(r.w, h);
        ui.p.fill(r.centered(w, h + 8.0), 14.0, theme::FILM.alpha(0.75));
        for l in &lines {
            ui.p.text_in(at.take_top(20.0), Align::Center, l, &st);
        }
    }
}

/// How the singer means to sing the lines: a wave under the ruler that swells
/// towards the word each of them is about, with a thread down to it.
fn intent(p: &mut Painter, s: &Scene, geo: &Geo, plan: &Intent) {
    let g = geo.grid;
    if plan.amount <= 0.0 || g.h < 90.0 {
        return;
    }
    let h = (g.h * 0.12).clamp(18.0, 40.0);
    let base = g.y + h + 4.0;
    let mut order: Vec<(&Note, Idea)> = s.notes.iter().zip(&plan.ideas).filter_map(|(n, i)| Some((n, (*i)?))).collect();
    order.sort_by_key(|(n, _)| (n.start, std::cmp::Reverse(n.key)));
    // A chord is sung as one.
    order.dedup_by_key(|(n, _)| n.start);
    let y = |i: Idea| base - h * (0.5 + 0.115 * i.db() * plan.amount.min(1.4)).clamp(0.06, 1.0);
    let line = s.hue.base;
    let mut from = 0;
    while from < order.len() {
        let to = (from + 1..order.len()).find(|k| order[*k].1.begins().is_some()).unwrap_or(order.len());
        let of = &order[from..to];
        from = to;
        let (x0, x1) = (geo.px(of[0].0.start), geo.px(of[of.len() - 1].0.end()));
        if x1 < g.x || x0 > g.right() {
            continue;
        }
        // Through the middle of every note, level where it is.
        let mut knots = vec![vec2(x0, base)];
        knots.extend(of.iter().map(|(n, i)| vec2(geo.px(n.start + n.len / 2), y(*i))));
        knots.push(vec2(x1, base));
        let mut wave = Vec::with_capacity(8 * knots.len());
        for w in knots.windows(2) {
            let steps = (((w[1].x - w[0].x) / 3.0) as usize).clamp(1, 24);
            wave.extend((0..steps).map(|k| {
                let t = k as f32 / steps as f32;
                vec2(w[0].x + t * (w[1].x - w[0].x), w[0].y + t * t * (3.0 - 2.0 * t) * (w[1].y - w[0].y))
            }));
        }
        wave.push(vec2(x1, base));
        p.area(&wave, base, line.alpha(0.26), line.alpha(0.02));
        p.polyline(&wave, Stroke::new(1.25, line.alpha(0.7)));
        if let Some(deep) = of[0].1.begins() {
            // The breath before it, as singers write it.
            p.text(x0 - 7.0, base - 2.0, "’", &theme::strong().size(10.0 + 5.0 * deep).color(theme::BONE_DIM));
        }
        for (n, i) in of.iter().filter(|(_, i)| i.is_point()).take(1) {
            let c = vec2(geo.px(n.start + n.len / 2), y(*i));
            if let Some(r) = geo.note(n, 0).filter(|r| r.y > c.y) {
                p.line(c, vec2(c.x, r.y), Stroke::new(1.0, line.alpha(0.35)).dashed(2.0, 4.0));
            }
            p.with_glow(0.6, |p| p.circle(c, 2.6, s.hue.bright));
        }
    }
}

fn word_style(row_h: f32) -> TextStyle {
    theme::strong().size((row_h - 3.0).clamp(10.0, 13.0))
}

fn fits(p: &mut Painter, note: Rect, word: &str, st: &TextStyle) -> bool {
    p.text_width(word, st) <= note.w - 8.0
}

/// Rows: the scale's tones are lighter, its root carries a line of light.
fn rows(p: &mut Painter, s: &Scene, geo: &Geo) {
    let g = geo.grid;
    let h = geo.row_h();
    p.fill(g, 0.0, theme::FILM.alpha(0.5));
    let scale = harmony::has_scale(s.key);
    for row in geo.visible_rows() {
        let r = rect(g.x, geo.row_y(row), g.w, h);
        match geo.rows {
            Rows::Sounds(_) => {
                p.fill(r.inset_xy(0.0, 0.5), 0.0, theme::BONE.alpha(if row % 2 == 0 { 0.028 } else { 0.016 }));
            }
            Rows::Keys(_) => {
                let k = row as u8;
                let sung = s.sounding(k);
                let light = if scale { s.key.contains(sung) } else { !is_black(sung) };
                if light {
                    p.fill(r, 0.0, theme::BONE.alpha(0.05));
                }
                if scale && sung % 12 == s.key.root {
                    p.fill(r, 0.0, s.hue.base.alpha(0.06));
                }
                let octave = k.is_multiple_of(12);
                if octave || (k % 12 == 5 && h > 9.0) || h > 15.0 {
                    let c = if octave { theme::EDGE } else { theme::EDGE.alpha(0.35) };
                    p.hline(g.x, g.right(), r.bottom(), p.hair(), c);
                }
            }
        }
    }
}

/// Empty cells of the drum grid, in groups of a beat.
fn steps(p: &mut Painter, s: &Scene, geo: &Geo) {
    let (from, to) = geo.visible();
    let step = geo.cell.max(1);
    let w = (step as f64 * geo.x.scale) as f32;
    if w < 7.0 {
        return;
    }
    let (a, b) = s.window();
    let first = (from.max(a) + s.base()).div_euclid(step) * step - s.base();
    let mut t = first;
    while t < to.min(b) {
        let beat = (t + s.base()).div_euclid(s.beat);
        let strong = beat % 2 == 0;
        let down = (t + s.base()) % s.beat == 0;
        let x = geo.px(t);
        for row in geo.visible_rows() {
            let r = rect(x + 1.0, geo.row_y(row) + 2.0, w - 2.0, geo.row_h() - 4.0);
            let c = theme::BONE.alpha(if strong { 0.055 } else { 0.032 } + if down { 0.02 } else { 0.0 });
            p.fill(r, 2.5, c);
        }
        t += step;
    }
}

/// Bars, beats, and the grid's steps while there is room for them.
fn lines(p: &mut Painter, s: &Scene, geo: &Geo, step: Tick) {
    let g = geo.grid;
    let (from, to) = geo.visible();
    let px = |t: Tick| (t as f64 * geo.x.scale) as f32;
    let fine = if px(step) >= 7.0 && s.bar % step == 0 {
        step
    } else if px(s.beat) >= 9.0 {
        s.beat
    } else {
        s.bar * [1, 2, 4, 8, 16, 32].into_iter().find(|n| px(s.bar) * *n as f32 >= 20.0).unwrap_or(64)
    };
    let base = s.base();
    let drums = geo.rows.drums();
    let mut t = (from + base).div_euclid(fine) * fine;
    while t < to + base {
        let (c, w) = match t {
            t if t % s.bar == 0 => (theme::BONE_FAINT.alpha(0.75), 1.0),
            t if t % s.beat == 0 => (theme::EDGE, p.hair()),
            _ => (theme::EDGE.alpha(if drums { 0.0 } else { 0.5 }), p.hair()),
        };
        p.vline(geo.px(t - base), g.y, g.bottom(), w, c);
        t += fine;
    }
}

/// Darken what the clip doesn't play and mark where the loop comes round.
fn bounds(p: &mut Painter, s: &Scene, geo: &Geo) {
    let g = geo.grid;
    let (a, b) = s.window();
    let shade = theme::FILM.alpha(0.62);
    let (xa, xb) = (geo.px(a), geo.px(b));
    if xa > g.x {
        p.fill(rect(g.x, g.y, xa - g.x, g.h), 0.0, shade);
        p.vline(xa, g.y, g.bottom(), 1.0, s.hue.dim);
    }
    if xb < g.right() {
        let x = xb.max(g.x);
        p.fill(rect(x, g.y, g.right() - x, g.h), 0.0, shade);
        p.vline(xb, g.y, g.bottom(), 1.0, s.hue.dim);
    }
    if let Some(l) = s.period() {
        let (from, to) = geo.visible();
        for t in s.repeats(from - 1, to) {
            let x = geo.px(t);
            let line = Stroke::new(1.0, s.hue.dim).dashed(4.0, 4.0);
            p.line(vec2(x, g.y), vec2(x, g.bottom()), line);
        }
        let x = geo.px(l).max(g.x);
        if x < xb {
            p.fill(rect(x, g.y, (xb - x).min(g.right() - x), g.h), 0.0, theme::FILM.alpha(0.28));
        }
    }
}

/// A note: a bar of light, as bright as it is loud.
fn bar(p: &mut Painter, r: Rect, hue: Hue, n: &Note, m: Mark, drums: bool) {
    let radius = (r.h * 0.3).min(3.0);
    if m.ghost {
        let k = 0.10 + 0.22 * n.vel;
        if n.muted {
            return;
        }
        let body = hit_shape(r, n.vel, drums);
        p.with_glow(m.lit * 1.1, |p| p.fill(body, radius, hue.base.alpha(k + 0.6 * m.lit)));
        return;
    }
    if n.muted || m.lost {
        let edge = if m.picked { theme::DYE } else { hue.dim.alpha(if m.lost { 0.55 } else { 0.9 }) };
        p.plate(r, radius, hue.base.alpha(0.05), 1.0, edge);
        if n.muted {
            let y = r.center().y;
            p.line(vec2(r.x + 3.0, y), vec2(r.right() - 3.0, y), Stroke::new(1.0, hue.dim).dashed(2.0, 3.0));
        }
        return;
    }
    let body = hit_shape(r, n.vel, drums);
    let fill = level(hue, n.vel).mix(hue.bright, 0.8 * m.lit);
    if drums && body.h < r.h {
        p.fill(r, radius, hue.base.alpha(0.13));
    }
    if m.picked {
        p.stroke(r.inset(-1.5), radius + 1.5, 1.5, theme::DYE);
    }
    let glow = 0.12 + 0.3 * n.vel * n.vel + 1.5 * m.lit;
    // Struck bright, ringing out towards the end.
    let tail = fill.mix(hue.ink, if drums { 0.2 } else { 0.28 } * (1.0 - m.lit));
    let paint = if drums { Paint::vertical(fill, tail) } else { Paint::horizontal(fill, tail) };
    p.lit_fill(body, radius, paint, glow);
    if !drums && r.w > 6.0 {
        // The strike: where the note begins there is most light.
        let edge = rect(r.x, r.y, 2.0, r.h);
        p.fill(edge, innards_ui::Radii::left(radius), hue.bright.alpha(0.5 + 0.5 * n.vel));
    }
}

/// Drum hits fill their cell from below, as high as they are loud.
fn hit_shape(r: Rect, vel: f32, drums: bool) -> Rect {
    if !drums {
        return r;
    }
    let h = (r.h * (0.22 + 0.78 * vel)).max(3.0);
    rect(r.x, r.bottom() - h, r.w, h)
}

/// The colour of a loudness.
pub fn level(hue: Hue, vel: f32) -> Color {
    let up = ((vel - 0.12) / 0.7).clamp(0.0, 1.0);
    let c = hue.ink.mix(hue.dim, (vel * 2.0 + 0.3).min(1.0)).mix(hue.base, up);
    c.mix(hue.bright, ((vel - 0.8) / 0.2).clamp(0.0, 1.0) * 0.5)
}

/// Glides: a ramp from the note before into the one that is slid to.
fn slides(p: &mut Painter, s: &Scene, geo: &Geo, now: f64) {
    for n in s.notes.iter().filter(|n| n.slide && !n.muted) {
        let before = |m: &&Note| m.start < n.start && !m.muted && m.end() >= n.start - PPQ;
        let from = s.notes.iter().filter(before).max_by_key(|m| (m.start, m.end()));
        let (Some(from), Some(to)) = (from, geo.note(n, 0)) else { continue };
        let Some(a) = geo.note(from, 0) else { continue };
        let x0 = a.right().min(to.x).max(a.x) - 3.0;
        let x1 = to.x + (to.w * 0.3).clamp(5.0, 26.0);
        if x1 < geo.grid.x || x0 > geo.grid.right() {
            continue;
        }
        let (start, end) = (vec2(x0 - 8.0, a.center().y), vec2(x1, to.center().y));
        let mid = (start.x + end.x) * 0.5;
        let curve: Vec<Vec2> = (0..=20)
            .map(|i| innards_ui::gfx::cubic(start, vec2(mid, start.y), vec2(mid, end.y), end, i as f32 / 20.0))
            .collect();
        let w = (geo.row_h() * 0.34).clamp(2.0, 6.0);
        let lit = light(now, n, 0);
        let c = level(s.hue, from.vel.min(n.vel)).mix(s.hue.bright, lit);
        p.with_glow(0.4 + lit, |p| p.polyline(&curve, Stroke::new(w, c.alpha(0.75)).to(s.hue.bright.alpha(0.95))));
    }
}
