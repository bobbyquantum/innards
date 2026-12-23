//! Everything behind the interface: the open project with undo, the running
//! engine, selection, where in the depth we are, recording, files.
//!
//! Views read [`Desk::p`] and change it through [`Desk::edit`] (one undo
//! step) or [`Desk::drag`] (one step per gesture). Both keep the engine in
//! sync, so what you see is what plays.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use innards_content::{factory, songs};
use innards_dsp::Sample;
use innards_engine::{Event, Fragment, NodeId, Patch, Port, Signal, listen_at, node_key, patch_at, patch_at_mut};
use innards_song::*;
use innards_ui::Rect;

use crate::audio::{self, Heard, Microphone, Midi, News, Speakers};
use crate::history::History;
use crate::library::Library;
use crate::recovery::{Leftover, Recovery};
use crate::take::{self, Take};
use crate::versions::{self, Versions};
use crate::parts::looks::Looks;
use crate::parts::supply::Supply;

/// A place you can dive to. The way there is [`Desk::depth`].
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// Start screen: demos, recent projects.
    Home,
    /// Arrangement with the dock below.
    Song,
    Mixer,
    /// Note or audio clip, full size.
    Clip(u64),
    /// All devices of a track.
    Track(u64),
    /// Inside a device: the patch at `path` (empty = top level).
    Patch { device: u64, path: Vec<NodeId> },
    /// A circuit node on the bench.
    Circuit { device: u64, path: Vec<NodeId>, node: NodeId },
    /// A sample from the pool.
    Sample(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dock {
    /// Devices of the selected track.
    #[default]
    Devices,
    /// Contents of the selected clip.
    Clip,
    Mixer,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub track: Option<u64>,
    pub clips: BTreeSet<u64>,
    pub device: Option<u64>,
    /// Time range on the arrangement, if one was swept.
    pub range: Option<(Tick, Tick)>,
}

/// What ⌘C holds. Text goes to the system clipboard instead.
#[derive(Clone, Default)]
pub enum Clipboard {
    #[default]
    Empty,
    /// Starts relative to the first; keys as they were.
    Notes(Vec<Note>),
    /// (track, clip) with starts relative to the first.
    Clips(Vec<(u64, Clip)>),
    Device(Box<Device>),
    /// Parts of a device's wiring.
    Nodes(Fragment),
}

/// A place inside a device that is heard instead of the device's output.
#[derive(Clone, Debug, PartialEq)]
pub struct Listen {
    pub device: u64,
    pub path: Vec<NodeId>,
    pub port: Port,
}

/// Grid for snapping, in fractions of a quarter note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub step: Tick,
    pub on: bool,
}

impl Grid {
    pub fn snap(&self, t: Tick) -> Tick {
        if self.on { (t + self.step / 2).div_euclid(self.step) * self.step } else { t }
    }
    pub fn floor(&self, t: Tick) -> Tick {
        if self.on { t.div_euclid(self.step) * self.step } else { t }
    }
}

/// Work on another thread whose result replaces or extends the project.
enum Job {
    Open(Opening),
    Export { result: Receiver<Result<(PathBuf, f32), String>>, progress: Arc<AtomicU32>, cancel: Arc<AtomicBool> },
}

struct Opening {
    title: String,
    result: Receiver<Result<Project, String>>,
    path: Option<PathBuf>,
    play: bool,
    /// Unsaved work that is being brought back.
    leftover: Option<Leftover>,
    /// State of the open song when this was asked for.
    revision: u64,
}

/// Something that replaces the open song. The shell asks about unsaved
/// changes first: push it to [`Desk::wishes`] instead of opening directly.
#[derive(Clone)]
pub enum Wish {
    /// Build a new song, titled for the time that takes.
    New(&'static str, fn() -> Project),
    Demo(&'static songs::Song),
    /// A project folder.
    File(PathBuf),
    /// Let the user find one.
    Browse,
}

/// Message for the user, shown as a toast by the shell.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub text: String,
    pub bad: bool,
}

enum Sound {
    Live(Speakers),
    /// There is no output. Nothing is heard and time stands still, but what
    /// is sent to the engine has to be taken in all the same.
    Mute(AudioSide),
    /// Headless: time only passes in [`Desk::run`].
    Offline(AudioSide),
}

/// Seconds between two copies of unsaved work.
const AUTOSAVE: u64 = 15;
/// Seconds that an exported song may go on after its end.
const LONGEST_TAIL: f32 = 30.0;
/// Seconds between two looks for an output if there is none.
const LOOK_AGAIN: f32 = 3.0;

pub struct Desk {
    pub p: Project,
    /// Counts opened projects, for views that start afresh with each.
    pub songs: u64,
    history: History,
    saved: u64,
    pub path: Option<PathBuf>,

    pub library: Library,
    pub studio: Studio,
    /// What views look at inside devices.
    pub looks: Looks,
    /// Makes the factory sounds the project mentions.
    pub supply: Supply,
    sound: Sound,
    midi: Option<Midi>,

    pub sel: Selection,
    pub dock: Dock,
    pub grid: Grid,
    pub clipboard: Clipboard,
    pub follow: bool,
    pub metronome: bool,
    /// Where play starts and stop returns to.
    pub cursor: Tick,
    depth: Vec<Place>,
    /// Counts dives and surfacings, for the transition.
    pub moves: u64,
    /// Where on the window the next dive starts (see `parts::dive`).
    pub dive_from: Option<Rect>,
    levels: HashMap<u64, Meter>,
    listen: Option<Listen>,
    /// Live events (MIDI, letter keys) of this frame.
    pub heard: Vec<Event>,
    /// Velocity of each key held down live.
    pub held: [f32; 128],
    auditions: Vec<Audition>,
    /// Smoothed playhead.
    now: f64,

    recording: Option<Take>,
    pub notices: Vec<Notice>,
    pub wishes: Vec<Wish>,
    jobs: Vec<Job>,
    /// When unsaved work was last copied, and which revision.
    autosaved: (Instant, u64),
    recovery: Recovery,
    /// Unsaved work of an earlier run, to be offered to the user.
    pub leftovers: Vec<Leftover>,
    /// Seconds since looking for an output in vain.
    searched: f32,
    versions: Versions,
}

/// A note played by the interface, with the seconds it still has.
struct Audition {
    track: u64,
    key: u8,
    left: f32,
}

impl Desk {
    /// With sound card and MIDI, or silent if there is none.
    pub fn live() -> Self {
        let (studio, sound, notice) = match Speakers::open() {
            Ok((s, out)) => (s, Sound::Live(out), None),
            Err(e) => {
                let (s, a) = Studio::new(48_000.0, 0);
                (s, Sound::Mute(a), Some(format!("No sound: {e}")))
            }
        };
        let mut d = Self::with(studio, sound, Library::user());
        d.midi = Some(Midi::open(d.studio.live_sender()));
        d.notices.extend(notice.map(|text| Notice { text, bad: true }));
        d.leftovers = d.recovery.leftovers();
        d
    }

    /// For tests and screenshots: silent, driven by [`Self::run`].
    pub fn offline() -> Self {
        Self::offline_at(Library::at(&std::env::temp_dir().join("innards-offline")))
    }

