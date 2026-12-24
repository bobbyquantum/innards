//! From bytes to [`Music`]. In three steps: the chunks and their events as
//! they are, then everything on one time line, then what each part plays.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use super::*;
use crate::model::{FASTEST, Point, SLOWEST, Target};
use crate::tempo::TempoMap;

/// Nobody writes a song this big; a mistaken or evil file can be.
const BIGGEST: usize = 64 << 20;
const MOST_EVENTS: usize = 3_000_000;
/// As many as the head of a file can count.
const MOST_TRACKS: usize = u16::MAX as usize;
const MOST_NOTES: usize = 500_000;
const MOST_PARTS: usize = 128;
const MOST_WORDS: usize = 100_000;
const MOST_MARKERS: usize = 1000;
const MOST_POINTS: usize = 20_000;
const MOST_TEMPOS: usize = 20_000;
/// Longest text that is of use, in bytes.
const LONGEST_TEXT: usize = 4096;

/// Read a Standard MIDI File, of format 0, 1 or 2.
pub fn read(bytes: &[u8]) -> Result<Music, String> {
    if bytes.len() > BIGGEST {
        return Err("it is far too big for a MIDI file".into());
    }
    let file = File::parse(bytes)?;
    let mut line = Line::default();
    if file.format == 2 && file.tracks.len() > 1 {
        // Patterns that don't belong together: one after the other.
        for (i, t) in file.tracks.iter().enumerate() {
            let from = line.next_bar();
            if let Some(name) = t.text(meta::NAME).filter(|_| line.markers.len() < MOST_MARKERS) {
                line.markers.push(Marker { tick: from, name });
            }
            line.add(std::slice::from_ref(t), &file.clock, from, &|_| 0);
            line.patterns = i + 1;
        }
    } else {
        line.add(&file.tracks, &file.clock, 0, &|i| i.min(u16::MAX as usize) as u16);
    }
    line.music(&file)
}

/// How the file counts time.
enum Clock {
    /// Ticks per quarter note.
    Beats(u16),
    /// Ticks per second.
    Seconds(f64),
}

#[derive(Clone, Copy, PartialEq)]
enum What {
    On { key: u8, vel: u8 },
    Off { key: u8 },
    Control { n: u8, value: u8 },
    Program(u8),
    Pressure(u8),
    Bend(u16),
    /// The track is over, and nothing sounds on.
    End,
}

/// One track as it is in the file, with its own ticks from its start.
#[derive(Default)]
struct Track {
    /// With the channel, plus sixteen times the port.
    events: Vec<(u64, u8, What)>,
    texts: Vec<(u64, u8, String)>,
    tempos: Vec<(u64, u32)>,
    signatures: Vec<(u64, (u8, u8))>,
    keys: Vec<Key>,
    /// Our own lyrics: exactly as they were, with the key of their note.
    exact: Vec<(u64, u8, String)>,
}

impl Track {
    fn text(&self, kind: u8) -> Option<String> {
        self.texts.iter().filter(|t| t.1 == kind).map(|t| line_of(&t.2, 80)).find(|s| !s.is_empty())
    }
}

struct File {
    format: u16,
    clock: Clock,
    tracks: Vec<Track>,
    /// It stops in the middle of something.
    cut: bool,
    /// More than is read.
    crowded: bool,
}

/// Bytes that are taken from the front.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn byte(&mut self) -> Option<u8> {
        let (&b, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(b)
    }
    fn data(&mut self) -> Option<u8> {
        self.byte().map(|b| b & 0x7f)
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(a)
    }
    /// A number in seven bits at a time, at most four times.
    fn number(&mut self) -> Option<u32> {
        let mut x = 0;
        for _ in 0..4 {
            let b = self.byte()?;
            x = x << 7 | (b & 0x7f) as u32;
            if b < 0x80 {
                break;
            }
        }
        Some(x)
    }
    fn chunk(&mut self) -> Option<([u8; 4], usize)> {
        let (id, rest) = self.0.split_first_chunk::<4>()?;
        let (len, rest) = rest.split_first_chunk::<4>()?;
        self.0 = rest;
        Some((*id, u32::from_be_bytes(*len) as usize))
    }
}

