//! The tools panel. A tool works at once on what is chosen (or on all) and
//! can be turned while the music plays; it stays one undo step until it is
//! kept or taken back.

use innards_song::{Note, PPQ, Tick, note_name};
use innards_ui::widgets::{Button, Dropdown, ScrollArea, Segmented, Slider, Switch, Unit, ValueRange};
use innards_ui::{Align, Icon, Painter, Rect, Response, Sense, Stroke, Ui, rect, theme, vec2};

use super::scene::{Geo, Scene, position};
use super::{Face, Roll};
use crate::views::arrange::ops;
use crate::desk::Desk;
use crate::notes::{Arp, Feel, Melody, Phrase, Pick, Strum, euclid, harmony};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Quantise,
    Humanise,
    Legato,
    Staccato,
    Ramp,
    Drummer,
    Transpose,
    Strum,
    Arpeggio,
    Chords,
    Rhythm,
    Melody,
}

/// Tools that do one thing, once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Once {
    Reverse,
    Faster,
    Slower,
    Invert,
    Snap,
}

impl Tool {
    fn title(self) -> &'static str {
        match self {
            Tool::Quantise => "Quantise",
            Tool::Humanise => "Humanise",
            Tool::Legato => "Legato",
            Tool::Staccato => "Staccato",
            Tool::Ramp => "Velocity ramp",
            Tool::Drummer => "Drummer",
            Tool::Transpose => "Transpose",
            Tool::Strum => "Strum",
            Tool::Arpeggio => "Arpeggio",
            Tool::Chords => "Chords",
            Tool::Rhythm => "Even rhythm",
            Tool::Melody => "Melody",
        }
    }
    fn help(self) -> &'static str {
        match self {
            Tool::Quantise => "Pull notes to the grid.",
            Tool::Humanise => "Small random differences in time and velocity.",
            Tool::Legato => "Each note lasts until the next.",
            Tool::Staccato => "Shorten every note.",
            Tool::Ramp => "Grow louder or softer.",
            Tool::Drummer => "Swing, accents and ghost notes as a drummer plays them.",
            Tool::Transpose => "Move by steps of the song's scale.",
            Tool::Strum => "Spread chords like on a guitar.",
            Tool::Arpeggio => "Play chords one note after the other.",
            Tool::Chords => "Click in the grid to place a chord, or build a progression.",
            Tool::Rhythm => "Spread hits as evenly as possible.",
            Tool::Melody => "A random tune in the song's key.",
        }
    }
    /// Makes notes instead of changing them.
    fn makes(self) -> bool {
        matches!(self, Tool::Rhythm | Tool::Melody)
    }
}

const GROUPS: [(&str, &[Entry]); 4] = [
    ("Chords", &[Entry::Tool(Tool::Chords), Entry::Tool(Tool::Strum), Entry::Tool(Tool::Arpeggio)]),
    (
        "Time",
        &[
            Entry::Tool(Tool::Quantise),
            Entry::Tool(Tool::Humanise),
            Entry::Tool(Tool::Legato),
            Entry::Tool(Tool::Staccato),
            Entry::Once(Once::Faster, "Double speed"),
            Entry::Once(Once::Slower, "Half speed"),
            Entry::Once(Once::Reverse, "Reverse"),
            Entry::Tool(Tool::Drummer),
        ],
    ),
    (
        "Pitch and velocity",
        &[
            Entry::Tool(Tool::Transpose),
            Entry::Once(Once::Snap, "Snap to key"),
            Entry::Once(Once::Invert, "Upside down"),
            Entry::Tool(Tool::Ramp),
        ],
    ),
    ("Generate", &[Entry::Tool(Tool::Rhythm), Entry::Tool(Tool::Melody)]),
];