    /// The same with a library of its own.
    pub fn offline_at(library: Library) -> Self {
        let (studio, audio) = Studio::new(48_000.0, 2);
        let mut d = Self::with(studio, Sound::Offline(audio), library);
        d.leftovers = d.recovery.leftovers();
        d
    }

    fn with(studio: Studio, sound: Sound, library: Library) -> Self {
        Self {
            recovery: Recovery::new(library.root()),
            leftovers: Vec::new(),
            searched: 0.0,
            p: Project::default(),
            songs: 0,
            history: History::default(),
            saved: 0,
            path: None,
            library,
            studio,
            looks: Looks::default(),
            supply: Supply::default(),
            sound,
            midi: None,
            sel: Selection::default(),
            dock: Dock::default(),
            grid: Grid { step: PPQ / 4, on: true },
            clipboard: Clipboard::default(),
            follow: true,
            metronome: false,
            cursor: 0,
            depth: vec![Place::Home],
            moves: 0,
            dive_from: None,
            levels: HashMap::new(),
            listen: None,
            heard: Vec::new(),
            held: [0.0; 128],
            auditions: Vec::new(),
            now: 0.0,
            recording: None,
            notices: Vec::new(),
            wishes: Vec::new(),
            jobs: Vec::new(),
            autosaved: (Instant::now(), 0),
            versions: Versions::default(),
        }
    }

    /// Render `seconds` of audio if offline.
    pub fn run(&mut self, seconds: f32) {
        let frames = (seconds * self.studio.sample_rate()) as usize;
        if let Sound::Offline(a) = &mut self.sound {
            let (mut l, mut r) = ([0.0; 512], [0.0; 512]);
            for at in (0..frames).step_by(512) {
                let n = (frames - at).min(512);
                a.process(&mut l[..n], &mut r[..n]);
            }
        }
    }

    /// Time stands still between calls of [`Self::run`]: background work
    /// may be waited for, so that pictures and tests don't depend on luck.
    /// Nothing outside of the program is touched either: no file panels, no
    /// microphone, no other programs.
    pub fn is_offline(&self) -> bool {
        matches!(self.sound, Sound::Offline(_))
    }

    /// With a person in front of it, not a test or a picture.
    pub fn is_live(&self) -> bool {
        !self.is_offline()
    }

    pub fn output_name(&self) -> &str {
        match &self.sound {
            Sound::Live(s) => &s.device,
            _ => "No output",
        }
    }
    pub fn midi_names(&self) -> &[String] {
        self.midi.as_ref().map_or(&[], |m| &m.names)
    }

    /// Call once per frame with the seconds since the last one.
    pub fn tick(&mut self, dt: f32) {
        self.studio.collect();
        self.looks.apply(&mut self.studio);
        if self.supply.tick(&mut self.p) || self.studio.behind() {
            self.sync();
        }
        for t in self.p.all_tracks() {
            self.levels.insert(t.id, self.studio.meter(t.id));
        }
        self.follow_clock(dt);
        self.check_listening();
        self.listen();
        self.end_auditions(dt);
        self.follow_recording();
        self.follow_output(dt);
        self.poll_jobs();
        self.autosave();
    }

    /// Level of a track's channel since the last frame.
    pub fn level(&self, track: u64) -> Meter {
        self.levels.get(&track).copied().unwrap_or_default()
    }

    /// Recent samples of a signal inside a device (node key, output port),
    /// oldest first. Ask every frame while it is shown: recording starts
    /// with the first call, and `false` means there is nothing to see (yet).
    pub fn probe(&mut self, device: u64, signal: (u64, usize), out: &mut [f32]) -> bool {
        self.looks.probe(&self.studio, device, signal, out)
    }

    /// Latest telemetry of a chip inside a device, by node key; returns how
    /// many values there are. Ask every frame, as with [`Self::probe`].
    pub fn watch(&mut self, device: u64, chip: u64, out: &mut [f32]) -> usize {
        self.looks.watch(&self.studio, device, chip, out)
    }

    /// The playhead, in ticks.
    pub fn now(&self) -> f64 {
        self.now
    }

    /// The engine's clock moves in steps of one buffer: glide along with it.
    fn follow_clock(&mut self, dt: f32) {
        let real = self.studio.position();
        let map = self.p.tempo_map();
        let ahead = map.tick(map.seconds(self.now) + dt as f64);
        let off = real - ahead;
        self.now = if self.playing() && off.abs() < PPQ as f64 / 5.0 { ahead + off * 0.15 } else { real };
    }

    /// Take in what is played live.
    fn listen(&mut self) {
        self.heard = self.studio.heard();
        for e in &self.heard {
            match e {
                Event::NoteOn { key, velocity, .. } => self.held[*key as usize & 127] = *velocity,
                Event::NoteOff { key } => self.held[*key as usize & 127] = 0.0,
                Event::AllNotesOff => self.held = [0.0; 128],
                _ => {}
            }
        }
    }

    /// Play a note on a track for `seconds`, to hear what is being edited.
    /// Its end always comes, even if whoever asked for it is gone.
    pub fn strike(&mut self, track: u64, note: Event, seconds: f32) {
        let Event::NoteOn { key, .. } = note else { return };
        self.let_go(track, key);
        self.studio.live(track, note);
        self.auditions.push(Audition { track, key, left: seconds });
    }

    /// Keep a note begun with [`Self::strike`] for at least `seconds` more:
    /// call it every frame while a button is held.
    pub fn sustain(&mut self, track: u64, key: u8, seconds: f32) {
        for a in self.auditions.iter_mut().filter(|a| a.track == track && a.key == key) {
            a.left = a.left.max(seconds);
        }
    }

    pub fn let_go(&mut self, track: u64, key: u8) {
        if let Some(i) = self.auditions.iter().position(|a| a.track == track && a.key == key) {
            self.auditions.swap_remove(i);
            self.studio.live(track, Event::off(key));
        }
    }

    /// Keys sounding on a track through [`Self::strike`].
    pub fn auditions(&self, track: u64) -> impl Iterator<Item = u8> {
        self.auditions.iter().filter(move |a| a.track == track).map(|a| a.key)
    }

    fn end_auditions(&mut self, dt: f32) {
        for a in &mut self.auditions {
            a.left -= dt;
        }
        while let Some(a) = self.auditions.iter().find(|a| a.left <= 0.0) {
            self.let_go(a.track, a.key);
        }
    }

    fn follow_output(&mut self, dt: f32) {
        match &mut self.sound {
            Sound::Live(s) => match s.news() {
                News::None => {}
                News::Moved => {
                    let text = format!("Playing through {}", s.device);
                    self.notice(text);
                }
                News::Gone => self.reopen_audio(),
            },
            Sound::Mute(a) => {
                a.process(&mut [0.0], &mut [0.0]);
                self.searched += dt;
                if self.searched > LOOK_AGAIN {
                    self.searched = 0.0;
                    if audio::has_output() {
                        self.reopen_audio();
                    }
                }
            }
            Sound::Offline(_) => {}
        }
    }

