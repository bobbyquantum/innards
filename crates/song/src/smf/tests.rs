use std::sync::Arc;

use super::*;
use crate::model::{Point, Project, Target, Track, TrackKind, beats};
use crate::score::{bend, struck};

/// A track chunk from events with their distance in ticks.
fn track(events: &[(u32, &[u8])]) -> Vec<u8> {
    let mut body = Vec::new();
    for (delta, bytes) in events {
        for shift in [21, 14, 7] {
            if delta >> shift > 0 {
                body.push((delta >> shift & 0x7f) as u8 | 0x80);
            }
        }
        body.push((delta & 0x7f) as u8);
        body.extend(*bytes);
    }
    body.extend([0, 0xff, 0x2f, 0]);
    let mut out = b"MTrk".to_vec();
    out.extend((body.len() as u32).to_be_bytes());
    out.extend(body);
    out
}

fn file(format: u16, division: u16, tracks: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"MThd\0\0\0\x06".to_vec();
    for x in [format, tracks.len() as u16, division] {
        out.extend(x.to_be_bytes());
    }
    tracks.iter().for_each(|t| out.extend(t));
    out
}

/// (start, length, key) in quarter notes.
fn played(p: &Part) -> Vec<(f64, f64, u8)> {
    let q = |t: Tick| t as f64 / PPQ as f64;
    p.notes.iter().map(|n| (q(n.start), q(n.len), n.key)).collect()
}

fn lane<'a>(p: &'a Part, t: &Target) -> &'a Lane {
    p.lanes.iter().find(|l| l.target == *t).unwrap_or_else(|| panic!("no lane {t:?}"))
}

/// What a lane says at a moment, as the engine reads it.
fn at(l: &Lane, tick: Tick) -> f32 {
    let i = l.points.partition_point(|p| p.tick <= tick);
    let (Some(a), b) = (l.points.get(i.max(1) - 1), l.points.get(i)) else { panic!("an empty lane") };
    match b {
        Some(b) if i > 0 && !a.hold => {
            a.value + (b.value - a.value) * bend((tick - a.tick) as f32 / (b.tick - a.tick) as f32, a.bend)
        }
        _ => a.value,
    }
}

#[test]
fn one_track_with_all_channels() {
    let t = track(&[
        (0, b"\xff\x03\x07My song"),
        (0, &[0xff, 0x51, 3, 0x07, 0xa1, 0x20]),
        (0, &[0xff, 0x58, 4, 6, 3, 24, 8]),
        (0, &[0xff, 0x59, 2, 0xfd, 1]),
        (0, &[0xff, 0x06, 5, b'V', b'e', b'r', b's', b'e']),
        // Someone's own, and a kind that nobody knows.
        (0, &[0xf0, 5, 0x7e, 0x7f, 9, 1, 0xf7]),
        (0, &[0xff, 0x60, 2, 1, 2]),
        (0, &[0xc0, 33]),
        (0, &[0xb0, 7, 100]),
        (0, &[0xb1, 7, 50]),
        (0, &[0xb1, 10, 0]),
        (0, &[0x90, 40, 127]),
        // The status is left out where it stays the same.
        (0, &[47, 64]),
        (0, &[0x99, 36, 100]),
        (96, &[0x80, 40, 0]),
        (0, &[0x90, 47, 0]),
        (0, &[0x89, 36, 0]),
        (0, &[0x91, 60, 90]),
        (192, &[60, 0]),
    ]);
    let m = read(&file(0, 96, &[t])).unwrap();
    assert_eq!(m.name, "My song");
    assert_eq!(m.tempo, [TempoPoint::new(0, 120.0)]);
    assert_eq!(m.signature, Some((6, 8)));
    assert_eq!(m.key.map(|k| k.name()), Some("C minor".into()));
    assert_eq!(m.markers[0].name, "Verse");
    assert_eq!(m.parts.len(), 3);
    let [bass, other, drums] = &m.parts[..] else { unreachable!() };
    assert_eq!(bass.voice, Voice { program: 33, drums: false });
    assert_eq!(played(bass), [(0.0, 1.0, 40), (0.0, 1.0, 47)]);
    assert_eq!((bass.notes[0].vel, bass.gain_db, bass.pan), (1.0, 0.0, 0.0));
    assert_eq!(played(other), [(1.0, 2.0, 60)]);
    assert!((other.gain_db + 12.04).abs() < 0.01 && other.pan == -1.0);
    assert!(drums.voice.drums);
    assert!(m.remarks.is_empty(), "{:?}", m.remarks);
}

