//! What audio clips have more than others: handles on the clip itself for
//! its fades, its level and its length in time.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use innards_dsp::Sample;
use innards_dsp::pitch::stretch;
use innards_song::{AudioClip, Clip, Content, Project, TempoMap, Tick};
use innards_ui::theme::{self, Hue};
use innards_ui::{Rect, Ui, Vec2, rect, vec2};

use super::clips::{Look, Zone};
use super::ops;
use crate::parts::jobs::{Job, Poll};
use crate::desk::Desk;

/// How much longer or shorter one pull can make a clip.
const STRETCH: std::ops::RangeInclusive<f64> = 0.25..=4.0;
pub const LEVEL: std::ops::RangeInclusive<f32> = -36.0..=24.0;
/// Level per pixel.
const DB: f32 = 0.2;
const HANDLE: f32 = 4.0;

/// Where the handles of an audio clip are, in window coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Handles {
    pub fade_in: Vec2,
    pub fade_out: Vec2,
    /// Not on short clips.
    pub level: Option<Vec2>,
}

impl Handles {
    /// `r` is the clip, `wave` the part of it with the waveform and `seen`
    /// from where to where the view reaches.
    pub fn new(c: &Clip, tempo: &TempoMap, scale: f64, r: Rect, wave: Rect, seen: (f32, f32)) -> Option<Self> {
        let Content::Audio(a) = &c.content else { return None };
        if r.w < 40.0 || wave.h < 18.0 {
            return None;
        }
        let (i, o) = fade_lengths(c, a, tempo);
        let px = |ticks: f64| (ticks * scale) as f32;
        // Beside the edges, which have a use of their own, and never past
        // each other.
        let gap = 11.0;
        let left = (r.x + px(i).max(gap)).min(r.right() - 2.0 * gap);
        let right = (r.right() - px(o).max(gap)).max(left + gap).min(r.right() - gap);
        let (a, b) = (left.max(seen.0) + 26.0, right.min(seen.1) - 26.0);
        let y = wave.y;
        Some(Self { fade_in: vec2(left, y), fade_out: vec2(right, y), level: (b > a).then(|| vec2((a + b) * 0.5, y)) })
    }

    pub fn zone(&self, at: Vec2, slack: f32) -> Option<Zone> {
        let near = |h: Vec2| at.distance(h) < 7.5 + slack;
        if near(self.fade_in) {
            return Some(Zone::FadeIn);
        }
        if near(self.fade_out) {
            return Some(Zone::FadeOut);
        }
        let h = self.level?;
        ((at.x - h.x).abs() < 14.0 + slack * 0.5 && (at.y - h.y).abs() < 6.0 + slack).then_some(Zone::Level)
    }

    fn at(&self, z: Zone) -> Option<Vec2> {
        match z {
            Zone::FadeIn => Some(self.fade_in),
            Zone::FadeOut => Some(self.fade_out),
            Zone::Level => self.level,
            _ => None,
        }
    }
}

/// Fades in ticks.
fn fade_lengths(c: &Clip, a: &AudioClip, tempo: &TempoMap) -> (f64, f64) {
    let (start, end) = (c.start as f64, c.end() as f64);
    let i = tempo.tick(tempo.seconds(start) + a.fade_in as f64) - start;
    let o = end - tempo.tick(tempo.seconds(end) - a.fade_out as f64);
    (i.min(c.len as f64), o.min(c.len as f64))
}

/// What the fades take away lies in the dark, under a line.
pub fn fades(ui: &mut Ui, tempo: &TempoMap, c: &Clip, a: &AudioClip, scale: f64, r: Rect) {
    let (i, o) = fade_lengths(c, a, tempo);
    let mut side = |edge: f32, by: f32| {
        // Shorter ones only keep the ends from clicking.
        if by.abs() < 4.0 {
            return;
        }
        let (top, low) = (vec2(edge + by, r.y), vec2(edge, r.bottom()));
        ui.p.polygon(&[vec2(edge, r.y), top, low], theme::FILM.alpha(0.5));
        ui.p.line(low, top, (1.0, theme::BONE.alpha(0.45)));
    };
    side(r.x, (i * scale) as f32);
    side(r.right(), -(o * scale) as f32);
}

/// The handles, while the pointer is on the clip.
pub fn handles(ui: &mut Ui, h: &Handles, z: Zone, look: &Look) {
    let paint = |on: bool| if on { theme::BONE } else { theme::BONE_DIM };
    if let Some(at) = h.level {
        let on = z == Zone::Level;
        let grip = Rect::from_center(at, 22.0, if on { 4.0 } else { 3.0 });
        ui.p.plate(grip.inset(-1.5), 3.0, theme::FILM.alpha(0.8), 0.0, theme::FILM);
        ui.p.fill(grip, 1.5, paint(on));
    }
    for (at, zone) in [(h.fade_in, Zone::FadeIn), (h.fade_out, Zone::FadeOut)] {
        let on = z == zone;
        ui.p.disc(at, if on { HANDLE + 1.0 } else { HANDLE }, look.hue.ink, 1.5, paint(on));
    }
}

