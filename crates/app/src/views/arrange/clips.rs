//! Clips with what is really in them: notes and waveforms, prepared once
//! and reused until something about them changes.

use std::collections::HashMap;
use std::sync::Arc;

use innards_dsp::math::db_to_gain;
use innards_song::model::fade_at;
use innards_song::{AudioClip, Clip, Content, Note, PPQ, Project, TempoMap, Tick, Track};
use innards_ui::theme::{self, Hue};
use innards_ui::{Align, Icon, Rect, Ui, rect, smoothstep, vec2};

use super::layout::Time;
use super::sound::{self, Handles};
use crate::desk::id_of;
use crate::parts::peaks::{PeakCache, Peaks};
use crate::take::Growing;

/// Where on a clip the pointer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Body,
    Left,
    Right,
    /// Upper right edge: repeat.
    Loop,
    /// Lower right edge of a recording: longer or shorter in time.
    Stretch,
    /// Handles on recordings.
    FadeIn,
    FadeOut,
    Level,
}

/// Room for the name.
const NAME_H: f32 = 13.0;
/// Lower clips have no name.
const NAMED_H: f32 = 30.0;

/// The rectangle of a clip on a track whose clips are drawn in `body`.
pub fn place(c: &Clip, time: &Time, body: Rect) -> Rect {
    rect(time.px(c.start), body.y, (time.width(c.len) - 1.0).max(1.5), body.h)
}

/// Where the notes or the waveform go.
fn picture(r: Rect) -> Rect {
    let mut body = r.inset_xy(0.0, 2.0);
    if r.h >= NAMED_H {
        body.take_top(NAME_H);
    }
    body.inset_xy(0.0, if r.h > 50.0 { 3.0 } else { 1.0 })
}

/// The handles of a recording drawn in `r`.
pub fn handles(c: &Clip, tempo: &TempoMap, time: &Time, r: Rect) -> Option<Handles> {
    Handles::new(c, tempo, time.scale(), r, picture(r), (time.x, time.right()))
}

/// Height of the part of the right edge that stretches recordings.
fn stretch_h(r: Rect) -> f32 {
    if r.h < 36.0 { 0.0 } else { (r.h * 0.28).min(18.0) }
}

/// `slack` is that of [`Time`].
pub fn zone(r: Rect, x: f32, y: f32, handles: Option<&Handles>, slack: f32) -> Zone {
    if let Some(z) = handles.and_then(|h| h.zone(vec2(x, y), slack)) {
        return z;
    }
    let edge = (r.w * 0.25).min(7.0 + slack);
    if x > r.right() - edge {
        if y < r.y + (r.h * 0.45).min(18.0) {
            Zone::Loop
        } else if handles.is_some() && y > r.bottom() - stretch_h(r) {
            Zone::Stretch
        } else {
            Zone::Right
        }
    } else if x < r.x + edge {
        Zone::Left
    } else {
        Zone::Body
    }
}

/// A sounding note; times from the start of the clip.
#[derive(Clone, Copy)]
struct Mark {
    from: Tick,
    to: Tick,
    key: u8,
    vel: f32,
    /// Not in the first round of a loop.
    again: bool,
}

struct NotePic {
    /// What it was made from.
    notes: Arc<Vec<Note>>,
    shape: (Tick, Tick, Option<Tick>, i8),
    marks: Vec<Mark>,
    /// Which keys occur.
    keys: u128,
    /// Marks merged for drawing from afar: (ticks per step, marks).
    far: Option<(Tick, Vec<Mark>)>,
    used: u64,
}

impl NotePic {
    fn new(c: &Clip, notes: &Arc<Vec<Note>>) -> Self {
        let first = c.loop_len.filter(|l| *l > 0).map_or(Tick::MAX, |l| l - c.offset.rem_euclid(l));
        let key = |k: u8| (k as i32 + c.transpose as i32).clamp(0, 127) as u8;
        let mark = |(a, b, i): (Tick, Tick, usize)| Mark {
            from: a - c.start,
            to: b - c.start,
            key: key(notes[i].key),
            vel: notes[i].vel,
            again: a - c.start >= first,
        };
        let mut marks: Vec<Mark> = c.sounding().into_iter().map(mark).collect();
        marks.sort_by_key(|m| (m.from, m.key));
        let keys = marks.iter().fold(0, |k, m| k | 1 << m.key);
        Self { notes: notes.clone(), shape: shape(c), marks, keys, far: None, used: 0 }
    }

