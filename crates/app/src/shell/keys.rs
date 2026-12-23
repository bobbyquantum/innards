//! The computer keyboard as a piano.

use innards_song::Event;
use innards_ui::Ui;

use crate::desk::Desk;

/// Two rows like the black and white keys, by position on the keyboard.
const LAYOUT: &str = "awsedftgyhujkolp;'";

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

    fn release(&mut self, desk: &Desk) {
        for (_, key) in std::mem::take(&mut self.held) {
            self.send(desk, Event::off(key));
        }
    }

    fn send(&self, desk: &Desk, e: Event) {
        desk.studio.live_sender().send(e);
    }
}
