//! For fingers: what takes a key on a computer, in a strip along the edge of
//! the window. It is there while fingers are used.

use innards_ui::widgets::Palette;
use innards_ui::{Align, Icon, Mods, Rect, Response, Sense, Tip, Ui, theme, vec2};

use super::Shell;

/// Height of the strip, or its width at the side.
pub(super) const STRIP: f32 = 48.0;

/// Switches in place of keys that are held.
#[derive(Default)]
pub struct Strip {
    /// Like alt: what is dragged is copied.
    copy: bool,
    /// Like shift: taps add to what is chosen.
    several: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    /// A command by its keys: whatever they do in the current view.
    Keys(&'static str),
    Split,
    Copy,
    Several,
    Value,
    Piano,
    Find,
}

type Entry = (Tool, &'static str, Icon, &'static str);

const TOOLS: [Entry; 10] = [
    (Tool::Keys("cmd+z"), "Undo", Icon::Undo, "Also a tap with two fingers."),
    (Tool::Keys("cmd+shift+z"), "Redo", Icon::Redo, "Also a tap with three fingers."),
    (Tool::Keys("cmd+d"), "Duplicate", Icon::Duplicate, "Puts another one behind it."),
    (Tool::Keys("backspace"), "Delete", Icon::Trash, "What is chosen."),
    (Tool::Split, "Split", Icon::Scissors, "At the playhead."),
    (Tool::Copy, "Copy", Icon::Copy, "While it is on, what you drag is copied. In place of the alt key."),
    (Tool::Several, "Several", Icon::Layers, "While it is on, taps add to what is chosen. In place of the shift key."),
    (Tool::Value, "Value", Icon::Keyboard, "Type the value of the knob or fader you moved last."),
    (Tool::Piano, "Keys", Icon::Piano, "Play the chosen track."),
    (Tool::Find, "Find", Icon::Search, "Commands, devices, presets, songs by name."),
];

impl Shell {
    /// `small`: undo and the search have a place elsewhere.
    pub(super) fn strip(&mut self, ui: &mut Ui, r: Rect, small: bool) {
        self.desk.aside = Some(r);
        ui.interact(ui.id("strip"), r, Sense::BLOCK);
        ui.p.fill(r, 0.0, theme::PLATE.alpha(0.85));
        let hair = ui.p.hair();
        let upright = r.h > r.w;
        if upright {
            ui.p.vline(r.x, r.y, r.bottom(), hair, theme::EDGE);
        } else {
            ui.p.hline(r.x, r.right(), r.y, hair, theme::EDGE);
        }
        let elsewhere = |t: &Entry| small && matches!(t.0, Tool::Keys("cmd+z") | Tool::Find);
        let tools: Vec<&Entry> = TOOLS.iter().filter(|t| !elsewhere(t)).collect();
        let long = if upright { r.h } else { r.w };
        let each = (long / tools.len() as f32).min(92.0);
        let start = if upright { r.y } else { r.x + (r.w - each * tools.len() as f32) * 0.5 };
        for (i, (tool, name, icon, text)) in tools.into_iter().enumerate() {
            let at = start + i as f32 * each;
            let cell = if upright { Rect { y: at, h: each, ..r } } else { Rect { x: at, w: each, ..r } };
            let command = self.command_of(ui, *tool);
            let (on, enabled) = match tool {
                Tool::Copy => (self.strip.copy, true),
                Tool::Several => (self.strip.several, true),
                Tool::Piano => (self.keys.on, true),
                Tool::Value => (false, ui.can_type_value()),
                Tool::Find => (false, true),
                Tool::Keys(_) | Tool::Split => (false, command.is_some()),
            };
            let resp = cell_button(ui, cell, name, *icon, on, enabled);
            match tool {
                Tool::Piano => self.piano_at = Some(cell),
                Tool::Find => self.search_at = Some(cell),
                _ => {}
            }
            ui.tooltip(&resp, || Tip::new(*name).text(*text));
            if !(resp.clicked && enabled) {
                continue;
            }
            match tool {
                Tool::Copy => self.strip.copy = !on,
                Tool::Several => self.strip.several = !on,
                Tool::Piano => self.keys.on = !on,
                Tool::Value => ui.type_value(),
                Tool::Find => Palette::open(ui),
                Tool::Keys(_) | Tool::Split => command.into_iter().for_each(|c| ui.invoke(c)),
            }
        }
    }

    /// Whether there is a strip now; keeps its switches in force.
    pub(super) fn has_strip(&mut self, ui: &mut Ui) -> bool {
        self.desk.aside = None;
        let on = ui.is_touch() && self.desk.depth().len() > 1;
        if !on {
            self.strip = Strip::default();
        }
        let mods = Mods { alt: self.strip.copy, shift: self.strip.several, ..Mods::NONE };
        ui.hold_mods(mods);
        // The keyboard on the screen needs the room.
        on && !(ui.is_typing() && ui.window().h < 480.0)
    }

    /// What `tool` would do at the moment, if anything.
    fn command_of(&self, ui: &Ui, tool: Tool) -> Option<innards_ui::Id> {
        let mut all = ui.commands().iter();
        let found = match tool {
            Tool::Keys(k) => {
                let keys = innards_ui::Shortcut::parse(k);
                all.find(|c| c.shortcut == keys)
            }
            Tool::Split => all.find(|c| c.name.starts_with("Split")),
            _ => None,
        };
        found.map(|c| c.id)
    }
}

/// An icon with its name below, big enough for a thumb.
pub(super) fn cell_button(ui: &mut Ui, r: Rect, name: &str, icon: Icon, on: bool, enabled: bool) -> Response {
    let resp = ui.interact(ui.id(("cell", name)), r, Sense::CLICK);
    ui.name(name, r);
    let lit = ui.animate_bool(resp.id.with("on"), on);
    let down = resp.held && enabled;
    if on || lit > 0.01 || down {
        let ground = theme::BONE.alpha(0.13 * lit + if down { 0.08 } else { 0.0 });
        ui.p.fill(r.inset(3.0), theme::R_CONTROL, ground);
    }
    let c = match enabled {
        true => theme::BONE_DIM.mix(theme::BONE, 0.4 + 0.6 * lit),
        false => theme::BONE_FAINT,
    };
    let middle = r.center();
    ui.p.icon(icon, vec2(middle.x, middle.y - 6.0), 17.0, c);
    let st = theme::small().size(9.5).color(c);
    let line = Rect { y: middle.y + 5.0, h: 13.0, ..r };
    let text = ui.p.ellipsize(name, &st, r.w - 2.0);
    ui.p.text_in(line, Align::Center, &text, &st);
    resp
}
