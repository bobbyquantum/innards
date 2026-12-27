//! Track heads: name, mute, solo, record, volume, pan, level. Below them the
//! heads of automation lanes.

use innards_song::{MASTER, Project, Target, Track, TrackKind};
use innards_ui::theme;
use innards_ui::widgets::{Button, HuePicker, Knob, Level, Meter, Slider, TextField, TextStatus, Unit, ValueRange};
use innards_ui::{Align, Cursor, Icon, Id, Placement, Rect, Response, Sense, Tip, Ui, rect, vec2};

use super::acts::{self, Act};
use super::gesture::{Gesture, sort_markers};
use super::lanes::{self, Grab, LaneAct};
use super::input::Hit;
use super::layout::{Class, DEFAULT_H, INDENT, Layout, Row};
use super::{Arrange, Named, track_id};
use crate::desk::{Desk, Dock, id_of};
use crate::parts::{hue_of, track_icon};

/// Width of heads that only have a name.
pub(super) const NARROW: f32 = 76.0;

fn icon_of(t: &Track) -> Icon {
    if t.id == MASTER { Icon::Speaker } else { track_icon(t) }
}

pub(crate) const HEAR: &str = if innards_host::WEB {
    "Your microphone, live. Wear headphones, or it hears the speakers too. The settings say whether it goes through the devices of the track."
} else {
    "Your microphone, live through the devices of this track. Wear headphones, or it hears the speakers too."
};

impl Arrange {
    pub(super) fn heads(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, lay: &Layout) {
        let all = lay.heads.union(Rect { w: lay.heads.w, x: lay.heads.x, ..lay.floor });
        ui.p.fill(all, 0.0, theme::PLATE.alpha(0.7));
        ui.interact(ui.id("heads"), all, Sense::CLICK | Sense::SCROLL);
        ui.clip(lay.heads, 0.0, |ui| {
            for row in lay.rows.iter().filter(|r| r.class != Class::Master) {
                if row.bottom() >= lay.heads.y && row.main.y <= lay.heads.bottom() {
                    self.head(ui, desk, p, lay, row);
                }
            }
            self.group_heads(ui, desk, p, lay);
            self.add_row(ui, desk, lay);
            if let Some(r) = lay.buses {
                let line = Rect { w: lay.heads.w, ..r }.inset_xy(12.0, 0.0);
                innards_ui::widgets::section(&mut ui.p, line, "Buses");
            }
        });
        let hair = ui.p.hair();
        ui.p.hline(lay.floor.x, lay.floor.right(), lay.floor.y, hair.max(0.75), theme::BONE_FAINT.alpha(0.6));
        for row in lay.rows.iter().filter(|r| r.class == Class::Master) {
            self.head(ui, desk, p, lay, row);
        }
        self.dye(ui, desk);
        self.controls_out(ui, desk);
    }

    fn add_row(&mut self, ui: &mut Ui, desk: &mut Desk, lay: &Layout) {
        let r = Rect { w: lay.heads.w, ..lay.add };
        let b = if self.narrow { Button::icon(Icon::Plus).id("Track") } else { Button::new("Track").with_icon(Icon::Plus).ghost().menu_arrow() };
        let b = b.tip_key("Add a track", "Instrument, audio or bus", "cmd+t");
        let w = b.width(ui, theme::H_SMALL);
        let at = rect(r.x + 8.0, r.center().y - theme::H_SMALL * 0.5, w, theme::H_SMALL);
        let resp = b.show(ui, at);
        ui.name("+ Track", at);
        self.add_menu(ui, desk, &resp, at);
    }

    pub(super) fn add_menu(&mut self, ui: &mut Ui, desk: &mut Desk, button: &Response, at: Rect) {
        if button.clicked {
            ui.toggle_popup(button.id, at);
        }
        let mut out = None;
        ui.menu(button.id, |m| acts::add_rows(m, &mut out));
        if let Some(a) = out {
            self.run(ui, desk, a);
        }
    }