impl File {
    fn parse(bytes: &[u8]) -> Result<File, String> {
        let not = || "it is not a MIDI file".to_string();
        // Windows wraps them (RIFF), old Macs put a header of 128 bytes ahead.
        let head = &bytes[..bytes.len().min(4096)];
        let from = head.windows(4).position(|w| w == b"MThd").ok_or_else(not)?;
        let mut b = Bytes(&bytes[from..]);
        let (_, len) = b.chunk().ok_or_else(not)?;
        let head = b.take(len).or_else(|| b.take(6)).filter(|h| h.len() >= 6).ok_or_else(not)?;
        let word = |i: usize| u16::from_be_bytes([head[i], head[i + 1]]);
        let clock = match (word(4) as i16, head[4] as i8, head[5]) {
            // Nonsense: the most usual one is the best guess.
            (0, ..) => Clock::Beats(480),
            (n @ 1.., ..) => Clock::Beats(n as u16),
            (_, frames, per) => {
                let frames = match -(frames as i32) {
                    // Television in America counts 30, but is a bit slower.
                    29 => 30_000.0 / 1001.0,
                    n @ 1.. => n as f64,
                    _ => 25.0,
                };
                Clock::Seconds(frames * per.max(1) as f64)
            }
        };
        let mut f = File { format: word(0), clock, tracks: Vec::new(), cut: false, crowded: false };
        let mut room = MOST_EVENTS;
        let next = |b: &[u8]| b.windows(4).position(|w| w == b"MTrk");
        // Something isn't as it should be. Often nothing is missing all the
        // same: some programs miscount, and some files have a few bytes more
        // at their end.
        let mut odd = false;
        while !b.0.is_empty() {
            let rest = b.0;
            let Some((id, len)) = b.chunk() else {
                odd = true;
                break;
            };
            if !id.iter().all(|c| (b' '..=b'~').contains(c)) {
                // The chunk before was longer than it said, so the next one may
                // begin anywhere from here.
                odd = true;
                match next(rest) {
                    Some(i) => b.0 = &rest[i..],
                    None => break,
                }
                continue;
            }
            let from = b.0;
            let body = &from[..len.min(from.len())];
            b.0 = &from[body.len()..];
            if id == *b"MTrk" {
                let mut t = Track::default();
                let (whole, left) = t.parse(Bytes(body), &mut room);
                f.cut |= !whole;
                match left {
                    // Shorter than it said: the next one begins in what is left.
                    Some(left) => {
                        odd |= body.len() < len;
                        let rest = &from[body.len() - left.len()..];
                        if let Some(i) = next(&rest[..rest.len().min(left.len() + 3)]) {
                            b.0 = &rest[i..];
                        }
                    }
                    None => f.cut |= body.len() < len,
                }
                f.tracks.push(t);
                if room == 0 || f.tracks.len() == MOST_TRACKS && !b.0.is_empty() {
                    f.crowded = true;
                    break;
                }
            }
        }
        f.cut |= odd && !f.crowded && f.tracks.len() < word(2) as usize;
        Ok(f)
    }
}

impl Track {
    /// Whether all of its events are whole, and what follows its last one if it
    /// says that this is the last.
    fn parse<'a>(&mut self, mut b: Bytes<'a>, room: &mut usize) -> (bool, Option<&'a [u8]>) {
        let (mut at, mut port) = (0u64, 0u8);
        let mut heard = BTreeSet::new();
        let ended = self.events(&mut b, room, &mut at, &mut port, &mut heard);
        self.events.extend(heard.into_iter().map(|c| (at, c, What::End)));
        (ended.is_some(), ended.filter(|e| *e).map(|_| b.0))
    }

    /// `None` if the bytes end in the middle of something; otherwise whether
    /// there was an event that says that the track ends.
    fn events(
        &mut self, b: &mut Bytes, room: &mut usize, at: &mut u64, port: &mut u8, heard: &mut BTreeSet<u8>,
    ) -> Option<bool> {
        // A status byte is left out where it is the same as before.
        let mut running = 0u8;
        while !b.0.is_empty() && *room > 0 {
            *room -= 1;
            *at += b.number()? as u64;
            let status = match *b.0.first()? {
                s @ 0x80.. => {
                    b.byte();
                    s
                }
                _ if running != 0 => running,
                // Garbage: go on where it can make sense again.
                _ => {
                    b.byte();
                    continue;
                }
            };
            let chan = *port << 4 | status & 0x0f;
            let what = match status {
                0x80..=0x8f => {
                    let key = b.data()?;
                    b.data()?;
                    What::Off { key }
                }
                0x90..=0x9f => match (b.data()?, b.data()?) {
                    (key, 0) => What::Off { key },
                    (key, vel) => What::On { key, vel },
                },
                // Pressure of single keys: nothing here can follow it.
                0xa0..=0xaf => {
                    b.take(2)?;
                    running = status;
                    continue;
                }
                0xb0..=0xbf => What::Control { n: b.data()?, value: b.data()? },
                0xc0..=0xcf => What::Program(b.data()?),
                0xd0..=0xdf => What::Pressure(b.data()?),
                0xe0..=0xef => What::Bend(b.data()? as u16 | (b.data()? as u16) << 7),
                0xff => {
                    let kind = b.byte()?;
                    let len = b.number()? as usize;
                    let data = b.take(len)?;
                    if kind == meta::END {
                        return Some(true);
                    }
                    self.meta(*at, kind, data, port);
                    continue;
                }
                // What only some machine understands.
                0xf0 | 0xf7 => {
                    let len = b.number()? as usize;
                    b.take(len)?;
                    continue;
                }
                // Not allowed in files; that many bytes would follow.
                0xf1 | 0xf3 => {
                    b.byte()?;
                    continue;
                }
                0xf2 => {
                    b.take(2)?;
                    continue;
                }
                _ => continue,
            };
            running = status;
            heard.insert(chan);
            self.events.push((*at, chan, what));
        }
        Some(false)
    }

    fn meta(&mut self, at: u64, kind: u8, data: &[u8], port: &mut u8) {
        match (kind, data) {
            (meta::TEXT..=meta::MARKER, _) => {
                let text = decode(data);
                self.texts.push((at, kind, text));
            }
            (meta::PORT, [p, ..]) => *port = p & 0x0f,
            (meta::TEMPO, [a, b, c, ..]) => {
                let micros = u32::from_be_bytes([0, *a, *b, *c]);
                if micros > 0 {
                    self.tempos.push((at, micros));
                }
            }
            (meta::SIGNATURE, [n @ 1..=32, power @ 0..=5, ..]) => self.signatures.push((at, (*n, 1 << power))),
            (meta::KEY, [sharps, minor, ..]) => {
                let sharps = *sharps as i8 as i32;
                if (-7..=7).contains(&sharps) {
                    let major = (sharps * 7).rem_euclid(12);
                    let root = if *minor == 1 { (major + 9) % 12 } else { major };
                    self.keys.push(Key { root: root as u8, scale: if *minor == 1 { 2 } else { 1 } });
                }
            }
            (meta::PRIVATE, _) => {
                if let Some([key, text @ ..]) = data.strip_prefix(OURS)
                    && let Ok(text) = std::str::from_utf8(&text[..text.len().min(LONGEST_TEXT)])
                {
                    self.exact.push((at, key & 0x7f, line_of(text, LONGEST_TEXT)));
                }
            }
            _ => {}
        }
    }
}

