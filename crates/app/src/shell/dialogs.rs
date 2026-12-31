//! Dialogs and file panels.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use innards_host::fs;
use innards_song::Project;
use innards_song::file::{EXTENSION, Refused};
use innards_song::pack::{Pack, is_pack};
use innards_ui::theme;
use innards_ui::widgets::{Button, Segmented, Switch, progress};
use innards_ui::{Align, Command, Key, Rect, Ui, Waker, rect, vec2};

use super::Shell;
use super::kept::Kept;
use super::panels::{self, Panel as Kind};
use crate::desk::{Desk, Wish, title_of};
use crate::handover;
use crate::links;
use crate::parts::miniature::duration;
use crate::parts::thumb;
use crate::updates::Updates;

/// What to do once unsaved work is safe.
#[derive(Clone)]
pub enum Ask {
    New,
    Open(Wish),
    Quit,
}

impl Purpose {
    /// The answer is about the song that was open when it was asked.
    fn is_about_the_song(&self) -> bool {
        !matches!(self, Purpose::Open | Purpose::OpenPack | Purpose::SavePack(_))
    }
}

enum Purpose {
    Open,
    SaveAs,
    Import,
    OpenPack,
    SavePack(Box<Pack>),
    /// A sound for a sampler.
    Sound(crate::parts::zones::Seat),
    Export { stems: bool, range: Option<(i64, i64)> },
    ImportMidi,
    ExportMidi,
}

/// A file panel of the system that is open.
struct Panel {
    purpose: Purpose,
    answer: Receiver<Option<PathBuf>>,
    /// The song it was opened for, as [`Desk::songs`] counts them.
    song: u64,
}

#[derive(Default)]
pub struct Dialogs {
    pub export_open: bool,
    pub settings_open: bool,
    pub sheet_open: bool,
    stems: bool,
    only_loop: bool,
    /// Waits for "save changes?".
    guarded: Option<Ask>,
    /// Go ahead as soon as saving is done.
    after_save: Option<Ask>,
    /// Decided, do it in the next frame in which nothing is being saved.
    ready: Option<Ask>,
    /// The song's place isn't what it was: where to save it?
    refused: Option<Refused>,
    panel: Option<Panel>,
    /// A pack was written after [`Dialogs::save_pack`], or it wasn't.
    pub(super) pack_went: Option<bool>,
    /// The panels of a browser, which has none of its own.
    pub(super) kept: Kept,
    /// What file panels say while there is nobody to ask (tests, pictures).
    pub answers: VecDeque<PathBuf>,
}

impl Dialogs {
    /// Open a file panel.
    fn ask(&mut self, desk: &Desk, waker: Waker, purpose: Purpose, panel: Kind) {
        let (tx, answer) = channel();
        if !desk.is_live() {
            let _ = tx.send(self.answers.pop_front());
        } else if innards_host::WEB {
            self.kept.ask(panel, desk.path.clone(), &desk.library.names(), tx);
        } else {
            panels::open(panel, tx, waker);
        }
        self.panel = Some(Panel { purpose, answer, song: desk.songs });
    }

    /// Answer the panel that is open later, as people do.
    #[cfg(test)]
    pub(super) fn answer_later(&mut self) -> std::sync::mpsc::Sender<Option<PathBuf>> {
        let (tx, answer) = channel();
        self.panel.as_mut().expect("a panel").answer = answer;
        tx
    }

    /// Do `ask`, but offer to save first if there are changes.
    pub fn guard(&mut self, desk: &mut Desk, ask: Ask) {
        desk.stop_recording();
        if matches!(ask, Ask::Quit) && desk.exporting().is_some() {
            return desk.complain("Still exporting: wait for it, or cancel it");
        }
        if desk.is_being_saved() {
            self.after_save = Some(ask);
        } else if desk.is_dirty() {
            self.guarded = Some(ask);
        } else {
            self.ready = Some(ask);
        }
    }

    /// The window or the program is about to be closed.
    pub fn may_close(&mut self, desk: &mut Desk) -> bool {
        self.guard(desk, Ask::Quit);
        let now = matches!(self.ready, Some(Ask::Quit)) && desk.saving().is_none();
        if now {
            desk.farewell();
        }
        now
    }

    pub fn save(&mut self, desk: &mut Desk, waker: Waker) {
        if desk.has_place() { desk.save_again() } else { self.save_as(desk, waker) }
    }

    /// Take in how saving went.
    fn follow_save(&mut self, desk: &mut Desk) {
        match desk.refusal() {
            Some(Refused::Failed(_)) => {
                // What waited for it must not happen at some later save.
                self.after_save = None;
                self.ready = None;
            }
            Some(r) => {
                self.after_save = self.after_save.take().or(self.ready.take());
                self.refused = Some(r);
            }
            None => {}
        }
        let asking = self.panel.is_some() || self.refused.is_some();
        if desk.saving().is_none() && !asking {
            // Changes since then are a new question.
            let next = if desk.is_dirty() { &mut self.guarded } else { &mut self.ready };
            *next = self.after_save.take().or(next.take());
        }
    }

