//! MIDI files in and out: a new song made from one, its tracks added to the
//! open song, and the open song written as one.

use std::path::Path;
use std::sync::Arc;

use innards_dsp::words::plain;
use innards_host::fs;
use innards_song::smf::{self, Music, Part};
use innards_song::{Key, Lane, Note, PPQ, Project, Target, Tick, TrackKind};

use super::{Desk, Job, shown};
use crate::{early, gm, handover};

/// A song can be made of this file.
pub fn is_midi(p: &Path) -> bool {
    let named = |e: &str| p.extension().is_some_and(|x| x.eq_ignore_ascii_case(e));
    ["mid", "midi", "kar", "smf", "rmi"].into_iter().any(named)
}

/// Bars of rest that end a clip.
const REST: Tick = 2;

/// What a new song is called without a name in the file.
fn stem(file: &Path) -> String {
    file.file_stem().map_or("Untitled".into(), |s| s.to_string_lossy().to_string())
}

pub fn read(file: &Path) -> Result<Music, String> {
    let data = fs::read(file);
    handover::done_with(file);
    smf::read(&data.map_err(|e| plain(&e))?)
}

/// A song that is nothing but what the file says.
pub fn song(m: &Music, or_name: &str) -> Project {
    let name = if m.name.is_empty() { or_name } else { &m.name };
    let mut p = Project::new(name, 120.0);
    if !m.tempo.is_empty() {
        p.tempo.clone_from(&m.tempo);
    }
    p.signature = m.signature.unwrap_or(p.signature);
    // Without one all notes are as good as others.
    p.key = m.key.unwrap_or(Key { root: 0, scale: 0 });
    p.markers.clone_from(&m.markers);
    p.notes.clone_from(&m.about);
    note_down(&mut p.notes, &m.words);
    lay(&mut p, m, 0);
    let bar = p.bar();
    p.loop_range = (0, ((p.end() + bar - 1).div_euclid(bar) * bar).clamp(bar, 16 * bar));
    p
}

/// Words that nobody sings go below what is written about a song.
fn note_down(notes: &mut String, words: &str) {
    if !words.is_empty() {
        *notes = format!("{notes}\n\n{words}").trim().into();
    }
}

/// How much quieter than its own a part of so many has to be. Files are mixed
/// for synthesizers that leave room for 16 channels; an instrument here fills
/// what there is on its own.
fn room(parts: usize) -> f32 {
    -3.0 - 2.0 * (parts.max(1) as f32).log2()
}

/// Add a track for each part, with the file's beginning at `at`. Returns the
/// new tracks.
fn lay(p: &mut Project, m: &Music, at: Tick) -> Vec<u64> {
    let quieter = room(m.parts.len());
    let bar = p.bar();
    let mut tracks = Vec::new();
    for part in &m.parts {
        let name = if part.name.is_empty() { gm::name(part.voice) } else { &part.name };
        let hue = p.tracks.last().map_or(0.0, |t| (t.hue + 0.382).fract());
        let t = p.add_track(name, TrackKind::Instrument, hue);
        tracks.push(t);
        gm::equip(p, t, part.voice, chord(&part.notes));
        for (start, len, notes) in clips(&part.notes, bar) {
            let notes = notes.iter().map(|n| Note { start: n.start - start, key: key(part, n.key), ..n.clone() }).collect();
            p.add_notes(t, at + start, len, name, notes);
        }
        let Some(t) = p.track_mut(t) else { continue };
        t.strip.gain_db = part.gain_db + quieter;
        t.strip.pan = part.pan;
        let sways = gm::wheel_sways(part.voice);
        t.automation = part.lanes.iter().filter(|l| sways || l.target != Target::Wheel).map(|l| moved(l, at, quieter)).collect();
    }
    tracks
}

fn key(part: &Part, key: u8) -> u8 {
    if part.voice.drums { gm::drum(key) } else { key }
}

fn moved(l: &Lane, at: Tick, quieter: f32) -> Lane {
    let mut l = l.clone();
    for p in &mut l.points {
        p.tick += at;
        if l.target == Target::Gain {
            p.value = (p.value + quieter).max(-60.0);
        }
    }
    l
}

/// How many notes sound at once at most.
fn chord(notes: &[Note]) -> usize {
    // A note that ends where another begins makes room for it, and players
    // let them overlap a little.
    let slack = PPQ / 16;
    let mut ends: Vec<(Tick, i32)> = notes.iter().flat_map(|n| [(n.start, 1), ((n.end() - slack).max(n.start), -1)]).collect();
    ends.sort();
    let (mut now, mut most) = (0, 0);
    for (_, by) in ends {
        now += by;
        most = most.max(now);
    }
    most as usize
}

