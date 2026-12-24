//! What keys, menus and the palette do to notes.

use std::collections::BTreeSet;

use innards_song::{Event, Note, Tick};
use innards_ui::widgets::{Menu, MenuRow};
use innards_ui::{Command, Icon, Response, Ui};

use super::scene::{Geo, Scene};
use super::tools::{Once, Tool};
use super::{Face, Roll};
use crate::desk::{Clipboard, Desk};
use crate::notes::{Phrase, Pick, SHORTEST};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    All,
    SamePitch,
    Next,
    Previous,
    Copy,
    Cut,
    Paste,
    Duplicate,
    Delete,
    Split,
    Join,
    Mute,
    Slide,
    /// Time in grid steps, height in rows.
    Nudge(i32, i32),
    /// Ticks.
    Fine(i32),
    Octave(i32),
    Longer(i32),
    Louder(i32),
    Tool(Tool),
    Once(Once),
}

/// What, its name, shortcut, icon; whether holding the key repeats it.
type Row = (Do, &'static str, &'static str, Icon, bool);

const TABLE: &[Row] = &[
    (Do::All, "Select all notes", "cmd+a", Icon::Pointer, false),
    (Do::SamePitch, "Select same pitch", "p", Icon::Pointer, false),
    (Do::Next, "Next note", "tab", Icon::ChevronRight, true),
    (Do::Previous, "Previous note", "shift+tab", Icon::ChevronLeft, true),
    (Do::Copy, "Copy notes", "cmd+c", Icon::Copy, false),
    (Do::Cut, "Cut notes", "cmd+x", Icon::Cut, false),
    (Do::Paste, "Paste notes", "cmd+v", Icon::Paste, true),
    (Do::Duplicate, "Duplicate notes", "cmd+d", Icon::Duplicate, true),
    (Do::Delete, "Delete notes", "backspace", Icon::Trash, false),
    (Do::Split, "Split notes", "s", Icon::Scissors, false),
    (Do::Join, "Join notes", "j", Icon::Link, false),
    (Do::Mute, "Mute notes", "m", Icon::Mute, false),
    (Do::Slide, "Slide into notes", "g", Icon::Automation, false),
    (Do::Tool(Tool::Quantise), "Quantise", "q", Icon::Magnet, false),
    (Do::Tool(Tool::Humanise), "Humanise", "h", Icon::Hand, false),
    (Do::Tool(Tool::Chords), "Chords", "c", Icon::Layers, false),
    (Do::Nudge(-1, 0), "Move earlier", "left", Icon::ChevronLeft, true),
    (Do::Nudge(1, 0), "Move later", "right", Icon::ChevronRight, true),
    (Do::Nudge(0, 1), "Move up", "up", Icon::ChevronUp, true),
    (Do::Nudge(0, -1), "Move down", "down", Icon::ChevronDown, true),
    (Do::Octave(1), "Octave up", "shift+up", Icon::ChevronUp, true),
    (Do::Octave(-1), "Octave down", "shift+down", Icon::ChevronDown, true),
    (Do::Longer(1), "Longer", "shift+right", Icon::ChevronRight, true),
    (Do::Longer(-1), "Shorter", "shift+left", Icon::ChevronLeft, true),
    (Do::Louder(1), "Louder", "alt+up", Icon::ChevronUp, true),
    (Do::Louder(-1), "Softer", "alt+down", Icon::ChevronDown, true),
    (Do::Fine(1), "Move a little later", "alt+right", Icon::ChevronRight, true),
    (Do::Fine(-1), "Move a little earlier", "alt+left", Icon::ChevronLeft, true),
];

/// Tools without a key are in the palette too.
const MORE: &[(Do, &str)] = &[
    (Do::Tool(Tool::Legato), "Legato"),
    (Do::Tool(Tool::Staccato), "Staccato"),
    (Do::Tool(Tool::Ramp), "Velocity ramp"),
    (Do::Tool(Tool::Drummer), "Play like a drummer"),
    (Do::Tool(Tool::Transpose), "Transpose in key"),
    (Do::Tool(Tool::Strum), "Strum chords"),
    (Do::Tool(Tool::Arpeggio), "Arpeggio"),
    (Do::Tool(Tool::Rhythm), "Even rhythm"),
    (Do::Tool(Tool::Melody), "Random melody"),
    (Do::Once(Once::Reverse), "Reverse notes"),
    (Do::Once(Once::Faster), "Double speed"),
    (Do::Once(Once::Slower), "Half speed"),
    (Do::Once(Once::Invert), "Turn upside down"),
    (Do::Once(Once::Snap), "Snap notes to key"),
];

