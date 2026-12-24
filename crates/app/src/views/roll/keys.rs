//! What stands beside the grid: a keyboard, or the names of the drums.

use innards_song::{Note, note_name};
use innards_ui::theme;
use innards_ui::widgets::{Button, is_black};
use innards_ui::{Align, Cursor, Icon, Id, Paint, Rect, Response, Sense, Tip, Ui, rect, vec2};

use super::draw::light;
use super::scene::{Geo, Rows, Scene};
use super::sounds::Sound;
use super::tools::Tool;
use super::{Plan, Roll};
use crate::desk::Desk;
use crate::notes::{Pick, harmony};

impl Roll {
    pub(super) fn keys(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, geo: &Geo, plan: &Plan, place: Id) {
        let r = plan.keys;
        let id = ui.id("keys");
        let resp = ui.interact(id, r, Sense::CLICK | Sense::DRAG_NOW | Sense::SCROLL);
        ui.name("keys", r);
        self.keys_scroll(ui, id, geo, place);
        self.play_keys(ui, desk, s, geo, &resp, r);
        if resp.double_clicked
            && let Some(k) = geo.key_at(resp.pointer.y)
        {
            self.set_pick(s.notes.iter().enumerate().filter(|(_, n)| n.key == k).map(|(i, _)| i).collect());
        }
        if resp.hovered {
            ui.set_cursor(Cursor::Pointer);
        }
        let lit = self.sounding(desk, s);
        ui.clip(r, 0.0, |ui| match &geo.rows {
            Rows::Keys(_) => self.keyboard(ui, s, geo, r, &lit),
            Rows::Sounds(sounds) => self.heads(ui, desk, s, geo, r, &lit, sounds),
        });
        if let Rows::Sounds(sounds) = &geo.rows {
            self.row_menu(ui, desk, s, geo, &resp, sounds);
        }
    }

    /// Light of each written key: from the clip, from playing, from auditions.
    fn sounding(&self, desk: &Desk, s: &Scene) -> [f32; 128] {
        let mut lit = [0.0f32; 128];
        let written = |k: usize| (k as i32 - s.clip.transpose as i32).clamp(0, 127) as usize;
        if desk.sel.track == Some(s.track.id) {
            for (k, v) in desk.held.iter().enumerate().filter(|(_, v)| **v > 0.0) {
                lit[written(k)] = 0.5 + 0.5 * v;
            }
        }
        for k in desk.auditions(s.track.id) {
            lit[written(k as usize)] = 1.0;
        }
        if desk.playing() {
            let now = desk.now() - s.base() as f64;
            let (a, b) = s.window();
            if now >= a as f64 && now < b as f64 {
                let at = s.period().map_or(now, |p| now.rem_euclid(p as f64));
                for n in s.notes.iter().filter(|n| s.is_heard(n)) {
                    let l = &mut lit[n.key as usize & 127];
                    *l = l.max(light(at, n, 0));
                }
            }
        }
        lit
    }

    fn play_keys(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, geo: &Geo, resp: &Response, r: Rect) {
        let key = if resp.held { geo.key_at(resp.pointer.y.clamp(r.y, r.bottom() - 1.0)) } else { None };
        let sound = |k: u8| s.sounding(k);
        if let Some(old) = self.keyed.filter(|k| Some(*k) != key) {
            desk.let_go(s.track.id, sound(old));
            self.keyed = None;
        }
        let Some(key) = key else { return };
        if self.keyed.is_none() {
            // Further out on the key is louder.
            let vel = (0.45 + 0.55 * (resp.pointer.x - r.x) / r.w).clamp(0.3, 1.0);
            let hear = std::mem::replace(&mut self.prefs.hear, true);
            self.play(desk, s, &Note { key, vel, ..Default::default() }, 0.2);
            self.prefs.hear = hear;
            self.keyed = Some(key);
            self.tools.set_row(key);
        }
        desk.sustain(s.track.id, sound(key), 0.1);
        ui.request_redraw();
    }

