//! Songs that a browser keeps. It has no file panels and no folders to show,
//! so choosing a name and choosing a song happen in dialogs of our own, and
//! files of the user's computer come and go through the page.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use innards_host::fs;
use innards_song::file::EXTENSION;
use innards_ui::theme;
use innards_ui::widgets::{Button, ListRow, ScrollArea, TextField, TextStatus};
use innards_ui::{Align, Icon, Key, Rect, Ui, vec2};

use super::Shell;
use super::dialogs::ago;
use super::panels::Panel;
use crate::desk::title_of;
use crate::handover;

type Tell = Sender<Option<PathBuf>>;

const ROW: f32 = 30.0;

#[derive(Default)]
pub struct Kept {
    asked: Option<Asked>,
}

enum Asked {
    Name { dir: PathBuf, name: String, tell: Tell, fresh: bool },
    Song { songs: Vec<Song>, chosen: usize, leaving: Option<usize>, tell: Tell },
}

struct Song {
    path: PathBuf,
    name: String,
    /// When it was saved, and how big it is.
    detail: String,
}

impl Kept {
    /// Does what a file panel does. The answer may come at once.
    pub fn ask(&mut self, p: Panel, tell: Tell) {
        self.asked = Some(match p {
            Panel::SaveSong { dir, name } => {
                let name = name.trim_end_matches(&format!(".{EXTENSION}")).to_string();
                Asked::Name { dir, name, tell, fresh: true }
            }
            Panel::OpenSong { dir } => Asked::Song { songs: songs_in(&dir), chosen: 0, leaving: None, tell },
            Panel::OpenAudio => return handover::choose_audio(tell),
            Panel::SaveAudio { name } => {
                let _ = tell.send(Some(handover::way_out(&clean(&name))));
                return;
            }
        });
    }
}

/// What can be in the name of a folder.
fn clean(name: &str) -> String {
    let name: String = name.chars().map(|c| if "/:\\".contains(c) { '-' } else { c }).collect();
    name.trim().trim_start_matches('.').to_string()
}

fn songs_in(dir: &Path) -> Vec<Song> {
    let is_song = |p: &PathBuf| fs::is_there(&p.join("project.ron"));
    let mut all: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(is_song).collect();
    let saved = |p: &Path| fs::metadata(p.join("project.ron")).and_then(|m| m.modified()).ok();
    all.sort_by_key(|p| std::cmp::Reverse(saved(p)));
    let song = |path: PathBuf| {
        let sounds = fs::read_dir(path.join("samples")).into_iter().flatten().flatten().filter_map(|f| f.metadata().ok());
        let size = sounds.map(|m| m.len()).sum::<u64>() as f32 / 1e6;
        let when = saved(&path).and_then(|t| t.elapsed().ok()).map_or(String::new(), ago);
        let detail = if size < 0.1 { when } else { format!("{when}, {size:.1} MB") };
        Song { name: title_of(&path), path, detail }
    };
    all.into_iter().map(song).collect()
}

impl Shell {
    /// The dialogs that stand in for file panels.
    pub(super) fn kept(&mut self, ui: &mut Ui) {
        match self.dialogs.kept.asked.take() {
            Some(Asked::Name { dir, name, tell, fresh }) => self.dialogs.kept.asked = name_song(ui, dir, name, tell, fresh),
            Some(Asked::Song { songs, chosen, leaving, tell }) => {
                self.dialogs.kept.asked = choose_song(ui, songs, chosen, leaving, tell);
            }
            None => {}
        }
    }
}