/// Files don't say how their text is written. What isn't UTF-8 is most
/// likely from western Europe in the nineties.
fn decode(all: &[u8]) -> String {
    let b = &all[..all.len().min(LONGEST_TEXT)];
    let cut = b.len() < all.len();
    let b = b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b);
    match std::str::from_utf8(b) {
        Ok(s) => s.into(),
        // Cut in the middle of a sign, by us or by who wrote it. A single é
        // at the end looks the same, so there must be a reason to think so.
        Err(e) if e.error_len().is_none() && (cut || !b[..e.valid_up_to()].is_ascii()) => {
            String::from_utf8_lossy(&b[..e.valid_up_to()]).into()
        }
        Err(_) => b.iter().map(|c| western(*c)).collect(),
    }
}

/// A sign as Windows wrote it (code page 1252): Latin-1, with quotes, dashes and
/// a few letters where that has nothing to be seen.
fn western(c: u8) -> char {
    const MORE: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', //
        '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    if (0x80..0xa0).contains(&c) { MORE[c as usize - 0x80] } else { c as char }
}

/// Text for one line: a name, a marker.
fn line_of(s: &str, longest: usize) -> String {
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(longest).collect()
}

/// As few digits as mean the same tempo: files count microseconds, people
/// say 97.
fn bpm(micros: u32) -> f64 {
    let exact = 60e6 / micros as f64;
    let round = |digits: i32| {
        let k = 10f64.powi(digits);
        (exact * k).round() / k
    };
    (0..5).map(round).find(|b| *b > 0.0 && (60e6 / b).round() == micros as f64).unwrap_or(exact)
}

#[derive(Clone, Copy)]
struct Event {
    at: Tick,
    track: u16,
    chan: u8,
    what: What,
}

/// All tracks on one time line, in our ticks.
#[derive(Default)]
struct Line {
    events: Vec<Event>,
    /// With the track they are on.
    words: Vec<(Tick, u16, String)>,
    texts: Vec<(Tick, u16, String)>,
    exact: HashMap<(u16, Tick, u8), String>,
    tempos: Vec<(Tick, u32)>,
    signatures: Vec<(Tick, (u8, u8))>,
    markers: Vec<Marker>,
    end: Tick,
    patterns: usize,
    late: bool,
}

impl Line {
    /// Where the first bar begins that nothing is in.
    fn next_bar(&self) -> Tick {
        let (from, (n, d)) = self.signatures.last().copied().unwrap_or((0, (4, 4)));
        let bar = 4 * PPQ * n as Tick / d as Tick;
        from + (self.end - from + bar - 1).div_euclid(bar) * bar
    }