#[derive(Clone, Copy)]
enum Entry {
    Tool(Tool),
    Once(Once, &'static str),
}

/// Every knob of every tool, remembered.
#[derive(Clone, Debug, PartialEq)]
struct Set {
    strength: f32,
    swing: f32,
    ends: bool,
    time: f32,
    vel: f32,
    late: f32,
    gap: f32,
    share: f32,
    ramp: [f32; 2],
    feel: Feel,
    steps: f32,
    spread: f32,
    way: usize,
    fade: f32,
    arp: usize,
    rate: usize,
    octaves: f32,
    gate: f32,
    hits: f32,
    cells: f32,
    turn: f32,
    density: f32,
    leaps: f32,
    range: f32,
    seed: u64,
}

impl Default for Set {
    fn default() -> Self {
        Self {
            strength: 1.0,
            swing: 0.5,
            ends: false,
            time: 0.4,
            vel: 0.15,
            late: 0.0,
            gap: 0.0,
            share: 0.5,
            ramp: [0.4, 1.0],
            feel: Feel { swing: 0.56, accents: 0.5, ghosts: 0.5, loose: 0.4, seed: 1 },
            steps: 2.0,
            spread: 0.5,
            way: 0,
            fade: 0.2,
            arp: 0,
            rate: 2,
            octaves: 1.0,
            gate: 0.8,
            hits: 5.0,
            cells: 16.0,
            turn: 0.0,
            density: 0.5,
            leaps: 0.3,
            range: 8.0,
            seed: 1,
        }
    }
}

/// The notes as they were before the open tool touched them.
struct Live {
    before: Phrase,
    key: u64,
    changed: bool,
}

#[derive(Default)]
pub struct Tools {
    open: Option<Tool>,
    live: Option<Live>,
    set: Set,
    stamp: harmony::Stamp,
    /// Length of chords, as an index into [`LENGTHS`].
    chord_len: usize,
    /// Row the rhythm goes to.
    row: Option<u8>,
}

const RATES: [(&str, Tick); 5] =
    [("1/4", PPQ), ("1/8", PPQ / 2), ("1/16", PPQ / 4), ("1/8T", PPQ / 3), ("1/16T", PPQ / 6)];

impl Tools {
    pub fn is_busy(&self) -> bool {
        self.open.is_some()
    }
    /// Another clip.
    pub fn leave(&mut self) {
        self.live = None;
        self.row = None;
        if self.open != Some(Tool::Chords) {
            self.open = None;
        }
    }
    /// The notes or the choice are no longer what the tool began with.
    pub fn note_change(&mut self) {
        self.live = None;
    }
    pub fn finish(&mut self) {
        self.live = None;
    }
    pub fn stamping(&self) -> bool {
        self.open == Some(Tool::Chords)
    }
    pub fn set_row(&mut self, key: u8) {
        if self.live.is_none() {
            self.row = Some(key);
        }
    }

    fn chord_ticks(&self, bar: Tick) -> Tick {
        [bar / 4, bar / 2, bar, 2 * bar][self.chord_len_index()]
    }
    fn chord_len_index(&self) -> usize {
        // 0 is the default, one bar.
        [2, 0, 1, 3][self.chord_len.min(3)]
    }

    /// The chord on `key` at `start`.
    pub fn stamp(&self, s: &Scene, key: u8, start: Tick) -> Vec<Note> {
        // What is heard is in the song's key, not what is written.
        let lift = s.clip.transpose as i32;
        let keys = self.stamp.keys(s.key, s.sounding(key));
        self.chord(s, keys.into_iter().filter_map(|k| u8::try_from(k as i32 - lift).ok()), start)
    }
    fn chord(&self, s: &Scene, keys: impl Iterator<Item = u8>, start: Tick) -> Vec<Note> {
        let len = self.chord_ticks(s.bar);
        keys.map(|key| Note { start, len, key, vel: 0.75, ..Default::default() }).collect()
    }

    /// Where the notes were before, as outlines.
    pub fn draw_before(&self, p: &mut Painter, s: &Scene, geo: &Geo) {
        let Some(l) = self.live.as_ref().filter(|l| l.changed) else { return };
        for n in l.before.picked() {
            if s.notes.iter().any(|m| m.key == n.key && m.start == n.start && m.len == n.len) {
                continue;
            }
            if let Some(r) = geo.note(n, 0).filter(|r| r.intersects(geo.grid)) {
                p.stroke(r, 3.0, 1.0, theme::BONE.alpha(0.28));
            }
        }
    }

