//! The lower lane: how loud every note is, as stems to pull and paint.

use innards_song::{Note, Tick};
use innards_ui::theme;
use innards_ui::widgets::value_flag;
use innards_ui::{Align, Cursor, Id, Rect, Sense, Stroke, Tip, Ui, Vec2, rect, vec2};

use super::draw::{level, light};
use super::gesture::Act;
use super::scene::{Geo, Scene};
use super::{Plan, Roll};
use crate::desk::Desk;
use crate::notes::{Phrase, Pick};

const TOP: f32 = 9.0;
const REACH: f32 = 7.0;

fn y_of(r: Rect, vel: f32) -> f32 {
    r.bottom() - 2.0 - vel * (r.h - TOP - 2.0)
}
fn vel_at(r: Rect, y: f32) -> f32 {
    ((r.bottom() - 2.0 - y) / (r.h - TOP - 2.0)).clamp(0.01, 1.0)
}

impl Roll {
    pub(super) fn lane_input(&mut self, ui: &mut Ui, desk: &mut Desk, geo: &Geo, r: Rect, place: Id) {
        let Some(s) = Scene::of(&desk.p, self.clip) else { return };
        let id = ui.id("lane");
        let resp = ui.interact(id, r, Sense::CLICK | Sense::DRAG_NOW | Sense::SCROLL);
        ui.name("lane", r);
        self.pan(ui, id, &resp, geo, place, false);
        let at = resp.pointer;
        if resp.pressed {
            match self.head_at(&s, geo, r, at) {
                Some(i) if !ui.mods().shift => {
                    if !self.pick().contains(&i) {
                        self.set_pick(Pick::from([i]));
                    }
                    self.begin(Act::LaneHead, "Change velocity", &s, geo, at);
                    self.play(desk, &s, &s.notes[i].clone(), 0.2);
                }
                _ if ui.mods().shift => self.begin(Act::LaneLine, "Draw velocities", &s, geo, at),
                _ => self.begin(Act::Lane { last: at }, "Draw velocities", &s, geo, at),
            }
        }
        if resp.dragging || resp.pressed {
            self.pull_lane(ui, desk, &s, geo, r, at);
        }
        if resp.released {
            self.finish(desk, &s);
        }
        if resp.hovered || resp.held {
            let head = matches!(self.hold.as_ref().map(|h| &h.act), Some(Act::LaneHead));
            let head = head || self.head_at(&s, geo, r, at).is_some();
            ui.set_cursor(if head { Cursor::ResizeY } else { Cursor::Crosshair });
        }
        if !resp.held && self.hold.is_none() {
            let over = self.head_at(&s, geo, r, at).map(|i| s.notes[i].vel);
            ui.tooltip(&resp, || {
                let tip = Tip::new("Velocity").text("Drag a note's head, or paint over many. Hold ⇧ for a straight line.");
                over.map_or(tip.clone(), |v| tip.value(format!("{:.0} %", v * 100.0)))
            });
        }
    }

    /// The stem whose head is under `at`: a picked one rather than others.
    fn head_at(&self, s: &Scene, geo: &Geo, r: Rect, at: Vec2) -> Option<usize> {
        if !r.contains(at) {
            return None;
        }
        let far = |n: &Note| (vec2(geo.px(n.start) + 1.0, y_of(r, n.vel)) - at).len();
        let near = s.notes.iter().enumerate().filter(|(_, n)| far(n) < REACH);
        near.min_by(|a, b| {
            let other = |i: usize| !self.pick().contains(&i);
            other(a.0).cmp(&other(b.0)).then(far(a.1).total_cmp(&far(b.1)))
        })
        .map(|(i, _)| i)
    }

    fn pull_lane(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, geo: &Geo, r: Rect, to: Vec2) {
        let Some(h) = &mut self.hold else { return };
        let flag = |ui: &mut Ui, x: f32, v: f32| {
            value_flag(ui, vec2(x, y_of(r, v) - 6.0), &format!("{:.0} %", v * 100.0));
        };
        match h.act.clone() {
            Act::LaneHead => {
                let mut p = h.before.clone();
                p.louder((h.at.y - to.y) / (r.h - TOP - 2.0));
                let v = p.picked().map(|n| n.vel).fold(0.0, f32::max);
                let x = p.picked().map(|n| geo.px(n.start)).fold(f32::MAX, |a, b| if (b - to.x).abs() < (a - to.x).abs() { b } else { a });
                self.show_hold(desk, p);
                flag(ui, x.clamp(r.x, r.right()), v);
            }
            Act::Lane { last } => {
                h.act = Act::Lane { last: to };
                let mut p = Phrase::new(s.notes.to_vec(), h.before.pick.clone());
                line(&mut p, s, geo, r, last, to);
                self.show_hold(desk, p);
                flag(ui, to.x.clamp(r.x, r.right()), vel_at(r, to.y));
            }
            Act::LaneLine => {
                let (from, mut p) = (h.at, h.before.clone());
                line(&mut p, s, geo, r, from, to);
                self.show_hold(desk, p);
                ui.p.with_layer(1, |p| {
                    let y = |v: Vec2| v.y.clamp(r.y + TOP, r.bottom() - 2.0);
                    p.line(vec2(from.x, y(from)), vec2(to.x, y(to)), Stroke::new(1.0, theme::DYE).dashed(4.0, 3.0));
                });
                flag(ui, to.x.clamp(r.x, r.right()), vel_at(r, to.y));
            }
            _ => {}
        }
    }

