//! The strip under the notes shows how loud they are, or how a fader or knob
//! of the track moves while they play. That is the same lane the arrangement
//! shows, over the time of this clip. A bar above the strip chooses.

use std::collections::HashMap;

use innards_song::{Project, Target, Tick, Track};
use innards_ui::widgets::{Axis, Button};
use innards_ui::{Align, Icon, Id, Rect, Response, Sense, TextStyle, Tip, Ui, rect, theme};

use super::scene::{Geo, Scene};
use super::{Plan, Roll};
use crate::desk::Desk;
use crate::parts::hue_of;
use crate::parts::lanes::{self, Chosen, Grab, LaneAct, Picker, PointEdit, Press, Seat, Time};

#[derive(Default)]
pub struct Curves {
    /// What the strip shows, by track; loudness if there is nothing here.
    shown: HashMap<u64, Target>,
    picker: Picker,
    chosen: Chosen,
    press: Option<(Press, Grab)>,
    /// Drawn on a copy until the button comes up.
    edit: Option<PointEdit>,
    /// When a click added a point; its second half doesn't delete it again.
    added: f64,
    /// What the context menu is about.
    menu_on: Option<Grab>,
    hover: Option<Grab>,
}

impl Curves {
    pub fn is_busy(&self) -> bool {
        self.edit.is_some() || self.has_chosen()
    }
    pub fn has_chosen(&self) -> bool {
        !self.chosen.ticks.is_empty()
    }
    /// The gesture, then the choice. A song only changes once the gesture is
    /// done, so there is nothing to take back.
    pub fn escape(&mut self) {
        self.press = None;
        if self.edit.take().is_none() {
            self.chosen.ticks.clear();
        }
    }
    pub fn let_go(&mut self) {
        (self.press, self.edit, self.chosen) = (None, None, Chosen::default());
    }
    pub fn delete(&mut self, desk: &mut Desk) {
        lanes::delete(desk, &mut self.chosen);
    }
    /// Show a control of a track, or loudness.
    pub fn choose(&mut self, track: u64, target: Option<Target>) {
        self.let_go();
        match target {
            Some(t) => self.shown.insert(track, t),
            None => self.shown.remove(&track),
        };
    }
    /// What the strip shows for a track, unless its device is gone.
    pub fn shown(&self, t: &Track) -> Option<&Target> {
        self.shown.get(&t.id).filter(|target| lanes::spec(t, target).is_some())
    }
}

/// Number of the lane for a control. It is made if there is none.
fn ensure(p: &mut Project, track: u64, target: &Target) -> Option<usize> {
    let t = p.track_mut(track)?;
    t.lane_mut(target.clone());
    t.automation.iter().position(|l| l.target == *target)
}

/// The strip's time axis: that of the notes, counted from the song's start.
fn time_of(s: &Scene, geo: &Geo) -> Time {
    let ppq = innards_song::PPQ as f64;
    let axis = Axis { start: (geo.x.start + s.base() as f64) / ppq, scale: geo.x.scale * ppq, ..geo.x };
    Time { x: geo.grid.x, w: geo.grid.w, axis, slack: geo.slack }
}

impl Roll {
    // ---- choosing ----------------------------------------------------------------------