    fn add(&mut self, tracks: &[Track], clock: &Clock, from: Tick, number: &dyn Fn(usize) -> u16) {
        let mut tempos: Vec<(u64, u32)> = tracks.iter().flat_map(|t| t.tempos.iter().copied()).collect();
        tempos.sort_by_key(|t| t.0);
        // Files that count seconds have beats too, where the tempo says.
        let map = match clock {
            Clock::Beats(_) => None,
            Clock::Seconds(rate) => {
                let mut points = vec![TempoPoint::new(0, 120.0)];
                let mut second = 0.0;
                for (at, micros) in tempos.iter().take(MOST_TEMPOS) {
                    let last = points[points.len() - 1];
                    let beat = 60.0 / last.bpm;
                    let ticks = ((*at as f64 / rate - second) / beat * PPQ as f64).round().max(0.0);
                    second += ticks / PPQ as f64 * beat;
                    if ticks == 0.0 {
                        points.pop();
                    }
                    let bpm = bpm(*micros).clamp(SLOWEST, FASTEST);
                    points.push(TempoPoint::new(last.tick.saturating_add(ticks as Tick), bpm));
                }
                Some((TempoMap::new(&points), *rate))
            }
        };
        let tick = |at: u64| -> Tick {
            let tick = match (&map, clock) {
                (Some((map, rate)), _) => map.tick(at as f64 / rate).round() as i128,
                // From the start each time, so that nothing adds up.
                (_, Clock::Beats(per)) => (at as i128 * PPQ as i128 * 2 + *per as i128) / (2 * *per as i128),
                _ => 0,
            };
            tick.clamp(0, LATEST as i128 * 2) as Tick + from
        };
        // Only what is new is sorted: there may be thousands of patterns.
        let (start, words, texts, signatures) = (self.events.len(), self.words.len(), self.texts.len(), self.signatures.len());
        for (i, t) in tracks.iter().enumerate() {
            let track = number(i);
            for (at, chan, what) in &t.events {
                let at = tick(*at);
                self.late |= at > LATEST && matches!(what, What::On { .. });
                let at = at.min(LATEST + 1);
                self.events.push(Event { at, track, chan: *chan, what: *what });
                self.end = self.end.max(at);
            }
            for (at, kind, text) in &t.texts {
                let at = tick(*at);
                if at > LATEST {
                    continue;
                }
                match *kind {
                    meta::LYRIC if self.words.len() < MOST_WORDS => self.words.push((at, track, text.clone())),
                    meta::TEXT if self.texts.len() < MOST_WORDS => self.texts.push((at, track, text.clone())),
                    meta::MARKER if self.markers.len() < MOST_MARKERS => {
                        let name = line_of(text, 80);
                        if !name.is_empty() {
                            self.markers.push(Marker { tick: at, name });
                        }
                    }
                    _ => {}
                }
            }
            self.exact.extend(t.exact.iter().map(|(at, key, text)| ((track, tick(*at), *key), text.clone())));
            self.signatures.extend(t.signatures.iter().map(|(at, s)| (tick(*at), *s)));
        }
        self.tempos.extend(tempos.iter().map(|(at, m)| (tick(*at), *m)).filter(|t| t.0 <= LATEST));
        self.events[start..].sort_by_key(|e| e.at);
        self.signatures[signatures..].sort_by_key(|s| s.0);
        self.words[words..].sort_by_key(|w| w.0);
        self.texts[texts..].sort_by_key(|w| w.0);
    }

    /// The time signature that holds longest, and how often it changes.
    fn signature(&self) -> (Option<(u8, u8)>, usize) {
        // Of several at the same moment the last one counts, as for tempo.
        let mut all: Vec<(Tick, (u8, u8))> = Vec::new();
        for s in &self.signatures {
            if all.last().is_some_and(|l| l.0 == s.0) {
                all.pop();
            }
            all.push(*s);
        }
        let changes = all.windows(2).filter(|w| w[0].1 != w[1].1).count();
        let mut long: Vec<((u8, u8), Tick)> = Vec::new();
        for (i, (from, s)) in all.iter().enumerate() {
            let to = all.get(i + 1).map_or(self.end, |n| n.0);
            let time = (to - from).max(0);
            match long.iter_mut().find(|l| l.0 == *s) {
                Some(l) => l.1 += time,
                None => long.push((*s, time)),
            }
        }
        // Of two that hold as long, the first.
        let best = long.into_iter().reduce(|a, b| if b.1 > a.1 { b } else { a });
        (best.map(|b| b.0), changes)
    }

    fn tempo(&self, remarks: &mut Vec<String>) -> Vec<TempoPoint> {
        let mut out: Vec<TempoPoint> = Vec::new();
        for (tick, micros) in &self.tempos {
            let bpm = bpm(*micros).clamp(SLOWEST, FASTEST);
            if out.last().is_some_and(|p| p.tick == *tick) {
                out.pop();
            }
            if out.last().is_none_or(|p| p.bpm != bpm) {
                out.push(TempoPoint::new(*tick, bpm));
            }
        }
        if out.len() > MOST_TEMPOS {
            out.truncate(MOST_TEMPOS);
            remarks.push(format!("Only the first {MOST_TEMPOS} changes of tempo are here."));
        }
        // Until the first one it is 120.
        if out.first().is_some_and(|p| p.tick > 0) {
            out.insert(0, TempoPoint::new(0, 120.0));
        }
        out
    }

