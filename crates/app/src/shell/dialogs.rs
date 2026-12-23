//! Dialogs and file panels.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use innards_ui::theme;
use innards_ui::widgets::{Button, Switch, progress};
use innards_ui::{Align, Ui, Waker, vec2};

use super::Shell;
use crate::desk::{Desk, Wish};

/// What to do once unsaved work is safe.
#[derive(Clone)]
pub enum Ask {
    New,
    Open(Wish),
    Quit,
}

enum Purpose {
    Open,
    SaveAs,
    Import,
    Export { stems: bool, range: Option<(i64, i64)> },
}

/// A file panel of the system that is open.
struct Panel {
    purpose: Purpose,
    answer: Receiver<Option<PathBuf>>,
}

#[derive(Default)]
pub struct Dialogs {
    pub export_open: bool,
    pub settings_open: bool,
    stems: bool,
    only_loop: bool,
    /// Waits for "save changes?".
    guarded: Option<Ask>,
    /// Go ahead as soon as saving is done.
    after_save: Option<Ask>,
    /// Decided, do it in the next frame.
    ready: Option<Ask>,
    panel: Option<Panel>,
}

/// Panels must be created on the main thread but may be awaited anywhere.
fn wait_for(
    panel: impl Future<Output = Option<rfd::FileHandle>> + Send + 'static,
    waker: Waker,
) -> Receiver<Option<PathBuf>> {
    let (tx, answer) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(pollster::block_on(panel).map(|f| f.path().to_path_buf()));
        waker.wake();
    });
    answer
}

impl Dialogs {
    /// Do `ask`, but offer to save first if there are changes.
    pub fn guard(&mut self, desk: &Desk, ask: Ask) {
        if desk.is_dirty() {
            self.guarded = Some(ask);
        } else {
            self.ready = Some(ask);
        }
    }

    pub fn may_close(&mut self, desk: &Desk) -> bool {
        if desk.is_dirty() {
            self.guarded = Some(Ask::Quit);
        }
        !desk.is_dirty()
    }

    pub fn save(&mut self, desk: &mut Desk, waker: Waker) {
        match desk.path.clone() {
            Some(dir) => desk.save(&dir),
            None => self.save_as(desk, waker),
        }
    }

    pub fn save_as(&mut self, desk: &Desk, waker: Waker) {
        let d = rfd::AsyncFileDialog::new()
            .set_title("Save song")
            .set_directory(desk.library.songs_dir())
            .set_file_name(&desk.p.name);
        self.panel = Some(Panel { purpose: Purpose::SaveAs, answer: wait_for(d.save_file(), waker) });
    }

    fn open(&mut self, desk: &Desk, waker: Waker) {
        let d = rfd::AsyncFileDialog::new().set_title("Open song").set_directory(desk.library.songs_dir());
        self.panel = Some(Panel { purpose: Purpose::Open, answer: wait_for(d.pick_folder(), waker) });
    }

    pub fn import(&mut self, waker: Waker) {
        let d = rfd::AsyncFileDialog::new().set_title("Import audio").add_filter("WAV audio", &["wav"]);
        self.panel = Some(Panel { purpose: Purpose::Import, answer: wait_for(d.pick_file(), waker) });
    }

    fn export(&mut self, desk: &Desk, waker: Waker) {
        let d = rfd::AsyncFileDialog::new()
            .set_title("Export audio")
            .set_file_name(format!("{}.wav", desk.p.name))
            .add_filter("WAV audio", &["wav"]);
        let range = self.only_loop.then_some(desk.p.loop_range);
        let purpose = Purpose::Export { stems: self.stems, range };
        self.panel = Some(Panel { purpose, answer: wait_for(d.save_file(), waker) });
    }

    /// Act on an answered file panel.
    fn collect(&mut self, desk: &mut Desk) {
        let Some(Ok(answer)) = self.panel.as_ref().map(|p| p.answer.try_recv()) else { return };
        let Some(panel) = self.panel.take() else { return };
        let Some(path) = answer else {
            self.after_save = None;
            return;
        };
        match panel.purpose {
            Purpose::Open => desk.open_file(&path),
            Purpose::SaveAs => {
                if let Some(name) = path.file_stem() {
                    desk.rename(&name.to_string_lossy());
                }
                desk.save(&path);
            }
            Purpose::Import => {
                let (track, at) = (desk.sel.track, desk.cursor);
                desk.import(&path, track, at);
            }
            Purpose::Export { stems, range } => desk.export(path, range, stems),
        }
    }
}