    pub fn save_as(&mut self, desk: &Desk, waker: Waker) {
        let beside = desk.path.as_deref().and_then(Path::parent).filter(|d| fs::is_folder(d)).map(Path::to_path_buf);
        let name = format!("{}.{EXTENSION}", desk.p.name);
        self.ask(desk, waker, Purpose::SaveAs, Kind::SaveSong { dir: beside.unwrap_or(desk.library.songs_dir()), name });
    }

    fn open(&mut self, desk: &Desk, waker: Waker) {
        self.ask(desk, waker, Purpose::Open, Kind::OpenSong { dir: desk.library.songs_dir() });
    }

    pub(super) fn open_pack(&mut self, desk: &Desk, waker: Waker) {
        self.ask(desk, waker, Purpose::OpenPack, Kind::OpenPack);
    }

    pub(super) fn save_pack(&mut self, desk: &Desk, waker: Waker, pack: Pack) {
        let name = format!("{}.{}", crate::packs::file_name(&pack.card.name), pack.ending());
        self.ask(desk, waker, Purpose::SavePack(Box::new(pack)), Kind::SavePack { name });
    }

    pub fn import(&mut self, desk: &Desk, waker: Waker) {
        self.ask(desk, waker, Purpose::Import, Kind::OpenAudio);
    }

    pub fn import_midi(&mut self, desk: &Desk, waker: Waker) {
        self.ask(desk, waker, Purpose::ImportMidi, Kind::OpenMidi);
    }

    pub fn export_midi(&mut self, desk: &Desk, waker: Waker) {
        self.ask(desk, waker, Purpose::ExportMidi, Kind::SaveMidi { name: format!("{}.mid", desk.p.name) });
    }

    fn sound(&mut self, desk: &Desk, waker: Waker, to: crate::parts::zones::Seat) {
        self.ask(desk, waker, Purpose::Sound(to), Kind::OpenAudio);
    }

    fn export(&mut self, desk: &Desk, waker: Waker) {
        let range = self.only_loop.then_some(desk.p.loop_range);
        let name = format!("{}.wav", desk.p.name);
        self.ask(desk, waker, Purpose::Export { stems: self.stems, range }, Kind::SaveAudio { name });
    }

    /// Act on an answered file panel.
    fn collect(&mut self, desk: &mut Desk) {
        let answer = match self.panel.as_ref().map(|p| p.answer.try_recv()) {
            Some(Ok(a)) => a,
            // Closed without a word.
            Some(Err(TryRecvError::Disconnected)) => None,
            Some(Err(TryRecvError::Empty)) | None => return,
        };
        let Some(panel) = self.panel.take() else { return };
        let Some(path) = answer else {
            self.after_save = None;
            self.pack_went = matches!(panel.purpose, Purpose::SavePack(_)).then_some(false);
            return;
        };
        if panel.song != desk.songs && panel.purpose.is_about_the_song() {
            self.after_save = None;
            return desk.complain("Another song has opened meanwhile, so nothing was done with the file you chose");
        }
        match panel.purpose {
            Purpose::Open if is_pack(&path) => desk.arrived.push_back(path),
            Purpose::Open => match handover::come_in(&path) {
                Ok(p) => desk.open_file(&p),
                Err(e) => desk.complain(format!("Can't open {}: {e}", title_of(&path))),
            },
            Purpose::SaveAs => {
                let path = song_file(path);
                desk.rename(&title_of(&path));
                desk.save(&path);
            }
            Purpose::Import => {
                let (track, at) = (desk.sel.track, desk.cursor);
                desk.import(&path, track, at);
            }
            Purpose::OpenPack => desk.arrived.push_back(path),
            Purpose::SavePack(pack) => {
                let path = with_ending(path, pack.ending());
                let went = pack.save(&path).and_then(|()| handover::deliver(&path));
                self.pack_went = Some(went.is_ok());
                match went {
                    Ok(()) => {
                        desk.notice(format!("Saved {}", path.file_name().unwrap_or_default().to_string_lossy()));
                    }
                    Err(e) => desk.complain(format!("Couldn't save the pack: {e}")),
                }
            }
            Purpose::Sound(to) => crate::parts::zones::put_files(desk, &to, &[path]),
            Purpose::Export { stems, range } => desk.export(path, range, stems),
            // From the start screen it is a song of its own.
            Purpose::ImportMidi if desk.depth().len() < 2 => desk.wishes.push(Wish::File(path)),
            Purpose::ImportMidi => _ = desk.import_midi(&path, desk.cursor),
            Purpose::ExportMidi => desk.export_midi(&path),
        }
    }
}

/// Songs are called `Name.innards`. The ending is only added if that
/// can't hit another song, which nobody was asked about.
fn song_file(chosen: PathBuf) -> PathBuf {
    with_ending(chosen, EXTENSION)
}