    /// Reconnect to the (new) default output and look for MIDI devices.
    pub fn reopen_audio(&mut self) {
        if self.is_offline() {
            return;
        }
        // The output has to go before it is opened anew.
        let was_mute = matches!(self.sound, Sound::Mute(_));
        let (mute, a) = Studio::new(48_000.0, 0);
        self.sound = Sound::Mute(a);
        match Speakers::open() {
            Ok((s, out)) => {
                self.notice(format!("Playing through {}", out.device));
                self.sound = Sound::Live(out);
                self.change_studio(s);
                self.midi = Some(Midi::open(self.studio.live_sender()));
            }
            Err(e) => {
                self.change_studio(mute);
                if !was_mute {
                    self.complain(format!("No sound: {e}"));
                }
            }
        }
    }

    /// Go on with another engine where the old one was.
    fn change_studio(&mut self, new: Studio) {
        // A recording ends here, and what it has is kept.
        self.stop_recording();
        let (playing, at) = (self.playing(), self.studio.position());
        self.studio = new;
        self.auditions.clear();
        self.held = [0.0; 128];
        self.sync();
        self.studio.metronome(self.metronome);
        if let Some(t) = self.sel.track {
            self.studio.focus(t);
        }
        self.aim_live();
        self.studio.seek(if playing { at as Tick } else { self.cursor });
        if playing {
            self.studio.play();
        }
    }

    pub fn notice(&mut self, text: impl Into<String>) {
        self.notices.push(Notice { text: text.into(), bad: false });
    }
    pub fn complain(&mut self, text: impl Into<String>) {
        self.notices.push(Notice { text: text.into(), bad: true });
    }

    // ---- listening inside -------------------------------------------------------

    /// Hear one signal inside a device instead of its output; `None` goes
    /// back to normal. Only the running engine knows: nothing is saved and
    /// nothing can be undone. Ends by itself when that device is left.
    pub fn listen_to(&mut self, to: Option<Listen>) {
        if self.listen != to {
            self.listen = to;
            self.sync();
        }
    }
    pub fn listening(&self) -> Option<&Listen> {
        self.listen.as_ref()
    }

    fn check_listening(&mut self) {
        let Some(l) = &self.listen else { return };
        let here = match self.place() {
            Place::Patch { device, .. } | Place::Circuit { device, .. } => *device == l.device,
            _ => false,
        };
        let there = self.p.device(l.device).and_then(|d| patch_at(&d.1.patch, &l.path)?.node(l.port.node)).is_some();
        if !here || !there {
            self.listen_to(None);
        }
    }

    /// Bring the engine up to date with the project.
    fn sync(&mut self) {
        match self.with_listening() {
            Some(p) => self.studio.sync(&p),
            None => self.studio.sync(&self.p),
        }
    }

    fn with_listening(&self) -> Option<Project> {
        let l = self.listen.as_ref()?;
        let key = (node_key(innards_engine::level_key(&l.path), l.port.node), l.port.port);
        // Unknown while it reaches no output: summing one voice is harmless.
        let signal = self.studio.device(l.device).and_then(|h| h.info().signals.get(&key)).map(|t| t.signal);
        let poly = !matches!(signal, Some(Signal::Mono | Signal::Const));
        let mut p = self.p.clone();
        let d = p.device_mut(l.device)?;
        d.patch = listen_at(&d.patch, &l.path, l.port, poly)?;
        Some(p)
    }

    // ---- editing ---------------------------------------------------------------

    /// Change the project as one undo step.
    pub fn edit<R>(&mut self, name: &str, f: impl FnOnce(&mut Project) -> R) -> R {
        self.history.record(name, None, &self.p);
        let r = f(&mut self.p);
        self.sync();
        r
    }

    /// Change something more as part of the undo step just made.
    pub fn extend<R>(&mut self, f: impl FnOnce(&mut Project) -> R) -> R {
        let r = f(&mut self.p);
        self.sync();
        r
    }

    /// Change the project as part of a gesture: calls with the same `key`
    /// form one undo step until [`Self::seal`] (on release).
    pub fn drag<R>(&mut self, name: &str, key: u64, f: impl FnOnce(&mut Project) -> R) -> R {
        self.history.record(name, Some(key), &self.p);
        let r = f(&mut self.p);
        self.sync();
        r
    }

    pub fn seal(&mut self) {
        self.history.seal();
    }

    /// Throw away the gesture in progress (Esc while dragging).
    pub fn abort(&mut self) {
        self.undo();
    }

    pub fn undo(&mut self) {
        if self.history.undo(&mut self.p).is_some() {
            self.after_time_travel();
        }
    }
    pub fn redo(&mut self) {
        if self.history.redo(&mut self.p).is_some() {
            self.after_time_travel();
        }
    }
    pub fn can_undo(&self) -> Option<&str> {
        self.history.can_undo()
    }
    pub fn can_redo(&self) -> Option<&str> {
        self.history.can_redo()
    }

    fn after_time_travel(&mut self) {
        self.sync();
        if let Some(Place::Sample(name)) = self.depth.last_mut()
            && let Some(other) = self.versions.follow(name, |n| self.p.samples.get(n).is_some())
        {
            *name = other;
        }
        self.sel.clips.retain(|c| self.p.clip(*c).is_some());
        self.sel.track = self.sel.track.filter(|t| self.p.track(*t).is_some());
        self.sel.device = self.sel.device.filter(|d| self.p.device(*d).is_some());
        while self.depth.len() > 1 && !self.exists(self.place()) {
            self.depth.pop();
            self.moves += 1;
        }
        self.aim_live();
    }

    /// Turn a knob (part of a gesture; seal on release).
    pub fn turn(&mut self, device: u64, knob: &str, value: f32) {
        let key = id_of(&(device, knob));
        self.drag(&format!("Change {knob}"), key, |p| {
            if let Some(d) = p.device_mut(device) {
                d.params.insert(knob.into(), value);
            }
            if knob == "sidechain" {
                crate::parts::listen(p, device);
            }
        });
    }

    /// Edit the patch at `path` inside a device. Only this instance changes.
    pub fn rewire<R>(&mut self, name: &str, device: u64, path: &[NodeId], f: impl FnOnce(&mut Patch) -> R) -> Option<R> {
        self.edit(name, |p| p.device_mut(device).and_then(|d| patch_at_mut(&mut d.patch, path)).map(f))
    }

    /// Like [`Self::rewire`], as part of a gesture.
    pub fn rewire_drag<R>(
        &mut self,
        name: &str,
        key: u64,
        device: u64,
        path: &[NodeId],
        f: impl FnOnce(&mut Patch) -> R,
    ) -> Option<R> {
        self.drag(name, key, |p| p.device_mut(device).and_then(|d| patch_at_mut(&mut d.patch, path)).map(f))
    }

    // ---- selection and depth -----------------------------------------------------

    pub fn select_track(&mut self, id: u64) {
        if self.sel.track != Some(id) {
            self.sel.track = Some(id);
            self.sel.device = None;
            self.studio.focus(id);
            self.aim_live();
        }
    }

    /// Live playing goes to the selected instrument track.
    fn aim_live(&mut self) {
        let t = self.sel.track.filter(|t| self.p.track(*t).is_some_and(|t| t.instrument.is_some()));
        self.studio.set_live_target(t.unwrap_or(0));
    }

    pub fn place(&self) -> &Place {
        &self.depth[self.depth.len() - 1]
    }
    pub fn depth(&self) -> &[Place] {
        &self.depth
    }

    /// Go deeper.
    pub fn dive(&mut self, to: Place) {
        if *self.place() != to && self.exists(&to) {
            self.depth.push(to);
            self.moves += 1;
        }
    }

