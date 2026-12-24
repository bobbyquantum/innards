//! From a song to bytes, as it sounds.

use super::*;
use crate::model::{Project, SCALES, Target, Track, TrackKind};
use crate::score::{self, Struck};
use crate::studio::open;

/// How far apart the steps of moving controllers are at least.
const STEP: Tick = PPQ / 48;
/// Instruments on one port: sixteen channels less the drums.
const MELODIC: usize = 15;
const DRUMS: u8 = 9;

pub struct Written {
    pub bytes: Vec<u8>,
    /// What isn't in it, as sentences for the user.
    pub remarks: Vec<String>,
}

/// Format 1 with 960 ticks per quarter note: a track with tempo and markers,
/// then one for each instrument. `voice` says what General MIDI has for one.
pub fn write(p: &Project, voice: impl Fn(&Track) -> Voice) -> Result<Written, String> {
    let mut remarks = Vec::new();
    // A track in a muted group is silent, although it isn't muted itself.
    let muted = |t: &Track| {
        let up = |from: &Option<u64>| p.tracks.iter().find(|b| Some(b.id) == *from).map(|b| &**b);
        std::iter::successors(up(&t.output), |b| up(&b.output)).take(64).any(|b| b.strip.mute)
    };
    let open = open(p);
    let sounds = |t: &Track| open.get(&t.id).is_some_and(|o| o.0) && !muted(t);
    let mut parts = Vec::new();
    let (mut silent, mut recorded) = (0, 0);
    for t in &p.tracks {
        recorded += (t.kind == TrackKind::Audio && !t.clips.is_empty()) as usize;
        if t.kind != TrackKind::Instrument {
            continue;
        }
        let notes: Vec<Struck> = score::struck(t).into_iter().filter(|n| (0..LATEST).contains(&n.on)).collect();
        match () {
            _ if notes.is_empty() => {}
            _ if !sounds(t) => silent += 1,
            _ => parts.push((t, notes)),
        }
    }
    if parts.is_empty() {
        return Err(if silent > 0 { "every track with notes is muted" } else { "there are no notes in the song" }.into());
    }
    if silent > 0 {
        remarks.push(count(silent, "track is muted and not in it", "tracks are muted and not in it"));
    }
    if recorded > 0 {
        remarks.push(count(recorded, "audio track is not in it", "audio tracks are not in it"));
    }
    // All of them, so that they stay in balance.
    let over = parts.iter().map(|(t, _)| loudness(t)).fold(f32::MIN, f32::max) - loudest();
    // Less than that is less than a step of the numbers.
    let less = if over > 0.05 { over } else { 0.0 };
    if less > 0.0 {
        remarks.push(format!("All tracks are {less:.1} dB quieter in it, because MIDI files can't go louder."));
    }
    let end = parts.iter().flat_map(|(_, n)| n).map(|n| n.off).max().unwrap_or(0).min(LATEST);

    let mut chunks = vec![conductor(p, end)];
    let (mut melodic, mut drums) = (0, 0);
    let mut knobs = false;
    for (t, notes) in &parts {
        let voice = voice(t);
        let (port, chan) = if voice.drums {
            drums += 1;
            (drums - 1, DRUMS)
        } else {
            melodic += 1;
            let chan = ((melodic - 1) % MELODIC) as u8;
            ((melodic - 1) / MELODIC, chan + (chan >= DRUMS) as u8)
        };
        // More ports than there are numbers for: then they share.
        chunks.push(instrument(t, notes, voice, less, (port % 16) as u8, chan, end));
        knobs |= t.automation.iter().any(|l| !l.off && matches!(l.target, Target::Param { .. } | Target::Send(_)));
    }
    if knobs {
        remarks.push("What moves knobs and sends is not in it: only volume, pan, wheel, bend and pressure.".into());
    }
    if melodic > MELODIC {
        remarks.push("It needs more than 16 channels: programs that know only one port play some tracks with a wrong sound.".into());
    } else if drums > 1 {
        remarks.push("Programs that know only one port give all drums the same kit and volume.".into());
    }
    let mut bytes = b"MThd\0\0\0\x06\0\x01".to_vec();
    bytes.extend((chunks.len() as u16).to_be_bytes());
    bytes.extend((PPQ as u16).to_be_bytes());
    for c in chunks {
        bytes.extend(b"MTrk");
        bytes.extend((c.len() as u32).to_be_bytes());
        bytes.extend(c);
    }
    Ok(Written { bytes, remarks })
}

fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("One {one}.") } else { format!("{n} {many}.") }
}

/// What comes first of all that happens at once.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Turn {
    Setup,
    Off,
    Control,
    On,
}

#[derive(Default)]
struct Events(Vec<(Tick, Turn, Vec<u8>)>);

impl Events {
    fn add(&mut self, at: Tick, turn: Turn, bytes: &[u8]) {
        self.0.push((at, turn, bytes.to_vec()));
    }