    /// On the keys, ⌘-scroll and pinch change the height of the rows.
    fn keys_scroll(&mut self, ui: &mut Ui, id: Id, geo: &Geo, place: Id) {
        let (d, pinch) = (ui.scroll_on(id), ui.pinch_on(id));
        if d.y == 0.0 && pinch == 1.0 {
            return;
        }
        let which = geo.rows.drums() as usize;
        let Some(look) = self.looks.get_mut(&place) else { return };
        look.goal = None;
        let y = geo.grid.bottom() - ui.scroll_point(geo.grid).y;
        let zoom = ui.mods().cmd || ui.mods().alt;
        look.y[which].zoom_at(y, pinch * if zoom { (d.y * 0.006).exp() } else { 1.0 });
        if !zoom {
            look.y[which].scroll(-d.y);
        }
        ui.request_redraw();
    }

    fn keyboard(&self, ui: &mut Ui, s: &Scene, geo: &Geo, r: Rect, lit: &[f32; 128]) {
        let h = geo.row_h();
        let hover = ui.pointer().filter(|p| geo.grid.contains(*p) || r.contains(*p)).map(|p| geo.row_at(p.y));
        let scale = harmony::has_scale(s.key);
        let p = &mut ui.p;
        let ivory = theme::BONE.mix(theme::PLATE, 0.5);
        let shade = theme::BONE.mix(theme::PLATE, 0.68);
        p.fill(r, 0.0, Paint::horizontal(shade, ivory));
        let short = (r.w * 0.6).round();
        // White keys reach halfway under their black neighbours.
        for row in geo.visible_rows().filter(|k| !is_black(*k as u8)) {
            let k = row as u8;
            let up = if k < 127 && is_black(k + 1) { h * 0.5 } else { 0.0 };
            let down = if k > 0 && is_black(k - 1) { h * 0.5 } else { 0.0 };
            let y = geo.row_y(row);
            let key = rect(r.x, y - up, r.w, h + up + down);
            let l = lit[k as usize];
            if l > 0.0 {
                p.with_glow(0.8 * l, |p| p.fill(key.inset_xy(0.0, 0.5), 1.5, s.hue.base.alpha(l.min(1.0))));
            } else if hover == Some(row) {
                p.fill(key, 0.0, theme::BONE.alpha(0.3));
            }
            p.hline(r.x, r.right(), key.bottom(), 1.0, theme::FILM.alpha(0.55));
        }
        for row in geo.visible_rows().filter(|k| is_black(*k as u8)) {
            let k = row as u8;
            let key = rect(r.x, geo.row_y(row) + 0.5, short, h - 1.0);
            let l = lit[k as usize];
            p.fill(key, innards_ui::Radii::right(2.0), Paint::horizontal(theme::FILM, theme::PLATE_HI));
            if l > 0.0 {
                p.with_glow(0.8 * l, |p| p.fill(key, innards_ui::Radii::right(2.0), s.hue.base.alpha(l.min(1.0))));
            } else if hover == Some(row) {
                p.fill(key, innards_ui::Radii::right(2.0), theme::BONE.alpha(0.22));
            }
        }
        // The song's scale as a row of studs beside the grid, its root lit.
        if scale {
            for row in geo.visible_rows() {
                let sung = s.sounding(row as u8);
                if !s.key.contains(sung) {
                    continue;
                }
                let root = sung % 12 == s.key.root;
                let c = vec2(r.right() - 5.0, geo.row_y(row) + h * 0.5);
                if root {
                    p.circle(c, 2.6, s.hue.dim);
                    p.circle(c, 1.7, s.hue.bright);
                } else {
                    p.circle(c, 1.3, theme::FILM.alpha(0.6));
                }
            }
        }
        for row in geo.visible_rows() {
            let k = row as u8;
            let named = k.is_multiple_of(12) || hover == Some(row);
            if !named || (h < 8.0 && hover != Some(row)) {
                continue;
            }
            let c = if is_black(k) && hover == Some(row) { theme::BONE } else { theme::FILM };
            let st = theme::number().size(10.0).color(c);
            let line = rect(r.x, geo.row_y(row) + h * 0.5 - 7.0, r.w - 10.0, 14.0);
            let right = is_black(k);
            let area = if right { rect(r.x + 4.0, line.y, short - 6.0, 14.0) } else { line };
            p.text_in(area, if right { Align::Left } else { Align::Right }, &s.key.note_name(k), &st);
        }
        p.fill(rect(r.x, r.y, 5.0, r.h), 0.0, Paint::horizontal(theme::FILM.alpha(0.55), theme::FILM.alpha(0.0)));
    }

