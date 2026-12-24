//! The zones over the keyboard, and the keyboard.

use innards_dsp::Zone;
use innards_engine::Event;
use innards_song::note_name;
use innards_ui::theme;
use innards_ui::widgets::is_black;
use innards_ui::{Align, Cursor, Icon, Rect, Sense, Tip, Ui, Vec2, rect};

use super::{Scene, Zones};
use crate::desk::Desk;
use crate::parts::payload::SamplePayload;
use crate::parts::pick::Wish;
use crate::parts::sample_name;
use crate::parts::zones::{self, At, Seat};

/// Between two layers that touch: exactly on the line, both would sound.
pub const STEP: f32 = 0.001;
/// This close to an edge, it is the edge that is taken.
const GRIP: f32 = 6.0;

/// What moves while dragging: each side of a zone, or all of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sides {
    left: bool,
    right: bool,
    top: bool,
    bottom: bool,
}

impl Sides {
    fn any(self) -> bool {
        self.left || self.right || self.top || self.bottom
    }
    fn cursor(self) -> Cursor {
        match (self.left || self.right, self.top || self.bottom) {
            (true, false) => Cursor::ResizeX,
            (false, true) => Cursor::ResizeY,
            (true, true) => Cursor::Move,
            _ => Cursor::Grab,
        }
    }
}

pub struct Drag {
    zone: usize,
    sides: Sides,
    was: Zone,
    /// Key and strength where it was taken.
    from: (f32, f32),
    moved: bool,
}

/// Keys across, strength up.
#[derive(Clone, Copy)]
pub(super) struct Grid {
    pub r: Rect,
    pub range: (u8, u8),
}

impl Grid {
    pub fn key_w(&self) -> f32 {
        self.r.w / (self.range.1 - self.range.0 + 1) as f32
    }
    pub fn x(&self, key: f32) -> f32 {
        self.r.x + (key - self.range.0 as f32) * self.key_w()
    }
    fn y(&self, v: f32) -> f32 {
        self.r.bottom() - self.r.h * v
    }
    pub fn at(&self, p: Vec2) -> (f32, f32) {
        ((p.x - self.r.x) / self.key_w() + self.range.0 as f32, (self.r.bottom() - p.y) / self.r.h)
    }
    pub fn key(&self, p: Vec2) -> u8 {
        self.at(p).0.floor().clamp(self.range.0 as f32, self.range.1 as f32) as u8
    }
    pub fn zone(&self, z: &Zone) -> Rect {
        let (x, y) = (self.x(z.lo as f32), self.y(z.vel_hi));
        rect(x, y, self.x(z.hi as f32 + 1.0) - x, (self.y(z.vel_lo) - y).max(3.0))
    }
}

fn grip(r: Rect, p: Vec2) -> Sides {
    let (gx, gy) = (GRIP.min(r.w / 4.0), GRIP.min(r.h / 4.0));
    Sides { left: p.x < r.x + gx, right: p.x > r.right() - gx, top: p.y < r.y + gy, bottom: p.y > r.bottom() - gy }
}

/// The zone after its sides, or all of it, went `keys` and `v` further.
fn dragged(was: &Zone, sides: Sides, keys: f32, v: f32, others: &[Zone], snap: f32) -> Zone {
    let mut z = was.clone();
    let keys = keys.round() as i32;
    let key = |k: u8, lo: i32, hi: i32| (k as i32 + keys).clamp(lo, hi) as u8;
    if !sides.any() {
        let by = keys.clamp(-(was.lo as i32), 127 - was.hi as i32);
        (z.lo, z.hi) = ((was.lo as i32 + by) as u8, (was.hi as i32 + by) as u8);
        // A drum sounds as it is on its key, wherever that is. What is played
        // across keys stays in tune.
        if was.lo == was.hi {
            z.root = was.root + by as f32;
        }
        let v = v.clamp(-was.vel_lo, 1.0 - was.vel_hi);
        if v.abs() > 0.02 {
            (z.vel_lo, z.vel_hi) = (was.vel_lo + v, was.vel_hi + v);
        }
        return z;
    }
    let one = was.lo == was.hi && was.root == was.lo as f32;
    if sides.left {
        z.lo = key(was.lo, 0, was.hi as i32);
    }
    if sides.right {
        z.hi = key(was.hi, was.lo as i32, 127);
    }
    if one {
        z.root = was.root;
    }
    let round = |v: f32| (v * 100.0).round() / 100.0;
    let near = |v: f32, edges: Vec<f32>| {
        let near = edges.into_iter().filter(|e| (e - v).abs() < snap);
        near.min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs())).unwrap_or(round(v))
    };
    // Not thinner than this, unless it was.
    let least = 0.02f32.min(was.vel_hi - was.vel_lo).max(0.0);
    let beside: Vec<&Zone> = others.iter().filter(|o| o.lo <= z.hi && o.hi >= z.lo).collect();
    if sides.top {
        let edges = beside.iter().map(|o| o.vel_lo - STEP).filter(|e| *e > 0.0).collect();
        z.vel_hi = near(was.vel_hi + v, edges).clamp((was.vel_lo + least).min(1.0), 1.0);
    }
    if sides.bottom {
        let edges = beside.iter().map(|o| o.vel_hi + STEP).filter(|e| *e < 1.0).collect();
        z.vel_lo = near(was.vel_lo + v, edges).clamp(0.0, (was.vel_hi - least).max(0.0));
    }
    z
}

