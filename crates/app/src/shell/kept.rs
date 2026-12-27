//! Songs that a browser keeps. It has no file panels and no folders to show,
//! so choosing a name and choosing a song happen in dialogs of our own, and
//! files of the user's computer come and go through the page.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use innards_host::{Storage, fs};
use innards_song::file::{self, EXTENSION};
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
    Name(Naming),
    Song { songs: Vec<Song>, chosen: usize, leaving: Option<usize>, tell: Tell },
}

struct Naming {
    dir: PathBuf,
    name: String,
    /// Where the song is already: saving it there replaces nothing.
    own: Option<PathBuf>,
    tell: Tell,
    fresh: bool,
}

struct Song {
    path: PathBuf,
    name: String,
    /// When it was saved, and how big it is.
    detail: String,
}

impl Kept {
    /// Does what a file panel does, for the song at `own`. The answer may
    /// come at once.
    pub fn ask(&mut self, p: Panel, own: Option<PathBuf>, names: &HashMap<PathBuf, String>, tell: Tell) {
        self.asked = Some(match p {
            Panel::SaveSong { dir, name } => {
                let mut name = clean(name.trim_end_matches(&format!(".{EXTENSION}")));
                // Many are called "Untitled", and each of them is another.
                let at = song_at(&dir, &name);
                if !name.is_empty() && fs::is_there(&at) && own.as_ref() != Some(&at) {
                    name = title_of(&handover::free(&dir, &name));
                }
                Asked::Name(Naming { dir, name, own, tell, fresh: true })
            }
            Panel::OpenSong { dir } => Asked::Song { songs: songs_in(&dir, names), chosen: 0, leaving: None, tell },
            Panel::OpenAudio => return handover::choose_audio(tell),
            Panel::OpenPack => return handover::choose_song(tell),
            Panel::OpenMidi => return handover::choose_midi(tell),
            Panel::SaveAudio { name } | Panel::SaveMidi { name } | Panel::SavePack { name } => {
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

fn song_at(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{}.{EXTENSION}", clean(name)))
}

/// `names`: what they call themselves, as far as that is known.
fn songs_in(dir: &Path, names: &HashMap<PathBuf, String>) -> Vec<Song> {
    let mut all: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| file::is_song(p)).collect();
    all.sort_by_key(|p| std::cmp::Reverse(file::saved(p)));
    let song = |path: PathBuf| {
        let size = file::size(&path) as f32 / 1e6;
        let when = file::saved(&path).and_then(|t| t.elapsed().ok()).map_or(String::new(), ago);
        let detail = if size < 0.1 { when } else { format!("{when}, {size:.1} MB") };
        Song { name: names.get(&path).cloned().unwrap_or_else(|| title_of(&path)), path, detail }
    };
    all.into_iter().map(song).collect()
}

impl Shell {
    /// The dialogs that stand in for file panels.
    pub(super) fn kept(&mut self, ui: &mut Ui) {
        match self.dialogs.kept.asked.take() {
            Some(Asked::Name(n)) => self.dialogs.kept.asked = name_song(ui, n).map(Asked::Name),
            Some(Asked::Song { songs, chosen, leaving, tell }) => {
                self.dialogs.kept.asked = choose_song(ui, songs, chosen, leaving, tell);
            }
            None => {}
        }
    }
}

/// What a song in this browser can expect, in one or two lines.
fn how_long(s: Storage) -> &'static str {
    match s {
        Storage::Stays => "It stays in this browser, on this computer.",
        Storage::MayGo => "This browser may clear it if you stay away for a week or longer. Songs that matter can be downloaded in the settings.",
        Storage::Nothing => "This browser keeps nothing: the song is gone once you leave. You can download it in the settings.",
    }
}

fn name_song(ui: &mut Ui, mut n: Naming) -> Option<Naming> {
    let mut open = true;
    let done = ui.modal("Save song", vec2(440.0, 196.0), &mut open, |ui, mut r| {
        let mut buttons = r.take_bottom(30.0);
        let field = r.take_top(32.0);
        let id = ui.id("song name");
        if n.fresh {
            ui.set_focus(id);
        }
        let typed = TextField::with_id(id).placeholder("Name").show(ui, field, &mut n.name);
        r.skip_top(10.0);
        let at = song_at(&n.dir, &n.name);
        let taken = fs::is_there(&at) && n.own.as_ref() != Some(&at);
        let text = if taken { "There is another song with this name. It would be replaced." } else { how_long(innards_host::storage()) };
        ui.p.paragraph(r, Align::Left, text, &theme::small().color(if taken { theme::WARN } else { theme::BONE_DIM }));
        let ok = !clean(&n.name).is_empty();
        let label = if taken { "Replace it" } else { "Save" };
        let save = Button::new(label).id("save").primary().enabled(ok).show(ui, buttons.take_right(104.0)).clicked;
        buttons.take_right(8.0);
        let cancel = Button::new("Cancel").show(ui, buttons.take_right(88.0)).clicked;
        // Enter is quickly pressed: it never replaces another song.
        ((save || typed.status == TextStatus::Submitted && !taken) && ok, cancel || typed.status == TextStatus::Cancelled)
    });
    let (save, cancel) = done.unwrap_or_default();
    if save {
        let _ = n.tell.send(Some(song_at(&n.dir, &n.name)));
        ui.request_redraw();
        return None;
    }
    // Who asked hears of it by the end of the line.
    (open && !cancel).then_some(Naming { fresh: false, ..n })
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
            let text = "No songs are saved in this browser yet. A song you downloaded before, or made with innards on a Mac, \
                        can come from your computer.";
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
        buttons.take_right(8.0);
        cancel = Button::new("Cancel").show(ui, buttons.take_right(88.0)).clicked;
        other = Button::new("From this computer…").ghost().show(ui, buttons.take_left(164.0)).clicked;
        // Last, as Enter may belong to one of the others.
        if (go || ui.key_pressed(Key::Enter)) && !songs.is_empty() {
            take = Some(chosen);
        }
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

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};

    use innards_ui::{App, Headless};

    use super::*;

    struct Asking(Kept);

    impl App for Asking {
        fn frame(&mut self, ui: &mut Ui) {
            if let Some(Asked::Name(n)) = self.0.asked.take() {
                self.0.asked = name_song(ui, n).map(Asked::Name);
            }
        }
    }

    fn save(dir: &Path, name: &str, own: Option<PathBuf>) -> (Asking, Headless, Receiver<Option<PathBuf>>) {
        let (tx, rx) = channel();
        let mut a = Asking(Kept::default());
        a.0.ask(Panel::SaveSong { dir: dir.into(), name: format!("{name}.innards") }, own, &HashMap::new(), tx);
        let mut h = Headless::new(500, 300, 1.0).expect("headless");
        h.frame(&mut a).wait(300).frame(&mut a);
        (a, h, rx)
    }

    #[test]
    fn enter_never_replaces_another_song() {
        let dir = std::env::temp_dir().join(format!("innards-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let first = dir.join("Untitled.innards");
        std::fs::create_dir_all(&first).expect("folder");
        // The next one of this name is offered another.
        let (mut a, mut h, rx) = save(&dir, "Untitled", None);
        h.key("enter").frame(&mut a);
        assert_eq!(rx.try_recv(), Ok(Some(dir.join("Untitled 2.innards"))));
        // Who types a name that is taken has to press the button.
        let (mut a, mut h, rx) = save(&dir, "New", None);
        h.key("cmd+a").type_text("Untitled").frame(&mut a);
        h.key("enter").frame(&mut a).wait(300).frame(&mut a);
        assert!(rx.try_recv().is_err());
        h.click_on("Replace it").frame(&mut a).frame(&mut a);
        assert_eq!(rx.try_recv(), Ok(Some(first.clone())));
        // Over itself it is just saved.
        let (mut a, mut h, rx) = save(&dir, "Untitled", Some(first.clone()));
        h.key("enter").frame(&mut a);
        assert_eq!(rx.try_recv(), Ok(Some(first)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