    /// Marks in steps of `step` ticks. Touching ones of a key are joined,
    /// except hits of drums: a pattern is still one from afar.
    fn seen_afar(&mut self, step: Tick, hits: bool) -> &[Mark] {
        if self.far.as_ref().is_none_or(|f| f.0 != step) {
            let mut last: [Option<usize>; 128] = [None; 128];
            let mut out: Vec<Mark> = Vec::new();
            for m in &self.marks {
                let from = m.from.div_euclid(step) * step;
                // Rounded, so that short notes keep the gaps between them.
                let to = if hits { from } else { (m.to + step / 2).div_euclid(step) * step };
                let to = to.max(from + step);
                let k = m.key as usize & 127;
                match last[k].map(|i| &mut out[i]) {
                    Some(l) if (if hits { from < l.to } else { from <= l.to }) && l.again == m.again => {
                        l.to = l.to.max(to);
                        l.vel = l.vel.max(m.vel);
                    }
                    _ => {
                        last[k] = Some(out.len());
                        out.push(Mark { from, to, ..*m });
                    }
                }
            }
            self.far = Some((step, out));
        }
        self.far.as_ref().map_or(&[], |f| &f.1)
    }
}

fn shape(c: &Clip) -> (Tick, Tick, Option<Tick>, i8) {
    (c.offset, c.len, c.loop_len, c.transpose)
}

struct WavePic {
    key: u64,
    /// Number of the first column, counted from the start of the clip.
    first: usize,
    columns: Vec<[f32; 2]>,
    used: u64,
}

/// Everything prepared for drawing clips.
#[derive(Default)]
pub struct Pictures {
    notes: HashMap<u64, NotePic>,
    waves: HashMap<u64, WavePic>,
    pub peaks: PeakCache,
    frame: u64,
}

/// How the notes of a track are spread over the height of its clips.
#[derive(Clone, Copy, Debug)]
pub struct Rows {
    keys: u128,
    drums: bool,
}

impl Rows {
    /// Also room for notes that are in no clip yet.
    pub fn with(mut self, notes: &[Note]) -> Self {
        self.keys = notes.iter().fold(self.keys, |k, n| k | 1 << (n.key & 127));
        self
    }

    /// Rows, and the row of `key` from the bottom.
    fn of(&self, key: u8) -> (f32, f32) {
        if self.drums {
            let below = self.keys & ((1u128 << key) - 1);
            let n = self.keys.count_ones() as f32;
            let spare = (4.0 - n).max(0.0);
            return (n + spare, below.count_ones() as f32 + spare * 0.5);
        }
        let lo = self.keys.trailing_zeros() as f32;
        let hi = 127.0 - self.keys.leading_zeros() as f32;
        // Few different notes stay in the middle.
        let spare = (11.0 - (hi - lo)).max(0.0);
        (hi - lo + spare + 1.0, key as f32 - lo + spare * 0.5)
    }
}

impl Pictures {
    /// Call once per frame.
    pub fn tidy(&mut self) {
        self.frame += 1;
        if self.frame.is_multiple_of(600) {
            let old = self.frame - 600;
            self.notes.retain(|_, n| n.used > old);
            self.waves.retain(|_, w| w.used > old);
        }
    }

    fn note_pic(&mut self, c: &Clip) -> Option<&mut NotePic> {
        let notes = c.notes()?;
        let fresh = |n: &NotePic| Arc::ptr_eq(&n.notes, notes) && n.shape == shape(c);
        if !self.notes.get(&c.id).is_some_and(fresh) {
            self.notes.insert(c.id, NotePic::new(c, notes));
        }
        let n = self.notes.get_mut(&c.id)?;
        n.used = self.frame;
        Some(n)
    }