/// Notes in clips of whole bars, a new one after a longer rest: start,
/// length, and what is in it.
fn clips(notes: &[Note], bar: Tick) -> Vec<(Tick, Tick, &[Note])> {
    let up = |t: Tick| (t + bar - 1).div_euclid(bar) * bar;
    let mut out = Vec::new();
    let (mut from, mut end) = (0, 0);
    for (i, n) in notes.iter().enumerate() {
        let start = n.start.div_euclid(bar) * bar;
        if i > from && start - up(end) >= REST * bar {
            let begin = notes[from].start.div_euclid(bar) * bar;
            out.push((begin, up(end) - begin, &notes[from..i]));
            (from, end) = (i, 0);
        }
        end = end.max(n.end());
    }
    if let Some(first) = notes.get(from) {
        let begin = first.start.div_euclid(bar) * bar;
        out.push((begin, up(end) - begin, &notes[from..]));
    }
    out
}

/// “3 tracks with 412 notes”.
fn amount(m: &Music) -> String {
    let (tracks, notes) = (m.parts.len(), m.parts.iter().map(|p| p.notes.len()).sum::<usize>());
    let s = |n: usize| if n == 1 { "" } else { "s" };
    format!("{tracks} track{} with {notes} note{}", s(tracks), s(notes))
}

impl Desk {
    /// Make a new song of a MIDI file, in the background, and show it.
    pub fn open_midi(&mut self, file: &Path) {
        let title = stem(file);
        let m = match read(file) {
            Ok(m) => Arc::new(m),
            Err(e) => return self.complain(format!("Can't open {}: {e}", shown(file))),
        };
        let said = [&[format!("“{title}” has {}.", amount(&m))], &m.remarks[..]].concat().join(" ");
        let (for_sounds, name) = (m.clone(), title.clone());
        // Drums are samples, which take the longest to make.
        let sounds = move || {
            let kits = for_sounds.parts.iter().filter(|p| p.voice.drums);
            early::for_devices(&song(&Music { parts: kits.cloned().collect(), ..Music::default() }, ""))
        };
        self.open_later(title, None, false, sounds, move || {
            let mut p = song(&m, &name);
            innards_content::factory::fill(&mut p);
            Ok((p, None))
        });
        if let Some(Job::Open(o)) = self.jobs.last_mut() {
            o.said = Some(said);
        }
    }

    /// Add the tracks of a MIDI file to the open song, beginning at `at`.
    /// The song keeps its tempo. Returns the new tracks.
    pub fn import_midi(&mut self, file: &Path, at: Tick) -> Vec<u64> {
        let m = match read(file) {
            Ok(m) => m,
            Err(e) => {
                self.complain(format!("Can't import {}: {e}", shown(file)));
                return Vec::new();
            }
        };
        let at = at.max(0);
        let tracks = self.edit("Import MIDI file", |p| {
            note_down(&mut p.notes, &m.words);
            lay(p, &m, at)
        });
        if let Some(t) = tracks.first() {
            self.select_track(*t);
        }
        self.sel.clips = self.p.tracks.iter().filter(|t| tracks.contains(&t.id)).flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
        let mut said = vec![format!("Added {}.", amount(&m))];
        let own = m.tempo.first().map_or(120.0, |t| t.bpm);
        let here = self.p.tempo_map().bpm_at(at as f64);
        if m.tempo.len() > 1 {
            said.push("The file changes its tempo; this song keeps its own.".into());
        } else if (own - here).abs() >= 0.5 {
            said.push(format!("The file was at {own:.0} beats per minute; this song stays at {here:.0}."));
        }
        // That the bars don't fit is only said about new songs, which take
        // the signature over.
        said.extend(m.remarks.iter().filter(|r| !r.contains("time signature")).cloned());
        self.notice(said.join(" "));
        tracks
    }

