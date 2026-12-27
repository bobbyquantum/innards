//! What a song says about itself: a card under its name in the top bar, and
//! a small note with its words when a demo is opened for the first time.

use innards_ui::theme;
use innards_ui::widgets::{Button, TextArea, TextField};
use innards_ui::{Align, Icon, Placement, Rect, Sense, Tip, Ui, layer, rect, vec2};

use super::Shell;
use crate::desk::{Place, id_of};
use crate::parts::miniature::duration;

/// Demos whose words were shown already, one title per line.
const READ: &str = "demos-read.txt";
/// Seconds that they stay if nobody puts them away.
const STAY: f64 = 60.0;

#[derive(Default)]
pub struct About {
    /// The words of this song (counted by [`crate::desk::Desk::songs`]) are
    /// shown, since then.
    story: Option<(u64, f64)>,
    /// The song that was looked at last.
    seen: u64,
    /// Something is being typed in the card.
    typing: bool,
    /// Where the name was drawn, and the wish to open the card there.
    pub name_at: Option<Rect>,
    pub open: bool,
}

impl Shell {
    /// Call after the top bar was drawn.
    pub(super) fn about(&mut self, ui: &mut Ui) {
        let id = ui.id("about");
        let Some(at) = self.about.name_at.take().filter(|_| self.desk.depth().len() > 1) else { return };
        if std::mem::take(&mut self.about.open) {
            self.about.story = None;
            ui.toggle_popup(id, at);
        }
        let size = vec2(392.0, 396.0f32.min(ui.window().h - 70.0));
        let shown = ui.popover(id, size, Placement::Below, |ui, r| self.card(ui, r));
        if shown == Some(true) {
            ui.close_popup(id);
        }
        if shown.is_none() && std::mem::take(&mut self.about.typing) {
            self.desk.seal();
        }
    }

    /// Name, artist and notes; true if it is to be closed.
    fn card(&mut self, ui: &mut Ui, r: Rect) -> bool {
        let mut r = r.inset(6.0);
        let mut head = r.take_top(24.0);
        let cross = head.take_right(28.0).centered(28.0, 28.0);
        let done = Button::icon(Icon::Close).id("close about").ghost().tip_key("Close", "", "esc").show(ui, cross).clicked;
        ui.p.text_in(head, Align::Left, "About this song", &theme::title());
        r.take_top(2.0);
        let p = &self.desk.p;
        let bars = (p.finish() + p.bar() - 1) / p.bar();
        let count = |n: i64, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
        let long = duration(p.tempo_map().seconds(p.finish() as f64) as f32);
        let facts = format!("{}, {}, {long}", count(p.tracks.len() as i64, "track"), count(bars, "bar"));
        ui.p.text_in(r.take_top(18.0), Align::Left, &facts, &theme::small().color(theme::BONE_DIM));
        r.take_top(12.0);

        let mut song = (p.name.clone(), p.artist.clone(), p.notes.clone());
        let mut edit = innards_ui::Edit::NONE;
        let label = theme::small().color(theme::BONE_DIM);
        for (what, hint, text) in [("Name", "Untitled", &mut song.0), ("Artist", "Who made it", &mut song.1)] {
            let mut row = r.take_top(28.0);
            ui.p.text_in(row.take_left(56.0), Align::Left, what, &label);
            ui.name(&format!("song {}", what.to_lowercase()), row);
            let e = TextField::new(what).placeholder(hint).show(ui, row, text).response.edit;
            edit.changed |= e.changed;
            edit.ended |= e.ended;
            r.take_top(8.0);
        }
        ui.p.text_in(r.take_top(20.0), Align::Left, "Notes", &label);
        ui.name("song notes", r);
        let hint = "What to listen for, what to open, who plays: for whoever opens this song, or for yourself.";
        let e = TextArea::new("notes").placeholder(hint).show(ui, r, &mut song.2).response.edit;
        if edit.changed || e.changed {
            self.about.typing = true;
            self.desk.drag("Edit “About this song”", id_of(&"about"), |p| (p.name, p.artist, p.notes) = song);
        }
        if edit.ended || e.ended {
            self.about.typing = false;
            self.desk.seal();
        }
        done
    }

