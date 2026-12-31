//! What the menu of a knob says about [`Spares`].

use innards_ui::Icon;
use innards_ui::widgets::Menu;

use crate::desk::Desk;
use crate::desk::spares::{SPARES, Spares};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Give,
    TakeBack(usize),
}

/// `is_there` tells which knobs there are.
pub fn row(m: &mut Menu, all: &Spares, knob: &str, is_there: impl Fn(&str) -> bool) -> Option<Act> {
    if all.is_known(knob) {
        return None;
    }
    m.separator();
    if let Some(i) = all.of(knob) {
        m.heading(&format!("Elsewhere: “{knob}”, spare knob {}", i + 1));
        return m.item_with(Icon::Close, &format!("Take spare knob {} back", i + 1), "").then_some(Act::TakeBack(i));
    }
    if let Some(i) = all.free(is_there) {
        return m.item_with(Icon::Automation, &format!("Give it spare knob {}, to automate it", i + 1), "").then_some(Act::Give);
    }
    m.heading(&format!("All {SPARES} spare knobs are taken"));
    None
}

pub fn act(desk: &mut Desk, device: u64, knob: &str, act: Act) {
    let there = desk.p.device(device).map_or(Vec::new(), |d| d.1.param_specs());
    let Some(all) = &mut desk.spares else { return };
    match act {
        Act::Give => _ = all.give(knob, |n| there.iter().any(|s| s.name == n)),
        Act::TakeBack(i) => all.take_back(i),
    }
}