    fn meta(&mut self, at: Tick, turn: Turn, kind: u8, data: &[u8]) {
        let mut b = vec![0xff, kind];
        number(&mut b, data.len() as u32);
        b.extend(data);
        self.0.push((at, turn, b));
    }

    /// The body of a track chunk that lasts until `end`.
    fn bytes(mut self, end: Tick) -> Vec<u8> {
        self.0.sort_by_key(|e| (e.0, e.1));
        let mut out = Vec::new();
        let (mut at, mut running) = (0, 0);
        for (tick, _, bytes) in &self.0 {
            number(&mut out, (tick - at) as u32);
            at = *tick;
            // The status is left out where it is the same as before.
            let status = bytes[0];
            out.extend(&bytes[(status == running) as usize..]);
            running = if status < 0xf0 { status } else { 0 };
        }
        number(&mut out, (end - at).max(0) as u32);
        out.extend([0xff, meta::END, 0]);
        out
    }
}

/// Seven bits at a time, the highest first.
fn number(out: &mut Vec<u8>, x: u32) {
    for shift in [21, 14, 7] {
        if x >> shift > 0 {
            out.push((x >> shift & 0x7f) as u8 | 0x80);
        }
    }
    out.push((x & 0x7f) as u8);
}

fn conductor(p: &Project, end: Tick) -> Vec<u8> {
    use Turn::*;
    let mut e = Events::default();
    e.meta(0, Setup, meta::NAME, p.name.as_bytes());
    if !p.artist.is_empty() {
        e.meta(0, Setup, meta::TEXT, format!("by {}", p.artist).as_bytes());
    }
    if !p.notes.is_empty() {
        e.meta(0, Setup, meta::TEXT, p.notes.as_bytes());
    }
    let (n, d) = p.signature;
    if d.is_power_of_two() {
        // A click per quarter note, and eight 1/32 in one.
        e.meta(0, Setup, meta::SIGNATURE, &[n, d.trailing_zeros() as u8, 24, 8]);
    }
    if let Some((sharps, minor)) = signs(p.key) {
        e.meta(0, Setup, meta::KEY, &[sharps as u8, minor as u8]);
    }
    for (at, bpm) in p.tempo_map().steps().take_while(|t| t.0 < end) {
        let micros = ((60e6 / bpm).round() as u32).min(0xff_ffff).to_be_bytes();
        e.meta(at, Control, meta::TEMPO, &micros[1..]);
    }
    for m in p.markers.iter().filter(|m| (0..LATEST).contains(&m.tick)) {
        e.meta(m.tick, Control, meta::MARKER, m.name.as_bytes());
    }
    let end = e.0.iter().map(|e| e.0).max().unwrap_or(0).max(end);
    e.bytes(end)
}

/// Sharps (or flats, below zero) of a key, and whether it is minor. Files
/// know no other scales, so it is the one with the same third.
fn signs(key: Key) -> Option<(i8, bool)> {
    let has = |step: u8| SCALES.get(key.scale as usize).is_some_and(|s| s.1.contains(&step));
    let minor = match (has(3), has(4)) {
        (true, false) => true,
        (false, true) => false,
        _ => return None,
    };
    // Fifths up from C, from D♭ major round to F♯ major.
    let major = (key.root + if minor { 3 } else { 0 }) as i32;
    Some((((major * 7 + 5).rem_euclid(12) - 5) as i8, minor))
}

/// The loudest that the fader of a track goes, in dB.
fn loudness(t: &Track) -> f32 {
    let moves = t.lane(&Target::Gain).filter(|l| !l.off && !l.points.is_empty());
    moves.map_or(t.strip.gain_db, |l| l.points.iter().map(|p| p.value).fold(f32::MIN, f32::max).min(score::gain_spec().max))
}

