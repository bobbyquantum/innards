//! Where everything is: time across, tracks down.

use innards_song::{MASTER, Project, TrackKind};
use innards_ui::{Rect, rect};

use super::ops::is_bus;
pub use crate::parts::lanes::Time;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Track,
    Bus,
    Master,
}

/// A track on screen, in window coordinates.
#[derive(Clone, Debug)]
pub struct Row {
    pub track: u64,
    pub class: Class,
    /// Clips; as high as the track's head.
    pub main: Rect,
    /// Automation below it.
    pub lanes: Vec<Rect>,
}

impl Row {
    pub fn bottom(&self) -> f32 {
        self.lanes.last().map_or(self.main.bottom(), |l| l.bottom())
    }
    /// Track and automation, over the whole width.
    pub fn all(&self) -> Rect {
        rect(self.main.x, self.main.y, self.main.w, self.bottom() - self.main.y)
    }
    /// The part right of the heads where a clip of this track is drawn.
    pub fn body(&self) -> Rect {
        rect(self.main.x, self.main.y + 3.0, self.main.w, self.main.h - 6.0)
    }
}

/// The title of a group of tracks. Folded, it stands for all of them.
#[derive(Clone, Copy, Debug)]
pub struct GroupRow {
    pub id: u64,
    pub main: Rect,
    /// Where its last track ends.
    pub bottom: f32,
    pub folded: bool,
}

pub const DEFAULT_H: f32 = 72.0;
/// Title of a group that is open.
const GROUP_H: f32 = 28.0;
/// Heads of tracks in a group stand this much further right.
pub const INDENT: f32 = 7.0;
const MASTER_H: f32 = 52.0;
/// Height of the row that adds tracks.
pub const ADD_H: f32 = 40.0;
/// Title above the buses.
pub const BUS_TITLE: f32 = 22.0;
/// Lowest track that can still be used.
const LEAST_H: f32 = 22.0;

#[derive(Clone, Debug, Default)]
pub struct Layout {
    /// Track heads, all heights.
    pub heads: Rect,
    /// The scrolling part right of the heads.
    pub lanes: Rect,
    /// The master's row, always visible.
    pub floor: Rect,
    /// Tracks, buses, then the master.
    pub rows: Vec<Row>,
    pub groups: Vec<GroupRow>,
    /// The row that adds tracks.
    pub add: Rect,
    /// The title of the buses, if there are any.
    pub buses: Option<Rect>,
    /// Height of everything that scrolls.
    pub height: f32,
}

/// Height of a track at a vertical zoom.
pub fn track_height(p: &Project, id: u64, zoom: f32) -> f32 {
    let Some(t) = p.track(id) else { return DEFAULT_H };
    let own = t.height > 0.0;
    let h = match t.kind {
        _ if id == MASTER => return if own { t.height } else { MASTER_H }.clamp(36.0, 160.0),
        TrackKind::Bus => (if own { t.height } else { DEFAULT_H }) * BUS_SHARE,
        _ if own => t.height,
        _ => DEFAULT_H,
    };
    (h * zoom).round().max(LEAST_H)
}

/// Buses are lower than tracks of the same height setting.
pub const BUS_SHARE: f32 = 0.65;

fn lane_height(zoom: f32) -> f32 {
    (64.0 * zoom).round().clamp(46.0, 120.0)
}
/// A folded lane.
pub const SLIM: f32 = 18.0;

/// Heights of the lanes shown below a track.
fn lane_heights(p: &Project, id: u64, zoom: f32) -> Vec<f32> {
    let full = lane_height(zoom);
    match p.track(id).filter(|t| t.show_automation) {
        None => vec![],
        // With none chosen there is one to choose for.
        Some(t) if t.automation.is_empty() => vec![full],
        Some(t) => t.automation.iter().map(|l| if l.folded { SLIM } else { full }).collect(),
    }
}

impl Layout {
    /// `r` is what is left below the ruler.
    pub fn new(p: &Project, r: Rect, head_w: f32, zoom: f32, scroll: f32) -> Self {
        let mut r = r;
        let extra = |id: u64| lane_heights(p, id, zoom).iter().sum::<f32>();
        let floor_h = track_height(p, MASTER, zoom) + extra(MASTER);
        let floor = r.take_bottom(floor_h.min(r.h * 0.5));
        let mut lanes = r;
        let heads = lanes.take_left(head_w);
        let mut rows = Vec::with_capacity(p.tracks.len() + 1);
        let row = |id: u64, class: Class, y: f32, x: f32, w: f32| {
            let main = rect(x, y, w, track_height(p, id, zoom));
            let mut below = main.bottom();
            let lane = |h: f32| {
                below += h;
                rect(x, below - h, w, h)
            };
            Row { track: id, class, main, lanes: lane_heights(p, id, zoom).into_iter().map(lane).collect() }
        };
        let top = r.y - scroll;
        let mut y = top;
        let mut groups: Vec<GroupRow> = Vec::new();
        for t in p.tracks.iter().filter(|t| !is_bus(t)) {
            if let Some(g) = t.group.and_then(|g| p.group(g)) {
                if groups.last().is_none_or(|l| l.id != g.id) {
                    // Folded, each track in it still needs a line of its own.
                    let least = (p.members(g.id).count() as f32 * 5.0 + 8.0).clamp(34.0, 68.0);
                    let h = if g.folded { (DEFAULT_H * 0.75 * zoom).round().max(least) } else { GROUP_H };
                    groups.push(GroupRow { id: g.id, main: rect(lanes.x, y, lanes.w, h), bottom: y + h, folded: g.folded });
                    y += h;
                }
                if g.folded {
                    continue;
                }
            }
            let r = row(t.id, Class::Track, y, lanes.x, lanes.w);
            y = r.bottom();
            if let Some(g) = groups.last_mut().filter(|g| Some(g.id) == t.group) {
                g.bottom = y;
            }
            rows.push(r);
        }
        let add = rect(r.x, y, r.w, ADD_H);
        y += ADD_H;
        let mut buses = None;
        if p.tracks.iter().any(|t| is_bus(t)) {
            let ids: Vec<u64> = p.tracks.iter().filter(|t| is_bus(t)).map(|t| t.id).collect();
            let need: f32 = ids.iter().map(|t| track_height(p, *t, zoom) + extra(*t)).sum();
            // With room to spare they sit at the bottom, next to the master.
            y = y.max(r.bottom() - need - BUS_TITLE);
            buses = Some(rect(r.x, y, r.w, BUS_TITLE));
            y += BUS_TITLE;
            for id in ids {
                let r = row(id, Class::Bus, y, lanes.x, lanes.w);
                y = r.bottom();
                rows.push(r);
            }
        }
        rows.push(row(MASTER, Class::Master, floor.y, lanes.x, lanes.w));
        Self { heads, lanes, floor, rows, groups, add, buses, height: y - top }
    }

    pub fn row(&self, track: u64) -> Option<&Row> {
        self.rows.iter().find(|r| r.track == track)
    }

    /// The row at a height, automation included.
    pub fn row_at(&self, y: f32) -> Option<&Row> {
        let floor = self.rows.last().filter(|_| y >= self.floor.y);
        floor.or_else(|| self.rows.iter().find(|r| r.class != Class::Master && y >= r.main.y && y < r.bottom()))
    }

    /// How far down one can scroll.
    pub fn depth(&self) -> f32 {
        (self.height - self.lanes.h).max(0.0)
    }

    /// Everything to the right of the heads, the master included.
    pub fn stage(&self) -> Rect {
        rect(self.lanes.x, self.lanes.y, self.lanes.w, self.floor.bottom() - self.lanes.y)
    }
}
