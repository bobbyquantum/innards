//! Words for a singing instrument: a line laid over the notes, or syllable
//! by syllable on them.

use std::sync::{Arc, Weak};

use innards_dsp::singer::{self, Idea, SIGNS, Sign};
use innards_song::{Note, Project, TempoPoint, Tick, Track};
use innards_ui::widgets::{Button, Menu, MenuRow, TextField, TextStatus};
use innards_ui::{Align, Icon, Key, Rect, Ui, rect, theme};

use super::Roll;
use super::scene::{Geo, Scene};
use crate::desk::Desk;
use crate::notes::{Line, Phrase, Pick, harmony};

/// Stands for the sounds of what the singer can't read.
pub(super) const UNREAD: &str = "?";

#[derive(Default)]
pub struct Words {
    /// The line in the strip below.
    line: String,
    /// The words before anything was typed, and the notes they were on.
    before: Option<Before>,
    /// Undo step of the line being typed, once it changed something.
    key: Option<u64>,
    /// Syllable being typed on its note.
    on: Option<(usize, String)>,
    fresh: bool,
    said: Said,
    intent: Intent,
}

struct Before {
    line: Line,
    of: Phrase,
    /// The notes as they have to be now, or someone else changed them.
    now: Arc<Vec<Note>>,
}

/// How the notes' words are pronounced.
#[derive(Default)]
struct Said {
    of: Weak<Vec<Note>>,
    phones: Vec<String>,
}

/// What the singer plans to do with the lines, see
/// [`innards_dsp::singer::lines`].
#[derive(Default)]
pub(super) struct Intent {
    of: Weak<Track>,
    clip: u64,
    tempo: Vec<TempoPoint>,
    pub ideas: Vec<Option<Idea>>,
    /// How much of it the voice follows; 0 also if it can't.
    pub amount: f32,
}

impl Words {
    pub fn leave(&mut self) {
        (self.key, self.on, self.before) = (None, None, None);
    }
    /// Type on this note.
    pub fn edit(&mut self, note: usize, s: &Scene) {
        self.on = s.notes.get(note).map(|n| (note, n.lyric.clone()));
        self.fresh = true;
    }

    pub(super) fn intent(&mut self, p: &Project, s: &Scene) -> &Intent {
        let i = &mut self.intent;
        if !std::ptr::eq(i.of.as_ptr(), Arc::as_ptr(&s.track)) || i.clip != s.id || i.tempo != p.tempo {
            (i.of, i.clip, i.tempo) = (Arc::downgrade(&s.track), s.id, p.tempo.clone());
            i.amount = s.track.instrument.as_ref().and_then(|d| d.param("phrasing")).unwrap_or(0.0);
            i.ideas = if i.amount > 0.0 { innards_song::score::ideas(p, s.id) } else { Vec::new() };
        }
        i
    }

    /// Phones of each note, by its place in the list.
    pub fn phones(&mut self, notes: &Arc<Vec<Note>>) -> &[String] {
        if !std::ptr::eq(self.said.of.as_ptr(), Arc::as_ptr(notes)) {
            self.said.of = Arc::downgrade(notes);
            self.said.phones = phones(notes);
        }
        &self.said.phones
    }

    /// Whether this is just being typed: nobody is told yet that it can't be
    /// read.
    pub fn is_new(&self, lyric: &str) -> bool {
        self.before.as_ref().is_some_and(|b| b.of.notes.iter().all(|n| n.lyric != lyric))
    }

    /// The first word that the singer can't read.
    fn unread<'a>(&mut self, notes: &'a Arc<Vec<Note>>) -> Option<&'a str> {
        let i = self.phones(notes).iter().position(|p| p == UNREAD)?;
        Some(&notes[i].lyric)
    }
}

/// The ways to sing the picked words; the one that was chosen, and whether
/// to do it from now on.
pub(super) fn ways(m: &mut Menu, p: &Phrase) -> Option<(&'static Sign, bool)> {
    let mut chosen = None;
    for s in &SIGNS {
        let on = p.is_sung(s.way);
        let text = format!("{}   {}la{}", s.name, s.before, s.after);
        if m.row(MenuRow { text: &text, checked: Some(on), ..Default::default() }) {
            chosen = Some((s, !on));
        }
    }
    chosen
}

/// What each note with words on it sings, or [`UNREAD`]. A chord is one place
/// in the line, see [`innards_song::score::chords`].
fn phones(notes: &[Note]) -> Vec<String> {
    let mut out = vec![String::new(); notes.len()];
    let chords = innards_song::score::chords(notes);
    let shared = |c: &Vec<usize>| c.iter().map(|i| notes[*i].lyric.as_str()).find(|l| !l.is_empty()).unwrap_or("");
    let mut line: Vec<&str> = chords.iter().map(shared).collect();
    let read = |s: &singer::Syllable| s.phones().map(|p| p.name().to_lowercase()).collect::<Vec<_>>().join(" ");
    let together = singer::assign(&line);
    for (at, chord) in chords.iter().enumerate() {
        for &i in chord.iter().filter(|i| !notes[**i].lyric.is_empty()) {
            let own = notes[i].lyric.as_str();
            out[i] = if !singer::is_read(own) {
                UNREAD.into()
            } else if own == line[at] {
                read(&together[at])
            } else {
                let others = std::mem::replace(&mut line[at], own);
                let text = read(&singer::assign(&line)[at]);
                line[at] = others;
                text
            };
        }
    }
    out
}