    fn apply(&self, tool: Tool, before: &Phrase, s: &Scene, step: Tick) -> Phrase {
        let mut p = before.clone();
        let o = &self.set;
        let sixteenth = (PPQ / 4) as f32;
        let ticks = |x: f32| (x * sixteenth) as Tick;
        match tool {
            Tool::Quantise => p.quantise(step, o.strength, o.swing, o.ends, -s.base()),
            Tool::Humanise => p.humanise(ticks(o.time * 0.5), o.vel, ticks(o.late * 0.5), o.seed),
            Tool::Legato => p.legato(ticks(o.gap)),
            Tool::Staccato => p.staccato(o.share),
            Tool::Ramp => p.ramp(o.ramp[0], o.ramp[1]),
            Tool::Drummer => {
                let f = Feel { seed: o.seed, ..o.feel };
                p.feel(&f, -s.base(), s.period().unwrap_or(s.window().1));
            }
            Tool::Transpose => p.transpose_in(s.key, o.steps as i32),
            Tool::Strum => p.strum(ticks(o.spread), [Strum::Up, Strum::Down, Strum::Both][o.way.min(2)], o.fade),
            Tool::Arpeggio => {
                let how = [Arp::Up, Arp::Down, Arp::UpDown, Arp::Inward, Arp::Random][o.arp.min(4)];
                p.arpeggiate(how, RATES[o.rate.min(4)].1, o.octaves as usize, o.gate, o.seed);
            }
            Tool::Rhythm => {
                let (a, b) = s.focus();
                let Some(key) = self.row else { return p };
                let hits = euclid(o.hits as usize, o.cells as usize, o.turn as usize);
                p.pick = Pick::new();
                p.retain(|_, n| n.key != key || n.start < a || n.start >= b);
                let starts = (0..).map(|i| (i, a + i as Tick * step)).take_while(|(_, t)| *t < b);
                let new = starts.filter(|(i, _)| hits[i % hits.len()]).map(|(i, start)| {
                    let vel = if i % hits.len() == 0 { 0.95 } else { 0.72 };
                    Note { start, len: step, key, vel, ..Default::default() }
                });
                p.add(new.collect::<Vec<_>>());
            }
            Tool::Melody => {
                let (a, b) = p.span().unwrap_or(s.focus());
                let middle = p.keys().map_or(67, |(lo, hi)| ((lo as u32 + hi as u32) / 2) as u8);
                p.delete();
                let m = Melody { seed: o.seed, density: o.density, leaps: o.leaps, range: o.range as i32, middle };
                p.add(m.write(s.key, step, s.bar, a, b));
            }
            Tool::Chords => {}
        }
        if tool != Tool::Legato {
            p.tidy();
        }
        p
    }
}

impl Roll {
    pub(super) fn toggle_tools(&mut self, desk: &mut Desk) {
        self.prefs.tools = !self.prefs.tools;
        if !self.prefs.tools {
            self.keep_tool(desk);
        }
    }

    /// Open a tool and let it work at once.
    pub(super) fn open_tool(&mut self, desk: &mut Desk, tool: Tool) {
        self.prefs.tools = true;
        self.keep_tool(desk);
        self.tools.open = Some(tool);
        self.run_tool(desk);
    }

    /// Compute the open tool's result from the notes as they were.
    fn run_tool(&mut self, desk: &mut Desk) {
        let (Some(tool), Some(s)) = (self.tools.open, Scene::of(&desk.p, self.clip)) else { return };
        if tool == Tool::Chords {
            return;
        }
        if self.tools.live.is_none() {
            let p = self.phrase(&s);
            let before = if tool.makes() { p } else { p.or_all() };
            if before.pick.is_empty() && !tool.makes() {
                return;
            }
            if tool == Tool::Rhythm && self.tools.row.is_none() {
                let first = before.picked().next().map(|n| n.key);
                let low = harmony::nearest_tone(s.key, 60, 0);
                let kit = self.sounds.get(&s.id).map(|d| d.rows()).filter(|_| self.is_drums(&s));
                self.tools.row = first.or(kit.and_then(|r| r.first().map(|r| r.key))).or(Some(low));
            }
            let key = self.next_gesture();
            self.tools.live = Some(Live { before, key, changed: false });
        }
        let Some(mut live) = self.tools.live.take() else { return };
        let p = self.tools.apply(tool, &live.before, &s, desk.grid.step);
        live.changed |= self.put(desk, tool.title(), Some(live.key), p);
        self.tools.live = Some(live);
    }

    fn is_drums(&self, s: &Scene) -> bool {
        self.geo.as_ref().is_some_and(|g| g.rows.drums()) && self.clip == s.id
    }

    /// Leave the result as it is.
    pub(super) fn keep_tool(&mut self, desk: &mut Desk) {
        if self.tools.live.take().is_some() {
            desk.seal();
        }
        self.tools.open = None;
    }

    /// As if the tool had not been opened.
    pub(super) fn revert_tool(&mut self, desk: &mut Desk) {
        if let Some(l) = self.tools.live.take().filter(|l| l.changed) {
            let name = self.tools.open.map_or("", Tool::title);
            if desk.can_undo() == Some(name) {
                desk.abort();
            }
            if let Some(p) = self.picks.get_mut(&self.clip)
                && let Some(n) = desk.p.clip(self.clip).and_then(|c| c.1.notes())
                && **n == l.before.notes
            {
                p.notes = n.clone();
                p.pick = l.before.pick;
            }
        }
        self.tools.open = None;
    }

