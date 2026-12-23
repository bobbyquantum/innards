//! What a drag in progress will do. Nothing is changed before the button is
//! released: the view shows a copy of the project with the gesture applied,
//! so Esc only has to forget it.

use std::collections::BTreeSet;

use innards_song::{MASTER, Marker, Point, Project, Tick};
use innards_ui::Vec2;

use super::ops::{self, Across};
use super::sound;

#[derive(Clone, Debug)]
pub enum Gesture {
    /// Move or copy clips; `lead` is the one under the pointer.
    Move { ids: BTreeSet<u64>, lead: u64, from: f64, by: Tick, across: Across, copy: bool },
    /// Drag the left or right edge; `looped` repeats the content.
    Edge { ids: BTreeSet<u64>, lead: u64, left: bool, looped: bool, from: f64, by: Tick },
    /// The fades of recordings; `lead` is the one whose handle is held.
    Fade { ids: BTreeSet<u64>, lead: u64, out: bool, start: f32, seconds: f32 },
    /// Their level. `from` is the height where the pointer took hold.
    Level { ids: BTreeSet<u64>, lead: u64, from: f32, start: f32, db: f32 },
    /// Make a recording longer or shorter in time.
    Stretch { ids: BTreeSet<u64>, lead: u64, from: f64, by: Tick },
    /// Draw a new clip.
    Draw { track: Option<u64>, a: Tick, b: Tick, from: Tick, hue: f32 },
    /// Sweep over empty space: `from` is time and height in the content.
    Band { from: (f64, f32), to: (f64, f32), before: BTreeSet<u64> },
    /// Loop range, new or changed.
    Loop { part: Part, start: (Tick, Tick), from: f64, now: (Tick, Tick) },
    /// `from` is where the pointer took hold.
    Marker { index: usize, from: f64, tick: Tick },
    Tempo { index: usize, from: f64, tick: Tick },
    Reorder { track: u64, to: usize },
    Height { track: u64, start: f32, from: f32, h: f32 },
    Points { track: u64, lane: usize, edit: PointEdit },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    New,
    Start,
    End,
    All,
}

/// Values are positions 0..1 on the knob.
#[derive(Clone, Debug)]
pub enum PointEdit {
    /// `held` are indices; `lead` is the one under the pointer.
    Move { held: Vec<usize>, lead: usize, from: (f64, f32), by: (Tick, f32) },
    Bend { index: usize, from: f32, start: f32, bend: f32 },
    /// Drawn by hand: (time, value), `last` is where the pointer was.
    Free { drawn: std::collections::BTreeMap<Tick, f32>, last: (f64, f32) },
    /// A new point.
    Add { tick: Tick, unit: f32 },
    /// Stretch values away from `pivot`.
    Scale { held: Vec<usize>, pivot: f32, edge: f32, by: f32 },
    /// Choose points; changes nothing.
    Choose { from: f64, to: f64 },
}

