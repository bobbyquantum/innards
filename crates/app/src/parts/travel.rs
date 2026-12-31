//! The way into things and out of them again, as one move.

use innards_ui::widgets::Dive;
use innards_ui::{Rect, ease_out_expo};

use crate::desk::{Desk, Place};

const DIVE_SECONDS: f64 = 0.34;

/// The way through the depths as last seen, and the move being animated.
#[derive(Default)]
pub struct Travel {
    moves: u64,
    /// Places from the top down, each with the rectangle it was opened from.
    way: Vec<(Place, Rect)>,
    moving: Option<Move>,
}

#[derive(Clone)]
struct Move {
    outer: Place,
    inner: Place,
    from: Rect,
    inward: bool,
    since: f64,
}

impl Travel {
    /// Skip the transition in progress.
    pub fn arrive(&mut self) {
        self.moving = None;
    }

    pub fn update(&mut self, desk: &mut Desk, stage: Rect, now: f64) {
        if self.way.is_empty() {
            self.way = desk.depth().iter().map(|p| (p.clone(), middle(stage))).collect();
        }
        if desk.moves == self.moves {
            return;
        }
        self.moves = desk.moves;
        let from = desk.dive_from.take().unwrap_or(middle(stage));
        let new = desk.depth();
        let shared = new.iter().zip(&self.way).take_while(|(a, b)| **a == b.0).count();
        let old = self.way.last().map(|w| w.0.clone()).unwrap_or(Place::Home);
        let here = desk.place().clone();
        self.moving = if shared == new.len() {
            let (_, from) = self.way.get(shared).cloned().unwrap_or((Place::Home, from));
            Some(Move { outer: here, inner: old, from, inward: false, since: now })
        } else {
            Some(Move { outer: old, inner: here, from, inward: true, since: now })
        };
        self.way.truncate(shared);
        self.way.extend(new[shared..].iter().map(|p| (p.clone(), from)));
    }

    /// The transition to draw now, if any.
    pub fn moment(&mut self, stage: Rect, now: f64) -> Option<(Dive, Place, Place)> {
        let m = self.moving.as_ref()?;
        let done = ((now - m.since) / DIVE_SECONDS) as f32;
        if done >= 1.0 {
            self.moving = None;
            return None;
        }
        let e = ease_out_expo(done);
        let t = if m.inward { e } else { 1.0 - e };
        Some((Dive { from: m.from, to: stage, t }, m.outer.clone(), m.inner.clone()))
    }
}

fn middle(stage: Rect) -> Rect {
    stage.centered(stage.w * 0.6, stage.h * 0.6)
}