impl Zones {
    fn grid(&self, r: Rect) -> Grid {
        Grid { r, range: self.range }
    }

    /// The zone at a point: the chosen one first, then whatever is on top.
    fn under(&self, g: &Grid, s: &Scene, p: Vec2) -> Option<usize> {
        let on = |i: &usize| g.zone(&s.zones[*i]).contains(p);
        self.chosen.filter(on).or_else(|| (0..s.zones.len()).rev().find(on))
    }

    pub(super) fn map(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, r: Rect) {
        let g = self.grid(r);
        let hair = ui.p.hair();
        ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.5), hair, theme::EDGE);
        for k in g.range.0..=g.range.1 {
            if is_black(k) {
                ui.p.fill(rect(g.x(k as f32), r.y + 1.0, g.key_w(), r.h - 2.0), 0.0, theme::FILM.alpha(0.45));
            }
            if k % 12 == 0 && k > g.range.0 {
                ui.p.vline(g.x(k as f32), r.y, r.bottom(), hair, theme::EDGE);
            }
        }
        let id = ui.id("zone map");
        let resp = ui.interact(id, r, Sense::CLICK | Sense::DRAG_NOW);
        ui.name("zone map", r);
        let p = resp.pointer;
        let hit = self.under(&g, s, p).filter(|_| resp.hovered || resp.held);
        if resp.pressed {
            self.drag = hit.map(|i| {
                let sides = grip(g.zone(&s.zones[i]), p);
                Drag { zone: i, sides, was: s.zones[i].clone(), from: g.at(p), moved: false }
            });
            if self.chosen != hit {
                self.chosen = hit;
            }
            self.stroke += 1;
        }
        let sides = match (&self.drag, hit) {
            (Some(d), _) => Some(d.sides),
            (None, Some(i)) => Some(grip(g.zone(&s.zones[i]), p)),
            _ => None,
        };
        if let Some(sides) = sides {
            ui.set_cursor(if self.drag.is_some() && !sides.any() { Cursor::Grabbing } else { sides.cursor() });
        }
        self.pull(ui, desk, s, &g, p, resp.held);
        if resp.clicked && self.drag.as_ref().is_none_or(|d| !d.moved) {
            self.next_below(ui, s, &g, p);
        }
        if !resp.held {
            self.drag = None;
        }
        for pass in [false, true] {
            for (i, z) in s.zones.iter().enumerate().filter(|(i, _)| (self.chosen == Some(*i)) == pass) {
                self.draw(ui, s, &g, i, z, hit == Some(i));
            }
        }
        self.drops(ui, desk, s, &g);
        // One that was just added is only there in the next frame.
        let menu_on = self.chosen.filter(|i| *i < s.zones.len());
        let near = menu_on.map(|i| ui.p.to_window().apply_rect(g.zone(&s.zones[i])));
        ui.context_menu(&resp, |m| {
            let (Some(i), Some(near)) = (menu_on, near) else {
                m.heading("Click a zone first");
                return;
            };
            if m.item_with(Icon::Waveform, "Replace sound…", "") {
                desk.pick = Some(Wish { to: s.sampler.at(At::Zone(i)), near });
            }
            m.separator();
            if m.item("Split into soft and hard") {
                self.split_by_strength(desk, s, i);
            }
            if m.item("Add one that takes turns") {
                self.take_turns(desk, s, i);
            }
            m.separator();
            if m.item_with(Icon::Trash, "Remove zone", "del") {
                self.remove(desk, s, i);
            }
        });
        if let Some(z) = hit.filter(|_| self.drag.is_none()).and_then(|i| s.zones.get(i)) {
            ui.tooltip(&resp, || Tip::new(sample_name(&z.sample)).value(keys(z)).text("Drag it to other keys, or its edges to make it wider. Drop a sound on it to swap it, or right-click."));
        }
    }

    fn pull(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, g: &Grid, p: Vec2, held: bool) {
        let Some(d) = self.drag.as_mut().filter(|_| held) else { return };
        if ui.key_pressed(innards_ui::Key::Escape) {
            ui.consume_key(innards_ui::Key::Escape);
            if std::mem::take(&mut d.moved) {
                desk.abort();
            }
            self.drag = None;
            return;
        }
        let at = g.at(p);
        let mut others = s.zones.clone();
        others.remove(d.zone.min(others.len().saturating_sub(1)));
        let new = dragged(&d.was, d.sides, at.0 - d.from.0, at.1 - d.from.1, &others, 6.0 / g.r.h);
        d.moved |= new != d.was;
        let (i, name) = (d.zone, if d.sides.any() { "Resize zone" } else { "Move zone" });
        if d.moved && s.zones.get(i) != Some(&new) {
            self.change(desk, s, i, name, |z| *z = new);
        }
        ui.request_redraw();
    }

    /// Clicking again goes through zones that share a place.
    fn next_below(&mut self, ui: &mut Ui, s: &Scene, g: &Grid, p: Vec2) {
        let all: Vec<usize> = (0..s.zones.len()).filter(|i| g.zone(&s.zones[*i]).contains(p)).collect();
        let last = ui.state::<Option<usize>>(ui.id("clicked zone"));
        let again = *last == self.chosen && self.chosen.is_some();
        *last = self.chosen;
        if let Some(at) = all.iter().position(|i| Some(*i) == self.chosen).filter(|_| again && all.len() > 1) {
            self.chosen = Some(all[(at + 1) % all.len()]);
            *ui.state::<Option<usize>>(ui.id("clicked zone")) = self.chosen;
        }
    }

    fn draw(&self, ui: &mut Ui, s: &Scene, g: &Grid, i: usize, z: &Zone, hover: bool) {
        let r = g.zone(z).inset(0.75);
        let on = self.chosen == Some(i);
        let lit = self.lit.get(i).copied().unwrap_or(0.0);
        let k = if on { 0.4 } else if hover { 0.28 } else { 0.18 };
        ui.p.fill(r, 3.0, theme::PLATE_HI.mix(s.hue.base, k + 0.35 * lit).alpha(if on { 1.0 } else { 0.85 }));
        let edge = if on { s.hue.bright } else { s.hue.base.alpha(0.55) };
        ui.p.with_glow(lit, |p| p.stroke(r, 3.0, if on { 1.5 } else { 0.75 } + lit, edge));
        if cfg!(test) {
            ui.name(&format!("zone {i}"), r);
        }
        // Several in one place: which of them this is.
        let same = |o: &&Zone| (o.lo, o.hi) == (z.lo, z.hi) && o.vel_lo == z.vel_lo && o.vel_hi == z.vel_hi;
        let count = s.zones.iter().filter(same).count();
        let turn = s.zones[..i].iter().filter(same).count();
        let mut name = if s.kit { crate::parts::drums::called(z.lo, &z.sample) } else { sample_name(&z.sample) };
        if count > 1 {
            name = format!("{name}, {} of {count}", turn + 1);
        }
        let st = theme::small().size(theme::T_TINY).color(if on { theme::BONE } else { theme::BONE.alpha(0.75) });
        ui.p.with_clip(r, 0.0, |p| {
            let area = r.inset_xy(4.0, 3.0);
            if r.w > 26.0 && r.h > 14.0 {
                p.paragraph(area, Align::Left, &name, &st);
            }
        });
    }

    fn drops(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, g: &Grid) {
        let target = ui.drop_target::<SamplePayload>("zone drop", g.r);
        let p = ui.pointer().unwrap_or(target.pointer);
        let files = ui.files_hovering() && g.r.contains(p);
        let seat = |z: &Self| -> Seat {
            let at = match z.under(g, s, p) {
                Some(i) => At::Zone(i),
                None => At::Gap(g.key(p), (g.at(p).1.clamp(0.0, 1.0) * 100.0) as u8),
            };
            s.sampler.at(at)
        };
        if target.over.is_some() || files {
            let r = match seat(self).at {
                At::Zone(i) => g.zone(&s.zones[i]),
                _ => rect(g.x(g.key(p) as f32), g.r.y, g.key_w(), g.r.h),
            };
            ui.p.fill(r, 3.0, theme::DYE.alpha(0.15));
            ui.p.stroke(r, 3.0, 1.5, theme::DYE);
        }
        let mut done = false;
        if let Some(sound) = target.dropped.and_then(|d| zones::known(desk, &d.0)) {
            zones::put(desk, &seat(self), &[sound]);
            done = true;
        }
        let files = ui.files_dropped_on(g.r, zones::may_be_sound);
        if !files.is_empty() {
            zones::put_files(desk, &seat(self), &files);
            done = true;
        }
        if done {
            let on = |c: &innards_dsp::Config| c.zones.iter().rposition(|z| z.lo == g.key(p) && z.lo == z.hi);
            self.chosen = self.under(g, s, p).or_else(|| s.sampler.config(&desk.p).and_then(on));
        }
    }

    /// Keys as wide as the columns above them, to play and to see the root.
    pub(super) fn keys(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, r: Rect) {
        let g = self.grid(r);
        let id = ui.id("zone keys");
        let resp = ui.interact(id, r, Sense::CLICK | Sense::DRAG_NOW);
        ui.name("zone keys", r);
        let over = (resp.hovered || resp.held).then(|| g.key(resp.pointer));
        let down = over.filter(|_| resp.held);
        if self.down != down {
            self.let_go(desk, s.track);
            if let Some(k) = down {
                let v = 0.2 + 0.8 * ((resp.pointer.y - r.y) / r.h).clamp(0.0, 1.0);
                desk.studio.live(s.track, Event::on(k, v));
            }
            self.down = down;
        }
        let zone = self.chosen.and_then(|i| s.zones.get(i));
        let hair = ui.p.hair();
        for k in g.range.0..=g.range.1 {
            let c = rect(g.x(k as f32), r.y, g.key_w(), r.h).inset_xy(0.5, 0.0);
            let lit = s.zones.iter().zip(&self.lit).filter(|(z, _)| z.lo == z.hi && z.lo == k).map(|l| *l.1).fold(0.0, f32::max);
            let lit = if self.down == Some(k) { 1.0 } else { lit };
            let fill = if is_black(k) { theme::FILM } else { theme::BONE.alpha(0.14) };
            let fill = if over == Some(k) { fill.mix(theme::BONE.alpha(0.3), 0.5) } else { fill };
            ui.p.plate(c, 2.0, fill.mix(s.hue.base, 0.8 * lit), hair, theme::BONE_FAINT.alpha(0.5));
            if zone.is_some_and(|z| (z.lo..=z.hi).contains(&k)) {
                ui.p.fill(rect(c.x, c.y, c.w, 3.0), 0.0, s.hue.bright);
            }
            if zone.is_some_and(|z| z.root.round() == k as f32) {
                ui.p.circle(innards_ui::vec2(c.center().x, c.bottom() - 24.0), 3.0, s.hue.bright);
            }
            if k % 12 == 0 {
                let st = theme::number().size(theme::T_TINY).color(theme::BONE_DIM);
                ui.p.text_in(rect(c.x - 10.0, c.bottom() - 15.0, c.w + 20.0, 12.0), Align::Center, &note_name(k), &st);
            }
        }
        if let Some(k) = over {
            ui.tooltip(&resp, || Tip::new(note_name(k)).text("Click to play, harder towards the front. The dot is the key at which the chosen sound has its own pitch."));
        }
    }
}

