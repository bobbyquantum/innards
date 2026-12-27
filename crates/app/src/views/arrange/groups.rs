//! Groups of tracks: a title above them, or one strip instead of them all.

use innards_song::{Group, PPQ, Project, Track, TrackKind};
use innards_ui::theme;
use innards_ui::widgets::{Button, Menu, MenuRow, Meter};
use innards_ui::{Align, Cursor, Icon, Mods, Sense, Tip, Ui, rect};

use super::acts::{self, Act};
use super::gesture::{Gesture, place_of, place_of_group};
use super::heads::dye_id;
use super::layout::{Class, GroupRow, INDENT, Layout, Time};
use super::ops::{self, is_bus};
use super::{Arrange, Named, Scene, track_id};
use crate::desk::{Desk, id_of};
use crate::parts::{groups as shared, hue_of};

impl Arrange {
    /// The tracks that are picked: the selected one, and those with it.
    pub(super) fn picked(&self, desk: &Desk) -> Vec<u64> {
        let plain = |t: &u64| desk.p.track(*t).is_some_and(|t| !is_bus(t)) && *t != innards_song::MASTER;
        match desk.sel.track {
            Some(t) if self.picked.contains(&t) => self.picked.iter().copied().filter(plain).collect(),
            t => t.into_iter().filter(plain).collect(),
        }
    }

    /// Pick a track besides those that are: with ⇧ all up to it, with ⌘ only
    /// it. Returns false if it is to be selected as usual.
    pub(super) fn pick(&mut self, m: Mods, desk: &mut Desk, t: &Track) -> bool {
        let mut now = self.picked(desk);
        self.picked.clear();
        if t.kind == TrackKind::Bus || t.id == innards_song::MASTER || now.is_empty() || !(m.shift || m.cmd) {
            return false;
        }
        if m.shift {
            let order: Vec<u64> = self.layout.rows.iter().filter(|r| r.class == Class::Track).map(|r| r.track).collect();
            let at = |id: u64| order.iter().position(|o| *o == id);
            let (Some(a), Some(b)) = (desk.sel.track.and_then(at), at(t.id)) else { return false };
            now = order[a.min(b)..=a.max(b)].to_vec();
        } else if let Some(i) = now.iter().position(|o| *o == t.id) {
            if now.len() > 1 {
                now.remove(i);
            }
        } else {
            now.push(t.id);
        }
        // One of them is always the selected one.
        if desk.sel.track.is_none_or(|s| !now.contains(&s)) {
            desk.select_track(now[0]);
        }
        self.picked = now;
        true
    }

    pub(super) fn group_act(&mut self, ui: &mut Ui, desk: &mut Desk, act: Act) {
        let picked = self.picked(desk);
        match act {
            Act::GroupTracks => {
                self.picked.clear();
                if let Some(id) = desk.edit("Group tracks", |p| ops::make_group(p, &picked)) {
                    self.group_act(ui, desk, Act::RenameGroup(id));
                }
            }
            Act::IntoGroup(g) => desk.edit(if g.is_some() { "Move to group" } else { "Take out of the group" }, |p| ops::into_group(p, &picked, g)),
            Act::Member(t, g) => {
                let inside = desk.p.track(t).is_some_and(|t| t.group == Some(g));
                desk.edit(if inside { "Take out of the group" } else { "Move to group" }, |p| ops::into_group(p, &[t], Some(g).filter(|_| !inside)));
            }
            Act::FoldGroup(g) => {
                let on = desk.p.group(g).is_some_and(|g| !g.folded);
                desk.fold_group(g, on);
            }
            Act::FoldGroups => {
                let on = desk.p.groups.iter().any(|g| !g.folded);
                for g in desk.p.groups.iter().map(|g| g.id).collect::<Vec<_>>() {
                    desk.fold_group(g, on);
                }
            }
            Act::RenameGroup(g) => {
                if let Some(name) = desk.p.group(g).map(|g| g.name.clone()) {
                    self.start_rename(ui, Named::Group(g), name);
                }
            }
            Act::Ungroup(g) => desk.edit("Ungroup", |p| {
                p.groups.retain(|o| o.id != g);
                p.tidy_groups();
            }),
            _ => {}
        }
    }