#[test]
fn tracks_have_their_own_names_sounds_and_levels() {
    // Many programs write every track on the first channel.
    let one = |name: &[u8], program: u8, volume: Option<u8>, key: u8| {
        let mut head = vec![0xff, 3, name.len() as u8];
        head.extend(name);
        let level = [0xb0, 7, volume.unwrap_or(0)];
        let on = [0x90, key, 80];
        let program = [0xc0, program];
        let mut e: Vec<(u32, &[u8])> = vec![(0, &head), (0, &program), (0, &on), (480, &[0x80, 60, 0]), (0, &[0x80, 64, 0])];
        if volume.is_some() {
            e.insert(1, (0, &level));
        }
        track(&e)
    };
    let tempo = track(&[(0, b"\xff\x03\x05Title"), (0, &[0xff, 0x51, 3, 0x09, 0x27, 0xc0])]);
    let m = read(&file(1, 480, &[tempo, one(b"Left", 0, Some(100), 60), one(b"Right", 40, None, 64)])).unwrap();
    assert_eq!((m.name.as_str(), m.tempo[0].bpm), ("Title", 100.0));
    let names: Vec<_> = m.parts.iter().map(|p| (p.name.as_str(), p.voice.program)).collect();
    assert_eq!(names, [("Left", 0), ("Right", 40)]);
}

#[test]
fn a_new_program_is_a_new_part() {
    let m = read(&file(
        0,
        480,
        &[track(&[
            (0, &[0xc0, 5]),
            (0, &[0x90, 60, 80]),
            (480, &[0xc0, 7]),
            (0, &[0x90, 62, 80]),
            (0, &[0x80, 60, 0]),
            (480, &[0x80, 62, 0]),
            (0, &[0xc0, 5]),
            (0, &[0x90, 64, 80]),
            (480, &[0x80, 64, 0]),
        ])],
    ))
    .unwrap();
    assert_eq!(m.parts.iter().map(|p| p.voice.program).collect::<Vec<_>>(), [5, 7]);
    assert_eq!(played(&m.parts[0]), [(0.0, 1.0, 60), (2.0, 1.0, 64)]);
}

#[test]
fn the_pedal_makes_notes_longer() {
    let m = read(&file(
        0,
        480,
        &[track(&[
            (0, &[0xb0, 64, 127]),
            (0, &[0x90, 60, 80]),
            (0, &[0x90, 64, 80]),
            (240, &[0x80, 60, 0]),
            // Struck again under the pedal: the string starts anew.
            (240, &[0x90, 60, 80]),
            (240, &[0x80, 60, 0]),
            (240, &[0xb0, 64, 0]),
            (480, &[0x80, 64, 0]),
            // Two on one key, each with an end, and one that has none.
            (0, &[0x90, 70, 80]),
            (240, &[0x90, 70, 80]),
            (240, &[0x80, 70, 0]),
            (240, &[0x80, 70, 0]),
            (0, &[0x90, 72, 80]),
            (480, &[0xb0, 7, 100]),
        ])],
    ))
    .unwrap();
    let want = [(0.0, 1.0, 60), (0.0, 3.0, 64), (1.0, 1.0, 60), (3.0, 1.0, 70), (3.5, 1.0, 70), (4.5, 1.0, 72)];
    assert_eq!(played(&m.parts[0]), want);
}

#[test]
fn hands_become_automation() {
    let mut e: Vec<(u32, Vec<u8>)> = vec![
        // Bends of an octave.
        (0, vec![0xb0, 101, 0]),
        (0, vec![0xb0, 100, 0]),
        (0, vec![0xb0, 6, 12]),
        (0, vec![0x90, 60, 80]),
    ];
    // A wheel that goes up evenly, and jumps back after a rest.
    e.extend((0..=127).map(|v| (4, vec![0xb0, 1, v])));
    e.push((960, vec![0xb0, 1, 0]));
    e.push((0, vec![0xe0, 0, 0]));
    e.push((480, vec![0xe0, 0x7f, 0x7f]));
    e.push((480, vec![0xd0, 127]));
    e.push((480, vec![0x80, 60, 0]));
    let e: Vec<(u32, &[u8])> = e.iter().map(|(d, b)| (*d, &b[..])).collect();
    let m = read(&file(0, 480, &[track(&e)])).unwrap();
    let p = &m.parts[0];
    let wheel = lane(p, &Target::Wheel);
    assert!(wheel.points.len() < 6, "{:?}", wheel.points);
    for v in 0..=127 {
        assert!((at(wheel, (v + 1) * 8) - v as f32 / 127.0).abs() < 1.6 / 127.0, "{v}");
    }
    assert_eq!(at(wheel, 128 * 8 + 1919), 1.0);
    assert_eq!(at(wheel, 128 * 8 + 1920), 0.0);
    let pitch = lane(p, &Target::Bend);
    assert_eq!((at(pitch, 0), at(pitch, 3000), at(pitch, 5000)), (0.0, -12.0, 12.0));
    assert_eq!(at(lane(p, &Target::Pressure), 1 << 20), 1.0);
    // With volumes that move, the strip has the first.
    let e: &[(u32, &[u8])] = &[(0, &[0xb0, 7, 80]), (0, &[0x90, 60, 80]), (480, &[0xb0, 11, 60]), (480, &[0x80, 60, 0])];
    let m = read(&file(0, 480, &[track(e)])).unwrap();
    let gain = lane(&m.parts[0], &Target::Gain);
    assert_eq!(at(gain, 0), m.parts[0].gain_db);
    assert!((at(gain, 960) - level(80.0, 60.0)).abs() < 1e-5);
}