    /// Write the song as a MIDI file.
    pub fn export_midi(&mut self, to: &Path) {
        let done = smf::write(&self.p, gm::voice).and_then(|w| {
            fs::write(to, &w.bytes).map_err(|e| plain(&e))?;
            handover::deliver(to).map(|()| w.remarks)
        });
        match done {
            Ok(remarks) => {
                let said = [&[format!("Exported {}.", shown(to))], &remarks[..]].concat();
                self.notice(said.join(" "));
            }
            Err(e) => self.complain(format!("Can't export a MIDI file: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use innards_song::{RenderOptions, render};

    use super::*;

    fn part(program: u8, drums: bool, notes: Vec<Note>) -> Part {
        Part { voice: smf::Voice { program, drums }, notes, ..Default::default() }
    }

    #[test]
    fn clips_have_whole_bars_and_end_at_long_rests() {
        let bar = 4 * PPQ;
        let n = |start: f64, len: f64| Note::new(start, len, 60, 0.8);
        let notes = vec![n(1.0, 1.0), n(5.0, 0.5), n(13.0, 1.0), n(26.0, 3.0)];
        let got: Vec<_> = clips(&notes, bar).iter().map(|c| (c.0 / bar, c.1 / bar, c.2.len())).collect();
        assert_eq!(got, [(0, 4, 3), (6, 2, 1)]);
        assert!(clips(&[], bar).is_empty());
        assert_eq!(chord(&notes), 1);
        assert_eq!(chord(&[n(0.0, 1.0), n(0.0, 1.0), n(0.95, 1.0), n(1.0, 1.0)]), 2);
    }

    /// Every note of every demo, as the engine plays it, is the same after a
    /// round trip: when, how long, which key, how hard, and slides.
    #[test]
    fn demos_survive_as_midi_files() {
        use innards_song::{Event, score::Score};
        for s in innards_content::songs::SONGS {
            let p = (s.build)();
            let w = smf::write(&p, gm::voice).unwrap_or_else(|e| panic!("{}: {e}", s.id));
            let m = smf::read(&w.bytes).unwrap();
            assert!(m.remarks.is_empty(), "{}: {:?}", s.id, m.remarks);
            let score = Score::build(&p, &|_, _| None);
            let mute = |id: u64| p.track(id).is_none_or(|t| t.strip.mute || t.kind != TrackKind::Instrument);
            let tracks: Vec<_> = score.tracks.iter().filter(|t| !t.held.is_empty() && !mute(t.id)).collect();
            assert_eq!(tracks.len(), m.parts.len(), "{}", s.id);
            for (t, part) in tracks.iter().zip(&m.parts) {
                let of = format!("{}, {}", s.id, part.name);
                assert_eq!(t.held.len(), part.notes.len(), "{of}");
                for ((on, off, ev), n) in t.held.iter().zip(&part.notes) {
                    let Event::NoteOn { key, velocity, .. } = *ev else { panic!("{ev:?}") };
                    // What is held is for starting in the middle, where nothing slides.
                    let from = t.events.partition_point(|e| e.0 < *on);
                    let mut now = t.events[from..].iter().take_while(|e| e.0 == *on);
                    let slide = now.any(|(_, e)| matches!(e, Event::NoteOn { key: k, slide: true, .. } if *k == key));
                    assert_eq!((*on, *off, key, slide), (n.start, n.end(), n.key, n.slide), "{of}");
                    assert!((velocity - n.vel).abs() < 0.005, "{of}: {velocity} {}", n.vel);
                }
            }
            let (a, b) = (p.tempo_map(), song(&m, "").tempo_map());
            let end = p.end() as f64;
            assert!((a.seconds(end) - b.seconds(end)).abs() < 0.002, "{}: {} {}", s.id, a.seconds(end), b.seconds(end));
            println!("{:12} {:3} tracks {:6} notes {:7} bytes", s.id, m.parts.len(), m.parts.iter().map(|p| p.notes.len()).sum::<usize>(), w.bytes.len());
        }
    }

    #[test]
    fn a_file_becomes_a_song_or_joins_one() {
        let mut p = crate::fixture::song();
        p.tempo[0].bpm = 97.0;
        let dir = std::env::temp_dir().join(format!("innards-midi-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Some tune.mid");
        let mut d = Desk::offline();
        d.open(p, None);
        d.export_midi(&file);
        assert!(d.notices.iter().all(|n| !n.bad), "{:?}", d.notices.iter().map(|n| &n.text).collect::<Vec<_>>());
        let before = d.p.clone();
        d.notices.clear();
        // Into the song: one step, and the tempo stays.
        d.p.tempo[0].bpm = 120.0;
        let new = d.import_midi(&file, 3 * PPQ);
        assert!(!new.is_empty() && d.p.tracks.len() == before.tracks.len() + new.len());
        assert_eq!(d.p.tempo_map().bpm_at(0.0), 120.0);
        assert!(d.notices[0].text.contains("97 beats per minute"), "{}", d.notices[0].text);
        let start = |t: &innards_song::Track| t.clips.iter().map(|c| c.start).min().unwrap();
        assert!(new.iter().all(|t| start(d.p.track(*t).unwrap()) >= 3 * PPQ));
        assert_eq!(d.sel.clips.len(), new.iter().map(|t| d.p.track(*t).unwrap().clips.len()).sum::<usize>());
        d.undo();
        assert_eq!(d.p.tracks.len(), before.tracks.len());
        // As a song of its own, with name, tempo, key and signature.
        d.open_file(&file);
        d.finish_jobs();
        assert_eq!(d.p.name, before.name);
        assert_eq!((d.p.signature, d.p.tempo_map().bpm_at(0.0).round()), (before.signature, 97.0));
        assert_eq!(d.p.tracks.len(), new.len());
        assert!(d.p.tracks.iter().all(|t| t.instrument.is_some()));
        // What is no MIDI file says so and changes nothing.
        std::fs::write(&file, b"Dear diary").unwrap();
        d.notices.clear();
        d.open_file(&file);
        d.import_midi(&file, 0);
        assert!(d.notices.len() == 2 && d.notices.iter().all(|n| n.bad && n.text.contains("not a MIDI file")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn words_that_nobody_sings_are_in_the_notes_about_the_song() {
        // Four beats of one key, and a track of words long after them.
        let mut tune: Vec<u8> = (0..4).flat_map(|_| [0, 0x90, 60, 90, 0x60, 0x80, 60, 0]).collect();
        let mut words = vec![0xa0, 0];
        words.extend(["Glo", "ri", "a"].iter().flat_map(|w| [&[0xff, 5, w.len() as u8], w.as_bytes(), &[0x60]].concat()));
        let mut file = b"MThd\0\0\0\x06\0\x01\0\x02\0\x60".to_vec();
        for t in [&mut tune, &mut words] {
            if t.last() == Some(&0) {
                t.push(0);
            }
            t.extend([0xff, 0x2f, 0]);
            file.extend(b"MTrk");
            file.extend((t.len() as u32).to_be_bytes());
            file.extend(t.iter());
        }
        let dir = std::env::temp_dir().join(format!("innards-midi-words-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = dir.join("Hymn.mid");
        std::fs::write(&at, file).unwrap();
        assert_eq!(song(&read(&at).unwrap(), "").notes, "Gloria");
        let mut d = Desk::offline();
        d.open(crate::fixture::song(), None);
        d.edit("Write", |p| p.notes = "Slowly".into());
        d.import_midi(&at, 0);
        assert_eq!(d.p.notes, "Slowly\n\nGloria");
        assert!(d.notices.iter().any(|n| n.text.contains("in the notes about the song")));
        d.undo();
        assert_eq!(d.p.notes, "Slowly");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Bands of any size come out at a level at which one can work, without
    /// going over.
    #[test]
    fn imported_songs_are_neither_too_loud_nor_too_quiet() {
        let beat = |keys: &[u8], every: f64, len: f64, vel: f32| -> Vec<Note> {
            let steps = (16.0 / every) as usize;
            (0..steps).flat_map(|i| keys.iter().map(move |k| Note::new(i as f64 * every, len, *k, vel))).collect()
        };
        let drums = [beat(&[36], 2.0, 0.2, 0.9), beat(&[42], 0.5, 0.2, 0.7), beat(&[38], 4.0, 0.2, 0.9)].concat();
        let band = vec![
            part(0, true, drums),
            part(33, false, beat(&[40], 0.5, 0.4, 0.8)),
            part(0, false, beat(&[60, 64, 67], 1.0, 0.9, 0.7)),
            part(48, false, beat(&[64, 67, 72], 4.0, 4.0, 0.7)),
            part(30, false, beat(&[52, 59], 0.5, 0.5, 0.8)),
            part(56, false, beat(&[72], 1.0, 0.8, 0.8)),
            part(73, false, beat(&[76], 1.0, 0.8, 0.8)),
            part(61, false, beat(&[60, 64, 67], 2.0, 0.5, 0.8)),
            part(4, false, beat(&[60, 64, 67], 1.0, 0.9, 0.7)),
            part(24, false, beat(&[52, 59, 64], 0.5, 0.5, 0.7)),
            part(11, false, beat(&[72], 0.5, 0.5, 0.7)),
            part(52, false, beat(&[60, 64, 67], 4.0, 4.0, 0.7)),
        ];
        let mut out = Vec::new();
        for n in [1, 2, 3, 5, 8, 12] {
            let mut p = song(&Music { parts: band[..n].to_vec(), ..Default::default() }, "");
            innards_content::factory::fill(&mut p);
            let r = render(&p, &RenderOptions { tail: 0.0, ..Default::default() }, |_| true);
            let all = || r.left.iter().chain(&r.right);
            let peak = 20.0 * all().fold(0f32, |m, x| m.max(x.abs())).log10();
            let mean = 10.0 * (all().map(|x| x * x).sum::<f32>() / (r.left.len() * 2) as f32).log10();
            out.push((n, peak, mean));
        }
        println!("{out:?}");
        assert!(out.iter().all(|(_, peak, mean)| *peak < 0.0 && *mean > -36.0 && *mean < -10.0), "{out:?}");
    }
}
