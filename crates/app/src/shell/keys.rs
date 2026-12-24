//! The computer keyboard as a piano.

use innards_song::Event;
use innards_ui::widgets::{KeyPlay, Piano};
use innards_ui::{Align, Icon, Key, Rect, Sense, Tip, Ui, layer, rect, theme};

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
    /// What fingers hold on the keyboard of the screen, and whether that was
    /// there in the last frame.
    fingered: Vec<u8>,
    shown: bool,
    /// Notes played since they were switched on: the picture goes once it is
    /// clear how this works.
    played: u32,
    /// The picture was sent away.
    known: bool,
}

/// The one letter that is a command also while the others play.
const RECORD: char = 'r';

/// So many notes explain the picture.
const LEARNT: u32 = 12;

impl Default for Keys {
    fn default() -> Self {
        Self { on: false, base: 60, velocity: 0.8, held: Vec::new(), fingered: Vec::new(), shown: false, played: 0, known: false }
    }
}

impl Keys {
    pub fn play(&mut self, ui: &mut Ui, desk: &Desk) {
        if !std::mem::take(&mut self.shown) {
            for key in std::mem::take(&mut self.fingered) {
                self.send(desk, Event::off(key));
            }
        }
        if !self.on {
            self.played = 0;
            self.release(desk);
            return;
        }
        // One can be let go of while another window, a text or a menu gets
        // the keys.
        while let Some(i) = self.held.iter().position(|h| !ui.is_place_down(h.0)) {
            let (_, key) = self.held.swap_remove(i);
            self.send(desk, Event::off(key));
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
                // Recording is what one plays for. It is easily brushed
                // between two notes, though.
                _ if e.key == Key::Char(RECORD) && self.held.is_empty() => continue,
                // The other letters do nothing: they are too close.
                _ if step.is_none() && !c.is_alphabetic() => continue,
                _ => {}
            }
            ui.consume_key(e.key);
            if let Some(n) = step
                && !e.repeat
            {
                let key = (self.base + n as i32).clamp(0, 127) as u8;
                self.played += 1;
                self.held.push((c, key));
                self.send(desk, Event::on(key, self.velocity));
            }
        }
    }

    /// Of the keyboard on the screen.
    pub fn height(room: Rect) -> f32 {
        (room.h * 0.3).clamp(96.0, 190.0)
    }

    /// For fingers: the keys themselves, as many as there is room for.
    pub fn piano(&mut self, ui: &mut Ui, desk: &Desk, r: Rect) {
        ui.p.fill(r, 0.0, theme::PLATE);
        let mut x = r.inset(4.0);
        let side = x.take_left(44.0);
        x.take_left(4.0);
        for (i, (name, icon, by)) in [("Higher", Icon::ChevronUp, 12), ("Lower", Icon::ChevronDown, -12)].into_iter().enumerate() {
            let at = rect(side.x, side.y + i as f32 * side.h * 0.5, side.w, side.h * 0.5);
            if super::strip::cell_button(ui, at, name, icon, false, true).clicked {
                self.base = (self.base + by).clamp(24, 96);
            }
        }
        // White keys as wide as a finger.
        const WHITES: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
        let n = ((x.w / 44.0) as usize).clamp(7, 29) - 1;
        let first = (self.base - 12 * (n as i32 / 14)).clamp(0, 108);
        let last = (first + 12 * (n / 7) as i32 + WHITES[n % 7]).min(127);
        let track = desk.played().and_then(|t| desk.p.track(t));
        let hue = track.map_or(theme::NEUTRAL, |t| crate::parts::hue_of(t));
        let played = Piano::new("keys").hue(hue).range(first as u8, last as u8).show(ui, x).played;
        ui.name("keyboard", x);
        self.shown = true;
        for k in played {
            let e = match k {
                KeyPlay::On(key, vel) => {
                    self.fingered.push(key);
                    Event::on(key, vel)
                }
                KeyPlay::Off(key) => {
                    self.fingered.retain(|k| *k != key);
                    Event::off(key)
                }
            };
            self.send(desk, e);
        }
    }

    /// First and last note, for the tooltip.
    pub fn range(&self) -> (u8, u8) {
        (self.base as u8, (self.base + LAYOUT.len() as i32 - 1).min(127) as u8)
    }

    /// Under the switch, while the keys are new: which one plays what, and
    /// what it is that plays.
    pub fn lesson(&mut self, ui: &mut Ui, desk: &Desk, under: Rect) {
        if !self.on || self.known || ui.is_touch() || self.played >= LEARNT || ui.any_popup_open() {
            return;
        }
        let (w, h) = (548.0, 178.0);
        let r = rect((under.right() - w + 60.0).min(ui.window().w - w - 8.0), under.bottom() + 12.0, w, h);
        let target = desk.played().and_then(|t| desk.p.track(t));
        let text = target.map_or("Select a track with an instrument to play it".to_string(), |t| format!("Your letter keys play {}", t.name));
        ui.overlay(layer::POPUP, |ui| {
            ui.interact(ui.id("lesson"), r, Sense::BLOCK);
            ui.p.frosted(r, theme::R_PLATE, theme::PLATE_HI.alpha(0.82), theme::BONE_FAINT);
            let mut x = r.inset(12.0);
            let mut head = x.take_top(20.0);
            let close = head.take_right(20.0);
            let resp = ui.interact(ui.id("away"), close, Sense::CLICK);
            ui.name("Hide the keys", close);
            let color = ui.hover_mix(&resp, theme::BONE_DIM, theme::BONE);
            ui.p.icon(Icon::Close, close.center(), 11.0, color);
            ui.tooltip(&resp, || Tip::new("Hide the picture").text("The keys keep playing."));
            self.known |= resp.clicked;
            let text = ui.p.ellipsize(&text, &theme::strong(), head.w);
            ui.p.text_in(head, Align::Left, &text, &theme::strong());
            x.skip_top(8.0);
            self.picture(ui, x, &desk.p.key);
        });
    }

    /// The letter keys with the notes they play, spelled as in the song.
    pub fn picture(&self, ui: &mut Ui, r: Rect, key: &innards_song::Key) {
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
                    'c' => "soft",
                    'v' => "loud",
                    RECORD => "rec",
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
                let label = note.map_or(act.to_string(), |n| key.note_name(n));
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
