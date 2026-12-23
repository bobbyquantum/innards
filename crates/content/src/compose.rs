//! Writing songs in code.
//!
//! ```ignore
//! let mut s = Composer::new("Night Drive", 104.0, "F#", "minor");
//! let bass = s.synth("Bass", "subline", "Round", 0.1);
//! let line = mel("f#1:.5 . f#1 a1:.5 c#2");          // melody
//! s.clip(bass, bar(0), bars(4), "Line", line);
//! let hats = grid("x-o-x-o-X-o-x-oo", 42, 0.25);     // step pattern
//! let pad = voicing(&["F#m9", "Dmaj7", "A", "E/G#"], 54, 4.0);
//! ```
//!
//! Times are in beats (quarter notes) unless a name says bars.

use innards_devices as devices;
use innards_dsp::Rng;
use innards_song::*;

pub type Notes = Vec<Note>;

pub struct Composer {
    pub p: Project,
}

impl Composer {
    /// `root` like `"F#"`, `scale` one of [`SCALES`].
    pub fn new(name: &str, bpm: f64, root: &str, scale: &str) -> Self {
        let mut p = Project::new(name, bpm);
        p.artist = "innards".into();
        p.key = Key {
            root: pitch_class(root).unwrap_or_else(|| panic!("no key `{root}`")).0,
            scale: SCALES.iter().position(|s| s.0 == scale).unwrap_or_else(|| panic!("no scale `{scale}`")) as u8,
        };
        Self { p }
    }

    /// Instrument track playing a stock device. Empty preset = defaults.
    pub fn synth(&mut self, name: &str, device: &str, preset: &str, hue: f32) -> u64 {
        let t = self.p.add_track(name, TrackKind::Instrument, hue);
        let d = instantiate(&mut self.p, device, preset);
        if let Some(t) = self.p.track_mut(t) {
            t.instrument = Some(d);
        }
        t
    }

    pub fn audio(&mut self, name: &str, hue: f32) -> u64 {
        self.p.add_track(name, TrackKind::Audio, hue)
    }

    pub fn bus(&mut self, name: &str, hue: f32) -> u64 {
        self.p.add_track(name, TrackKind::Bus, hue)
    }

    /// Append an effect; returns the device id for [`Self::set`].
    pub fn fx(&mut self, track: u64, device: &str, preset: &str) -> u64 {
        let d = instantiate(&mut self.p, device, preset);
        let id = d.id;
        self.track(track).inserts.push(d);
        id
    }

    pub fn track(&mut self, id: u64) -> &mut Track {
        self.p.track_mut(id).expect("track exists")
    }

    /// The instrument's device id.
    pub fn instrument(&mut self, track: u64) -> u64 {
        self.track(track).instrument.as_ref().expect("has an instrument").id
    }

    /// Turn knobs of a device.
    pub fn set(&mut self, device: u64, knobs: &[(&str, f32)]) {
        let d = self.p.device_mut(device).expect("device exists");
        for (k, v) in knobs {
            d.set(k, *v);
        }
    }

    /// Turn knobs of a track's instrument.
    pub fn tweak(&mut self, track: u64, knobs: &[(&str, f32)]) {
        let d = self.instrument(track);
        self.set(d, knobs);
    }

    /// Feed `device`'s side chain from `from`.
    pub fn sidechain(&mut self, device: u64, from: u64) {
        self.p.device_mut(device).expect("device exists").sidechain = Some(from);
    }

    pub fn mix(&mut self, track: u64, gain_db: f32, pan: f32) {
        let s = &mut self.track(track).strip;
        s.gain_db = gain_db;
        s.pan = pan;
    }

    pub fn route(&mut self, track: u64, bus: u64) {
        self.track(track).output = Some(bus);
    }

    /// Post-fader send.
    pub fn send(&mut self, track: u64, bus: u64, gain_db: f32) {
        self.track(track).sends.push(Send { to: bus, gain_db, pre: false });
    }

    pub fn bar_beats(&self) -> f64 {
        self.p.bar() as f64 / PPQ as f64
    }

    /// Place a clip at `bar` lasting `bars`; the notes loop if shorter.
    /// `period` is the length of the notes in bars.
    pub fn clip(&mut self, track: u64, bar: f64, bars: f64, name: &str, period: f64, notes: Notes) -> u64 {
        let b = self.p.bar() as f64;
        let at = |x: f64| (x * b).round() as Tick;
        let id = self.p.add_notes(track, at(bar), at(bars), &proper_name(name), notes);
        if period < bars
            && let Some(c) = self.p.clip_mut(id)
        {
            c.loop_len = Some(at(period));
        }
        id
    }