    fn head(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, lay: &Layout, row: &Row) {
        let Some(t) = p.track(row.track).cloned() else { return };
        let mut r = rect(lay.heads.x, row.main.y, lay.heads.w, row.main.h);
        if t.group.is_some() {
            r.take_left(if self.narrow { INDENT * 0.5 } else { INDENT });
        }
        let resp = ui.interact(track_id(ui, t.id, "head"), r, Sense::CLICK | Sense::DRAG);
        ui.name(&format!("head {}", t.name), r);
        self.head_ground(ui, desk, &t, r, row, &resp);
        if self.narrow {
            self.head_name_only(ui, desk, &t, r, &resp);
        } else {
            self.head_controls(ui, desk, &t, r, &resp);
        }
        self.head_input(ui, desk, &t, row, &resp);
        self.head_edge(ui, &t, r);
        for (i, l) in row.lanes.iter().enumerate() {
            self.lane_head(ui, desk, p, &t, i, rect(r.x, l.y, r.w, l.h));
        }
    }

    fn head_ground(&self, ui: &mut Ui, desk: &Desk, t: &Track, r: Rect, row: &Row, resp: &Response) {
        let hue = hue_of(t);
        let chosen = desk.sel.track == Some(t.id) || self.picked(desk).contains(&t.id);
        let held = matches!(self.gesture, Some(Gesture::Reorder { track, .. }) if track == t.id);
        let c = ui.animate_bool(track_id(ui, t.id, "chosen"), chosen);
        let h = ui.animate_bool(track_id(ui, t.id, "over"), resp.hovered);
        ui.p.fill(r, 0.0, theme::PLATE_HI.alpha(0.35 * h + if held { 0.6 } else { 0.0 }));
        ui.p.fill(r, 0.0, innards_ui::Paint::horizontal(hue.base.alpha(0.13 * c), hue.base.alpha(0.03 * c)));
        let on = if t.strip.mute { 0.25 } else { 0.55 + 0.45 * c };
        let strip = rect(r.x, r.y + 1.0, 3.0, row.bottom() - r.y - 2.0);
        ui.p.with_glow(0.6 * c, |p| p.fill(strip, 0.0, hue.base.alpha(on)));
        let hair = ui.p.hair();
        ui.p.hline(r.x, r.right(), row.bottom() - hair, hair, theme::EDGE);
    }

    fn head_controls(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, r: Rect, resp: &Response) {
        let hue = hue_of(t);
        let mut r = r.inset_xy(0.0, if r.h > 40.0 { 5.0 } else { 2.0 });
        r.take_left(10.0);
        r.take_right(6.0);
        self.head_meter(ui, desk, t, r.take_right(7.0));
        r.take_right(8.0);
        let two = r.h >= 38.0;
        // In high rows everything stays together at the top.
        let mut top = if two { r.take_top(((r.h - 4.0) * 0.5).min(24.0)) } else { r };
        r.take_top(4.0);
        let icon = top.take_left(20.0);
        let c = if t.strip.mute { theme::BONE_FAINT } else { hue.base };
        ui.p.icon(icon_of(t), vec2(icon.x + 7.0, icon.center().y), 15.0, c);
        let hot = resp.hovered || desk.sel.track == Some(t.id);
        // A little larger for fingers.
        let size = if ui.is_touch() { 24.0 } else { 20.0 };
        self.head_buttons(ui, desk, t, &mut top, hot, size);
        self.head_name(ui, desk, t, top);
        if two {
            let line = r.take_top(r.h.min(22.0));
            self.head_level(ui, desk, t, line);
        }
    }

    /// Narrow: what it is, whether it is heard, and how loud it is.
    fn head_name_only(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, r: Rect, resp: &Response) {
        if resp.clicked {
            self.out = Some(t.id);
            ui.open_popup(out_id(), r);
        }
        let hue = hue_of(t);
        let mut r = r.inset_xy(0.0, if r.h > 40.0 { 6.0 } else { 2.0 });
        r.take_left(9.0);
        r.take_right(3.0);
        self.head_meter(ui, desk, t, r.take_right(5.0));
        r.take_right(3.0);
        let c = if t.strip.mute { theme::BONE_FAINT } else { hue.base };
        let two = r.h >= 32.0;
        let mut top = if two { r.take_top(18.0) } else { r };
        let icon = top.take_left(18.0);
        ui.p.icon(icon_of(t), vec2(icon.x + 7.0, icon.center().y), 14.0, c);
        for (on, text, hue) in [(t.strip.solo, "S", theme::hue(0.235)), (t.strip.mute, "M", theme::NEUTRAL)] {
            if on && top.w > 14.0 {
                let at = top.take_right(14.0).centered(14.0, 14.0);
                ui.p.fill(at, 2.0, hue.base);
                ui.p.text_in(at, Align::Center, text, &theme::strong().size(9.5).color(hue.ink));
                top.take_right(2.0);
            }
        }
        let line = if two { r.take_top(18.0) } else { top };
        let st = theme::strong().size(11.0).color(if t.strip.mute { theme::BONE_DIM } else { theme::BONE });
        if !self.rename_here(ui, desk, Named::Track(t.id), line) {
            crate::parts::tight_name(ui, line, &t.name, &st);
        }
    }