    /// The common rows of all clips of a track.
    pub fn rows(&mut self, t: &Track) -> Rows {
        let keys = t.clips.iter().fold(0, |k, c| k | self.note_pic(c).map_or(0, |n| n.keys));
        let drums = t.instrument.as_ref().is_some_and(|d| d.patch.meta.category == "drums");
        Rows { keys, drums }
    }
}

/// What all clips of a frame have in common.
pub struct Scene<'a> {
    pub p: &'a Project,
    pub tempo: &'a TempoMap,
    pub time: Time,
    /// Song position while playing.
    pub playing: Option<f64>,
}

#[derive(Clone, Copy)]
pub struct Look {
    pub hue: Hue,
    pub rows: Rows,
    pub selected: bool,
    /// The track can be heard.
    pub heard: bool,
    pub hover: Option<Zone>,
    /// Chosen by a finger: the ends show that they can be pulled.
    pub finger: bool,
    /// Being dragged.
    pub lifted: bool,
    /// Something is being made of it in the background.
    pub busy: bool,
    /// Something else is written where the name goes.
    pub nameless: bool,
}

pub fn draw(ui: &mut Ui, pics: &mut Pictures, s: &Scene, c: &Clip, r: Rect, look: &Look) {
    let hue = look.hue;
    let lit = look.heard && !c.muted;
    if r.w < 3.0 {
        ui.p.fill(r, 0.0, if lit { hue.base.alpha(0.55) } else { hue.dim.alpha(0.4) });
        return;
    }
    ground(ui, r, c, look, lit);
    let named = r.h >= NAMED_H;
    let body = picture(r);
    ui.p.save();
    ui.p.push_clip(r.inset_xy(1.0, 0.0), 2.0);
    let fade = if lit { 1.0 } else { 0.3 };
    ui.p.mul_opacity(fade);
    match &c.content {
        Content::Notes(_) => notes(ui, pics, s, c, body, look, lit),
        Content::Audio(a) => wave(ui, pics, s, c, a, body, look, lit),
    }
    ui.p.restore();
    seams(ui, s, c, r, look);
    if named && !look.nameless {
        name(ui, s, c, r, look, lit);
    }
    if let Some(z) = look.hover {
        if let Some(h) = handles(c, s.tempo, &s.time, r) {
            sound::handles(ui, &h, z, look);
        }
        grips(ui, r, z);
    }
    if look.finger && r.w > 26.0 {
        for x in [r.x, r.right()] {
            crate::parts::pull_tab(&mut ui.p, vec2(x, r.center().y), r.h);
        }
    }
    if look.busy {
        sound::busy(ui, r, hue);
    }
}

fn ground(ui: &mut Ui, r: Rect, c: &Clip, look: &Look, lit: bool) {
    let hue = look.hue;
    let hair = ui.p.hair();
    let (fill, edge) = if lit {
        (hue.ink.alpha(if look.selected { 1.0 } else { 0.78 }), hue.dim.alpha(0.85))
    } else {
        (hue.ink.alpha(0.4), hue.dim.alpha(0.4))
    };
    let (width, edge) = match (look.selected, look.hover.is_some()) {
        (true, _) => (1.25, theme::BONE.alpha(if c.muted { 0.6 } else { 1.0 })),
        (_, true) => (1.0, hue.base.alpha(0.8)),
        _ => (hair, edge),
    };
    ui.p.with_glow(if look.lifted { 0.35 } else { 0.0 }, |p| p.plate(r, theme::R_CONTROL, fill, width, edge));
}

fn name(ui: &mut Ui, s: &Scene, c: &Clip, r: Rect, look: &Look, lit: bool) {
    // The name stays in view while any of the clip is.
    let x = (r.x + 6.0).max(s.time.x + 6.0);
    let mut line = rect(x, r.y + 2.0, r.right() - x - 5.0, NAME_H);
    if line.w < 6.0 || x > s.time.right() {
        return;
    }
    let color = if look.selected { theme::BONE } else if lit { look.hue.base } else { theme::BONE_DIM };
    if c.muted {
        let at = line.take_left(13.0);
        ui.p.icon(Icon::Mute, vec2(at.x + 5.0, at.center().y), 11.0, theme::BONE_DIM);
    }
    let st = theme::small().size(10.5).color(color);
    let Some(short) = ui.p.shorten(&c.name, &st, line.w) else { return };
    let used = ui.p.text_in(line, Align::Left, &short, &st);
    if c.transpose != 0 && line.w - used > 40.0 {
        let text = format!("{}{}", if c.transpose > 0 { "+" } else { "−" }, c.transpose.unsigned_abs());
        let at = rect(line.x + used + 6.0, line.y, line.w - used - 6.0, line.h);
        ui.p.text_in(at, Align::Left, &text, &theme::number().size(10.0).color(color.alpha(0.8)));
    }
}