    /// Part of the menu of a track.
    pub(super) fn grouping_rows(&self, m: &mut Menu, desk: &Desk, t: &Track, out: &mut Option<Act>) {
        m.separator();
        let n = self.picked(desk).len();
        let text = if n > 1 { format!("Group these {n} tracks") } else { "New group with this track".into() };
        acts::row(m, out, Act::GroupTracks, &text, true);
        if !desk.p.groups.is_empty() {
            m.submenu("Move to group", |m| {
                for g in &desk.p.groups {
                    acts::check(m, out, Act::IntoGroup(Some(g.id)), &g.name, t.group == Some(g.id));
                }
                m.separator();
                acts::check(m, out, Act::IntoGroup(None), "No group", t.group.is_none());
            });
        }
    }

    // ---- left of the lanes ---------------------------------------------------------

    pub(super) fn group_heads(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, lay: &Layout) {
        for row in &lay.groups {
            if row.bottom >= lay.heads.y && row.main.y <= lay.heads.bottom()
                && let Some(g) = p.group(row.id)
            {
                self.group_head(ui, desk, p, lay, row, g);
            }
        }
    }

    fn group_head(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, lay: &Layout, row: &GroupRow, g: &Group) {
        let hue = theme::hue(g.hue);
        let r = rect(lay.heads.x, row.main.y, lay.heads.w, row.main.h);
        let resp = ui.interact(track_id(ui, g.id, "group"), r, Sense::CLICK | Sense::DRAG);
        ui.name(&format!("group {}", g.name), r);
        let held = matches!(self.gesture, Some(Gesture::MoveGroup { group, .. }) if group == g.id);
        let h = ui.animate_bool(resp.id.with("over"), resp.hovered);
        ui.p.fill(r, 0.0, theme::PLATE_HI.alpha(0.28 + 0.25 * h + if held { 0.4 } else { 0.0 }));
        ui.p.fill(r, 0.0, innards_ui::Paint::horizontal(hue.base.alpha(0.16), hue.base.alpha(0.02)));
        let band = if self.narrow { INDENT * 0.5 } else { INDENT };
        ui.p.fill(rect(r.x, r.bottom(), band, (row.bottom - r.bottom()).max(0.0)), 0.0, hue.base.alpha(0.2));
        ui.p.fill(rect(r.x, r.y + 1.0, 3.0, row.bottom - r.y - 2.0), 0.0, hue.base.alpha(0.85));
        let hair = ui.p.hair();
        ui.p.hline(r.x, r.right(), r.bottom() - hair, hair, theme::EDGE);

        let mut x = r.inset_xy(0.0, if r.h > 40.0 { 6.0 } else { 3.0 });
        x.take_left(6.0);
        let members: Vec<&Track> = p.members(g.id).map(|t| &**t).collect();
        let icon = if g.folded { Icon::ChevronRight } else { Icon::ChevronDown };
        if self.narrow {
            x.take_right(3.0);
            let mut top = if x.h > 30.0 { x.take_top(17.0) } else { x };
            let at = top.take_left(14.0).center();
            ui.p.icon(icon, at, 11.0, hue.base);
            if !self.rename_here(ui, desk, Named::Group(g.id), top) {
                crate::parts::tight_name(ui, top, &g.name, &theme::strong().size(11.0));
            }
            if x.h > 14.0 && r.h > 36.0 {
                x.take_left(14.0);
                ui.p.text_in(x.take_top(14.0), Align::Left, &members.len().to_string(), &theme::number().size(10.0).color(theme::BONE_DIM));
            }
            if resp.clicked {
                self.group_act(ui, desk, Act::FoldGroup(g.id));
            }
        } else {
            x.take_right(6.0);
            let meter = x.take_right(7.0);
            Meter::new(id_of(&(g.id, "level"))).hue(hue).show(ui, meter, &shared::level(desk, g.id));
            x.take_right(8.0);
            let two = x.h > 34.0;
            let mut top = if two { x.take_top(22.0) } else { x };
            let at = top.take_left(18.0).centered(18.0, 18.0);
            let tip = if g.folded { "Show its tracks" } else { "Fold it to one strip" };
            let fold = Button::icon(icon).id((g.id, "fold group")).tip(tip, "").show(ui, at);
            ui.name(&format!("fold group {}", g.name), at);
            if fold.clicked {
                self.group_act(ui, desk, Act::FoldGroup(g.id));
            }
            top.take_left(4.0);
            shared::buttons(ui, desk, g, &mut top, if ui.is_touch() { 24.0 } else { 20.0 });
            let count = if members.len() == 1 { "1 track".to_string() } else { format!("{} tracks", members.len()) };
            let st = theme::small().size(10.5).color(theme::BONE_DIM);
            if two {
                x.take_left(22.0);
                ui.p.text_in(x.take_top(16.0), Align::Left, &count, &st);
            } else {
                let w = ui.p.text_width(&count, &st);
                if top.w > w + 60.0 {
                    ui.p.text_in(top.take_right(w + 6.0), Align::Left, &count, &st);
                }
            }
            if !self.rename_here(ui, desk, Named::Group(g.id), top) {
                crate::parts::tight_name(ui, top, &g.name, &theme::strong().size(12.5));
            }
            if resp.double_clicked {
                let act = if top.contains(resp.pointer) { Act::RenameGroup(g.id) } else { Act::FoldGroup(g.id) };
                self.group_act(ui, desk, act);
            }
            ui.tooltip(&resp, || Tip::new(&g.name).text("Tracks shown together. Drag it to move them all, or drag a track into it. What you hear stays the same."));
        }
        if resp.drag_started && self.gesture.is_none() {
            self.gesture = Some(Gesture::MoveGroup { group: g.id, to: place_of_group(&desk.p, g.id) });
        }
        if held && resp.held {
            ui.set_cursor(Cursor::Grabbing);
        }
        let (mut out, mut colour) = (None, false);
        ui.context_menu(&resp, |m| {
            acts::row(m, &mut out, Act::FoldGroup(g.id), if g.folded { "Unfold" } else { "Fold" }, true);
            acts::row(m, &mut out, Act::RenameGroup(g.id), "Rename", true);
            colour = m.row(MenuRow { text: "Colour…", hue: Some(hue), ..Default::default() });
            m.separator();
            // For fingers, which can't pick several.
            m.submenu("Tracks", |m| {
                for t in p.tracks.iter().filter(|t| !is_bus(t)) {
                    acts::check(m, &mut out, Act::Member(t.id, g.id), &t.name, t.group == Some(g.id));
                }
            });
            acts::row(m, &mut out, Act::Ungroup(g.id), "Ungroup", true);
        });
        if colour {
            self.dyeing = g.id;
            ui.open_popup(dye_id(), rect(resp.pointer.x, resp.pointer.y, 0.0, 0.0));
        }
        if let Some(a) = out {
            self.run(ui, desk, a);
        }
    }