    pub(super) fn draw_lane(&mut self, ui: &mut Ui, desk: &Desk, s: &Scene, geo: &Geo, plan: &Plan) {
        let r = plan.lane;
        let now = if desk.playing() { desk.now() - s.base() as f64 } else { f64::MIN };
        let pick = self.pick();
        ui.clip(r, 0.0, |ui| {
            let p = &mut ui.p;
            p.fill(r, 0.0, theme::FILM.alpha(0.55));
            for (v, k) in [(1.0, 0.5), (0.5, 0.3)] {
                p.hline(r.x, r.right(), y_of(r, v), p.hair(), theme::EDGE.alpha(k));
            }
            let (from, to) = geo.visible();
            let bar = (s.bar as f64 * geo.x.scale) as f32;
            let every = [1, 4, 16, 64].into_iter().find(|n| bar * *n as f32 > 9.0).unwrap_or(256) * s.bar;
            let mut t = (from + s.base()).div_euclid(every) * every;
            while t < to + s.base() {
                p.vline(geo.px(t - s.base()), r.y, r.bottom(), p.hair(), theme::EDGE);
                t += every;
            }
            // Many notes on little room get thinner stems.
            let seen = s.notes.iter().filter(|n| n.start < to && n.end() > from).count();
            let room = r.w / (seen.max(1) as f32);
            // Dense ones step back behind their heads, which say the loudness.
            let body = (room / 6.0).clamp(0.2, 1.0);
            let (head, wide) = ((room * 0.5).clamp(1.0, 3.0), (room * 0.4).clamp(0.75, 2.0));
            let mut stem = |n: &Note, shift: Tick, on: bool, ghost: bool| {
                let x = geo.px(n.start + shift);
                let len = (n.len as f64 * geo.x.scale) as f32;
                if x > r.right() + 4.0 || x + len < r.x - 4.0 {
                    return;
                }
                let y = y_of(r, n.vel);
                let lit = light(now, n, shift);
                // With a choice made, the lane is about the chosen.
                let quiet = if ghost { 0.22 } else if pick.is_empty() || on { 1.0 } else { 0.35 };
                let c = level(s.hue, n.vel).mix(s.hue.bright, lit);
                let c = if n.muted { theme::BONE_FAINT } else { c }.alpha(quiet);
                if !geo.rows.drums() && len > 5.0 {
                    p.hline(x, x + (len - 2.0).max(0.0), y, 1.0, c.alpha(0.35 * quiet));
                }
                let glow = if room < 3.0 { lit } else { 0.25 + lit };
                p.with_glow(glow * quiet, |p| p.fill(rect(x, y, wide, r.bottom() - y), 0.5 * wide, c.alpha(quiet * if on { 1.0 } else { body })));
                if !ghost {
                    p.circle(vec2(x + 0.5 * wide, y), if on { 3.0 } else { head }, if on { s.hue.bright } else { c });
                    if on {
                        p.ring(vec2(x + 1.0, y), 5.0, 1.5, theme::DYE);
                    }
                }
            };
            for shift in s.repeats(from - s.period().unwrap_or(0), to) {
                s.notes.iter().filter(|n| s.is_heard(n)).for_each(|n| stem(n, shift, false, true));
            }
            for on in [false, true] {
                let these = s.notes.iter().enumerate().filter(|(i, _)| pick.contains(i) == on);
                these.for_each(|(_, n)| stem(n, 0, on, false));
            }
        });
        let h = plan.lane_head;
        let st = theme::small().size(if plan.small { 10.0 } else { 10.5 });
        ui.p.text_in(rect(h.x + if plan.small { 4.0 } else { 8.0 }, h.y + 4.0, h.w - 5.0, 14.0), Align::Left, "Velocity", &st);
        if h.h > 60.0 && !plan.small {
            let st = theme::number().size(10.0).color(theme::BONE_FAINT);
            for (v, t) in [(1.0, "100"), (0.5, "50")] {
                let y = y_of(r, v);
                if y > h.y + 24.0 || v < 1.0 {
                    ui.p.text_in(rect(h.x, y - 7.0, h.w - 6.0, 14.0), Align::Right, t, &st);
                }
            }
        }
    }
}

/// Give the notes between two points of the lane the loudness of the line
/// from one to the other.
fn line(p: &mut Phrase, s: &Scene, geo: &Geo, r: Rect, a: Vec2, b: Vec2) {
    let (a, b) = if a.x <= b.x { (a, b) } else { (b, a) };
    let (lo, hi) = (geo.tick(a.x - 3.0), geo.tick(b.x + 3.0));
    let only = !p.pick.is_empty();
    let vel = |t: Tick| {
        let k = if b.x - a.x > 0.5 { ((geo.px(t) - a.x) / (b.x - a.x)).clamp(0.0, 1.0) } else { 1.0 };
        vel_at(r, a.y + (b.y - a.y) * k)
    };
    for (i, n) in p.notes.iter_mut().enumerate() {
        if only && !p.pick.contains(&i) {
            continue;
        }
        let at = std::iter::once(0).chain(s.repeats(lo - s.period().unwrap_or(0), hi)).map(|d| n.start + d);
        if let Some(t) = at.into_iter().find(|t| (lo..=hi).contains(t)) {
            n.vel = vel(t);
        }
    }
}