    /// The controls of a narrow head, beside it and as large as fingers.
    fn controls_out(&mut self, ui: &mut Ui, desk: &mut Desk) {
        let Some(t) = self.out.and_then(|t| desk.p.track(t)).cloned() else { return };
        let mut act = None;
        let shown = ui.popover(out_id(), vec2(264.0, 142.0), Placement::Right, |ui, mut r| {
            let mut top = r.take_top(20.0);
            ui.p.icon(icon_of(&t), top.take_left(20.0).center(), 15.0, hue_of(&t).base);
            top.take_left(4.0);
            crate::parts::tight_name(ui, top, &t.name, &theme::strong());
            r.take_top(6.0);
            let mut row = r.take_top(40.0);
            let mut line = row.take_left(180.0);
            self.head_buttons(ui, desk, &t, &mut line, true, 38.0);
            if Button::icon(Icon::DiveIn).id("open track").tip("Open", "Its instrument and effects.").show(ui, row.take_right(38.0)).clicked {
                act = Some(Act::OpenTrack);
            }
            r.take_top(4.0);
            self.head_level(ui, desk, &t, r.take_top(44.0));
        });
        if let Some(a) = act {
            ui.close_popup(out_id());
            self.run(ui, desk, a);
        }
        if shown.is_none() {
            self.out = None;
        }
    }

    fn head_meter(&self, ui: &mut Ui, desk: &Desk, t: &Track, r: Rect) {
        let l = desk.level(t.id);
        let levels = [0, 1].map(|i| Level { peak: l.peak[i], rms: l.rms[i] });
        let m = Meter::new(id_of(&(t.id, "level")));
        let m = if t.id == MASTER { m.graded() } else { m.hue(hue_of(t)) };
        m.show(ui, r, &levels);
    }

    fn head_buttons(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, line: &mut Rect, hot: bool, size: f32) {
        let size = size.min(line.h);
        let mut next = |gap: f32| {
            let r = line.take_right(size);
            line.take_right(gap);
            r.centered(size, if size > 20.0 { size } else { size.min(19.0) })
        };
        if t.kind != TrackKind::Bus {
            let on = desk.recording_on().is_some_and(|r| r.0 == t.id);
            let armed = desk.sel.track == Some(t.id);
            let b = Button::icon(Icon::Arm).id((t.id, "arm")).on(on).hue(theme::DYE_HUE);
            let text = if armed { "Starts at the cursor" } else { "Selects this track to record on" };
            let r = next(3.0);
            if hot || on {
                if b.tip_key(if on { "Stop recording" } else { "Record" }, text, "r").show(ui, r).clicked {
                    desk.select_track(t.id);
                    if armed || on {
                        desk.record();
                    }
                }
                if armed && !on {
                    ui.p.icon(Icon::Arm, r.center(), 14.0, theme::DYE.alpha(0.9));
                }
                ui.name(&format!("arm {}", t.name), r);
            }
        }
        if t.id != MASTER {
            let b = Button::new("S").id((t.id, "solo")).solid().on(t.strip.solo).hue(theme::hue(0.235));
            let r = next(3.0);
            if b.tip_key("Solo", "Hear only soloed tracks", acts::keys_of(&Act::SoloTrack)).show(ui, r).clicked {
                strip(desk, t.id, "Solo track", |s| s.solo = !s.solo);
            }
            ui.name(&format!("solo {}", t.name), r);
        }
        let b = Button::new("M").id((t.id, "mute")).solid().on(t.strip.mute).hue(theme::NEUTRAL);
        let r = next(6.0);
        if b.tip_key("Mute", "", acts::keys_of(&Act::MuteTrack)).show(ui, r).clicked {
            strip(desk, t.id, "Mute track", |s| s.mute = !s.mute);
        }
        ui.name(&format!("mute {}", t.name), r);
        if t.kind == TrackKind::Audio {
            let on = desk.singer() == Some(t.id);
            let r = next(3.0);
            if hot || on {
                let b = Button::icon(Icon::Headphones).id((t.id, "hear")).on(on).hue(hue_of(t));
                if b.tip_key("Hear yourself", HEAR, acts::keys_of(&Act::HearMe)).show(ui, r).clicked {
                    desk.select_track(t.id);
                    desk.hear_live(t.id);
                }
                ui.name(&format!("hear {}", t.name), r);
            }
        }
        self.automation_button(ui, desk, t, line);
    }