    fn music(mut self, file: &File) -> Result<Music, String> {
        let mut m = Music::default();
        let mut remarks = Vec::new();
        // What a pattern has after its last note lies in the next one.
        self.tempos.sort_by_key(|t| t.0);
        self.signatures.sort_by_key(|s| s.0);
        self.words.sort_by_key(|w| w.0);
        self.texts.sort_by_key(|t| t.0);
        m.tempo = self.tempo(&mut remarks);
        let (signature, others) = self.signature();
        m.signature = signature;
        if others > 0 {
            let times = if others == 1 { "once".into() } else { format!("{others} times") };
            remarks.push(format!("The time signature changes {times} in the file; a song here has one, so it has the one that holds longest."));
        }
        m.key = file.tracks.iter().find_map(|t| t.keys.first().copied());
        self.markers.sort_by_key(|x| x.tick);
        m.markers = std::mem::take(&mut self.markers);

        let mut parts = self.parts(&mut remarks);
        if parts.is_empty() {
            return Err(if file.cut { "it is damaged, and there are no notes left in it" } else { "there are no notes in it" }.into());
        }
        self.name(file, &mut parts, &mut m);
        self.lyrics(&mut parts, &mut m, &mut remarks);
        if file.cut {
            remarks.insert(0, "The file ends too early or is damaged: this is what could be read.".into());
        }
        if self.late || file.crowded {
            remarks.push("The file has more in it than fits a song: only the beginning is here.".into());
        }
        if self.patterns > 1 {
            remarks.push(format!("The file has {} patterns: they are one after the other.", self.patterns));
        }
        m.parts = parts.into_iter().map(|p| p.part).collect();
        m.remarks = remarks;
        Ok(m)
    }

    fn name(&self, file: &File, parts: &mut [Playing], m: &mut Music) {
        // The first track names the song, unless it is one instrument of
        // several.
        let alone = file.format != 1 || file.tracks.len() == 1 || parts.iter().all(|p| p.track != 0);
        let dull = ["tempo", "tempo track", "conductor", "conductor track", "master track", "untitled", "sequence"];
        m.name = file.tracks.first().filter(|_| alone).and_then(|t| t.text(meta::NAME)).unwrap_or_default();
        if dull.contains(&m.name.to_lowercase().as_str()) {
            m.name.clear();
        }
        // The others name their instruments. One that has several counts them.
        let mut count = HashMap::new();
        for p in parts.iter_mut().filter(|p| self.patterns == 0 && !(alone && p.track == 0)) {
            let of = file.tracks.get(p.track as usize);
            let Some(name) = of.and_then(|t| t.text(meta::NAME).or_else(|| t.text(meta::INSTRUMENT))) else { continue };
            let n = count.entry(p.track).or_insert(0);
            *n += 1;
            p.part.name = if *n == 1 { name } else { format!("{name} {n}") };
        }
        // Karaoke files have title and singer on lines of their own.
        let mut titles = self.texts.iter().filter_map(|t| t.2.trim().strip_prefix("@T")).map(|t| line_of(t, 80));
        if let Some(t) = titles.next() {
            m.name = t;
        }
        let mut about: Vec<String> = titles.collect();
        let rights = file.tracks.iter().flat_map(|t| &t.texts).filter(|t| t.1 == meta::RIGHTS).map(|t| line_of(&t.2, 400));
        about.extend(rights);
        let words = |t: &&(Tick, u16, String)| t.0 == 0 && !words::is_remark(&t.2);
        about.extend(self.texts.iter().filter(words).map(|t| t.2.replace('\r', "\n").trim().to_string()));
        about.retain(|s| !s.is_empty());
        about.dedup();
        about.truncate(50);
        m.about = about.join("\n").chars().take(4000).collect();
    }

    fn lyrics(&self, parts: &mut [Playing], m: &mut Music, remarks: &mut Vec<String>) {
        let mut by_track: BTreeMap<u16, Vec<(Tick, String)>> = BTreeMap::new();
        for (at, track, text) in &self.words {
            by_track.entry(*track).or_default().push((*at, text.clone()));
        }
        // Older karaoke files have the words in plain text.
        let plain = by_track.is_empty();
        if plain {
            for (at, track, text) in self.texts.iter().filter(|t| !words::is_remark(&t.2)) {
                by_track.entry(*track).or_default().push((*at, text.clone()));
            }
            by_track.retain(|_, w| w.len() > 3 && w.last().map(|w| w.0) > w.first().map(|w| w.0));
        }
        for (track, words) in by_track {
            let fit = |p: &Playing| if p.part.voice.drums || p.exact { 0.0 } else { words::fit(&words, &p.part.notes) };
            if parts.iter().any(|p| p.track == track && p.exact) {
                continue;
            }
            // They belong to a part of their own track, if there is one.
            let own = parts.iter().any(|p| p.track == track && !p.part.voice.drums);
            let of = |p: &Playing| if own && p.track != track { -1.0 } else { fit(p) };
            let best = parts.iter().map(of).enumerate().max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
            match best {
                Some((i, fit)) if fit >= 0.6 || (own && fit >= 0.3) => words::lay(&words, &mut parts[i].part.notes),
                _ if plain => {}
                _ => {
                    let text = words.iter().map(|w| w.1.replace(['\r', '/', '\\'], "\n")).collect::<String>();
                    m.words = format!("{}\n\n{}", m.words, text.trim()).trim().chars().take(20_000).collect();
                }
            }
        }
        if !m.words.is_empty() {
            remarks.push("The words in the file fit the notes of no part, so they are in the notes about the song.".into());
        }
    }