    /// Same clip again somewhere else; edits to one don't affect the other.
    pub fn copy(&mut self, clip: u64, bar: f64) -> u64 {
        let (track, mut c) = {
            let (t, c) = self.p.clip(clip).expect("clip exists");
            (t.id, (**c).clone())
        };
        c.id = self.p.fresh_id();
        c.start = (bar * self.p.bar() as f64).round() as Tick;
        let id = c.id;
        self.track(track).clips.push(c.into());
        id
    }

    /// Put a factory sample (`"factory/fx/whoosh"`) on an audio track, `bars` long.
    pub fn sample(&mut self, track: u64, bar: f64, bars: f64, sample: &str, gain_db: f32) -> u64 {
        let id = self.p.fresh_id();
        let b = self.p.bar() as f64;
        let c = Clip {
            id,
            start: (bar * b).round() as Tick,
            len: (bars * b).round() as Tick,
            name: proper_name(sample.rsplit('/').next().unwrap_or(sample)),
            content: Content::Audio(AudioClip { sample: sample.into(), gain_db, ..Default::default() }),
            ..Default::default()
        };
        self.track(track).clips.push(c.into());
        id
    }

    pub fn marker(&mut self, bar: f64, name: &str) {
        let tick = (bar * self.p.bar() as f64).round() as Tick;
        self.p.markers.push(Marker { tick, name: name.into() });
    }

    /// Automate a knob; points are (bar, value).
    pub fn automate(&mut self, track: u64, device: u64, knob: &str, points: &[(f64, f32)]) {
        let known = self.p.device(device).is_some_and(|d| d.1.param(knob).is_some());
        assert!(known, "no knob `{knob}` to automate");
        self.lane(track, Target::Param { device, name: knob.into() }, points);
    }

    /// Automate a knob in jumps: every value holds until the next point.
    pub fn switch(&mut self, track: u64, device: u64, knob: &str, points: &[(f64, f32)]) {
        self.automate(track, device, knob, points);
        let l = self.track(track).lane_mut(Target::Param { device, name: knob.into() });
        l.points.iter_mut().for_each(|p| p.hold = true);
    }

    /// Automate a fader, pan or send; points are (bar, value).
    pub fn lane(&mut self, track: u64, target: Target, points: &[(f64, f32)]) {
        let bar = self.bar_beats();
        let l = self.track(track).lane_mut(target);
        for (at, v) in points {
            l.insert(Point::new(at * bar, *v));
        }
    }

    /// Supply factory samples and hand over the finished project. Panics if
    /// an audio clip names a sample that doesn't exist.
    pub fn finish(mut self) -> Project {
        crate::factory::fill(&mut self.p);
        for c in self.p.tracks.iter().flat_map(|t| &t.clips) {
            if let Content::Audio(a) = &c.content {
                assert!(self.p.samples.get(&a.sample).is_some(), "no sample `{}`; factory names start with `factory/`", a.sample);
            }
        }
        self.p
    }
}

/// A stock device with a preset applied. Panics if either doesn't exist:
/// demo songs are checked by tests.
pub fn instantiate(p: &mut Project, device: &str, preset: &str) -> Device {
    let patch = devices::patch(device).unwrap_or_else(|| panic!("no stock device `{device}`"));
    let mut d = p.make_device(&patch);
    if !preset.is_empty() {
        let def = devices::find(device).expect("just found it");
        let pr = def.preset(preset).unwrap_or_else(|| {
            let names: Vec<_> = (def.presets)().iter().map(|p| p.name).collect();
            panic!("`{device}` has no preset `{preset}`; it has {names:?}")
        });
        apply(&mut d, &pr);
    }
    d
}

/// Set all knobs to a preset.
pub fn apply(d: &mut Device, pr: &devices::Preset) {
    d.params = pr.params.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    d.voice = pr.voice.or(d.patch.meta.voice).unwrap_or_default();
    d.preset = Some(pr.name.into());
}

// ---- pitch ------------------------------------------------------------------

