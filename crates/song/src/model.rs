//! What a song is made of.
//!
//! Musical time is integer ticks, [`PPQ`] per quarter note. Everything that
//! can be selected, automated or routed has a project-unique `u64` id.
//! Tracks, clips and note lists sit behind `Arc`s: clone a [`Project`] for an
//! undo step, use the `*_mut` accessors to edit (copy on write).

use std::collections::BTreeMap;
use std::sync::Arc;

use innards_dsp::{Sample, SamplePool};
use innards_engine::graph::Origin;
use innards_engine::{NodeKind, ParamSpec, Patch, Prim, VoiceMode};
use serde::{Deserialize, Serialize};

use crate::links::Control;
use crate::tempo::{TempoMap, TempoPoint};

pub type Tick = i64;
/// Ticks per quarter note.
pub const PPQ: Tick = 960;

/// Quarter notes → ticks.
pub fn beats(b: f64) -> Tick {
    (b * PPQ as f64).round() as Tick
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub name: String,
    pub artist: String,
    /// Free text shown on the start screen.
    pub notes: String,
    pub tempo: Vec<TempoPoint>,
    /// Beats per bar, beat unit.
    pub signature: (u8, u8),
    pub key: Key,
    pub loop_on: bool,
    pub loop_range: (Tick, Tick),
    pub markers: Vec<Marker>,
    /// Where an export ends, if not as soon as nothing is heard any more after
    /// the last clip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<Tick>,
    pub tracks: Vec<Arc<Track>>,
    /// See [`Track::group`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
    /// The master channel: a bus with no output.
    pub master: Arc<Track>,
    /// Places kept at hand; see [`crate::pins`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<crate::pins::Pin>,
    #[serde(skip)]
    pub samples: SamplePool,
    /// Samples the file mentions that couldn't be found.
    #[serde(skip)]
    pub missing: Vec<crate::file::SampleDef>,
    /// The innards that saved the file it came from; empty for new songs and
    /// those from before 0.9.
    #[serde(skip)]
    pub made_with: String,
    pub next_id: u64,
    /// Whose the sounds are that came from others, by their names.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub whose: BTreeMap<String, Vec<Origin>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    /// 0 = C … 11 = B
    pub root: u8,
    /// Index into [`SCALES`].
    pub scale: u8,
}

/// (name, semitones above the root)
pub const SCALES: &[(&str, &[u8])] = &[
    ("chromatic", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
    ("major", &[0, 2, 4, 5, 7, 9, 11]),
    ("minor", &[0, 2, 3, 5, 7, 8, 10]),
    ("harmonic minor", &[0, 2, 3, 5, 7, 8, 11]),
    ("melodic minor", &[0, 2, 3, 5, 7, 9, 11]),
    ("dorian", &[0, 2, 3, 5, 7, 9, 10]),
    ("phrygian", &[0, 1, 3, 5, 7, 8, 10]),
    ("lydian", &[0, 2, 4, 6, 7, 9, 11]),
    ("mixolydian", &[0, 2, 4, 5, 7, 9, 10]),
    ("major pentatonic", &[0, 2, 4, 7, 9]),
    ("minor pentatonic", &[0, 3, 5, 7, 10]),
    ("blues", &[0, 3, 5, 6, 7, 10]),
    ("whole tone", &[0, 2, 4, 6, 8, 10]),
];

impl Key {
    pub fn contains(&self, key: u8) -> bool {
        let pc = (key as i32 - self.root as i32).rem_euclid(12) as u8;
        SCALES.get(self.scale as usize).is_none_or(|s| s.1.contains(&pc))
    }
    pub fn name(&self) -> String {
        let scale = SCALES.get(self.scale as usize).map_or("", |s| s.0);
        format!("{} {scale}", self.spell(self.root))
    }

    /// A pitch class as musicians write it in this key: G♯ in A minor, but
    /// A♭ in C minor.
    pub fn spell(&self, pc: u8) -> &'static str {
        // Fifths from C along the line … B♭ F C G D …, where every name has a
        // place of its own.
        let fifths = |pc: u8| pc as i32 % 12 * 7 % 12;
        let has = |step: u8| SCALES.get(self.scale as usize).is_some_and(|s| s.1.contains(&step));
        let minor = has(3) && !has(4);
        let bend = if minor { 3 } else { 0 };
        // The spelling of the root that needs fewer signs; both need six in
        // F♯ major and E♭ minor.
        let root = fifths(self.root);
        let signs = root - bend;
        let root = if signs > 6 || signs == 6 && minor { root - 12 } else { root };
        // What lies outside the scale is mostly a leading note or borrowed
        // from the parallel key.
        let low = root - if minor { 6 } else { 4 };
        let at = low + (fifths(pc) - low).rem_euclid(12);
        // No E♯♯ or B♭♭.
        let at = if at > 11 { at - 12 } else if at < -8 { at + 12 } else { at };
        const LINE: [&str; 20] =
            ["F♭", "C♭", "G♭", "D♭", "A♭", "E♭", "B♭", "F", "C", "G", "D", "A", "E", "B", "F♯", "C♯", "G♯", "D♯", "A♯", "E♯"];
        LINE[(at + 8) as usize]
    }

    /// 68 → "G♯4" in A minor.
    pub fn note_name(&self, key: u8) -> String {
        let name = self.spell(key % 12);
        // C♭ belongs to the octave above it.
        let octave = key as i32 / 12 - if name == "C♭" { 0 } else { 1 };
        format!("{name}{octave}")
    }
}