#[test]
fn seconds_become_beats() {
    // 25 pictures a second with 40 steps each: milliseconds. At 90 beats per
    // minute a beat is two thirds of a second.
    let t = track(&[
        (0, &[0xff, 0x51, 3, 0x0a, 0x2c, 0x2b]),
        (0, &[0x90, 60, 80]),
        (2000, &[0x80, 60, 0]),
        (0, &[0x90, 62, 80]),
        (1000, &[0x80, 62, 0]),
    ]);
    let m = read(&file(0, u16::from_be_bytes([-25i8 as u8, 40]), &[t])).unwrap();
    assert_eq!(m.tempo, [TempoPoint::new(0, 90.0)]);
    let tempo = crate::TempoMap::new(&m.tempo);
    let n = &m.parts[0].notes;
    for (tick, second) in [(n[0].end(), 2.0), (n[1].start, 2.0), (n[1].end(), 3.0)] {
        assert!((tempo.seconds(tick as f64) - second).abs() < 0.001, "{tick}");
    }
}

#[test]
fn nothing_drifts_at_any_resolution() {
    for per in [24u16, 96, 100, 120, 384, 480, 960, 1023, 15360, 32767] {
        let steps: Vec<(u32, [u8; 3])> =
            (0..4000).map(|i| (if i == 0 { 0 } else { per as u32 / 3 + 1 }, [0x90, 60, if i % 2 == 0 { 80 } else { 0 }])).collect();
        let e: Vec<(u32, &[u8])> = steps.iter().map(|(d, b)| (*d, &b[..])).collect();
        let m = read(&file(1, per, &[track(&e)])).unwrap();
        let notes = &m.parts[0].notes;
        assert_eq!(notes.len(), 2000);
        for (i, n) in notes.iter().enumerate() {
            let ticks = (2 * i as u64 * (per as u64 / 3 + 1)) as f64;
            assert!((n.start as f64 - ticks * PPQ as f64 / per as f64).abs() <= 0.5, "{per}: {i}");
        }
    }
}

#[test]
fn patterns_come_one_after_the_other() {
    let one = |name: &[u8], key: u8| {
        let mut head = vec![0xff, 3, name.len() as u8];
        head.extend(name);
        track(&[(0, &head), (0, &[0x90, key, 80]), (480 * 5, &[0x80, key, 0])])
    };
    let m = read(&file(2, 480, &[one(b"A", 60), one(b"B", 62)])).unwrap();
    assert_eq!(m.parts.len(), 1);
    // Five beats need two bars.
    assert_eq!(played(&m.parts[0]), [(0.0, 5.0, 60), (8.0, 5.0, 62)]);
    assert_eq!(m.markers.iter().map(|m| (m.tick, m.name.as_str())).collect::<Vec<_>>(), [(0, "A"), (8 * PPQ, "B")]);
}

#[test]
fn karaoke_words_find_the_melody() {
    let tune = track(&(0..8).flat_map(|i| [(0u32, [0x90, 60 + i, 80]), (480, [0x80, 60 + i, 0])]).collect::<Vec<_>>()
        .iter().map(|(d, b)| (*d, &b[..])).collect::<Vec<_>>());
    let chords = track(&[(0, &[0x91, 40, 80]), (3840, &[0x81, 40, 0])]);
    let lines = ["@TA little song", "\\Hel", "lo ", "my ", "/lit", "tle ", "world"];
    let texts: Vec<Vec<u8>> = lines.iter().map(|l| [&[0xff, 1, l.len() as u8], l.as_bytes()].concat()).collect();
    let words: Vec<(u32, &[u8])> = texts.iter().enumerate().map(|(i, t)| (if i < 2 { 0 } else { 480 }, &t[..])).collect();
    let m = read(&file(1, 480, &[track(&words), chords, tune])).unwrap();
    assert_eq!(m.name, "A little song");
    let got: Vec<&str> = m.parts[1].notes.iter().map(|n| n.lyric.as_str()).collect();
    assert_eq!(got, ["Hel-", "lo", "my", "lit-", "tle", "world", "", ""]);
    assert!(m.parts[0].notes.iter().all(|n| n.lyric.is_empty()));
}

