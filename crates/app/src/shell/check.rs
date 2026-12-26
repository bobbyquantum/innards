//! In a browser nobody can know how late a microphone is, nor whether the
//! computer keeps up. A card in a corner tells, when the microphone is used
//! for the first time and when something is wrong with it.

use innards_song::TrackKind;
use innards_ui::theme;
use innards_ui::widgets::Button;
use innards_ui::{Align, Color, Icon, Rect, Sense, Ui, layer, rect};

use super::Shell;
use crate::audio;
use crate::delay::{Delay, Grade};

/// Seconds that it stays if nobody puts it away.
const STAY: f64 = 60.0;
const LINE: f32 = 17.0;

#[derive(Default)]
pub struct Check {
    /// Shown until then.
    until: Option<f64>,
    times: u32,
    /// It has come by itself, and it has come because of trouble.
    greeted: bool,
    warned: bool,
    /// Somebody wants to see it.
    pub open: bool,
}

/// Label, value, how good that is, words, and a button with its width.
type Row = (&'static str, String, Grade, String, Option<(&'static str, f32)>);

impl Grade {
    fn color(self) -> Color {
        match self {
            Grade::Good => theme::OK,
            Grade::Fair => theme::WARN,
            Grade::Bad => theme::HOT,
        }
    }
}

impl Shell {
    /// Returns whether it is there.
    pub(super) fn check(&mut self, ui: &mut Ui, stage: Rect) -> bool {
        let delay = audio::delay();
        let busy = self.desk.studio.load();
        if let Some(d) = delay.filter(|_| self.is_microphone_used()) {
            let late = self.desk.singer().is_some() && d.singing().0 == Grade::Bad;
            let trouble = late || d.pace(busy).0 == Grade::Bad;
            // Once each, or it would be in the way.
            if trouble && !self.check.warned || !d.sure && !self.check.greeted {
                self.check.open = true;
                self.check.warned |= trouble;
            }
            self.check.greeted = true;
        }
        if std::mem::take(&mut self.check.open) {
            self.check.times += self.check.until.is_none() as u32;
            self.check.until = Some(ui.time() + STAY);
        }
        let Some(until) = self.check.until else { return false };
        if self.desk.depth().len() < 2 || ui.time() > until {
            self.check.until = None;
            return false;
        }
        let shown = ui.animate_with(ui.id(("check", self.check.times)), 0.0, 1.0, 12.0);
        if self.check_card(ui, stage, delay, busy, shown) {
            self.check.until = None;
        }
        true
    }

    fn is_microphone_used(&self) -> bool {
        let on = self.desk.recording_on().and_then(|(t, _)| self.desk.p.track(t));
        self.desk.singer().is_some() || on.is_some_and(|t| t.kind == TrackKind::Audio)
    }

    /// Returns whether it is to be closed.
    fn check_card(&mut self, ui: &mut Ui, stage: Rect, delay: Option<Delay>, busy: f32, shown: f32) -> bool {
        let w = 340.0f32.min(stage.w - 24.0);
        let small = theme::small().color(theme::BONE_DIM.mix(theme::BONE, 0.45));
        let mut rows: Vec<Row> = Vec::new();
        if let Some(d) = delay {
            let (grade, text) = d.singing();
            rows.push(("You hear yourself", d.ms(), grade, text.into(), d.devices.then_some(("Plain", 64.0))));
            rows.push(match d.sure {
                true => ("Your takes", format!("moved by {:.0} ms", d.late * 1000.0), Grade::Good, "They land where you sang them.".into(), None),
                false => {
                    let text = "They may land a little late. Speakers on, then measure once: six chirps.";
                    ("Your takes", "not measured".into(), Grade::Fair, text.into(), Some(("Measure", 76.0)))
                }
            });
            let (grade, text) = d.pace(busy);
            let lighter = grade != Grade::Good && self.desk.studio.sample_rate() > 40_000.0 && !self.desk.is_recording();
            let here = if ui.is_touch() { "This device" } else { "This computer" };
            rows.push((here, d.work(busy), grade, text, lighter.then_some(("Lighter", 72.0))));
        }
        let none = "Record something on an audio track or press “Hear me”. Then this tells how late you hear yourself, and whether there are gaps.";
        let words: Vec<Vec<String>> = rows.iter().map(|r| ui.p.wrap(&r.3, &small, w - 32.0 - r.4.map_or(0.0, |b| b.1 + 10.0))).collect();
        let none = if rows.is_empty() { ui.p.wrap(none, &small, w - 32.0) } else { Vec::new() };
        let room = |lines: usize, button: bool| 20.0 + (lines as f32 * LINE).max(if button { 28.0 } else { 0.0 }) + 10.0;
        let h = 42.0 + rows.iter().zip(&words).map(|(r, t)| room(t.len(), r.4.is_some())).sum::<f32>() + none.len() as f32 * LINE + 6.0;
        let r = rect(stage.right() - w - 12.0, stage.bottom() - h - 12.0 + 6.0 * (1.0 - shown), w, h);
        // Messages come beside it, or above where there is no room.
        if stage.w < 800.0 {
            ui.toast_floor(r.y);
        }
        let (mut away, mut pressed) = (false, None);
        ui.overlay(layer::FLOATING, |ui| {
            ui.opacity(shown, |ui| {
                ui.interact(ui.id("check"), r, Sense::BLOCK);
                ui.name("microphone check", r);
                ui.p.frosted(r, theme::R_PLATE, theme::PLATE_HI.alpha(0.9), theme::BONE_FAINT);
                let mut x = r.inset_xy(16.0, 0.0);
                x.skip_top(8.0);
                let mut head = x.take_top(24.0);
                let cross = rect(r.right() - 34.0, head.y - 1.0, 28.0, 28.0);
                let b = Button::icon(Icon::Close).id("close check").ghost();
                away = b.tip("Close", "“Details” in the settings brings it back.").show(ui, cross).clicked;
                head.take_right(24.0);
                ui.p.text_in(head, Align::Left, "The microphone in this browser", &theme::strong());
                x.skip_top(10.0);
                for l in &none {
                    ui.p.text_in(x.take_top(LINE), Align::Left, l, &small);
                }
                for ((label, value, grade, _, button), lines) in rows.iter().zip(&words) {
                    let mut part = x.take_top(room(lines.len(), button.is_some()));
                    let top = part.take_top(20.0);
                    ui.p.text_in(top, Align::Left, label, &theme::small().color(theme::BONE_DIM));
                    ui.p.text_in(top, Align::Right, value, &theme::small().color(grade.color()));
                    if let Some((name, w)) = button {
                        let at = part.take_right(*w).take_top(28.0);
                        let busy = *name == "Measure" && audio::is_measuring();
                        let b = Button::new(if busy { "Listening…" } else { name }).id(name).enabled(!busy);
                        if b.show(ui, at).clicked {
                            pressed = Some(*name);
                        }
                    }
                    for l in lines {
                        ui.p.text_in(part.take_top(LINE), Align::Left, l, &small);
                    }
                }
            });
        });
        if let Some(name) = pressed {
            // Whoever uses it is still reading.
            self.check.until = Some(ui.time() + STAY);
            match name {
                "Measure" => self.desk.measure_microphone(),
                #[cfg(target_family = "wasm")]
                "Plain" => audio::Myself::Plain.want(&self.desk.library),
                #[cfg(target_family = "wasm")]
                _ => {
                    audio::Quality::Light.want(&self.desk.library);
                    self.desk.notice("Light sound from now on. The settings have the choice");
                }
                #[cfg(not(target_family = "wasm"))]
                _ => {}
            }
        }
        away
    }
}