/// Where the content starts over: notches as in the edge of a film.
fn seams(ui: &mut Ui, s: &Scene, c: &Clip, r: Rect, look: &Look) {
    let Some(l) = c.loop_len.filter(|l| *l > 0) else { return };
    let step = s.time.width(l);
    if step < 6.0 {
        return;
    }
    let n = (r.h * 0.07).min(if step < 24.0 { 2.0 } else { 3.5 });
    // Close together, lines would hide what they divide.
    let line = 0.55 * smoothstep(12.0, 70.0, step);
    let hair = ui.p.hair();
    let first = r.x + s.time.width(l - c.offset.rem_euclid(l));
    let skip = ((s.time.x - first) / step).floor().max(0.0);
    let mut x = first + skip * step;
    while x < r.right() - 2.0 && x < s.time.right() + 4.0 {
        let edge = if look.selected { theme::BONE } else { look.hue.dim };
        for (y, d) in [(r.y, n), (r.bottom(), -n)] {
            ui.p.polygon(&[vec2(x - n, y - d * 0.3), vec2(x + n, y - d * 0.3), vec2(x, y + d)], theme::FILM);
            ui.p.polyline(&[vec2(x - n, y), vec2(x, y + d), vec2(x + n, y)], (hair.max(0.75), edge));
        }
        ui.p.vline(x, r.y + n + 2.0, r.bottom() - n - 2.0, hair, look.hue.dim.alpha(line));
        x += step;
    }
}

fn grips(ui: &mut Ui, r: Rect, z: Zone) {
    let bar = |x: f32| rect(x, r.y + 3.0, 2.0, r.h - 6.0);
    match z {
        Zone::Body | Zone::FadeIn | Zone::FadeOut | Zone::Level => {}
        Zone::Left => ui.p.fill(bar(r.x + 1.0), 1.0, theme::BONE),
        Zone::Right => ui.p.fill(bar(r.right() - 3.0), 1.0, theme::BONE),
        Zone::Loop => {
            let h = (r.h * 0.45).min(18.0);
            ui.p.fill(rect(r.right() - 3.0, r.y + 2.0, 2.0, h - 2.0), 1.0, theme::BONE);
            if r.w > 34.0 {
                ui.p.icon(Icon::Loop, vec2(r.right() - 12.0, r.y + 9.0), 11.0, theme::BONE);
            }
        }
        Zone::Stretch => {
            let h = stretch_h(r);
            ui.p.fill(rect(r.right() - 3.0, r.bottom() - h, 2.0, h - 2.0), 1.0, theme::BONE);
            // A spring.
            let (x, y) = (r.right() - 8.0, r.bottom() - h * 0.5 - 1.0);
            let wound: Vec<_> = (0..6).map(|i| vec2(x - i as f32 * 3.0, y + if i % 2 == 0 { -3.0 } else { 3.0 })).collect();
            ui.p.polyline(&wound, (1.25, theme::BONE));
        }
    }
}

/// Sound as it is recorded, between two places on the screen.
pub fn growing(ui: &mut Ui, s: &Growing, time: &Time, body: Rect, (from, to): (f32, f32), hue: Hue) {
    let k = ui.p.scale();
    let left = (from.max(time.x) * k).floor() / k;
    let right = to.min(time.right());
    let step = 1.0 / k;
    let at = |i: usize| time.tick(left + i as f32 * step);
    let columns: Vec<_> = (0..((right - left) * k).max(0.0) as usize).map(|i| s.between(at(i), at(i + 1)).unwrap_or_default()).collect();
    let r = Rect { x: left, w: columns.len() as f32 * step, ..picture(body) };
    ui.p.with_glow(0.5, |p| p.wave(r, &columns, hue.base.alpha(0.78), hue.bright));
}

