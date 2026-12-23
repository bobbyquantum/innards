//! The computer keyboard as a piano.

use innards_song::Event;
use innards_ui::{Align, Rect, Ui, rect, theme};

use crate::desk::Desk;

/// Two rows like the black and white keys, by position on the keyboard.
const LAYOUT: &str = "awsedftgyhujkolp;'";

/// The keyboard around them: how far each row is moved, and its letters.
const ROWS: [(f32, &str); 3] = [(0.0, "qwertyuiop[]"), (0.4, "asdfghjkl;'"), (0.9, "zxcvbnm,./")];

pub struct Keys {
    pub on: bool,
    /// Key of the `a` position.
    base: i32,
    velocity: f32,
    /// Position on the keyboard → note, so that releases find their note.
    held: Vec<(char, u8)>,
}

impl Default for Keys {
    fn default() -> Self {
        Self { on: false, base: 60, velocity: 0.8, held: Vec::new() }
    }
}

impl Keys {
    pub fn play(&mut self, ui: &mut Ui, desk: &Desk) {
        if !self.on {
            self.release(desk);
            return;
        }
        for e in ui.key_events() {
            let Some(c) = e.position else { continue };
            if !e.pressed {
                if let Some(i) = self.held.iter().position(|h| h.0 == c) {
                    let (_, key) = self.held.swap_remove(i);
                    self.send(desk, Event::off(key));
                }
                continue;
            }
            if e.mods.any() {
                continue;
            }
            let step = LAYOUT.chars().position(|l| l == c);
            match c {
                'z' => self.base = (self.base - 12).max(0),
                'x' => self.base = (self.base + 12).min(96),
                'c' => self.velocity = (self.velocity - 0.1).max(0.1),
                'v' => self.velocity = (self.velocity + 0.1).min(1.0),
                _ if step.is_none() => continue,
                _ => {}
            }
            ui.consume_key(e.key);
            if let Some(n) = step
                && !e.repeat
            {
                let key = (self.base + n as i32).clamp(0, 127) as u8;
                self.held.push((c, key));
                self.send(desk, Event::on(key, self.velocity));
            }
        }
    }

    /// First and last note, for the tooltip.
    pub fn range(&self) -> (u8, u8) {
        (self.base as u8, (self.base + LAYOUT.len() as i32 - 1).min(127) as u8)
    }

    /// The letter keys with the notes they play.
    pub fn picture(&self, ui: &mut Ui, r: Rect) {
        let hue = theme::hue(0.555);
        let step = (r.w / 12.4).min(r.h / 3.0);
        let cap = step - 4.0;
        let left = r.x + (r.w - step * 12.4) / 2.0;
        for (row, (offset, keys)) in ROWS.into_iter().enumerate() {
            for (i, c) in keys.chars().enumerate() {
                let at = rect(left + (offset + i as f32) * step, r.y + row as f32 * step, cap, cap);
                let note = LAYOUT.chars().position(|l| l == c).map(|n| (self.base + n as i32).clamp(0, 127) as u8);
                let act = match c {
                    'z' => "oct −",
                    'x' => "oct +",
                    'c' => "softer",
                    'v' => "louder",
                    _ => "",
                };
                let held = self.held.iter().any(|h| h.0 == c);
                let on = note.is_some() || !act.is_empty();
                // The upper row are the black keys.
                let ground = match (held, note, row) {
                    (true, ..) => hue.base.alpha(0.8),
                    (_, Some(_), 1) => theme::BONE.alpha(0.13),
                    _ => theme::FILM.alpha(0.7),
                };
                let edge = if on { theme::BONE_FAINT } else { theme::EDGE.alpha(0.6) };
                ui.p.plate(at, 4.0, ground, ui.p.hair(), edge);
                let mut x = at.inset_xy(5.0, 3.0);
                let letter = c.to_uppercase().to_string();
                let ink = if on { theme::BONE } else { theme::BONE_FAINT };
                ui.p.text_in(x.take_top(13.0), Align::Left, &letter, &theme::small().size(11.0).color(ink));
                let label = note.map_or(act.to_string(), innards_song::note_name);
                let st = theme::small().size(theme::T_TINY).color(theme::BONE_DIM);
                ui.p.text_in(x.take_bottom(12.0), Align::Right, &label, &st);
            }
        }
    }

    fn release(&mut self, desk: &Desk) {
        for (_, key) in std::mem::take(&mut self.held) {
            self.send(desk, Event::off(key));
        }
    }

    fn send(&self, desk: &Desk, e: Event) {
        desk.studio.live_sender().send(e);
    }
}
