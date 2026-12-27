//! A recording of a voice becomes notes, and a singer who performs them just
//! like the person did.
//!
//! What was sung ends up where it can be seen and edited: the notes in a
//! clip, everything between them in two automation lanes. "Pitch bend" is
//! how far the voice is from the notes, "Dynamics" how loud it is.

use std::sync::Arc;

use innards_content::factory;
use innards_dsp::Sample;
use innards_dsp::pitch::notes::{STEP, Singing, SungNote, find_notes, simplify};
use innards_dsp::pitch::scale::Scale;
use innards_dsp::singer::PRESETS;
use innards_engine::Hand;
use innards_song::score::hand_spec;
use innards_song::{Clip, Note, Point, Project, RenderOptions, Target, TempoMap, Tick, Track, TrackKind, render};

/// What a recording is to become.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// A singer with the notes and everything between them.
    Voice,
    /// Just the notes, for any instrument.
    Notes,
}

/// What to listen to.
#[derive(Clone)]
pub enum Recording {
    /// All that a clip plays.
    Clip(Arc<Clip>),
    /// Frames of a sample of the pool, and where to put them.
    Sample { name: String, sample: Arc<Sample>, range: (usize, usize), at: Tick },
}

/// Points of the lanes stay this close to what was sung.
const CENTS: f32 = 0.05;
const DECIBELS: f32 = 0.75;
/// With its own expression at 0 the singer is this much ahead of a drawn
/// curve, in seconds, and the bend takes this long to get to a new value.
/// Measured by `the_voice_comes_back`.
const AHEAD: f64 = 0.020;
const SETTLE: f64 = 0.010;
/// How much of a difference in velocity is left after the compressors.
const TOUCH: f32 = 0.5;

impl Recording {
    /// What people call it.
    pub fn title(&self) -> String {
        match self {
            Recording::Clip(c) if !c.name.is_empty() => c.name.clone(),
            Recording::Clip(_) => "Voice".into(),
            Recording::Sample { name, .. } => crate::parts::sample_name(crate::versions::stem(name)),
        }
    }

    pub fn clip(&self) -> Option<u64> {
        match self {
            Recording::Clip(c) => Some(c.id),
            Recording::Sample { .. } => None,
        }
    }

    /// Listen to it in the song `p`. Takes seconds: not for the interface's
    /// thread.
    pub fn hear(&self, p: &Project) -> Singing {
        let scale = Scale::from_ports(p.key.root as f32, p.key.scale as f32);
        // The first scale has every note, so there is nothing to lean on.
        let scale = Some(scale).filter(|_| p.key.scale > 0);
        match self {
            Recording::Clip(c) => {
                let mut alone = Project { tempo: p.tempo.clone(), signature: p.signature, samples: p.samples.clone(), ..Default::default() };
                let track = alone.add_track("", TrackKind::Audio, 0.0);
                if let Some(t) = alone.track_mut(track) {
                    t.clips.push(Arc::new(Clip { muted: false, ..(**c).clone() }));
                }
                factory::fill(&mut alone);
                let o = RenderOptions { range: Some((c.start, c.end())), tail: 0.0, helpers: 0, ..Default::default() };
                let heard = render(&alone, &o, |_| true);
                find_notes(&middle(&heard.left, &heard.right), heard.sample_rate, scale)
            }
            Recording::Sample { sample, range: (a, b), .. } => {
                let (l, r) = (sample.left(), sample.right());
                let b = (*b).min(l.len());
                let a = (*a).min(b);
                find_notes(&middle(&l[a..b], &r[a..b]), sample.sample_rate, scale)
            }
        }
    }

    /// Start and length in the song. `None` if the clip has gone or has
    /// become another one since.
    fn place(&self, p: &Project, s: &Singing) -> Option<(Tick, Tick)> {
        match self {
            Recording::Clip(c) => {
                let (_, now) = p.clip(c.id)?;
                let same = now.content == c.content && (now.offset, now.len, now.loop_len) == (c.offset, c.len, c.loop_len);
                same.then_some((now.start, now.len))
            }
            Recording::Sample { at, .. } => {
                let end = s.notes.last().map_or(0.0, |n| n.end()) as f64;
                let time = Time::new(p, *at);
                let bar = p.bar();
                Some((*at, (time.tick(end) - at + bar - 1).div_euclid(bar).max(1) * bar))
            }
        }
    }
}

fn middle(l: &[f32], r: &[f32]) -> Vec<f32> {
    l.iter().zip(r).map(|(l, r)| 0.5 * (l + r)).collect()
}