    fn parts(&self, remarks: &mut Vec<String>) -> Vec<Playing> {
        // Events of each instrument, and everything on each channel that
        // isn't a note.
        let mut own: BTreeMap<(u16, u8), Vec<u32>> = BTreeMap::new();
        let mut on_channel: BTreeMap<u8, Vec<u32>> = BTreeMap::new();
        for (i, e) in self.events.iter().enumerate().filter(|(_, e)| e.at <= LATEST) {
            own.entry((e.track, e.chan)).or_default().push(i as u32);
            if Kind::of(&e.what).is_some() {
                on_channel.entry(e.chan).or_default().push(i as u32);
            }
        }
        own.retain(|_, l| l.iter().any(|i| matches!(self.events[*i as usize].what, What::On { .. })));
        let mut parts = Vec::new();
        let mut more = false;
        let mut room = MOST_NOTES;
        let mut wide = false;
        for ((track, chan), mine) in own {
            let left = MOST_PARTS - parts.len();
            if left == 0 {
                more = true;
                break;
            }
            // A track that sets its volume means itself. If it doesn't,
            // another one of the same channel may do it for both.
            let kinds: BTreeSet<Kind> = mine.iter().filter_map(|i| Kind::of(&self.events[*i as usize].what)).collect();
            let foreign = on_channel.get(&chan).into_iter().flatten().filter(|i| {
                let e = &self.events[**i as usize];
                e.track != track && Kind::of(&e.what).is_some_and(|k| !kinds.contains(&k))
            });
            let mut all: Vec<u32> = foreign.copied().collect();
            let from = all.len();
            all.extend(&mine);
            if from > 0 {
                // What others set at the same moment holds for the note.
                let mut order: Vec<(Tick, bool, u32)> =
                    all.iter().enumerate().map(|(n, i)| (self.events[*i as usize].at, n >= from, *i)).collect();
                order.sort();
                all = order.into_iter().map(|o| o.2).collect();
            }
            let mut hand = Player::new(chan % 16 == 9);
            for i in all {
                let e = &self.events[i as usize];
                if room == 0 && matches!(e.what, What::On { .. }) {
                    continue;
                }
                room -= hand.follow(e.at, e.what) as usize;
            }
            wide |= hand.wide;
            let exact = |at: Tick, key: u8| self.exact.get(&(track, at, key)).cloned();
            // One that changes its program is several.
            more |= hand.voices.len() > left;
            parts.extend(hand.parts(track, &exact, left));
        }
        if more {
            remarks.push(format!("The file has more than {MOST_PARTS} parts: only the first {MOST_PARTS} are here."));
        }
        if room == 0 {
            remarks.push(format!("The file has more than {MOST_NOTES} notes: the rest is missing."));
        }
        if wide {
            remarks.push("Some notes are bent by more than an octave: here an octave is the most.".into());
        }
        parts
    }
}

/// What events set, as far as one track can speak for another.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Program,
    Bank,
    Volume,
    Expression,
    Pan,
    Wheel,
    Pressure,
    Bend,
    BendRange,
    Pedal,
}

impl Kind {
    fn of(w: &What) -> Option<Kind> {
        Some(match w {
            What::Program(_) => Kind::Program,
            What::Pressure(_) => Kind::Pressure,
            What::Bend(_) => Kind::Bend,
            What::Control { n, .. } => match *n {
                cc::BANK => Kind::Bank,
                cc::VOLUME => Kind::Volume,
                cc::EXPRESSION => Kind::Expression,
                cc::PAN => Kind::Pan,
                cc::WHEEL => Kind::Wheel,
                cc::PEDAL => Kind::Pedal,
                cc::DATA | cc::FINE_DATA => Kind::BendRange,
                n if cc::RPN.contains(&n) || cc::NRPN.contains(&n) => Kind::BendRange,
                _ => return None,
            },
            _ => return None,
        })
    }
}

/// A part, and where it is from.
struct Playing {
    track: u16,
    part: Part,
    /// It has the lyrics that we wrote ourselves.
    exact: bool,
}