    // ---- drums ------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn heads(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, geo: &Geo, r: Rect, lit: &[f32; 128], sounds: &[Sound]) {
        let h = geo.row_h();
        let used = |k: u8| s.notes.iter().any(|n| n.key == k);
        // While a button is held the row still counts as under the pointer.
        let at = ui.pointer().filter(|p| r.contains(*p) && !ui.any_popup_open());
        for row in geo.visible_rows() {
            let Some(sound) = sounds.get(row as usize) else { continue };
            let key = sound.key;
            let line = rect(r.x, geo.row_y(row), r.w, h);
            let l = lit[key as usize & 127];
            let resp = ui.interact(ui.id(("head", key)), line, Sense::HOVER);
            ui.name(&sound.name, line);
            let (off, alone) = (is_muted(s, key), is_solo(s, key));
            let over = at.is_some_and(|p| line.contains(p));
            ui.p.fill(line.inset_xy(0.0, 0.5), 0.0, theme::PLATE.alpha(if over { 0.95 } else { 0.7 }));
            if l > 0.0 {
                let glow = Paint::horizontal(s.hue.base.alpha(0.45 * l), s.hue.base.alpha(0.0));
                ui.p.fill(line.inset_xy(0.0, 0.5), 0.0, glow);
            }
            // The pad.
            let pad = rect(line.x + 7.0, line.center().y - 5.0, 10.0, 10.0);
            let c = if off { theme::EDGE } else if used(key) { s.hue.dim } else { theme::EDGE };
            ui.p.with_glow(1.2 * l, |p| p.fill(pad, 2.5, c.mix(s.hue.bright, l)));
            let c = if off { theme::BONE_FAINT } else if used(key) { theme::BONE } else { theme::BONE_DIM };
            let buttons = over || off || alone;
            let room = rect(line.x + 24.0, line.y, line.w - if buttons { 68.0 } else { 28.0 }, h);
            ui.p.text_in(room, Align::Left, &sound.name, &theme::body().size(12.0).color(c));
            if buttons {
                let size = (h - 4.0).min(18.0);
                let solo_at = rect(line.right() - 21.0, line.center().y - size * 0.5, 18.0, size);
                let mute_at = solo_at.translate(vec2(-20.0, 0.0));
                if Button::new("S").id(("solo", key)).on(alone).hue(s.hue).tip("Solo row", "Mute the other rows of this clip.").show(ui, solo_at).clicked {
                    self.solo_row(desk, s, key, !alone);
                }
                if Button::new("M").id(("mute", key)).on(off).hue(theme::NEUTRAL).tip("Mute row", "").show(ui, mute_at).clicked {
                    self.mute_row(desk, s, key, !off);
                }
            }
            if h > 14.0 {
                ui.p.hline(line.x, line.right(), line.bottom(), ui.p.hair(), theme::EDGE.alpha(0.5));
            }
            if !buttons {
                ui.tooltip(&resp, || Tip::new(sound.name.as_str()).value(note_name(key)).text("Click to play, double-click to select its hits."));
            }
        }
    }

    fn row_menu(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, geo: &Geo, resp: &Response, sounds: &[Sound]) {
        if resp.secondary_clicked {
            self.menu_row = geo.key_at(resp.pointer.y);
        }
        let Some(sound) = sounds.iter().find(|s| Some(s.key) == self.menu_row) else { return };
        let key = sound.key;
        let (off, alone) = (is_muted(s, key), is_solo(s, key));
        ui.context_menu(resp, |m| {
            m.heading(&sound.name);
            if m.item("Select hits") {
                let these = s.notes.iter().enumerate().filter(|(_, n)| n.key == key);
                self.set_pick(these.map(|(i, _)| i).collect());
            }
            m.submenu("Fill", |m| {
                for (text, every) in [("Every step", 1), ("Every 2nd step", 2), ("Every 4th step", 4), ("Off beats", -4)] {
                    if m.item(text) {
                        self.fill_row(desk, s, key, every);
                    }
                }
            });
            if m.item("Even rhythm") {
                self.keep_tool(desk);
                self.tools.set_row(key);
                self.set_pick(Pick::new());
                self.open_tool(desk, Tool::Rhythm);
            }
            m.separator();
            if m.check("Mute row", off) {
                self.mute_row(desk, s, key, !off);
            }
            if m.check("Solo row", alone) {
                self.solo_row(desk, s, key, !alone);
            }
            m.separator();
            if m.item_with(Icon::Trash, "Clear row", "") {
                let mut p = self.phrase(s);
                p.retain(|_, n| n.key != key);
                self.put(desk, "Clear row", None, p);
            }
        });
    }

    pub(super) fn mute_row(&mut self, desk: &mut Desk, s: &Scene, key: u8, on: bool) {
        let mut p = self.phrase(s);
        p.notes.iter_mut().filter(|n| n.key == key).for_each(|n| n.muted = on);
        self.put(desk, if on { "Mute row" } else { "Unmute row" }, None, p);
    }

    pub(super) fn solo_row(&mut self, desk: &mut Desk, s: &Scene, key: u8, on: bool) {
        let mut p = self.phrase(s);
        let known = self.soloed.take().filter(|(clip, _)| *clip == s.id);
        if on {
            p.notes.iter_mut().for_each(|n| n.muted = n.key != key);
            // From one row to another it is still what there was before both.
            let going_on = s.notes.iter().any(|n| is_solo(s, n.key));
            self.soloed = known.filter(|_| going_on).or_else(|| Some((s.id, s.notes.clone())));
        } else {
            // What was muted before is again.
            let was = known.map(|k| k.1).unwrap_or_default();
            let same = |a: &Note, b: &Note| (a.start, a.len, a.key) == (b.start, b.len, b.key);
            p.notes.iter_mut().for_each(|n| n.muted = was.iter().any(|w| same(w, n) && w.muted));
        }
        self.put(desk, if on { "Solo row" } else { "Unsolo row" }, None, p);
    }

    /// A hit every `every` steps, or between them if negative.
    fn fill_row(&mut self, desk: &mut Desk, s: &Scene, key: u8, every: i64) {
        let step = desk.grid.step;
        let (a, b) = s.focus();
        let by = every.abs() * step;
        let mut p = self.phrase(s);
        p.pick = Pick::new();
        p.retain(|_, n| n.key != key || n.start < a || n.start >= b);
        let first = a + if every < 0 { by / 2 } else { 0 };
        let vel = self.prefs.vel;
        let starts = (0..).map(|i| first + i * by).take_while(|t| *t < b);
        p.add(starts.map(|start| Note { start, len: step, key, vel, ..Default::default() }).collect::<Vec<_>>());
        self.put(desk, "Fill row", None, p);
    }
}

fn is_muted(s: &Scene, key: u8) -> bool {
    let mut hits = s.notes.iter().filter(|n| n.key == key).peekable();
    hits.peek().is_some() && hits.all(|n| n.muted)
}

/// Only this row is heard.
fn is_solo(s: &Scene, key: u8) -> bool {
    let mut others = s.notes.iter().filter(|n| n.key != key).peekable();
    others.peek().is_some() && others.all(|n| n.muted) && s.notes.iter().any(|n| n.key == key && !n.muted)
}