/// Notes being written from a keyboard.
#[derive(Default)]
pub struct Stepping {
    held: BTreeSet<u8>,
    /// Where the chord being played goes, and its undo step.
    at: Option<(Tick, u64)>,
}

impl Roll {
    pub(super) fn commands(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, face: Face) {
        const GROUP: &str = "Notes";
        if self.hold.is_some() {
            return;
        }
        for (what, name, key, icon, repeats) in TABLE {
            let mut c = Command::new(name).category(GROUP).shortcut(key).icon(*icon).enabled(self.can(*what, desk, s));
            if *repeats {
                c = c.repeats();
            }
            if ui.command(c) {
                self.act(ui, desk, *what);
            }
        }
        // The other delete key.
        let other = Command::new("Delete notes forward").shortcut("delete").hidden();
        if ui.command(other.enabled(!self.pick().is_empty() || self.curves.has_chosen())) {
            self.act(ui, desk, Do::Delete);
        }
        for (what, name) in MORE {
            if ui.command(Command::new(name).category(GROUP).enabled(self.can(*what, desk, s))) {
                self.act(ui, desk, *what);
            }
        }
        if ui.command(Command::new("Draw notes").category(GROUP).shortcut("b").icon(Icon::Pencil)) {
            self.toggle_pencil(face);
        }
        if ui.command(Command::new("Note tools").category(GROUP).shortcut("t").icon(Icon::Settings)) {
            self.toggle_tools(desk);
        }
        if ui.command(Command::new("Step input").category(GROUP).shortcut("i").icon(Icon::Steps)) {
            self.prefs.step = !self.prefs.step;
        }
        if ui.command(Command::new("Fit clip").category(GROUP).shortcut("w").icon(Icon::Fit)) {
            self.want_fit = true;
        }
        for (name, key, icon, k) in
            [("Zoom in", "cmd+plus", Icon::ZoomIn, 1.3f32), ("Zoom in", "cmd+=", Icon::ZoomIn, 1.3), ("Zoom out", "cmd+-", Icon::ZoomOut, 1.0 / 1.3)]
        {
            let c = Command::new(name).category(GROUP).shortcut(key).icon(icon).repeats();
            if ui.command(if key == "cmd+=" { c.hidden() } else { c }) {
                self.zoom(ui, k);
            }
        }
        for (name, to) in [("Show piano roll", Face::Notes), ("Show drum grid", Face::Drums), ("Show lyrics", Face::Words)] {
            if ui.command(Command::new(name).category(GROUP).enabled(face != to)) {
                self.set_face(desk, s, to);
                ui.request_redraw();
            }
        }
    }

    /// Right after a recording the arrangement still has the keys, but this
    /// one can only mean the notes. True if it was used.
    pub(super) fn offer_quantise(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene) -> bool {
        let what = Do::Tool(Tool::Quantise);
        let c = Command::new("Quantise").category("Notes").shortcut("q").icon(Icon::Magnet);
        let used = ui.command(c.enabled(self.can(what, desk, s)));
        if used {
            self.act(ui, desk, what);
        }
        used
    }

    fn zoom(&mut self, ui: &mut Ui, k: f32) {
        let Some(w) = self.geo.as_ref().map(|g| g.grid.w) else { return };
        if let Some(look) = self.shown.and_then(|p| self.looks.get_mut(&p)) {
            let mut to = look.goal.map_or(look.x, |g| g.0);
            to.zoom_at(w * 0.5, k);
            let which = self.geo.as_ref().is_some_and(|g| g.rows.drums()) as usize;
            look.goal = Some((to, look.y[which]));
        }
        ui.request_redraw();
    }

