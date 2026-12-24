//! What a knob or fader shows of the controller that moves it, and how one is
//! chosen: a row in its menu, and a card that waits for somebody to turn
//! something.

use innards_song::{Control, Target};
use innards_ui::widgets::{Button, Menu};
use innards_ui::{Align, Icon, Id, Key, Sense, Tip, Ui, Vec2, layer, rect, theme};

use super::lanes::target_name;
use crate::desk::Desk;
use crate::desk::links::Hint;
use crate::midi::Access;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkAct {
    Learn,
    Forget,
}

/// What the menu of a control says about controllers.
pub fn rows(m: &mut Menu, link: Option<&Control>) -> Option<LinkAct> {
    let mut out = None;
    if m.item_with(Icon::Knob, "Move it with a controller…", "") {
        out = Some(LinkAct::Learn);
    }
    if let Some(c) = link
        && m.item_with(Icon::Close, &format!("Forget the controller (CC {})", c.number), "")
    {
        out = Some(LinkAct::Forget);
    }
    out
}

pub fn act(desk: &mut Desk, track: u64, target: &Target, act: LinkAct) {
    match act {
        LinkAct::Learn => desk.learn(track, target),
        LinkAct::Forget => desk.forget_link(track, target),
    }
}

/// A small sign on a control that a controller moves. When the hardware
/// stands elsewhere, it says which way to turn.
pub fn mark(ui: &mut Ui, desk: &Desk, track: u64, target: &Target, id: Id, at: Vec2) {
    let Some(t) = desk.p.track(track) else { return };
    if desk.learning().is_some_and(|l| (l.0, l.1) == (track, target)) {
        let beat = 0.5 + 0.5 * (ui.time() as f32 * 5.0).sin();
        ui.p.with_glow(1.0 + beat, |p| p.circle(at, 2.5 + beat, theme::BONE));
        return;
    }
    let Some(c) = t.link(target) else { return };
    let r = rect(at.x - 7.0, at.y - 7.0, 14.0, 14.0);
    let resp = ui.interact(id.with("controller"), r, Sense::HOVER);
    let name = target_name(&desk.p, t, target).0;
    ui.name(&format!("controller of {}", name.to_lowercase()), r);
    let waiting = desk.waiting(t, target);
    let (icon, size, color) = match waiting {
        Some(w) => (if w.up { Icon::ChevronUp } else { Icon::ChevronDown }, 12.0, theme::BONE),
        None => (Icon::Knob, 9.0, theme::BONE_DIM),
    };
    ui.p.icon(icon, at, size, color);
    let from = if c.from.is_empty() { "A controller".to_string() } else { c.from.clone() };
    ui.tooltip(&resp, || {
        let text = match waiting {
            Some(w) => format!("The controller stands elsewhere. Turn it {} to pick this up.", if w.up { "up" } else { "down" }),
            None => format!("{from} moves this. Right-click to forget it."),
        };
        Tip::new(name).value(format!("CC {}", c.number)).text(text)
    });
}

/// While a knob waits for its controller, Esc is for that alone.
pub fn escape(ui: &mut Ui, desk: &mut Desk) {
    if desk.learning().is_some() && ui.key_pressed(Key::Escape) {
        ui.consume_key(Key::Escape);
        desk.stop_learning();
    }
}

/// “Turn something”, below `top`.
pub fn card(ui: &mut Ui, desk: &mut Desk, top: f32) {
    let Some((track, target, hint)) = desk.learning() else { return };
    let name = desk.what_is_linked(track, target);
    let connected = desk.controllers();
    let access = desk.midi_access();
    let more = match (hint, access) {
        (_, Access::Off | Access::Refused) => "The browser has to allow it first.".into(),
        (_, Access::Asking) => "The browser is asking you whether it may.".into(),
        (_, Access::Missing) => "This browser can’t use them. Chrome, Edge and Firefox can.".into(),
        _ if connected.is_empty() => "None is connected. It will be found when you plug it in.".into(),
        (Hint::Turn, _) => format!("Listening to {}", connected.join(", ")),
        (Hint::GoOn, _) => "Go on turning…".into(),
        (Hint::Wait, _) => "One moment…".into(),
        (Hint::OtherWay, _) => "Now turn it the other way.".into(),
        (Hint::Foreign, _) => "It speaks NRPN. Set it to send CC, or take another one.".into(),
    };
    let ask = matches!(access, Access::Off | Access::Refused);
    let w = ui.window();
    let wide = 420.0f32.min(w.w - 16.0);
    let r = rect(w.center().x - wide * 0.5, top + 10.0, wide, 56.0);
    let mut stop = false;
    let mut allow = false;
    ui.overlay(layer::POPUP, |ui| {
        ui.p.frosted(r, theme::R_PLATE, theme::PLATE.alpha(0.86), theme::EDGE);
        let mut inner = r.inset_xy(14.0, 10.0);
        let at = inner.take_right(62.0).centered(62.0, 24.0);
        stop = Button::new("Cancel").id("cancel linking").ghost().show(ui, at).clicked;
        if ask {
            inner.take_right(8.0);
            let at = inner.take_right(74.0).centered(74.0, 24.0);
            allow = Button::new("Allow").id("allow controllers").show(ui, at).clicked;
        }
        inner.take_right(10.0);
        let line = inner.take_top(18.0);
        crate::parts::tight_name(ui, line, &format!("Turn something to move “{name}”"), &theme::strong());
        ui.p.with_clip(inner, 0.0, |p| p.text_in(inner, Align::Left, &more, &theme::small().color(theme::BONE_DIM)));
    });
    ui.name(&format!("linking {name}"), r);
    ui.request_redraw();
    #[cfg(target_family = "wasm")]
    if allow {
        desk.use_midi(true);
    }
    #[cfg(not(target_family = "wasm"))]
    let _ = allow;
    if stop {
        desk.stop_learning();
    }
}