/// Follows one instrument through the song.
struct Player {
    drums: bool,
    voice: Voice,
    /// Every sound that the part is played with, in order of appearance.
    voices: Vec<Voice>,
    /// With the place of their sound in `voices`.
    notes: Vec<(usize, Note)>,
    /// Places in `notes`, by key: struck, and then only kept by the pedal.
    down: Vec<VecDeque<u32>>,
    kept: Vec<Vec<u32>>,
    pedal: bool,
    /// Where the pitch of the next note comes from.
    glide: Option<(Tick, u8)>,
    /// Notes that a slide leaves, and when.
    left: Vec<(u32, Tick)>,
    volume: f32,
    expression: f32,
    levels: Vec<(Tick, f32)>,
    pans: Vec<(Tick, f32)>,
    wheel: Vec<(Tick, f32)>,
    pressure: Vec<(Tick, f32)>,
    bends: Vec<(Tick, f32)>,
    bend: u16,
    /// Semitones that a bend goes at most, and which setting is being set.
    range: (u8, u8),
    setting: (u8, u8),
    wide: bool,
}

impl Player {
    fn new(drums: bool) -> Self {
        Self {
            drums,
            voice: Voice { program: 0, drums },
            voices: Vec::new(),
            notes: Vec::new(),
            down: vec![VecDeque::new(); 128],
            kept: vec![Vec::new(); 128],
            pedal: false,
            glide: None,
            left: Vec::new(),
            volume: USUAL_VOLUME,
            expression: 127.0,
            levels: Vec::new(),
            pans: Vec::new(),
            wheel: Vec::new(),
            pressure: Vec::new(),
            bends: Vec::new(),
            bend: 8192,
            range: (2, 0),
            setting: (127, 127),
            wide: false,
        }
    }

    fn end(&mut self, note: u32, at: Tick) {
        let n = &mut self.notes[note as usize].1;
        n.len = (at - n.start).max(1);
    }

    fn let_go(&mut self, key: usize, at: Tick) {
        for n in std::mem::take(&mut self.kept[key]) {
            self.end(n, at);
        }
    }

    fn silence(&mut self, at: Tick) {
        for key in 0..128 {
            self.let_go(key, at);
            for n in std::mem::take(&mut self.down[key]) {
                self.end(n, at);
            }
        }
    }

    fn set_bend(&mut self, at: Tick) {
        let st = bent(self.bend) * (self.range.0 as f32 + self.range.1 as f32 / 100.0);
        self.wide |= st.abs() > WIDEST + 0.01;
        self.bends.push((at, st.clamp(-WIDEST, WIDEST)));
    }

    /// Whether it was a note.
    fn follow(&mut self, at: Tick, what: What) -> bool {
        match what {
            What::On { key, vel } => {
                self.let_go(key as usize, at);
                let voice = match self.voices.iter().position(|v| *v == self.voice) {
                    Some(i) => i,
                    None => {
                        self.voices.push(self.voice);
                        self.voices.len() - 1
                    }
                };
                let slide = self.glide.take().filter(|g| g.0 == at);
                if let Some(n) = slide.and_then(|(_, from)| self.down[from as usize].back()) {
                    self.left.push((*n, at));
                }
                self.down[key as usize].push_back(self.notes.len() as u32);
                let note = Note { start: at, len: 1, key, vel: vel as f32 / 127.0, slide: slide.is_some(), ..Default::default() };
                self.notes.push((voice, note));
                return true;
            }
            What::Off { key } => {
                let key = key as usize;
                // The oldest first: of two on the same key it is the one
                // that has been cut off by the other.
                let Some(n) = self.down[key].pop_front() else { return false };
                if self.pedal && !self.drums {
                    self.kept[key].push(n);
                } else {
                    self.end(n, at);
                }
            }
            What::Program(p) => self.voice.program = p,
            What::Pressure(v) => self.pressure.push((at, v as f32 / 127.0)),
            What::Bend(v) => {
                self.bend = v;
                self.set_bend(at);
            }
            What::End => {
                self.pedal = false;
                self.silence(at);
            }
            What::Control { n, value } => self.control(at, n, value),
        }
        false
    }

    fn control(&mut self, at: Tick, n: u8, value: u8) {
        let v = value as f32;
        match n {
            // The second kind of General MIDI has drums on any channel.
            cc::BANK => self.voice.drums = self.drums || value == 120,
            cc::WHEEL => self.wheel.push((at, v / 127.0)),
            cc::VOLUME | cc::EXPRESSION => {
                *(if n == cc::VOLUME { &mut self.volume } else { &mut self.expression }) = v;
                self.levels.push((at, level(self.volume, self.expression)));
            }
            cc::PAN => self.pans.push((at, pan(v))),
            cc::PEDAL => {
                self.pedal = value >= 64;
                if !self.pedal {
                    (0..128).for_each(|k| self.let_go(k, at));
                }
            }
            cc::GLIDE_FROM => self.glide = Some((at, value)),
            // A maker's own setting: what follows isn't about bends.
            n if cc::NRPN.contains(&n) => self.setting = (127, 127),
            100 => self.setting.1 = value,
            101 => self.setting.0 = value,
            cc::DATA | cc::FINE_DATA if self.setting == (0, 0) => {
                *(if n == cc::DATA { &mut self.range.0 } else { &mut self.range.1 }) = value;
                if self.bend != 8192 {
                    self.set_bend(at);
                }
            }
            cc::RESET => {
                self.pedal = false;
                (0..128).for_each(|k| self.let_go(k, at));
                (self.expression, self.bend) = (127.0, 8192);
                if !self.levels.is_empty() {
                    self.levels.push((at, level(self.volume, self.expression)));
                }
                for l in [&mut self.wheel, &mut self.pressure, &mut self.bends] {
                    if !l.is_empty() {
                        l.push((at, 0.0));
                    }
                }
            }
            cc::SOUND_OFF | cc::NOTES_OFF => self.silence(at),
            _ => {}
        }
    }