    /// Go up one level; the bottom of the stack stays.
    pub fn surface(&mut self) {
        if self.depth.len() > 1 {
            self.depth.pop();
            self.moves += 1;
        }
    }

    /// Go up to level `n` (0 = start screen).
    pub fn surface_to(&mut self, n: usize) {
        if n + 1 < self.depth.len() {
            self.depth.truncate(n + 1);
            self.moves += 1;
        }
    }

    /// Jump: home, song, then the given places.
    pub fn go(&mut self, places: impl IntoIterator<Item = Place>) {
        let mut d = vec![Place::Home, Place::Song];
        d.extend(places.into_iter().filter(|p| self.exists(p)));
        if d != self.depth {
            self.depth = d;
            self.moves += 1;
        }
    }

    fn exists(&self, place: &Place) -> bool {
        match place {
            Place::Home | Place::Song | Place::Mixer => true,
            Place::Clip(c) => self.p.clip(*c).is_some(),
            Place::Track(t) => self.p.track(*t).is_some(),
            Place::Patch { device, path } => self.p.device(*device).is_some_and(|d| patch_at(&d.1.patch, path).is_some()),
            Place::Circuit { device, path, node } => {
                self.p.device(*device).and_then(|d| patch_at(&d.1.patch, path)).is_some_and(|p| p.node(*node).is_some())
            }
            Place::Sample(s) => self.p.samples.get(s).is_some(),
        }
    }

    // ---- transport ---------------------------------------------------------------

    pub fn playing(&self) -> bool {
        self.studio.playing()
    }

    pub fn toggle_play(&mut self) {
        if self.recording.is_some() {
            self.stop_recording();
        } else if self.playing() {
            self.stop();
        } else {
            self.studio.seek(self.cursor);
            self.studio.play();
        }
    }

    pub fn stop(&mut self) {
        self.studio.stop();
        self.studio.seek(self.cursor);
    }

    /// Move the playhead, playing or not.
    pub fn locate(&mut self, t: Tick) {
        self.cursor = t.max(0);
        self.studio.seek(self.cursor);
    }

    pub fn set_metronome(&mut self, on: bool) {
        self.metronome = on;
        self.studio.metronome(on || self.recording.is_some());
    }

    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// The track being recorded on and where the recording began.
    pub fn recording_on(&self) -> Option<(u64, Tick)> {
        self.recording.as_ref().map(|t| (t.track, t.from))
    }

    /// Record notes into the selected instrument track, or the microphone
    /// into the selected audio track: from the cursor on, or from here if
    /// the song is playing.
    pub fn record(&mut self) {
        if self.recording.is_some() {
            return self.stop_recording();
        }
        let Some(t) = self.sel.track.and_then(|t| self.p.track(t)).cloned() else {
            return self.complain("Select a track to record on");
        };
        let mic = match t.kind {
            TrackKind::Instrument => None,
            TrackKind::Bus => return self.complain("Buses can't record; select an instrument or audio track"),
            TrackKind::Audio if self.is_offline() => return self.complain("Can't record: no microphone"),
            TrackKind::Audio => match Microphone::open() {
                Ok(m) => Some(m),
                Err(e) => return self.complain(format!("Can't record: {e}")),
            },
        };
        let running = self.playing();
        let from = if running { self.studio.position() as Tick } else { self.cursor };
        let heard_from = if running { self.studio.heard_from() } else { None };
        self.recording = Some(Take { from, notes: Vec::new(), mic, track: t.id, heard_from });
        self.studio.recorded();
        self.studio.record(true);
        self.studio.metronome(true);
        if !running {
            self.studio.seek(from);
            self.studio.play();
        }
    }

    /// Take in what the recording heard so far.
    fn follow_recording(&mut self) {
        let playing = self.playing();
        let Some(t) = &mut self.recording else { return };
        t.notes.extend(self.studio.recorded());
        if t.heard_from.is_none() && playing {
            t.heard_from = self.studio.heard_from();
        }
        if let Some(m) = &mut t.mic {
            m.collect();
        }
    }

    pub fn stop_recording(&mut self) {
        let end = self.studio.position() as Tick;
        self.follow_recording();
        let Some(take) = self.recording.take() else { return };
        self.studio.record(false);
        self.studio.metronome(self.metronome);
        self.stop();
        let looped = self.p.loop_on.then_some(self.p.loop_range).filter(|l| l.1 > l.0);
        match take.mic {
            Some(m) => self.keep_sound(take.track, &m.finish(), take.from, take.heard_from, looped),
            None => self.keep_notes(take.track, take::notes(&take.notes, end, looped), take.from),
        }
    }

    fn keep_notes(&mut self, track: u64, notes: Vec<Note>, from: Tick) {
        if notes.is_empty() {
            return self.notice("No notes were played");
        }
        let (start, len, notes) = take::whole_bars(notes, from, self.p.bar());
        let hue = self.next_hue();
        let (track, id) = self.edit("Record notes", |p| {
            let track = track_for(p, track, TrackKind::Instrument, hue);
            let old = p.track(track).map_or(Vec::new(), |t| take::notes_between(t, start, start + len));
            let id = p.fresh_id();
            let mut all = [old, notes].concat();
            all.sort_by_key(|n| (n.start, n.key));
            let all = Content::Notes(Arc::new(all));
            let clip = Clip { id, start, len, name: "Take".into(), content: all, ..Default::default() };
            crate::views::arrange::put(p, track, clip, &BTreeSet::new());
            (track, id)
        });
        self.select_track(track);
        self.sel.clips = [id].into();
    }

    fn keep_sound(&mut self, track: u64, h: &Heard, from: Tick, heard_from: Option<f64>, looped: Option<(Tick, Tick)>) {
        let silent = h.frames.iter().all(|f| *f == [0.0; 2]);
        if h.frames.len() < 1000 || silent {
            return self.complain("Nothing was recorded. Is the microphone allowed in System Settings?");
        }
        let placed = take::place(h, from, heard_from, &self.p.tempo_map(), looped);
        let name = self.fresh_sample_name("take");
        let sample = take::named(placed.sample, &name);
        let hue = self.next_hue();
        let (track, id) = self.edit("Record audio", |p| {
            p.samples.insert(name.clone(), sample);
            let track = track_for(p, track, TrackKind::Audio, hue);
            let id = p.fresh_id();
            let audio = AudioClip { sample: name.clone(), start: placed.start, ..Default::default() };
            let clip = Clip { id, start: placed.at, len: placed.len, name, content: Content::Audio(audio), ..Default::default() };
            crate::views::arrange::put(p, track, clip, &BTreeSet::new());
            (track, id)
        });
        self.select_track(track);
        self.sel.clips = [id].into();
        if placed.rounds > 1 {
            self.notice(format!("{} rounds recorded; the last whole one is on the track", placed.rounds));
        }
    }

    pub fn fresh_sample_name(&self, stem: &str) -> String {
        let free = |n: &String| {
            self.p.samples.get(n).is_none()
                && !self.versions.is_made(n)
                && !self.p.missing.iter().any(|d| d.name == *n)
        };
        (1..).map(|i| format!("{stem} {i}")).find(free).unwrap_or_default()
    }

