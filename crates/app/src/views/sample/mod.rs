//! Sample editor: for sounds of the pool, and for audio clips.
//!
//! Nothing here changes a sample. Every edit makes a new one and lets the
//! song use it instead (`Desk::edit_sample`), so undo is exact and factory
//! sounds stay whole. Edits run on a thread of their own.

mod acts;
mod curve;
mod facts;
mod gesture;
mod ops;
mod panel;
mod player;
mod spectro;
pub(super) mod subject;
#[cfg(test)]
mod tests;
mod wave;

use std::collections::HashMap;
use std::sync::Arc;

use innards_dsp::Sample;
use innards_song::Content;
use innards_ui::widgets::Axis;
use innards_ui::{Key, Rect, Ui, rect, theme};

use crate::desk::{Desk, id_of};
use crate::parts::peaks::Peaks;
use crate::parts::jobs::{Job, Poll};
use ops::{Op, Range};
use subject::{Subject, Which, fit_window, set_window};

/// Free space beside the sound, as a share of its length.
const AIR: f64 = 0.012;

/// The visible part.
#[derive(Clone, Copy)]
struct Look {
    x: Axis,
    /// Moving there.
    goal: Option<Axis>,
    /// Everything is in view, and stays so when the length changes.
    whole: bool,
    /// Enlarges quiet sounds.
    tall: f32,
}

/// Slices and loop, while a hand moves them.
#[derive(Clone, Debug, Default, PartialEq)]
struct Marks {
    slices: Vec<usize>,
    looped: Option<Range>,
}

impl Marks {
    fn of(s: &Sample) -> Self {
        Self { slices: s.slices.clone(), looped: s.loop_points }
    }
}

/// An edit being made.
struct Work {
    op: Op,
    range: Range,
    from: Subject,
    /// Made for the song's tempo.
    fit: bool,
    job: Job<Sample>,
}

/// Facts being found out.
enum Found {
    Root(Option<f32>),
    Tempo(Option<f32>),
    Loop(Option<Range>),
    Slices(Vec<usize>),
}

struct Prefs {
    spectrogram: bool,
    pitch: bool,
    /// For `Op::Gain`.
    gain: f32,
    /// Percent of the length.
    length: f32,
    semitones: f32,
    /// How keen to find slices.
    keen: f32,
    /// Seconds of blending at the loop's end.
    blend: f32,
    /// Clips change speed like a tape instead of keeping their pitch.
    tape: bool,
}

/// Where everything is, for this frame.
#[derive(Clone, Copy, Debug)]
struct Geo {
    wave: Rect,
    marks: Rect,
    ruler: Rect,
    map: Rect,
    gutter: Rect,
    x: Axis,
    /// In the dock: no map and no controls.
    small: bool,
    /// How much further than a mouse the pointer reaches: more for fingers.
    slack: f32,
}

impl Geo {
    fn px(&self, u: f64) -> f32 {
        self.wave.x + self.x.px(u)
    }
    fn at(&self, px: f32) -> f64 {
        self.x.at(px - self.wave.x)
    }
    /// The upper half of the strip holds the slices, the lower the loop or
    /// the clip.
    fn slices(&self) -> Rect {
        rect(self.marks.x, self.marks.y, self.marks.w, self.marks.h / 2.0)
    }
    fn bar(&self) -> Rect {
        rect(self.marks.x, self.marks.center().y, self.marks.w, self.marks.h / 2.0)
    }
}

type Outlines = Vec<Arc<Peaks>>;

#[derive(Default)]
pub struct SampleView {
    looks: HashMap<u64, Look>,
    /// Outlines of the sample shown last: one per channel, then all.
    outlines: Option<(Arc<Sample>, Outlines)>,
    tracing: Option<(Arc<Sample>, Job<Outlines>)>,
    spectro: spectro::Spectro,
    curve: curve::Curve,
    player: player::Player,

    /// What the selection belongs to.
    of: Option<(Option<u64>, String)>,
    pick: Option<Range>,
    cursor: usize,
    /// Slice chosen last.
    slice: Option<usize>,
    marks: Option<Marks>,
    hold: Option<gesture::Hold>,
    gestures: u64,