    pub(super) fn once(&mut self, desk: &mut Desk, what: Once) {
        self.keep_tool(desk);
        let Some(s) = Scene::of(&desk.p, self.clip) else { return };
        let mut p = self.phrase(&s);
        if p.pick.is_empty() {
            // What a cut has hidden is not meant.
            p.pick = (0..s.notes.len()).filter(|i| s.is_heard(&s.notes[*i])).collect();
        }
        let name = match what {
            Once::Reverse => {
                p.reverse();
                "Reverse"
            }
            Once::Faster => {
                p.stretch(0.5);
                "Double speed"
            }
            Once::Slower => {
                p.stretch(2.0);
                "Half speed"
            }
            Once::Invert => {
                p.invert(Some(s.key).filter(|k| harmony::has_scale(*k)));
                "Upside down"
            }
            Once::Snap => {
                p.snap_to_scale(s.key);
                "Snap to key"
            }
        };
        p.tidy();
        match what {
            Once::Slower => self.put_growing(desk, &s, name, p),
            _ => _ = self.put(desk, name, None, p),
        }
    }

    /// Put notes that may reach beyond the end; the clip grows by whole bars.
    pub(super) fn put_growing(&mut self, desk: &mut Desk, s: &Scene, name: &str, p: Phrase) {
        // Chords last as long as they are; a tail over the end is no reason
        // to grow for single notes.
        let whole = |n: &Note| if n.len >= s.bar / 4 { n.end() } else { n.start + 1 };
        let last = p.picked().map(whole).max().unwrap_or(0);
        let need = (last + s.bar - 1).div_euclid(s.bar) * s.bar;
        let longer = last > s.clip.offset + s.clip.len;
        let changed = self.put_with(desk, name, None, p, |c| {
            if c.loop_len.is_some_and(|l| last > l) {
                c.loop_len = Some(need);
            }
            if longer {
                c.len = need - c.offset;
            }
        });
        if longer && changed {
            desk.extend(|p| ops::settle(p, s.id));
        }
    }

    // ---- chords ---------------------------------------------------------------------------

    /// Place the chord on `key` at `start`, and play it.
    pub(super) fn stamp_chord(&mut self, desk: &mut Desk, s: &Scene, key: u8, start: Tick) {
        // Whole chords sit on beats, whatever the grid.
        let beat = (s.bar / 4).max(1);
        let start = if self.tools.chord_ticks(s.bar) >= beat { start.div_euclid(beat) * beat } else { start };
        let notes = self.tools.stamp(s, key, s.fold(start));
        self.place_chord(desk, s, notes);
    }

    fn place_chord(&mut self, desk: &mut Desk, s: &Scene, notes: Vec<Note>) {
        let Some(first) = notes.first() else { return };
        let end = first.end();
        for n in &notes {
            self.play(desk, s, n, 0.7);
        }
        let mut p = self.phrase(s);
        p.add(notes);
        p.tidy();
        self.put_growing(desk, s, "Place chord", p);
        self.set_cursor(Some(end));
    }

    /// Keys of the last chord before the cursor, as they sound.
    fn chord_before(&self, s: &Scene, at: Tick) -> Vec<u8> {
        let last = s.notes.iter().filter(|n| n.start < at && !n.muted).map(|n| n.start).max();
        let Some(last) = last else { return Vec::new() };
        let on = |n: &&Note| n.start <= last && n.end() > last;
        let mut keys: Vec<u8> = s.notes.iter().filter(on).map(|n| s.sounding(n.key)).collect();
        keys.sort_unstable();
        keys
    }

    // ---- the panel ----------------------------------------------------------------------------

    pub(super) fn panel(&mut self, ui: &mut Ui, desk: &mut Desk, _geo: &Geo, r: Rect, face: Face, small: bool) {
        ui.p.fill(r, 0.0, theme::PLATE.alpha(0.72));
        let hair = ui.p.hair();
        ui.p.vline(r.x, r.y, r.bottom(), hair, theme::EDGE);
        let Some(s) = Scene::of(&desk.p, self.clip) else { return };
        let open = self.tools.open;
        let inner = r.inset_xy(1.0, 0.0);
        ScrollArea::new(("tools", small, open.is_some())).show(ui, inner, |ui, c| {
            let top = c.y;
            let mut at = rect(c.x + 12.0, c.y + 10.0, c.w - 24.0, 4000.0);
            // Without much height the open tool takes the place of the list.
            if !small || open.is_none() {
                self.list(ui, desk, &s, &mut at, face);
            }
            if let Some(tool) = open {
                self.card(ui, desk, &s, &mut at, tool);
            }
            vec2(c.w, at.y - top + 8.0)
        });
    }