fn with_ending(chosen: PathBuf, ending: &str) -> PathBuf {
    if chosen.extension().is_some_and(|e| e == ending) {
        return chosen;
    }
    let mut full = chosen.clone().into_os_string();
    full.push(format!(".{ending}"));
    let full = PathBuf::from(full);
    if fs::is_there(&full) { chosen } else { full }
}

impl Shell {
    pub(super) fn dialogs(&mut self, ui: &mut Ui) {
        if let Some(to) = self.desk.wants_file.take() {
            self.dialogs.sound(&self.desk, ui.waker(), to);
        }
        self.dialogs.collect(&mut self.desk);
        // The answer to a file panel is about the song it was opened for.
        let free = self.dialogs.panel.is_none();
        match free.then(|| std::mem::take(&mut self.desk.wishes)).and_then(|mut w| w.pop()) {
            // Packs take nobody's place.
            Some(Wish::File(p)) if Self::is_pack(&p) => self.desk.arrived.push_back(p),
            Some(w) => self.dialogs.guard(&mut self.desk, Ask::Open(w)),
            None => {}
        }
        self.dialogs.follow_save(&mut self.desk);
        match self.dialogs.ready.take_if(|_| self.desk.saving().is_none()) {
            Some(Ask::New) => self.desk.new_song(),
            Some(Ask::Open(w)) => match w {
                Wish::New(title, build) => self.desk.open_new(title, build),
                Wish::Demo(song) => self.desk.open_demo(song, true),
                Wish::File(path) => self.desk.open_file(&path),
                Wish::Browse => self.dialogs.open(&self.desk, ui.waker()),
            },
            Some(Ask::Quit) => {
                self.desk.farewell();
                ui.quit();
            }
            None => {}
        }
        self.kept(ui);
        self.leftovers(ui);
        self.unsaved(ui);
        self.elsewhere(ui, Refused::Gone);
        self.elsewhere(ui, Refused::Changed);
        self.export_dialog(ui);
        self.settings(ui);
        self.sheet(ui);
        self.whats_new(ui);
        self.exporting(ui);
        self.hearing(ui);
        self.saving(ui);
    }

    /// The program ended without being asked to, and there was unsaved work.
    fn leftovers(&mut self, ui: &mut Ui) {
        let Some(l) = self.desk.leftovers.last().cloned() else { return };
        let mut open = true;
        let choice = ui.modal("Get your work back?", vec2(440.0, 190.0), &mut open, |ui, mut r| {
            let mut buttons = r.take_bottom(30.0);
            r.take_bottom(16.0);
            let what = match &l.origin {
                Some(dir) if l.take => format!("“{}” was being recorded", title_of(dir)),
                None if l.take => "A song that had never been saved was being recorded".into(),
                Some(dir) => format!("“{}” had changes that weren't saved", title_of(dir)),
                None => "There was a song that had never been saved".into(),
            };
            let when = l.age().map_or(String::new(), |a| format!(" Its last copy was made {}.", ago(a)));
            let more = if l.take { " What was recorded is there." } else { "" };
            let text = format!("{what} when innards stopped.{when}{more}");
            ui.p.paragraph(r, Align::Left, &text, &theme::body().color(theme::BONE_DIM));
            let back = Button::new("Get it back").primary().show(ui, buttons.take_right(108.0)).clicked;
            buttons.take_right(8.0);
            let later = Button::new("Not now").show(ui, buttons.take_right(88.0)).clicked;
            let away = Button::new("Throw it away").ghost().show(ui, buttons.take_left(118.0)).clicked;
            // Last, as Enter may belong to one of the others.
            (back || ui.key_pressed(Key::Enter), later, away)
        });
        let (back, later, away) = choice.unwrap_or_default();
        if back {
            // The others can wait until the next start.
            self.desk.leftovers.clear();
            self.desk.recover(l);
        } else if away {
            l.throw_away();
            self.desk.leftovers.pop();
        } else if later || !open {
            self.desk.leftovers.pop();
        }
    }