/// Seconds of the recording as ticks of the song.
struct Time {
    map: TempoMap,
    start: f64,
}

impl Time {
    fn new(p: &Project, at: Tick) -> Self {
        let map = p.tempo_map();
        Self { start: map.seconds(at as f64), map }
    }
    fn tick(&self, seconds: f64) -> Tick {
        self.map.tick(self.start + seconds).round() as Tick
    }
}

/// Put what was heard into the song: a new track right below, which plays at
/// the same place. Returns track and clip, or `None` if the recording isn't
/// there any more.
pub fn put(p: &mut Project, of: &Recording, s: &Singing, wanted: Wanted, hue: f32) -> Option<(u64, u64)> {
    let (at, len) = of.place(p, s)?;
    let time = Time::new(p, at);
    let below = of.clip().and_then(|c| p.clip(c)).map(|(t, _)| t.id);
    let title = of.title();
    let track = p.add_track(&title, TrackKind::Instrument, hue);
    if let Some(i) = below.and_then(|b| p.tracks.iter().position(|t| t.id == b)) {
        let mut new = p.tracks.pop()?;
        std::sync::Arc::make_mut(&mut new).group = p.tracks[i].group;
        p.tracks.insert(i + 1, new);
    }
    let notes = s.notes.iter().map(|n| {
        let (from, to) = (time.tick(n.start as f64), time.tick(n.end() as f64));
        Note { start: from - at, len: (to - from).max(1), key: n.key, vel: (n.velocity * 100.0).round() / 100.0, ..Default::default() }
    });
    let notes = notes.filter(|n| n.start < len).collect();
    let clip = p.add_notes(track, at, len, &title, notes);
    match wanted {
        Wanted::Notes => {
            p.set_instrument(track, &innards_devices::patch("tines")?);
        }
        Wanted::Voice => {
            let who = cast(p, track, &s.notes)?;
            let bend = bends(s);
            let loud = loudness(s);
            let t = p.track_mut(track)?;
            t.name = PRESETS[who].name.into();
            let device = t.instrument.as_ref()?.id;
            lay(t, Target::Bend, &bend, &time);
            lay(t, Target::Param { device, name: "dynamics".into() }, &loud, &time);
            t.show_automation = true;
            // The singer takes over; both at once would only be louder.
            of.clip().and_then(|c| p.clip_mut(c)).into_iter().for_each(|c| c.muted = true);
        }
    }
    Some((track, clip))
}

/// Give the track a singer who reaches the notes; returns which.
fn cast(p: &mut Project, track: u64, notes: &[SungNote]) -> Option<usize> {
    let sung: f32 = notes.iter().map(|n| n.len).sum();
    let middle = notes.iter().map(|n| n.key as f32 * n.len).sum::<f32>() / sung.max(1e-6);
    let strain = |i: &usize| {
        let (lo, hi) = PRESETS[*i].range;
        let out: f32 = notes.iter().map(|n| n.len * (lo.saturating_sub(n.key) + n.key.saturating_sub(hi)) as f32).sum();
        10.0 * out / sung.max(1e-6) + (middle - (lo as f32 + hi as f32) / 2.0).abs()
    };
    let who = (0..PRESETS.len()).min_by(|a, b| strain(a).total_cmp(&strain(b)))?;
    let def = innards_devices::find("singer")?;
    let theirs = (def.presets)().into_iter().find(|p| p.params.iter().any(|(k, v)| *k == "voice" && *v == who as f32));
    let id = p.set_instrument(track, &innards_devices::patch("singer")?);
    let key = p.key;
    let d = p.device_mut(id)?;
    crate::parts::dress(d, theirs.as_ref(), key);
    d.params.insert("voice".into(), who as f32);
    // Vibrato and slides are those of the recording.
    d.params.insert("own expression".into(), 0.0);
    Some(who)
}

/// Draw a lane. Before and after what was sung it is at 0, so that notes
/// added there later are left alone.
fn lay(t: &mut Track, target: Target, points: &[(f64, f32)], time: &Time) {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return };
    // The last note has died away by then.
    let gone = last.0 + 0.3;
    let around = [(first.0 - 1e-3, 0.0)].into_iter().chain(points.iter().copied()).chain([(gone, last.1), (gone + 1e-3, 0.0)]);
    let lane = t.lane_mut(target);
    lane.points.clear();
    for (seconds, value) in around {
        // Jumps are two points: never at the same tick.
        let after = lane.points.last().map_or(0, |q| q.tick + 1);
        let tick = time.tick(seconds).max(after);
        lane.points.push(Point { tick, value: (value * 100.0).round() / 100.0, bend: 0.0, hold: false });
    }
}