    fn list(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, at: &mut Rect, face: Face) {
        let n = self.pick().len();
        let head = at.take_top(18.0);
        ui.p.text_in(head, Align::Left, "Tools", &theme::strong());
        let on = match n {
            0 if s.notes.is_empty() => "no notes yet".into(),
            0 => "on all notes".into(),
            1 => "on 1 note".into(),
            n => format!("on {n} notes"),
        };
        ui.p.text_in(head, Align::Right, &on, &theme::small());
        at.take_top(6.0);
        for (group, entries) in GROUPS {
            let entries: Vec<Entry> = entries.iter().copied().filter(|e| useful(*e, s, face)).collect();
            if entries.is_empty() {
                continue;
            }
            let h = at.take_top(18.0);
            ui.p.text_in(h, Align::Left, group, &theme::small().size(10.5).color(theme::BONE_DIM.alpha(0.8)));
            let rows = entries.len().div_ceil(2);
            let area = at.take_top(rows as f32 * 27.0);
            for (i, e) in entries.iter().enumerate() {
                let cell = area.grid(2, rows, 3.0, i);
                match *e {
                    Entry::Tool(t) => {
                        let on = self.tools.open == Some(t);
                        let key = match t {
                            Tool::Quantise => "q",
                            Tool::Humanise => "h",
                            Tool::Chords => "c",
                            _ => "",
                        };
                        let b = Button::new(t.title()).id(("tool", t.title())).align(Align::Left);
                        let b = if on { b.on(true).hue(s.hue) } else { b };
                        if b.tip_key(t.title(), t.help(), key).show(ui, cell).clicked {
                            if on { self.keep_tool(desk) } else { self.open_tool(desk, t) }
                        }
                    }
                    Entry::Once(o, name) => {
                        let b = Button::new(name).id(("once", name)).align(Align::Left);
                        if b.enabled(!s.notes.is_empty()).show(ui, cell).clicked {
                            self.once(desk, o);
                        }
                    }
                }
            }
            at.take_top(6.0);
        }
    }

    fn card(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, at: &mut Rect, tool: Tool) {
        let head = at.take_top(24.0);
        let line = rect(head.x - 12.0, head.y - 2.0, head.w + 24.0, 0.0);
        let hair = ui.p.hair();
        ui.p.hline(line.x, line.right(), line.y, hair, theme::EDGE);
        ui.p.text_in(head, Align::Left, tool.title(), &theme::strong().color(s.hue.base));
        let close = rect(head.right() - 20.0, head.y + 2.0, 20.0, 20.0);
        let random = matches!(tool, Tool::Humanise | Tool::Drummer | Tool::Melody)
            || (tool == Tool::Arpeggio && self.tools.set.arp == 4);
        let was = self.tools.set.clone();
        let row = self.tools.row;
        if Button::icon(Icon::Close).id("close tool").tip_key("Close", "Leave the notes as they are now.", "").show(ui, close).clicked {
            return self.keep_tool(desk);
        }
        if random {
            let dice = close.translate(vec2(-24.0, 0.0));
            if Button::icon(Icon::Dice).id("dice").tip("Again", "Another random result.").show(ui, dice).clicked {
                self.tools.set.seed = self.tools.set.seed.wrapping_add(1);
            }
        }
        let text = theme::small();
        let help = at.take_top(ui.p.paragraph_height(at.w, tool.help(), &text) + 6.0);
        ui.p.paragraph(help, Align::Left, tool.help(), &text);
        if tool == Tool::Chords {
            return self.chord_card(ui, desk, s, at);
        }
        self.knobs(ui, desk, s, at, tool);
        let forced = self.tools.live.is_some() && self.live_step != desk.grid.step;
        self.live_step = desk.grid.step;
        if was != self.tools.set || row != self.tools.row || forced {
            self.run_tool(desk);
        }
        at.take_top(6.0);
        let foot = at.take_top(26.0);
        let (a, b) = foot.split_x(0.5, 6.0);
        if self.tools.live.is_some() {
            if Button::new("Keep").primary().tip("Keep", "The result is one undo step.").show(ui, a).clicked {
                self.keep_tool(desk);
            }
            if Button::new("Revert").framed().tip_key("Revert", "Back to the notes as they were.", "escape").show(ui, b).clicked {
                self.revert_tool(desk);
            }
        } else if Button::new("Apply").primary().enabled(tool.makes() || !s.notes.is_empty()).show(ui, a).clicked {
            self.run_tool(desk);
        }
    }

