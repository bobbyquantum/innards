//! Hearing parts of a sample, and where the sound is.

use std::sync::Arc;

use innards_dsp::{Sample, sampler};
use innards_ui::Ui;

use super::ops::Range;
use super::subject::Subject;
use crate::desk::Desk;

/// Loops are heard for this long, or twice around.
const LOOPED: f32 = 8.0;

#[derive(Default)]
pub struct Player {
    on: Option<Playing>,
    /// Name of what is heard.
    pub of: String,
}

struct Playing {
    /// Frames of the sample, and since when.
    range: Range,
    looped: Option<Range>,
    left: f64,
    at: f64,
    speed: f64,
    /// Drawn once at the start before the time counts.
    fresh: bool,
}

impl Player {
    pub fn is_on(&self) -> bool {
        self.on.is_some()
    }

    pub fn stop(&mut self, desk: &Desk) {
        if self.on.take().is_some() {
            desk.studio.audition(None);
        }
    }

    /// Play a range as it would sound in the song. With `looped`, go round
    /// there for a while on the way.
    pub fn play(&mut self, desk: &Desk, s: &Subject, range: Range, looped: Option<Range>) {
        let looped = looped.filter(|l| l.0 < l.1 && range.0 < l.1);
        let mut part = piece(&s.sample, range, looped);
        let (rate, gain) = s.clip.as_ref().map_or((1.0, 0.0), |c| (c.audio.rate, c.audio.gain_db));
        if s.clip.as_ref().is_some_and(|c| c.audio.reverse) {
            part.channels.iter_mut().for_each(|c| c.reverse());
        }
        let gain = innards_dsp::math::db_to_gain(gain);
        part.channels.iter_mut().flatten().for_each(|x| *x *= gain);
        // Against clicks at the ends.
        sampler::fade(&mut part, 48, 96);
        part.sample_rate *= rate as f32;
        let speed = part.sample_rate as f64;
        let left = part.len() as f64 / speed;
        self.of = s.name.clone();
        self.on = Some(Playing { range, looped, left, at: 0.0, speed, fresh: true });
        desk.studio.audition(Some(Arc::new(part)));
    }

    pub fn update(&mut self, ui: &mut Ui, _desk: &Desk) {
        let Some(p) = &mut self.on else { return };
        if !std::mem::take(&mut p.fresh) {
            p.at += ui.dt() as f64;
        }
        if p.at >= p.left {
            self.on = None;
        }
        ui.request_redraw();
    }

    /// The frame that sounds now.
    pub fn position(&self, s: &Subject) -> Option<f64> {
        let p = self.on.as_ref().filter(|_| self.of == s.name)?;
        let gone = p.at * p.speed;
        if s.clip.as_ref().is_some_and(|c| c.audio.reverse) {
            return Some(p.range.1 as f64 - gone);
        }
        let mut at = p.range.0 as f64 + gone;
        if let Some((a, b)) = p.looped.filter(|l| at >= l.1 as f64) {
            at = a as f64 + (at - a as f64) % (b - a) as f64;
        }
        Some(at)
    }
}

fn piece(s: &Sample, (a, b): Range, looped: Option<Range>) -> Sample {
    let cut = |c: &Vec<f32>| match looped {
        None => c[a..b].to_vec(),
        Some((l0, l1)) => {
            let rounds = ((LOOPED * s.sample_rate) as usize / (l1 - l0)).clamp(1, 2000);
            let mut out = c[a..l1].to_vec();
            (0..rounds).for_each(|_| out.extend_from_slice(&c[l0..l1]));
            out
        }
    };
    Sample { channels: s.channels.iter().map(cut).collect(), sample_rate: s.sample_rate, ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loops_go_round() {
        let s = Sample::mono("a", 100.0, (0..100).map(|i| i as f32).collect());
        let p = piece(&s, (10, 100), Some((20, 30)));
        assert_eq!(&p.left()[..25], (10..30).chain(20..25).map(|i| i as f32).collect::<Vec<_>>());
        assert_eq!(p.len(), 20 + 80 * 10);
        assert_eq!(piece(&s, (10, 15), None).len(), 5);
    }
}