/// `"F#"`, `"Bb"` … → (pitch class, rest of the text).
fn pitch_class(s: &str) -> Option<(u8, &str)> {
    let mut it = s.char_indices();
    let base = match it.next()?.1.to_ascii_lowercase() {
        'c' => 0,
        'd' => 2,
        'e' => 4,
        'f' => 5,
        'g' => 7,
        'a' => 9,
        'b' => 11,
        _ => return None,
    };
    let rest = &s[1..];
    let (acc, rest) = match rest.chars().next() {
        Some('#') => (1, &rest[1..]),
        Some('b') => (-1, &rest[1..]),
        _ => (0, rest),
    };
    Some(((base + acc + 12i32).rem_euclid(12) as u8, rest))
}

/// `"c#4"` → 61.
pub fn key(s: &str) -> u8 {
    let (pc, oct) = pitch_class(s).unwrap_or_else(|| panic!("`{s}` is not a note"));
    let oct: i32 = oct.parse().unwrap_or_else(|_| panic!("`{s}` needs an octave"));
    // Spell B♯/C♭ in the octave they are written in.
    let wrap = match (s.as_bytes()[0].to_ascii_lowercase(), pc) {
        (b'b', 0) => 12,
        (b'c', 11) => -12,
        _ => 0,
    };
    ((oct + 1) * 12 + pc as i32 + wrap).clamp(0, 127) as u8
}

/// Chord symbol → (bass pitch class, chord pitch classes from the root).
/// Knows triads, sixths, sevenths, ninths … `sus2 sus4 add9 dim aug m7b5
/// 7#9 7b9 maj7#11 5` and slash basses.
pub fn chord(sym: &str) -> (u8, Vec<u8>) {
    let (main, slash) = sym.split_once('/').map_or((sym, None), |(m, b)| (m, Some(b)));
    let (root, kind) = pitch_class(main).unwrap_or_else(|| panic!("`{sym}` is not a chord"));
    let iv: &[u8] = match kind {
        "" | "maj" => &[0, 4, 7],
        "m" | "min" => &[0, 3, 7],
        "5" => &[0, 7],
        "dim" => &[0, 3, 6],
        "aug" | "+" => &[0, 4, 8],
        "sus2" => &[0, 2, 7],
        "sus4" | "sus" => &[0, 5, 7],
        "6" => &[0, 4, 7, 9],
        "m6" => &[0, 3, 7, 9],
        "69" => &[0, 4, 7, 9, 2],
        "7" => &[0, 4, 7, 10],
        "7sus4" => &[0, 5, 7, 10],
        "maj7" => &[0, 4, 7, 11],
        "m7" => &[0, 3, 7, 10],
        "mmaj7" => &[0, 3, 7, 11],
        "dim7" => &[0, 3, 6, 9],
        "m7b5" => &[0, 3, 6, 10],
        "add9" => &[0, 4, 7, 2],
        "madd9" => &[0, 3, 7, 2],
        "9" => &[0, 4, 7, 10, 2],
        "9sus4" => &[0, 5, 7, 10, 2],
        "maj9" => &[0, 4, 7, 11, 2],
        "m9" => &[0, 3, 7, 10, 2],
        "7b9" => &[0, 4, 7, 10, 1],
        "7#9" => &[0, 4, 7, 10, 3],
        "7b13" => &[0, 4, 7, 10, 8],
        "m11" => &[0, 3, 7, 10, 2, 5],
        "11" => &[0, 7, 10, 2, 5],
        "13" => &[0, 4, 10, 2, 9],
        "m13" => &[0, 3, 10, 2, 9],
        "maj7#11" => &[0, 4, 7, 11, 6],
        "maj13" => &[0, 4, 11, 2, 9],
        _ => panic!("don't know the chord `{sym}`"),
    };
    let bass = slash.map_or(root, |b| pitch_class(b).unwrap_or_else(|| panic!("bad bass in `{sym}`")).0);
    (bass, iv.iter().map(|i| (root + i) % 12).collect())
}

/// Closest key to `near` with this pitch class.
pub fn nearest(pc: u8, near: f32) -> u8 {
    let base = near - (near - pc as f32).rem_euclid(12.0);
    let k = if near - base > 6.0 { base + 12.0 } else { base };
    k.clamp(0.0, 127.0).round() as u8
}

/// Voice-lead a progression around `center`, `len` beats per chord. Each
/// chord takes the arrangement that moves least from the one before.
pub fn voicing(chords: &[&str], center: u8, len: f64) -> Notes {
    let mut out = Vec::new();
    for (i, keys) in voice_lead(chords, center).iter().enumerate() {
        out.extend(keys.iter().map(|k| Note::new(i as f64 * len, len, *k, 0.7)));
    }
    out
}