    /// Loudness, what moves on this track already, and everything else.
    pub(super) fn curve_bar(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, r: Rect) {
        let t = &s.track;
        let hue = hue_of(t);
        ui.p.fill(r, 0.0, theme::FILM.alpha(0.35));
        let mut row = r.inset_xy(4.0, 1.0);
        let shown = self.curves.shown(t).cloned();
        let lane = shown.as_ref().and_then(|target| t.automation.iter().position(|l| l.target == *target));
        if let Some(i) = lane {
            let l = &t.automation[i];
            let mut act = None;
            for (icon, tip, what) in [
                (Icon::Close, "Remove this automation", LaneAct::Remove),
                (Icon::Power, if l.off { "Turn on" } else { "Turn off" }, LaneAct::TurnOff),
            ] {
                let at = row.take_right(22.0).centered(20.0, 20.0);
                if Button::icon(icon).id(("curve", tip)).tip(tip, "").show(ui, at).clicked {
                    act = Some(what);
                }
            }
            row.take_right(6.0);
            if let Some(act) = act {
                self.curves.let_go();
                lanes::act(desk, t.id, i, Grab::Nothing, act);
            }
        }
        let velocity = Button::new("Velocity").id("curve velocity").ghost().on(shown.is_none()).hue(hue);
        let velocity = velocity.tip("Velocity", "How hard each note is played.");
        let w = velocity.width(ui, row.h);
        if velocity.show(ui, row.take_left(w)).clicked {
            self.curves.choose(t.id, None);
        }
        let any = Button::new("Automate a knob").id("curve any").with_icon(Icon::Automation).ghost().menu_arrow();
        let any = any.tip("Automate a knob", "Shows any fader or knob of this track here, to draw how it moves with the notes.");
        let wide = any.width(ui, row.h);
        let mut room = Rect { w: (row.w - wide - 4.0).max(0.0), ..row };

        // What moves already. If that is too much for the bar, the one shown
        // stays, and the list has the others.
        let used = t.automation.iter().filter(|l| lanes::spec(t, &l.target).is_some()).map(|l| (l.target.clone(), l.off));
        let mut chips: Vec<(Target, bool)> = used.collect();
        if let Some(target) = shown.clone().filter(|target| t.lane(target).is_none()) {
            chips.push((target, false));
        }
        let names: Vec<(String, String)> = chips.iter().map(|c| lanes::target_name(&desk.p, t, &c.0)).collect();
        let label = |i: usize| {
            let (name, place) = &names[i];
            let twice = names.iter().filter(|n| n.0 == *name).count() > 1;
            if twice && !place.is_empty() { format!("{name}, {place}") } else { name.clone() }
        };
        let labels: Vec<String> = (0..chips.len()).map(label).collect();
        let is_shown = |i: usize| shown.as_ref() == Some(&chips[i].0);
        let widths: Vec<f32> = labels.iter().map(|l| Button::new(l).width(ui, row.h)).collect();
        let mut left = room.w - (0..chips.len()).filter(|i| is_shown(*i)).map(|i| widths[i]).sum::<f32>();
        let mut pick = None;
        for i in 0..chips.len() {
            if !is_shown(i) {
                if widths[i] > left {
                    continue;
                }
                left -= widths[i];
            }
            let (target, off) = &chips[i];
            let (name, place) = &names[i];
            let text = match (place.is_empty(), off) {
                (_, true) => "Turned off.".to_string(),
                (true, _) => "How it moves over the song.".to_string(),
                _ => format!("How it moves over the song. On {place}."),
            };
            let b = Button::new(&labels[i]).id(("curve", format!("{target:?}"))).ghost().on(is_shown(i)).hue(hue).tip(name, &text);
            let at = room.take_left(widths[i].min(room.w));
            if b.show(ui, at).clicked {
                pick = Some(target.clone());
            }
            if !off && t.lane(target).is_some() {
                // Automated: a thread of the track's light.
                let line = rect(at.x + 12.0, at.bottom() - 2.0, (at.w - 24.0).max(0.0), 1.0);
                ui.p.fill(line, 0.5, hue.base.alpha(if is_shown(i) { 1.0 } else { 0.5 }));
            }
        }
        let resp = any.show(ui, Rect { x: room.x, w: wide.min(row.right() - room.x), ..row });
        if resp.clicked {
            self.curves.picker.toggle(ui, resp.id, resp.rect, t.id);
        }
        if let Some(target) = self.curves.picker.show(ui, resp.id, &desk.p).or(pick) {
            self.curves.choose(t.id, Some(target));
        }
    }

    // ---- hands -------------------------------------------------------------------------