fn name_song(ui: &mut Ui, dir: PathBuf, mut name: String, tell: Tell, fresh: bool) -> Option<Asked> {
    let mut open = true;
    let there = |name: &str| fs::is_there(&dir.join(format!("{}.{EXTENSION}", clean(name))));
    let done = ui.modal("Save song", vec2(440.0, 178.0), &mut open, |ui, mut r| {
        let mut buttons = r.take_bottom(30.0);
        let field = r.take_top(32.0);
        let id = ui.id("song name");
        if fresh {
            ui.set_focus(id);
        }
        let typed = TextField::with_id(id).placeholder("Name").show(ui, field, &mut name);
        r.skip_top(10.0);
        let taken = there(&name);
        let text = if taken { "There is a song with this name. It will be replaced." } else { "It stays in this browser, on this computer." };
        ui.p.paragraph(r, Align::Left, text, &theme::small().color(if taken { theme::WARN } else { theme::BONE_DIM }));
        let ok = !clean(&name).is_empty();
        let label = if taken { "Replace it" } else { "Save" };
        let save = Button::new(label).id("save").primary().enabled(ok).show(ui, buttons.take_right(104.0)).clicked;
        buttons.take_right(8.0);
        let cancel = Button::new("Cancel").show(ui, buttons.take_right(88.0)).clicked;
        ((save || typed.status == TextStatus::Submitted) && ok, cancel || typed.status == TextStatus::Cancelled)
    });
    let (save, cancel) = done.unwrap_or_default();
    if save {
        let _ = tell.send(Some(dir.join(format!("{}.{EXTENSION}", clean(&name)))));
        ui.request_redraw();
        return None;
    }
    // Who asked hears of it by the end of the line.
    (open && !cancel).then_some(Asked::Name { dir, name, tell, fresh: false })
}

fn choose_song(ui: &mut Ui, mut songs: Vec<Song>, mut chosen: usize, mut leaving: Option<usize>, tell: Tell) -> Option<Asked> {
    let mut open = true;
    let (mut take, mut away, mut other, mut cancel) = (None, None, false, false);
    ui.modal("Open song", vec2(480.0, 404.0), &mut open, |ui, mut r| {
        let mut buttons = r.take_bottom(30.0);
        r.take_bottom(14.0);
        for (key, by) in [(Key::Down, 1), (Key::Up, -1)] {
            if ui.key_pressed(key) {
                chosen = chosen.saturating_add_signed(by).min(songs.len().saturating_sub(1));
            }
        }
        if songs.is_empty() {
            let text = "No songs are saved in this browser yet. A song you downloaded before, or made with innards on a Mac \
                        and packed as a zip file, can come from your computer.";
            ui.p.paragraph(r, Align::Left, text, &theme::body().color(theme::BONE_DIM));
        }
        let height = ROW * songs.len() as f32;
        ScrollArea::new("songs").show(ui, r, |ui, at| {
            for (i, s) in songs.iter().enumerate() {
                let mut row = Rect { y: at.y + ROW * i as f32, h: ROW, w: r.w, ..at };
                let bin = row.take_right(if leaving == Some(i) { 78.0 } else { 34.0 });
                let resp = ListRow::new(&s.name).id(("song", i)).detail(&s.detail).icon(Icon::Waveform).selected(i == chosen).show(ui, row);
                if resp.response.clicked {
                    chosen = i;
                    leaving = None;
                }
                if resp.response.double_clicked {
                    take = Some(i);
                }
                let b = if leaving == Some(i) { Button::new("Delete it") } else { Button::icon(Icon::Trash).ghost() };
                if b.id(("bin", i)).tip("Delete this song", "It can't be brought back.").show(ui, bin.centered(bin.w - 4.0, 24.0)).clicked {
                    if leaving == Some(i) { away = Some(i) } else { leaving = Some(i) }
                }
            }
            vec2(r.w, height)
        });
        let go = Button::new("Open").primary().enabled(!songs.is_empty()).show(ui, buttons.take_right(88.0)).clicked;
        if (go || ui.key_pressed(Key::Enter)) && !songs.is_empty() {
            take = Some(chosen);
        }
        buttons.take_right(8.0);
        cancel = Button::new("Cancel").show(ui, buttons.take_right(88.0)).clicked;
        other = Button::new("From this computer…").ghost().show(ui, buttons.take_left(164.0)).clicked;
    });
    if let Some(s) = take.and_then(|i| songs.get(i)) {
        let _ = tell.send(Some(s.path.clone()));
        ui.request_redraw();
        return None;
    }
    if other {
        handover::choose_song(tell);
        return None;
    }
    if let Some(i) = away {
        let _ = fs::remove_dir_all(&songs[i].path);
        songs.remove(i);
        leaving = None;
        chosen = chosen.min(songs.len().saturating_sub(1));
    }
    (open && !cancel).then_some(Asked::Song { songs, chosen, leaving, tell })
}