    fn can(&self, what: Do, desk: &Desk, s: &Scene) -> bool {
        let some = !self.pick().is_empty();
        match what {
            Do::All | Do::Next | Do::Previous => !s.notes.is_empty(),
            Do::Paste => matches!(desk.clipboard, Clipboard::Notes(_)),
            // Without a choice, arrows move the cursor.
            Do::Nudge(t, _) => some || t != 0,
            Do::Split => some,
            Do::Delete => some || self.prefs.step || self.curves.has_chosen(),
            Do::Join => self.pick().len() > 1,
            Do::Tool(Tool::Chords | Tool::Rhythm | Tool::Melody) => true,
            Do::Tool(_) | Do::Once(_) => !s.notes.is_empty(),
            _ => some,
        }
    }

    pub(super) fn act(&mut self, ui: &mut Ui, desk: &mut Desk, what: Do) {
        let Some(s) = Scene::of(&desk.p, self.clip) else { return };
        ui.request_redraw();
        if let Do::Tool(t) = what {
            return self.open_tool(desk, t);
        }
        if let Do::Once(o) = what {
            return self.once(desk, o);
        }
        if what == Do::Delete && self.curves.has_chosen() {
            return self.curves.delete(desk);
        }
        let mut p = self.phrase(&s);
        let grid = desk.grid.step;
        let first = p.picked().min_by_key(|n| n.start).cloned();
        // Nudges in a row are one step back.
        let mut key = None;
        let name = match what {
            Do::All => return self.set_pick((0..s.notes.len()).collect()),
            Do::SamePitch => {
                let keys: BTreeSet<u8> = p.picked().map(|n| n.key).collect();
                let these = s.notes.iter().enumerate().filter(|(_, n)| keys.contains(&n.key));
                return self.set_pick(these.map(|(i, _)| i).collect());
            }
            Do::Next | Do::Previous => return self.walk(desk, &s, what == Do::Next),
            Do::Copy | Do::Cut => {
                desk.clipboard = Clipboard::Notes(p.copy());
                if what == Do::Copy {
                    return;
                }
                p.delete();
                "Cut notes"
            }
            Do::Paste => {
                let Clipboard::Notes(notes) = desk.clipboard.clone() else { return };
                let at = self.cursor(&s);
                p.paste(&notes, at);
                p.tidy();
                let after = p.span().map(|(_, b)| (b - at + grid - 1).div_euclid(grid) * grid + at);
                self.put_growing(desk, &s, "Paste notes", p);
                return self.set_cursor(after);
            }
            Do::Duplicate => {
                p.duplicate(grid);
                p.tidy();
                return self.put_growing(desk, &s, "Duplicate notes", p);
            }
            Do::Delete if p.pick.is_empty() => {
                // Step input: take back the last step.
                let at = self.cursor(&s);
                let Some(last) = s.notes.iter().map(|n| n.start).filter(|t| *t < at).max() else { return };
                p.retain(|_, n| n.start != last);
                self.put(desk, "Delete step", None, p);
                return self.set_cursor(Some(last));
            }
            Do::Delete => {
                p.delete();
                "Delete notes"
            }
            Do::Split => {
                // At the playhead or cursor if it crosses a note, else in halves.
                let now = s.fold(desk.now() as Tick - s.base());
                let set = self.picks.get(&s.id).and_then(|p| p.cursor);
                if !(set.is_some_and(|c| p.split(c)) || p.split(now)) {
                    let grouped: BTreeSet<Tick> = p.picked().map(|n| n.start + n.len / 2).collect();
                    for t in grouped {
                        let halves: Pick = p.pick.iter().copied().filter(|i| p.notes[*i].start + p.notes[*i].len / 2 == t).collect();
                        let all = std::mem::replace(&mut p.pick, halves);
                        if p.picked().all(|n| n.len >= 2 * SHORTEST) {
                            p.split(t);
                        }
                        p.pick.extend(all);
                    }
                }
                "Split notes"
            }
            Do::Join => {
                p.join();
                "Join notes"
            }
            Do::Mute => {
                p.toggle_mute();
                "Mute notes"
            }
            Do::Slide => {
                p.toggle_slide();
                "Slide into notes"
            }
            Do::Nudge(t, _) if p.pick.is_empty() => {
                let at = self.cursor(&s) + t as Tick * grid;
                return self.set_cursor(Some(at));
            }
            Do::Nudge(t, rows) => {
                key = Some("nudge");
                if t != 0 {
                    p.shift(t as Tick * grid, 0);
                } else if let (Some(n), Some(g)) = (&first, self.geo.as_ref().map(|g| g.rows.clone())) {
                    self.shift_rows(&mut p, &s, &g, n.key, 0, rows);
                }
                "Move notes"
            }
            Do::Fine(d) => {
                key = Some("nudge");
                p.shift(d as Tick * 10, 0);
                "Move notes"
            }
            Do::Octave(d) => {
                key = Some("nudge");
                p.shift(0, 12 * d);
                "Move notes"
            }
            Do::Longer(d) => {
                key = Some("longer");
                p.each(|n| n.len = (n.len + d as Tick * grid).max(if d < 0 { n.len.min(grid) } else { 0 }));
                "Change length"
            }
            Do::Louder(d) => {
                key = Some("louder");
                p.louder(d as f32 * 0.05);
                "Change velocity"
            }
            Do::Tool(_) | Do::Once(_) => return,
        };
        let pitch = matches!(what, Do::Nudge(0, _) | Do::Octave(_));
        let key = key.map(|k| crate::desk::id_of(&(k, s.id, &p.pick)));
        self.put(desk, name, key, p);
        if pitch {
            self.hear_picked(desk);
        }
    }