    /// The words of a demo, once, in a corner where they hide little.
    /// Returns whether they are there.
    pub(super) fn story(&mut self, ui: &mut Ui, stage: Rect) -> bool {
        let song = self.desk.songs;
        if self.about.seen != song {
            self.about.seen = song;
            self.about.story = None;
            let title = &self.desk.p.name;
            let read = self.desk.library.read(READ);
            if self.desk.is_demo() && !self.desk.p.notes.is_empty() && !read.lines().any(|l| l == title) {
                self.desk.library.write(READ, &format!("{read}{title}\n"));
                self.about.story = Some((song, ui.time() + 0.8));
            }
        }
        let Some((_, from)) = self.about.story else { return false };
        let age = ui.time() - from;
        if age > STAY || *self.desk.place() != Place::Song {
            self.about.story = None;
            return false;
        }
        if age < 0.0 {
            ui.request_redraw_after(-age as f32);
            return true;
        }
        let shown = ui.animate_with(ui.id(("story", song)), 0.0, 1.0, 12.0);
        if self.story_note(ui, stage, shown) {
            self.about.story = None;
        }
        true
    }

    fn story_note(&mut self, ui: &mut Ui, stage: Rect, shown: f32) -> bool {
        let st = theme::small().color(theme::BONE_DIM.mix(theme::BONE, 0.45));
        let w = 340.0f32.min(stage.w - 24.0);
        let lh = 17.0;
        let mut lines = ui.p.wrap(&self.desk.p.notes, &st, w - 32.0);
        let most = (((stage.h - 110.0) / lh) as usize).max(3);
        if lines.len() > most {
            lines.truncate(most);
            if let Some(l) = lines.last_mut() {
                l.push_str(" …");
            }
        }
        // An empty line needs less room than a full one.
        let step = |l: &String| if l.is_empty() { 8.0 } else { lh };
        let h = 38.0 + lines.iter().map(step).sum::<f32>() + 34.0;
        let r = rect(stage.right() - w - 12.0, stage.bottom() - h - 12.0 + 6.0 * (1.0 - shown), w, h);
        let mut away = false;
        ui.overlay(layer::FLOATING, |ui| {
            ui.opacity(shown, |ui| {
                ui.interact(ui.id("story"), r, Sense::BLOCK);
                ui.name("song story", r);
                ui.p.frosted(r, theme::R_PLATE, theme::PLATE_HI.alpha(0.86), theme::BONE_FAINT);
                let mut x = r.inset_xy(16.0, 0.0);
                x.skip_top(8.0);
                let mut head = x.take_top(24.0);
                let cross = rect(r.right() - 34.0, head.y - 1.0, 28.0, 28.0);
                let b = Button::icon(Icon::Close).id("close story").ghost();
                away = b.tip("Close", "It stays under the song's name.").show(ui, cross).clicked;
                head.take_right(24.0);
                ui.p.text_in(head, Align::Left, &self.desk.p.name, &theme::strong());
                x.skip_top(4.0);
                for l in &lines {
                    let row = x.take_top(step(l));
                    ui.p.text_in(row, Align::Left, l, &st);
                }
                x.skip_top(4.0);
                let more = &ui.hands("Always there: click the song's name");
                let row = x.take_top(20.0);
                let tw = ui.p.text_width(more, &theme::small());
                let link = Rect { w: tw.min(row.w), ..row };
                let l = ui.interact(ui.id("more"), link, Sense::CLICK);
                let c = ui.hover_mix(&l, theme::BONE_DIM, theme::BONE);
                ui.p.text_in(row, Align::Left, more, &theme::small().color(c));
                ui.tooltip(&l, || Tip::new("About this song"));
                if l.clicked {
                    self.about.open = true;
                    away = true;
                }
            });
        });
        away
    }
}
