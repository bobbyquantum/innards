//! The pitch of a voice or a solo instrument, drawn over the notes.

use std::sync::Arc;

use innards_dsp::Sample;
use innards_dsp::pitch::{PitchPoint, track_pitch};
use innards_song::{Key, note_name};
use innards_ui::theme::{self, Hue};
use innards_ui::{Align, Color, Rect, Ui, Vec2, rect, vec2};

use super::facts::mono;
use super::jobs::{Job, Poll};

#[derive(Default)]
pub struct Curve {
    of: Option<Arc<Sample>>,
    points: Arc<Vec<PitchPoint>>,
    job: Option<Job<Vec<PitchPoint>>>,
    /// Lowest and highest note, with room around them.
    span: (f32, f32),
    /// Average distance from the nearest note of the key, in cents.
    pub off: f32,
}

/// Width of the margin with the names of the notes.
pub const MARGIN: f32 = 32.0;

/// The nearest note that belongs to the key.
pub fn target(note: f32, key: Key) -> f32 {
    let near = (-6..=6).map(|d| note.round() + d as f32).filter(|n| (0.0..=127.0).contains(n) && key.contains(*n as u8));
    near.min_by(|a, b| (a - note).abs().total_cmp(&(b - note).abs())).unwrap_or(note.round())
}

impl Curve {
    pub fn update(&mut self, ui: &mut Ui, s: &Arc<Sample>, key: Key, patient: bool) {
        if !self.of.as_ref().is_some_and(|o| Arc::ptr_eq(o, s)) {
            self.of = Some(s.clone());
            self.points = Arc::default();
            let s = s.clone();
            self.job = Some(Job::new(ui.waker(), ui.time(), move || track_pitch(&mono(&s), s.sample_rate)));
        }
        let Some(job) = &mut self.job else { return };
        match job.poll(patient) {
            Poll::Working => return,
            Poll::Failed => {}
            Poll::Done(p) => self.points = Arc::new(p),
        }
        self.job = None;
        let sung = || self.points.iter().filter(|p| p.voiced);
        let (lo, hi) = sung().fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p.note), h.max(p.note)));
        let half = ((hi - lo) / 2.0 + 1.5).max(5.0);
        let middle = if lo > hi { 63.0 } else { (lo + hi) / 2.0 };
        self.span = (middle - half, middle + half);
        let off: f32 = sung().map(|p| (p.note - target(p.note, key)).abs() * 100.0).sum();
        self.off = off / sung().count().max(1) as f32;
    }

    pub fn working(&self) -> bool {
        self.job.is_some()
    }
    pub fn is_empty(&self) -> bool {
        self.job.is_none() && !self.points.iter().any(|p| p.voiced)
    }

    fn y(&self, r: Rect, note: f32) -> f32 {
        r.bottom() - (note - self.span.0) / (self.span.1 - self.span.0) * r.h
    }

    /// Pitch at a time in the sample.
    pub fn at(&self, seconds: f32) -> Option<f32> {
        let i = self.points.partition_point(|p| p.time < seconds);
        self.points.get(i).filter(|p| p.voiced && (p.time - seconds).abs() < 0.02).map(|p| p.note)
    }

    /// Rows for the notes; those of the song's key are brighter.
    pub fn grid(&self, ui: &mut Ui, r: Rect, key: Key) {
        let hair = ui.p.hair();
        let row = r.h / (self.span.1 - self.span.0);
        for k in self.span.0.ceil() as i32..=self.span.1.floor() as i32 {
            let y = self.y(r, k as f32);
            let inside = key.contains(k.clamp(0, 127) as u8);
            let root = (k - key.root as i32).rem_euclid(12) == 0;
            let body = rect(r.x, y - row / 2.0, r.w, row).intersect(r);
            if inside {
                ui.p.fill(body, 0.0, theme::BONE.alpha(if root { 0.045 } else { 0.02 }));
                ui.p.hline(r.x, r.right(), y, hair, theme::EDGE.alpha(if root { 1.0 } else { 0.6 }));
            }
        }
    }

    /// Names of the notes, in a margin beside the picture.
    pub fn names(&self, ui: &mut Ui, r: Rect, key: Key) {
        let hair = ui.p.hair();
        let row = r.h / (self.span.1 - self.span.0);
        ui.p.vline(r.right() - hair, r.y, r.bottom(), hair, theme::EDGE);
        for k in self.span.0.ceil() as i32..=self.span.1.floor() as i32 {
            let inside = key.contains(k.clamp(0, 127) as u8);
            let root = (k - key.root as i32).rem_euclid(12) == 0;
            let at = rect(r.x + 6.0, self.y(r, k as f32) - 7.0, r.w - 6.0, 14.0);
            if (row > 11.0 || (inside && row > 7.0) || root) && at.y > r.y && at.bottom() < r.bottom() {
                let color = if inside { theme::BONE_DIM } else { theme::BONE_FAINT };
                ui.p.text_in(at, Align::Left, &note_name(k.clamp(0, 127) as u8), &theme::number().size(10.0).color(color));
            }
        }
    }

    /// The curve. `x` leads from seconds of the sample to pixels. Where it
    /// strays from the key's notes it takes the colour of a warning.
    pub fn draw(&self, ui: &mut Ui, r: Rect, key: Key, hue: Hue, x: impl Fn(f64) -> f32) {
        let mut line: Vec<Vec2> = vec![];
        let mut colors: Vec<Color> = vec![];
        let mut last = 0.0;
        let mut flush = |line: &mut Vec<Vec2>, colors: &mut Vec<Color>| {
            if line.len() > 1 {
                ui.p.with_glow(0.8, |p| p.polyline_colored(line, colors, 2.25));
            }
            line.clear();
            colors.clear();
        };
        let loudest = self.points.iter().fold(1e-6f32, |m, p| m.max(p.level));
        for p in self.points.iter() {
            let at = x(p.time as f64);
            let seen = p.voiced && at > r.x - 20.0 && at < r.right() + 20.0;
            // A leap is a new note, not a line.
            if !seen || (p.note - last).abs() > 1.5 {
                flush(&mut line, &mut colors);
            }
            last = p.note;
            if !seen || line.last().is_some_and(|l: &Vec2| (l.x - at).abs() < 0.75) {
                continue;
            }
            let astray = ((p.note - target(p.note, key)).abs() * 100.0 - 12.0) / 38.0;
            let color = hue.bright.mix(theme::WARN, astray.clamp(0.0, 1.0));
            line.push(vec2(at, self.y(r, p.note)));
            colors.push(color.alpha(0.35 + 0.65 * (p.level / loudest).sqrt()));
        }
        flush(&mut line, &mut colors);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_are_in_the_key() {
        let minor = Key { root: 9, scale: 2 };
        assert!(minor.contains(69));
        assert_eq!(target(69.3, minor), 69.0);
        let inside = target(68.1, minor);
        assert!(minor.contains(inside as u8) && (inside - 68.1).abs() < 1.2);
    }
}