    /// The first picked chord, after its pitch changed.
    fn hear_picked(&mut self, desk: &mut Desk) {
        let Some(s) = Scene::of(&desk.p, self.clip) else { return };
        let p = self.phrase(&s);
        let sounding: Vec<u8> = desk.auditions(s.track.id).collect();
        sounding.into_iter().for_each(|k| desk.let_go(s.track.id, k));
        for i in p.chords(SHORTEST).first().into_iter().flatten().take(6) {
            self.play(desk, &s, &p.notes[*i], 0.25);
        }
    }

    /// Pick the next note in time.
    fn walk(&mut self, desk: &mut Desk, s: &Scene, forward: bool) {
        let order = Phrase::new(s.notes.to_vec(), (0..s.notes.len()).collect()).order();
        let Some(last) = order.len().checked_sub(1) else { return };
        let of = |i: &usize| order.iter().position(|o| o == i);
        let here = self.pick().iter().filter_map(of);
        let at = if forward { here.max().map_or(0, |i| i + 1) } else { here.min().map_or(last, |i| i.wrapping_sub(1)) };
        let at = if at > order.len() { last } else { at % order.len() };
        self.set_pick(Pick::from([order[at]]));
        let n = s.notes[order[at]].clone();
        self.play(desk, s, &n, 0.25);
        self.bring_into_view(&n);
    }

    fn bring_into_view(&mut self, n: &Note) {
        let Some(g) = self.geo.clone() else { return };
        let Some(r) = g.note(n, 0) else { return };
        let which = g.rows.drums() as usize;
        // The place drawn last.
        let Some(look) = self.shown.and_then(|p| self.looks.get_mut(&p)) else { return };
        let (mut x, mut y) = (look.x, look.y[which]);
        if r.x < g.grid.x + 10.0 || r.x > g.grid.right() - 30.0 {
            x.start = n.start as f64 - g.grid.w as f64 * 0.3 / x.scale;
        }
        if r.y < g.grid.y {
            y.scroll(-(g.grid.y - r.y + 2.0 * r.h));
        } else if r.bottom() > g.grid.bottom() {
            y.scroll(r.bottom() - g.grid.bottom() + 2.0 * r.h);
        }
        look.goal = Some((x, y));
    }

    // ---- the menu ---------------------------------------------------------------------------

