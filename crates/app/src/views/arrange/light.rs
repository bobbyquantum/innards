//! Buses have no clips. Their film is exposed by what they play: wherever
//! the playhead has been, the level stays visible.

use std::collections::HashMap;

use innards_song::{PPQ, Tick, TrackKind};
use innards_ui::theme::Hue;
use innards_ui::{Ui, rect};

use super::layout::{Row, Time};
use crate::desk::Desk;

/// Time covered by one value.
const STEP: Tick = PPQ / 8;

#[derive(Default)]
pub struct Light {
    songs: u64,
    levels: HashMap<u64, Vec<[f32; 2]>>,
    /// Where the playhead was last.
    last: Option<usize>,
}

impl Light {
    /// Call once per frame.
    pub fn listen(&mut self, desk: &Desk) {
        if self.songs != desk.songs {
            *self = Self { songs: desk.songs, ..Self::default() };
        }
        if !desk.playing() {
            self.last = None;
            return;
        }
        let now = (desk.now().max(0.0) as Tick / STEP) as usize;
        // After a jump or at the start there is nothing in between.
        let from = self.last.filter(|l| *l <= now && now - l < 16).map_or(now, |l| (l + 1).min(now));
        let fresh = self.last != Some(now);
        self.last = Some(now);
        for t in desk.p.all_tracks().filter(|t| t.kind == TrackKind::Bus) {
            let v = self.levels.entry(t.id).or_default();
            if v.len() <= now {
                v.resize(now + 1, [0.0; 2]);
            }
            let peak = desk.level(t.id).peak;
            for bin in &mut v[from..=now] {
                let old = if fresh { [0.0; 2] } else { *bin };
                *bin = [old[0].max(peak[0]), old[1].max(peak[1])];
            }
        }
    }

    pub fn draw(&self, ui: &mut Ui, row: &Row, time: &Time, hue: Hue, heard: bool) {
        let Some(v) = self.levels.get(&row.track).filter(|v| !v.is_empty()) else { return };
        let from = ((time.tick(time.x).max(0.0) as Tick / STEP) as usize).min(v.len());
        let to = (time.tick(time.right()).max(0.0) as Tick / STEP + 2).min(v.len() as Tick) as usize;
        if from >= to {
            return;
        }
        // Left above, right below, with quiet things still visible.
        let bend = |x: f32| x.clamp(0.0, 1.0).powf(0.7);
        let k = if heard { 1.0 } else { 0.3 };
        let mut at = from;
        // What wasn't played or was silent stays dark.
        for part in v[from..to].split(|l| l[0].max(l[1]) < 1e-4) {
            if !part.is_empty() {
                let columns: Vec<[f32; 2]> = part.iter().map(|l| [-bend(l[1]), bend(l[0])]).collect();
                let w = time.width(STEP) * columns.len() as f32;
                let r = rect(time.px(at as Tick * STEP), row.main.y + 5.0, w, row.main.h - 10.0);
                ui.p.wave(r, &columns, hue.dim.alpha(0.5 * k), hue.base.alpha(0.6 * k));
            }
            at += part.len() + 1;
        }
    }
}