    fn unsaved(&mut self, ui: &mut Ui) {
        let mut open = self.dialogs.guarded.is_some();
        let choice = ui.modal("Keep your changes?", vec2(440.0, 246.0), &mut open, |ui, mut r| {
            let mut buttons = r.take_bottom(30.0);
            r.take_bottom(16.0);
            film(ui, &self.desk.p, r.take_top(64.0), None);
            r.take_top(10.0);
            let name = &self.desk.p.name;
            let text = match self.desk.path {
                Some(_) => format!("“{name}” has changes that aren't saved. Without them it goes back to how it was."),
                None => format!("“{name}” has never been saved. If you don't save it now, it is gone."),
            };
            ui.p.paragraph(r, Align::Left, &text, &theme::body().color(theme::BONE_DIM));
            let save = Button::new("Save").primary().show(ui, buttons.take_right(88.0)).clicked;
            buttons.take_right(8.0);
            let cancel = Button::new("Cancel").show(ui, buttons.take_right(88.0)).clicked;
            let discard = Button::new("Don't save").ghost().show(ui, buttons.take_left(104.0)).clicked;
            (save || ui.key_pressed(Key::Enter), cancel, discard)
        });
        let Some((save, cancel, discard)) = choice.filter(|_| open) else {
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

    /// The song can't simply be saved where it was, if this is why.
    fn elsewhere(&mut self, ui: &mut Ui, why: Refused) {
        let mut open = self.dialogs.refused.as_ref() == Some(&why);
        let was = open;
        let name = self.desk.p.name.clone();
        let gone = why == Refused::Gone;
        let (title, text) = if gone {
            let old = self.desk.path.as_deref().unwrap_or(Path::new(""));
            let file = old.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string());
            let above = old.parent().map_or(String::new(), short_path);
            let text = format!(
                "The song “{file}” isn't in {above} any more. It may have been renamed, moved or deleted, \
                 or its disk isn't connected. Nothing has been saved yet: choose where “{name}” should go now."
            );
            ("Where should it go?", text)
        } else {
            let text = format!(
                "Another program has saved this song since you opened or last saved it here. \
                 If you replace that version with yours, what was done there is gone. \
                 You can also keep both, and save “{name}” as a new song."
            );
            ("Replace the other version?", text)
        };
        let choice = ui.modal(title, vec2(460.0, 214.0), &mut open, |ui, mut r| {
            let mut buttons = r.take_bottom(30.0);
            r.take_bottom(16.0);
            ui.p.paragraph(r, Align::Left, &text, &theme::body().color(theme::BONE_DIM));
            let (label, w) = if gone { ("Choose a place…", 138.0) } else { ("Save as a new song…", 164.0) };
            let choose = Button::new(label).primary().show(ui, buttons.take_right(w)).clicked;
            buttons.take_right(8.0);
            let cancel = Button::new("Cancel").id("cancel save").show(ui, buttons.take_right(88.0)).clicked;
            let replace = !gone && Button::new("Replace it").ghost().show(ui, buttons.take_left(104.0)).clicked;
            (choose || ui.key_pressed(Key::Enter), replace, cancel)
        });
        let (choose, replace, cancel) = choice.unwrap_or_default();
        if choose {
            self.dialogs.refused = None;
            self.dialogs.save_as(&self.desk, ui.waker());
        } else if replace {
            self.dialogs.refused = None;
            if let Some(dir) = self.desk.path.clone() {
                self.desk.save(&dir);
            }
        } else if cancel || (was && !open) {
            self.dialogs.refused = None;
            self.dialogs.after_save = None;
        }
    }

    /// Saving takes long enough to be noticed.
    fn saving(&mut self, ui: &mut Ui) {
        /// Seconds.
        const LONG: f32 = 0.5;
        if self.desk.saving().is_none_or(|s| s < LONG) {
            return;
        }
        let text = match self.dialogs.after_save.as_ref().or(self.dialogs.ready.as_ref()) {
            Some(Ask::Quit) => "Saving, then innards quits",
            Some(_) => "Saving, then the other song opens",
            None => "Saving",
        };
        let w = ui.window();
        let cards = self.desk.exporting().is_some() as u8 + self.bouncer.is_on() as u8;
        let up = self.under + 66.0 * cards as f32;
        let r = rect(w.right() - 316.0, w.bottom() - 62.0 - up, 300.0, 46.0);
        ui.overlay(innards_ui::layer::POPUP, |ui| {
            ui.p.frosted(r, theme::R_PLATE, theme::PLATE.alpha(0.86), theme::EDGE);
            let mut inner = r.inset(12.0);
            let bar = inner.take_bottom(4.0);
            ui.p.text_in(inner, Align::Left, text, &theme::small());
            progress(ui, bar, None, theme::NEUTRAL);
        });
    }

    fn export_dialog(&mut self, ui: &mut Ui) {
        let mut open = self.dialogs.export_open;
        let d = &mut self.dialogs;
        let p = &self.desk.p;
        let (from, to) = p.loop_range;
        let can_loop = to > from;
        let mut cancel = false;
        let go = ui.modal("Export audio", vec2(460.0, 332.0), &mut open, |ui, mut r| {
            d.only_loop &= can_loop;
            let mut buttons = r.take_bottom(30.0);
            let part = d.only_loop.then_some((from, to));
            film(ui, p, r.take_top(78.0), part);
            r.take_top(12.0);
            let mut which = d.only_loop as usize;
            let choice = r.take_top(28.0);
            ui.disabled(!can_loop, |ui| {
                Segmented::new("part").show(ui, choice, &mut which, &["Whole song", "Loop range"]);
            });
            d.only_loop = which == 1;
            r.take_top(10.0);
            Switch::new("Also one file per track").tip(if innards_host::WEB { "All in one zip file, for mixing elsewhere. 32 bit, so that nothing is cut off." } else { "In a folder beside it, for mixing elsewhere. 32 bit, so that nothing is cut off." }).show(ui, r.take_top(28.0), &mut d.stems);
            r.take_top(6.0);
            let map = p.tempo_map();
            let (a, b) = part.unwrap_or((0, p.finish()));
            let seconds = map.seconds(b as f64) - map.seconds(a as f64);
            let text = format!("{} of audio, WAV, 24 bit, {} kHz.", duration(seconds as f32), self.desk.export_rate() / 1000.0);
            ui.p.text_in(r.take_top(18.0), Align::Left, &text, &theme::small().color(theme::BONE_DIM));
            let text = match (part, p.ends_at) {
                (None, Some(_)) => "It stops at the END flag above the bars.",
                (None, None) => "Then it rings out. To choose where it stops, drag the END flag above the bars.",
                _ => "Then it rings out.",
            };
            ui.p.text_in(r.take_top(18.0), Align::Left, text, &theme::small().color(theme::BONE_DIM));
            let go = Button::new(if innards_host::WEB { "Export" } else { "Choose file…" }).primary().show(ui, buttons.take_right(122.0)).clicked;
            buttons.take_right(8.0);
            cancel = Button::new("Cancel").show(ui, buttons.take_right(88.0)).clicked;
            go || ui.key_pressed(Key::Enter)
        });
        self.dialogs.export_open = open && !cancel;
        if go == Some(true) {
            self.dialogs.export_open = false;
            self.dialogs.export(&self.desk, ui.waker());
        }
    }

    fn settings(&mut self, ui: &mut Ui) {
        let mut open = self.dialogs.settings_open;
        let (desk, keys, steps) = (&mut self.desk, &self.keys, &mut self.steps);
        let (mut sheet, mut again, mut news) = (false, false, false);
        #[cfg(target_family = "wasm")]
        let mut details = false;
        #[cfg(target_family = "wasm")]
        let more = 0.0;
        #[cfg(not(target_family = "wasm"))]
        let more = if desk.plugin.is_here() { 28.0 } else { 0.0 } + if desk.opens_files.is_some() { 28.0 } else { 0.0 };
        // Nobody has letter keys on a phone.
        let letters = self.shape == super::small::Shape::Full;
        ui.modal("Settings", vec2(560.0, if letters { 580.0 } else { 376.0 } + if innards_host::WEB { 84.0 } else { 28.0 } + more), &mut open, |ui, mut r| {
            again = ui.command(Command::new("Close settings").shortcut("cmd+,").hidden());
            heading(ui, &mut r, "Sound");
            let ms = |frames: usize| frames as f32 / desk.studio.sample_rate() * 1000.0;
            line(ui, &mut r, "Output", &format!("{}, {} kHz", desk.output_name(), desk.studio.sample_rate() / 1000.0));
            let delay = match desk.studio.latency() {
                0 => "none".into(),
                n => format!("{:.1} ms, so that all tracks stay in time", ms(n)),
            };
            line(ui, &mut r, "Mix delay", &delay);
            #[cfg(target_family = "wasm")]
            quality(ui, r.take_top(28.0), &desk.library);
            if !innards_host::WEB {
                let midi = desk.midi_names().join(", ");
                let mut row = r.take_top(28.0);
                if Button::new("Look again").tip("Look for devices again", "After plugging something in.").show(ui, row.take_right(96.0)).clicked {
                    desk.reopen_audio();
                }
                line(ui, &mut row, "MIDI inputs", if midi.is_empty() { "none connected" } else { &midi });
            }
            #[cfg(target_family = "wasm")]
            {
                keyboards(ui, r.take_top(28.0), desk);
                microphone(ui, r.take_top(28.0), desk);
                details = myself(ui, r.take_top(28.0), desk);
            }
            r.take_top(14.0);
            if letters {
                heading(ui, &mut r, "Letter keys");
                let mut row = r.take_top(20.0);
                ui.p.text_in(row, Align::Left, "Turn them on with", &theme::small().color(theme::BONE_DIM));
                row.take_left(104.0);
                let key = innards_ui::Shortcut::parse("cmd+shift+k").map_or(String::new(), |s| s.to_string());
                super::steps::key_cap(ui, row, &key);
                r.take_top(6.0);
                keys.picture(ui, r.take_top(126.0), &desk.p.key);
                r.take_top(14.0);
            }
            heading(ui, &mut r, "Files");
            let mut row = r.take_top(28.0);
            let songs = desk.library.songs_dir();
            if innards_host::WEB {
                let b = Button::new("Download this one").enabled(desk.has_song()).tip("One file with everything in it", "Innards on a computer can open it, too.");
                if b.show(ui, row.take_right(142.0)).clicked {
                    handover::download_song(desk);
                }
                line(ui, &mut row, "Songs", "In this browser");
            } else {
                let tip = format!("Show in {}", innards_host::file_browser());
                let show = Button::new("Show").tip(&tip, "").show(ui, row.take_right(96.0)).clicked;
                if show && !desk.is_offline() {
                    innards_host::show_file(&songs);
                }
                line(ui, &mut row, "Songs folder", &short_path(&songs));
            }
            #[cfg(not(target_family = "wasm"))]
            if let Some(on) = desk.opens_files {
                double_click(ui, r.take_top(28.0), desk, on);
            }
            r.take_top(14.0);
            heading(ui, &mut r, "This version");
            let mut row = r.take_top(28.0);
            news = Button::new("What's new").id("news").show(ui, row.take_right(96.0)).clicked;
            line(ui, &mut row, "innards", &crate::news::version());
            if !innards_host::WEB {
                updates(ui, r.take_top(28.0), desk);
            }
            #[cfg(not(target_family = "wasm"))]
            if desk.plugin.is_here() {
                plugin(ui, r.take_top(28.0), desk);
            }
            let mut row = r.take_top(28.0);
            if Button::new("Report an issue").tip("Say what is wrong", "Opens a form on GitHub with this version filled in. Nothing is sent before you send it.").show(ui, row.take_right(120.0)).clicked {
                desk.visit(&links::report());
            }
            row.take_right(8.0);
            if Button::new("GitHub").tip("innards on GitHub", links::HOME_IS).show(ui, row.take_right(72.0)).clicked {
                desk.visit(links::HOME);
            }
            line(ui, &mut row, "Source code", "");
            let mut row = r.take_bottom(28.0);
            let name = if ui.is_touch() { "What fingers do" } else { "Keyboard shortcuts" };
            sheet = Button::new(name).tip_key("Keyboard shortcuts", "", "?").show(ui, row.take_left(150.0)).clicked;
            row.take_left(8.0);
            if Button::new("Show first steps again").ghost().show(ui, row.take_left(166.0)).clicked {
                steps.again(&desk.library);
                desk.notice("The first steps are back");
            }
        });
        self.dialogs.settings_open = open && !sheet && !again && !news;
        #[cfg(target_family = "wasm")]
        if details {
            self.check.open = true;
            self.dialogs.settings_open = false;
        }
        self.dialogs.sheet_open |= sheet;
        if news {
            self.desk.news.read();
        }
    }

    fn hearing(&mut self, ui: &mut Ui) {
        let Some(name) = self.desk.hearing() else { return };
        let w = ui.window();
        let up = self.under + if self.desk.exporting().is_some() { 66.0 } else { 0.0 } + if self.desk.saving().is_some() { 54.0 } else { 0.0 };
        let r = rect(w.right() - 316.0, w.bottom() - 74.0 - up, 300.0, 58.0);
        ui.overlay(innards_ui::layer::POPUP, |ui| {
            ui.p.frosted(r, theme::R_PLATE, theme::PLATE.alpha(0.86), theme::EDGE);
            let mut inner = r.inset(12.0);
            let bar = inner.take_bottom(4.0);
            let stop = inner.take_right(60.0);
            ui.p.text_in(inner, Align::Left, &format!("Listening to “{name}”"), &theme::small());
            progress(ui, bar, None, theme::NEUTRAL);
            if Button::new("Cancel").id("cancel hearing").ghost().show(ui, stop.centered(60.0, 22.0)).clicked {
                self.desk.stop_hearing();
            }
        });
    }

    fn exporting(&mut self, ui: &mut Ui) {
        let Some(done) = self.desk.exporting() else { return };
        let w = ui.window();
        let r = innards_ui::rect(w.right() - 316.0, w.bottom() - 74.0 - self.under, 300.0, 58.0);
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

pub(super) fn ago(d: std::time::Duration) -> String {
    let (n, unit) = match d.as_secs() / 60 {
        0 => return "just before".into(),
        m @ 1..60 => (m, "minute"),
        m @ 60..2880 => (m / 60, "hour"),
        m => (m / 1440, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// With `~` for the home folder.
fn short_path(p: &Path) -> String {
    if innards_host::WEB {
        return "this browser".into();
    }
    match p.strip_prefix(innards_host::home()).ok().filter(|_| p.is_absolute()) {
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => p.display().to_string(),
    }
}

/// MIDI keyboards, which a browser only gives to those who ask.
#[cfg(target_family = "wasm")]
fn keyboards(ui: &mut Ui, mut r: Rect, desk: &mut crate::Desk) {
    use crate::midi::Access;
    let names = desk.midi_names().join(", ");
    let (text, button, on) = match desk.midi_access() {
        Access::On => (if names.is_empty() { "none connected" } else { names.as_str() }, "Do without", false),
        Access::Off => ("not used yet", "Use MIDI keyboards", true),
        Access::Asking => ("the browser is asking you", "", false),
        Access::Refused => ("the browser doesn’t allow it", "Try again", true),
        Access::Missing => ("not in this browser", "", false),
    };
    if !button.is_empty() {
        let w = ui.p.text_width(button, &theme::small()) + 28.0;
        if Button::new(button).id("use keyboards").tip("Keyboards, pads and controllers", "The browser asks whether innards may use them.").show(ui, r.take_right(w)).clicked {
            desk.use_midi(on);
        }
    }
    line(ui, &mut r, "MIDI inputs", text);
}

/// The microphone, and by how much its takes are moved.
#[cfg(target_family = "wasm")]
fn microphone(ui: &mut Ui, mut r: Rect, desk: &mut crate::Desk) {
    use crate::audio;
    let (text, late) = audio::microphone();
    let busy = audio::is_measuring();
    let b = Button::new(if busy { "Listening…" } else { "Measure" }).id("measure microphone").enabled(!busy);
    let how = "Plays six chirps and listens for them, so that takes land where you sang them. Turn the speakers up, or hold one side of your headphones to the microphone. Once for each pair of microphone and headphones.";
    if b.tip("How late is the microphone?", how).show(ui, r.take_right(84.0)).clicked {
        desk.measure_microphone();
    }
    if let Some((ms, sure)) = late {
        r.take_right(6.0);
        let mut by = 0.0;
        if Button::new("+").id("takes sooner").tip("Move takes forward", "One millisecond more.").show(ui, r.take_right(26.0)).clicked {
            by = 1.0;
        }
        let small = theme::small().color(if sure { theme::BONE } else { theme::BONE_DIM });
        ui.p.text_in(r.take_right(58.0), Align::Center, &format!("{ms:.0} ms{}", if sure { "" } else { "?" }), &small);
        if Button::new("−").id("takes later").tip("Move takes back", "One millisecond less.").show(ui, r.take_right(26.0)).clicked {
            by = -1.0;
        }
        if by != 0.0 {
            audio::nudge(by, &desk.library);
        }
    }
    line(ui, &mut r, "Microphone", &text);
}

/// Whether whoever sings is heard at once or through the devices. Returns
/// whether somebody wants to know more.
#[cfg(target_family = "wasm")]
fn myself(ui: &mut Ui, mut row: Rect, desk: &crate::Desk) -> bool {
    use crate::audio::Myself;
    ui.p.text_in(row.take_left(104.0), Align::Left, "“Hear me”", &theme::small().color(theme::BONE_DIM));
    let now = Myself::wanted(&desk.library);
    let mut which = Myself::ALL.iter().position(|m| m.0 == now).unwrap_or(0);
    Segmented::new("myself").show(ui, row.take_left(200.0), &mut which, &Myself::ALL.map(|m| m.1));
    let (new, _) = Myself::ALL[which];
    if new != now {
        new.want(&desk.library);
    }
    // The card belongs to a song that is open.
    if row.w < 90.0 || desk.depth().len() < 2 {
        return false;
    }
    let details = Button::new("Details").tip("The microphone in this browser", "How late you hear yourself, and whether this computer keeps up.").show(ui, row.take_right(72.0)).clicked;
    let text = crate::audio::delay().map_or(if new == Myself::Plain { "to sing along".into() } else { "to try things out".into() }, |d| d.ms());
    ui.p.text_in(row.inset_xy(12.0, 0.0), Align::Left, &text, &theme::small().color(theme::BONE_DIM));
    details
}

/// Asks for a newer version, and where there is one, leads to it.
fn updates(ui: &mut Ui, mut row: Rect, desk: &mut crate::Desk) {
    desk.updates.follow();
    let at = row.take_right(150.0);
    if let Updates::Newer(v) = &desk.updates {
        let b = Button::new("Download").id("download update").primary();
        let tip = format!("Opens the page of {v} on GitHub, with the program and what is new. Your songs stay where they are.");
        if b.tip("Get the new version", &tip).show(ui, at).clicked {
            desk.visit(links::LATEST);
        }
    } else {
        let b = Button::new("Check for updates").enabled(!matches!(desk.updates, Updates::Asking(_)));
        let tip = "Asks GitHub for the number of the newest version. innards never does that by itself.";
        if b.tip("Is there a newer version?", tip).show(ui, at).clicked {
            desk.check_for_updates(ui.waker());
        }
    }
    line(ui, &mut row, "Updates", &desk.updates.text());
}

/// What Windows does with songs.
#[cfg(not(target_family = "wasm"))]
fn double_click(ui: &mut Ui, mut row: Rect, desk: &mut crate::Desk, on: bool) {
    let b = Button::new(if on { "Stop" } else { "Open here" }).id("double click");
    let b = if on {
        b.tip("Windows forgets it", "Your songs stay as they are.")
    } else {
        b.tip("Open songs with a double-click", "Songs, instruments and transplants. If you move innards later, press this once more.")
    };
    if b.show(ui, row.take_right(96.0)).clicked {
        desk.open_files_here(!on);
    }
    line(ui, &mut row, "Double-click", if on { "Opens songs in innards" } else { "Windows doesn't know songs yet" });
}

/// innards inside other music programs.
#[cfg(not(target_family = "wasm"))]
fn plugin(ui: &mut Ui, mut row: Rect, desk: &mut crate::Desk) {
    use crate::plugin::{Job, There};
    let there = desk.plugin.there().clone();
    let idle = !desk.plugin.is_working();
    let mut job = None;
    if there != There::Ours {
        let (name, about) = match there {
            There::Nothing => ("Install", "The instruments of innards, for other music programs"),
            _ => ("Update", "Put the one in that came with this innards"),
        };
        let tip = if cfg!(windows) {
            "Puts a VST3 where they look for it, for which Windows asks your permission. Close them before."
        } else {
            "Puts a VST3 where they look for it."
        };
        if Button::new(name).id("install plugin").enabled(idle).tip(about, tip).show(ui, row.take_right(96.0)).clicked {
            job = Some(Job::Install);
        }
        row.take_right(8.0);
    }
    if there != There::Nothing {
        let b = Button::new("Remove").id("remove plugin").enabled(idle).tip("Take it away again", "Songs in other programs that use it stay as they are, but are silent there.");
        if b.show(ui, row.take_right(96.0)).clicked {
            job = Some(Job::Remove);
        }
    }
    if let Some(j) = job {
        desk.work_on_plugin(j, ui.waker());
    }
    line(ui, &mut row, "Plugin", &desk.plugin.text());
}

fn heading(ui: &mut Ui, r: &mut Rect, text: &str) {
    let mut at = r.take_top(22.0);
    let w = ui.p.text_in(at, Align::Left, text, &theme::engraved().color(theme::BONE_DIM));
    at.take_left(w + 10.0);
    let hair = ui.p.hair();
    ui.p.hline(at.x, at.right(), at.center().y, hair, theme::EDGE);
}

fn line(ui: &mut Ui, r: &mut Rect, label: &str, value: &str) {
    let mut row = r.take_top(28.0);
    ui.p.text_in(row.take_left(104.0), Align::Left, label, &theme::small().color(theme::BONE_DIM));
    let value = ui.p.ellipsize(value, &theme::body(), row.w - 10.0);
    ui.p.text_in(row, Align::Left, &value, &theme::body());
}

/// How finely sound is made: weak devices may not manage all of it.
#[cfg(target_family = "wasm")]
fn quality(ui: &mut Ui, mut row: Rect, library: &crate::library::Library) {
    use crate::audio::Quality;
    ui.p.text_in(row.take_left(104.0), Align::Left, "Quality", &theme::small().color(theme::BONE_DIM));
    let now = Quality::wanted(library);
    let mut which = Quality::ALL.iter().position(|q| q.0 == now).unwrap_or(0);
    Segmented::new("quality").show(ui, row.take_left(270.0), &mut which, &Quality::ALL.map(|q| q.1));
    if row.w > 130.0 {
        ui.p.text_in(row.inset_xy(12.0, 0.0), Align::Left, "Light is less work", &theme::small().color(theme::BONE_DIM));
    }
    if Quality::ALL[which].0 != now {
        Quality::ALL[which].0.want(library);
    }
}

/// The arrangement on a dark strip; only `part` of it is lit.
fn film(ui: &mut Ui, p: &Project, r: Rect, part: Option<(i64, i64)>) {
    let hair = ui.p.hair();
    ui.p.plate(r, theme::R_CONTROL, theme::FILM.alpha(0.8), hair, theme::EDGE);
    let inner = r.inset(6.0);
    let end = p.end().max(1) as f32;
    let part = part.or(p.ends_at.map(|t| (0, t)));
    let dim = part.map_or(1.0, |_| 0.22);
    ui.opacity(dim, |ui| thumb::song(ui, p, inner));
    if let Some((a, b)) = part {
        let (a, b) = (a as f32 / end * inner.w, (b as f32 / end * inner.w).min(inner.w));
        let lit = rect(inner.x + a, r.y, (b - a).max(1.0), r.h);
        ui.clip(lit, 0.0, |ui| thumb::song(ui, p, inner));
        for x in [lit.x, lit.right()] {
            ui.p.with_glow(0.6, |q| q.vline(x, r.y, r.bottom(), 1.0, theme::BONE));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_get_their_ending_unless_it_is_taken() {
        let dir = std::env::temp_dir().join(format!("innards-ending-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(song_file(dir.join("Night v1.2")), dir.join("Night v1.2.innards"));
        assert_eq!(song_file(dir.join("Night.innards")), dir.join("Night.innards"));
        std::fs::create_dir_all(dir.join("Day.innards")).expect("folder");
        assert_eq!(song_file(dir.join("Day")), dir.join("Day"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