#[test]
fn what_is_no_midi_file_says_so() {
    for (bytes, why) in [
        (&b""[..], "not a MIDI file"),
        (b"RIFF\0\0\0\0WAVEfmt ", "not a MIDI file"),
        (b"MThd", "not a MIDI file"),
        (&file(1, 480, &[]), "no notes"),
        (&file(1, 480, &[track(&[(0, &[0xc0, 1])])]), "no notes"),
    ] {
        let e = read(bytes).unwrap_err();
        assert!(e.contains(why), "{e}");
    }
    // Wrapped, as Windows does.
    let inside = file(0, 480, &[track(&[(0, &[0x90, 60, 80]), (480, &[0x80, 60, 0])])]);
    let wrapped = [&b"RIFF\0\0\0\0RMIDdata\0\0\0\0"[..], &inside].concat();
    assert_eq!(read(&wrapped), read(&inside));
}

/// A name, a note of a beat on the first channel, and words.
fn named(name: &[u8], words: &[&[u8]]) -> Vec<u8> {
    let text = |kind: u8, t: &[u8]| [&[0xff, kind, t.len() as u8], t].concat();
    let mut e = vec![(0, text(meta::NAME, name))];
    for w in words {
        e.extend([(0, text(meta::LYRIC, w)), (0, vec![0x90, 60, 80]), (480, vec![0x80, 60, 0])]);
    }
    track(&e.iter().map(|(d, b)| (*d, &b[..])).collect::<Vec<_>>())
}

#[test]
fn texts_from_the_nineties_keep_their_letters() {
    let m = read(&file(1, 480, &[named(b"Song", &[]), named(b"Caf\xe9", &[b"\xe9", b"da\xdf ", b"d\xe9", b"don\x92t ", b"c\x9cur"])])).unwrap();
    assert_eq!(m.parts[0].name, "Café");
    let sung: Vec<_> = m.parts[0].notes.iter().map(|n| n.lyric.trim_end_matches('-')).collect();
    assert_eq!(sung, ["é", "daß", "dé", "don't", "cœur"]);
    // What was cut off in the middle of a sign loses only that.
    let name = |b: &[u8]| read(&file(1, 480, &[named(b"", &[]), named(b, &[b"la"])])).unwrap().parts[0].name.clone();
    assert_eq!(name("Bärenhöhl\u{e9}".as_bytes().split_last().unwrap().1), "Bärenhöhl");
    let mut long = b"\xff\x01\xa0\x20".to_vec();
    long.extend("a".repeat(4095).bytes().chain("é".bytes()).chain("b".repeat(31).bytes()));
    let m = read(&file(0, 480, &[track(&[(0, &long), (0, &[0x90, 60, 80]), (480, &[0x80, 60, 0])])])).unwrap();
    assert_eq!(m.about, "a".repeat(4000));
}

#[test]
fn tracks_are_found_whatever_their_lengths_say() {
    let tracks: Vec<Vec<u8>> = ["Title", "a", "b", "c", "d", "e"].iter().map(|n| named(n.as_bytes(), &[b"la"])).collect();
    let good = read(&file(1, 480, &tracks)).unwrap();
    assert_eq!(good.parts.len(), 6);
    for by in -7..=7i32 {
        let wrong = tracks.iter().map(|t| {
            let len = (t.len() as i32 - 8 + by) as u32;
            [&t[..4], &len.to_be_bytes(), &t[8..]].concat()
        });
        let m = read(&file(1, 480, &wrong.collect::<Vec<_>>())).unwrap();
        assert_eq!(m.parts.iter().map(|p| &p.name).collect::<Vec<_>>(), good.parts.iter().map(|p| &p.name).collect::<Vec<_>>(), "{by}");
        // Without the event that says that the track ends nothing is missing.
        assert!(m.remarks.is_empty() || (-7..=-1).contains(&by) && by != -4, "{by}: {:?}", m.remarks);
    }
}

#[test]
fn a_few_bytes_more_at_the_end_are_no_damage() {
    let whole = file(1, 480, &[named(b"Song", &[]), named(b"a", &[b"la"]), named(b"b", &[b"la"])]);
    let good = read(&whole).unwrap();
    assert!(good.remarks.is_empty());
    for more in [&b"\0"[..], b"\r\n", b"MTrk\0", b"\0\0\0\0\0\0\0\0\0\0\0\0"] {
        assert_eq!(read(&[&whole, more].concat()).unwrap(), good);
    }
    // But if a track is missing, that is said.
    let last = whole.windows(4).rposition(|w| w == b"MTrk").unwrap();
    for left in [last + 4, last + 8, last + 20] {
        assert!(read(&whole[..left]).unwrap().remarks[0].contains("damaged"), "{left}");
    }
}