    fn knobs(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, at: &mut Rect, tool: Tool) {
        let hue = s.hue;
        let mut slide = |ui: &mut Ui, label: &str, range: ValueRange, unit: Unit, default: f32, v: &mut f32| -> Response {
            let r = at.take_top(30.0);
            at.take_top(4.0);
            Slider::new(label).id((tool.title(), label)).range(range).unit(unit).default(default).hue(hue).show(ui, r, v)
        };
        let o = &mut self.tools.set;
        let unit = ValueRange::UNIT;
        let whole = |a: f32, b: f32| ValueRange::stepped(a, b, 1.0);
        match tool {
            Tool::Quantise => {
                slide(ui, "Strength", unit, Unit::Percent, 1.0, &mut o.strength);
                slide(ui, "Swing", ValueRange::linear(0.5, 0.75), Unit::Percent, 0.5, &mut o.swing);
                let r = at.take_top(24.0);
                Switch::new("Ends too").hue(hue).tip("Note ends land on the grid as well.").show(ui, r, &mut o.ends);
                at.take_top(4.0);
                let st = theme::small();
                let grid = super::scene::length(desk.grid.step);
                ui.p.text_in(at.take_top(16.0), Align::Left, &format!("Grid {grid}, set in the toolbar"), &st);
            }
            Tool::Humanise => {
                slide(ui, "Time", unit, Unit::Percent, 0.4, &mut o.time);
                slide(ui, "Velocity", ValueRange::linear(0.0, 0.5), Unit::Percent, 0.15, &mut o.vel);
                slide(ui, "Ahead or behind", ValueRange::BIPOLAR, Unit::Percent, 0.0, &mut o.late);
            }
            Tool::Legato => {
                slide(ui, "Gap", ValueRange::linear(-0.5, 0.5), Unit::Percent, 0.0, &mut o.gap);
                let st = theme::small();
                ui.p.text_in(at.take_top(16.0), Align::Left, "Below zero the notes overlap.", &st);
            }
            Tool::Staccato => {
                slide(ui, "Length", ValueRange::linear(0.05, 1.0), Unit::Percent, 0.5, &mut o.share);
            }
            Tool::Ramp => {
                slide(ui, "From", ValueRange::linear(0.01, 1.0), Unit::Percent, 0.4, &mut o.ramp[0]);
                slide(ui, "To", ValueRange::linear(0.01, 1.0), Unit::Percent, 1.0, &mut o.ramp[1]);
            }
            Tool::Drummer => {
                slide(ui, "Swing", ValueRange::linear(0.5, 0.75), Unit::Percent, 0.56, &mut o.feel.swing);
                slide(ui, "Accents", unit, Unit::Percent, 0.5, &mut o.feel.accents);
                slide(ui, "Ghost notes", unit, Unit::Percent, 0.5, &mut o.feel.ghosts);
                slide(ui, "Looseness", unit, Unit::Percent, 0.4, &mut o.feel.loose);
            }
            Tool::Transpose => {
                slide(ui, "Scale steps", whole(-14.0, 14.0), Unit::Count(""), 0.0, &mut o.steps);
            }
            Tool::Strum => {
                slide(ui, "Spread", ValueRange::linear(0.0, 2.0), Unit::Percent, 0.5, &mut o.spread);
                slide(ui, "Fade", ValueRange::linear(0.0, 0.8), Unit::Percent, 0.2, &mut o.fade);
                Segmented::new("strum").hue(hue).show(ui, at.take_top(24.0), &mut o.way, &["Up", "Down", "Both"]);
                at.take_top(4.0);
            }
            Tool::Arpeggio => {
                let kinds = ["Up", "Down", "Both", "In", "Any"];
                Segmented::new("arp").hue(hue).show(ui, at.take_top(24.0), &mut o.arp, &kinds);
                at.take_top(6.0);
                Segmented::new("rate").hue(hue).show(ui, at.take_top(24.0), &mut o.rate, &RATES.map(|r| r.0));
                at.take_top(6.0);
                let mut slide = |ui: &mut Ui, label: &str, range: ValueRange, unit: Unit, default: f32, v: &mut f32| {
                    let r = at.take_top(30.0);
                    at.take_top(4.0);
                    Slider::new(label).range(range).unit(unit).default(default).hue(hue).show(ui, r, v);
                };
                slide(ui, "Octaves", whole(1.0, 4.0), Unit::Count(""), 1.0, &mut o.octaves);
                slide(ui, "Length", ValueRange::linear(0.1, 1.0), Unit::Percent, 0.8, &mut o.gate);
            }
            Tool::Rhythm => {
                let ring = at.take_top(96.0);
                let hits = euclid(o.hits as usize, o.cells as usize, o.turn as usize);
                wheel(ui, ring, &hits, hue);
                let name = self.tools.row.map_or(String::new(), |k| {
                    self.geo.as_ref().map_or_else(|| note_name(k), |g| g.rows.name(k))
                });
                let line = at.take_top(24.0);
                ui.p.text_in(line, Align::Left, "Row", &theme::small());
                ui.p.text_in(line.inset_xy(26.0, 0.0), Align::Right, &name, &theme::body().size(12.5));
                let up = Button::icon(Icon::ChevronUp).id("row up").show(ui, rect(line.right() - 22.0, line.y, 11.0, 24.0));
                let down = Button::icon(Icon::ChevronDown).id("row down");
                let down = down.show(ui, rect(line.right() - 11.0, line.y, 11.0, 24.0));
                if let (Some(k), Some(g)) = (self.tools.row, self.geo.as_ref())
                    && (up.clicked || down.clicked)
                    && let Some(row) = g.rows.row(k)
                {
                    self.tools.row = g.rows.key(row + if up.clicked { 1 } else { -1 }).or(Some(k));
                }
                let o = &mut self.tools.set;
                let mut slide = |ui: &mut Ui, label: &str, range: ValueRange, default: f32, v: &mut f32| {
                    let r = at.take_top(30.0);
                    at.take_top(4.0);
                    Slider::new(label).range(range).unit(Unit::Count("")).default(default).hue(hue).show(ui, r, v);
                };
                slide(ui, "Hits", whole(0.0, o.cells), 5.0, &mut o.hits);
                slide(ui, "Steps", whole(2.0, 32.0), 16.0, &mut o.cells);
                slide(ui, "Rotate", whole(0.0, o.cells - 1.0), 0.0, &mut o.turn);
                o.hits = o.hits.min(o.cells);
                o.turn = o.turn.min(o.cells - 1.0);
            }
            Tool::Melody => {
                slide(ui, "Density", unit, Unit::Percent, 0.5, &mut o.density);
                slide(ui, "Leaps", unit, Unit::Percent, 0.3, &mut o.leaps);
                slide(ui, "Range", whole(3.0, 16.0), Unit::Count(" steps"), 8.0, &mut o.range);
                let seed = at.take_top(16.0);
                let st = theme::small();
                ui.p.text_in(seed, Align::Left, "Seed", &st);
                ui.p.text_in(seed, Align::Right, &o.seed.to_string(), &theme::number());
            }
            Tool::Chords => {}
        }
    }