    work: Option<Work>,
    search: Option<(String, Job<Found>)>,
    prefs: Prefs,
    clipboard: Option<Arc<Sample>>,
    /// Keys are meant for this view.
    keyboard: bool,
    was_down: bool,
    was_small: bool,
    geo: Option<Geo>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self { spectrogram: false, pitch: false, gain: -3.0, length: 100.0, semitones: 0.0, keen: 0.5, blend: 0.08, tape: false }
    }
}

impl SampleView {
    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, name: &str) {
        self.run(ui, desk, r, Which::Pool(name.into()));
    }

    pub fn show_clip(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, clip: u64) {
        self.run(ui, desk, r, Which::Clip(clip));
    }

    /// There is something to let go of before Esc leads up.
    pub fn wants_escape(&self) -> bool {
        self.pick.is_some() || self.hold.is_some() || self.work.is_some() || self.player.is_on()
    }

    fn run(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, which: Which) {
        let which = self.finish(ui, desk, which);
        let Some(mut s) = Subject::find(desk, &which) else {
            return super::hint(ui, r, "This sample is not in the song any more.");
        };
        let small = r.h < 340.0 || r.w < 640.0;
        self.arrive(&s);
        self.outline(ui, &s.sample, desk.is_offline());
        self.find_keyboard(ui, desk, r, small);
        if self.keyboard {
            self.escape(ui, desk);
            self.commands(ui, desk, &s);
        }
        let mut r = r;
        let strip = r.take_top(if small { 30.0 } else { 44.0 });
        let panel = if small { Rect::ZERO } else { r.take_bottom(panel::HEIGHT) };
        let map = if small { Rect::ZERO } else { r.take_top(40.0) };
        // The names of the notes stand beside the picture.
        let gutter = if self.prefs.pitch { r.take_left(curve::MARGIN) } else { Rect::ZERO };
        let ruler = r.take_top(18.0);
        let marks = r.take_top(32.0);
        let look = self.look(ui, &s, r, small);
        let geo = Geo { wave: r, marks, ruler, map, gutter, x: look.x, small, slack: crate::views::arrange::time_slack(ui) };
        self.geo = Some(geo);

        self.strip(ui, desk, &s, strip, small);
        self.hands(ui, desk, &s, &geo);
        if !panel.is_empty() {
            self.panel(ui, desk, &s, panel);
        }
        // Gestures and controls may have changed it.
        s = match Subject::find(desk, &which) {
            Some(s) => s,
            None => return,
        };
        self.player.update(ui, desk);
        self.draw(ui, desk, &s, &geo, look.tall);
    }

    /// Take over the results of work in the background.
    fn finish(&mut self, ui: &mut Ui, desk: &mut Desk, which: Which) -> Which {
        let patient = desk.is_offline();
        if let Some((name, job)) = &mut self.search {
            let name = name.clone();
            match job.poll(patient) {
                Poll::Working => {}
                Poll::Failed => self.search = None,
                Poll::Done(found) => {
                    self.search = None;
                    if let Some(s) = Subject::find(desk, &which).filter(|s| s.name == name) {
                        self.learn(desk, &s, found);
                        return self.renamed(desk, which);
                    }
                }
            }
        }
        let Some(work) = &mut self.work else { return which };
        let new = match work.job.poll(patient) {
            Poll::Working => return which,
            Poll::Failed => {
                desk.complain(format!("{} did not work out", work.op.name()));
                self.work = None;
                return which;
            }
            Poll::Done(new) => new,
        };
        let Some(Work { op, range, from, fit, .. }) = self.work.take() else { return which };
        // Changed meanwhile, for example by undo.
        if !Subject::find(desk, &which).is_some_and(|s| Arc::ptr_eq(&s.sample, &from.sample)) {
            return which;
        }
        self.land(desk, &from, &op, range, new, fit);
        ui.request_redraw();
        self.renamed(desk, which)
    }

    /// Edits give samples new names.
    fn renamed(&self, desk: &Desk, which: Which) -> Which {
        match (&which, &self.of) {
            (Which::Pool(old), Some((_, new))) if desk.p.samples.get(old).is_none() || old != new => Which::Pool(new.clone()),
            _ => which,
        }
    }

    /// Put an edited sample into the song.
    fn land(&mut self, desk: &mut Desk, from: &Subject, op: &Op, range: Range, new: Sample, fit: bool) {
        let (old, len) = (from.len(), new.len());
        let moved = |x: f64| op.moved(range, old, len, x);
        let ratio = len as f64 / old.max(1) as f64;
        let window = from.clip.as_ref().map(|w| {
            if fit {
                return (w.from * ratio, w.to * ratio);
            }
            let back = |x: f64| if w.audio.reverse { len as f64 - x } else { x };
            let (a, b) = (back(moved(from.flip(w.from))), back(moved(from.flip(w.to))));
            if (a - b).abs() < 1.0 { (0.0, len as f64) } else { (a.min(b), a.max(b)) }
        });
        let resized = len != old;
        let id = from.id();
        let name = desk.edit_sample(op.name(), &from.name, id, new, |p, _| {
            if let (Some(id), Some((a, b))) = (id, window.filter(|_| resized)) {
                (if fit { fit_window } else { set_window })(p, id, a, b);
            }
        });
        self.of = Some((id, name));
        self.pick = match op {
            Op::Trim | Op::Cut => None,
            _ => self.pick.map(|(a, b)| (moved(a as f64) as usize, (moved(b as f64) as usize).min(len))),
        };
        self.cursor = (moved(self.cursor as f64) as usize).min(len);
        self.slice = None;
        self.player.stop(desk);
    }

    /// Something else is shown: what was selected means nothing here.
    fn arrive(&mut self, s: &Subject) {
        let now = (s.id(), s.name.clone());
        if self.of.as_ref() != Some(&now) {
            let same = self.of.as_ref().is_some_and(|o| crate::versions::stem(&o.1) == s.stem() && o.0 == s.id());
            if !same {
                (self.pick, self.cursor) = (None, 0);
            }
            (self.marks, self.hold, self.slice) = (None, None, None);
            self.of = Some(now);
        }
        let n = s.len();
        self.cursor = self.cursor.min(n);
        self.pick = self.pick.map(|(a, b)| (a.min(n), b.min(n))).filter(|(a, b)| a < b);
    }

    /// Outlines of the sample; those of long ones come from a thread.
    fn outline(&mut self, ui: &mut Ui, s: &Arc<Sample>, patient: bool) {
        const SHORT: usize = 1 << 20;
        if self.outlines.as_ref().is_some_and(|o| Arc::ptr_eq(&o.0, s)) {
            return;
        }
        if s.len() * s.channels.len() < SHORT {
            self.outlines = Some((s.clone(), outlines(s)));
            self.tracing = None;
            return;
        }
        if !self.tracing.as_ref().is_some_and(|t| Arc::ptr_eq(&t.0, s)) {
            let sample = s.clone();
            self.tracing = Some((s.clone(), Job::new(ui.waker(), ui.time(), move || outlines(&sample))));
        }
        let Some((_, job)) = &mut self.tracing else { return };
        match job.poll(patient) {
            Poll::Working => {}
            Poll::Failed => self.outlines = Some((s.clone(), vec![])),
            Poll::Done(o) => self.outlines = Some((s.clone(), o)),
        }
        if self.outlines.as_ref().is_some_and(|o| Arc::ptr_eq(&o.0, s)) {
            self.tracing = None;
        }
    }

    /// The outlines, if they are of this sample.
    fn outlines_of(&self, s: &Subject) -> Option<&[Arc<Peaks>]> {
        self.outlines.as_ref().filter(|o| Arc::ptr_eq(&o.0, &s.sample) && !o.1.is_empty()).map(|o| &o.1[..])
    }

    fn key_of(s: &Subject, small: bool) -> u64 {
        id_of(&(s.id(), if s.clip.is_some() { "" } else { s.stem() }, small))
    }

    fn look(&mut self, ui: &mut Ui, s: &Subject, r: Rect, small: bool) -> Look {
        let n = (s.len() as f64).max(1.0);
        // All of the sample, or in the dock the part that the clip plays.
        let (lo, hi) = match &s.clip {
            Some(w) if small && w.to > w.from => {
                let room = (w.to - w.from) * 0.03;
                (w.from - room, w.to + room)
            }
            Some(w) => (w.from.min(0.0) - AIR * n, w.to.max(n) + AIR * n),
            None => (-AIR * n, n + AIR * n),
        };
        let fit = |lo: f64, hi: f64| {
            let mut a = Axis::new(1.0, r.w as f64 / (hi - lo).max(1.0), 48.0);
            a.fit(r.w, lo, hi);
            a
        };
        let key = Self::key_of(s, small);
        let look = self.looks.entry(key).or_insert_with(|| Look { x: fit(lo, hi), goal: None, whole: true, tall: 1.0 });
        let (first, last) = (lo.min(-AIR * n), hi.max(n + AIR * n));
        let all = fit(first, last);
        (look.x.min_scale, look.x.max_scale) = (all.min_scale, 48.0);
        if look.whole {
            let to = fit(lo, hi);
            if self.hold.is_none() && (to.start, to.scale) != (look.x.start, look.x.scale) {
                look.goal = Some(to);
            }
        }
        if let Some(to) = look.goal {
            let k = 1.0 - (-ui.dt() as f64 * 16.0).exp();
            let (end, goal_end) = (look.x.at(r.w), to.at(r.w));
            let near = |a: f64, b: f64| (a - b).abs() * to.scale < 0.3;
            if near(look.x.start, to.start) && near(end, goal_end) {
                (look.x, look.goal) = (to, None);
            } else {
                // Moving both ends keeps what is in between steady.
                look.x.fit(r.w, look.x.start + (to.start - look.x.start) * k, end + (goal_end - end) * k);
                ui.request_redraw();
            }
        }
        look.x.limit(r.w, first, last);
        *look
    }

    fn look_mut(&mut self, s: &Subject, small: bool) -> Option<&mut Look> {
        self.looks.get_mut(&Self::key_of(s, small))
    }

    /// Show this range, with some room around it.
    fn show_range(&mut self, s: &Subject, small: bool, from: f64, to: f64) {
        let Some(w) = self.geo.map(|g| g.wave.w) else { return };
        if let Some(look) = self.look_mut(s, small) {
            let room = (to - from) * 0.04;
            let mut goal = look.x;
            goal.fit(w, from - room, to + room);
            let n = s.len() as f64;
            goal.limit(w, -AIR * n, n * (1.0 + AIR));
            (look.goal, look.whole) = (Some(goal), false);
        }
    }

    /// In the dock, keys belong to the view that was clicked last.
    fn find_keyboard(&mut self, ui: &mut Ui, desk: &Desk, r: Rect, small: bool) {
        let down = ui.pointer_down();
        if !small || desk.dock_alone {
            self.keyboard = true;
        } else if !self.was_small {
            self.keyboard = false;
        } else if down && !self.was_down && !ui.any_popup_open() && !desk.is_aside(ui.pointer()) {
            self.keyboard = ui.pointer().is_some_and(|p| r.contains(p));
        }
        (self.was_down, self.was_small) = (down, small);
    }

    fn escape(&mut self, ui: &mut Ui, desk: &mut Desk) {
        if ui.is_typing() || ui.any_popup_open() || !self.wants_escape() || !ui.key_pressed(Key::Escape) {
            return;
        }
        ui.consume_key(Key::Escape);
        if let Some(h) = self.hold.take() {
            self.marks = None;
            if h.moved && h.kind.changes_song() {
                desk.abort();
            }
        } else if self.work.take().is_some() {
            desk.notice("Stopped");
        } else if self.player.is_on() {
            self.player.stop(desk);
        } else {
            self.pick = None;
        }
    }

    /// The selection, or everything.
    fn range(&self, s: &Subject) -> Range {
        self.pick.unwrap_or((0, s.len()))
    }

    /// Start an edit of the selection, or of everything.
    fn begin(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, op: Op) {
        if self.work.is_some() || s.len() == 0 {
            return;
        }
        let range = if matches!(op, Op::SmoothLoop(_)) { (0, s.len()) } else { self.range(s) };
        self.begin_on(ui, desk, s, op, range);
    }

    fn begin_on(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject, op: Op, range: Range) {
        if matches!(op, Op::Cut) && range == (0, s.len()) {
            return desk.notice("Select the part to cut first");
        }
        let (sample, task) = (s.sample.clone(), op.clone());
        let job = Job::new(ui.waker(), ui.time(), move || task.apply(&sample, range));
        let Some(from) = Subject::find(desk, &s.id().map_or(Which::Pool(s.name.clone()), Which::Clip)) else { return };
        self.work = Some(Work { op, range, from, fit: false, job });
        ui.request_redraw();
    }

    /// Change what is known about the sample: its marks, root or tempo.
    fn describe(&mut self, desk: &mut Desk, s: &Subject, what: &str, f: impl FnOnce(&mut Sample)) {
        let mut new = (*s.sample).clone();
        f(&mut new);
        if new.slices == s.sample.slices && new.loop_points == s.sample.loop_points && (new.root, new.bpm) == (s.sample.root, s.sample.bpm) {
            return;
        }
        let name = desk.edit_sample(what, &s.name, s.id(), new, |_, _| {});
        self.of = Some((s.id(), name));
    }

    fn learn(&mut self, desk: &mut Desk, s: &Subject, found: Found) {
        match found {
            Found::Root(Some(note)) => self.describe(desk, s, "Set root note", |s| s.root = (note * 100.0).round() / 100.0),
            Found::Root(None) => desk.notice("No clear note in this sound"),
            Found::Tempo(Some(bpm)) => self.describe(desk, s, "Set tempo", |s| s.bpm = Some(bpm)),
            Found::Tempo(None) => desk.notice("No steady beat in this sound"),
            Found::Loop(Some(l)) => self.describe(desk, s, "Find loop", |s| s.loop_points = Some(l)),
            Found::Loop(None) => desk.notice("Nothing here repeats well enough to loop"),
            Found::Slices(v) if v.is_empty() => desk.notice("No hits found: turn up the sensitivity"),
            Found::Slices(v) => self.describe(desk, s, "Find slices", |s| s.slices = v),
        }
    }

    fn find(&mut self, ui: &Ui, s: &Subject, f: impl FnOnce(&Sample) -> Found + Send + 'static) {
        let sample = s.sample.clone();
        self.search = Some((s.name.clone(), Job::new(ui.waker(), ui.time(), move || f(&sample))));
        ui.waker().wake();
    }

    /// The marks as they look now, even in the middle of a move.
    fn marks(&self, s: &Subject) -> Marks {
        self.marks.clone().unwrap_or_else(|| Marks::of(&s.sample))
    }

    /// Which slice a position lies in, and from where to where it goes.
    fn slice_at(marks: &Marks, n: usize, at: usize) -> Option<(usize, Range)> {
        let i = marks.slices.partition_point(|m| *m <= at).checked_sub(1)?;
        Some((i, (marks.slices[i], marks.slices.get(i + 1).copied().unwrap_or(n))))
    }

    fn choose_slice(&mut self, desk: &mut Desk, s: &Subject, i: usize) {
        let marks = self.marks(s);
        let Some(from) = marks.slices.get(i).copied() else { return };
        let to = marks.slices.get(i + 1).copied().unwrap_or(s.len());
        (self.slice, self.pick, self.cursor) = (Some(i), Some((from, to)), from);
        self.player.play(desk, s, (from, to), None);
    }

    /// Change a clip's settings, as one step for a whole drag of `what`.
    fn set_audio(desk: &mut Desk, id: u64, what: &str, done: bool, f: impl FnOnce(&mut innards_song::AudioClip)) {
        desk.drag(what, id_of(&(id, what)), |p| {
            if let Some(Content::Audio(a)) = p.clip_mut(id).map(|c| &mut c.content) {
                f(a);
            }
        });
        if done {
            desk.seal();
        }
    }
}

/// One outline per channel, then one of all.
fn outlines(s: &Arc<Sample>) -> Outlines {
    let one = |c: &Vec<f32>| Arc::new(Peaks::new(&Arc::new(Sample::mono("", s.sample_rate, c.clone()))));
    let mut all: Vec<_> = s.channels.iter().map(one).collect();
    if all.len() > 1 {
        all.push(Arc::new(Peaks::new(s)));
    }
    all
}

/// Seconds, as exact as the zoom deserves.
fn clock(seconds: f64, step: f64) -> String {
    let digits = (-step.log10()).ceil().clamp(0.0, 5.0) as usize;
    let sign = if seconds < -1e-9 { "−" } else { "" };
    let s = seconds.abs();
    if s >= 60.0 {
        let m = (s / 60.0).floor();
        return format!("{sign}{m:.0}:{:0w$.digits$}", s - m * 60.0, w = if digits > 0 { digits + 3 } else { 2 });
    }
    format!("{sign}{s:.digits$}")
}

fn faint() -> innards_ui::TextStyle {
    theme::small().color(theme::BONE_DIM)
}
