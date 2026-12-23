//! Commands of the sample editor: for keys, the palette and the buttons.

use std::sync::Arc;

use innards_devices::samplers;
use innards_dsp::{Sample, Zone, sampler};
use innards_song::{Note, PPQ, Tick, TrackKind};
use innards_ui::{Command, Icon, Ui};

use super::ops::{Op, longest_blend};
use super::subject::{Subject, fit_window};
use super::{Found, SampleView, facts};
use crate::views::arrange::ops;
use crate::desk::{Desk, Place};
use crate::sung::{Recording, Wanted};

impl SampleView {
    pub(super) fn commands(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject) {
        let c = |name| Command::new(name).category("Sample");
        let small = self.geo.is_some_and(|g| g.wave.h < 260.0) && s.clip.is_some();
        let picked = self.pick.is_some();
        if ui.command(c("Hear the sample / stop").shortcut("p").icon(Icon::Play)) {
            self.play_or_stop(desk, s);
        }
        if ui.command(c("Show the whole sample").shortcut("w").icon(Icon::Fit)) {
            self.show_all(s, small);
        }
        if ui.command(c("Zoom to the selection").shortcut("z").icon(Icon::Fit).enabled(picked))
            && let Some(p) = self.pick
        {
            let (a, b) = s.flip_range(p);
            self.show_range(s, small, a, b);
        }
        if ui.command(c("Select the whole sample").shortcut("cmd+a").icon(Icon::Waveform)) {
            self.pick = Some((0, s.len()));
        }
        if ui.command(c("Spectrogram").shortcut("s").icon(Icon::Waveform)) {
            self.prefs.spectrogram = !self.prefs.spectrogram;
        }
        if ui.command(c("Sung notes").shortcut("n").icon(Icon::Voice)) {
            self.prefs.pitch = !self.prefs.pitch;
        }
        let ops = [
            ("Keep only the selection", "t", Icon::Cut, picked, Op::Trim),
            ("Cut out the selection", "backspace", Icon::Trash, picked, Op::Cut),
            ("Silence the selection", "", Icon::Mute, picked, Op::Silence),
            ("Normalise", "", Icon::Waveform, true, Op::Normalize),
            ("Fade in", "", Icon::Waveform, true, Op::FadeIn),
            ("Fade out", "", Icon::Waveform, true, Op::FadeOut),
            ("Reverse the sound", "", Icon::Mirror, true, Op::Reverse),
            ("Remove DC offset", "", Icon::Waveform, true, Op::RemoveDc),
        ];
        for (name, key, icon, enabled, op) in ops {
            let command = c(name).icon(icon).enabled(enabled);
            if ui.command(if key.is_empty() { command } else { command.shortcut(key) }) {
                self.begin(ui, desk, s, op);
            }
        }
        if ui.command(c("Delete").shortcut("delete").enabled(picked).hidden()) {
            self.begin(ui, desk, s, Op::Cut);
        }
        self.clipboard_commands(ui, desk, s);
        self.slice_commands(ui, desk, s);
    }

    fn clipboard_commands(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject) {
        let c = |name| Command::new(name).category("Sample");
        let picked = self.pick.is_some();
        let copy = ui.command(c("Copy sound").shortcut("cmd+c").icon(Icon::Copy).enabled(picked));
        let cut = ui.command(c("Cut sound").shortcut("cmd+x").icon(Icon::Cut).enabled(picked));
        if (copy || cut)
            && let Some((a, b)) = self.pick
        {
            let mut part = (*s.sample).clone();
            sampler::trim(&mut part, a, b);
            (part.slices, part.loop_points) = (vec![], None);
            self.clipboard = Some(Arc::new(part));
        }
        if cut {
            self.begin(ui, desk, s, Op::Cut);
        }
        if ui.command(c("Paste sound").shortcut("cmd+v").icon(Icon::Paste).enabled(self.clipboard.is_some()))
            && let Some(piece) = self.clipboard.clone()
        {
            let at = self.pick.unwrap_or((self.cursor, self.cursor));
            self.begin_on(ui, desk, s, Op::Insert(at_rate(&piece, s.sample.sample_rate)), at);
        }
    }