/// Being stretched right now.
pub fn busy(ui: &mut Ui, r: Rect, hue: Hue) {
    innards_ui::widgets::progress(ui, rect(r.x + 6.0, r.bottom() - 8.0, r.w - 12.0, 6.0), None, hue);
}

/// What a handle would do, or what it is set to.
pub fn says(a: &AudioClip, z: Zone) -> Option<String> {
    Some(match z {
        Zone::FadeIn => format!("Fade in  {}", seconds_text(a.fade_in)),
        Zone::FadeOut => format!("Fade out  {}", seconds_text(a.fade_out)),
        Zone::Level => format!("Level  {}", db_text(a.gain_db)),
        Zone::Stretch => "Stretch".into(),
        _ => return None,
    })
}

fn seconds_text(s: f32) -> String {
    if s < 0.9995 { format!("{:.0} ms", s * 1000.0) } else { format!("{s:.2} s") }
}

fn db_text(db: f32) -> String {
    match (db * 10.0).round() / 10.0 {
        0.0 => "0 dB".into(),
        v if v < 0.0 => format!("−{:.1} dB", -v),
        v => format!("+{v:.1} dB"),
    }
}

fn change(p: &mut Project, ids: &BTreeSet<u64>, f: impl Fn(&mut AudioClip)) {
    for id in ids {
        if let Some(Content::Audio(a)) = p.clip_mut(*id).map(|c| &mut c.content) {
            f(a);
        }
    }
}

pub fn set_fade(p: &mut Project, ids: &BTreeSet<u64>, out: bool, seconds: f32) {
    let map = p.tempo_map();
    for (_, c) in ops::clips(p, ids) {
        let long = (map.seconds(c.end() as f64) - map.seconds(c.start as f64)) as f32;
        change(p, &[c.id].into(), |a| {
            // The other fade stays as it is.
            let room = (long - if out { a.fade_in } else { a.fade_out }).max(0.0);
            *(if out { &mut a.fade_out } else { &mut a.fade_in }) = seconds.clamp(0.0, room);
        });
    }
}

/// The fade that ends, or begins, at `tick`.
pub fn fade_to(map: &TempoMap, c: &Clip, out: bool, tick: f64) -> f32 {
    let at = map.seconds(tick.clamp(c.start as f64, c.end() as f64));
    let edge = map.seconds(if out { c.end() } else { c.start } as f64);
    (at - edge).abs() as f32
}

pub fn add_level(p: &mut Project, ids: &BTreeSet<u64>, by: f32) {
    change(p, ids, |a| a.gain_db = (a.gain_db + by).clamp(*LEVEL.start(), *LEVEL.end()));
}

pub fn set_level(p: &mut Project, ids: &BTreeSet<u64>, db: f32) {
    change(p, ids, |a| a.gain_db = db);
}

/// Level after pulling the grip up by `px`. Holds on at 0 dB, where nothing
/// is changed.
pub fn pulled(start: f32, px: f32) -> f32 {
    let v = start + px * DB;
    let v = if start != 0.0 && v.abs() < 0.8 || v.abs() < 0.3 { 0.0 } else { v };
    ((v * 10.0).round() / 10.0).clamp(*LEVEL.start(), *LEVEL.end())
}

/// How far the end can be pulled.
pub fn pull_limit(c: &Clip, by: Tick) -> Tick {
    let at = |k: f64| (c.len as f64 * k).round() as Tick - c.len;
    by.clamp(at(*STRETCH.start()), at(*STRETCH.end()))
}

/// The end moves by `by` ticks and all of the sound in the clip with it.
/// With the name of a stretched sample, and where the clip begins in it, that
/// is what is played; without, the old one runs slower or faster, which looks
/// the same.
pub fn stretch_clip(p: &mut Project, id: u64, by: Tick, made: Option<(&str, f64)>) {
    let Some(ratio) = ratio(p, id, by) else { return };
    let Some((track, mut c)) = p.clip(id).map(|(t, c)| (t.id, (**c).clone())) else { return };
    let k = (c.len + by) as f64 / c.len as f64;
    let longer = |t: Tick| (t as f64 * k).round() as Tick;
    (c.len, c.offset, c.loop_len) = (c.len + by, longer(c.offset), c.loop_len.map(longer));
    if let Content::Audio(a) = &mut c.content {
        match made {
            Some((name, start)) => (a.sample, a.start) = (name.into(), start),
            None => a.rate /= ratio,
        }
    }
    let mine: BTreeSet<u64> = [id].into();
    ops::remove(p, &mine);
    ops::lay(p, track, c, &mine);
}

/// How much more time the clip takes if its end moves.
pub fn ratio(p: &Project, id: u64, by: Tick) -> Option<f64> {
    let (_, c) = p.clip(id)?;
    let map = p.tempo_map();
    let at = |t: Tick| map.seconds(t as f64);
    let (start, old, new) = (at(c.start), at(c.end()), at(c.end() + by));
    (old > start && new > start).then(|| (new - start) / (old - start))
}

