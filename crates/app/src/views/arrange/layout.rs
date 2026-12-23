//! Where everything is: time across, tracks down.

use innards_song::{MASTER, PPQ, Project, Tick, TrackKind};
use innards_ui::widgets::Axis;
use innards_ui::{Rect, rect};

use super::ops::is_bus;

/// The horizontal axis on screen. The axis itself counts quarter notes.
#[derive(Clone, Copy, Debug)]
pub struct Time {
    pub x: f32,
    pub w: f32,
    pub axis: Axis,
}

impl Time {
    pub fn px(&self, t: Tick) -> f32 {
        self.pxf(t as f64)
    }
    pub fn pxf(&self, t: f64) -> f32 {
        self.x + self.axis.px(t / PPQ as f64)
    }
    pub fn tick(&self, x: f32) -> f64 {
        self.axis.at(x - self.x) * PPQ as f64
    }
    /// Width of a stretch of time.
    pub fn width(&self, t: Tick) -> f32 {
        (t as f64 * self.scale()) as f32
    }
    /// Pixels per tick.
    pub fn scale(&self) -> f64 {
        self.axis.scale / PPQ as f64
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    /// First and last visible tick.
    pub fn visible(&self) -> (f64, f64) {
        (self.tick(self.x), self.tick(self.right()))
    }
    pub fn sees(&self, a: Tick, b: Tick) -> bool {
        self.px(b) >= self.x && self.px(a) <= self.right()
    }
}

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

pub const DEFAULT_H: f32 = 72.0;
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
    (60.0 * zoom).round().clamp(38.0, 120.0)
}

impl Layout {
    /// `r` is what is left below the ruler.
    pub fn new(p: &Project, r: Rect, head_w: f32, zoom: f32, scroll: f32) -> Self {
        let mut r = r;
        let lane_h = lane_height(zoom);
        let extra = |id: u64| {
            let t = p.track(id).filter(|t| t.show_automation);
            // With none chosen there is one to choose for.
            t.map_or(0, |t| t.automation.len().max(1))
        };
        let floor_h = track_height(p, MASTER, zoom) + lane_h * extra(MASTER) as f32;
        let floor = r.take_bottom(floor_h.min(r.h * 0.5));
        let mut lanes = r;
        let heads = lanes.take_left(head_w);
        let mut rows = Vec::with_capacity(p.tracks.len() + 1);
        let row = |id: u64, class: Class, y: f32, x: f32, w: f32| {
            let main = rect(x, y, w, track_height(p, id, zoom));
            let lane = |i: usize| rect(x, main.bottom() + lane_h * i as f32, w, lane_h);
            Row { track: id, class, main, lanes: (0..extra(id)).map(lane).collect() }
        };
        let top = r.y - scroll;
        let mut y = top;
        for t in p.tracks.iter().filter(|t| !is_bus(t)) {
            let r = row(t.id, Class::Track, y, lanes.x, lanes.w);
            y = r.bottom();
            rows.push(r);
        }
        let add = rect(r.x, y, r.w, ADD_H);
        y += ADD_H;
        let mut buses = None;
        if p.tracks.iter().any(|t| is_bus(t)) {
            let ids: Vec<u64> = p.tracks.iter().filter(|t| is_bus(t)).map(|t| t.id).collect();
            let need: f32 = ids.iter().map(|t| track_height(p, *t, zoom) + lane_h * extra(*t) as f32).sum();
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
        Self { heads, lanes, floor, rows, add, buses, height: y - top }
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
