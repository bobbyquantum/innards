//! What a fader or knob shows of its automation, and how one gets from the
//! one to the other.

use innards_song::{Lane, Point, Target, Track};
use innards_ui::widgets::Menu;
use innards_ui::{Cursor, Icon, Id, Response, Sense, Tip, Ui, Vec2, rect, theme};

use super::{position, resting, spec, target_name};
use crate::desk::{Desk, Place};
use crate::parts::links;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnobAct {
    Show,
    TurnOff,
    Remove,
}

/// Where automation has a control right now, if it is in charge.
pub fn moved(desk: &Desk, t: &Track, target: &Target) -> Option<f32> {
    let l = t.lane(target).filter(|l| !l.off && !desk.holds(t.id, target))?;
    let spec = spec(t, target)?;
    position(&l.points, &spec, desk.now()).map(|u| spec.from_unit(u))
}

/// Where a control stands: with its curve, or where a hand has put it. Faders
/// and knobs show this, and whoever grabs one goes on from there.
pub fn shown(desk: &Desk, t: &Track, target: &Target, rest: f32) -> f32 {
    moved(desk, t, target).unwrap_or(rest)
}

/// The last sentence of a control's tooltip.
pub fn note(lane: Option<&Lane>) -> &'static str {
    match lane {
        None => "Right-click to automate it.",
        Some(l) if l.off => "Its automation is turned off. Right-click for more.",
        Some(_) => "Automated: click the small curve to see how it moves.",
    }
}

/// What the menu of a control says about automation.
pub fn knob_rows(m: &mut Menu, lane: Option<&Lane>) -> Option<KnobAct> {
    let mut out = None;
    let Some(l) = lane else {
        return m.item_with(Icon::Automation, "Automate", "").then_some(KnobAct::Show);
    };
    if m.item_with(Icon::Automation, "Show automation", "") {
        out = Some(KnobAct::Show);
    }
    if m.check("Automation on", !l.off) {
        out = Some(KnobAct::TurnOff);
    }
    if m.item_with(Icon::Trash, "Remove automation", "") {
        out = Some(KnobAct::Remove);
    }
    out
}

pub fn knob_act(desk: &mut Desk, track: u64, target: &Target, act: KnobAct) {
    match act {
        KnobAct::Show => show(desk, track, target),
        KnobAct::TurnOff => desk.edit("Switch automation", |p| {
            if let Some(t) = p.track_mut(track) {
                let l = t.lane_mut(target.clone());
                l.off = !l.off;
            }
        }),
        KnobAct::Remove => desk.edit("Remove automation", |p| {
            if let Some(t) = p.track_mut(track) {
                t.automation.retain(|l| l.target != *target);
            }
        }),
    }
}

/// Go to the lane of a control, in the arrangement. If it has none it gets
/// one that starts with how the control stands now.
fn show(desk: &mut Desk, track: u64, target: &Target) {
    let Some(t) = desk.p.track(track) else { return };
    let Some(spec) = spec(t, target) else { return };
    let (value, tick) = (resting(t, target, &spec), desk.cursor);
    let empty = t.lane(target).is_none_or(|l| l.points.is_empty());
    if empty {
        let what = target_name(&desk.p, t, target).0.to_lowercase();
        desk.edit(&format!("Automate {what}"), |p| {
            if let Some(t) = p.track_mut(track) {
                t.show_automation = true;
                let lane = t.lane_mut(target.clone());
                if lane.points.is_empty() {
                    lane.insert(Point { tick, value, bend: 0.0, hold: false });
                }
            }
        });
    }
    desk.look(&[track], |t| t.show_automation = true);
    desk.show_lane = Some((track, Some(target.clone())));
    desk.go([] as [Place; 0]);
}

/// A small curve on a control that has automation. A click leads to it.
pub fn mark(ui: &mut Ui, desk: &mut Desk, track: u64, target: &Target, id: Id, at: Vec2) {
    let Some((t, l)) = desk.p.track(track).and_then(|t| Some((t, t.lane(target)?))) else { return };
    let (hue, off) = (crate::parts::hue_of(t), l.off);
    let r = rect(at.x - 8.0, at.y - 8.0, 16.0, 16.0);
    let resp = ui.interact(id.with("automation"), r, Sense::CLICK);
    let name = target_name(&desk.p, t, target).0;
    ui.name(&format!("automation of {}", name.to_lowercase()), r);
    let rest = if off { theme::BONE_FAINT } else { hue.base };
    let c = ui.hover_mix(&resp, rest, hue.bright);
    if resp.hovered {
        ui.set_cursor(Cursor::Pointer);
        ui.p.fill(r, theme::R_CONTROL, theme::PLATE_HI);
    }
    ui.p.icon(Icon::Automation, r.center(), 11.0, c);
    ui.tooltip(&resp, || Tip::new(format!("{name} is automated")).text(if off { "It is turned off. Click to see the curve." } else { "Click to see and change how it moves." }));
    if resp.clicked {
        show(desk, track, target);
    }
}

/// The menu of a fader that has no other.
pub fn offer(ui: &mut Ui, desk: &mut Desk, resp: &Response, track: u64, target: &Target) {
    let Some(t) = desk.p.track(track) else { return };
    let (mut act, mut link) = (None, None);
    ui.context_menu(resp, |m| {
        m.heading(&target_name(&desk.p, t, target).0);
        act = knob_rows(m, t.lane(target));
        link = links::rows(m, t.link(target));
    });
    if let Some(act) = link {
        links::act(desk, track, target, act);
    }
    if let Some(act) = act {
        knob_act(desk, track, target, act);
    }
}
