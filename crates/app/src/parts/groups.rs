//! What the arrangement and the mixer have in common about groups of tracks.

use innards_song::{Group, Project, Strip};
use innards_ui::theme;
use innards_ui::widgets::{Button, Level};
use innards_ui::{Rect, Ui};

use crate::desk::Desk;

/// As loud as the loudest of its tracks.
pub fn level(desk: &Desk, group: u64) -> [Level; 2] {
    let all = || desk.p.members(group).map(|t| desk.level(t.id));
    [0, 1].map(|i| Level { peak: all().map(|l| l.peak[i]).fold(0.0, f32::max), rms: all().map(|l| l.rms[i]).fold(0.0, f32::max) })
}

/// Mute and solo for all tracks of a group, at the right end of `line`.
pub fn buttons(ui: &mut Ui, desk: &mut Desk, g: &Group, line: &mut Rect, size: f32) {
    let size = size.min(line.h);
    let mut next = || {
        let r = line.take_right(size);
        line.take_right(3.0);
        r.centered(size, size)
    };
    let all = |f: fn(&Strip) -> bool| desk.p.members(g.id).all(|t| f(&t.strip));
    let (solo, mute) = (all(|s| s.solo), all(|s| s.mute));
    let r = next();
    let b = Button::new("S").id((g.id, "solo")).solid().on(solo).hue(theme::hue(0.235));
    if b.tip("Solo", "All tracks of this group").show(ui, r).clicked {
        desk.edit("Solo group", |p| each(p, g.id, |s| s.solo = !solo));
    }
    ui.name(&format!("solo group {}", g.name), r);
    let r = next();
    let b = Button::new("M").id((g.id, "mute")).solid().on(mute).hue(theme::NEUTRAL);
    if b.tip("Mute", "All tracks of this group").show(ui, r).clicked {
        desk.edit("Mute group", |p| each(p, g.id, |s| s.mute = !mute));
    }
    ui.name(&format!("mute group {}", g.name), r);
}

fn each(p: &mut Project, group: u64, f: impl Fn(&mut Strip)) {
    for id in p.members(group).map(|t| t.id).collect::<Vec<_>>() {
        if let Some(t) = p.track_mut(id) {
            f(&mut t.strip);
        }
    }
}