    /// Put an edited version of the sample `from` into the pool, for one clip
    /// or for everything that plays it, and change more with it in the same
    /// undo step. Returns the new name.
    pub fn edit_sample(&mut self, what: &str, from: &str, clip: Option<u64>, new: Sample, more: impl FnOnce(&mut Project, &str)) -> String {
        let name = self.fresh_sample_name(&format!("{} edit", versions::stem(from)));
        let between = self.versions.is_made(from);
        self.edit(what, |p| {
            p.samples.insert(name.clone(), Arc::new(Sample { name: name.clone(), ..new }));
            match clip.and_then(|c| p.clip_mut(c)).map(|c| &mut c.content) {
                Some(Content::Audio(a)) => a.sample = name.clone(),
                _ => versions::repoint(p, from, &name),
            }
            more(p, &name);
            if between && versions::uses(p, from) == (0, 0) {
                p.samples.remove(from);
            }
        });
        self.versions.add(from, &name);
        for place in &mut self.depth {
            if *place == Place::Sample(from.into()) {
                *place = Place::Sample(name.clone());
            }
        }
        name
    }

    /// Read a WAV file and put it on an audio track at `at`; makes a new
    /// track if `track` isn't an audio track. Returns the clip.
    pub fn import(&mut self, file: &Path, track: Option<u64>, at: Tick) -> Option<u64> {
        let s = match Sample::load_wav(file) {
            Ok(s) => s,
            Err(e) => {
                self.complain(format!("Can't read {}: {e}", file.display()));
                return None;
            }
        };
        let stem = file.file_stem().map_or("audio".into(), |s| s.to_string_lossy().to_string());
        let name = if self.p.samples.get(&stem).is_some() { self.fresh_sample_name(&stem) } else { stem.clone() };
        let (s, hue) = (Arc::new(s), self.next_hue());
        let (track, clip) = self.edit("Add audio", |p| crate::views::arrange::add_sample(p, track, at, &name, &s, hue));
        self.select_track(track);
        self.sel.clips = [clip].into();
        Some(clip)
    }

    pub fn toggle_loop(&mut self) {
        let bar = self.p.bar();
        self.edit("Loop", |p| {
            p.loop_on = !p.loop_on;
            // Not the silence after the music: a beat of one bar goes round.
            let end = (p.end() + bar - 1).div_euclid(bar) * bar;
            let (a, b) = &mut p.loop_range;
            if p.loop_on && end > *a && *b > end {
                *b = end;
            }
            if *b <= *a {
                (*a, *b) = (0, if end > 0 { end.min(bar * 4) } else { bar * 4 });
            }
        });
    }

    pub fn rename(&mut self, name: &str) {
        if self.p.name != name {
            self.edit("Rename song", |p| p.name = name.into());
        }
    }

    /// Add a stock device: effects go to the end of the selected track,
    /// instruments where [`Self::seat`] says.
    pub fn add_stock(&mut self, id: &str, preset: Option<&str>) {
        self.put_stock(id, preset, false);
    }

    /// Let the selected track play this instrument from now on.
    pub fn swap_stock(&mut self, id: &str, preset: Option<&str>) {
        self.put_stock(id, preset, true);
    }

    fn put_stock(&mut self, id: &str, preset: Option<&str>, swap: bool) {
        let Some(def) = innards_devices::find(id) else { return };
        let Some(patch) = innards_devices::patch(id) else { return };
        let settings = preset.and_then(|n| (def.presets)().into_iter().find(|p| p.name == n));
        self.put_device(&patch, settings.as_ref(), &patch.name, swap);
    }

    /// Add a device the user saved: like [`Self::add_stock`].
    pub fn add_own(&mut self, s: &crate::library::Saved) {
        self.put_own(s, false);
    }
    pub fn swap_own(&mut self, s: &crate::library::Saved) {
        self.put_own(s, true);
    }

    fn put_own(&mut self, s: &crate::library::Saved, swap: bool) {
        match self.library.load_device(s) {
            Ok(patch) => self.put_device(&patch, None, &s.name, swap),
            Err(e) => self.complain(format!("Can't read {}: {e}", s.name)),
        }
    }

    /// The track an instrument of this name goes on when it is added, `None`
    /// for a new one. A track that already plays something keeps its sound,
    /// unless it is the same instrument with other settings.
    pub fn seat(&self, device: &str) -> Option<u64> {
        let t = self.sel.track.and_then(|t| self.p.track(t)).filter(|t| t.kind == TrackKind::Instrument)?;
        let music = t.clips.iter().any(|c| c.notes().is_some_and(|n| !n.is_empty()));
        let same = t.instrument.as_ref().is_none_or(|d| d.patch.name == device);
        (same || !music).then_some(t.id)
    }

    fn put_device(&mut self, patch: &Arc<Patch>, settings: Option<&innards_devices::Preset>, name: &str, swap: bool) {
        let effect = !patch.inputs.is_empty();
        let selected = self.sel.track.and_then(|t| self.p.track(t));
        let track = match (effect, swap) {
            (true, _) => selected.map(|t| t.id).or(Some(MASTER)),
            (_, true) => selected.filter(|t| t.kind == TrackKind::Instrument).map(|t| t.id),
            _ => self.seat(&patch.name),
        };
        let hue = self.next_hue();
        let title = settings.map_or(name.to_string(), |s| proper_name(s.name));
        let (track, device) = self.edit(&format!("Add {name}"), |p| {
            let track = track.unwrap_or_else(|| p.add_track(&title, TrackKind::Instrument, hue));
            if effect {
                let id = p.add_insert(track, patch);
                let key = p.key;
                if let Some(d) = p.device_mut(id) {
                    crate::parts::dress(d, settings, key);
                }
                crate::parts::listen(p, id);
                return (track, id);
            }
            let id = name_after_sound(p, track, |p| {
                let old = p.track(track).and_then(|t| t.instrument.as_ref()).map(|d| (d.id, d.patch.name == patch.name));
                let (id, same) = old.unwrap_or_else(|| (p.set_instrument(track, patch), true));
                let key = p.key;
                match (settings, p.device_mut(id)) {
                    // The same instrument keeps what was rewired in it.
                    (Some(_), Some(d)) if same => crate::parts::dress(d, settings, key),
                    _ => crate::parts::plate::exchange(p, id, patch, settings),
                }
                id
            });
            (track, id)
        });
        // Show what was added, but leave whoever tries sounds for a clip alone.
        if effect || self.sel.track != Some(track) {
            self.dock = Dock::Devices;
        }
        if self.sel.track != Some(track) {
            self.sel.clips.clear();
        }
        self.select_track(track);
        self.sel.device = Some(device);
        self.aim_live();
    }

    /// Put a sample on an audio track at the cursor: the selected one, or a
    /// new one. Factory samples come from their recipes.
    pub fn add_sample(&mut self, name: &str) {
        let Some(s) = self.p.samples.get(name).cloned().or_else(|| factory::get(name)) else {
            return self.complain(format!("There is no sample {name}"));
        };
        let (track, at, hue) = (self.sel.track, self.cursor, self.next_hue());
        let (track, clip) = self.edit("Add audio", |p| crate::views::arrange::add_sample(p, track, at, name, &s, hue));
        self.select_track(track);
        self.sel.clips = [clip].into();
    }