fn instrument(t: &Track, notes: &[Struck], voice: Voice, less: f32, port: u8, chan: u8, end: Tick) -> Vec<u8> {
    use Turn::*;
    let mut e = Events::default();
    let set = |n: u8, v: u8| [0xb0 | chan, n, v];
    let lane = |target: Target| t.automation.iter().find(|l| l.target == target);
    e.meta(0, Setup, meta::NAME, t.name.as_bytes());
    if port > 0 {
        e.meta(0, Setup, meta::PORT, &[port]);
    }
    e.add(0, Setup, &[0xc0 | chan, voice.program & 0x7f]);
    e.add(0, Setup, &set(cc::VOLUME, volume(t.strip.gain_db, less)));
    e.add(0, Setup, &set(cc::PAN, pan_value(t.strip.pan)));
    if lane(Target::Bend).is_some_and(|l| !l.off && !l.points.is_empty()) {
        // Bends go up to an octave; usual are two semitones.
        for (n, v) in [(cc::RPN[1], 0), (cc::RPN[0], 0), (cc::DATA, WIDEST as u8), (cc::FINE_DATA, 0), (cc::RPN[1], 127), (cc::RPN[0], 127)] {
            e.add(0, Setup, &set(n, v));
        }
    }
    for (target, usual) in [
        (Target::Gain, volume(t.strip.gain_db, less) as u16),
        (Target::Pan, pan_value(t.strip.pan) as u16),
        (Target::Wheel, 0),
        (Target::Pressure, 0),
        (Target::Bend, 8192),
    ] {
        let value = |x: f32| match target {
            Target::Gain => volume(x, less) as u16,
            Target::Pan => pan_value(x) as u16,
            Target::Bend => bend_value(x / WIDEST),
            _ => (x * 127.0).round().clamp(0.0, 127.0) as u16,
        };
        for (at, v) in lane(target.clone()).map_or_else(Vec::new, |l| steps(l, usual, end, value)) {
            match target {
                Target::Gain => e.add(at, Control, &set(cc::VOLUME, v as u8)),
                Target::Pan => e.add(at, Control, &set(cc::PAN, v as u8)),
                Target::Wheel => e.add(at, Control, &set(cc::WHEEL, v as u8)),
                Target::Pressure => e.add(at, Control, &[0xd0 | chan, v as u8]),
                _ => e.add(at, Control, &[0xe0 | chan, v as u8 & 0x7f, (v >> 7) as u8]),
            }
        }
    }

    // Slides first: they leave the notes that end where they begin.
    let of = |n: &Struck| t.clips.get(n.from.0).and_then(|c| c.notes()?.get(n.from.1));
    let mut order: Vec<usize> = (0..notes.len()).collect();
    order.sort_by_key(|i| (notes[*i].on, of(&notes[*i]).is_none_or(|n| !n.slide), notes[*i].key));
    let mut off: Vec<Tick> = notes.iter().map(|n| n.off.min(end)).collect();
    let mut from = vec![None; notes.len()];
    let mut latest = None;
    let mut sounding: Vec<usize> = Vec::new();
    for &i in &order {
        let n = &notes[i];
        sounding.retain(|s| notes[*s].off >= n.on);
        if of(n).is_some_and(|n| n.slide) {
            let source = sounding.iter().copied().rfind(|s| notes[*s].on < n.on);
            // With nothing to come from it comes from itself.
            from[i] = Some(notes[source.or(latest).unwrap_or(i)].key);
            if let Some(s) = source.filter(|s| off[*s] == n.on && notes[*s].key != n.key) {
                off[s] += SLUR;
            }
        }
        latest = Some(i);
        sounding.push(i);
    }
    // A note must be over before its key is struck again.
    let mut next = [Tick::MAX; 128];
    for &i in order.iter().rev() {
        let key = notes[i].key as usize;
        off[i] = off[i].min(next[key]);
        next[key] = notes[i].on;
    }

    let mut sung = None;
    for &i in &order {
        let (n, Some(note)) = (&notes[i], of(&notes[i])) else { continue };
        let lyric = note.lyric.trim();
        if !lyric.is_empty() {
            let mut own = OURS.to_vec();
            own.push(n.key);
            own.extend(lyric.as_bytes());
            e.meta(n.on, On, meta::PRIVATE, &own);
            // Chords sing one word, however many notes have it.
            if sung != Some(n.on) {
                e.meta(n.on, On, meta::LYRIC, plain(lyric).as_bytes());
                sung = Some(n.on);
            }
        }
        if let Some(key) = from[i] {
            e.add(n.on, On, &set(cc::GLIDE_FROM, key));
        }
        let vel = (note.vel * 127.0).round().clamp(1.0, 127.0) as u8;
        e.add(n.on, On, &[0x90 | chan, n.key, vel]);
        e.add(off[i], Off, &[0x80 | chan, n.key, 64]);
    }
    let end = off.iter().copied().max().unwrap_or(0).max(end);
    e.bytes(end)
}

/// Lyrics for other programs: the letters, without how to sing them.
fn plain(lyric: &str) -> String {
    let out: String = lyric.chars().filter(|c| c.is_alphanumeric() || " '’-.,?!:;…".contains(*c)).collect();
    if out.trim().is_empty() { "-".into() } else { out }
}

/// What a lane says to a controller of few steps: only where it changes.
fn steps(l: &Lane, usual: u16, end: Tick, value: impl Fn(f32) -> u16) -> Vec<(Tick, u16)> {
    let Some(curve) = score::curves(l, &|_, _| None) else { return Vec::new() };
    let mut out = Vec::new();
    let mut now = usual;
    let mut say = |at: Tick| {
        let v = value(curve.at(at as f64));
        if v != now {
            now = v;
            out.push((at, v));
        }
    };
    say(0);
    for (i, p) in l.points.iter().enumerate().take_while(|(_, p)| p.tick < end) {
        if p.tick > 0 {
            say(p.tick);
        }
        let Some(next) = l.points.get(i + 1).filter(|n| !p.hold && n.value != p.value) else { continue };
        let mut at = p.tick.max(0) + STEP;
        while at < next.tick.min(end) {
            say(at);
            at += STEP;
        }
    }
    out
}