#[test]
fn a_song_has_the_time_signature_that_holds_longest() {
    let of = |signatures: &[(u32, u8, u8)]| {
        let e: Vec<(u32, [u8; 7])> = signatures.iter().map(|(d, n, power)| (*d, [0xff, 0x58, 4, *n, *power, 24, 8])).collect();
        let mut e: Vec<(u32, &[u8])> = e.iter().map(|(d, b)| (*d, &b[..])).collect();
        e.extend([(0, &[0x90, 60, 80][..]), (480 * 40, &[0x80, 60, 0])]);
        let m = read(&file(0, 480, &[track(&e)])).unwrap();
        (m.signature.unwrap(), m.remarks)
    };
    let (s, r) = of(&[(0, 1, 2), (480, 4, 2)]);
    assert_eq!(s, (4, 4));
    assert!(r.len() == 1 && r[0].contains("time signature changes once"), "{r:?}");
    assert_eq!(of(&[(0, 4, 2), (0, 3, 2)]), ((3, 4), vec![]));
    assert_eq!(of(&[(0, 3, 2), (480 * 60, 4, 2), (480 * 10, 3, 2)]).0, (3, 4));
    // As long as each other.
    assert_eq!(of(&[(0, 5, 2), (480 * 40, 4, 2)]).0, (5, 4));
}

fn song() -> Project {
    let mut p = Project::new("Round trip", 97.0);
    p.artist = "someone".into();
    p.tempo = vec![TempoPoint::new(0, 97.0), TempoPoint { tick: beats(8.0), bpm: 133.3, glide: true }, TempoPoint::new(beats(12.0), 60.5)];
    p.signature = (7, 8);
    p.key = Key { root: 6, scale: 2 };
    p.markers = vec![Marker { tick: 0, name: "Intro".into() }, Marker { tick: beats(8.0), name: "Chörus".into() }];
    let t = p.add_track("Lead", TrackKind::Instrument, 0.0);
    // A loop that begins in its middle, a slide, words, and one that is muted.
    let notes = vec![
        Note::new(0.0, 1.0, 60, 0.8).lyric("hel-"),
        Note::new(1.0, 0.5, 62, 0.4).slide().lyric("lo!"),
        Note::new(1.5, 0.5, 64, 0.01).lyric("-"),
        Note { muted: true, ..Note::new(1.75, 0.5, 65, 0.5) },
        Note::new(1.0, 1.7, 48, 0.9),
    ];
    let c = p.add_notes(t, 0, beats(9.0), "", notes);
    let t = p.track_mut(t).unwrap();
    let c = Arc::make_mut(t.clips.iter_mut().find(|x| x.id == c).unwrap());
    (c.offset, c.loop_len, c.transpose) = (beats(0.5), Some(beats(3.0)), -3);
    t.strip.gain_db = -4.0;
    t.strip.pan = 0.5;
    for (target, a, b) in [(Target::Wheel, 0.0, 0.9), (Target::Bend, -7.0, 12.0), (Target::Gain, -30.0, 0.0), (Target::Pan, -1.0, 1.0)] {
        let l = t.lane_mut(target);
        l.insert(Point { tick: beats(1.0), value: a, bend: 0.5, hold: false });
        l.insert(Point { tick: beats(5.0), value: b, bend: 0.0, hold: true });
        l.insert(Point { tick: beats(7.0), value: a, bend: 0.0, hold: false });
    }
    let t = p.add_track("Kit", TrackKind::Instrument, 0.2);
    p.add_notes(t, beats(2.0), beats(4.0), "", (0..16).map(|i| Note::new(i as f64 / 4.0, 0.1, 36 + i, 0.7)).collect());
    for i in 0..17 {
        let t = p.add_track(&format!("Pad {i}"), TrackKind::Instrument, 0.4);
        p.add_notes(t, 0, beats(8.0), "", vec![Note::new(i as f64 / 4.0, 4.0, 50 + i as u8, 0.5)]);
    }
    p
}

fn voice(t: &Track) -> Voice {
    Voice { program: 30, drums: t.name == "Kit" }
}

/// Notes of a part must be those of a track; velocities have 127 steps.
fn same_notes(t: &Track, got: &Part) {
    let want = struck(t);
    assert_eq!(want.len(), got.notes.len(), "{}", t.name);
    for (a, b) in want.iter().zip(&got.notes) {
        let n = &t.clips[a.from.0].notes().unwrap()[a.from.1];
        assert_eq!((a.on, a.off, a.key, n.slide), (b.start, b.end(), b.key, b.slide), "{}", t.name);
        assert_eq!(n.lyric, b.lyric);
        assert!((n.vel.max(1.0 / 127.0) - b.vel).abs() <= 0.5 / 127.0 + 1e-6);
    }
}