    /// Always there, so that one sees where something moves by itself.
    fn automation_button(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, line: &mut Rect) {
        let n = t.automation.len();
        let count = line.take_right(13.0);
        let at = line.take_right(20.0);
        let at = at.centered(20.0, at.h.min(19.0));
        line.take_right(2.0);
        let hue = hue_of(t);
        let names: Vec<String> = t.automation.iter().take(4).map(|l| lanes::target_name(&desk.p, t, &l.target).0).collect();
        let more = if n > names.len() { format!(" and {} more", n - names.len()) } else { String::new() };
        let text = match n {
            0 => "Draw how any fader or knob of this track moves over the song.".into(),
            _ if t.show_automation => format!("Fold it away: {}{more}.", names.join(", ")),
            _ => format!("{}{more}. Click to see and change how it moves.", names.join(", ")),
        };
        let b = Button::icon(Icon::Automation).id((t.id, "automation")).on(t.show_automation).hue(hue);
        let clicked = b.tip_key("Automation", &text, acts::keys_of(&Act::ShowAutomation)).show(ui, at).clicked;
        ui.name(&format!("automation {}", t.name), at);
        if n > 0 {
            let c = if t.show_automation { hue.bright } else { hue.base };
            ui.p.text_in(count, Align::Left, &n.to_string(), &theme::number().size(10.0).color(c));
            // Over the button's own, which is as grey as those without.
            ui.p.icon(Icon::Automation, at.center(), 14.0, c);
        }
        if clicked {
            desk.select_track(t.id);
            self.run(ui, desk, Act::ShowAutomation);
        }
    }

    fn head_name(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, r: Rect) {
        if self.rename_here(ui, desk, Named::Track(t.id), r) {
            return;
        }
        let resp = ui.interact(track_id(ui, t.id, "name"), r, Sense::HOVER);
        let c = if t.strip.mute { theme::BONE_DIM } else { theme::BONE };
        crate::parts::tight_name(ui, r, &t.name, &theme::strong().size(12.5).color(c));
        if ui.p.text_width(&t.name, &theme::strong().size(12.5)) > r.w {
            ui.tooltip(&resp, || Tip::new(&t.name));
        }
    }

    fn head_level(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, mut r: Rect) {
        let hue = hue_of(t);
        r.take_left(1.0);
        // Large where there is room: beside a narrow head.
        let large = r.h > 40.0;
        let pan = if large { r.take_right(38.0).centered(36.0, 36.0) } else { r.take_right(20.0).centered(18.0, 18.0f32.min(r.h)) };
        let mut v = lanes::shown(desk, t, &Target::Pan, t.strip.pan);
        let range = ValueRange::linear(-1.0, 1.0);
        let k = Knob::new("").id((t.id, "pan")).range(range).unit(Unit::Pan).default(0.0).hue(hue);
        let k = k.tip(if t.lane(&Target::Pan).is_some() { "Pan, moved by automation" } else { "Pan. Right-click to automate it." });
        self.edit_strip(ui, desk, t.id, Target::Pan, |ui, v| k.show(ui, pan, v), &mut v, |s, v| s.pan = v);
        ui.name(&format!("pan {}", t.name), pan);
        r.take_right(8.0);
        let value = r.take_right(32.0);
        let mut v = lanes::shown(desk, t, &Target::Gain, t.strip.gain_db);
        let text = Unit::Db.format(v).replace(" dB", "");
        ui.p.text_in(value, Align::Right, &text, &theme::number().size(10.5).color(theme::BONE_DIM));
        r.take_right(4.0);
        let s = Slider::new("").id((t.id, "gain")).range(ValueRange::FADER).unit(Unit::Db).default(0.0).hue(hue);
        let s = s.tip(if t.lane(&Target::Gain).is_some() { "Volume, moved by automation" } else { "Volume. Right-click to automate it." });
        self.edit_strip(ui, desk, t.id, Target::Gain, |ui, v| s.show(ui, r, v), &mut v, |s, v| s.gain_db = v);
        ui.name(&format!("volume {}", t.name), r);
    }

