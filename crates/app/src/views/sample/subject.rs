//! What is being looked at: a sample of the pool, alone or through the
//! window that a clip opens on it.
//!
//! The view counts in frames *as played*: a reversed clip runs from the end
//! of its sample to the start. [`Subject::flip`] leads there and back.

use std::sync::Arc;

use innards_dsp::Sample;
use innards_song::{AudioClip, Clip, Content, PPQ, Project, TempoMap, Tick};
use innards_ui::theme::{self, Hue};

use super::ops::Range;
use crate::desk::Desk;
use crate::parts::hue_of;
use crate::versions;

#[derive(Clone, Debug, PartialEq)]
pub enum Which {
    Pool(String),
    Clip(u64),
}

/// A clip's part of its sample.
#[derive(Clone, Debug)]
pub struct Window {
    pub id: u64,
    pub name: String,
    /// Frames as played.
    pub from: f64,
    pub to: f64,
    /// The window repeats inside the clip.
    pub repeats: bool,
    pub audio: AudioClip,
    /// Where the clip begins, in the song's seconds.
    pub start: f64,
    pub seconds: f64,
}

pub struct Subject {
    pub name: String,
    pub sample: Arc<Sample>,
    pub clip: Option<Window>,
    pub hue: Hue,
    /// Beats per minute where it plays, or of the song.
    pub song_bpm: f64,
}

fn parts(c: &Clip) -> Option<&AudioClip> {
    match &c.content {
        Content::Audio(a) => Some(a),
        Content::Notes(_) => None,
    }
}

/// Seconds of the content before the clip's start.
fn hidden(map: &TempoMap, c: &Clip) -> f64 {
    if c.loop_len.is_some() { 0.0 } else { map.seconds(c.start as f64) - map.seconds((c.start - c.offset) as f64) }
}

fn ticks(map: &TempoMap, from: Tick, seconds: f64) -> Tick {
    (map.tick(map.seconds(from as f64) + seconds).round() as Tick - from).max(1)
}

impl Subject {
    pub fn find(desk: &Desk, which: &Which) -> Option<Self> {
        let p = &desk.p;
        match which {
            Which::Pool(name) => {
                let sample = p.samples.get(name)?.clone();
                let user = p.all_tracks().find(|t| t.clips.iter().filter_map(|c| parts(c)).any(|a| a.sample == *name));
                let hue = theme::hue(user.map_or(0.5, |t| t.hue));
                Some(Self { name: name.clone(), sample, clip: None, hue, song_bpm: p.tempo_map().bpm_at(desk.cursor as f64) })
            }
            Which::Clip(id) => {
                let (t, c) = p.clip(*id)?;
                let a = parts(c)?;
                let sample = p.samples.get(&a.sample)?.clone();
                let map = p.tempo_map();
                let sr = sample.sample_rate as f64;
                let from = a.start + hidden(&map, c) * a.rate;
                let start = map.seconds(c.start as f64);
                let len = c.loop_len.unwrap_or(c.len);
                let seconds = map.seconds((c.start + len) as f64) - start;
                let window = Window {
                    id: *id,
                    name: c.name.clone(),
                    from: from * sr,
                    to: (from + seconds * a.rate) * sr,
                    repeats: c.loop_len.is_some(),
                    audio: a.clone(),
                    start,
                    seconds: map.seconds((c.start + c.len) as f64) - start,
                };
                Some(Self { name: a.sample.clone(), sample, clip: Some(window), hue: hue_of(t), song_bpm: map.bpm_at(c.start as f64) })
            }
        }
    }

    pub fn len(&self) -> usize {
        self.sample.len()
    }
    pub fn rate(&self) -> f64 {
        self.sample.sample_rate as f64
    }
    fn reversed(&self) -> bool {
        self.clip.as_ref().is_some_and(|c| c.audio.reverse)
    }
    /// Position in the sample ↔ position as played.
    pub fn flip(&self, x: f64) -> f64 {
        if self.reversed() { self.len() as f64 - x } else { x }
    }
    /// A range of the sample as played.
    pub fn flip_range(&self, r: Range) -> (f64, f64) {
        let (a, b) = (self.flip(r.0 as f64), self.flip(r.1 as f64));
        (a.min(b), a.max(b))
    }
    /// The nearest frame boundary of the sample to a position as played.
    pub fn frame(&self, x: f64) -> usize {
        self.flip(x).round().clamp(0.0, self.len() as f64) as usize
    }
    pub fn id(&self) -> Option<u64> {
        self.clip.as_ref().map(|c| c.id)
    }
    /// What the user calls it.
    pub fn title(&self) -> String {
        match &self.clip {
            Some(c) if !c.name.is_empty() => c.name.clone(),
            _ => crate::parts::sample_name(&self.name),
        }
    }
    /// A short name for things made from it.
    pub fn stem(&self) -> &str {
        versions::stem(&self.name)
    }
    /// Frames per beat, if the sample has a tempo.
    pub fn beat(&self) -> Option<f64> {
        self.sample.bpm.filter(|b| *b > 1.0).map(|b| self.rate() * 60.0 / b as f64)
    }
}

