//! Bars, the clip's ends and its loop, above the grid.

use innards_song::Tick;
use innards_ui::theme;
use innards_ui::{Align, Cursor, Id, Rect, Sense, Tip, Ui, rect, vec2};

use super::gesture::{Act, Hold};
use super::scene::{Geo, Scene, span, position};
use super::{Plan, Roll};
use crate::desk::{Desk, id_of};

const GRIP: f32 = 7.0;

impl Roll {
    pub(super) fn ruler_input(&mut self, ui: &mut Ui, desk: &mut Desk, geo: &Geo, r: Rect, place: Id) {
        let Some(s) = Scene::of(&desk.p, self.clip) else { return };
        let id = ui.id("ruler");
        let resp = ui.interact(id, r, Sense::CLICK | Sense::DRAG_NOW | Sense::SCROLL);
        ui.name("ruler", r);
        self.pan(ui, id, geo, place, false);
        let (a, b) = s.window();
        let near = |t: Tick| (geo.px(t) - resp.pointer.x).abs() < GRIP + geo.slack;
        let top = resp.pointer.y < r.y + r.h * 0.42;
        let grip = match s.period() {
            Some(l) if near(l) && (top || !near(b)) => Some(Act::LoopEnd),
            _ if near(b) => Some(Act::ClipEnd),
            _ if near(a) => Some(Act::ClipStart),
            _ => None,
        };
        if resp.pressed
            && let Some(act) = grip.clone()
        {
            let name = if act == Act::LoopEnd { "Change loop" } else { "Change clip length" };
            self.begin(act, name, &s, geo, resp.pointer);
        }
        let free = ui.mods().cmd;
        let pulling = self.hold.as_ref().filter(|h| matches!(h.act, Act::ClipEnd | Act::ClipStart | Act::LoopEnd));
        if resp.dragging && pulling.is_some() {
            self.pull_end(desk, &s, geo, resp.pointer.x, free);
        } else if (resp.pressed || resp.dragging) && pulling.is_none() {
            let t = self.snap(desk, &s, geo.tick(resp.pointer.x), free) + s.base();
            if t.max(0) != desk.cursor {
                desk.locate(t);
            }
        }
        if resp.released {
            self.finish(desk, &s);
        }
        if grip.is_some() || pulling_cursor(&self.hold) {
            if resp.hovered || resp.held {
                ui.set_cursor(Cursor::ResizeX);
            }
        } else if resp.hovered {
            ui.set_cursor(Cursor::Pointer);
        }
        let tip = match grip {
            Some(Act::LoopEnd) => Tip::new("Loop").value(span(s.period().unwrap_or(0), s.bar)).text("Drag to change how much of the clip repeats."),
            Some(Act::ClipEnd) => Tip::new("Clip end").value(span(s.clip.len, s.bar)).text("Drag to make the clip longer or shorter."),
            Some(_) => Tip::new("Clip start").text("Drag to begin the clip earlier or later."),
            None => Tip::new("Song position").text("Click to move the playhead. ⌘-scroll or pinch to zoom."),
        };
        if !resp.held {
            ui.tooltip(&resp, || tip);
        }
        ui.context_menu(&resp, |m| {
            if m.check("Loop the contents", s.period().is_some()) {
                self.toggle_loop(desk, &s);
            }
        });
    }

    /// Repeat the first bars that have notes, or stop repeating.
    pub(super) fn toggle_loop(&mut self, desk: &mut Desk, s: &Scene) {
        let id = s.id;
        let last = s.notes.iter().map(|n| n.start + 1).max().unwrap_or(1);
        let l = ((last + s.bar - 1) / s.bar * s.bar).min(s.clip.len).max(s.beat);
        let new = if s.period().is_some() { None } else { Some(l) };
        desk.edit("Loop clip", |p| {
            if let Some(c) = p.clip_mut(id) {
                c.loop_len = new;
            }
        });
    }

    fn pull_end(&mut self, desk: &mut Desk, s: &Scene, geo: &Geo, x: f32, free: bool) {
        let Some(h) = &self.hold else { return };
        let (act, name, key) = (h.act.clone(), h.name, h.key);
        let t = self.snap(desk, s, geo.tick(x), free);
        let (a, b) = s.window();
        let least = if free { 60 } else { desk.grid.step.max(60) };
        let (mut c, was) = ((*s.clip).clone(), (s.clip.start, s.clip.len, s.clip.offset, s.clip.loop_len));
        match act {
            Act::ClipEnd => c.len = (t - a).max(least),
            Act::ClipStart => {
                // Not before the song or the first of the contents. Clips can
                // be shorter than a step of the grid.
                let least = least.min(c.len);
                let t = t.clamp((a - c.start).max(0), b - least);
                (c.start, c.offset, c.len) = (c.start + t - a, t, b - t);
            }
            Act::LoopEnd => c.loop_len = Some(t.max(least)),
            _ => return,
        }
        if (c.start, c.len, c.offset, c.loop_len) == was {
            return;
        }
        let id = s.id;
        desk.drag(name, id_of(&(key, "end")), |p| {
            if let Some(clip) = p.clip_mut(id) {
                (clip.start, clip.len, clip.offset, clip.loop_len) = (c.start, c.len, c.offset, c.loop_len);
            }
        });
        if let Some(h) = &mut self.hold {
            h.changed = true;
        }
    }