    #[allow(clippy::too_many_arguments)]
    fn edit_strip(
        &mut self,
        ui: &mut Ui,
        desk: &mut Desk,
        track: u64,
        target: Target,
        show: impl FnOnce(&mut Ui, &mut f32) -> Response,
        v: &mut f32,
        set: impl FnOnce(&mut innards_song::Strip, f32),
    ) {
        let resp = show(ui, v);
        let name = if target == Target::Gain { "Volume" } else { "Pan" };
        if resp.edit.changed {
            desk.drag(name, id_of(&(track, name)), |p| {
                if let Some(t) = p.track_mut(track) {
                    set(&mut t.strip, *v);
                }
            });
        }
        if resp.edit.ended {
            desk.seal();
        }
        lanes::offer(ui, desk, &resp, track, &target);
    }

    fn head_input(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, row: &Row, resp: &Response) {
        if resp.pressed && !self.pick(ui.mods(), desk, t) {
            desk.select_track(t.id);
            // Clips elsewhere are not what the next key is meant for.
            let here = |c: &u64| t.clips.iter().any(|k| k.id == *c);
            desk.sel.clips.retain(here);
        }
        if resp.clicked && desk.dock == Dock::Clip {
            desk.dock = Dock::Devices;
        }
        if resp.secondary_clicked {
            // The menu is about all that are picked.
            if !self.picked(desk).contains(&t.id) {
                self.picked.clear();
            }
            desk.select_track(t.id);
        }
        if resp.double_clicked {
            let on_name = resp.pointer.y < row.main.y + (row.main.h * 0.55).max(26.0) && t.id != MASTER;
            self.run(ui, desk, if on_name { Act::RenameTrack } else { Act::OpenTrack });
        }
        if resp.drag_started && row.class != Class::Master && self.gesture.is_none() {
            let to = super::gesture::place_of(&desk.p, t.id).unwrap_or(0);
            self.gesture = Some(Gesture::Reorder { track: t.id, to, group: t.group });
        }
        if matches!(self.gesture, Some(Gesture::Reorder { .. })) && resp.held {
            ui.set_cursor(Cursor::Grabbing);
        }
        let mut out = None;
        let mut colour = false;
        ui.context_menu(resp, |m| colour = self.track_menu(m, desk, t, &mut out));
        if colour {
            self.dyeing = t.id;
            ui.open_popup(dye_id(), rect(resp.pointer.x, resp.pointer.y, 0.0, 0.0));
        }
        if let Some(a) = out {
            self.run(ui, desk, a);
        }
    }

    /// The lower edge changes the height.
    fn head_edge(&mut self, ui: &mut Ui, t: &Track, r: Rect) {
        // For fingers it is wider, and has to be held: they come by when they
        // scroll.
        let (high, sense) = if ui.is_touch() { (12.0, Sense::DRAG) } else { (4.0, Sense::DRAG_NOW) };
        let edge = rect(r.x, r.bottom() - high, r.w, high + 1.0);
        let resp = ui.interact(track_id(ui, t.id, "edge"), edge, sense);
        if resp.hovered || resp.held {
            ui.set_cursor(Cursor::ResizeY);
            ui.p.hline(r.x, r.right(), r.bottom() - 0.5, 1.0, theme::BONE_DIM);
        }
        if resp.pressed && self.gesture.is_none() {
            let default = if t.id == MASTER { r.h } else { DEFAULT_H };
            let start = if t.height > 0.0 { t.height } else { default };
            self.gesture = Some(Gesture::Height { track: t.id, start, from: resp.pointer.y, h: start });
        }
    }