    /// A clip or device plays this sample of the pool.
    pub fn uses_sample(&self, name: &str) -> bool {
        fn within(p: &Patch, name: &str) -> bool {
            p.nodes.iter().any(|n| match &n.kind {
                innards_engine::NodeKind::Prim(innards_engine::Prim::Kernel(k)) => {
                    k.config.sample.as_deref() == Some(name) || k.config.zones.iter().any(|z| z.sample == name)
                }
                innards_engine::NodeKind::Sub(s) => within(s, name),
                _ => false,
            })
        }
        let in_clip = |c: &Arc<Clip>| matches!(&c.content, Content::Audio(a) if a.sample == name);
        self.p.tracks.iter().any(|t| t.clips.iter().any(in_clip)) || self.p.devices().any(|d| within(&d.patch, name))
    }

    /// A hue away from the last track's.
    pub fn next_hue(&self) -> f32 {
        let last = self.p.tracks.last().map_or(0.0, |t| t.hue);
        (last + 0.382).fract()
    }

    // ---- files -------------------------------------------------------------------

    pub fn is_dirty(&self) -> bool {
        self.history.revision != self.saved
    }

    /// Show a project, replacing the open one.
    pub fn open(&mut self, p: Project, path: Option<PathBuf>) {
        if self.recording.take().is_some() {
            self.studio.record(false);
            self.studio.metronome(self.metronome);
        }
        self.recovery.clear();
        self.studio.stop();
        self.p = p;
        self.songs += 1;
        if let Some(dir) = &path {
            self.library.remember(dir);
        }
        self.path = path;
        self.versions = Versions::default();
        self.history.clear();
        self.history.revision += 1;
        self.saved = self.history.revision;
        self.sel = Selection::default();
        self.cursor = 0;
        self.sync();
        self.studio.seek(0);
        let plays = |t: &&Arc<Track>| t.kind != TrackKind::Bus;
        if let Some(t) = self.p.tracks.iter().find(plays).or(self.p.tracks.first()).map(|t| t.id) {
            self.select_track(t);
        }
        self.go([]);
    }

    pub fn new_song(&mut self) {
        let mut p = Project::new("Untitled", 120.0);
        p.key = Key { root: 9, scale: 2 };
        self.open(p, None);
    }

    /// Build a new song in the background, then show it.
    pub fn open_new(&mut self, title: &str, build: fn() -> Project) {
        self.open_later(title.into(), None, false, move || Ok(build()));
    }

    /// A song has been opened or made since the program started.
    pub fn has_song(&self) -> bool {
        self.history.revision > 0
    }

    /// Build a demo song in the background, then show it.
    pub fn open_demo(&mut self, song: &'static songs::Song, play: bool) {
        let build = song.build;
        self.open_later(song.title.into(), None, play, move || Ok(build()));
    }

    pub fn open_file(&mut self, dir: &Path) {
        let d = dir.to_path_buf();
        let title = title_of(dir);
        self.open_later(title, Some(d.clone()), false, move || file::load(&d, factory::get));
    }