fn all(notes: &[Note]) -> Phrase {
    Phrase::new(notes.to_vec(), (0..notes.len()).collect())
}

/// Where typing went on to the next note: at a space or a hyphen after some
/// text, if it was typed just now, at the end, and not among sounds in
/// brackets.
fn next_begins(before: &str, now: &str) -> Option<usize> {
    let same = |(a, b): &(char, char)| a == b;
    let front: usize = before.chars().zip(now.chars()).take_while(same).map(|(c, _)| c.len_utf8()).sum();
    // Something of the old text comes after what was typed.
    if front < before.len() && now[front..].ends_with(before[front..].chars().next_back()?) {
        return None;
    }
    let mut open = false;
    for (at, c) in now.char_indices() {
        open = c == '[' || open && c != ']';
        if at >= front && !open && (c == ' ' || c == '-' && at > 0) {
            return Some(at);
        }
    }
    None
}

impl Roll {
    pub(super) fn sing_like(&mut self, desk: &mut Desk, mut p: Phrase, sign: &Sign, on: bool) {
        p.sing_like(sign, on);
        self.put(desk, if on { sign.name } else { "Sing it plainly" }, None, p);
    }

    pub(super) fn words_strip(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect) {
        let Some(s) = Scene::of(&desk.p, self.clip) else { return };
        ui.p.fill(r, 0.0, theme::PLATE.alpha(0.8));
        let hair = ui.p.hair();
        ui.p.hline(r.x, r.right(), r.y, hair, theme::EDGE);
        let mut r = r.inset_xy(10.0, 4.0);
        // One picked note is just the one drawn last: a line is for all, and
        // for a single word there is the field on the note.
        let p = if self.pick().len() > 1 { self.phrase(&s) } else { all(&s.notes) };
        let picked = self.phrase(&s);
        let some = picked.picked().any(|n| !n.lyric.is_empty());
        let how = Button::new("Sing it").id("ways").menu_arrow().enabled(some);
        let how = match some {
            true => how.tip("Belt, whisper, growl and more", "Signs on the picked words. They can be typed, too: love! belts it, (love) whispers."),
            false => how.tip("Belt, whisper, growl and more", "Pick notes with words on them first."),
        };
        let at = r.take_right(84.0);
        r.take_right(10.0);
        let b = how.show(ui, at);
        if b.clicked {
            ui.toggle_popup(b.id, at);
        }
        let mut like = None;
        ui.menu(b.id, |m| like = ways(m, &picked));
        if let Some((sign, on)) = like {
            return self.sing_like(desk, picked, sign, on);
        }
        let field = TextField::new("words").icon(Icon::Voice).keep_focus();
        let field = field.placeholder("Type the words: one syllable for each note, - holds the vowel");
        let typing = ui.has_focus(field.id(ui));
        let mut before = self.words.before.take().filter(|b| {
            let same = Arc::ptr_eq(&b.now, &s.notes) || b.now == s.notes;
            same && b.of.pick == p.pick && (typing || self.words.key.is_none())
        });
        let fresh = before.is_none();
        let begun = before.get_or_insert_with(|| Before { line: p.line(), of: p.clone(), now: s.notes.clone() });
        begun.now = s.notes.clone();
        if !typing || fresh && self.words.key.is_none() {
            self.words.line.clone_from(&begun.line.text);
        }
        let m = begun.line.count();
        let unread = if typing || r.w < 760.0 { None } else { self.words.unread(&s.notes) };
        let unread = unread.map(|w| format!("Can't read “{}”: the vowel before is held", ui.p.ellipsize(w, &theme::small(), 60.0)));
        // On a phone the line needs the room, unless there is news.
        let more = singer::split_line(&self.words.line).len() > m;
        let wide = if unread.is_some() { 330.0 } else { 130.0 };
        let count = if r.w > 420.0 || typing && more { r.take_right(wide) } else { rect(r.right(), r.y, 0.0, r.h) };
        let mut line = std::mem::take(&mut self.words.line);
        let out = field.show(ui, r, &mut line);
        ui.name("words", r);
        let lyrics = begun.line.changed(&line);
        if out.changed() && typing {
            let key = self.words.key.unwrap_or_else(|| self.next_gesture());
            let mut q = begun.of.clone();
            q.sing(&begun.line, &lyrics);
            // Typing over all notes doesn't choose them.
            q.pick = self.pick().clone();
            let now = Arc::new(q.notes.clone());
            if self.put(desk, "Edit words", Some(key), q) {
                self.words.key = Some(key);
                begun.now = now;
            }
        }
        match out.status {
            TextStatus::Cancelled if self.words.key.take().is_some() && desk.can_undo() == Some("Edit words") => {
                desk.abort();
            }
            TextStatus::Submitted | TextStatus::Left => {
                self.words.key = None;
                desk.seal();
            }
            _ => {}
        }
        let n = lyrics.len();
        let (over, whole) = (n > m, p.pick.len() == s.notes.len());
        if out.status == TextStatus::Submitted {
            ui.clear_focus();
            if over && whole && line != begun.line.text {
                self.write_tune(desk, &lyrics[m..]);
            }
        }
        let text = match (over, m) {
            _ if unread.is_some() => unread.unwrap_or_default(),
            (true, _) if whole => format!("Enter adds {} {}", n - m, if n - m == 1 { "note" } else { "notes" }),
            (_, 1) => format!("{n} on 1 {}", if begun.line.chords { "chord" } else { "note" }),
            _ => format!("{n} on {m} {}", if begun.line.chords { "chords" } else { "notes" }),
        };
        self.words.line = line;
        if !matches!(out.status, TextStatus::Submitted | TextStatus::Cancelled | TextStatus::Left) {
            self.words.before = before;
        }
        let st = theme::small().color(if over { theme::BONE } else { theme::BONE_DIM });
        if count.w > 0.0 {
            ui.p.text_in(count, Align::Right, &text, &st);
        }
    }