    /// Popover with the colours.
    fn dye(&mut self, ui: &mut Ui, desk: &mut Desk) {
        let id = self.dyeing;
        let Some(mut h) = desk.p.track(id).map(|t| t.hue).or(desk.p.group(id).map(|g| g.hue)) else { return };
        ui.popover(dye_id(), vec2(252.0, 80.0), Placement::At, |ui, r| {
            let resp = HuePicker::new("track").show(ui, r, &mut h);
            if resp.edit.changed {
                desk.drag("Track colour", id_of(&(id, "hue")), |p| {
                    if let Some(t) = p.track_mut(id) {
                        t.hue = h;
                    }
                    p.groups.iter_mut().filter(|g| g.id == id).for_each(|g| g.hue = h);
                });
            }
            if resp.edit.ended {
                desk.seal();
            }
        });
    }

    // ---- automation ------------------------------------------------------------------

    fn lane_head(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, t: &Track, i: usize, r: Rect) {
        let hue = hue_of(t);
        let hair = ui.p.hair();
        let resp = ui.interact(track_id(ui, t.id, &format!("lane {i}")), r, Sense::CLICK);
        if resp.pressed {
            desk.select_track(t.id);
        }
        if self.narrow {
            return self.lane_head_narrow(ui, desk, p, t, i, r, &resp);
        }
        ui.p.fill(r, 0.0, theme::FILM.alpha(0.35));
        ui.p.fill(rect(r.x, r.y, 3.0, r.h - 1.0), 0.0, hue.dim.alpha(0.7));
        ui.p.hline(r.x + 14.0, r.right(), r.y, hair, theme::EDGE.alpha(0.7));
        let slim = t.automation.get(i).is_some_and(|l| l.folded);
        let mut inner = if slim { r } else { r.inset_xy(0.0, 6.0) };
        inner.take_left(32.0);
        inner.take_right(8.0);
        let mut top = inner.take_top(if slim { r.h } else { 20.0 });
        let Some(l) = t.automation.get(i) else {
            let b = Button::new("Choose a control").id((t.id, "automate")).ghost().menu_arrow();
            let w = b.width(ui, 22.0).min(top.w);
            return self.target_menu(ui, desk, p, t, i, b, rect(top.x - 20.0, top.y, w, 22.0));
        };
        let (name, place) = lanes::target_name(p, t, &l.target);
        self.fold_button(ui, desk, t, i, rect(r.x + 4.0, top.center().y - 8.0, 16.0, 16.0));
        if resp.double_clicked {
            self.fold(desk, t.id, Some(i), !slim);
        }
        let mut out = None;
        if resp.secondary_clicked {
            self.menu_on = (Hit::Lane { track: t.id, lane: i, grab: Grab::Nothing }, 0);
        }
        ui.context_menu(&resp, |m| self.lane_menu(m, desk, t.id, i, Grab::Nothing, &mut out));
        if !slim {
            let at = top.take_right(18.0).centered(18.0, 18.0);
            let more = Button::icon(Icon::More).id((t.id, i, "more")).tip("More", "Fold, clear or remove it.").show(ui, at);
            ui.name(&format!("lane menu {} {i}", t.name), at);
            if more.clicked {
                self.menu_on = (Hit::Lane { track: t.id, lane: i, grab: Grab::Nothing }, 0);
                ui.toggle_popup(more.id, at);
            }
            ui.menu(more.id, |m| self.lane_menu(m, desk, t.id, i, Grab::Nothing, &mut out));
            let at = top.take_right(18.0).centered(18.0, 18.0);
            let tip = if l.off { "Turn on" } else { "Turn off" };
            if Button::icon(Icon::Power).id((t.id, i, "power")).tip(tip, "").show(ui, at).clicked {
                self.change_lane(desk, t.id, i, Grab::Nothing, LaneAct::TurnOff);
            }
        }
        if let Some(a) = out {
            self.run(ui, desk, a);
        }
        let b = Button::new(&name).id((t.id, i, "target")).ghost().menu_arrow();
        let spec = lanes::spec(t, &l.target);
        let value = spec.as_ref().map(|s| {
            let u = lanes::position(&l.points, s, desk.now()).filter(|_| !l.off);
            let v = u.map_or_else(|| lanes::resting(t, &l.target, s), |u| s.from_unit(u));
            lanes::format(&l.target, s, v)
        });
        let text = value.unwrap_or_else(|| "gone".into());
        if slim {
            let c = if l.off { theme::BONE_FAINT } else { theme::BONE_DIM };
            let w = ui.p.text_in(top, Align::Right, &text, &theme::number().size(10.0).color(c));
            top.take_right(w + 8.0);
            crate::parts::tight_name(ui, top, &name, &theme::small().size(10.5).color(c));
            return;
        }
        // In low lanes the value has to fit beside the name.
        let low = inner.h < 12.0;
        let beside = ui.p.text_width(&text, &theme::number()) + 8.0;
        let mut line = if low { top.take_right(beside.max(44.0)) } else { inner.take_top(16.0f32.min(inner.h)) };
        line.take_right(if low { 4.0 } else { 0.0 });
        let w = b.width(ui, 20.0).min(top.w + 12.0);
        self.target_menu(ui, desk, p, t, i, b, rect(top.x - 12.0, top.y, w, 20.0));
        let c = if l.off { theme::BONE_DIM } else { hue.base };
        let w = ui.p.text_in(line, Align::Right, &text, &theme::number().color(c));
        if low {
            return;
        }
        line.take_right(w + 8.0);
        ui.p.text_in(line, Align::Left, &place, &theme::small().size(10.5));
    }