/// Is a note sung right after the one before, without a break?
fn tied(before: &SungNote, n: &SungNote) -> bool {
    n.start - before.end() < STEP / 2.0
}

fn moments(from: f64, to: f64) -> impl Iterator<Item = f64> {
    let step = STEP as f64;
    let count = ((to - from) / step).floor().max(0.0) as usize;
    (0..count).map(move |i| from + i as f64 * step).chain([to.max(from)])
}

/// How far the voice is from the notes, in semitones, as (seconds, value).
///
/// While the voice slides from one note to the next, the note jumps and the
/// bend jumps back by as much, so that together they slide.
fn bends(s: &Singing) -> Vec<(f64, f32)> {
    let spec = hand_spec(Hand::Bend);
    let sung = |t: f64| s.curve.get((t / STEP as f64).round().max(0.0) as usize).and_then(|p| p.note);
    let mut out: Vec<(f64, f32)> = vec![];
    for (i, n) in s.notes.iter().enumerate() {
        let before = i.checked_sub(1).and_then(|i| s.notes.get(i)).is_some_and(|b| tied(b, n));
        let after = s.notes.get(i + 1);
        let flows = after.is_some_and(|a| tied(n, a));
        let (start, end) = (n.start as f64, n.end() as f64);
        // After a rest the bend has to be there when the note is struck.
        let turn = |n: &SungNote, tied: bool| n.start as f64 - if tied { SETTLE } else { 2.0 * SETTLE };
        let from = turn(n, before).max(0.0);
        let to = after.map_or(end, |a| turn(a, flows)) - 1e-3;
        // At its ends a note is too soft to tell the pitch.
        let edge = 0.012f64.min(0.25 * n.len as f64);
        let lo = if before { f64::MIN } else { start + edge };
        let hi = if flows { f64::MAX } else { end - edge };
        let mut last = moments(start, end).find_map(sung).unwrap_or(n.key as f32);
        let part: Vec<(f64, f32)> = moments(from, to.max(from))
            .map(|t| {
                last = sung((t - AHEAD).clamp(lo, hi)).filter(|x| (x - n.key as f32).abs() < spec.max).unwrap_or(last);
                (t, last - n.key as f32)
            })
            .collect();
        out.extend(simplify(&part, CENTS).into_iter().map(|i| part[i]));
    }
    out
}

/// Loudness along the line in dB, less what the velocity of the notes does.
fn loudness(s: &Singing) -> Vec<(f64, f32)> {
    let level = |t: f64| {
        // Consonants and the beat of the vibrato's partials smoothed over.
        let i = (t / STEP as f64).round().max(0.0) as usize;
        let near = &s.curve[i.saturating_sub(4).min(s.curve.len())..(i + 5).min(s.curve.len())];
        near.iter().map(|p| p.level.max(-40.0)).sum::<f32>() / near.len().max(1) as f32
    };
    let mut all: Vec<(f64, f32)> = vec![];
    for n in &s.notes {
        let (start, end) = (n.start as f64, n.end() as f64);
        // The singer fades in and out by itself.
        let edge = 0.04f64.min(0.3 * n.len as f64);
        let struck = TOUCH * 28.0 * (n.velocity / 0.8).log10();
        all.extend(moments(start, end - 0.001).map(|t| (t, (level(t.clamp(start + edge, end - edge)) - struck).clamp(-24.0, 12.0))));
    }
    simplify(&all, DECIBELS).into_iter().map(|i| all[i]).collect()
}

/// What was made of it, for the person who asked.
pub fn report(p: &Project, of: &Recording, s: &Singing, track: u64, wanted: Wanted) -> String {
    let count = s.notes.len();
    let notes = if count == 1 { "1 note".into() } else { format!("{count} notes") };
    let mut text = match wanted {
        Wanted::Notes => format!("{notes} from “{}”, on a new track", of.title()),
        Wanted::Voice => {
            let who = p.track(track).map_or("The singer", |t| t.name.as_str());
            let muted = if of.clip().is_some() { ". The recording is muted" } else { "" };
            format!("{who} sings the {notes} of “{}”{muted}", of.title())
        }
    };
    let cents = (s.tuning * 100.0).round();
    if cents.abs() >= 15.0 {
        let side = if cents < 0.0 { "low" } else { "high" };
        text += &format!(". It was about {:.0} cents too {side}; the notes are in tune", cents.abs());
    }
    text
}

#[cfg(test)]
mod tests;