/// Notes as they are recorded, before there is a clip of them.
pub fn live(ui: &mut Ui, notes: &[Note], time: &Time, body: Rect, rows: Rows, hue: Hue) {
    let r = picture(body);
    let (n, _) = rows.of(0);
    let row_h = r.h / n;
    let h = (row_h - if row_h > 3.0 { 1.0 } else { 0.0 }).clamp(1.25, if rows.drums { 7.0 } else { 5.0 });
    for m in notes.iter().filter(|m| time.sees(m.start, m.end())) {
        let w = if rows.drums { time.width(m.len).clamp(1.5, 4.0) } else { (time.width(m.len) - 0.75).max(1.0) };
        let y = r.bottom() - row_h * (rows.of(m.key).1 + 0.5) - h * 0.5;
        ui.p.with_glow(0.5, |p| p.fill(rect(time.px(m.start), y, w, h), 1.0, hue.bright));
    }
}

/// The finest musical step that still leaves gaps between hits.
fn hit_step(time: &Time) -> Tick {
    (0..12).map(|i| (PPQ / 8) << i).find(|t| time.width(*t) >= 3.0).unwrap_or(PPQ << 12)
}

/// How brightly something struck at `from` and let go at `to` still glows.
fn afterglow(now: f64, from: Tick, to: Tick, per_second: f64) -> f32 {
    let since = |t: Tick| ((now - t as f64) / per_second) as f32;
    let (on, off) = (since(from), since(to));
    if on < 0.0 {
        return 0.0;
    }
    let ring = 0.45 + 0.55 * (-on / 0.22).exp();
    if off <= 0.0 { ring } else { ring * (-off / 0.16).exp() }
}