    pub(super) fn grid_menu(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, geo: &Geo, resp: &Response) {
        if resp.secondary_clicked {
            match geo.hit(s, self.pick(), resp.pointer) {
                Some(h) if !self.pick().contains(&h.note) => self.set_pick(Pick::from([h.note])),
                Some(_) => {}
                None => {
                    self.set_pick(Pick::new());
                    let t = self.floor(desk, s, s.fold(geo.tick(resp.pointer.x)));
                    self.set_cursor(Some(t));
                }
            }
        }
        let some = !self.pick().is_empty();
        let p = self.phrase(s);
        let (muted, slid) = (p.picked().all(|n| n.muted), p.picked().all(|n| n.slide));
        let sung = p.picked().any(|n| !n.lyric.is_empty());
        let (mut chosen, mut like) = (None, None);
        ui.context_menu(resp, |m| {
            let mut row = |m: &mut Menu, what: Do, text: &str, checked: Option<bool>| {
                let entry = TABLE.iter().find(|t| t.0 == what);
                let row = MenuRow {
                    text,
                    shortcut: entry.map_or("", |t| t.2),
                    icon: entry.map(|t| t.3).filter(|_| checked.is_none()),
                    checked,
                    disabled: !self.can(what, desk, s),
                    ..Default::default()
                };
                if m.row(row) {
                    chosen = Some(what);
                }
            };
            if some {
                row(m, Do::Cut, "Cut", None);
                row(m, Do::Copy, "Copy", None);
            }
            row(m, Do::Paste, "Paste", None);
            if some {
                row(m, Do::Duplicate, "Duplicate", None);
                row(m, Do::Delete, "Delete", None);
                m.separator();
                row(m, Do::Split, "Split", None);
                row(m, Do::Join, "Join", None);
                row(m, Do::Mute, "Mute", Some(muted));
                if !geo.rows.drums() {
                    row(m, Do::Slide, "Slide into", Some(slid));
                }
                if sung {
                    m.submenu("Sing it", |m| like = super::words::ways(m, &p));
                }
            }
            m.separator();
            row(m, Do::All, "Select all", None);
            if some {
                row(m, Do::SamePitch, "Select same pitch", None);
            }
            m.separator();
            row(m, Do::Tool(Tool::Quantise), "Quantise", None);
            row(m, Do::Tool(Tool::Humanise), "Humanise", None);
            if !geo.rows.drums() {
                row(m, Do::Tool(Tool::Chords), "Chords", None);
            }
            m.submenu("More tools", |m| {
                for (what, name) in MORE {
                    row(m, *what, name, None);
                }
            });
        });
        if let Some(what) = chosen {
            self.act(ui, desk, what);
        }
        if let Some((sign, on)) = like {
            self.sing_like(desk, p, sign, on);
        }
    }

    // ---- step input ------------------------------------------------------------------------

    /// Notes played now are written at the cursor; it moves on when all keys
    /// are up.
    pub(super) fn step_input(&mut self, desk: &mut Desk, s: &Scene) {
        if !self.prefs.step || desk.is_recording() {
            self.stepping = Stepping::default();
            return;
        }
        for e in desk.heard.clone() {
            match e {
                Event::NoteOn { key, velocity, .. } if velocity > 0.0 => {
                    let Some(s) = Scene::of(&desk.p, s.id) else { return };
                    let (at, step) = self.stepping.at.unwrap_or_else(|| (self.cursor(&s), self.next_gesture()));
                    self.stepping.at = Some((at, step));
                    self.stepping.held.insert(key);
                    let key = (key as i32 - s.clip.transpose as i32).clamp(0, 127) as u8;
                    let mut p = self.phrase(&s);
                    if self.stepping.held.len() == 1 {
                        p.pick.clear();
                    }
                    let chord = p.pick.clone();
                    p.add([Note { start: at, len: desk.grid.step, key, vel: velocity, ..Default::default() }]);
                    p.pick.extend(chord);
                    p.tidy();
                    self.put(desk, "Step input", Some(step), p);
                }
                Event::NoteOn { key, .. } | Event::NoteOff { key } => {
                    self.stepping.held.remove(&key);
                }
                Event::AllNotesOff => self.stepping.held.clear(),
                _ => {}
            }
            if self.stepping.held.is_empty()
                && let Some((at, _)) = self.stepping.at.take()
            {
                desk.seal();
                self.set_cursor(Some(at + desk.grid.step));
                self.set_pick(Pick::new());
            }
        }
    }
}