    pub(super) fn draw_ruler(&mut self, ui: &mut Ui, s: &Scene, geo: &Geo, plan: &Plan) {
        let r = plan.ruler;
        let base = s.base();
        let (from, to) = geo.visible();
        let (a, b) = s.window();
        let hue = s.hue;
        ui.clip(rect(r.x, r.y, r.w, r.h + 1.0), 0.0, |ui| {
            let p = &mut ui.p;
            // The clip as a strip of film, the part that repeats lit.
            let span = |a: Tick, b: Tick| rect(geo.px(a), r.y, geo.px(b) - geo.px(a), r.h);
            p.fill(span(a, b), 0.0, hue.base.alpha(0.06));
            let brace = |p: &mut innards_ui::Painter, a: Tick, b: Tick, c, h: f32| {
                let s = span(a, b);
                p.fill(rect(s.x, r.y, s.w, h), h * 0.5, c);
            };
            match s.period() {
                Some(l) => {
                    p.with_glow(0.3, |p| brace(p, a.min(l), l, hue.base, 3.0));
                    let ends = s.repeats(from - l, to).map(|t| (t.max(a), (t + l).min(b))).filter(|(a, b)| a < b);
                    for (i, (x, y)) in ends.enumerate() {
                        let k = if i % 2 == 0 { 0.7 } else { 0.5 };
                        brace(p, x + 40, y, hue.dim.alpha(k), 2.0);
                    }
                }
                None => p.with_glow(0.25, |p| brace(p, a, b, hue.base, 2.0)),
            }
            let px = |t: Tick| (t as f64 * geo.x.scale) as f32;
            let step = if px(s.beat) >= 46.0 {
                s.beat
            } else {
                s.bar * [1, 2, 4, 8, 16, 32].into_iter().find(|n| px(s.bar) * *n as f32 >= 26.0).unwrap_or(64)
            };
            let mut t = (from + base).div_euclid(step) * step;
            while t < to + base {
                let x = geo.px(t - base);
                let whole = t.rem_euclid(s.bar) == 0;
                let inside = (a..b).contains(&(t - base));
                let tick = if whole { r.h * 0.5 } else { 4.0 };
                p.vline(x, r.bottom() - tick, r.bottom(), p.hair(), theme::BONE_FAINT);
                if t >= 0 {
                    let text = if whole {
                        (t / s.bar + 1).to_string()
                    } else {
                        format!("{}.{}", t.div_euclid(s.bar) + 1, t.rem_euclid(s.bar) / s.beat + 1)
                    };
                    let c = match (whole, inside) {
                        (true, true) => theme::BONE,
                        (_, true) => theme::BONE_DIM.alpha(0.85),
                        _ => theme::BONE_FAINT,
                    };
                    let st = theme::number().size(if whole { 11.0 } else { 10.0 }).color(c);
                    p.text(x + 5.0, r.bottom() - 5.5, &text, &st);
                }
                t += step;
            }
            // Handles at the ends.
            for t in [Some(a).filter(|a| geo.px(*a) > r.x), Some(b), s.period().filter(|l| *l < b)].into_iter().flatten() {
                let x = geo.px(t);
                p.fill(rect(x - 1.5, r.y, 3.0, r.h * 0.6), 1.5, if t == b || t == a { hue.bright } else { hue.base });
            }
        });
        if let Some(Hold { act, .. }) = &self.hold {
            let at = match act {
                Act::ClipEnd => Some((b, span(s.clip.len, s.bar))),
                Act::ClipStart => Some((a, position(a + base, s.bar, s.beat))),
                Act::LoopEnd => s.period().map(|l| (l, span(l, s.bar))),
                _ => None,
            };
            if let Some((t, text)) = at {
                innards_ui::widgets::value_flag(ui, vec2(geo.px(t), r.y - 2.0), &text);
            }
        }
        // What the corner tells: the key the rows are lit in.
        let c = plan.corner.inset_xy(8.0, 0.0);
        let text = match s.clip.transpose {
            0 if geo.rows.drums() => "Sounds".to_string(),
            0 if crate::notes::harmony::has_scale(s.key) && !plan.small => s.key.name(),
            0 => String::new(),
            t => format!("{t:+} st"),
        };
        let st = theme::small().size(10.0);
        ui.p.text_in(c, Align::Left, &text, &st);
    }
}

fn pulling_cursor(h: &Option<Hold>) -> bool {
    h.as_ref().is_some_and(|h| matches!(h.act, Act::ClipEnd | Act::ClipStart | Act::LoopEnd))
}