    fn slice_commands(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject) {
        let c = |name| Command::new(name).category("Sample");
        if ui.command(c("Mark a slice at the cursor").shortcut("m").icon(Icon::Plus)) {
            let at = super::ops::quiet_spot(&s.sample, self.cursor, (s.rate() * 0.002) as usize);
            self.add_slice(desk, s, at);
        }
        let count = s.sample.slices.len();
        for (name, key, by) in [("Next slice", "right", 1), ("Previous slice", "left", -1)] {
            if ui.command(c(name).shortcut(key).enabled(count > 0).repeats()) {
                let next = match self.slice {
                    Some(i) => (i as i64 + by).rem_euclid(count as i64) as usize,
                    None if by > 0 => 0,
                    None => count - 1,
                };
                self.choose_slice(desk, s, next);
            }
        }
        if ui.command(c("Find slices").icon(Icon::Search)) {
            self.find_slices(ui, s);
        }
        if ui.command(c("Slice to a new track").icon(Icon::Sampler)) {
            self.slice_to_track(desk, s);
        }
        if ui.command(c("Make an instrument").icon(Icon::Piano)) {
            self.make_instrument(desk, s);
        }
        for (name, icon, wanted) in [("Sing this with a voice", Icon::Voice, Wanted::Voice), ("Make notes from this", Icon::Note, Wanted::Notes)] {
            // Beside the arrangement, that one offers them already.
            if *desk.place() != Place::Song && ui.command(c(name).icon(icon)) {
                self.hear(desk, s, wanted);
            }
        }
        if ui.command(c("Find a loop").icon(Icon::Loop).enabled(s.clip.is_none())) {
            self.find(ui, s, |s| Found::Loop(sampler::find_loop(s)));
        }
        if ui.command(c("Find the root note").icon(Icon::Piano)) {
            self.find(ui, s, |s| Found::Root(facts::root(s)));
        }
        if ui.command(c("Find the tempo").icon(Icon::Metronome)) {
            self.find(ui, s, |s| Found::Tempo(facts::tempo(s)));
        }
        if ui.command(c("Fit to the song's tempo").icon(Icon::Metronome).enabled(s.sample.bpm.is_some())) {
            self.fit_tempo(ui, desk, s);
        }
    }

    pub(super) fn play_or_stop(&mut self, desk: &mut Desk, s: &Subject) {
        if self.player.is_on() {
            return self.player.stop(desk);
        }
        let n = s.len();
        let window = s.clip.as_ref().map(|w| {
            let (a, b) = (s.frame(w.from), s.frame(w.to));
            (a.min(b), a.max(b))
        });
        let window = window.filter(|(a, b)| a < b);
        let from = if self.cursor + 1 < n { self.cursor } else { 0 };
        let range = match (self.pick, window) {
            (Some(p), _) => p,
            (None, Some(w)) if !(w.0 + 1..w.1).contains(&from) => w,
            // Reversed clips play down from the cursor.
            (None, Some(w)) if s.clip.as_ref().is_some_and(|c| c.audio.reverse) => (w.0, from),
            (None, Some(w)) => (from, w.1),
            (None, None) => (from, n),
        };
        let looped = s.sample.loop_points.filter(|_| self.pick.is_none() && s.clip.is_none());
        self.player.play(desk, s, range, looped);
    }

    pub(super) fn find_slices(&mut self, ui: &Ui, s: &Subject) {
        let keen = self.prefs.keen;
        self.find(ui, s, move |s| Found::Slices(sampler::detect_slices(s, keen)));
    }

    pub(super) fn smooth_loop(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject) {
        let frames = ((self.prefs.blend as f64 * s.rate()) as usize).min(longest_blend(&s.sample));
        if frames < 8 {
            return desk.notice("The loop needs some sound before its start to blend with");
        }
        self.begin(ui, desk, s, Op::SmoothLoop(frames));
    }

    /// New length and pitch, as set in the panel.
    pub(super) fn stretch(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject) {
        let op = Op::Stretch { time: self.prefs.length as f64 / 100.0, semitones: self.prefs.semitones };
        (self.prefs.length, self.prefs.semitones) = (100.0, 0.0);
        self.begin(ui, desk, s, op);
    }

    /// Let the sample's beats fall on the song's.
    pub(super) fn fit_tempo(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Subject) {
        let Some(bpm) = s.sample.bpm.map(|b| b as f64) else { return };
        let tape = self.prefs.tape;
        let Some(w) = s.clip.as_ref().filter(|_| tape) else {
            let time = bpm / s.song_bpm;
            if (time - 1.0).abs() < 1e-4 {
                return desk.notice("It is at the song's tempo already");
            }
            self.begin_on(ui, desk, s, Op::Stretch { time, semitones: 0.0 }, (0, s.len()));
            if let Some(w) = &mut self.work {
                w.fit = true;
            }
            return;
        };
        let (id, from, to) = (w.id, w.from, w.to);
        desk.edit("Fit to tempo", |p| {
            if let Some(innards_song::Content::Audio(a)) = p.clip_mut(id).map(|c| &mut c.content) {
                a.rate = s.song_bpm / bpm;
            }
            fit_window(p, id, from, to);
            ops::settle(p, id);
        });
    }