impl Shell {
    pub(super) fn dialogs(&mut self, ui: &mut Ui) {
        self.dialogs.collect(&mut self.desk);
        if let Some(w) = std::mem::take(&mut self.desk.wishes).pop() {
            self.dialogs.guard(&self.desk, Ask::Open(w));
        }
        if self.dialogs.after_save.is_some() && !self.desk.is_dirty() {
            self.dialogs.ready = self.dialogs.after_save.take();
        }
        match self.dialogs.ready.take() {
            Some(Ask::New) => self.desk.new_song(),
            Some(Ask::Open(w)) => match w {
                Wish::New(title, build) => self.desk.open_new(title, build),
                Wish::Demo(song) => self.desk.open_demo(song, true),
                Wish::File(path) => self.desk.open_file(&path),
                Wish::Browse => self.dialogs.open(&self.desk, ui.waker()),
            },
            Some(Ask::Quit) => ui.quit(),
            None => {}
        }
        self.unsaved(ui);
        self.export_dialog(ui);
        self.settings(ui);
        self.exporting(ui);
    }

    fn unsaved(&mut self, ui: &mut Ui) {
        let mut open = self.dialogs.guarded.is_some();
        let choice = ui.modal("Keep your changes?", vec2(400.0, 164.0), &mut open, |ui, mut r| {
            let text = format!("“{}” has changes that aren't saved.", self.desk.p.name);
            let mut buttons = r.take_bottom(30.0);
            ui.p.paragraph(r, Align::Left, &text, &theme::body().color(theme::BONE_DIM));
            let save = Button::new("Save").primary().show(ui, buttons.take_right(80.0)).clicked;
            buttons.take_right(8.0);
            let cancel = Button::new("Cancel").show(ui, buttons.take_right(84.0)).clicked;
            let discard = Button::new("Don't save").ghost().show(ui, buttons.take_left(104.0)).clicked;
            (save, cancel, discard)
        });
        let Some((save, cancel, discard)) = choice else {
            self.dialogs.guarded = None;
            return;
        };
        if save {
            self.dialogs.after_save = self.dialogs.guarded.take();
            self.dialogs.save(&mut self.desk, ui.waker());
        } else if discard {
            self.dialogs.ready = self.dialogs.guarded.take();
            ui.request_redraw();
        } else if cancel {
            self.dialogs.guarded = None;
        }
    }

    fn export_dialog(&mut self, ui: &mut Ui) {
        let mut open = self.dialogs.export_open;
        let d = &mut self.dialogs;
        let go = ui.modal("Export audio", vec2(400.0, 208.0), &mut open, |ui, mut r| {
            let mut buttons = r.take_bottom(30.0);
            Switch::new("Only the loop range").show(ui, r.take_top(28.0), &mut d.only_loop);
            r.take_top(4.0);
            Switch::new("Also one file per track").show(ui, r.take_top(28.0), &mut d.stems);
            r.take_top(8.0);
            let st = theme::small();
            ui.p.text_in(r.take_top(18.0), Align::Left, "WAV, 24 bit, faster than real time.", &st);
            Button::new("Choose file…").primary().show(ui, buttons.take_right(122.0)).clicked
        });
        self.dialogs.export_open = open;
        if go == Some(true) {
            self.dialogs.export_open = false;
            self.dialogs.export(&self.desk, ui.waker());
        }
    }

    fn settings(&mut self, ui: &mut Ui) {
        let mut open = self.dialogs.settings_open;
        let desk = &mut self.desk;
        ui.modal("Settings", vec2(460.0, 230.0), &mut open, |ui, mut r| {
            let mut line = |ui: &mut Ui, label: &str, value: &str| {
                let mut row = r.take_top(28.0);
                ui.p.text_in(row.take_left(110.0), Align::Left, label, &theme::small());
                let value = ui.p.ellipsize(value, &theme::body(), row.w);
                ui.p.text_in(row, Align::Left, &value, &theme::body());
            };
            line(ui, "Sound output", &format!("{}, {} Hz", desk.output_name(), desk.studio.sample_rate()));
            let midi = desk.midi_names().join(", ");
            line(ui, "MIDI inputs", if midi.is_empty() { "none connected" } else { &midi });
            line(ui, "Songs folder", &desk.library.songs_dir().display().to_string());
            r.take_top(12.0);
            if Button::new("Look for devices again").show(ui, r.take_top(28.0).take_left(180.0)).clicked {
                desk.reopen_audio();
            }
        });
        self.dialogs.settings_open = open;
    }

    fn exporting(&mut self, ui: &mut Ui) {
        let Some(done) = self.desk.exporting() else { return };
        let w = ui.window();
        let r = innards_ui::rect(w.right() - 316.0, w.bottom() - 74.0, 300.0, 58.0);
        ui.overlay(innards_ui::layer::POPUP, |ui| {
            ui.p.frosted(r, theme::R_PLATE, theme::PLATE.alpha(0.86), theme::EDGE);
            let mut inner = r.inset(12.0);
            let bar = inner.take_bottom(4.0);
            let stop = inner.take_right(60.0);
            ui.p.text_in(inner, Align::Left, &format!("Exporting, {:.0} %", done * 100.0), &theme::small());
            progress(ui, bar, Some(done), theme::NEUTRAL);
            if Button::new("Cancel").id("cancel export").ghost().show(ui, stop.centered(60.0, 22.0)).clicked {
                self.desk.cancel_export();
            }
        });
    }
}