    pub(super) fn curve_input(&mut self, ui: &mut Ui, desk: &mut Desk, geo: &Geo, r: Rect, place: Id, target: &Target) {
        let Some(s) = Scene::of(&desk.p, self.clip) else { return };
        let id = ui.id("curve");
        // A chosen point follows a finger at once.
        let held = matches!(self.curves.hover, Some(Grab::Point(_) | Grab::Edge { .. })) && self.curves.has_chosen();
        let resp = ui.interact(id, r, Sense::CLICK | if held { Sense::GRIP } else { Sense::DRAG } | Sense::SCROLL);
        ui.name("lane", r);
        self.pan(ui, id, &resp, geo, place, false);
        let mut p = desk.p.clone();
        let Some(lane) = ensure(&mut p, s.track.id, target) else { return };
        let seat = Seat { track: s.track.id, lane, r, time: time_of(&s, geo), grid: desk.grid };
        let done = self.curves.hands(ui, &p, &seat, &resp);
        if let Some((edit, name)) = done.and_then(|e| Some((e.clone(), e.name()?))) {
            desk.edit(name, |p| {
                if let Some(lane) = ensure(p, seat.track, target) {
                    lanes::apply(p, seat.track, lane, &edit);
                }
            });
            edit.settle(seat.track, lane, &mut self.curves.chosen);
            if matches!(edit, PointEdit::Add { .. }) {
                self.curves.added = ui.time();
            }
        }
        self.curve_menu(ui, desk, &p, &seat, &resp);
        if !resp.held && self.curves.hover.is_some() {
            let (name, _) = lanes::target_name(&p, &s.track, target);
            ui.tooltip(&resp, || {
                Tip::new(&name).text("Click the line for a point and drag it, hold ⌥ to draw. The song shows the same curve under the track.")
            });
        }
    }

    fn curve_menu(&mut self, ui: &mut Ui, desk: &mut Desk, p: &Project, seat: &Seat, resp: &Response) {
        if resp.secondary_clicked {
            self.curves.menu_on = self.curves.hover;
        }
        let Some(l) = p.track(seat.track).and_then(|t| t.automation.get(seat.lane)) else { return };
        let grab = self.curves.menu_on.unwrap_or(Grab::Nothing);
        let any = self.curves.has_chosen();
        let mut act = None;
        ui.context_menu(resp, |m| act = lanes::rows(m, l, grab, any));
        match act {
            Some(LaneAct::DeletePoints) => self.curves.delete(desk),
            Some(act) => {
                self.curves.chosen.ticks.clear();
                lanes::act(desk, seat.track, seat.lane, grab, act);
            }
            None => {}
        }
    }

    // ---- drawing -----------------------------------------------------------------------