    // ---- across the song -----------------------------------------------------------

    /// Clicks on the strips: below them there is no track to draw a clip on.
    pub(super) fn group_strips(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, lay: &Layout, time: &Time) {
        for row in &lay.groups {
            let r = row.main.intersect(lay.lanes);
            if r.is_empty() {
                continue;
            }
            let resp = ui.interact(track_id(ui, row.id, "strip"), r, Sense::CLICK | Sense::SCROLL);
            if resp.clicked {
                let at = self.grid(desk).snap(time.tick(resp.pointer.x) as innards_song::Tick).max(0);
                desk.locate(at);
            }
            if resp.double_clicked {
                self.group_act(ui, desk, Act::FoldGroup(row.id));
            }
            if let Some(g) = p.group(row.id).filter(|g| g.folded) {
                ui.tooltip(&resp, || {
                    let names: Vec<&str> = p.members(g.id).map(|t| t.name.as_str()).collect();
                    Tip::new(&g.name).text(format!("{}. Double-click to unfold.", names.join(", ")))
                });
            }
        }
    }

    /// Folded groups show the clips of all their tracks below each other, with
    /// every hit if there is room, or else how much is going on in each bar.
    pub(super) fn draw_groups(&self, ui: &mut Ui, s: &Scene, lay: &Layout, any_solo: bool) {
        let hair = ui.p.hair();
        for row in lay.groups.iter().filter(|g| g.main.intersects(lay.lanes)) {
            let Some(g) = s.p.group(row.id) else { continue };
            let r = row.main;
            ui.p.fill(r, 0.0, theme::hue(g.hue).base.alpha(0.05));
            ui.p.hline(r.x, r.right(), r.bottom() - hair, hair, theme::EDGE.alpha(0.8));
            if !row.folded {
                continue;
            }
            let all: Vec<&Track> = s.p.members(g.id).filter(|t| !t.clips.is_empty()).map(|t| &**t).collect();
            let body = r.inset_xy(0.0, 4.0);
            let h = (body.h / all.len().max(1) as f32).min(14.0);
            let top = body.center().y - h * all.len() as f32 * 0.5;
            // Less than this and single hits run into each other anyway.
            let close = s.time.width(PPQ) >= 8.0;
            let bar = s.p.bar();
            let step = (0..12).map(|i| bar << i).find(|t| s.time.width(*t) >= 4.0).unwrap_or(bar << 12);
            for (i, t) in all.into_iter().enumerate() {
                let hue = hue_of(t);
                let heard = !t.strip.mute && (!any_solo || t.strip.solo);
                let line = rect(r.x, top + h * i as f32, r.w, (h - if h > 3.0 { 1.0 } else { 0.25 }).max(0.75));
                for c in t.clips.iter().filter(|c| s.time.sees(c.start, c.end())) {
                    let k = if heard && !c.muted { 1.0 } else { 0.35 };
                    let at = rect(s.time.px(c.start), line.y, (s.time.width(c.len) - 0.75).max(0.75), line.h);
                    let notes = c.notes();
                    ui.p.fill(at, if h > 5.0 { 1.0 } else { 0.0 }, hue.base.alpha(k * if notes.is_some() { 0.2 } else { 0.7 }));
                    let Some(notes) = notes else { continue };
                    if !close {
                        let mut much = vec![0.0f32; ((c.len - 1).max(0) / step + 1) as usize];
                        for (a, _, n) in c.sounding() {
                            if let Some(m) = much.get_mut(((a - c.start).max(0) / step) as usize) {
                                *m += notes[n].vel;
                            }
                        }
                        // Sixteen loud hits in a bar are as bright as it gets.
                        let full = 16.0 * (step / bar) as f32;
                        for (i, m) in much.into_iter().enumerate().filter(|m| m.1 > 0.0) {
                            let (a, b) = (c.start + i as i64 * step, (c.start + (i as i64 + 1) * step).min(c.end()));
                            let cell = rect(s.time.px(a), line.y, (s.time.width(b - a) - 0.5).max(0.5), line.h);
                            ui.p.fill(cell, 0.0, hue.base.alpha(k * (0.12 + 0.68 * (m / full).min(1.0).sqrt())));
                        }
                        continue;
                    }
                    for (a, b, n) in c.sounding().into_iter().filter(|(a, b, _)| s.time.sees(*a, *b)) {
                        let w = (s.time.width(b - a) - 0.5).max(1.25);
                        ui.p.fill(rect(s.time.px(a), line.y, w, line.h), 0.0, hue.base.alpha(k * (0.45 + 0.55 * notes[n].vel)));
                    }
                }
            }
        }
    }
}