#[test]
fn songs_come_back_as_they_sound() {
    let p = song();
    let w = write(&p, voice).unwrap();
    assert!(w.remarks.iter().any(|r| r.contains("16 channels")), "{:?}", w.remarks);
    let m = read(&w.bytes).unwrap();
    assert!(m.remarks.is_empty(), "{:?}", m.remarks);
    assert_eq!((m.name.as_str(), m.signature, m.key), ("Round trip", Some((7, 8)), Some(p.key)));
    assert_eq!(m.markers, p.markers);
    assert_eq!(m.parts.len(), p.tracks.len());
    let (a, b) = (p.tempo_map(), crate::TempoMap::new(&m.tempo));
    for q in 0..=36 {
        let tick = beats(q as f64 / 4.0) as f64;
        assert!((a.seconds(tick) - b.seconds(tick)).abs() < 1e-4, "{q}: {} {}", a.seconds(tick), b.seconds(tick));
    }
    for (t, part) in p.tracks.iter().zip(&m.parts) {
        assert_eq!((&part.name, part.voice), (&t.name, voice(t)));
        same_notes(t, part);
    }
    let (t, lead) = (&p.tracks[0], &m.parts[0]);
    assert!((lead.pan - at(t.lane(&Target::Pan).unwrap(), 0)).abs() < 0.02);
    for l in &t.automation {
        let got = lane(lead, &l.target);
        assert!(got.points.len() < 100, "{:?}: {}", l.target, got.points.len());
        // As near as the steps of a controller; quiet volumes have fewer.
        let near = match l.target {
            Target::Bend => 0.25,
            Target::Gain => 1.5,
            _ => 0.03,
        };
        for q in 0..beats(8.0) / 30 {
            let (a, b) = (at(l, q * 30), at(got, q * 30));
            assert!((a - b).abs() < near, "{:?} at {}: {a} {b}", l.target, q * 30);
        }
    }
    // And a second time there is nothing left to lose.
    assert_eq!(read(&w.bytes).unwrap(), m);
}

#[test]
fn what_is_silent_stays_out() {
    let mut p = song();
    let first = p.tracks[0].id;
    p.track_mut(first).unwrap().strip.mute = true;
    let w = write(&p, voice).unwrap();
    assert!(w.remarks[0].contains("One track is muted"), "{:?}", w.remarks);
    assert_eq!(read(&w.bytes).unwrap().parts[0].name, "Kit");
    for t in p.tracks.clone() {
        p.track_mut(t.id).unwrap().strip.mute = true;
    }
    assert!(write(&p, voice).is_err_and(|e| e.contains("muted")));
    assert!(write(&Project::new("", 120.0), voice).is_err_and(|e| e.contains("no notes")));
}

#[test]
fn what_is_in_a_muted_group_stays_out() {
    let mut p = song();
    let (inner, outer) = (p.add_track("Inner", TrackKind::Bus, 0.0), p.add_track("Outer", TrackKind::Bus, 0.0));
    p.track_mut(inner).unwrap().output = Some(outer);
    let ids: Vec<u64> = p.tracks.iter().map(|t| t.id).collect();
    p.track_mut(ids[0]).unwrap().output = Some(inner);
    p.track_mut(ids[1]).unwrap().output = Some(outer);
    let names = |p: &Project| read(&write(p, voice).unwrap().bytes).unwrap().parts.iter().map(|x| x.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&p)[..3], ["Lead", "Kit", "Pad 0"]);
    p.track_mut(inner).unwrap().strip.mute = true;
    assert_eq!(names(&p)[..2], ["Kit", "Pad 0"]);
    p.track_mut(inner).unwrap().strip.mute = false;
    p.track_mut(outer).unwrap().strip.mute = true;
    assert_eq!(names(&p)[0], "Pad 0");
    assert!(write(&p, voice).unwrap().remarks[0].contains("2 tracks are muted"));
    // Round in a circle, as only a damaged song has it.
    p.track_mut(outer).unwrap().strip.mute = false;
    p.track_mut(outer).unwrap().output = Some(inner);
    assert_eq!(names(&p).len(), 19);
}