pub const NOTE_NAMES: [&str; 12] =
    ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];

/// 60 → "C4"
pub fn note_name(key: u8) -> String {
    format!("{}{}", NOTE_NAMES[key as usize % 12], key as i32 / 12 - 1)
}

/// A name as people see it: with a capital, without the dots of ids. Presets,
/// samples and knobs are known by lower-case names, which stay as they are in
/// files and code.
pub fn proper_name(id: &str) -> String {
    let spaced = |c: char| if matches!(c, '.' | '_') { ' ' } else { c };
    // "No. 3" and "1.5" keep their dots.
    let is_id = !id.contains(' ') && id.starts_with(|c: char| c.is_ascii_lowercase());
    let mut c = id.chars().map(|c| if is_id { spaced(c) } else { c });
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub tick: Tick,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    /// Notes → an instrument.
    #[default]
    Instrument,
    /// Audio clips.
    Audio,
    /// A group or effect return: hears other tracks.
    Bus,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub id: u64,
    pub name: String,
    /// 0..1, see the design doc.
    pub hue: f32,
    pub kind: TrackKind,
    pub instrument: Option<Device>,
    /// Effects, in signal order.
    pub inserts: Vec<Device>,
    pub strip: Strip,
    /// Bus to play into; `None` = master.
    pub output: Option<u64>,
    pub sends: Vec<Send>,
    pub clips: Vec<Arc<Clip>>,
    pub automation: Vec<Lane>,
    /// Lane height in the arrangement, logical pixels.
    pub height: f32,
    pub show_automation: bool,
    /// It was turned into audio: while it is muted its devices are off and
    /// cost nothing.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub resting: bool,
    /// Volume, pan and sends that a controller moves; see [`crate::links`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<(Target, Control)>,
    /// The [`Group`] it is shown in. Those of a group are next to each other.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<u64>,
}

/// Tracks that are shown together under one name, and can be folded away.
/// What one hears doesn't go by it: that is what buses are for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub id: u64,
    pub name: String,
    pub hue: f32,
    pub folded: bool,
}