    /// A new track that plays the slices from keys, and notes that put them
    /// together again as they were.
    pub(super) fn slice_to_track(&mut self, desk: &mut Desk, s: &Subject) {
        let mut sample = (*s.sample).clone();
        if sample.slices.is_empty() {
            sample.slices = sampler::detect_slices(&sample, self.prefs.keen);
        }
        if sample.slices.is_empty() {
            return desk.notice("No hits found to slice at");
        }
        let (title, hue) = (format!("{} slices", s.stem()), desk.next_hue());
        let map = desk.p.tempo_map();
        let start = s.id().and_then(|c| desk.p.clip(c)).map_or(desk.grid.floor(desk.cursor), |c| c.1.start);
        let n = sample.len();
        let at = |frame: usize| -> Tick {
            let seconds = frame as f64 / s.rate();
            match s.sample.bpm {
                Some(bpm) => (seconds * bpm as f64 / 60.0 * PPQ as f64).round() as Tick,
                None => map.tick(map.seconds(start as f64) + seconds).round() as Tick - start,
            }
        };
        let ends = sample.slices.iter().skip(1).copied().chain([n]);
        // Keys above the piano's end would be lost.
        let notes: Vec<Note> = (36u8..=127)
            .zip(sample.slices.iter().copied().zip(ends))
            .map(|(key, (a, b))| Note { start: at(a), len: (at(b) - at(a)).max(1), key, ..Note::new(0.0, 0.0, key, 0.9) })
            .collect();
        let len = at(n).max(1);
        let shown = title.clone();
        let make = |p: &mut innards_song::Project, name: &str| {
            let t = p.add_track(&title, TrackKind::Instrument, hue);
            p.set_instrument(t, &samplers::slices(&title, name));
            p.add_notes(t, start, len, &title, notes);
            // The slices take over; both at once would only be louder.
            s.id().and_then(|c| p.clip_mut(c)).into_iter().for_each(|c| c.muted = true);
            t
        };
        let track = if s.sample.slices.is_empty() {
            let mut track = 0;
            // Only the marks are new; both changes are one step.
            let name = desk.edit_sample("Slice to new track", &s.name, s.id(), sample, |p, name| track = make(p, name));
            self.of = Some((s.id(), name));
            track
        } else {
            desk.edit("Slice to new track", |p| make(p, &s.name))
        };
        desk.select_track(track);
        let muted = if s.clip.is_some() { ". The clip is muted" } else { "" };
        desk.notice(format!("“{shown}” plays them from {} up{muted}", innards_song::note_name(36)));
    }

    /// Notes of what is sung: in the clip, or else in the selection or the
    /// whole sample, which then begins at the cursor of the song.
    pub(super) fn hear(&mut self, desk: &mut Desk, s: &Subject, wanted: Wanted) {
        let clip = s.id().and_then(|c| desk.p.clip(c)).map(|(_, c)| Recording::Clip(c.clone()));
        let of = clip.unwrap_or_else(|| Recording::Sample {
            name: s.name.clone(),
            sample: s.sample.clone(),
            range: self.pick.filter(|(a, b)| a < b).unwrap_or((0, s.len())),
            at: desk.grid.floor(desk.cursor),
        });
        desk.hear(of, wanted);
    }

    /// A new track that plays the sample at all pitches.
    pub(super) fn make_instrument(&mut self, desk: &mut Desk, s: &Subject) {
        let zone = Zone { sample: s.name.clone(), root: s.sample.root, looped: s.sample.loop_points.is_some(), ..Default::default() };
        let (title, hue) = (s.stem().to_string(), desk.next_hue());
        let track = desk.edit("Make instrument", |p| {
            let t = p.add_track(&title, TrackKind::Instrument, hue);
            p.set_instrument(t, &samplers::sampler(&title, vec![zone]));
            t
        });
        desk.select_track(track);
        desk.notice(format!("The track “{title}” plays it at every pitch"));
    }
}

/// A sample at another rate, for pasting.
fn at_rate(s: &Arc<Sample>, rate: f32) -> Arc<Sample> {
    if s.sample_rate == rate {
        return s.clone();
    }
    let k = (s.sample_rate / rate) as f64;
    let n = (s.len() as f64 / k) as usize;
    let convert = |c: &Vec<f32>| {
        let at = |i: usize| c.get(i).copied().unwrap_or(0.0);
        let read = |i: usize| {
            let x = i as f64 * k;
            let t = x.fract() as f32;
            at(x as usize) * (1.0 - t) + at(x as usize + 1) * t
        };
        (0..n).map(read).collect()
    };
    Arc::new(Sample { channels: s.channels.iter().map(convert).collect(), sample_rate: rate, ..(**s).clone() })
}
