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
use crate::notes::{Phrase, Pick, harmony};

#[derive(Default)]
pub struct Words {
    /// The line in the strip below.
    line: String,
    /// Undo step of the line being typed.
    key: Option<u64>,
    /// Syllable being typed on its note.
    on: Option<(usize, String)>,
    fresh: bool,
    said: Said,
    intent: Intent,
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
        (self.key, self.on) = (None, None);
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
            let order = all(notes).order();
            let words: Vec<&str> = order.iter().map(|i| notes[*i].lyric.as_str()).collect();
            self.said.phones = vec![String::new(); notes.len()];
            for (i, syl) in order.iter().zip(singer::assign(&words)) {
                if !notes[*i].lyric.is_empty() {
                    self.said.phones[*i] = syl.phones().map(|p| p.name().to_lowercase()).collect::<Vec<_>>().join(" ");
                }
            }
        }
        &self.said.phones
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

fn all(notes: &[Note]) -> Phrase {
    Phrase::new(notes.to_vec(), (0..notes.len()).collect())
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
        // On a phone the line needs the room, unless there is news.
        let more = singer::split_line(&self.words.line).len() > p.pick.len();
        let count = if r.w > 420.0 || typing && more { r.take_right(130.0) } else { rect(r.right(), r.y, 0.0, r.h) };
        if !typing {
            self.words.line = p.words();
        }
        let mut line = std::mem::take(&mut self.words.line);
        let out = field.show(ui, r, &mut line);
        ui.name("words", r);
        let syllables = singer::split_line(&line);
        if out.changed() && typing {
            let key = match self.words.key {
                Some(k) => k,
                None => self.next_gesture(),
            };
            self.words.key = Some(key);
            let choice = self.pick().clone();
            let mut q = p.clone();
            q.sing(&syllables);
            // Typing over all notes doesn't choose them.
            q.pick = choice;
            self.put(desk, "Edit words", Some(key), q);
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
        let (n, m) = (syllables.len(), p.pick.len());
        if out.status == TextStatus::Submitted {
            ui.clear_focus();
            if n > m && m == s.notes.len() {
                self.write_tune(desk, &s, p, &syllables);
            }
        }
        self.words.line = line;
        let over = n > m;
        let text = match (over, m) {
            (true, m) if m == s.notes.len() => format!("Enter adds {} {}", n - m, if n - m == 1 { "note" } else { "notes" }),
            (_, 1) => format!("{n} on 1 note"),
            _ => format!("{n} on {m} notes"),
        };
        let st = theme::small().color(if over { theme::BONE } else { theme::BONE_DIM });
        if count.w > 0.0 {
            ui.p.text_in(count, Align::Right, &text, &st);
        }
    }

    /// Words without notes get some, one beat each, to be moved into a tune.
    fn write_tune(&mut self, desk: &mut Desk, s: &Scene, mut p: Phrase, syllables: &[String]) {
        let beat = (s.bar / 4).max(1);
        let last = p.order().last().map(|i| p.notes[*i].clone());
        let key = last.as_ref().map_or(harmony::nearest_tone(s.key, 60, 0), |n| n.key);
        let from = last.map_or(0, |n| (n.end() + beat - 1).div_euclid(beat) * beat);
        let missing = (syllables.len() - p.notes.len()) as Tick;
        p.add((0..missing).map(|i| Note { start: from + i * beat, len: beat, key, vel: 0.8, ..Default::default() }));
        p.pick = (0..p.notes.len()).collect();
        p.sing(syllables);
        self.put_growing(desk, s, "Write words", p);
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
        let out = field.show(ui, r, &mut text);
        let status = out.status;
        ui.name("syllable", r);
        // A space or a hyphen after some text goes on to the next note.
        let ends = |(at, c): &(usize, char)| *c == ' ' || (*c == '-' && *at > 0);
        let cut = text.char_indices().find(ends).map(|(at, _)| at).filter(|_| out.changed());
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
        let order = all(&s.notes).order();
        let at = order.iter().position(|o| *o == i).unwrap_or(0);
        let to = if back && tab { at.checked_sub(1) } else { Some(at + 1) };
        match to.and_then(|t| order.get(t)) {
            Some(next) => {
                let words = rest.filter(|r| !r.is_empty()).unwrap_or_else(|| s.notes[*next].lyric.clone());
                self.words.on = Some((*next, words));
                self.words.fresh = true;
                self.play(desk, s, &s.notes[*next].clone(), 0.25);
            }
            None => ui.clear_focus(),
        }
        ui.request_redraw();
    }
}