    /// Only its name and value. A tap folds it; the rest is in its menu.
    #[allow(clippy::too_many_arguments)]
    fn lane_head_narrow(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, t: &Track, i: usize, r: Rect, resp: &Response) {
        let hue = hue_of(t);
        ui.p.fill(r, 0.0, theme::FILM.alpha(0.35));
        ui.p.fill(rect(r.x, r.y, 3.0, r.h - 1.0), 0.0, hue.dim.alpha(0.7));
        let mut x = r.inset_xy(9.0, if r.h > 24.0 { 6.0 } else { 0.0 });
        let Some(l) = t.automation.get(i) else {
            let b = Button::icon(Icon::Plus).id((t.id, "automate")).tip("Choose a control", "");
            return self.target_menu(ui, desk, p, t, i, b, x.centered(40.0, 30.0));
        };
        let (name, _) = lanes::target_name(p, t, &l.target);
        let c = if l.off { theme::BONE_FAINT } else { theme::BONE_DIM.mix(theme::BONE, 0.4) };
        let line = if r.h > 24.0 { x.take_top(15.0) } else { x };
        crate::parts::tight_name(ui, line, &name, &theme::small().size(10.0).color(c));
        if let Some(s) = lanes::spec(t, &l.target).filter(|_| r.h > 24.0) {
            let u = lanes::position(&l.points, &s, desk.now()).filter(|_| !l.off);
            let v = u.map_or_else(|| lanes::resting(t, &l.target, &s), |u| s.from_unit(u));
            let text = lanes::format(&l.target, &s, v);
            ui.p.text_in(x.take_top(15.0), Align::Left, &text, &theme::number().size(10.0).color(hue.base));
        }
        if resp.clicked {
            self.fold(desk, t.id, Some(i), !l.folded);
        }
        if resp.secondary_clicked {
            self.menu_on = (Hit::Lane { track: t.id, lane: i, grab: Grab::Nothing }, 0);
        }
        let mut out = None;
        ui.context_menu(resp, |m| self.lane_menu(m, desk, t.id, i, Grab::Nothing, &mut out));
        if let Some(a) = out {
            self.run(ui, desk, a);
        }
    }