#[test]
fn loud_songs_keep_their_balance() {
    let mut p = Project::new("", 120.0);
    let mut add = |db: f32| {
        let t = p.add_track("t", TrackKind::Instrument, 0.0);
        p.add_notes(t, 0, beats(4.0), "", vec![Note::new(0.0, 4.0, 60, 1.0)]);
        p.track_mut(t).unwrap().strip.gain_db = db;
        t
    };
    let (_, lead, moving, quiet) = (add(0.0), add(4.1), add(-60.0), add(-50.0));
    let gains = |p: &Project| read(&write(p, voice).unwrap().bytes).unwrap().parts.iter().map(|x| x.gain_db).collect::<Vec<_>>();
    let apart = |g: &[f32], i: usize| g[i] - g[0];
    assert!(write(&p, voice).unwrap().remarks.is_empty());
    assert!(gains(&p)[0] == 0.0);
    p.track_mut(lead).unwrap().strip.gain_db = 10.0;
    let g = gains(&p);
    assert!((apart(&g, 1) - 10.0).abs() < 0.3 && g[2] == SILENCE && g[3] > SILENCE, "{g:?}");
    let said = write(&p, voice).unwrap().remarks;
    assert!(said.len() == 1 && said[0].contains("5.8 dB quieter"), "{said:?}");
    // A lane counts instead of the fader, unless it is off.
    let lane = p.track_mut(moving).unwrap().lane_mut(Target::Gain);
    lane.points = vec![Point::new(0.0, 4.0), Point::new(4.0, 12.0)];
    let m = read(&write(&p, voice).unwrap().bytes).unwrap();
    let l = self::lane(&m.parts[2], &Target::Gain);
    assert!((at(l, beats(3.99)) - at(l, 0) - 8.0).abs() < 0.4 && (at(l, 0) - m.parts[0].gain_db - 4.0).abs() < 0.4);
    p.track_mut(moving).unwrap().lane_mut(Target::Gain).off = true;
    assert_eq!(gains(&p), g);
    // What isn't in the file doesn't count.
    p.track_mut(lead).unwrap().strip.mute = true;
    assert!(quiet > lead && gains(&p)[0] == 0.0);
}

/// Other programs read these bytes, not our own: the parts that they depend
/// on are checked against the standard by hand.
#[test]
fn bytes_are_as_the_standard_has_them() {
    let mut p = Project::new("A", 120.0);
    p.key = Key { root: 0, scale: 1 };
    let t = p.add_track("B", TrackKind::Instrument, 0.0);
    p.add_notes(t, 0, beats(4.0), "", vec![Note::new(0.0, 1.0, 60, 1.0), Note::new(1.0, 1.0, 62, 1.0).slide()]);
    let w = write(&p, |_| Voice { program: 5, drums: false }).unwrap();
    let mut want = b"MThd\0\0\0\x06\0\x01\0\x02\x03\xc0MTrk\0\0\0\x1f".to_vec();
    want.extend(b"\0\xff\x03\x01A\0\xff\x58\x04\x04\x02\x18\x08\0\xff\x59\x02\0\0\0\xff\x51\x03\x07\xa1\x20");
    want.extend(b"\x8f\0\xff\x2f\0");
    want.extend(b"MTrk\0\0\0\x28\0\xff\x03\x01B\0\xc0\x05\0\xb0\x07\x64\0\x0a\x40\0\x90\x3c\x7f");
    // Controller 84 names the key that the second comes from, and the first
    // goes on for ten ticks.
    want.extend(b"\x87\x40\xb0\x54\x3c\0\x90\x3e\x7f\x0a\x80\x3c\x40\x87\x36\x3e\x40\0\xff\x2f\0");
    assert_eq!(w.bytes, want, "{:02x?}\n{want:02x?}", w.bytes);
}

/// Songs that a damaged file can become must still be saved and played.
fn harmless(m: &Music) {
    let mut p = Project::new(&m.name, 120.0);
    p.tempo.clone_from(&m.tempo);
    for part in &m.parts {
        assert!(!part.notes.is_empty() && part.notes.len() < 100_000);
        for n in &part.notes {
            assert!(n.start >= 0 && n.len >= 1 && n.key < 128 && (0.0..=1.0).contains(&n.vel), "{n:?}");
        }
        assert!(part.notes.windows(2).all(|w| w[0].start <= w[1].start));
        for l in &part.lanes {
            assert!(!l.points.is_empty() && l.points.windows(2).all(|w| w[0].tick < w[1].tick), "{l:?}");
            assert!(l.points.iter().all(|p| p.value.is_finite() && p.tick >= 0));
        }
        let t = p.add_track(&part.name, TrackKind::Instrument, 0.0);
        let end = part.notes.iter().map(Note::end).max().unwrap();
        p.add_notes(t, 0, end, "", part.notes.clone());
        p.track_mut(t).unwrap().automation.clone_from(&part.lanes);
    }
    let w = write(&p, |_| Voice::default()).unwrap();
    assert!(read(&w.bytes).is_ok());
}