    /// Words without notes get some, one beat each, to be moved into a tune.
    fn write_tune(&mut self, desk: &mut Desk, lyrics: &[String]) {
        let Some(s) = Scene::of(&desk.p, self.clip) else { return };
        let mut p = all(&s.notes);
        let beat = (s.bar / 4).max(1);
        let last = p.order().last().map(|i| p.notes[*i].clone());
        let key = last.as_ref().map_or(harmony::nearest_tone(s.key, 60, 0), |n| n.key);
        let from = last.map_or(0, |n| (n.end() + beat - 1).div_euclid(beat) * beat);
        let note = |(i, l): (usize, &String)| Note { start: from + i as Tick * beat, len: beat, key, vel: 0.8, lyric: l.clone(), ..Default::default() };
        p.add(lyrics.iter().enumerate().map(note));
        self.put_growing(desk, &s, "Write words", p);
        self.set_pick(Pick::new());
    }

    /// The field on a note while its syllable is typed.
    pub(super) fn syllable(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, geo: &Geo) {
        let Some((i, mut text)) = self.words.on.take() else { return };
        let Some(n) = s.notes.get(i) else { return };
        let Some(r) = geo.note(n, 0) else { return };
        let r = rect(r.x - 2.0, r.center().y - 12.0, r.w.max(76.0) + 4.0, 24.0);
        ui.p.fill(r, theme::R_CONTROL, theme::PLATE);
        let field = TextField::new(("syllable", i)).keep_focus().style(theme::strong());
        let id = field.id(ui);
        if std::mem::take(&mut self.words.fresh) {
            ui.set_focus(id);
            self.set_pick(Pick::from([i]));
        }
        let tab = ui.has_focus(id) && ui.key_pressed(Key::Tab);
        let back = ui.mods().shift;
        if tab {
            ui.consume_key(Key::Tab);
        }
        let before = text.clone();
        let out = field.show(ui, r, &mut text);
        let status = out.status;
        ui.name("syllable", r);
        let cut = next_begins(&before, &text).filter(|_| out.changed());
        let rest = cut.map(|at| {
            let rest = text[at + 1..].trim_start().to_string();
            text.truncate(at + (text.as_bytes()[at] == b'-') as usize);
            rest
        });
        match status {
            TextStatus::Cancelled => return ui.clear_focus(),
            TextStatus::Editing if !tab && rest.is_none() => {
                self.words.on = Some((i, text));
                return;
            }
            _ => {}
        }
        let mut p = self.phrase(s);
        p.notes[i].lyric = text.trim().to_string();
        self.put(desk, "Edit words", None, p);
        let ended = matches!(status, TextStatus::Submitted | TextStatus::Left | TextStatus::Idle);
        if ended && !tab && rest.is_none() {
            if status == TextStatus::Submitted {
                ui.clear_focus();
            }
            return;
        }
        match all(&s.notes).next_sung(i, back && tab) {
            Some(next) => {
                let words = rest.filter(|r| !r.is_empty()).unwrap_or_else(|| s.notes[next].lyric.clone());
                self.words.on = Some((next, words));
                self.words.fresh = true;
                self.play(desk, s, &s.notes[next].clone(), 0.25);
            }
            None => ui.clear_focus(),
        }
        ui.request_redraw();
    }
}