fn notes(ui: &mut Ui, pics: &mut Pictures, s: &Scene, c: &Clip, r: Rect, look: &Look, lit: bool) {
    let time = &s.time;
    let Some(pic) = pics.note_pic(c) else { return };
    if pic.marks.is_empty() {
        let text = &ui.hands("Double-click to write notes");
        if r.w > 170.0 && r.h > 16.0 && c.notes().is_some_and(|n| n.is_empty()) {
            ui.p.text_in(r, Align::Center, text, &theme::small().color(theme::BONE_DIM.alpha(0.8)));
        }
        return;
    }
    // From afar single notes are too many and too small to tell apart.
    let dense = pic.marks.len() as f32 > time.width(c.len) * 0.35;
    let drums = look.rows.drums;
    let step = if drums { hit_step(time) } else { (1.0 / time.scale()).max(1.0).log2().round().exp2() as Tick };
    let marks = if dense { pic.seen_afar(step, drums) } else { &pic.marks };
    let scale = time.scale() as f32;
    let x0 = time.px(c.start);
    let (left, right) = (time.x - 2.0, time.right() + 2.0);
    let (rows, _) = look.rows.of(0);
    let row_h = r.h / rows;
    let h = (row_h - if row_h > 3.0 { 1.0 } else { 0.0 }).clamp(1.25, if look.rows.drums { 7.0 } else { 5.0 });
    let (hue, round) = (look.hue, if h > 2.5 { 1.0 } else { 0.0 });
    let now = s.playing.filter(|_| lit && !dense);
    let per_second = s.tempo.bpm_at(s.playing.unwrap_or(0.0)) / 60.0 * innards_song::PPQ as f64;
    let end = marks.partition_point(|m| x0 + m.from as f32 * scale <= right);
    for m in &marks[..end] {
        let x = x0 + m.from as f32 * scale;
        let wide = (m.to - m.from) as f32 * scale;
        if x + wide < left {
            continue;
        }
        let (_, row) = look.rows.of(m.key);
        let y = r.bottom() - row_h * (row + 0.5) - h * 0.5;
        let w = match (drums, dense) {
            (true, true) => wide * 0.5,
            (true, false) => wide.clamp(1.5, 4.0),
            _ => (wide - 0.75).max(1.0),
        };
        let calm = (0.42 + 0.5 * m.vel) * if m.again { 0.72 } else { 1.0 };
        let color = hue.base.mix(hue.bright, m.vel * 0.35).alpha(calm);
        let glow = now.map_or(0.0, |n| afterglow(n, c.start + m.from, c.start + m.to, per_second) * (0.4 + 0.6 * m.vel));
        if glow > 0.02 {
            let grown = rect(x, y, w, h).inset(-0.5 * glow);
            ui.p.with_glow(0.2 + 1.5 * glow, |p| p.fill(grown, round, color.mix(hue.bright, glow).alpha(1.0)));
        } else {
            ui.p.fill(rect(x, y, w, h), round, color);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn wave(ui: &mut Ui, pics: &mut Pictures, s: &Scene, c: &Clip, a: &AudioClip, r: Rect, look: &Look, lit: bool) {
    let time = &s.time;
    let Some(sample) = s.p.samples.get(&a.sample) else {
        let text = "This recording is missing";
        ui.p.text_in(r.inset_xy(6.0, 0.0), Align::Left, text, &theme::small().color(theme::WARN));
        return;
    };
    let Some(peaks) = pics.peaks.get(sample, || ui.waker()) else {
        ui.p.hline(r.x, r.right(), r.center().y, 1.0, look.hue.dim);
        return;
    };
    // One column per device pixel.
    let k = ui.p.scale() as f64;
    let per_col = 1.0 / (time.scale() * k);
    let total = (c.len as f64 / per_col).ceil() as usize;
    let x0 = time.px(c.start);
    let col = |x: f32| (((x - x0) as f64 * k).max(0.0) as usize).min(total);
    let (from, to) = (col(time.x), col(time.right()));
    if from >= to {
        return;
    }
    let key = wave_key(c, a, s, Arc::as_ptr(sample) as usize, per_col);
    let covers = |w: &WavePic| w.key == key && w.first <= from && w.first + w.columns.len() >= to;
    if !pics.waves.get(&c.id).is_some_and(covers) {
        // Some more on both sides, for scrolling.
        let (first, last) = (from.saturating_sub(400), (to + 400).min(total));
        let columns = columns(&peaks, sample.sample_rate as f64, c, a, s.tempo, per_col, first, last);
        pics.waves.insert(c.id, WavePic { key, first, columns, used: 0 });
    }
    let Some(w) = pics.waves.get_mut(&c.id) else { return };
    w.used = pics.frame;
    let step = 1.0 / k as f32;
    let area = rect(x0 + w.first as f32 * step, r.y, w.columns.len() as f32 * step, r.h);
    let hue = look.hue;
    ui.p.with_glow(if lit { 0.3 } else { 0.0 }, |p| p.wave(area, &w.columns, hue.base.alpha(0.78), hue.bright.alpha(0.95)));
    if let Some(now) = s.playing.filter(|_| lit) {
        // What just sounded is still bright.
        let x = time.pxf(now);
        const SLICE: f32 = 11.0;
        for i in 0..6 {
            let part = rect(x - SLICE * (i + 1) as f32, r.y, SLICE, r.h);
            if part.intersects(area) {
                let a = (1.0 - i as f32 / 6.0).powi(2);
                ui.p.with_clip(part, 0.0, |p| {
                    p.with_glow(0.9 * a, |p| p.wave(area, &w.columns, hue.bright.alpha(0.55 * a), hue.bright.alpha(a)))
                });
            }
        }
    }
    let clip = rect(x0, r.y, time.width(c.len), r.h);
    sound::fades(ui, s.tempo, c, a, time.scale(), clip);
}

/// Where one sound lies over the end of another, both are to be seen: the
/// lower one shines through, and lines show how loud each of them is.
pub fn crossing(ui: &mut Ui, pics: &mut Pictures, s: &Scene, (a, b): (&Clip, &Clip), row: Rect, hue: Hue, heard: bool) {
    let r = rect(s.time.px(b.start), row.y, s.time.width(a.end() - b.start), row.h);
    let body = picture(r);
    if r.w < 3.0 || body.h < 6.0 {
        return;
    }
    let (Content::Audio(first), Content::Audio(second)) = (&a.content, &b.content) else { return };
    let look = Look {
        hue, heard, rows: Rows { keys: 0, drums: false }, selected: false, hover: None, finger: false, lifted: false, busy: false, nameless: true,
    };
    ui.p.save();
    ui.p.push_clip(r, 0.0);
    ui.p.mul_opacity(if heard && !a.muted { 0.45 } else { 0.15 });
    wave(ui, pics, s, a, first, picture(place(a, &s.time, row)), &look, false);
    ui.p.restore();
    let n = (r.w / 4.0).clamp(2.0, 24.0) as usize;
    let (from, to) = (s.tempo.seconds(b.start as f64), s.tempo.seconds(a.end() as f64));
    for (audio, falls) in [(first, true), (second, false)] {
        let fade = if falls { audio.fade_out } else { audio.fade_in } as f64;
        if fade < 0.02 {
            continue;
        }
        let at = |i: usize| {
            let u = i as f64 / n as f64;
            let along = (to - from) * if falls { 1.0 - u } else { u } / fade;
            let v = if falls { fade_at(1.0, along, audio.round) } else { fade_at(along, 1.0, audio.round) };
            vec2(r.x + r.w * u as f32, body.bottom() - body.h * v)
        };
        let line: Vec<_> = (0..=n).map(at).collect();
        ui.p.polyline(&line, (1.25, theme::BONE.alpha(if heard { 0.8 } else { 0.4 })));
    }
}

fn wave_key(c: &Clip, a: &AudioClip, s: &Scene, sample: usize, per_col: f64) -> u64 {
    // With tempo changes it matters where the clip is.
    let place = if s.p.tempo.len() > 1 { c.start } else { 0 };
    let tempo: Vec<(Tick, u64, bool)> = s.p.tempo.iter().map(|q| (q.tick, q.bpm.to_bits(), q.glide)).collect();
    let sound = (a.start.to_bits(), a.gain_db.to_bits(), a.fade_in.to_bits(), a.fade_out.to_bits(), a.rate.to_bits(), (a.reverse, a.round));
    id_of(&(sample, per_col.to_bits(), c.offset, c.len, c.loop_len, sound, place, tempo))
}

/// The columns `first..last` of an audio clip, exactly as it is played:
/// looped, stretched, reversed, with gain and fades.
#[allow(clippy::too_many_arguments)]
fn columns(
    peaks: &Peaks,
    sample_rate: f64,
    c: &Clip,
    a: &AudioClip,
    tempo: &TempoMap,
    per_col: f64,
    first: usize,
    last: usize,
) -> Vec<[f32; 2]> {
    let gain = db_to_gain(a.gain_db);
    let frames = peaks.frames() as f64;
    let period = c.loop_len.filter(|l| *l > 0).map(|l| l as f64);
    let (start, end) = (c.start as f64, c.end() as f64);
    let offset = c.offset as f64;
    let mut out = Vec::with_capacity(last - first);
    // The round being played: (content time where it starts, its seconds).
    let mut round = (f64::NAN, 0.0, 0.0, 0.0);
    // Is it the first one, or the last?
    let mut ends = (true, true);
    for i in first..last {
        let t = start + i as f64 * per_col;
        let next = (t + per_col).min(end);
        let content = offset + t - start;
        let shift = period.map_or(0.0, |l| (content / l).floor() * l);
        if round.0 != shift {
            let song = |content: f64| tempo.seconds(content - offset + start);
            let lo = if period.is_some() { shift.max(offset) } else { offset };
            let hi = period.map_or(f64::MAX, |l| shift + l).min(offset + end - start);
            round = (shift, song(shift), song(lo), song(hi));
            ends = (lo <= offset, hi >= offset + end - start);
        }
        let (_, zero, from, to) = round;
        let (s0, s1) = (tempo.seconds(t), tempo.seconds(next).min(to));
        let place = |s: f64| {
            let f = (a.start + (s - zero) * a.rate) * sample_rate;
            if a.reverse { frames - 1.0 - f } else { f }
        };
        let v = peaks.span(place(s0), place(s1.max(s0)));
        // The fades belong to the ends of the clip, not to every round.
        let fade_in = if ends.0 { (s0 - from) / a.fade_in.max(0.001) as f64 } else { 1.0 };
        let fade_out = if ends.1 { (to - s0) / a.fade_out.max(0.001) as f64 } else { 1.0 };
        let k = gain * fade_at(fade_in, fade_out, a.round);
        out.push(v.map(|v| (v * k).clamp(-1.0, 1.0)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_dsp::Sample;
    use innards_song::TempoPoint;

    /// Half a second of ramp from 0 to 1 at 120 bpm is one beat.
    fn ramp() -> Peaks {
        Peaks::new(&Arc::new(Sample::mono("r", 1000.0, (0..500).map(|i| i as f32 / 500.0).collect())))
    }

    fn shown(c: &Clip, a: &AudioClip, n: usize) -> Vec<f32> {
        let tempo = TempoMap::new(&[TempoPoint::new(0, 120.0)]);
        let v = columns(&ramp(), 1000.0, c, a, &tempo, c.len as f64 / n as f64, 0, n);
        v.iter().map(|c| c[1]).collect()
    }

    #[test]
    fn waves_look_like_they_sound() {
        let a = AudioClip { fade_in: 0.0, fade_out: 0.0, ..Default::default() };
        let c = Clip { start: 3 * PPQ, len: 2 * PPQ, ..Default::default() };
        let v = shown(&c, &a, 200);
        assert!((v[50] - 0.51).abs() < 0.02 && v[150] == 0.0, "{} {}", v[50], v[150]);
        let looped = Clip { loop_len: Some(PPQ), ..c.clone() };
        let v = shown(&looped, &a, 200);
        assert!((v[150] - 0.51).abs() < 0.02, "{}", v[150]);
        let v = shown(&c, &AudioClip { rate: 0.5, ..a.clone() }, 200);
        assert!((v[100] - 0.505).abs() < 0.02, "{}", v[100]);
        let v = shown(&c, &AudioClip { reverse: true, gain_db: -6.02, ..a.clone() }, 200);
        assert!((v[25] - 0.375).abs() < 0.02, "{}", v[25]);
        let v = shown(&c, &AudioClip { fade_in: 0.5, ..a }, 200);
        assert!((v[50] - 0.255).abs() < 0.02, "{}", v[50]);
        // A clip whose start was cut off shows the rest.
        let v = shown(&Clip { offset: PPQ / 2, ..c }, &AudioClip { fade_in: 0.0, fade_out: 0.0, ..Default::default() }, 200);
        assert!((v[25] - 0.755).abs() < 0.02, "{}", v[25]);
    }

    #[test]
    fn seen_afar_notes_melt_together() {
        let notes = Arc::new((0..64).map(|i| Note::new(i as f64 * 0.25, 0.2, 60 + (i % 2) as u8, 0.5)).collect::<Vec<_>>());
        let c = Clip { len: 16 * PPQ, content: Content::Notes(notes.clone()), ..Default::default() };
        let mut pic = NotePic::new(&c, &notes);
        assert_eq!(pic.marks.len(), 64);
        assert_eq!(pic.keys, 0b11 << 60);
        assert_eq!(pic.seen_afar(PPQ, false).len(), 2);
        // Hits stay apart, one for every step and sound.
        pic.far = None;
        assert_eq!(pic.seen_afar(PPQ, true).len(), 32);
    }

    #[test]
    fn edges_of_clips() {
        let r = rect(100.0, 50.0, 80.0, 60.0);
        assert_eq!(zone(r, 140.0, 80.0, None, 0.0), Zone::Body);
        assert_eq!(zone(r, 102.0, 80.0, None, 0.0), Zone::Left);
        assert_eq!(zone(r, 178.0, 100.0, None, 0.0), Zone::Right);
        assert_eq!(zone(r, 178.0, 55.0, None, 0.0), Zone::Loop);
        // Tiny clips can still be moved.
        assert_eq!(zone(rect(100.0, 50.0, 6.0, 60.0), 103.0, 80.0, None, 0.0), Zone::Body);
    }
}