#[test]
fn damaged_files_do_no_harm() {
    let whole = write(&song(), voice).unwrap().bytes;
    let clock = innards_host::time::Instant::now();
    let mut read_all = 0;
    let mut try_it = |bytes: &[u8]| {
        if let Ok(m) = read(bytes) {
            read_all += 1;
            harmless(&m);
        }
    };
    for cut in (0..whole.len()).step_by(3) {
        try_it(&whole[..cut]);
    }
    for i in 0..whole.len() {
        for bad in [0x00, 0x01, 0x7f, 0x80, 0xf0, 0xff] {
            let mut b = whole.clone();
            b[i] = bad;
            // Four at once make very long times and lengths.
            if i % 7 == 0 {
                let to = (i + 4).min(b.len());
                b[i..to].fill(bad);
            }
            try_it(&b);
        }
    }
    // Bytes left out, so that everything after is out of step.
    for i in (0..whole.len()).step_by(2) {
        let mut b = whole.clone();
        b.remove(i);
        try_it(&b);
    }
    // And nothing but noise behind a proper head.
    let mut rng = innards_dsp::Rng::new(7);
    for _ in 0..300 {
        let mut b = file(1, 480, &[]);
        b.extend(b"MTrk\x7f\xff\xff\xff");
        b.extend((0..3000).map(|_| rng.next_u32() as u8));
        try_it(&b);
    }
    assert!(read_all > 1000, "{read_all}");
    let took = clock.elapsed();
    assert!(took.as_secs() < 120, "{took:?}");
}

#[test]
fn huge_files_have_an_end() {
    // Notes without end on every channel of many tracks, a day apart.
    let mut body = Vec::new();
    for i in 0..400_000u32 {
        body.extend([if i % 1000 == 0 { 0x7f } else { 0 }, 0x90 | (i % 16) as u8, (i % 128) as u8, 100, 0, 0xb0 | (i % 16) as u8, 7, i as u8 & 127]);
    }
    let mut t = b"MTrk".to_vec();
    t.extend((body.len() as u32).to_be_bytes());
    t.extend(body);
    let clock = innards_host::time::Instant::now();
    let m = read(&file(1, 1, &vec![t; 20])).unwrap();
    assert!(m.parts.len() <= 128 && m.parts.iter().map(|p| p.notes.len()).sum::<usize>() <= 500_000);
    assert_eq!(m.remarks.len(), 2, "{:?}", m.remarks);
    // More tracks than anyone can look at.
    let one = track(&[(0, &[0x90, 60, 80]), (480, &[0x80, 60, 0])]);
    let m = read(&file(1, 480, &vec![one; 60_000])).unwrap();
    assert_eq!(m.parts.len(), 128);
    assert!(m.remarks[0].contains("only the first 128"), "{:?}", m.remarks);
    assert!(clock.elapsed().as_secs() < 20, "{:?}", clock.elapsed());
}

#[test]
fn small_files_do_not_become_huge_songs() {
    // A note for each of a hundred programs, on several tracks.
    let e: Vec<(u32, Vec<u8>)> = (0..100u8).flat_map(|i| [(0, vec![0xc0, i]), (0, vec![0x90, 60, 80]), (48, vec![0x80, 60, 0])]).collect();
    let one = track(&e.iter().map(|(d, b)| (*d, &b[..])).collect::<Vec<_>>());
    for tracks in [2, 100] {
        let m = read(&file(1, 480, &vec![one.clone(); tracks])).unwrap();
        assert_eq!(m.parts.len(), 128);
        assert!(m.remarks.len() == 1 && m.remarks[0].contains("only the first 128"), "{:?}", m.remarks);
    }
    assert!(read(&file(1, 480, &[one])).unwrap().remarks.is_empty());
    // Patterns with nothing but signatures and words, and a great many of nothing.
    let clock = innards_host::time::Instant::now();
    let events: Vec<(u32, &[u8])> = (0..20).flat_map(|_| [(1, &[0xff, 0x58, 4, 4, 2, 24, 8][..]), (1, &[0xff, 5, 1, b'a'])]).collect();
    let mut tracks = vec![track(&events); 60_000];
    tracks.push(track(&[(0, &[0x90, 60, 80]), (480, &[0x80, 60, 0])]));
    assert_eq!(read(&file(2, 480, &tracks)).unwrap().parts.len(), 1);
    let mut bytes = file(1, 480, &tracks[60_000..]);
    bytes.extend(b"MTrk\0\0\0\0".repeat(1_000_000));
    let m = read(&bytes).unwrap();
    assert!(m.remarks.len() == 1 && m.remarks[0].contains("more in it than fits"), "{:?}", m.remarks);
    assert!(clock.elapsed().as_secs() < 10, "{:?}", clock.elapsed());
}