    /// The chevron of a lane. With alt it folds all of the track.
    fn fold_button(&mut self, ui: &mut Ui, desk: &mut Desk, t: &Track, i: usize, at: Rect) {
        let folded = t.automation.get(i).is_some_and(|l| l.folded);
        let b = Button::icon(if folded { Icon::ChevronRight } else { Icon::ChevronDown }).id((t.id, i, "fold"));
        let b = b.tip(if folded { "Unfold" } else { "Fold" }, "With ⌥ all lanes of this track.");
        let resp = b.show(ui, at);
        ui.name(&format!("fold {} {i}", t.name), at);
        if resp.clicked {
            self.fold(desk, t.id, if ui.mods().alt { None } else { Some(i) }, !folded);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn target_menu(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, t: &Track, i: usize, b: Button, at: Rect) {
        let resp = b.show(ui, at);
        ui.name(&format!("target {} {i}", t.name), at);
        if resp.clicked {
            self.picker.toggle(ui, resp.id, at, t.id);
        }
        let Some(target) = self.picker.show(ui, resp.id, p) else { return };
        desk.select_track(t.id);
        // An unused lane shows the new control itself; others stay.
        let unused = t.automation.get(i).is_some_and(|l| l.points.is_empty()) && t.lane(&target).is_none();
        if unused {
            desk.edit("Choose automation", |p| set_target(p, t.id, i, target));
        } else {
            self.run(ui, desk, Act::Lane(LaneAct::Add(target)));
        }
    }

    // ---- renaming in place --------------------------------------------------------------

    pub(super) fn start_rename(&mut self, ui: &mut Ui, what: Named, name: String) {
        self.rename = Some((what, name));
        self.renamed = false;
        ui.request_redraw();
    }

    /// The text field for `what`, if it is being renamed. Returns whether it is.
    pub(super) fn rename_here(&mut self, ui: &mut Ui, desk: &mut Desk, what: Named, r: Rect) -> bool {
        let Some((_, text)) = self.rename.as_mut().filter(|n| n.0 == what) else { return false };
        let st = if matches!(what, Named::Track(_) | Named::Group(_)) { theme::strong().size(12.5) } else { theme::small().size(10.5).color(theme::BONE) };
        ui.p.plate(r.inset_xy(-3.0, 0.0), 2.0, theme::FILM.alpha(0.9), 1.0, theme::BONE_FAINT);
        let status = TextField::with_id(rename_id()).bare().style(st).show(ui, r, text).status;
        let text = text.trim().to_string();
        match status {
            TextStatus::Editing => return true,
            TextStatus::Submitted | TextStatus::Left if !text.is_empty() => rename(desk, what, &text),
            // Just begun: now that the field exists it can have the focus.
            TextStatus::Idle if !self.renamed => {
                self.renamed = true;
                ui.set_focus(rename_id());
                return true;
            }
            _ => {}
        }
        self.rename = None;
        ui.request_redraw();
        true
    }
}

fn rename_id() -> Id {
    Id::new("rename in the arrangement")
}

fn out_id() -> Id {
    Id::new("controls of a track")
}

pub(super) fn dye_id() -> Id {
    Id::new("track colour")
}

fn rename(desk: &mut Desk, what: Named, text: &str) {
    let old = match what {
        Named::Track(t) => desk.p.track(t).map(|t| t.name.clone()),
        Named::Group(g) => desk.p.group(g).map(|g| g.name.clone()),
        Named::Clip(c) => desk.p.clip(c).map(|c| c.1.name.clone()),
        Named::Marker(i) => desk.p.markers.get(i).map(|m| m.name.clone()),
    };
    if old.is_none_or(|o| o == text) {
        return;
    }
    desk.edit("Rename", |p| match what {
        Named::Track(t) => p.track_mut(t).into_iter().for_each(|t| t.name = text.into()),
        Named::Group(g) => p.groups.iter_mut().filter(|o| o.id == g).for_each(|g| g.name = text.into()),
        Named::Clip(c) => p.clip_mut(c).into_iter().for_each(|c| c.name = text.into()),
        Named::Marker(i) => {
            p.markers.get_mut(i).into_iter().for_each(|m| m.name = text.into());
            sort_markers(&mut p.markers);
        }
    });
}

fn strip(desk: &mut Desk, track: u64, name: &str, f: impl FnOnce(&mut innards_song::Strip)) {
    desk.edit(name, |p| {
        if let Some(t) = p.track_mut(track) {
            f(&mut t.strip);
        }
    });
}

fn set_target(p: &mut Project, track: u64, lane: usize, target: Target) {
    if let Some(l) = p.track_mut(track).and_then(|t| t.automation.get_mut(lane)) {
        l.target = target;
    }
}