/// Where a dragged track goes at height `y`: its number among the tracks, and
/// the group. The upper half of a row is the place before it, the lower half
/// that after it, and what is in a group stays in it.
pub fn place_at(p: &Project, lay: &Layout, track: u64, y: f32) -> (usize, Option<u64>) {
    let like: Vec<&Track> = p.tracks.iter().filter(|t| !is_bus(t) && t.id != track).map(|t| &**t).collect();
    let now = (place_of(p, track).unwrap_or(0), p.track(track).and_then(|t| t.group));
    if let Some(g) = lay.groups.iter().find(|g| y >= g.main.y && y < g.main.bottom()) {
        let of = |t: &&Track| t.group == Some(g.id);
        let (Some(first), Some(last)) = (like.iter().position(of), like.iter().rposition(of)) else { return now };
        let u = (y - g.main.y) / g.main.h;
        return match g.folded {
            true if u < 0.25 => (first, None),
            true if u > 0.75 => (last + 1, None),
            true => (last + 1, Some(g.id)),
            false if u < 0.5 => (first, None),
            false => (first, Some(g.id)),
        };
    }
    let rows = || lay.rows.iter().filter(|r| r.class == Class::Track);
    let Some(row) = rows().find(|r| y >= r.main.y && y < r.bottom()) else {
        return if y < lay.lanes.y { (0, None) } else { (like.len(), None) };
    };
    let Some(i) = like.iter().position(|t| t.id == row.track) else { return now };
    let after = y > (row.main.y + row.bottom()) * 0.5;
    (i + after as usize, like[i].group)
}

/// How many tracks are above a dragged group at height `y`.
pub fn place_for(p: &Project, lay: &Layout, group: u64, y: f32) -> usize {
    let like: Vec<&Track> = p.tracks.iter().filter(|t| !is_bus(t) && t.group != Some(group)).map(|t| &**t).collect();
    // Other groups are passed as a whole.
    let others = lay.groups.iter().filter(|g| g.id != group).map(|g| ((g.main.y + g.bottom) * 0.5, p.members(g.id).count()));
    let single = lay.rows.iter().filter(|r| r.class == Class::Track && p.track(r.track).is_some_and(|t| t.group.is_none()));
    let single = single.map(|r| ((r.main.y + r.bottom()) * 0.5, 1));
    others.chain(single).filter(|(middle, _)| y > *middle).map(|x| x.1).sum::<usize>().min(like.len())
}