    fn chord_card(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, at: &mut Rect) {
        let hue = s.hue;
        let kinds: Vec<&str> = harmony::CHORDS.iter().map(|c| c.0).collect();
        let stamp = &mut self.tools.stamp;
        Dropdown::new("Chord").hue(hue).show(ui, at.take_top(26.0), &mut stamp.kind, &kinds);
        at.take_top(6.0);
        if stamp.kind == 0 {
            let mut size = stamp.size.clamp(3, 5) - 3;
            Segmented::new("size").hue(hue).show(ui, at.take_top(24.0), &mut size, &["Triad", "Seventh", "Ninth"]);
            stamp.size = size + 3;
            at.take_top(6.0);
        }
        let line = at.take_top(24.0);
        let (a, b) = line.split_x(0.62, 8.0);
        Segmented::new("inversion").hue(hue).show(ui, a, &mut stamp.inversion, &["Root", "1st", "2nd"]);
        Switch::new("Open").hue(hue).tip("Every second tone an octave higher.").show(ui, b, &mut stamp.open);
        at.take_top(6.0);
        let mut len = self.tools.chord_len_index();
        let lengths = ["1/4 bar", "1/2 bar", "1 bar", "2 bars"];
        Segmented::new("length").hue(hue).show(ui, at.take_top(24.0), &mut len, &lengths);
        self.tools.chord_len = [1, 2, 0, 3][len];
        at.take_top(10.0);

        // Chords of the key by degree, at the cursor.
        let cursor = self.cursor(s);
        let line = at.take_top(16.0);
        ui.p.text_in(line, Align::Left, "Add at", &theme::small());
        let place = position(cursor + s.base(), s.bar, s.beat);
        ui.p.text_in(line, Align::Right, &place, &theme::number());
        at.take_top(3.0);
        let tones = harmony::tones(s.key).len();
        if harmony::has_scale(s.key) && tones <= 8 {
            let line = at.take_top(28.0);
            for i in 0..tones {
                let root = harmony::nearest_tone(s.key, 53, i);
                let keys = harmony::Stamp { inversion: 0, open: false, ..self.tools.stamp }.keys(s.key, root);
                let name = harmony::name(&keys, s.key).unwrap_or_else(|| s.key.note_name(root));
                let minor = keys.len() > 1 && keys[1] - keys[0] == 3;
                let degree = roman(i, minor);
                let b = Button::new(&degree).id(("degree", i)).framed().hue(hue).tip(&name, "Add this chord at the cursor.");
                if b.show(ui, line.col(i, tones, 3.0)).clicked {
                    let root = (root as i32 - s.clip.transpose as i32).clamp(0, 127) as u8;
                    let notes = self.tools.stamp(s, root, cursor);
                    self.place_chord(desk, s, notes);
                }
            }
            at.take_top(8.0);
        }
        let last = self.chord_before(s, cursor);
        let after = if last.is_empty() { None } else { harmony::name(&last, s.key) };
        let title = after.map_or("How to begin".to_string(), |n| format!("After {n}"));
        ui.p.text_in(at.take_top(16.0), Align::Left, &title, &theme::small());
        at.take_top(2.0);
        for (i, n) in harmony::suggest(s.key, &last).into_iter().take(5).enumerate() {
            let r = at.take_top(26.0);
            let resp = ui.interact(ui.id(("next", i)), r, Sense::CLICK);
            ui.name(&format!("next {i}"), r);
            let over = ui.hover_mix(&resp, theme::BONE.alpha(0.0), theme::BONE.alpha(0.07));
            ui.p.fill(r.inset_xy(-4.0, 1.0), 3.0, over);
            let mut c = r;
            ui.p.text_in(c.take_left(58.0), Align::Left, &n.name, &theme::strong().color(hue.base));
            ui.p.text_in(c.take_left(40.0), Align::Left, &n.roman, &theme::number().color(theme::BONE_DIM));
            ui.p.text_in(c, Align::Right, n.feel, &theme::small());
            if resp.hovered {
                ui.set_cursor(innards_ui::Cursor::Pointer);
            }
            ui.tooltip(&resp, || innards_ui::Tip::new(n.name.as_str()).text("Click to add and play, ⌥-click only to hear it."));
            if resp.clicked {
                let lift = s.clip.transpose as i32;
                let keys = n.keys.iter().filter_map(|k| u8::try_from(*k as i32 - lift).ok());
                let notes = self.tools.chord(s, keys, cursor);
                if ui.mods().alt {
                    notes.iter().for_each(|n| self.play(desk, s, n, 0.7));
                } else {
                    self.place_chord(desk, s, notes);
                }
            }
        }
    }
}

/// Only what makes sense for this clip.
fn useful(e: Entry, s: &Scene, face: Face) -> bool {
    let drums = face == Face::Drums;
    let scale = harmony::has_scale(s.key);
    match e {
        Entry::Tool(Tool::Drummer) => drums,
        Entry::Tool(Tool::Chords | Tool::Strum | Tool::Arpeggio | Tool::Legato) => !drums,
        Entry::Tool(Tool::Transpose | Tool::Melody) | Entry::Once(Once::Snap, _) => !drums && scale,
        Entry::Once(Once::Invert, _) => !drums,
        _ => true,
    }
}

fn roman(i: usize, minor: bool) -> String {
    let r = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII"][i.min(7)];
    if minor { r.to_lowercase() } else { r.into() }
}

/// The steps in a circle, as evenly as they are.
fn wheel(ui: &mut Ui, r: Rect, hits: &[bool], hue: theme::Hue) {
    let c = r.center();
    let radius = r.h * 0.5 - 10.0;
    let p = &mut ui.p;
    p.ring(c, radius, 1.0, theme::EDGE);
    let n = hits.len();
    let point = |i: usize| c + innards_ui::Vec2::polar(std::f32::consts::TAU * (i as f32 / n as f32 - 0.25), radius);
    let on: Vec<_> = (0..n).filter(|i| hits[*i]).map(point).collect();
    if on.len() > 1 {
        p.closed_polyline(&on, Stroke::new(1.0, hue.base.alpha(0.45)));
    }
    for (i, hit) in hits.iter().enumerate() {
        if *hit {
            p.with_glow(0.8, |p| p.circle(point(i), if i == 0 { 4.5 } else { 3.6 }, hue.base));
        } else {
            p.circle(point(i), 1.8, theme::BONE_FAINT);
        }
    }
    let text = format!("{} in {n}", on.len());
    p.text_in(r, Align::Center, &text, &theme::number());
}