impl Gesture {
    /// Name of the undo step; `None` if it only selects.
    pub fn name(&self) -> Option<&'static str> {
        Some(match self {
            Gesture::Move { copy: true, .. } => "Copy clips",
            Gesture::Move { .. } => "Move clips",
            Gesture::Edge { looped: true, .. } => "Loop clip",
            Gesture::Edge { .. } => "Resize clip",
            Gesture::Fade { out: false, .. } => "Fade in",
            Gesture::Fade { .. } => "Fade out",
            Gesture::Level { .. } => "Change clip level",
            Gesture::Stretch { .. } => "Stretch clip",
            Gesture::Draw { .. } => "Draw clip",
            Gesture::Loop { .. } => "Set loop range",
            Gesture::Marker { .. } => "Move marker",
            Gesture::Tempo { .. } => "Move tempo change",
            Gesture::Reorder { .. } => "Move track",
            Gesture::Height { .. } => "Track height",
            Gesture::Points { edit: PointEdit::Choose { .. }, .. } | Gesture::Band { .. } => return None,
            Gesture::Points { edit: PointEdit::Free { .. }, .. } => "Draw automation",
            Gesture::Points { edit: PointEdit::Add { .. }, .. } => "Add point",
            Gesture::Points { .. } => "Change automation",
        })
    }

    /// Does letting go now change anything?
    pub fn matters(&self, p: &Project) -> bool {
        match self {
            Gesture::Move { by, across, copy, .. } => *by != 0 || *across != Across::Same || *copy,
            Gesture::Edge { by, .. } | Gesture::Stretch { by, .. } => *by != 0,
            Gesture::Fade { start, seconds, .. } => start != seconds,
            Gesture::Level { start, db, .. } => start != db,
            Gesture::Loop { now, start, .. } => now != start && now.1 > now.0,
            Gesture::Marker { index, tick, .. } => p.markers.get(*index).is_some_and(|m| m.tick != *tick),
            Gesture::Tempo { index, tick, .. } => p.tempo.get(*index).is_some_and(|m| m.tick != *tick),
            Gesture::Reorder { track, to } => place_of(p, *track) != Some(*to),
            Gesture::Height { start, h, .. } => start != h,
            Gesture::Points { edit: PointEdit::Move { by, .. }, .. } => *by != (0, 0.0),
            Gesture::Points { edit: PointEdit::Bend { start, bend, .. }, .. } => start != bend,
            Gesture::Points { edit: PointEdit::Scale { by, .. }, .. } => *by != 1.0,
            Gesture::Points { edit: PointEdit::Choose { .. }, .. } | Gesture::Band { .. } => false,
            Gesture::Points { .. } | Gesture::Draw { .. } => true,
        }
    }

    /// Do it. Returns the clips to select, if that changes.
    pub fn apply(&self, p: &mut Project) -> Option<BTreeSet<u64>> {
        match self {
            Gesture::Move { ids, by, across, copy, .. } => return Some(ops::shift(p, ids, *by, *across, *copy)),
            Gesture::Edge { ids, left, looped, by, .. } => {
                if *looped && *by > 0 {
                    ops::make_loop(p, ids);
                }
                ops::resize(p, ids, *left, *by);
            }
            Gesture::Fade { ids, out, seconds, .. } => sound::set_fade(p, ids, *out, *seconds),
            Gesture::Level { ids, start, db, .. } => sound::add_level(p, ids, db - start),
            Gesture::Stretch { lead, by, .. } => sound::stretch_clip(p, *lead, *by, None),
            Gesture::Draw { track, a, b, hue, .. } => return Some([ops::draw_clip(p, *track, *a, *b, *hue)].into()),
            Gesture::Loop { now, .. } if now.1 > now.0 => {
                p.loop_range = *now;
                p.loop_on = true;
            }
            Gesture::Marker { index, tick, .. } => {
                if let Some(m) = p.markers.get_mut(*index) {
                    m.tick = *tick;
                }
            }
            Gesture::Tempo { index, tick, .. } if *index < p.tempo.len() => {
                let q = p.tempo.remove(*index);
                p.tempo.retain(|o| o.tick != *tick);
                p.tempo.push(innards_song::TempoPoint { tick: *tick, ..q });
                p.tempo.sort_by_key(|q| q.tick);
            }
            Gesture::Reorder { track, to } => ops::reorder(p, *track, *to),
            Gesture::Height { track, h, .. } => {
                if let Some(t) = p.track_mut(*track) {
                    t.height = *h;
                }
            }
            Gesture::Points { track, lane, edit } => super::lanes::apply(p, *track, *lane, edit),
            _ => {}
        }
        None
    }

    /// The clips being changed.
    pub fn clips(&self) -> Option<&BTreeSet<u64>> {
        match self {
            Gesture::Move { ids, .. }
            | Gesture::Edge { ids, .. }
            | Gesture::Fade { ids, .. }
            | Gesture::Level { ids, .. }
            | Gesture::Stretch { ids, .. } => Some(ids),
            _ => None,
        }
    }
}

/// Number of a track among its like: tracks or buses.
pub fn place_of(p: &Project, track: u64) -> Option<usize> {
    let bus = ops::is_bus(p.track(track).filter(|t| t.id != MASTER)?);
    p.tracks.iter().filter(|t| ops::is_bus(t) == bus).position(|t| t.id == track)
}

/// Sort markers after an edit.
pub fn sort_markers(m: &mut [Marker]) {
    m.sort_by_key(|m| m.tick);
}

/// Sort points and drop doubles; of two at the same time the later stays.
pub fn sort_points(points: &mut Vec<Point>) {
    points.sort_by_key(|q| q.tick);
    points.reverse();
    points.dedup_by_key(|q| q.tick);
    points.reverse();
}

/// Where the button went down.
#[derive(Clone, Copy, Debug)]
pub struct Press {
    pub at: Vec2,
    pub tick: f64,
    pub shift: bool,
    pub alt: bool,
    pub cmd: bool,
}