/// "C2" or "C2 to B3".
pub fn keys(z: &Zone) -> String {
    if z.lo == z.hi { note_name(z.lo) } else { format!("{} to {}", note_name(z.lo), note_name(z.hi)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_a_zone() {
        let z = Zone { lo: 36, hi: 36, root: 36.0, vel_lo: 0.0, vel_hi: 0.5, ..Default::default() };
        let all = Sides::default();
        let d = dragged(&z, all, 2.2, 0.0, &[], 0.02);
        assert_eq!((d.lo, d.hi, d.root, d.vel_hi), (38, 38, 38.0, 0.5));
        // Notes that go across the keys stay in tune.
        let wide = Zone { lo: 40, hi: 50, root: 45.0, ..z.clone() };
        let d = dragged(&wide, all, -60.0, 0.9, &[], 0.02);
        assert_eq!((d.lo, d.hi, d.root, d.vel_lo, d.vel_hi), (0, 10, 45.0, 0.5, 1.0));
        // Sides stop at each other, and touch a layer without lying over it.
        let left = Sides { left: true, ..all };
        assert_eq!(dragged(&wide, left, 90.0, 0.0, &[], 0.02).lo, 50);
        let top = Sides { top: true, ..all };
        let above = Zone { vel_lo: 0.7, vel_hi: 1.0, ..z.clone() };
        assert_eq!(dragged(&z, top, 0.0, 0.19, &[above], 0.02).vel_hi, 0.7 - STEP);
        assert_eq!(dragged(&z, top, 0.0, 0.194, &[], 0.02).vel_hi, 0.69);
        // A very thin one at either end can be taken by its edges.
        let bottom = Sides { bottom: true, ..all };
        let (loud, soft) = (Zone { vel_lo: 0.99, vel_hi: 1.0, ..z.clone() }, Zone { vel_lo: 0.0, vel_hi: 0.01, ..z.clone() });
        for (thin, sides) in [(&loud, top), (&loud, bottom), (&soft, top), (&soft, bottom)] {
            let d = dragged(thin, sides, 0.0, 0.0, &[], 0.02);
            assert!((d.vel_lo - thin.vel_lo).abs() < 1e-3 && (d.vel_hi - thin.vel_hi).abs() < 1e-3, "{d:?}");
        }
    }
}
