//! The controls above the notes. What doesn't fit is left out, the least
//! important first; everything is also in the menu and the palette.

use innards_song::{PPQ, Tick};
use innards_ui::widgets::{Button, Dropdown, Segmented};
use innards_ui::{Align, Icon, Rect, Ui, rect, theme};

use super::scene::Scene;
use super::{Face, Roll};
use crate::desk::Desk;
use crate::notes::harmony;

/// Steps of the grid; a bar is filled in for the song's signature.
pub const STEPS: [(&str, Tick); 11] = [
    ("Bar", 0),
    ("1/2", 2 * PPQ),
    ("1/4", PPQ),
    ("1/4T", 2 * PPQ / 3),
    ("1/8", PPQ / 2),
    ("1/8T", PPQ / 3),
    ("1/16", PPQ / 4),
    ("1/16T", PPQ / 6),
    ("1/32", PPQ / 8),
    ("1/32T", PPQ / 12),
    ("1/64", PPQ / 16),
];
const NAMES: [&str; 11] = ["Bar", "1/2", "1/4", "1/4T", "1/8", "1/8T", "1/16", "1/16T", "1/32", "1/32T", "1/64"];
const H: f32 = 24.0;

impl Roll {
    /// Returns the room it leaves free.
    pub(super) fn toolbar(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, r: Rect, small: bool, face: &mut Face) -> Rect {
        let mut r = r;
        if !small {
            ui.p.fill(r, 0.0, theme::PLATE.alpha(0.6));
            let hair = ui.p.hair();
            ui.p.hline(r.x, r.right(), r.bottom(), hair, theme::EDGE);
            r = r.inset_xy(10.0, 0.0);
        } else {
            r.take_right(4.0);
        }
        let row = |r: &Rect| rect(r.x, r.center().y - H * 0.5, r.w, H);
        let mut r = row(&r);

        // From the right: always there.
        let tools = Button::new("Tools").id("tools").framed().on(self.prefs.tools);
        let at = r.take_right(54.0);
        if tools.hue(s.hue).tip_key("Tools", "Quantise, chords, rhythms and more.", "t").show(ui, at).clicked {
            self.toggle_tools(desk);
        }
        ui.name("tools", at);
        r.take_right(4.0);
        let fit = Button::icon(Icon::Fit).id("fit").tip_key("Fit", "Show the whole clip.", "w");
        if fit.show(ui, r.take_right(28.0)).clicked {
            self.want_fit = true;
        }
        r.take_right(8.0);

        if !small && r.w > 900.0 {
            let name = if s.clip.name.is_empty() { &s.track.name } else { &s.clip.name };
            let st = theme::strong();
            let w = ui.p.text_width(name, &st).min(150.0) + 8.0;
            let dot = r.take_left(14.0);
            ui.p.with_glow(0.6, |p| p.circle(rect(dot.x, dot.y, 8.0, dot.h).center(), 3.5, s.hue.base));
            ui.p.text_in(r.take_left(w), Align::Left, name, &st);
            r.take_left(10.0);
        }

        const FACES: [Face; 3] = [Face::Notes, Face::Drums, Face::Words];
        let mut at = FACES.iter().position(|f| f == face).unwrap_or(0);
        let faces = [(Icon::Piano, "Piano roll"), (Icon::Drum, "Drum grid"), (Icon::Voice, "Lyrics")];
        if r.w > 90.0 && Segmented::new("face").hue(s.hue).show(ui, r.take_left(84.0), &mut at, &faces).changed() {
            self.set_face(desk, s, FACES[at]);
            *face = FACES[at];
        }
        r.take_left(8.0);

        let drums = *face == Face::Drums;
        if r.w > 64.0 {
            let mut at = self.drawing(*face) as usize;
            let tools = [(Icon::Pointer, "Select (B)"), (Icon::Pencil, "Draw (B)")];
            if Segmented::new("tool").show(ui, r.take_left(58.0), &mut at, &tools).changed() {
                self.toggle_pencil(*face);
            }
            r.take_left(8.0);
        }
        if r.w > 100.0 {
            let magnet = Button::icon(Icon::Magnet).id("snap").on(desk.grid.on).hue(s.hue);
            if magnet.tip("Snap", "Notes land on the grid. Hold ⌘ while dragging for free movement.").show(ui, r.take_left(26.0)).clicked {
                desk.grid.on = !desk.grid.on;
            }
            r.take_left(2.0);
            let bar = s.bar;
            let step = |i: usize| if i == 0 { bar } else { STEPS[i].1 };
            let mut at = (0..STEPS.len()).find(|i| step(*i) == desk.grid.step).unwrap_or(6);
            if Dropdown::new("Grid").show(ui, r.take_left(66.0), &mut at, &NAMES).changed() {
                desk.grid.step = step(at);
            }
            r.take_left(8.0);
        }
        let mut switch = |ui: &mut Ui, on: &mut bool, icon: Icon, tip: (&str, &str, &str), keep: f32| {
            if r.w > keep {
                let b = Button::icon(icon).id(tip.0).on(*on).hue(s.hue).tip_key(tip.0, tip.1, tip.2);
                if b.show(ui, r.take_left(26.0)).clicked {
                    *on = !*on;
                }
                r.take_left(2.0);
            }
        };
        let info = self.info_width(s);
        if harmony::has_scale(s.key) && !drums {
            switch(ui, &mut self.prefs.in_key, Icon::Lock, ("Stay in key", "Moved and drawn notes keep to the song's scale.", ""), 26.0);
        }
        if !drums {
            switch(ui, &mut self.prefs.others, Icon::Layers, ("Other tracks", "Show their notes behind these.", ""), 60.0);
        }
        switch(ui, &mut self.prefs.hear, Icon::Speaker, ("Hear notes", "Play notes when they are touched.", ""), 90.0);
        let step = ("Step input", "Write what you play, one step after the other.", "i");
        switch(ui, &mut self.prefs.step, Icon::Steps, step, 120.0);
        if info > 0.0 && r.w > info + 8.0 {
            let rows = self.rows(s, *face);
            let c = r.take_right(info);
            self.info(ui, desk, s, &rows, c);
        }
        r
    }

    pub(super) fn set_face(&mut self, desk: &mut Desk, s: &Scene, face: Face) {
        self.cancel(desk);
        self.words.leave();
        self.faces.insert(s.track.id, face);
    }

    pub(super) fn toggle_pencil(&mut self, face: Face) {
        let on = if face == Face::Drums { &mut self.prefs.paint } else { &mut self.prefs.pencil };
        *on = !*on;
        self.prefs.eager = false;
    }
}
