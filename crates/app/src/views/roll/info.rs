//! The chosen notes in numbers: pitch, start, length, velocity.

use innards_ui::widgets::{NumberField, TextField, TextStatus, Unit, ValueRange};
use innards_ui::{Align, Rect, Tip, Ui, theme};

use super::Roll;
use super::scene::{Rows, Scene, length, parse_key, parse_length, parse_position, position};
use crate::desk::Desk;
use crate::notes::{Phrase, harmony};

const FIELDS: [(&str, f32, &str); 3] = [
    ("Pitch", 58.0, "Type a note name, like F♯3 or eb4."),
    ("Start", 74.0, "Bar, beat and sixteenth. Type a new position, like 3.2.1."),
    ("Length", 74.0, "Type a note value like 1/8, 1/4T or 1/16., or a number of beats."),
];
const VEL_W: f32 = 48.0;

#[derive(Default)]
pub struct Info {
    /// What is being typed.
    text: [String; 3],
    /// Which of them.
    editing: Option<usize>,
    /// Undo step of the velocity being turned, and the notes before.
    key: u64,
    before: Option<Phrase>,
}

impl Info {
    pub fn leave(&mut self) {
        *self = Self::default();
    }
}

impl Roll {
    /// Width that [`Self::info`] wants for this choice.
    pub(super) fn info_width(&self, s: &Scene) -> f32 {
        if self.pick().is_empty() {
            return 0.0;
        }
        let fields: f32 = FIELDS.iter().map(|f| f.1 + 4.0).sum();
        fields + VEL_W + if self.phrase(s).pick.len() > 1 { 92.0 } else { 0.0 }
    }

    pub(super) fn info(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, rows: &Rows, r: Rect) {
        let p = self.phrase(s);
        let Some(first) = p.order().first().map(|i| p.notes[*i].clone()) else { return };
        let mut r = r;
        if p.pick.len() > 1 {
            let keys: Vec<u8> = p.picked().map(|n| s.sounding(n.key)).collect();
            let together = p.chords(120).len() == 1;
            let chord = if together && !rows.drums() { harmony::name(&keys, s.key) } else { None };
            let text = chord.unwrap_or_else(|| format!("{} notes", p.pick.len()));
            let c = r.take_left(86.0);
            ui.p.text_in(c, Align::Right, &text, &theme::strong().color(s.hue.base));
            r.take_left(6.0);
        }
        let base = s.base();
        let now = [
            rows.name(first.key),
            position(first.start + base, s.bar, s.beat),
            length(first.len),
        ];
        for (i, (name, w, help)) in FIELDS.into_iter().enumerate() {
            let c = r.take_left(w);
            r.take_left(4.0);
            let field = TextField::new(("info", i)).bare().style(theme::number().color(theme::BONE));
            let id = field.id(ui);
            // A field that has just been left still has to give its value.
            if !ui.has_focus(id) && self.info.editing != Some(i) {
                self.info.text[i].clone_from(&now[i]);
            }
            let hair = ui.p.hair();
            ui.p.plate(c, theme::R_CONTROL, theme::FILM.alpha(0.5), hair, theme::EDGE.alpha(0.8));
            let mut text = std::mem::take(&mut self.info.text[i]);
            let out = field.show(ui, c.inset_xy(7.0, 0.0), &mut text);
            if matches!(out.status, TextStatus::Submitted | TextStatus::Left) && text != now[i] {
                self.set_field(desk, s, i, &text, &p);
            }
            if out.status == TextStatus::Submitted {
                ui.clear_focus();
            }
            if out.status == TextStatus::Editing {
                self.info.editing = Some(i);
            } else if self.info.editing == Some(i) {
                self.info.editing = None;
            }
            self.info.text[i] = text;
            ui.name(name, c);
            ui.tooltip(&out.response, || Tip::new(name).value(now[i].as_str()).text(help));
        }
        let mut vel = first.vel * 100.0;
        let c = r.take_left(VEL_W);
        let field = NumberField::new("Velocity").range(ValueRange::stepped(1.0, 100.0, 1.0)).unit(Unit::Count(" %"));
        let out = field.default(80.0).tip("Drag up or down, or type.").show(ui, c, &mut vel);
        if out.edit.began {
            self.info.key = self.next_gesture();
            self.info.before = None;
        }
        if out.edit.changed {
            // Always from where they were, or loud notes that have reached the
            // top would stay with the others on the way back.
            let mut q = self.info.before.take().filter(|b| b.pick == p.pick).unwrap_or(p);
            self.info.before = Some(q.clone());
            let first = q.order().first().map_or(0.0, |i| q.notes[*i].vel);
            q.louder(vel / 100.0 - first);
            self.put(desk, "Change velocity", Some(self.info.key), q);
        }
        if out.edit.ended {
            self.info.before = None;
            desk.seal();
        }
    }

    /// Several notes go along with the first.
    fn set_field(&mut self, desk: &mut Desk, s: &Scene, field: usize, text: &str, p: &Phrase) {
        let Some(first) = p.order().first().map(|i| p.notes[*i].clone()) else { return };
        let mut q = p.clone();
        let done = match field {
            0 => parse_key(text, first.key).map(|k| q.shift(0, k as i32 - first.key as i32)),
            1 => parse_position(text, s.bar, s.beat).map(|t| q.shift(t - s.base() - first.start, 0)),
            _ => parse_length(text).map(|l| q.each(|n| n.len = l)),
        };
        if done.is_none() {
            return desk.complain(format!("“{text}” is not a {}", FIELDS[field].0.to_lowercase()));
        }
        q.tidy();
        self.put(desk, ["Change pitch", "Move notes", "Change length"][field], None, q);
    }
}