    pub(super) fn draw_curve(&self, ui: &mut Ui, desk: &Desk, s: &Scene, geo: &Geo, plan: &Plan, target: &Target) {
        let r = plan.lane;
        let mut p = desk.p.clone();
        let Some(lane) = ensure(&mut p, s.track.id, target) else { return };
        let c = &self.curves;
        let (mut flag, mut sweep) = (None, None);
        if let Some(e) = &c.edit {
            (flag, sweep) = (e.flag(&p, s.track.id, lane), e.sweep());
            if e.matters() {
                lanes::apply(&mut p, s.track.id, lane, e);
            }
        }
        let Some(t) = p.track(s.track.id) else { return };
        let (Some(l), Some(spec)) = (t.automation.get(lane), lanes::spec(t, target)) else { return };
        ui.clip(r, 0.0, |ui| {
            ui.p.fill(r, 0.0, theme::FILM.alpha(0.55));
            // What of the song is this clip.
            let (a, b) = s.window();
            let (x0, x1) = (geo.px(a).max(r.x), geo.px(b).min(r.right()));
            ui.p.fill(rect(x0, r.y, (x1 - x0).max(0.0), r.h), 0.0, s.hue.ink.alpha(0.22));
            bar_lines(ui, s, geo, r);
            let look = lanes::Look {
                hue: s.hue,
                time: time_of(s, geo),
                playing: desk.playing().then(|| desk.now()),
                hover: c.hover,
                chosen: (c.chosen.track == t.id && c.chosen.lane == lane).then_some(&c.chosen.ticks),
                flag,
                sweep,
                bar: p.bar(),
                marks: &Default::default(),
            };
            lanes::draw(ui, t, l, r, &look);
        });
        // The ends of the range, and between them how it stands now.
        let h = plan.lane_head.inset_xy(4.0, 0.0);
        let a = lanes::area(plan.lane);
        let faint = theme::number().size(10.0).color(theme::BONE_FAINT);
        let unit = lanes::position(&l.points, &spec, desk.now()).filter(|_| !l.off);
        let now = unit.map_or_else(|| lanes::resting(t, target, &spec), |u| spec.from_unit(u));
        let mut say = |y: f32, v: f32, st: &TextStyle| {
            let text = lanes::format(target, &spec, v);
            ui.p.text_in(rect(h.x, y - 7.0, h.w, 14.0), Align::Right, &text, st);
        };
        if h.h > 60.0 {
            say(a.y, spec.max, &faint);
            say(a.bottom(), spec.min, &faint);
        }
        say(h.center().y, now, &theme::number().size(10.5).color(if unit.is_some() { s.hue.base } else { theme::BONE_DIM }));
    }
}

impl Curves {
    /// The pointer on the strip. Returns the edit that is to be made.
    fn hands(&mut self, ui: &mut Ui, p: &Project, seat: &Seat, resp: &Response) -> Option<PointEdit> {
        let at = resp.pointer;
        let m = ui.mods();
        self.hover = match &self.edit {
            Some(_) => self.press.map(|p| p.1),
            None if resp.hovered => seat.grab(p, &self.chosen, at),
            None => None,
        };
        if resp.pressed {
            if ui.is_typing() {
                ui.clear_focus();
            }
            self.press = Some((Press::new(at, seat.time.tick(at.x), m), self.hover.unwrap_or(Grab::Nothing)));
            if (self.chosen.track, self.chosen.lane) != (seat.track, seat.lane) {
                self.chosen = Chosen { track: seat.track, lane: seat.lane, ..Chosen::default() };
            }
        }
        if resp.hovered || resp.held {
            let free = m.alt || matches!(self.edit, Some(PointEdit::Free { .. }));
            ui.set_cursor(self.hover.unwrap_or(Grab::Nothing).cursor(free));
        }
        let (press, grab) = self.press?;
        if resp.drag_started && self.edit.is_none() {
            self.edit = seat.begin(p, &mut self.chosen, &press, grab);
        }
        if let Some(e) = &mut self.edit {
            seat.pull(p, e, &mut self.chosen, at, m);
            ui.request_redraw();
        }
        let mut done = None;
        if resp.clicked && self.edit.as_ref().is_none_or(|e| !e.matters()) {
            done = seat.click(p, &mut self.chosen, &press, grab, ui.click_count() == 1);
        }
        if resp.double_clicked {
            done = seat.double_click(p, &press, grab, ui.time() - self.added < 0.6);
        }
        if resp.released || !ui.pointer_down() {
            self.press = None;
            done = self.edit.take().filter(PointEdit::matters).or(done);
        }
        done
    }
}

/// Lines at the bars, as in the grid above.
pub(super) fn bar_lines(ui: &mut Ui, s: &Scene, geo: &Geo, r: Rect) {
    let (from, to) = geo.visible();
    let bar = (s.bar as f64 * geo.x.scale) as f32;
    let every = [1, 4, 16, 64].into_iter().find(|n| bar * *n as f32 > 9.0).unwrap_or(256) * s.bar;
    let mut t: Tick = (from + s.base()).div_euclid(every) * every;
    while t < to + s.base() {
        ui.p.vline(geo.px(t - s.base()), r.y, r.bottom(), ui.p.hair(), theme::EDGE);
        t += every;
    }
}
