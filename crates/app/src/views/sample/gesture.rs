//! Hands on the waveform, the marks above it, and the map.

use innards_song::AudioClip;
use innards_ui::{Cursor, Icon, Id, Rect, Response, Sense, Tip, Ui, Vec2, vec2};

use super::ops::{Op, Range, quiet_spot};
use super::subject::{Subject, Window, set_window};
use super::{Geo, Marks, SampleView, clock};
use crate::views::arrange::ops;
use crate::desk::{Desk, id_of};
use crate::sung::Wanted;

/// What a drag moves.
#[derive(Clone, Debug)]
pub enum Kind {
    /// Sweeps a selection; the end that stays.
    Pick { fixed: usize },
    Slice(usize),
    Loop(Edge),
    /// The clip's window on the sample.
    Clip(Edge, Box<Window>),
    Fade { out: bool, was: Box<AudioClip> },
}

impl Kind {
    /// Changes the song while it goes on, rather than at the end.
    pub fn changes_song(&self) -> bool {
        matches!(self, Kind::Clip(..) | Kind::Fade { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
    /// Both together.
    All,
}

pub struct Hold {
    pub kind: Kind,
    pub moved: bool,
    /// Position under the pointer when it began.
    from: f64,
}

/// What lies under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zone {
    Wave,
    PickEdge { fixed: usize },
    /// The flag of a slice.
    Flag(usize),
    /// Between two flags.
    Slice(usize),
    /// The strip where there are no slices.
    Bare,
    Loop(Edge),
    Clip(Edge),
    Fade { out: bool },
}

/// How near counts as on it.
const REACH: f32 = 5.0;
/// Clips may show this much silence before their sound.
const FADE_Y: f32 = 9.0;

pub fn fade_handles(s: &Subject, geo: &Geo) -> Option<[Vec2; 2]> {
    let w = s.clip.as_ref()?;
    let len = |seconds: f32| seconds as f64 * w.audio.rate * s.rate();
    let y = geo.wave.y + FADE_Y;
    let end = w.from.max(w.to);
    let mid = (w.from + w.to) / 2.0;
    let (i, o) = ((w.from + len(w.audio.fade_in)).min(mid), (end - len(w.audio.fade_out)).max(mid));
    Some([vec2(geo.px(i).max(geo.px(w.from) + 4.0), y), vec2(geo.px(o).min(geo.px(end) - 4.0), y)])
}

impl SampleView {
    pub(super) fn hands(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, geo: &Geo) {
        let (ruler, map, small) = (geo.ruler, geo.map, geo.small);
        if !map.is_empty() {
            self.map(ui, s, geo, map, small);
        }
        let area = Rect::from_points(vec2(geo.wave.x, ruler.y), vec2(geo.wave.right(), geo.wave.bottom()));
        let id = ui.id("wave");
        // Handles follow a finger at once; elsewhere it scrolls.
        let handle = |z| !matches!(z, Zone::Bare | Zone::Slice(_) | Zone::Clip(Edge::All) | Zone::Loop(Edge::All) | Zone::Wave);
        let grip = ui.is_touch() && ui.pointer().is_some_and(|p| handle(self.zone(s, geo, p)));
        let resp = ui.interact(id, area, Sense::CLICK | if grip { Sense::GRIP } else { Sense::DRAG } | Sense::SCROLL);
        ui.name("wave", geo.wave);
        ui.name("slices", geo.slices());
        ui.name(if s.clip.is_some() { "clip bar" } else { "loop bar" }, geo.bar());
        self.pan(ui, id, &resp, s, geo, small);

        let origin = if resp.drag_started { resp.drag_origin() } else { resp.pointer };
        let zone = self.zone(s, geo, origin);
        if resp.hovered && self.hold.is_none() {
            self.point(ui, s, &resp, zone);
        }
        if resp.double_clicked {
            self.double(ui, desk, s, geo, zone, origin);
        } else if resp.clicked {
            self.click(ui, desk, s, geo, zone, origin);
        }
        if resp.drag_started {
            self.grab(s, geo, zone, origin);
        }
        if resp.dragging && self.hold.is_some() {
            self.drag(ui, desk, s, geo, resp.pointer);
            self.scroll_along(ui, s, geo, resp.pointer, small);
        }
        if resp.drag_stopped
            && let Some(h) = self.hold.take()
        {
            self.drop(desk, s, h);
        }
        self.menu(ui, desk, s, geo, &resp, small);
    }

    fn zone(&self, s: &Subject, geo: &Geo, p: Vec2) -> Zone {
        let reach = REACH + geo.slack;
        let near = |u: f64| (geo.px(u) - p.x).abs() < reach;
        let marks = self.marks(s);
        if geo.slices().contains(p) {
            let flag = |i: &usize| {
                let x = geo.px(s.flip(marks.slices[*i] as f64));
                (-reach..12.0 + geo.slack).contains(&(p.x - x))
            };
            return match (0..marks.slices.len()).rev().find(flag) {
                Some(i) => Zone::Flag(i),
                None => {
                    let at = s.frame(geo.at(p.x));
                    Self::slice_at(&marks, s.len(), at).map_or(Zone::Bare, |(i, _)| Zone::Slice(i))
                }
            };
        }
        let bar = geo.bar().contains(p);
        if let Some(w) = &s.clip {
            let handles = fade_handles(s, geo).unwrap_or_default();
            if let Some(i) = handles.iter().position(|h| h.distance(p) < 8.0 + geo.slack) {
                return Zone::Fade { out: i == 1 };
            }
            let whole = bar || p.y > geo.wave.y;
            if whole && near(w.from) {
                return Zone::Clip(Edge::Start);
            }
            if whole && near(w.to) {
                return Zone::Clip(Edge::End);
            }
            if bar && (w.from..w.to).contains(&geo.at(p.x)) {
                return Zone::Clip(Edge::All);
            }
        } else if let Some((a, b)) = marks.looped.filter(|_| bar) {
            let (a, b) = (a as f64, b as f64);
            if near(a) {
                return Zone::Loop(Edge::Start);
            }
            if near(b) {
                return Zone::Loop(Edge::End);
            }
            if (a..b).contains(&geo.at(p.x)) {
                return Zone::Loop(Edge::All);
            }
        }
        if let Some((a, b)) = self.pick.filter(|_| p.y > geo.wave.y) {
            if near(s.flip(a as f64)) {
                return Zone::PickEdge { fixed: b };
            }
            if near(s.flip(b as f64)) {
                return Zone::PickEdge { fixed: a };
            }
        }
        if bar { Zone::Bare } else { Zone::Wave }
    }

    /// Cursor and words for what is under the pointer.
    fn point(&self, ui: &mut Ui, s: &Subject, resp: &Response, zone: Zone) {
        ui.set_cursor(match zone {
            Zone::Wave | Zone::Bare => Cursor::Default,
            Zone::PickEdge { .. } | Zone::Clip(Edge::Start | Edge::End) | Zone::Loop(Edge::Start | Edge::End) => Cursor::ResizeX,
            Zone::Flag(_) | Zone::Fade { .. } => Cursor::ResizeX,
            Zone::Slice(_) => Cursor::Pointer,
            Zone::Clip(Edge::All) | Zone::Loop(Edge::All) => Cursor::Grab,
        });
        let marks = self.marks(s);
        let time = |f: usize| format!("{} s", clock(f as f64 / s.rate(), 0.001));
        let tip = match zone {
            Zone::Wave | Zone::PickEdge { .. } => return,
            Zone::Bare if s.clip.is_some() => Tip::new("Slices").text("Double-click to mark a slice."),
            Zone::Bare => Tip::new("Slices and loop").text("Double-click to mark a slice here. Drag along the lower half to set a loop."),
            Zone::Flag(i) => Tip::new(format!("Slice {}", i + 1))
                .value(time(marks.slices[i]))
                .text("Click to hear it, drag to move it, double-click to remove it."),
            Zone::Slice(i) => Tip::new(format!("Slice {}", i + 1)).text("Click to hear it. Double-click to split it here. Arrow keys go from one to the next."),
            Zone::Loop(e) => {
                let (a, b) = marks.looped.unwrap_or_default();
                let tip = Tip::new("Loop").value(time(b - a));
                match e {
                    Edge::All => tip.text("Drag to move it, click to hear it."),
                    _ => tip.text("Drag to change it. Lands where the sound crosses zero; hold ⌘ to place it freely."),
                }
            }
            Zone::Clip(Edge::All) => Tip::new("Part the clip plays").text("Drag to slide the clip over the recording, without moving it in the song."),
            Zone::Clip(Edge::Start) => Tip::new("First sound of the clip").text("Drag to begin earlier or later in the recording."),
            Zone::Clip(Edge::End) => Tip::new("Last sound of the clip").text("Drag to make the clip longer or shorter."),
            Zone::Fade { out } => {
                let a = s.clip.as_ref().map(|c| if out { c.audio.fade_out } else { c.audio.fade_in });
                let name = if out { "Fade out" } else { "Fade in" };
                Tip::new(name).value(format!("{} s", clock(a.unwrap_or(0.0) as f64, 0.001))).text(if s.clip.as_ref().is_some_and(|c| c.repeats) {
                    "Drag to change its length. Heard at the ends of the whole clip, not at every repeat."
                } else {
                    "Drag to change its length."
                })
            }
        };
        ui.tooltip(resp, || tip);
    }

    fn click(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, geo: &Geo, zone: Zone, p: Vec2) {
        let at = s.frame(geo.at(p.x));
        match zone {
            Zone::Flag(i) | Zone::Slice(i) => self.choose_slice(desk, s, i),
            Zone::Loop(_) => self.hear_loop(desk, s),
            Zone::Wave | Zone::PickEdge { .. } | Zone::Bare | Zone::Clip(_) | Zone::Fade { .. } => {
                if ui.mods().shift {
                    let fixed = self.pick.map_or(self.cursor, |(a, b)| if at < (a + b) / 2 { b } else { a });
                    self.pick = Some((fixed.min(at), fixed.max(at))).filter(|(a, b)| a < b);
                } else {
                    (self.cursor, self.pick, self.slice) = (at, None, None);
                }
            }
        }
    }

    fn double(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, geo: &Geo, zone: Zone, p: Vec2) {
        let at = s.frame(geo.at(p.x));
        match zone {
            Zone::Flag(i) => self.remove_slice(desk, s, i),
            Zone::Slice(_) | Zone::Bare => {
                let at = self.settle(ui, s, geo, at);
                self.add_slice(desk, s, at);
            }
            Zone::Loop(_) => self.pick = s.sample.loop_points,
            _ => {
                // The slice around it, or everything.
                let around = Self::slice_at(&self.marks(s), s.len(), at).map(|x| x.1);
                self.pick = around.or(Some((0, s.len())));
            }
        }
    }

    fn grab(&mut self, s: &Subject, geo: &Geo, zone: Zone, p: Vec2) {
        let from = geo.at(p.x);
        let at = s.frame(from);
        let window = || s.clip.clone().map(Box::new);
        let kind = match zone {
            Zone::Wave | Zone::Slice(_) => Kind::Pick { fixed: at },
            Zone::Bare if s.clip.is_none() && geo.bar().contains(p) => {
                // A new loop grows from here.
                self.marks = Some(Marks { looped: Some((at, at + 1)), ..Marks::of(&s.sample) });
                Kind::Loop(Edge::End)
            }
            Zone::Bare => Kind::Pick { fixed: at },
            Zone::PickEdge { fixed } => Kind::Pick { fixed },
            Zone::Flag(i) => Kind::Slice(i),
            Zone::Loop(e) => Kind::Loop(e),
            Zone::Clip(e) => match window() {
                Some(w) => Kind::Clip(e, w),
                None => return,
            },
            Zone::Fade { out } => match window() {
                Some(w) => Kind::Fade { out, was: Box::new(w.audio) },
                None => return,
            },
        };
        self.gestures += 1;
        self.hold = Some(Hold { kind, moved: false, from });
    }

    /// Where a mark lands: at rest, unless ⌘ is held.
    fn settle(&self, ui: &Ui, s: &Subject, geo: &Geo, at: usize) -> usize {
        if ui.mods().cmd {
            return at;
        }
        let reach = (6.0 / geo.x.scale).min(s.rate() * 0.004) as usize;
        quiet_spot(&s.sample, at, reach)
    }

    fn drag(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, geo: &Geo, p: Vec2) {
        let Some(mut h) = self.hold.take() else { return };
        h.moved = true;
        let u = geo.at(p.x);
        let at = self.settle(ui, s, geo, s.frame(u));
        let key = id_of(&("sample", self.gestures));
        let n = s.len();
        match &h.kind {
            Kind::Pick { fixed } => {
                self.pick = Some((at.min(*fixed), at.max(*fixed))).filter(|(a, b)| a < b);
                (self.cursor, self.slice) = (at.min(*fixed), None);
                ui.set_cursor(Cursor::ResizeX);
            }
            Kind::Slice(i) => {
                let mut m = Marks::of(&s.sample);
                // Slices don't overtake each other.
                let lo = i.checked_sub(1).and_then(|i| m.slices.get(i)).map_or(0, |x| x + 1);
                let hi = m.slices.get(i + 1).map_or(n.saturating_sub(1), |x| x - 1);
                if let Some(x) = m.slices.get_mut(*i) {
                    *x = at.clamp(lo, hi.max(lo));
                }
                self.marks = Some(m);
                ui.set_cursor(Cursor::ResizeX);
            }
            Kind::Loop(edge) => {
                let was = self.marks(s);
                let Some((a, b)) = s.sample.loop_points.or(was.looped) else { return };
                let least = (s.rate() * 0.001) as usize;
                let to: Range = match edge {
                    _ if s.sample.loop_points.is_none() => {
                        let fixed = s.frame(h.from);
                        (fixed.min(at), fixed.max(at).max(fixed.min(at) + 1))
                    }
                    Edge::Start => (at.min(b.saturating_sub(least)), b),
                    Edge::End => (a, at.max(a + least).min(n)),
                    Edge::All => {
                        let by = ((u - h.from).round() as i64).clamp(-(a as i64), (n - b) as i64);
                        ((a as i64 + by) as usize, (b as i64 + by) as usize)
                    }
                };
                self.marks = Some(Marks { looped: Some(to), ..was });
                ui.set_cursor(if *edge == Edge::All { Cursor::Grabbing } else { Cursor::ResizeX });
            }
            Kind::Clip(edge, w) => {
                let by = u - h.from;
                let least = s.rate() * w.audio.rate * 0.02;
                let (name, from, to) = match edge {
                    Edge::Start => ("Move clip start", (w.from + by).clamp(0.0, w.to - least), w.to),
                    Edge::End => ("Move clip end", w.from, (w.to + by).max(w.from + least)),
                    Edge::All => ("Slide clip", w.from + by, w.to + by),
                };
                desk.drag(name, key, |p| set_window(p, w.id, from, to));
                ui.set_cursor(if *edge == Edge::All { Cursor::Grabbing } else { Cursor::ResizeX });
            }
            Kind::Fade { out, was } => {
                let Some(w) = &s.clip else { return };
                let along = if *out { w.to - u } else { u - w.from };
                let seconds = (along / s.rate() / w.audio.rate).clamp(0.0, w.seconds) as f32;
                let other = if *out { was.fade_in } else { was.fade_out };
                let seconds = seconds.min((w.seconds as f32 - other).max(0.0));
                let name = if *out { "Fade out" } else { "Fade in" };
                desk.drag(name, key, |p| {
                    if let Some(innards_song::Content::Audio(a)) = p.clip_mut(w.id).map(|c| &mut c.content) {
                        *(if *out { &mut a.fade_out } else { &mut a.fade_in }) = seconds;
                    }
                });
                ui.set_cursor(Cursor::ResizeX);
            }
        }
        self.hold = Some(h);
        ui.request_redraw();
    }

    fn drop(&mut self, desk: &mut Desk, s: &Subject, h: Hold) {
        if h.kind.changes_song() {
            if let Some(id) = s.id().filter(|_| h.moved) {
                desk.extend(|p| ops::settle(p, id));
            }
            return desk.seal();
        }
        let Some(m) = self.marks.take() else { return };
        let what = if matches!(h.kind, Kind::Slice(_)) { "Move slice" } else { "Set loop" };
        self.describe(desk, s, what, |s| (s.slices, s.loop_points) = (m.slices, m.looped));
    }

    // ---- slices and loop ------------------------------------------------------------

    pub(super) fn add_slice(&mut self, desk: &mut Desk, s: &Subject, at: usize) {
        if at >= s.len() {
            return;
        }
        self.describe(desk, s, "Add slice", |s| {
            if let Err(i) = s.slices.binary_search(&at) {
                s.slices.insert(i, at);
            }
        });
    }

    pub(super) fn remove_slice(&mut self, desk: &mut Desk, s: &Subject, i: usize) {
        (self.slice, self.pick) = (None, None);
        self.describe(desk, s, "Remove slice", |s| {
            if i < s.slices.len() {
                s.slices.remove(i);
            }
        });
    }

    /// The last second before the loop, then round and round.
    pub(super) fn hear_loop(&mut self, desk: &mut Desk, s: &Subject) {
        let Some((a, b)) = self.marks(s).looped else { return };
        let lead = (s.rate() * 0.25) as usize;
        self.player.play(desk, s, (a.saturating_sub(lead), b), Some((a, b)));
    }

    // ---- moving the view ----------------------------------------------------------------

    fn pan(&mut self, ui: &mut Ui, id: Id, resp: &Response, s: &Subject, geo: &Geo, small: bool) {
        let d = ui.scroll_on(id) + ui.middle_drag(id);
        let pinch = ui.pinch_on(id);
        if d == Vec2::ZERO && pinch == 1.0 {
            return;
        }
        let mods = ui.mods();
        let Some(look) = self.look_mut(s, small) else { return };
        let turn = (if d.y != 0.0 { d.y } else { d.x } * 0.006).exp();
        if mods.alt {
            look.tall = (look.tall * turn).clamp(1.0, 40.0);
        } else {
            let x = resp.pointer.x - geo.wave.x;
            (look.goal, look.whole) = (None, false);
            if pinch != 1.0 {
                look.x.zoom_at(x, pinch);
            }
            // Nothing lies above or below: the wheel zooms.
            if ui.is_touch() {
                look.x.scroll(d.x);
            } else if mods.cmd || (d.y.abs() > d.x.abs() && !mods.shift) {
                look.x.zoom_at(x, turn);
            } else {
                look.x.scroll(if d.x != 0.0 { d.x } else { d.y });
            }
            look.whole = look.x.scale <= look.x.min_scale * 1.0001;
        }
        ui.request_redraw();
    }

    fn scroll_along(&mut self, ui: &mut Ui, s: &Subject, geo: &Geo, p: Vec2, small: bool) {
        let out = (p.x - geo.wave.right()).max(0.0) + (p.x - geo.wave.x).min(0.0);
        if out != 0.0
            && let Some(look) = self.look_mut(s, small)
        {
            look.x.scroll(-out.clamp(-60.0, 60.0) * ui.dt() * 12.0);
            look.whole = false;
            ui.request_redraw();
        }
    }

    /// All of the sample, small: drag the frame on it.
    fn map(&mut self, ui: &mut Ui, s: &Subject, geo: &Geo, r: Rect, small: bool) {
        let id = ui.id("map");
        let resp = ui.interact(id, r, Sense::CLICK | Sense::DRAG | Sense::SCROLL);
        ui.name("map", r);
        if resp.hovered {
            ui.set_cursor(if resp.dragging { Cursor::Grabbing } else { Cursor::Grab });
            ui.tooltip(&resp, || Tip::new("The whole sound").text("Drag to move the view. Scroll over the waveform to zoom, ⌥-scroll to enlarge quiet sounds."));
        }
        if !(resp.clicked || resp.dragging) {
            return;
        }
        let n = s.len() as f64;
        let Some(look) = self.look_mut(s, small) else { return };
        let shown = geo.wave.w as f64 / look.x.scale;
        if shown < n {
            look.x.start = (resp.pointer.x - r.x) as f64 / r.w as f64 * n - shown / 2.0;
            look.x.limit(geo.wave.w, -super::AIR * n, n * (1.0 + super::AIR));
            (look.goal, look.whole) = (None, false);
            ui.request_redraw();
        }
    }

    // ---- menu --------------------------------------------------------------------------------

    fn menu(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, geo: &Geo, resp: &Response, small: bool) {
        let (mut op, mut hear) = (None, None);
        // The menu stays where it was opened.
        if resp.secondary_clicked {
            self.cursor = s.frame(geo.at(resp.pointer.x));
        }
        let at = self.cursor;
        let id = ui.id("menu slice");
        if resp.secondary_clicked {
            let flag = match self.zone(s, geo, resp.pointer) {
                Zone::Flag(i) | Zone::Slice(i) => Some(i),
                _ => None,
            };
            *ui.state::<Option<usize>>(id) = flag;
        }
        let slice = *ui.state::<Option<usize>>(id);
        let (mut add, mut remove, mut play, mut zoom, mut all, mut set_loop) = (false, false, false, false, false, false);
        let picked = self.pick.is_some();
        ui.context_menu(resp, |m| {
            play = m.item_with(Icon::Play, if picked { "Hear the selection" } else { "Hear it from here" }, "p");
            m.separator();
            if picked {
                for (icon, text, key, o) in [
                    (Icon::Cut, "Keep only this", "t", Op::Trim),
                    (Icon::Trash, "Cut it out", "backspace", Op::Cut),
                    (Icon::Mute, "Silence", "", Op::Silence),
                ] {
                    if m.item_with(icon, text, key) {
                        op = Some(o);
                    }
                }
                m.separator();
            }
            for (text, o) in [
                ("Normalise", Op::Normalize),
                ("Fade in", Op::FadeIn),
                ("Fade out", Op::FadeOut),
                ("Reverse", Op::Reverse),
                ("Remove DC offset", Op::RemoveDc),
            ] {
                if m.item(text) {
                    op = Some(o);
                }
            }
            m.separator();
            for (icon, text, w) in [(Icon::Voice, "Sing this with a voice", Wanted::Voice), (Icon::Note, "Make notes from this", Wanted::Notes)] {
                if m.item_with(icon, text, "") {
                    hear = Some(w);
                }
            }
            m.separator();
            add = m.item_with(Icon::Plus, "Mark a slice here", "m");
            if slice.is_some() {
                remove = m.item_with(Icon::Trash, "Remove slice", "");
            }
            if picked && s.clip.is_none() {
                set_loop = m.item_with(Icon::Loop, "Loop the selection", "");
            }
            m.separator();
            if picked {
                zoom = m.item_with(Icon::Fit, "Zoom to the selection", "z");
            }
            all = m.item_with(Icon::Fit, "Show everything", "w");
        });
        if let Some(op) = op {
            self.begin(ui, desk, s, op);
        }
        if let Some(wanted) = hear {
            self.hear(desk, s, wanted);
        }
        if play {
            self.play_or_stop(desk, s);
        }
        if add {
            let at = self.settle(ui, s, geo, at);
            self.add_slice(desk, s, at);
        }
        if let Some(i) = slice.filter(|_| remove) {
            self.remove_slice(desk, s, i);
        }
        if let Some(l) = self.pick.filter(|_| set_loop) {
            self.describe(desk, s, "Set loop", |s| s.loop_points = Some(l));
        }
        if zoom && let Some(p) = self.pick {
            let (a, b) = s.flip_range(p);
            self.show_range(s, small, a, b);
        }
        if all {
            self.show_all(s, small);
        }
    }

    pub(super) fn show_all(&mut self, s: &Subject, small: bool) {
        if let Some(look) = self.look_mut(s, small) {
            (look.whole, look.tall) = (true, 1.0);
        }
    }
}