/// The keys of each chord, voice-led, lowest first.
pub fn voice_lead(chords: &[&str], center: u8) -> Vec<Vec<u8>> {
    let mut prev: Vec<u8> = Vec::new();
    let mut out = Vec::new();
    for sym in chords {
        let (_, pcs) = chord(sym);
        // Try every inversion, as a stack upwards from a low note.
        let best = (0..pcs.len())
            .flat_map(|inv| [-12i32, 0, 12].map(|o| (inv, o)))
            .map(|(inv, oct)| {
                let mut sorted = pcs.clone();
                sorted.sort_unstable();
                sorted.rotate_left(inv);
                let mut k = nearest(sorted[0], center as f32 - 5.0) as i32 + oct;
                let mut keys = vec![k];
                for pc in &sorted[1..] {
                    k += (*pc as i32 - k).rem_euclid(12);
                    keys.push(k);
                }
                let mean = keys.iter().sum::<i32>() as f32 / keys.len() as f32;
                let home = (mean - center as f32).abs();
                let travel: f32 = keys
                    .iter()
                    .map(|k| prev.iter().map(|p| (*p as i32 - k).abs()).min().unwrap_or(0) as f32)
                    .sum();
                // Close seconds at the bottom are mud.
                let mud = if keys[0] < 55 && keys.windows(2).next().is_some_and(|w| w[1] - w[0] < 3) { 4.0 } else { 0.0 };
                (travel + home * 0.8 + mud, keys)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let keys: Vec<u8> = best.map(|b| b.1).unwrap_or_default().iter().map(|k| (*k).clamp(0, 127) as u8).collect();
        prev = keys.clone();
        out.push(keys);
    }
    out
}

/// Root (or slash bass) of each chord near `center`, `len` beats each.
pub fn roots(chords: &[&str], center: u8, len: f64) -> Notes {
    chords
        .iter()
        .enumerate()
        .map(|(i, c)| Note::new(i as f64 * len, len, nearest(chord(c).0, center as f32), 0.8))
        .collect()
}

// ---- rhythm and melody --------------------------------------------------------

/// Step pattern on one key: `X` accent, `x` normal, `o` softer, `-` ghost,
/// `.` rest; spaces and `|` are ignored.
pub fn grid(pattern: &str, key: u8, step: f64) -> Notes {
    let mut out = Vec::new();
    let mut i = 0;
    for c in pattern.chars() {
        let vel = match c {
            'X' => 1.0,
            'x' => 0.8,
            'o' => 0.55,
            '-' => 0.3,
            '.' => 0.0,
            ' ' | '|' => continue,
            _ => panic!("`{c}` in a grid"),
        };
        if vel > 0.0 {
            out.push(Note::new(i as f64 * step, step * 0.9, key, vel));
        }
        i += 1;
    }
    out
}

/// Melody notation: `c4:1.5 d4 . e4:.5! (g4 b4):2 f4~`. A length after `:`
/// (in beats) sticks for the following notes, starting at 1. `.` is a rest,
/// `!` accents, `?` softens, `~` slides from the previous note, parentheses
/// make a chord, `_` lengthens the previous note, `"word"` after a note is
/// its lyric: `c4:1"hel" d4"lo"`.
pub fn mel(text: &str) -> Notes {
    let mut out: Notes = Vec::new();
    let (mut at, mut len) = (0.0, 1.0);
    let mut last = 0..0;
    let mut chars = text.chars().peekable();
    loop {
        while chars.next_if(|c| c.is_whitespace() || *c == '|').is_some() {}
        let Some(&c) = chars.peek() else { return out };
        let mut keys = Vec::new();
        let word = |chars: &mut std::iter::Peekable<std::str::Chars>| {
            let mut w = String::new();
            while let Some(c) = chars.next_if(|c| c.is_alphanumeric() || *c == '#') {
                w.push(c);
            }
            assert!(!w.is_empty(), "bad melody near `{c}`: {text}");
            key(&w)
        };
        let special = match c {
            '(' => {
                chars.next();
                loop {
                    while chars.next_if(|c| c.is_whitespace()).is_some() {}
                    if chars.next_if_eq(&')').is_some() {
                        break;
                    }
                    keys.push(word(&mut chars));
                }
                ' '
            }
            '.' | '_' => {
                chars.next();
                c
            }
            _ => {
                keys.push(word(&mut chars));
                ' '
            }
        };
        let (mut vel, mut slide, mut lyric) = (0.75, false, String::new());
        loop {
            match chars.peek() {
                Some(':') => {
                    chars.next();
                    let mut n = String::new();
                    while let Some(c) = chars.next_if(|c| c.is_ascii_digit() || *c == '.') {
                        n.push(c);
                    }
                    len = n.parse().unwrap_or_else(|_| panic!("bad length `{n}` in {text}"));
                }
                Some('!') => {
                    chars.next();
                    vel = 1.0;
                }
                Some('?') => {
                    chars.next();
                    vel = 0.45;
                }
                Some('~') => {
                    chars.next();
                    slide = true;
                }
                Some('"') => {
                    chars.next();
                    while let Some(c) = chars.next_if(|c| *c != '"') {
                        lyric.push(c);
                    }
                    chars.next();
                }
                _ => break,
            }
        }
        if special == '_' {
            for n in &mut out[last.clone()] {
                n.len += beats(len);
            }
        } else {
            let first = out.len();
            for k in keys {
                let mut n = Note::new(at, len, k, vel).lyric(&lyric);
                n.slide = slide;
                out.push(n);
            }
            if special == ' ' {
                last = first..out.len();
            }
        }
        at += len;
    }
}

/// Lay a line of lyrics onto a tune, one note per syllable. Notes that slide
/// (`~`) carry on the vowel of the note before.
pub fn lyrics(words: &str, tune: &str) -> Notes {
    let mut notes = mel(tune);
    let mut parts = innards_dsp::singer::split_line(words).into_iter();
    for n in &mut notes {
        n.lyric = if n.slide { "-".into() } else { parts.next().unwrap_or_else(|| panic!("more notes than syllables: {words}")) };
    }
    assert_eq!(parts.next(), None, "more syllables than notes: {words}");
    notes
}

/// Play each chord of a progression as broken notes. `order` picks chord
/// tones (0 = lowest; tones beyond the chord continue an octave up).
pub fn arp(chords: &[&str], center: u8, chord_len: f64, step: f64, order: &[usize]) -> Notes {
    let mut out = Vec::new();
    let steps = (chord_len / step).round() as usize;
    for (c, keys) in voice_lead(chords, center).iter().enumerate() {
        for i in 0..steps {
            let tone = order[(c * steps + i) % order.len()];
            let k = keys[tone % keys.len()] as usize + 12 * (tone / keys.len());
            let vel = if i % 4 == 0 { 0.85 } else { 0.65 };
            out.push(Note::new(c as f64 * chord_len + i as f64 * step, step * 0.9, k.min(127) as u8, vel));
        }
    }
    out
}

// ---- shaping -----------------------------------------------------------------

/// Chainable edits on note lists.
pub trait Shape: Sized {
    /// Shift in time, beats.
    fn at(self, beats: f64) -> Self;
    fn up(self, semitones: i32) -> Self;
    /// Scale velocities.
    fn vel(self, k: f32) -> Self;
    /// Scale lengths (0.5 = staccato).
    fn gate(self, k: f64) -> Self;
    /// Random timing (beats) and velocity, the same every time for a seed.
    fn human(self, time: f64, vel: f32, seed: u64) -> Self;
    /// Delay every second `step` by `amount` (0..1) of a step.
    fn swing(self, step: f64, amount: f64) -> Self;
    /// Spread chords: each higher note starts `beats` later.
    fn strum(self, beats: f64) -> Self;
    /// `n` copies end to end, `period` beats apart.
    fn times(self, n: usize, period: f64) -> Self;
    /// Together with another part.
    fn with(self, other: Notes) -> Self;
    /// Followed by another part starting at `beats`.
    fn then(self, beats: f64, other: Notes) -> Self;
    /// Keep notes starting in `from..to` and move them to 0.
    fn cut(self, from: f64, to: f64) -> Self;
    /// Velocity ramp over the whole list.
    fn swell(self, from: f32, to: f32) -> Self;
    /// Keep each note with probability `p`.
    fn thin(self, p: f32, seed: u64) -> Self;
}

impl Shape for Notes {
    fn at(mut self, b: f64) -> Self {
        self.iter_mut().for_each(|n| n.start += beats(b));
        self
    }
    fn up(mut self, s: i32) -> Self {
        self.iter_mut().for_each(|n| n.key = (n.key as i32 + s).clamp(0, 127) as u8);
        self
    }
    fn vel(mut self, k: f32) -> Self {
        self.iter_mut().for_each(|n| n.vel = (n.vel * k).clamp(0.02, 1.0));
        self
    }
    fn gate(mut self, k: f64) -> Self {
        self.iter_mut().for_each(|n| n.len = ((n.len as f64 * k) as Tick).max(10));
        self
    }
    fn human(mut self, time: f64, vel: f32, seed: u64) -> Self {
        let mut r = Rng::new(seed);
        for n in &mut self {
            n.start = (n.start + beats(r.bipolar() as f64 * time)).max(0);
            n.vel = (n.vel * (1.0 + r.bipolar() * vel)).clamp(0.02, 1.0);
        }
        self
    }
    fn swing(mut self, step: f64, amount: f64) -> Self {
        let s = beats(step);
        for n in &mut self {
            if (n.start + s / 4).div_euclid(s) % 2 == 1 {
                n.start += (s as f64 * amount) as Tick;
            }
        }
        self
    }
    fn strum(mut self, b: f64) -> Self {
        self.sort_by_key(|n| (n.start, n.key));
        let (mut start, mut i) = (Tick::MIN, 0);
        for n in &mut self {
            i = if n.start == start { i + 1 } else { 0 };
            start = n.start;
            let d = beats(b * i as f64);
            n.start += d;
            n.len = (n.len - d).max(10);
        }
        self
    }
    fn times(self, n: usize, period: f64) -> Self {
        (0..n).flat_map(|i| self.clone().at(i as f64 * period)).collect()
    }
    fn with(mut self, other: Notes) -> Self {
        self.extend(other);
        self
    }
    fn then(self, b: f64, other: Notes) -> Self {
        self.with(other.at(b))
    }
    fn cut(mut self, from: f64, to: f64) -> Self {
        self.retain(|n| (beats(from)..beats(to)).contains(&n.start));
        self.at(-from)
    }
    fn swell(mut self, from: f32, to: f32) -> Self {
        let end = self.iter().map(|n| n.start).max().unwrap_or(0).max(1) as f32;
        for n in &mut self {
            n.vel = (n.vel * (from + (to - from) * n.start as f32 / end)).clamp(0.02, 1.0);
        }
        self
    }
    fn thin(mut self, p: f32, seed: u64) -> Self {
        let mut r = Rng::new(seed);
        self.retain(|_| r.unit() < p);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_names() {
        assert_eq!([key("c4"), key("f#1"), key("Bb3"), key("cb4"), key("b#3")], [60, 30, 58, 59, 60]);
    }

    #[test]
    fn melodies_parse() {
        let m = mel("c4:.5! . (e4 g4):1 _:2 a4~\"oh\"");
        let got: Vec<_> = m.iter().map(|n| (n.start, n.len, n.key)).collect();
        assert_eq!(got, [(0, 480, 60), (960, 2880, 64), (960, 2880, 67), (3840, 1920, 69)]);
        assert!(m[3].slide && m[3].lyric == "oh" && m[0].vel == 1.0);
    }

    #[test]
    #[should_panic(expected = "no sample `fx/rain`")]
    fn unknown_samples_are_reported() {
        let mut s = Composer::new("x", 120.0, "C", "major");
        let t = s.audio("Rain", 0.5);
        s.sample(t, 0.0, 1.0, "fx/rain", 0.0);
        s.finish();
    }

    #[test]
    fn chords_move_smoothly() {
        let v = voice_lead(&["Am7", "Dm9", "G13", "Cmaj7", "F#m7b5"], 60);
        for w in v.windows(2) {
            let jump: i32 = w[1].iter().map(|k| w[0].iter().map(|p| (*p as i32 - *k as i32).abs()).min().unwrap()).max().unwrap();
            assert!(jump <= 5, "{w:?}");
        }
        assert!(v.iter().flatten().all(|k| (45..76).contains(k)), "{v:?}");
        assert_eq!(chord("D/F#").0, 6);
    }

    #[test]
    fn grids_and_shapes() {
        let g = grid("X.o. x...", 36, 0.25).swing(0.25, 0.5);
        assert_eq!(g.iter().map(|n| n.start).collect::<Vec<_>>(), [0, 480, 960]);
        let h = grid("xxxx", 42, 0.25).swing(0.25, 0.5);
        assert_eq!(h.iter().map(|n| n.start).collect::<Vec<_>>(), [0, 360, 480, 840]);
        assert_eq!(g.clone().human(0.01, 0.1, 7), g.human(0.01, 0.1, 7));
    }
}