impl Track {
    /// This device is not to run now.
    pub(crate) fn is_off(&self, d: &Device) -> bool {
        d.bypass || (self.resting && self.strip.mute)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Strip {
    pub gain_db: f32,
    /// −1..1
    pub pan: f32,
    /// 0 = mono, 1 = as is, 2 = extra wide
    pub width: f32,
    pub mute: bool,
    pub solo: bool,
}

impl Default for Strip {
    fn default() -> Self {
        Self { gain_db: 0.0, pan: 0.0, width: 1.0, mute: false, solo: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Send {
    /// Target bus.
    pub to: u64,
    pub gain_db: f32,
    /// Taken before the fader.
    #[serde(default)]
    pub pre: bool,
}

/// An instance of a patch with its knob settings.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Device {
    pub id: u64,
    pub name: String,
    #[serde(with = "crate::file::patch_ref")]
    pub patch: Arc<Patch>,
    /// Knobs that aren't at their default.
    #[serde(default)]
    pub params: BTreeMap<String, f32>,
    #[serde(default)]
    pub voice: VoiceMode,
    #[serde(default)]
    pub bypass: bool,
    /// Track whose signal feeds the `side l` / `side r` inputs.
    #[serde(default)]
    pub sidechain: Option<u64>,
    #[serde(default)]
    pub preset: Option<String>,
    /// Knobs that a controller moves, by name; see [`crate::links`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub links: BTreeMap<String, Control>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Clip {
    pub id: u64,
    pub start: Tick,
    pub len: Tick,
    /// Where in the content the clip begins.
    pub offset: Tick,
    /// Content repeats with this period (from content time 0).
    pub loop_len: Option<Tick>,
    pub name: String,
    pub muted: bool,
    /// Semitones, notes only.
    pub transpose: i8,
    pub content: Content,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Content {
    /// Shared between copies until one is edited.
    Notes(Arc<Vec<Note>>),
    Audio(AudioClip),
}

impl Default for Content {
    fn default() -> Self {
        Content::Notes(Arc::default())
    }
}

impl Default for Clip {
    fn default() -> Self {
        Self {
            id: 0,
            start: 0,
            len: 4 * PPQ,
            offset: 0,
            loop_len: None,
            name: String::new(),
            muted: false,
            transpose: 0,
            content: Content::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    /// Relative to the clip's content.
    pub start: Tick,
    pub len: Tick,
    pub key: u8,
    /// 0..1
    pub vel: f32,
    /// Bend from the previous note instead of striking.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub slide: bool,
    /// Stays on the page but doesn't sound.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub muted: bool,
    /// Word or syllable for singing instruments; `-` holds the vowel.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub lyric: String,
}

impl Default for Note {
    fn default() -> Self {
        Self { start: 0, len: PPQ / 4, key: 60, vel: 0.8, slide: false, muted: false, lyric: String::new() }
    }
}

impl Note {
    /// Times in quarter notes.
    pub fn new(start: f64, len: f64, key: u8, vel: f32) -> Self {
        Self { start: beats(start), len: beats(len).max(1), key, vel, ..Default::default() }
    }
    pub fn slide(mut self) -> Self {
        self.slide = true;
        self
    }
    pub fn lyric(mut self, l: &str) -> Self {
        self.lyric = l.into();
        self
    }
    pub fn end(&self) -> Tick {
        self.start + self.len
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioClip {
    /// Name in the project's sample pool.
    pub sample: String,
    /// Seconds into the sample where content time 0 lies.
    pub start: f64,
    pub gain_db: f32,
    /// Seconds.
    pub fade_in: f32,
    pub fade_out: f32,
    /// Playback speed (2 = octave up, half as long). To stretch without
    /// changing pitch, make a stretched sample.
    pub rate: f64,
    pub reverse: bool,
    /// The fades (in, out) keep the power even instead of the level: right
    /// for going over from one sound to another.
    #[serde(skip_serializing_if = "is_straight")]
    pub round: (bool, bool),
}

fn is_straight(round: &(bool, bool)) -> bool {
    *round == (false, false)
}

/// Loudness between two fades, 0..1: `begun` and `left` are the shares of the
/// fade in that is over and of the fade out that is still to come.
pub fn fade_at(begun: f64, left: f64, round: (bool, bool)) -> f32 {
    let bend = |x: f64, on: bool| if on { (x.clamp(0.0, 1.0) * std::f64::consts::FRAC_PI_2).sin() } else { x };
    bend(begun, round.0).min(bend(left, round.1)).clamp(0.0, 1.0) as f32
}

impl Default for AudioClip {
    fn default() -> Self {
        Self {
            sample: String::new(),
            start: 0.0,
            gain_db: 0.0,
            fade_in: 0.003,
            fade_out: 0.01,
            rate: 1.0,
            reverse: false,
            round: (false, false),
        }
    }
}

/// What an automation lane moves.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Target {
    /// Fader, in dB.
    Gain,
    Pan,
    /// Send level in dB, by position in [`Track::sends`].
    Send(usize),
    /// Mod wheel of the track's instrument, 0..1.
    Wheel,
    /// Pitch bend in semitones.
    Bend,
    /// Pressure on the keys, 0..1.
    Pressure,
    /// A knob, in its own units.
    Param { device: u64, name: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    pub target: Target,
    pub points: Vec<Point>,
    #[serde(default)]
    pub off: bool,
    /// Shown as a slim strip in the arrangement.
    #[serde(default)]
    pub folded: bool,
    /// Where movement without a pause is divided into blocks, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cuts: Vec<Tick>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub tick: Tick,
    pub value: f32,
    /// Shape towards the next point: 0 straight, ±1 strongly curved.
    #[serde(default)]
    pub bend: f32,
    /// Hold until the next point, then jump.
    #[serde(default)]
    pub hold: bool,
}

impl Point {
    pub fn new(beat: f64, value: f32) -> Self {
        Self { tick: beats(beat), value, bend: 0.0, hold: false }
    }
}

// ---- editing ---------------------------------------------------------------

impl Default for Project {
    fn default() -> Self {
        Self {
            name: "Untitled".into(),
            artist: String::new(),
            notes: String::new(),
            tempo: vec![TempoPoint::new(0, 120.0)],
            signature: (4, 4),
            key: Key { root: 0, scale: 0 },
            loop_on: false,
            loop_range: (0, 16 * PPQ),
            markers: Vec::new(),
            ends_at: None,
            tracks: Vec::new(),
            groups: Vec::new(),
            master: Arc::new(Track {
                id: MASTER,
                name: "Master".into(),
                kind: TrackKind::Bus,
                ..Default::default()
            }),
            pins: Vec::new(),
            samples: SamplePool::default(),
            missing: Vec::new(),
            made_with: String::new(),
            next_id: MASTER + 1,
            whose: BTreeMap::new(),
        }
    }
}

/// Id of the master track.
pub const MASTER: u64 = 1;

impl Project {
    /// Take a sound out of the pool, with what is known about it.
    pub fn drop_sound(&mut self, name: &str) {
        self.samples.remove(name);
        self.whose.remove(name);
    }

    /// These sounds were missing and have been found.
    pub fn found(&mut self, sounds: &[Arc<Sample>]) {
        for s in sounds.iter().filter(|s| self.missing.iter().any(|d| d.name == s.name)) {
            if self.samples.get(&s.name).is_none() {
                self.samples.insert(s.name.clone(), s.clone());
            }
        }
        self.missing.retain(|d| !sounds.iter().any(|s| s.name == d.name));
    }

    pub fn new(name: &str, bpm: f64) -> Self {
        Self {
            name: name.into(),
            tempo: vec![TempoPoint::new(0, bpm)],
            ..Default::default()
        }
    }

    pub fn fresh_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn tempo_map(&self) -> TempoMap {
        TempoMap::new(&self.tempo)
    }

    /// Ticks per bar.
    pub fn bar(&self) -> Tick {
        4 * PPQ * self.signature.0.max(1) as Tick / self.signature.1.max(1) as Tick
    }

    /// End of the last clip.
    pub fn end(&self) -> Tick {
        self.tracks.iter().flat_map(|t| &t.clips).map(|c| c.end()).max().unwrap_or(0)
    }

    /// The end that somebody has set, or else that of the last clip.
    pub fn finish(&self) -> Tick {
        self.ends_at.unwrap_or(self.end())
    }

    pub fn group(&self, id: u64) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// The tracks of a group, from top to bottom.
    pub fn members(&self, group: u64) -> impl Iterator<Item = &Arc<Track>> {
        self.tracks.iter().filter(move |t| t.group == Some(group))
    }

    /// Is it out of sight, in a group that is folded?
    pub fn is_hidden(&self, t: &Track) -> bool {
        t.group.and_then(|g| self.group(g)).is_some_and(|g| g.folded)
    }

    /// Bring the tracks of each group together, where its first one is, and
    /// forget groups without any. Buses are in none.
    pub fn tidy_groups(&mut self) {
        if self.groups.is_empty() && self.tracks.iter().all(|t| t.group.is_none()) {
            return;
        }
        let known: Vec<u64> = self.groups.iter().map(|g| g.id).collect();
        for t in &mut self.tracks {
            if t.group.is_some_and(|g| t.kind == TrackKind::Bus || !known.contains(&g)) {
                Arc::make_mut(t).group = None;
            }
        }
        let mut done: Vec<Arc<Track>> = Vec::with_capacity(self.tracks.len());
        for t in std::mem::take(&mut self.tracks) {
            match done.iter().rposition(|o| t.group.is_some() && o.group == t.group) {
                Some(i) => done.insert(i + 1, t),
                None => done.push(t),
            }
        }
        self.tracks = done;
        let tracks = &self.tracks;
        self.groups.retain(|g| tracks.iter().any(|t| t.group == Some(g.id)));
    }

    pub fn add_track(&mut self, name: &str, kind: TrackKind, hue: f32) -> u64 {
        let id = self.fresh_id();
        self.tracks.push(Arc::new(Track {
            id,
            name: name.into(),
            hue,
            kind,
            height: 72.0,
            ..Default::default()
        }));
        id
    }

    /// Any track by id, including the master.
    pub fn track(&self, id: u64) -> Option<&Arc<Track>> {
        if id == MASTER {
            return Some(&self.master);
        }
        self.tracks.iter().find(|t| t.id == id)
    }

    /// Copy-on-write access to a track.
    pub fn track_mut(&mut self, id: u64) -> Option<&mut Track> {
        if id == MASTER {
            return Some(Arc::make_mut(&mut self.master));
        }
        self.tracks.iter_mut().find(|t| t.id == id).map(Arc::make_mut)
    }

    /// Make a project from a file safe to work with, whatever was in it:
    /// numbers that are numbers, times and ids that can be calculated with.
    pub fn repair(&mut self) {
        let fix = |t: &mut Tick| *t = (*t).clamp(-FAR, FAR);
        self.tempo.retain(|t| t.bpm.is_finite());
        for t in &mut self.tempo {
            fix(&mut t.tick);
            t.bpm = t.bpm.clamp(SLOWEST, FASTEST);
        }
        if self.tempo.is_empty() {
            self.tempo.push(TempoPoint::new(0, 120.0));
        }
        self.signature = (self.signature.0.max(1), self.signature.1.max(1));
        fix(&mut self.loop_range.0);
        fix(&mut self.loop_range.1);
        self.markers.iter_mut().for_each(|m| fix(&mut m.tick));
        self.ends_at = self.ends_at.filter(|t| *t > 0).map(|t| t.min(FAR));
        Arc::make_mut(&mut self.master).id = MASTER;
        let mut seen = std::collections::HashSet::from([MASTER]);
        self.tracks.retain(|t| seen.insert(t.id));
        for t in self.tracks.iter_mut().chain([&mut self.master]) {
            Arc::make_mut(t).repair();
        }
        self.groups.retain(|g| seen.insert(g.id));
        for g in self.groups.iter_mut().filter(|g| !g.hue.is_finite()) {
            g.hue = 0.0;
        }
        self.tidy_groups();
        let ids = self.all_tracks().flat_map(|t| {
            [t.id].into_iter().chain(t.devices().map(|d| d.id)).chain(t.clips.iter().map(|c| c.id))
        });
        let ids = ids.chain(self.groups.iter().map(|g| g.id));
        let last = ids.max().unwrap_or(MASTER);
        self.next_id = self.next_id.max(last.saturating_add(1));
    }

    /// Remove a track and everything that refers to it.
    pub fn remove_track(&mut self, id: u64) {
        self.tracks.retain(|t| t.id != id);
        let ids: Vec<u64> = self.tracks.iter().map(|t| t.id).chain([MASTER]).collect();
        for t in ids {
            let refers = self.track(t).is_some_and(|t| {
                t.output == Some(id)
                    || t.sends.iter().any(|s| s.to == id)
                    || t.devices().any(|d| d.sidechain == Some(id))
            });
            if refers && let Some(t) = self.track_mut(t) {
                if t.output == Some(id) {
                    t.output = None;
                }
                while let Some(i) = t.sends.iter().position(|s| s.to == id) {
                    t.remove_send(i);
                }
                for d in t.instrument.iter_mut().chain(&mut t.inserts) {
                    if d.sidechain == Some(id) {
                        d.sidechain = None;
                    }
                }
            }
        }
    }

    /// Every track followed by the master.
    pub fn all_tracks(&self) -> impl Iterator<Item = &Arc<Track>> {
        self.tracks.iter().chain([&self.master])
    }

    /// Every device in the song, the master's included.
    pub fn devices(&self) -> impl Iterator<Item = &Device> {
        self.all_tracks().flat_map(|t| t.devices())
    }
    /// The device with this id and the track it is on.
    pub fn device(&self, id: u64) -> Option<(&Arc<Track>, &Device)> {
        self.all_tracks().find_map(|t| t.devices().find(|d| d.id == id).map(|d| (t, d)))
    }

    pub fn device_mut(&mut self, id: u64) -> Option<&mut Device> {
        let track = self.device(id)?.0.id;
        let t = self.track_mut(track)?;
        t.instrument.iter_mut().chain(&mut t.inserts).find(|d| d.id == id)
    }

    /// Create a device from a patch, ready to put on a track.
    pub fn make_device(&mut self, patch: &Arc<Patch>) -> Device {
        Device::new(self.fresh_id(), patch.clone())
    }

    /// Put an instrument on a track; returns the device id.
    pub fn set_instrument(&mut self, track: u64, patch: &Arc<Patch>) -> u64 {
        let d = self.make_device(patch);
        let id = d.id;
        if let Some(t) = self.track_mut(track) {
            t.instrument = Some(d);
        }
        id
    }

    /// Append an effect to a track (or the master); returns the device id.
    pub fn add_insert(&mut self, track: u64, patch: &Arc<Patch>) -> u64 {
        let d = self.make_device(patch);
        let id = d.id;
        if let Some(t) = self.track_mut(track) {
            t.inserts.push(d);
        }
        id
    }

    /// Add a note clip; times in ticks. Returns the clip id.
    pub fn add_notes(&mut self, track: u64, start: Tick, len: Tick, name: &str, notes: Vec<Note>) -> u64 {
        let id = self.fresh_id();
        let clip = Clip {
            id,
            start,
            len,
            name: name.into(),
            content: Content::Notes(Arc::new(notes)),
            ..Default::default()
        };
        if let Some(t) = self.track_mut(track) {
            t.clips.push(Arc::new(clip));
        }
        id
    }

    pub fn clip(&self, id: u64) -> Option<(&Arc<Track>, &Arc<Clip>)> {
        self.tracks.iter().find_map(|t| t.clips.iter().find(|c| c.id == id).map(|c| (t, c)))
    }

    pub fn clip_mut(&mut self, id: u64) -> Option<&mut Clip> {
        let track = self.clip(id)?.0.id;
        self.track_mut(track)?.clips.iter_mut().find(|c| c.id == id).map(Arc::make_mut)
    }

    /// Bus ids that `from` may play into without creating a loop.
    pub fn valid_outputs(&self, from: u64) -> Vec<u64> {
        self.tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Bus && t.id != from && !self.reaches(t.id, from, 0))
            .map(|t| t.id)
            .collect()
    }

    fn reaches(&self, from: u64, to: u64, depth: usize) -> bool {
        if from == to {
            return true;
        }
        let Some(t) = self.track(from).filter(|_| depth < 64) else { return false };
        t.output
            .iter()
            .chain(t.sends.iter().map(|s| &s.to))
            .any(|&n| self.reaches(n, to, depth + 1))
    }
}

/// Times further out than this (thousands of hours) are a mistake.
const FAR: Tick = 1 << 40;
/// Tempo range in beats per minute.
pub const SLOWEST: f64 = 5.0;
pub const FASTEST: f64 = 999.0;

impl Track {
    fn repair(&mut self) {
        let sane = |x: &mut f32, low: f32, high: f32, or: f32| *x = if x.is_nan() { or } else { x.clamp(low, high) };
        sane(&mut self.hue, 0.0, 1.0, 0.0);
        sane(&mut self.height, 0.0, 2000.0, 72.0);
        sane(&mut self.strip.gain_db, -200.0, 24.0, 0.0);
        sane(&mut self.strip.pan, -1.0, 1.0, 0.0);
        sane(&mut self.strip.width, 0.0, 2.0, 1.0);
        for s in &mut self.sends {
            sane(&mut s.gain_db, -200.0, 24.0, -200.0);
        }
        for l in &mut self.automation {
            l.points.retain(|p| p.value.is_finite());
            for p in &mut l.points {
                p.tick = p.tick.clamp(-FAR, FAR);
                sane(&mut p.bend, -1.0, 1.0, 0.0);
            }
            l.points.sort_by_key(|p| p.tick);
            l.cuts.retain(|t| (0..FAR).contains(t));
            l.cuts.sort();
        }
        for d in self.instrument.iter_mut().chain(&mut self.inserts) {
            d.params.retain(|_, v| v.is_finite());
        }
        self.clips.iter_mut().for_each(|c| Arc::make_mut(c).repair());
        self.repair_links();
    }

    /// Remove a send, and with it its automation. Lanes of the sends after
    /// it move along, since they go by position.
    pub fn remove_send(&mut self, i: usize) {
        if i >= self.sends.len() {
            return;
        }
        self.sends.remove(i);
        self.unlink_send(i);
        self.automation.retain(|l| l.target != Target::Send(i));
        for l in &mut self.automation {
            if let Target::Send(k) = &mut l.target
                && *k > i
            {
                *k -= 1;
            }
        }
    }

    /// Instrument first, then inserts.
    pub fn devices(&self) -> impl Iterator<Item = &Device> {
        self.instrument.iter().chain(&self.inserts)
    }
    pub fn lane(&self, target: &Target) -> Option<&Lane> {
        self.automation.iter().find(|l| l.target == *target)
    }
    /// The lane for `target`, created if missing.
    pub fn lane_mut(&mut self, target: Target) -> &mut Lane {
        let i = match self.automation.iter().position(|l| l.target == target) {
            Some(i) => i,
            None => {
                self.automation.push(Lane::new(target));
                self.automation.len() - 1
            }
        };
        &mut self.automation[i]
    }
}

impl Lane {
    pub fn new(target: Target) -> Self {
        Self { target, points: Vec::new(), off: false, folded: false, cuts: Vec::new() }
    }
    /// Insert keeping order; replaces a point at the same tick.
    pub fn insert(&mut self, p: Point) {
        let i = self.points.partition_point(|q| q.tick < p.tick);
        if self.points.get(i).is_some_and(|q| q.tick == p.tick) {
            self.points[i] = p;
        } else {
            self.points.insert(i, p);
        }
    }
}

impl Clip {
    fn repair(&mut self) {
        self.start = self.start.clamp(-FAR, FAR);
        self.len = self.len.clamp(1, FAR);
        self.offset = self.offset.clamp(-FAR, FAR);
        // A great many repeats of next to nothing would never finish.
        self.loop_len = self.loop_len.filter(|l| *l >= PPQ / 64 && self.len / l < 1 << 16).map(|l| l.min(FAR));
        self.transpose = self.transpose.clamp(-48, 48);
        match &mut self.content {
            Content::Notes(notes) => {
                let fine = |n: &Note| {
                    n.key < 128 && n.vel.is_finite() && (1..=FAR).contains(&n.len) && (-FAR..=FAR).contains(&n.start)
                };
                if !notes.iter().all(fine) {
                    Arc::make_mut(notes).retain(fine);
                }
            }
            Content::Audio(a) => {
                let usual = AudioClip::default();
                a.start = if a.start.is_finite() { a.start.clamp(-1e6, 1e6) } else { usual.start };
                a.rate = if a.rate.is_finite() { a.rate.clamp(0.01, 100.0) } else { usual.rate };
                a.gain_db = if a.gain_db.is_finite() { a.gain_db.clamp(-200.0, 60.0) } else { usual.gain_db };
                a.fade_in = if a.fade_in.is_finite() { a.fade_in.max(0.0) } else { usual.fade_in };
                a.fade_out = if a.fade_out.is_finite() { a.fade_out.max(0.0) } else { usual.fade_out };
            }
        }
    }

    /// Recordings keep their own time. Let one that plays through say where in
    /// the file it begins, instead of how many ticks were cut off: how long
    /// those are depends on the tempo before the clip. Nothing changes to hear.
    /// Repeats begin on the beat, so that their offset stays in ticks.
    pub fn pin(&mut self, tempo: &TempoMap) {
        if self.offset == 0 || self.loop_len.is_some_and(|l| l > 0) {
            return;
        }
        if let Content::Audio(a) = &mut self.content {
            a.start += (tempo.seconds(self.start as f64) - tempo.seconds((self.start - self.offset) as f64)) * a.rate;
            self.offset = 0;
        }
    }

    pub fn end(&self) -> Tick {
        self.start + self.len
    }
    pub fn notes(&self) -> Option<&Arc<Vec<Note>>> {
        match &self.content {
            Content::Notes(n) => Some(n),
            _ => None,
        }
    }
    pub fn notes_mut(&mut self) -> Option<&mut Vec<Note>> {
        match &mut self.content {
            Content::Notes(n) => Some(Arc::make_mut(n)),
            _ => None,
        }
    }

    /// Every sounding note as (song start, song end, index into the note
    /// list), with offset, looping and clip edges applied.
    pub fn sounding(&self) -> Vec<(Tick, Tick, usize)> {
        let Some(notes) = self.notes() else { return Vec::new() };
        let mut out = Vec::new();
        let (from, to) = (self.offset, self.offset + self.len);
        let period = self.loop_len.filter(|l| *l > 0);
        let reps = match period {
            Some(p) => from.div_euclid(p)..=(to - 1).div_euclid(p),
            None => 0..=0,
        };
        for r in reps {
            let shift = r * period.unwrap_or(0);
            for (i, n) in notes.iter().enumerate() {
                if n.muted || period.is_some_and(|p| n.start >= p) {
                    continue;
                }
                let mut end = n.end() + shift;
                if let Some(p) = period {
                    end = end.min(shift + p);
                }
                let start = n.start + shift;
                // Notes that began before the visible part don't sound.
                if start >= from && start < to {
                    let base = self.start - self.offset;
                    out.push((start + base, end.min(to) + base, i));
                }
            }
        }
        out
    }
}

impl Device {
    pub fn new(id: u64, patch: Arc<Patch>) -> Self {
        Self {
            id,
            name: proper_name(&patch.name),
            voice: patch.meta.voice.unwrap_or_default(),
            patch,
            params: BTreeMap::new(),
            bypass: false,
            sidechain: None,
            preset: None,
            links: BTreeMap::new(),
        }
    }

    /// All knobs of the patch, in the order they appear.
    pub fn param_specs(&self) -> Vec<ParamSpec> {
        param_specs(&self.patch)
    }

    /// Current value of a knob, or `None` if there is no such knob.
    pub fn param(&self, name: &str) -> Option<f32> {
        self.params
            .get(name)
            .copied()
            .or_else(|| self.param_specs().iter().find(|p| p.name == name).map(|p| p.default))
    }

    /// Turn a knob. Panics in debug builds if it doesn't exist, so demo
    /// songs can't silently rot.
    pub fn set(&mut self, name: &str, value: f32) -> &mut Self {
        debug_assert!(
            self.param_specs().iter().any(|p| p.name == name),
            "{} has no knob `{name}`; it has {:?}",
            self.name,
            self.param_specs().iter().map(|p| p.name.clone()).collect::<Vec<_>>()
        );
        self.params.insert(name.into(), value);
        self
    }

    /// Does the patch have side-chain inputs?
    pub fn has_sidechain(&self) -> bool {
        self.patch.inputs.len() > 2
    }
}

/// All parameters anywhere in a patch, first appearance first.
pub fn param_specs(patch: &Patch) -> Vec<ParamSpec> {
    fn walk(p: &Patch, out: &mut Vec<ParamSpec>) {
        for n in &p.nodes {
            match &n.kind {
                NodeKind::Prim(Prim::Param(s)) if !out.iter().any(|o| o.name == s.name) => {
                    out.push(s.clone())
                }
                NodeKind::Sub(c) => walk(c, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(patch, &mut out);
    out
}