    fn open_later(
        &mut self,
        title: String,
        path: Option<PathBuf>,
        play: bool,
        f: impl FnOnce() -> Result<Project, String> + std::marker::Send + 'static,
    ) {
        let (tx, result) = channel();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
            let _ = tx.send(r.unwrap_or_else(|_| Err("something went wrong while building it".into())));
        });
        self.jobs.retain(|j| !matches!(j, Job::Open(_)));
        let revision = self.history.revision;
        self.jobs.push(Job::Open(Opening { title, result, path, play, leftover: None, revision }));
    }

    /// Bring back the unsaved work of an earlier run.
    pub fn recover(&mut self, l: Leftover) {
        let from = l.clone();
        self.open_later("the unsaved song".into(), l.origin.clone(), false, move || from.load());
        if let Some(Job::Open(o)) = self.jobs.last_mut() {
            o.leftover = Some(l);
        }
    }

    /// Title of the project being opened.
    pub fn opening(&self) -> Option<&str> {
        self.jobs.iter().find_map(|j| match j {
            Job::Open(o) => Some(o.title.as_str()),
            _ => None,
        })
    }

    /// Wait for background work (headless use).
    pub fn finish_jobs(&mut self) {
        while !self.jobs.is_empty() {
            self.poll_jobs();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn poll_jobs(&mut self) {
        for j in std::mem::take(&mut self.jobs) {
            match j {
                Job::Open(o) => match o.result.try_recv() {
                    Err(std::sync::mpsc::TryRecvError::Empty) => self.jobs.push(Job::Open(o)),
                    Ok(Ok(p)) => self.opened(p, o),
                    Ok(Err(e)) => self.complain(format!("Can't open {}: {e}", o.title)),
                    Err(_) => self.complain(format!("Can't open {}", o.title)),
                },
                Job::Export { result, progress, cancel } => match result.try_recv() {
                    Err(std::sync::mpsc::TryRecvError::Empty) => self.jobs.push(Job::Export { result, progress, cancel }),
                    Ok(Ok((path, over))) if over > 0.05 => self.complain(format!(
                        "Exported {}, but it is up to {over:.1} dB too loud and distorts there: turn the master down",
                        path.display()
                    )),
                    Ok(Ok((path, _))) => self.notice(format!("Exported {}", path.display())),
                    Ok(Err(e)) => self.complain(format!("Export failed: {e}")),
                    Err(_) => self.complain("Export failed"),
                },
            }
        }
    }

    fn opened(&mut self, p: Project, o: Opening) {
        if self.is_dirty() && self.history.revision != o.revision {
            // Edited while it was loading, so nobody was asked about that.
            return self.complain(format!("{} wasn't opened, because this song has changed meanwhile", o.title));
        }
        self.open(p, o.path);
        if o.play {
            self.studio.play();
        }
        if let Some(l) = o.leftover {
            // Not saved yet: the old copy goes when there is a new one.
            self.saved = u64::MAX;
            self.autosave_now();
            self.recovery.finish();
            if self.recovery_trouble().is_none() {
                l.throw_away();
            }
        }
        let missing: Vec<&str> = self.p.missing.iter().map(|d| d.name.as_str()).collect();
        if let [first, rest @ ..] = &missing[..] {
            let more = if rest.is_empty() { String::new() } else { format!(" and {} more", rest.len()) };
            self.complain(format!("Can't find the sound “{first}”{more}: silent until its file is back in the song's folder"));
        }
    }

    pub fn save(&mut self, dir: &Path) {
        match file::save(&self.p, dir) {
            Ok(()) => {
                self.path = Some(dir.to_path_buf());
                self.library.remember(dir);
                self.saved = self.history.revision;
                self.recovery.clear();
                self.notice(format!("Saved {}", dir.display()));
            }
            Err(e) => self.complain(format!("Couldn't save: {e}")),
        }
    }

    /// Keep a copy of unsaved work for the case that the program dies.
    fn autosave(&mut self) {
        if let Some(e) = self.recovery_trouble() {
            self.complain(format!("Can't keep a copy of unsaved work: {e}"));
        }
        let (at, rev) = self.autosaved;
        if at.elapsed().as_secs() >= AUTOSAVE && rev != self.history.revision && self.is_dirty() && !self.is_offline() {
            self.autosave_now();
        }
    }

    /// The same at once, also without a person in front of it.
    pub fn autosave_now(&mut self) {
        self.autosaved = (Instant::now(), self.history.revision);
        self.recovery.keep(&self.p, self.path.as_deref());
    }

    /// Wait until the copy is on the disk.
    pub fn finish_copy(&self) {
        self.recovery.finish();
    }

    fn recovery_trouble(&mut self) -> Option<String> {
        self.recovery.trouble()
    }

    /// The user is done, and either saved or didn't want to: leave no copy
    /// behind. Without this call, the next start offers it.
    pub fn farewell(&mut self) {
        self.recovery.clear();
        self.recovery.finish();
    }

    /// Sample rate of exported files: that of the output, unless it is a
    /// telephone's, like that of headphones whose microphone is in use.
    pub fn export_rate(&self) -> f32 {
        let sr = self.studio.sample_rate();
        if sr < 44_100.0 { 48_000.0 } else { sr }
    }

    /// Render to a WAV file in the background; `stems` adds a folder with
    /// one file per track.
    pub fn export(&mut self, to: PathBuf, range: Option<(Tick, Tick)>, stems: bool) {
        let mut p = self.p.clone();
        let sample_rate = self.export_rate();
        let (tx, result) = channel();
        let progress = Arc::new(AtomicU32::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (pr, ca) = (progress.clone(), cancel.clone());
        std::thread::spawn(move || {
            // Some may still have been on their way.
            factory::fill(&mut p);
            let o = RenderOptions { sample_rate, range, stems, helpers: 2, tail: LONGEST_TAIL };
            let r = render(&p, &o, |x| {
                pr.store(x.to_bits(), Ordering::Relaxed);
                !ca.load(Ordering::Relaxed)
            });
            let done = if ca.load(Ordering::Relaxed) {
                Err("cancelled".into())
            } else {
                let over = 20.0 * r.peak().max(1.0).log10();
                write_files(&p, r, &to).map(|_| (to, over))
            };
            let _ = tx.send(done);
        });
        self.jobs.push(Job::Export { result, progress, cancel });
    }

    /// Progress of a running export.
    pub fn exporting(&self) -> Option<f32> {
        self.jobs.iter().find_map(|j| match j {
            Job::Export { progress, .. } => Some(f32::from_bits(progress.load(Ordering::Relaxed))),
            _ => None,
        })
    }

    pub fn cancel_export(&mut self) {
        for j in &self.jobs {
            if let Job::Export { cancel, .. } = j {
                cancel.store(true, Ordering::Relaxed);
            }
        }
    }
}

fn write_files(p: &Project, r: Rendered, to: &Path) -> Result<(), String> {
    r.save_wav(to)?;
    if r.stems.is_empty() { Ok(()) } else { write_stems(p, r, &to.with_extension("stems")) }
}

/// One WAV per track.
pub fn write_stems(p: &Project, r: Rendered, dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let sample_rate = r.sample_rate;
    for (i, (id, left, right)) in r.stems.into_iter().enumerate() {
        let mut name = p.track(id).map_or(String::new(), |t| t.name.replace(['/', ':'], "-"));
        name.truncate(name.floor_char_boundary(100));
        let one = Rendered { sample_rate, left, right, stems: Vec::new(), errors: Vec::new(), took: 0.0 };
        one.save_wav(&dir.join(format!("{:02} {name}.wav", i + 1)))?;
    }
    Ok(())
}

/// The track a recording goes to: if it was removed meanwhile, a new one.
fn track_for(p: &mut Project, track: u64, kind: TrackKind, hue: f32) -> u64 {
    if p.track(track).is_some_and(|t| t.kind == kind) { track } else { p.add_track("Recorded", kind, hue) }
}

/// What a project folder is called. Points in its name are part of it.
pub fn title_of(dir: &Path) -> String {
    let own = dir.extension().is_some_and(|e| e == file::EXTENSION);
    let name = if own { dir.file_stem() } else { dir.file_name() };
    name.map_or(String::new(), |s| s.to_string_lossy().to_string())
}

/// What a device calls itself with its settings.
fn device_title(d: &Device) -> String {
    d.preset.as_ref().map_or(d.name.clone(), |n| proper_name(n))
}

/// Nobody has given this track a name of its own: "Track 3", or what its
/// instrument is called.
fn has_plain_name(t: &Track) -> bool {
    let number = t.name.strip_prefix("Track ").is_some_and(|n| n.parse::<u32>().is_ok());
    number || t.instrument.as_ref().is_some_and(|d| t.name == device_title(d) || t.name == d.name)
}

/// Change the instrument of a track. If nobody named the track, it is called
/// like its sound, and so are the clips that had its old name.
pub fn name_after_sound<R>(p: &mut Project, track: u64, change: impl FnOnce(&mut Project) -> R) -> R {
    let plain = p.track(track).is_some_and(|t| has_plain_name(t));
    let r = change(p);
    if let Some(t) = p.track_mut(track).filter(|_| plain)
        && let Some(new) = t.instrument.as_ref().map(device_title)
    {
        let old = std::mem::replace(&mut t.name, new.clone());
        for c in t.clips.iter_mut().filter(|c| c.name == old) {
            Arc::make_mut(c).name = new.clone();
        }
    }
    r
}

/// A stable gesture key from anything hashable.
pub fn id_of(x: &impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}

#[cfg(test)]
#[path = "torture.rs"]
pub(crate) mod torture;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gestures_are_one_undo_step() {
        let mut d = Desk::offline();
        let t = d.edit("Add track", |p| p.add_track("a", TrackKind::Audio, 0.0));
        for i in 0..10 {
            d.drag("Move fader", 7, |p| p.track_mut(t).unwrap().strip.gain_db = -(i as f32));
        }
        d.seal();
        d.drag("Move fader", 7, |p| p.track_mut(t).unwrap().strip.gain_db = -20.0);
        assert_eq!(d.can_undo(), Some("Move fader"));
        d.undo();
        assert_eq!(d.p.track(t).unwrap().strip.gain_db, -9.0);
        d.undo();
        assert_eq!(d.p.track(t).unwrap().strip.gain_db, 0.0);
        d.undo();
        assert!(d.p.tracks.is_empty());
        d.redo();
        d.redo();
        assert_eq!(d.p.track(t).unwrap().strip.gain_db, -9.0);
        assert!(d.is_dirty());
    }

    /// A folder of its own for a test.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("innards-desk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// The desk of a program that starts after the last one died. Its lock
    /// goes with its threads, which takes a moment here.
    fn restart(library: &Path) -> Desk {
        for _ in 0..200 {
            let d = Desk::offline_at(Library::at(library));
            if !d.leftovers.is_empty() {
                return d;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("nothing was kept");
    }

    #[test]
    fn work_survives_a_crash() {
        let dir = folder("crash");
        for saved in [None, Some(dir.join("songs/Mine.innards"))] {
            let mut d = Desk::offline_at(Library::at(&dir));
            d.open(crate::fixture::song(), None);
            if let Some(at) = &saved {
                d.save(at);
                assert!(!d.is_dirty());
            }
            let sound = Sample::mono("x", 48_000.0, vec![0.25; 480]);
            d.edit("Record audio", |p| p.samples.insert("take 1", take::named(sound, "take 1")));
            let t = d.sel.track.or(d.p.tracks.first().map(|t| t.id)).unwrap();
            d.edit("Clip", |p| {
                let s = p.samples.get("take 1").cloned().unwrap();
                crate::views::arrange::add_sample(p, Some(t), 0, "take 1", &s, 0.0)
            });
            d.autosave_now();
            // Work goes on; the newest copy counts.
            d.rename("Later");
            d.autosave_now();
            d.recovery.finish();
            // While it runs, its copy is nobody else's business.
            assert!(Desk::offline_at(Library::at(&dir)).leftovers.is_empty());
            let was = file::to_text(&d.p).unwrap();
            drop(d);

            let mut d = restart(&dir);
            let l = d.leftovers.pop().unwrap();
            assert_eq!(l.origin, saved);
            d.recover(l);
            d.finish_jobs();
            assert_eq!(file::to_text(&d.p).unwrap(), was);
            assert_eq!(d.p.samples.get("take 1").unwrap().left()[7], 0.25);
            assert!(d.is_dirty() && d.path == saved && d.p.missing.is_empty(), "{:?}", d.p.missing);
            // It's still safe if the program dies again right now ...
            drop(d);
            let mut d = restart(&dir);
            assert_eq!(d.leftovers.len(), 1);
            let l = d.leftovers.pop().unwrap();
            d.recover(l);
            d.finish_jobs();
            // ... and gone when it's over.
            d.farewell();
            drop(d);
            assert!(Desk::offline_at(Library::at(&dir)).leftovers.is_empty());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn no_copy_is_no_secret() {
        let dir = folder("full");
        std::fs::create_dir_all(&dir).unwrap();
        // A file where the folder should be.
        std::fs::write(dir.join("recovery"), "").unwrap();
        let mut d = Desk::offline_at(Library::at(&dir));
        d.rename("x");
        for _ in 0..2 {
            d.autosave_now();
            d.recovery.finish();
            d.tick(0.01);
        }
        assert_eq!(d.notices.iter().filter(|n| n.bad).count(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn recording_starts_where_the_music_is() {
        let mut d = Desk::offline();
        d.open(crate::fixture::song(), None);
        let t = d.p.tracks[0].id;
        d.edit("Clear", |p| {
            p.loop_on = false;
            p.track_mut(t).map(|t| t.clips.clear())
        });
        d.select_track(t);
        d.toggle_play();
        d.run(5.0);
        d.tick(0.01);
        // Second bar or later at 112 bpm, while the cursor is at the start.
        d.record();
        let keys = d.studio.live_sender();
        d.run(0.5);
        let at = d.studio.position() as Tick;
        keys.send(Event::on(60, 0.8));
        d.run(0.5);
        keys.send(Event::off(60));
        d.run(0.1);
        d.stop_recording();
        let c = d.p.track(t).unwrap().clips[0].clone();
        assert!(c.start > 0 && c.start % d.p.bar() == 0, "{}", c.start);
        let n = c.notes().unwrap()[0].clone();
        assert!((c.start + n.start - at).abs() < PPQ / 8, "{} for {at}", c.start + n.start);
    }

    #[test]
    fn a_take_over_a_clip_keeps_its_notes() {
        let mut d = Desk::offline();
        d.open(crate::fixture::song(), None);
        let t = d.p.tracks[0].id;
        d.edit("Loop", |p| p.loop_on = false);
        let bars = 0..d.p.bar();
        let count = |d: &Desk| {
            let c = &d.p.track(t).unwrap().clips;
            c.iter().flat_map(|c| c.sounding()).filter(|n| bars.contains(&n.0)).count()
        };
        let before = count(&d);
        d.select_track(t);
        d.record();
        d.run(0.3);
        d.studio.live_sender().send(Event::on(90, 0.8));
        d.run(0.3);
        d.stop_recording();
        assert_eq!(count(&d), before + 1);
        let mut c: Vec<_> = d.p.track(t).unwrap().clips.iter().map(|c| (c.start, c.end())).collect();
        c.sort();
        assert!(c.windows(2).all(|w| w[0].1 <= w[1].0), "{c:?}");
    }

    #[test]
    fn a_take_outlives_its_track() {
        let mut d = Desk::offline();
        d.open(crate::fixture::song(), None);
        let t = d.p.tracks[0].id;
        d.select_track(t);
        d.record();
        d.studio.live_sender().send(Event::on(60, 0.8));
        d.run(0.5);
        d.tick(0.01);
        d.edit("Delete track", |p| p.remove_track(t));
        d.stop_recording();
        let last = d.p.tracks.last().unwrap();
        assert_eq!((last.name.as_str(), last.clips.len()), ("Recorded", 1));
    }

    #[test]
    fn opening_waits_for_nobody_to_have_worked_meanwhile() {
        let mut d = Desk::offline();
        d.new_song();
        d.open_later("Slow".into(), None, false, || Ok(crate::fixture::song()));
        d.rename("Edited");
        d.finish_jobs();
        assert_eq!(d.p.name, "Edited");
        assert!(d.notices.iter().any(|n| n.bad));
    }

    #[test]
    fn a_song_that_lost_a_sound_says_so() {
        let dir = folder("lost");
        let at = dir.join("Lost v1.2");
        let mut d = Desk::offline_at(Library::at(&dir));
        d.open(crate::fixture::song(), None);
        d.save(&at);
        std::fs::remove_dir_all(at.join("samples")).unwrap();
        d.open_file(&at);
        assert_eq!(d.opening(), Some("Lost v1.2"));
        d.finish_jobs();
        assert!(d.notices.iter().any(|n| n.bad && n.text.contains("hats")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn without_an_output_everything_but_the_sound_works() {
        let mut d = Desk::offline();
        let (s, a) = Studio::new(48_000.0, 0);
        (d.studio, d.sound) = (s, Sound::Mute(a));
        d.open(crate::fixture::song(), None);
        let dev = d.p.tracks[0].instrument.as_ref().unwrap().id;
        for i in 0..40 {
            d.edit("Rewire", |p| {
                p.device_mut(dev).map(|d| d.patch = Arc::new(Patch { name: format!("v{i}"), ..(*d.patch).clone() }))
            });
            d.searched = 0.0;
            d.tick(0.01);
        }
        assert_eq!(d.studio.error(dev), None);
        assert!(!d.studio.behind());
    }

    #[test]
    fn auditions_always_end() {
        let mut d = Desk::offline();
        d.strike(7, Event::on(60, 0.8), 0.1);
        d.strike(7, Event::on(60, 0.8), 0.1);
        d.strike(7, Event::on(64, 0.8), 0.1);
        d.tick(0.06);
        d.sustain(7, 64, 0.1);
        assert_eq!(d.auditions(7).count(), 2);
        d.tick(0.06);
        assert_eq!(d.auditions(7).collect::<Vec<_>>(), [64]);
        d.tick(0.06);
        assert_eq!(d.auditions(7).count(), 0);
    }

    #[test]
    fn undo_surfaces_from_places_that_vanish() {
        let mut d = Desk::offline();
        d.new_song();
        let t = d.edit("Add track", |p| p.add_track("a", TrackKind::Instrument, 0.0));
        let c = d.edit("Add clip", |p| p.add_notes(t, 0, 960, "c", vec![]));
        d.dive(Place::Clip(c));
        assert_eq!(d.depth().len(), 3);
        d.undo();
        assert_eq!(d.place(), &Place::Song);
    }
}