/// Let a clip show the frames `from` to `to` (as played) of its sample. Its
/// start in the song stays where it is.
pub fn set_window(p: &mut Project, id: u64, from: f64, to: f64) {
    let map = p.tempo_map();
    let Some((c, a)) = p.clip(id).and_then(|(_, c)| Some((c.clone(), parts(c)?.clone()))) else { return };
    let Some(sr) = p.samples.get(&a.sample).map(|s| s.sample_rate as f64) else { return };
    let rate = a.rate.max(1e-3);
    let Some(clip) = p.clip_mut(id) else { return };
    if let Content::Audio(a) = &mut clip.content {
        a.start = from / sr;
    }
    let len = ticks(&map, c.start, (to - from) / sr / rate);
    match &mut clip.loop_len {
        Some(l) => {
            // Repeats begin at the window's start from now on.
            *l = len;
            clip.offset = clip.offset.rem_euclid(len);
        }
        None => (clip.offset, clip.len) = (0, len),
    }
}

/// Let clips play backwards what they play forwards, and the other way round.
pub fn reverse(p: &mut Project, id: u64) {
    let map = p.tempo_map();
    let Some(c) = p.clip(id).map(|c| c.1.clone()) else { return };
    let Some(a) = parts(&c) else { return };
    let Some(all) = p.samples.get(&a.sample).map(|s| s.len() as f64 / s.sample_rate as f64) else { return };
    let from = a.start + hidden(&map, &c) * a.rate;
    let end = c.start + c.loop_len.unwrap_or(c.len);
    let long = (map.seconds(end as f64) - map.seconds(c.start as f64)) * a.rate;
    let Some(clip) = p.clip_mut(id) else { return };
    if c.loop_len.is_none() {
        clip.offset = 0;
    }
    if let Content::Audio(a) = &mut clip.content {
        // The place in a sound that is turned around is counted from its end.
        (a.start, a.reverse) = (all - from - long, !a.reverse);
    }
}

/// Like [`set_window`], after the sound took on the song's tempo: a clip that
/// lasts whole beats goes on lasting them.
pub fn fit_window(p: &mut Project, id: u64, from: f64, to: f64) {
    let map = p.tempo_map();
    let Some((c, a)) = p.clip(id).and_then(|(_, c)| Some((c, parts(c)?))) else { return };
    let len = c.loop_len.unwrap_or(c.len);
    let Some(sr) = p.samples.get(&a.sample).map(|s| s.sample_rate as f64) else { return };
    let seconds = map.seconds((c.start + len) as f64) - map.seconds(c.start as f64);
    let to = if len % PPQ == 0 { from + seconds * a.rate * sr } else { to };
    set_window(p, id, from, to);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;

    fn hats() -> (Desk, u64) {
        let mut desk = Desk::offline();
        desk.open(fixture::song(), None);
        let id = desk.p.tracks[3].clips[0].id;
        (desk, id)
    }

    #[test]
    fn windows_go_in_and_out() {
        let (mut desk, id) = hats();
        for (rate, reverse, looped, offset) in [(1.0, false, false, 0), (0.5, true, false, 480), (2.0, false, true, 0)] {
            let c = desk.p.clip_mut(id).expect("clip");
            c.offset = offset;
            c.loop_len = looped.then_some(1920);
            let Content::Audio(a) = &mut c.content else { panic!("audio") };
            (a.rate, a.reverse) = (rate, reverse);
            set_window(&mut desk.p, id, 6000.0, 30_000.0);
            let s = Subject::find(&desk, &Which::Clip(id)).expect("there");
            let w = s.clip.as_ref().expect("clip");
            assert!((w.from - 6000.0).abs() < 1.0 && (w.to - 30_000.0).abs() < 30.0, "{} {}", w.from, w.to);
            assert_eq!(s.flip(s.flip(123.0)), 123.0);
        }
    }

    #[test]
    fn backwards_is_the_same_part_backwards() {
        let (mut desk, id) = hats();
        for looped in [false, true] {
            let c = desk.p.clip_mut(id).expect("clip");
            c.loop_len = looped.then_some(1920);
            set_window(&mut desk.p, id, 6000.0, 30_000.0);
            let before = desk.p.clone();
            let seen = |desk: &Desk| {
                let s = Subject::find(desk, &Which::Clip(id)).expect("there");
                let w = s.clip.as_ref().expect("clip");
                (s.flip(w.from).min(s.flip(w.to)).round(), s.flip(w.from).max(s.flip(w.to)).round(), w.audio.reverse)
            };
            let (a, b, _) = seen(&desk);
            let len = desk.p.clip(id).expect("clip").1.len;
            reverse(&mut desk.p, id);
            assert_eq!((seen(&desk), desk.p.clip(id).expect("clip").1.len), ((a, b, true), len));
            reverse(&mut desk.p, id);
            assert_eq!(seen(&desk), (a, b, false));
            desk.p = before;
        }
    }

    #[test]
    fn missing_things_are_nothing() {
        let (desk, _) = hats();
        assert!(Subject::find(&desk, &Which::Clip(99_999)).is_none());
        assert!(Subject::find(&desk, &Which::Pool("nothing".into())).is_none());
    }
}