    /// One for each sound, `most` at most.
    fn parts(mut self, track: u16, exact: &dyn Fn(Tick, u8) -> Option<String>, most: usize) -> Vec<Playing> {
        // Without an end of the track.
        let last = self.notes.iter().map(|n| n.1.end()).max().unwrap_or(0);
        self.silence(last);
        // The note that a slide leaves is written longer than it is, so that
        // others hear the two as one.
        for (n, at) in &self.left {
            let n = &mut self.notes[*n as usize].1;
            if n.end() == at + SLUR && *at > n.start {
                n.len = at - n.start;
            }
        }
        let mut found = false;
        for (_, n) in &mut self.notes {
            if let Some(l) = exact(n.start, n.key) {
                n.lyric = l;
                found = true;
            }
        }
        let mut out = Vec::new();
        for (i, voice) in self.voices.iter().enumerate().take(most) {
            let mut notes: Vec<Note> = self.notes.iter().filter(|n| n.0 == i).map(|n| n.1.clone()).collect();
            notes.sort_by_key(|n| (n.start, n.key));
            let from = notes.first().map_or(0, |n| n.start);
            let to = notes.iter().map(Note::end).max().unwrap_or(0);
            let mut p = Part { voice: *voice, notes, ..Default::default() };
            let gain = moves(&self.levels, 0.0, from, to);
            let pan = moves(&self.pans, 0.0, from, to);
            (p.gain_db, p.pan) = (gain[0].1, pan[0].1);
            // How far each may be from what the file says: one step of its
            // numbers, for the level what no one hears.
            for (target, steps, fine) in [
                (Target::Gain, gain, 0.25),
                (Target::Pan, pan, 1.0 / 63.0),
                (Target::Wheel, moves(&self.wheel, 0.0, from, to), 1.0 / 127.0),
                (Target::Bend, moves(&self.bends, 0.0, from, to), 0.01),
                (Target::Pressure, moves(&self.pressure, 0.0, from, to), 1.0 / 127.0),
            ] {
                let still = steps.iter().all(|s| s.1 == steps[0].1);
                if still && (steps[0].1 == 0.0 || matches!(target, Target::Gain | Target::Pan)) {
                    continue;
                }
                let mut l = Lane::new(target);
                l.points = points(&steps, fine);
                l.points.truncate(MOST_POINTS);
                p.lanes.push(l);
            }
            out.push(Playing { track, part: p, exact: found });
        }
        out
    }
}

/// What a controller says while the part plays, beginning with where it
/// stands at the first note; never empty.
fn moves(all: &[(Tick, f32)], usual: f32, from: Tick, to: Tick) -> Vec<(Tick, f32)> {
    let first = all.partition_point(|s| s.0 <= from);
    let mut out = vec![(0, all[..first].last().map_or(usual, |s| s.1))];
    for s in all[first..].iter().take_while(|s| s.0 < to) {
        if out.last().is_some_and(|l| l.0 == s.0) {
            out.pop();
        }
        if out.last().is_none_or(|l| l.1 != s.1) {
            out.push(*s);
        }
    }
    out
}

/// Steps closer together than this are one movement.
const PAUSE: Tick = PPQ / 4;

/// Points for an automation lane: hands move evenly, so what the file has
/// as many small steps becomes few straight lines, off by `fine` at most.
fn points(steps: &[(Tick, f32)], fine: f32) -> Vec<Point> {
    let holds = |i: usize| {
        let Some(next) = steps.get(i + 1) else { return false };
        // Small steps far apart are a slow movement all the same.
        next.0 - steps[i].0 > PAUSE && (next.1 - steps[i].1).abs() > 2.5 * fine
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < steps.len() {
        let (t0, v0) = steps[i];
        let hold = holds(i);
        out.push(Point { tick: t0, value: v0, bend: 0.0, hold });
        if hold {
            i += 1;
            continue;
        }
        // As far as one line goes near all steps between.
        let (mut low, mut high) = (f32::NEG_INFINITY, f32::INFINITY);
        let mut to = i + 1;
        for (k, (t, v)) in steps.iter().enumerate().skip(i + 1) {
            let run = (t - t0) as f32;
            let slope = (v - v0) / run;
            if slope >= low && slope <= high {
                to = k;
            }
            low = low.max(slope - fine / run);
            high = high.min(slope + fine / run);
            if low > high || holds(k) {
                break;
            }
        }
        i = to;
    }
    out
}