/// Seconds around what a clip plays that are stretched along with it, so that
/// its ends can still be pulled.
const MARGIN: f64 = 2.0;

/// The part of a sound that a clip needs, and where the clip begins in it.
struct Part {
    from: usize,
    to: usize,
    start: f64,
}

impl Part {
    /// `seconds` of `of` from `start` on, as played, with what is around them.
    /// Out of a long recording that is far less to stretch and to keep.
    fn new(of: &Sample, start: f64, seconds: f64, reverse: bool) -> Self {
        let (rate, n) = (of.sample_rate as f64, of.len());
        let frame = |s: f64| ((s * rate).max(0.0) as usize).min(n);
        let (a, b) = (frame((start - MARGIN).floor()), frame((start + seconds + MARGIN).ceil()));
        if b <= a || (b - a) * 4 > n * 3 {
            return Self { from: 0, to: n, start };
        }
        let (from, to) = if reverse { (n - b, n - a) } else { (a, b) };
        Self { from, to, start: start - a as f64 / rate }
    }

    fn of(&self, s: &Arc<Sample>) -> Arc<Sample> {
        if (self.from, self.to) == (0, s.len()) {
            return s.clone();
        }
        let channels = s.channels.iter().map(|c| c[self.from..self.to].to_vec()).collect();
        let slices = s.slices.iter().filter(|m| (self.from..self.to).contains(m)).map(|m| m - self.from).collect();
        let looped = s.loop_points.filter(|l| l.0 >= self.from && l.1 <= self.to).map(|l| (l.0 - self.from, l.1 - self.from));
        Arc::new(Sample { name: s.name.clone(), channels, slices, loop_points: looped, ..**s })
    }
}

/// A clip whose sound is being made longer or shorter.
pub struct Stretching {
    id: u64,
    /// As it was at the start: if it changes meanwhile, nothing comes of it.
    clip: Arc<Clip>,
    by: Tick,
    /// Where the clip will begin in the new sample.
    start: f64,
    /// What the new sample is made from, and how much longer it will be.
    source: (Arc<Sample>, f64),
    job: Job<Sample>,
}

/// Stretches sounds in the background. Sounds stretched before are made anew
/// from what they were at first, so that they don't wear out.
#[derive(Default)]
pub struct Stretcher {
    now: Option<Stretching>,
    made: HashMap<String, (Arc<Sample>, f64)>,
}

impl Stretcher {
    pub fn begin(&mut self, ui: &Ui, desk: &Desk, id: u64, by: Tick) {
        let Some((_, clip)) = desk.p.clip(id) else { return };
        let Content::Audio(a) = &clip.content else { return };
        let (Some(sample), Some(k)) = (desk.p.samples.get(&a.sample), ratio(&desk.p, id, by)) else { return };
        let (first, before) = self.made.get(&a.sample).cloned().unwrap_or((sample.clone(), 1.0));
        let map = desk.p.tempo_map();
        let end = clip.start + clip.loop_len.filter(|l| *l > 0).unwrap_or(clip.len);
        let seconds = (map.seconds(end as f64) - map.seconds(clip.start as f64)) * a.rate;
        let part = Part::new(&first, a.start / before, seconds / before, a.reverse);
        let (first, time) = (part.of(&first), before * k);
        let from = first.clone();
        let job = Job::new(ui.waker(), ui.time(), move || stretch(&from, time, 0.0));
        self.now = Some(Stretching { id, clip: clip.clone(), by, start: part.start * time, source: (first, time), job });
    }

    /// Take over what is ready.
    pub fn poll(&mut self, ui: &mut Ui, desk: &mut Desk) {
        let Some(s) = &mut self.now else { return };
        if !desk.p.clip(s.id).is_some_and(|(_, c)| Arc::ptr_eq(c, &s.clip)) {
            self.now = None;
            return;
        }
        let new = match s.job.poll(desk.is_offline()) {
            Poll::Working => return,
            Poll::Done(new) => new,
            Poll::Failed => {
                self.now = None;
                return desk.complain("This clip could not be stretched");
            }
        };
        let Some(Stretching { id, clip, by, start, source, .. }) = self.now.take() else { return };
        let Content::Audio(a) = &clip.content else { return };
        let name = desk.edit_sample("Stretch clip", &a.sample, Some(id), new, |p, name| stretch_clip(p, id, by, Some((name, start))));
        self.made.insert(name, source);
        ui.request_redraw();
    }

    /// Give up. True if there was something to give up.
    pub fn stop(&mut self) -> bool {
        self.now.take().is_some()
    }

    pub fn is_on(&self, clip: u64) -> bool {
        self.now.as_ref().is_some_and(|s| s.id == clip)
    }

    /// Show the clip as it will be.
    pub fn preview(&self, p: &mut Project) {
        if let Some(s) = &self.now {
            stretch_clip(p, s.id, s.by, None);
        }
    }
}

/// Where the value of a handle is written: above it.
pub fn flag_place(h: &Handles, z: Zone, r: Rect) -> Vec2 {
    h.at(z).unwrap_or(vec2(r.right(), r.y))
}
