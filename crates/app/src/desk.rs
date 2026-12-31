//! Everything behind the interface: the open project with undo, the running
//! engine, selection, where in the depth we are, recording, files.
//!
//! Views read [`Desk::p`] and change it through [`Desk::edit`] (one undo
//! step) or [`Desk::drag`] (one step per gesture). Both keep the engine in
//! sync, so what you see is what plays.

mod ears;
pub mod links;
pub mod luggage;
pub mod midi_file;
mod moves;
pub mod spares;

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use innards_content::{factory, songs};
use innards_dsp::Sample;
use innards_dsp::pitch::notes::Singing;
use innards_host::fs;
use innards_host::time::Instant;
use innards_host::work::{self, Next};
use innards_engine::{Event, Fragment, NodeId, Patch, Port, Signal, listen_at, node_key, patch_at, patch_at_mut};
use innards_song::file::{Refused, Stamp};
use innards_song::pins::{MOST_PINS, Pin};
use innards_song::*;
use innards_ui::{Rect, Vec2};

use crate::audio::{self, Microphone, Midi, News, Speakers};
use crate::early;
use crate::handover;
use crate::parts::lanes::blocks::Held;
use crate::history::History;
use crate::library::Library;
use crate::midi::Access;
use crate::packs::{self, Packs};
use crate::recovery::{Leftover, Recovery};
use crate::saving::{Order, Saver};
use crate::shell::pins::{pin_to, place_of};
use crate::sung::{self, Recording, Wanted};
use crate::take::{self, Growing, Run, Take};
use crate::tape::{Heard, Spot};
use crate::versions::{self, Versions};
use crate::parts::looks::Looks;
use crate::parts::supply::Supply;
use crate::views::arrange::ops;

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
    /// Which sound a sampler plays on which key.
    Zones { device: u64, path: Vec<NodeId>, node: NodeId },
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
    /// (track, clip) with starts relative to the first, and the automation
    /// that goes along.
    Clips(Vec<(u64, Clip)>, Vec<Held>),
    /// Automation, with starts relative to the first.
    Blocks(Vec<Held>),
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
    /// The result is how many dB it is too loud, or `None` if it was cancelled.
    Export { to: PathBuf, result: Receiver<Result<Option<f32>, String>>, progress: Arc<AtomicU32>, cancel: Arc<AtomicBool> },
    /// The melody of a recording, for the song it was asked for in.
    Hear { of: Recording, wanted: Wanted, song: u64, result: Receiver<Singing> },
}

struct Opening {
    title: String,
    result: Receiver<Result<(Project, Option<Stamp>), String>>,
    path: Option<PathBuf>,
    play: bool,
    demo: bool,
    /// Unsaved work that is being brought back.
    leftover: Option<Leftover>,
    /// What to tell the user once it is there.
    said: Option<String>,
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

/// Where something out of a pack goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Room {
    /// Where it disturbs nothing: see [`Desk::seat`].
    Free,
    /// The selected track plays it from now on.
    Swap,
    /// Before this insert of this track.
    At { track: u64, at: usize },
}

/// What a new pack begins with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Giving {
    /// This device of the song.
    One(u64),
    /// The user picks.
    Several,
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

/// The user's choice of [`Desk::count_in`].
const COUNT_IN: &str = "count-in.txt";
/// Seconds until somebody is told what a recording waits for, and until it
/// is better not to begin by itself any more.
const TELL: u64 = 1;
const PATIENCE: u64 = 30;
/// Seconds between two copies of unsaved work.
const AUTOSAVE: u64 = 15;
/// Seconds that an exported song may go on after its end.
const LONGEST_TAIL: f32 = 30.0;

/// The first of some names, and how many more there are.
fn first_of<'a>(mut names: impl Iterator<Item = &'a str>) -> Option<String> {
    let first = names.next()?;
    Some(match names.count() {
        0 => format!("“{first}”"),
        n => format!("“{first}” and {n} more"),
    })
}
/// Seconds between two looks for an output if there is none.
const LOOK_AGAIN: f32 = 3.0;

pub struct Desk {
    pub p: Project,
    /// Counts opened projects, for views that start afresh with each.
    pub songs: u64,
    /// The open song is one of the demos, as they come.
    demo: bool,
    history: History,
    saved: u64,
    pub path: Option<PathBuf>,
    /// The project file there as it was when this program read or wrote it.
    stamp: Option<Stamp>,
    saver: Saver,
    /// A save that came to nothing, for the shell to deal with.
    refused: Option<Refused>,

    pub library: Library,
    pub packs: Packs,
    /// Pack files that somebody wants to look into.
    pub arrived: VecDeque<PathBuf>,
    /// The user wants to choose one.
    pub wants_pack: bool,
    /// What should go into a pack.
    pub giving: Option<Giving>,
    /// Sounds of saved devices that may have found a place in the song.
    guests: Vec<String>,
    /// Effects that an instrument out of a pack brought with it, by its id.
    brought: HashMap<u64, Vec<u64>>,
    pub studio: Studio,
    /// What views look at inside devices.
    pub looks: Looks,
    /// Makes the factory sounds the project mentions.
    pub supply: Supply,
    sound: Sound,
    midi: Option<Midi>,
    /// Knobs that controllers move.
    links: links::Links,

    pub sel: Selection,
    pub dock: Dock,
    pub grid: Grid,
    pub clipboard: Clipboard,
    pub luggage: luggage::Luggage,
    pub follow: bool,
    /// Where tools for all views are: a press there leaves the keys with the
    /// view that has them.
    pub aside: Option<Rect>,
    /// The dock has the whole stage, and so all the keys: on phones.
    pub dock_alone: bool,
    pub metronome: bool,
    /// Bars of metronome before a recording starts, 0 to 2.
    count_in: u8,
    /// Where play starts and stop returns to.
    pub cursor: Tick,
    depth: Vec<Place>,
    /// Counts dives and surfacings, for the transition.
    pub moves: u64,
    /// Where on the window the next dive starts (see `parts::dive`).
    pub dive_from: Option<Rect>,
    /// The wish to choose another sound for a sampler; the shell shows the
    /// list.
    pub pick: Option<crate::parts::pick::Wish>,
    /// The wish to load a sound file for a place in a sampler.
    pub wants_file: Option<crate::parts::zones::Seat>,
    /// What is to be turned into audio.
    pub wants_audio: Vec<crate::parts::bounce::Order>,
    /// Automation of a track to bring into view in the arrangement: this
    /// control's, or all of it.
    pub show_lane: Option<(u64, Option<Target>)>,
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
    /// One that begins as soon as its microphone is there.
    coming: Option<Coming>,
    /// Who is heard through a track.
    ears: ears::OwnEars,
    /// Controls in somebody's hand, and what a recording makes of that.
    moves_held: moves::Moves,
    pub notices: Vec<Notice>,
    pub wishes: Vec<Wish>,
    jobs: Vec<Job>,
    /// When unsaved work was last copied, and which revision.
    autosaved: (Instant, u64),
    recovery: Recovery,
    /// Unsaved work of an earlier run, to be offered to the user.
    pub leftovers: Vec<Leftover>,
    /// What this version brought.
    pub news: crate::news::News,
    pub updates: crate::updates::Updates,
    #[cfg(not(target_family = "wasm"))]
    pub plugin: crate::plugin::Plugin,
    /// Does a double-click on a song open this innards? Only Windows has to be
    /// told, so elsewhere nobody asks. See `endings.rs`.
    pub opens_files: Option<bool>,
    /// There is no song around the one instrument in here, but another program.
    pub spares: Option<spares::Spares>,
    /// Goes last.
    scratch: Option<Scratch>,
    /// Seconds since looking for an output in vain.
    searched: f32,
    versions: Versions,
}

/// Somebody wants to record, but a browser has to let them first.
struct Coming {
    track: u64,
    mic: Microphone,
    since: Instant,
    told: bool,
}

/// A note played by the interface, with the seconds it still has.
struct Audition {
    track: u64,
    key: u8,
    left: f32,
}

/// A folder that is only needed as long as this is kept.
struct Scratch(std::path::PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Desk {
    /// With sound card and MIDI, or silent if there is none.
    pub fn live() -> Self {
        let (studio, sound, notice) = match Speakers::open() {
            Ok((s, out)) => (s, Sound::Live(out), None),
            Err(e) => {
                let (s, a) = Studio::new(48_000.0, 0);
                (s, Sound::Mute(a), Some(format!("No sound: {}", audio::plain(&e))))
            }
        };
        let mut d = Self::with(studio, sound, Library::user());
        d.midi = Some(Midi::open(d.studio.live_sender(), d.links.hub.clone()));
        d.notices.extend(notice.map(|text| Notice { text, bad: true }));
        d.leftovers = d.recovery.leftovers();
        d.count_in = d.library.read(COUNT_IN).trim().parse().map_or(1, |n: u8| n.min(2));
        d
    }

    /// For tests and screenshots: silent, driven by [`Self::run`].
    pub fn offline() -> Self {
        // Nobody else's: work that one leaves unsaved is offered to the next.
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("innards-offline-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut d = Self::offline_at(Library::at(&dir));
        d.scratch = Some(Scratch(dir));
        d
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
            packs: Packs::default(),
            arrived: VecDeque::new(),
            wants_pack: false,
            giving: None,
            guests: Vec::new(),
            brought: HashMap::new(),
            leftovers: Vec::new(),
            news: crate::news::News::look(&library),
            updates: Default::default(),
            #[cfg(not(target_family = "wasm"))]
            plugin: Default::default(),
            opens_files: None,
            spares: None,
            scratch: None,
            searched: 0.0,
            p: Project::default(),
            songs: 0,
            demo: false,
            history: History::default(),
            saved: 0,
            path: None,
            stamp: None,
            saver: Saver::default(),
            refused: None,
            library,
            studio,
            looks: Looks::default(),
            supply: Supply::default(),
            sound,
            midi: None,
            links: links::Links::default(),
            sel: Selection::default(),
            dock: Dock::default(),
            grid: Grid { step: PPQ / 4, on: true },
            clipboard: Clipboard::default(),
            luggage: Default::default(),
            follow: true,
            aside: None,
            dock_alone: false,
            metronome: false,
            count_in: 0,
            cursor: 0,
            depth: vec![Place::Home],
            moves: 0,
            dive_from: None,
            pick: None,
            wants_file: None,
            wants_audio: Vec::new(),
            show_lane: None,
            levels: HashMap::new(),
            listen: None,
            heard: Vec::new(),
            held: [0.0; 128],
            auditions: Vec::new(),
            now: 0.0,
            recording: None,
            coming: None,
            ears: Default::default(),
            moves_held: moves::Moves::default(),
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
    /// Whether keyboards can be used.
    pub fn midi_access(&self) -> Access {
        self.midi.as_ref().map_or(Access::On, Midi::access)
    }

    /// Ask the browser for keyboards, or do without.
    #[cfg(target_family = "wasm")]
    pub fn use_midi(&mut self, on: bool) {
        if let Some(m) = &mut self.midi {
            m.want(on, &self.library);
        }
    }

    /// For the page, which knows what is plugged in.
    #[cfg(target_family = "wasm")]
    pub fn midi(&mut self) -> Option<&mut Midi> {
        self.midi.as_mut()
    }

    pub fn midi_names(&self) -> &[String] {
        self.midi.as_ref().map_or(&[], |m| &m.names)
    }

    /// Call once per frame with the seconds since the last one.
    pub fn tick(&mut self, dt: f32) {
        self.studio.collect();
        #[cfg(not(target_family = "wasm"))]
        self.follow_plugin();
        for id in self.studio.crashed() {
            let name = self.p.device(id).map_or(String::new(), |d| d.1.name.clone());
            self.complain(format!("{name} ran into a bug and is switched off until it is changed"));
        }
        for n in std::mem::take(&mut self.guests) {
            self.settle_guest(&n);
        }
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
        self.follow_coming();
        self.follow_recording();
        self.follow_controllers(dt);
        self.follow_moves(dt);
        self.follow_microphone();
        self.follow_ears(dt);
        self.follow_output(dt);
        self.follow_midi();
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

    /// Up to where [`Self::probe`] reads, counted in samples; nothing before
    /// it records.
    pub fn probe_end(&mut self, device: u64, signal: (u64, usize)) -> Option<u32> {
        self.looks.probe_end(&self.studio, device, signal)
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
        let moves = self.playing() && self.counting().is_none();
        self.now = if moves && off.abs() < PPQ as f64 / 5.0 { ahead + off * 0.15 } else { real };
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
        self.studio.strike(track, note);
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
            self.studio.strike(track, Event::off(key));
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
                    if self.is_taping() {
                        // From here on the song could be anywhere against it,
                        // and out of speakers it would be on the recording.
                        self.stop_recording();
                        self.notice(format!("{text}. The recording has ended there; it is on the track"));
                    } else {
                        self.notice(text);
                    }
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

    /// Say what was plugged in or out.
    fn follow_midi(&mut self) {
        for n in self.midi.as_mut().map_or(Vec::new(), Midi::news) {
            for name in n.came {
                self.notice(format!("Connected {name}"));
            }
            for name in n.gone {
                self.notice(format!("{name} was unplugged"));
            }
        }
    }

    /// Reconnect to the (new) default output.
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
            }
            Err(e) => {
                self.change_studio(mute);
                if !was_mute {
                    self.complain(format!("No sound: {}", audio::plain(&e)));
                }
            }
        }
    }

    /// Go on with another engine where the old one was.
    fn change_studio(&mut self, new: Studio) {
        // A recording ends here, and what it has is kept. The old engine may
        // be past being told to stop.
        let was_recording = self.is_recording();
        self.stop_recording();
        let (playing, at) = (!was_recording && self.playing(), self.studio.position());
        self.studio = new;
        if let Some(m) = &self.midi {
            m.aim(self.studio.live_sender());
        }
        self.auditions.clear();
        self.held = [0.0; 128];
        self.sync();
        self.studio.metronome(self.metronome);
        if let Some(t) = self.sel.track {
            self.studio.focus(t);
        }
        self.aim_live();
        self.hear_again();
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
        let p = self.with_listening();
        let p = self.moves_held.in_hand(p.as_ref().unwrap_or(&self.p)).or(p);
        self.studio.sync(p.as_ref().unwrap_or(&self.p));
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
        self.change(f)
    }

    fn change<R>(&mut self, f: impl FnOnce(&mut Project) -> R) -> R {
        let before = self.p.clone();
        let r = f(&mut self.p);
        self.p.tidy_groups();
        ops::keep_ends(&before, &before, &mut self.p);
        self.sync();
        r
    }

    /// Change how tracks are shown, such as folded lanes. That is no edit:
    /// there is nothing to save or to undo, and undoing something else leaves
    /// it as it is.
    pub fn look(&mut self, tracks: &[u64], f: impl Fn(&mut Track)) {
        self.history.look(&mut self.p, tracks, &f);
    }

    /// The same for groups of tracks: whether they are folded.
    pub fn fold_group(&mut self, group: u64, on: bool) {
        self.history.look_group(&mut self.p, group, &|g| g.folded = on);
    }

    /// Change something more as part of the undo step just made.
    pub fn extend<R>(&mut self, f: impl FnOnce(&mut Project) -> R) -> R {
        self.change(f)
    }

    /// Change the project as part of a gesture: calls with the same `key`
    /// form one undo step until [`Self::seal`] (on release).
    pub fn drag<R>(&mut self, name: &str, key: u64, f: impl FnOnce(&mut Project) -> R) -> R {
        let r = self.by_hand(name, key, f);
        self.sync();
        r
    }

    pub fn seal(&mut self) {
        self.history.seal();
        self.open_hand();
    }

    /// Throw away the gesture in progress (Esc while dragging).
    pub fn abort(&mut self) {
        if self.drop_moves() {
            // What was recorded before stays.
            self.sync();
        } else {
            self.undo();
        }
    }

    pub fn undo(&mut self) {
        self.forget_hands();
        if self.history.undo(&mut self.p).is_some() {
            self.after_time_travel();
        }
    }
    pub fn redo(&mut self) {
        self.forget_hands();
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

    /// Somebody else has turned knobs of a device, or put another one in its
    /// place, and only tells us. That is no step to undo. Steps before it are
    /// kept unless `afresh`: then they are about something that is gone.
    pub fn follow(&mut self, device: u64, afresh: bool, f: impl Fn(&mut Device)) {
        let Some(track) = self.p.device(device).map(|d| d.0.id) else { return };
        if afresh {
            self.forget_hands();
            self.history.clear();
        }
        self.history.look(&mut self.p, &[track], &|t: &mut Track| {
            if let Some(d) = t.instrument.iter_mut().chain(&mut t.inserts).find(|d| d.id == device) {
                f(d);
            }
        });
        if afresh { self.after_time_travel() } else { self.sync() }
    }

    /// The wiring of a device as it is heard: see [`Self::listen_to`].
    pub fn heard_wiring(&self, device: u64) -> Option<Arc<Patch>> {
        self.listen.as_ref().filter(|l| l.device == device)?;
        Some(self.with_listening()?.device(device)?.1.patch.clone())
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

    /// The track that live playing goes to: the selected one, but notes that
    /// are being recorded stay on theirs.
    pub fn played(&self) -> Option<u64> {
        let taken = self.recording.as_ref().filter(|t| t.mic.is_none()).map(|t| t.track);
        taken.or(self.sel.track).filter(|t| self.p.track(*t).is_some_and(|t| t.instrument.is_some()))
    }

    fn aim_live(&mut self) {
        self.studio.set_live_target(self.played().unwrap_or(0));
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

    /// The pointer is on tools that belong to no view.
    pub fn is_aside(&self, at: Option<Vec2>) -> bool {
        at.zip(self.aside).is_some_and(|(p, r)| r.contains(p))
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

    /// Go to a place from wherever one is. The places it is in are on the way,
    /// so that one can go up from it as if one had come through them.
    pub fn go_straight(&mut self, to: &Place) {
        if let Some(i) = self.depth.iter().position(|p| p == to) {
            return self.surface_to(i);
        }
        let mut way = Vec::new();
        let mut wirings = |device: u64, path: &[NodeId]| {
            way.extend((0..=path.len()).map(|n| Place::Patch { device, path: path[..n].to_vec() }));
        };
        match to {
            Place::Patch { device, path } => wirings(*device, path),
            // The keys of a sampler are opened from outside its wiring, too.
            Place::Circuit { device, path, .. } | Place::Zones { device, path, .. } => {
                wirings(*device, path);
                way.push(to.clone());
            }
            _ => way.push(to.clone()),
        }
        self.go(way);
    }

    /// Places that are kept at hand. Those that lead nowhere at the moment are
    /// left out: undoing may bring back what they lead to.
    pub fn pins(&self) -> impl Iterator<Item = &Pin> {
        self.p.pins.iter().filter(|p| self.exists(&place_of(p)))
    }

    pub fn is_pinned(&self, place: &Place) -> bool {
        pin_to(place).is_some_and(|p| self.p.pins.contains(&p))
    }

    /// Pin a place, or let go of it.
    pub fn toggle_pin(&mut self, place: &Place) {
        let Some(pin) = pin_to(place) else { return };
        if self.p.pins.contains(&pin) {
            self.edit("Unpin", |p| p.pins.retain(|p| *p != pin));
            return;
        }
        let dead: Vec<Pin> = self.p.pins.iter().filter(|p| !self.p.leads_somewhere(p)).cloned().collect();
        if self.p.pins.len() - dead.len() >= MOST_PINS {
            self.notices.push(Notice { text: format!("There is room for {MOST_PINS} pins."), bad: true });
            return;
        }
        self.edit("Pin", |p| {
            p.pins.retain(|p| !dead.contains(p));
            p.pins.push(pin);
        });
    }

    /// Put a pin in place `to` of those that are shown, as part of a drag.
    pub fn move_pin(&mut self, pin: &Pin, to: usize) {
        let Some(other) = self.pins().nth(to).cloned() else { return };
        let at = |p: &Pin| self.p.pins.iter().position(|q| q == p);
        let (Some(from), Some(to)) = (at(pin), at(&other)) else { return };
        self.drag("Move pin", id_of(&"move pin"), |p| {
            let pin = p.pins.remove(from);
            p.pins.insert(to, pin);
        });
    }

    fn exists(&self, place: &Place) -> bool {
        match place {
            Place::Home | Place::Song | Place::Mixer => true,
            Place::Clip(c) => self.p.clip(*c).is_some(),
            Place::Track(t) => self.p.track(*t).is_some(),
            Place::Patch { device, path } => self.p.device(*device).is_some_and(|d| patch_at(&d.1.patch, path).is_some()),
            Place::Circuit { device, path, node } | Place::Zones { device, path, node } => {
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

    /// All sound off, what comes from the microphone too. What was recorded
    /// is kept.
    pub fn silence(&mut self) {
        if self.is_recording() { self.stop_recording() } else { self.stop() }
        self.hear_nobody();
        self.studio.panic();
    }

    /// Move the playhead, playing or not. A microphone hears everything in one
    /// go, so its recording ends here.
    pub fn locate(&mut self, t: Tick) {
        if self.is_taping() {
            self.stop_recording();
            self.notice("The recording has ended where the playhead was moved. It is on the track");
        }
        self.cursor = t.max(0);
        self.studio.seek(self.cursor);
        if let Some(t) = self.recording.as_mut().filter(|t| !t.begun) {
            // Counted in, but to another place.
            t.from = self.cursor;
        }
    }

    pub fn set_metronome(&mut self, on: bool) {
        self.metronome = on;
        self.studio.metronome(on || self.recording.is_some());
    }

    pub fn count_in(&self) -> u8 {
        self.count_in
    }

    /// Bars of metronome before a recording starts, up to 2.
    pub fn set_count_in(&mut self, bars: u8) {
        self.count_in = bars.min(2);
        self.library.write(COUNT_IN, &self.count_in.to_string());
    }

    /// Ticks until the recording starts, while it is being counted in.
    pub fn counting(&self) -> Option<f64> {
        self.studio.counting()
    }

    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// The next recording waits for its microphone.
    pub fn is_about_to_record(&self) -> bool {
        self.coming.is_some()
    }

    /// A microphone is being recorded, and the count-in is over.
    pub fn is_taping(&self) -> bool {
        self.recording.as_ref().is_some_and(|t| t.mic.is_some() && t.begun)
    }

    /// The track being recorded on and where the recording began.
    pub fn recording_on(&self) -> Option<(u64, Tick)> {
        self.recording.as_ref().map(|t| (t.track, t.from))
    }

    /// The notes played so far in this recording, with those still held.
    pub fn being_played(&self) -> Option<(u64, &[Note])> {
        self.recording.as_ref().filter(|t| !t.live.is_empty()).map(|t| (t.track, &t.live[..]))
    }

    /// The track that a microphone is recorded on, and its sound so far.
    /// Not to be held for longer than it takes to draw it.
    pub fn being_sung(&self) -> Option<(u64, Growing<'_>)> {
        let t = self.recording.as_ref()?;
        Some((t.track, Growing::new(t)?))
    }

    /// Record notes into the selected instrument track, or the microphone
    /// into the selected audio track: from the cursor on, or from here if
    /// the song is playing.
    pub fn record(&mut self) {
        if self.recording.is_some() {
            return self.stop_recording();
        }
        if self.coming.take().is_some() {
            return self.notice("Not recording");
        }
        let Some(t) = self.sel.track.and_then(|t| self.p.track(t)).cloned() else {
            return self.complain("Select a track to record on");
        };
        let mic = match t.kind {
            TrackKind::Instrument => None,
            TrackKind::Bus => return self.complain("Buses can't record; select an instrument or audio track"),
            TrackKind::Audio if self.is_offline() => return self.complain("Can't record: no microphone"),
            TrackKind::Audio => match Microphone::open() {
                Ok(m) if m.is_ready() => Some(m),
                Ok(mic) => {
                    self.coming = Some(Coming { track: t.id, mic, since: Instant::now(), told: false });
                    return;
                }
                Err(e) => return self.complain(format!("Can't record: {}", audio::plain(&e))),
            },
        };
        self.record_on(t.id, mic);
    }

    fn follow_coming(&mut self) {
        let Some(c) = &mut self.coming else { return };
        let (track, waited) = (c.track, c.since.elapsed().as_secs());
        if let Some(why) = c.mic.trouble() {
            self.coming = None;
            self.complain(format!("Can't record: {why}"));
        } else if c.mic.is_ready() {
            // What it is like is only known now, so another one is opened
            // before this one goes.
            let mic = Microphone::open();
            self.coming = None;
            if waited > PATIENCE {
                self.notice("The microphone is ready: press record");
            } else if let Ok(mic) = mic
                && self.p.track(track).is_some_and(|t| t.kind == TrackKind::Audio)
            {
                self.record_on(track, Some(mic));
            }
        } else if waited >= TELL && !c.told {
            c.told = true;
            self.notice("Allow the microphone where the browser asks, and the recording begins");
        }
    }

    fn record_on(&mut self, track: u64, mic: Option<Microphone>) {
        let running = self.playing();
        let from = if running { self.studio.position() as Tick } else { self.cursor };
        let heard_from = if running { self.studio.heard_from() } else { None };
        // Whoever plays along already has the beat.
        let lead = if running { 0 } else { self.count_in as Tick * self.p.bar() };
        let count = lead as f64 / PPQ as f64 * 60.0 / self.p.tempo_map().bpm_at(from as f64);
        if let Some(m) = &mic {
            // From here on it survives a crash, together with its song.
            self.autosaved = (Instant::now(), self.history.revision);
            self.recovery.keep(&self.p, self.path.as_deref(), self.stamp, true);
            m.tape.keep(self.recovery.safe());
        }
        self.begin_moves();
        let run = Run::new(&self.p);
        self.recording = Some(Take { from, notes: Vec::new(), live: Vec::new(), mic, track, heard_from, count, begun: lead == 0, run, warned: false });
        self.studio.recorded();
        self.studio.record(true);
        self.studio.metronome(true);
        if !running {
            self.studio.seek(from);
            self.studio.play_after(lead);
        }
    }

    fn follow_recording(&mut self) {
        if let Err(why) = self.take_in() {
            self.stop_recording();
            self.complain(format!("{why}, so the recording has ended. What it had is on the track"));
        }
    }

    /// Take in what the recording heard so far. Says why if it can't go on.
    fn take_in(&mut self) -> Result<(), &'static str> {
        // In this order: a new round may begin in between.
        let (heard_from, place) = (self.studio.heard_from(), self.studio.position());
        let playing = self.playing() && self.studio.counting().is_none();
        let (now, looped) = (self.now() as Tick, take::loop_of(&self.p));
        let Some(t) = &mut self.recording else { return Ok(()) };
        t.begun |= playing;
        t.notes.extend(self.studio.recorded().into_iter().filter(|r| r.track == t.track));
        let heard_from = heard_from.filter(|_| playing);
        t.heard_from = t.heard_from.or(heard_from);
        let on = t.follow(&self.p, place, heard_from);
        if !t.notes.is_empty() {
            t.live = take::notes(&t.notes, now, looped);
        }
        let spot = t.spot();
        if let Some(m) = &mut t.mic {
            m.tape.belongs(spot);
        }
        on
    }

    /// End a recording whose microphone was unplugged, or whose tape is full,
    /// and keep what it has.
    fn follow_microphone(&mut self) {
        // It goes on: some are quiet, and it may be allowed any moment.
        if let Some(t) = self.recording.as_mut().filter(|t| !t.warned)
            && t.mic.as_ref().is_some_and(|m| m.tape.is_silent_for(ears::PATIENCE))
        {
            t.warned = true;
            self.complain(format!("Nothing comes from the microphone. {}", ears::ALLOWED));
        }
        if self.recording.as_ref().and_then(|t| t.mic.as_ref()).is_some_and(|m| m.tape.is_full()) {
            self.stop_recording();
            let why = if innards_host::WEB { "a browser has no room for longer ones" } else { "no file can be longer" };
            self.complain(format!("The recording has ended, since {why}. All of it is on the track"));
        }
        if self.recording.as_ref().and_then(|t| t.mic.as_ref()).is_some_and(Microphone::is_gone) {
            self.stop_recording();
            self.complain("The microphone is gone. What it recorded until then is on the track");
        }
    }

    pub fn stop_recording(&mut self) {
        self.coming = None;
        let end = self.studio.position() as Tick;
        // It ends anyway.
        let _ = self.take_in();
        self.hands_off();
        let Some(take) = self.recording.take() else { return };
        self.aim_live();
        self.studio.record(false);
        self.studio.metronome(self.metronome);
        self.stop();
        let (moves, step) = self.end_moves();
        if let Some((last, others)) = moves.split_last() {
            let names = if others.is_empty() { last.clone() } else { format!("{} and {last}", others.join(", ")) };
            self.notice(format!("Recorded how you moved {names}"));
        }
        let spot = take.spot();
        match take.mic {
            // Stopped while it was counted in: nothing was meant to be kept.
            _ if !take.begun && take.mic.is_none() => {}
            Some(m) => {
                let heard = m.finish();
                if take.begun {
                    self.keep_sound(heard, &spot, &TempoMap::new(&take.run.tempo));
                }
                self.settle_copy();
            }
            None => {
                let notes = take::notes(&take.notes, end, take::loop_of(&self.p));
                if notes.is_empty() && !moves.is_empty() {
                    return;
                }
                self.keep_notes(take.track, notes, take.from, step);
            }
        }
    }

    /// A take has ended, or the song was saved: go on with a new copy of
    /// what isn't on the disk yet, or without any.
    fn settle_copy(&mut self) {
        let taping = self.recording.as_ref().is_some_and(|t| t.mic.is_some());
        if self.is_dirty() || taping { self.autosave_now() } else { self.recovery.clear() }
    }

    /// `on`: in the undo step just made, which has the moves of the take.
    fn keep_notes(&mut self, track: u64, notes: Vec<Note>, from: Tick, on: bool) {
        if notes.is_empty() {
            return self.notice("No notes were played. For your voice, select an audio track first");
        }
        let (start, len, mut notes) = take::whole_bars(notes, from, self.p.bar());
        let hue = self.next_hue();
        let key = id_of(&("record notes", self.history.top()));
        if on {
            self.history.go_on("Record notes and moves", key);
        }
        let (track, id) = self.drag("Record notes", key, |p| {
            let track = take::track_for(p, track, TrackKind::Instrument, hue);
            // An empty clip was made to be filled: the take becomes that clip.
            let blank = p.track(track).and_then(|t| take::blank(t, start, start + len));
            let (begin, end) = blank.as_ref().map_or((start, start + len), |c| (c.start.min(start), c.end().max(start + len)));
            notes.iter_mut().for_each(|n| n.start += start - begin);
            let (start, len) = (begin, end - begin);
            let old = p.track(track).map_or(Vec::new(), |t| take::notes_between(t, start, start + len));
            let (id, name) = blank.map_or_else(|| (p.fresh_id(), "Take".into()), |c| (c.id, c.name.clone()));
            let mut all = [old, notes].concat();
            all.sort_by_key(|n| (n.start, n.key));
            let all = Content::Notes(Arc::new(all));
            let clip = Clip { id, start, len, name, content: all, ..Default::default() };
            crate::views::arrange::put(p, track, clip, &BTreeSet::new());
            (track, id)
        });
        self.seal();
        self.select_track(track);
        self.sel.clips = [id].into();
    }

    fn keep_sound(&mut self, h: Heard, spot: &Spot, tempo: &TempoMap) {
        if h.is_nothing() {
            return self.complain(format!("Nothing was recorded. {}", ears::ALLOWED));
        }
        let name = self.fresh_sample_name("take");
        let hue = self.next_hue();
        let (track, clips, rounds) = self.edit("Record audio", |p| take::lay(p, h, spot, tempo, &name, hue));
        self.select_track(track);
        self.sel.clips = clips;
        if rounds > 1 {
            self.notice(format!("{rounds} rounds recorded; the last whole one is on the track"));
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
            if let Some(whose) = p.whose.get(from).cloned() {
                p.whose.insert(name.clone(), whose);
            }
            match clip.and_then(|c| p.clip_mut(c)).map(|c| &mut c.content) {
                Some(Content::Audio(a)) => a.sample = name.clone(),
                _ => versions::repoint(p, from, &name),
            }
            more(p, &name);
            if between && versions::uses(p, from) == (0, 0) {
                p.drop_sound(from);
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

    /// Read a WAV file, with a name for it that is free in the pool and not
    /// one of `taken`. Complains if that doesn't work.
    pub fn read_sound(&mut self, file: &Path, taken: &[&str]) -> Option<(String, Arc<Sample>)> {
        let sound = Sample::import_wav(file);
        handover::done_with(file);
        let s = match sound {
            Ok(s) => s,
            Err(e) => {
                self.complain(format!("Can't read {}: {e}", shown(file)));
                return None;
            }
        };
        let stem = file.file_stem().map_or("audio".into(), |s| s.to_string_lossy().to_string());
        let free = |n: &str| self.p.samples.get(n).is_none() && !taken.contains(&n);
        let name = if free(&stem) { stem } else { (1..).map(|i| format!("{stem} {i}")).find(|n| free(n))? };
        Some((name, Arc::new(s)))
    }

    /// Read a WAV file and put it on an audio track at `at`; makes a new
    /// track if `track` isn't an audio track. Returns the clip.
    pub fn import(&mut self, file: &Path, track: Option<u64>, at: Tick) -> Option<u64> {
        let (name, s) = self.read_sound(file, &[])?;
        let hue = self.next_hue();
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
        match self.load_own(s) {
            Ok(patch) => self.put_device(&patch, None, &s.name, swap),
            Err(e) => self.complain(format!("Can't read {}: {e}", s.name)),
        }
    }

    /// A saved device to be used in the song at once, with its sounds.
    pub fn load_own(&mut self, s: &crate::library::Saved) -> Result<Arc<Patch>, String> {
        let Some(g) = packs::own(&self.library, s) else { return self.library.load_device(s) };
        let had = self.p.samples.names();
        let d = g.take_in(&mut self.p);
        self.guests.extend(self.p.samples.names().into_iter().filter(|n| !had.contains(n)));
        d.into_iter().next().map(|d| d.patch).ok_or("there is no device in it".into())
    }

    /// Put one of a pack into the song.
    pub fn put_organ(&mut self, file: &Path, i: usize, room: Room) {
        match packs::graft(&self.library, file, i) {
            Ok(g) => self.put_graft(&g, room),
            Err(e) => self.complain(format!("Can't take it out of {}: {e}", title_of(file))),
        }
    }

    /// What came with this instrument, to go with it: see [`leave`].
    pub fn brought_by(&self, instrument: u64) -> Vec<u64> {
        self.brought.get(&instrument).cloned().unwrap_or_default()
    }

    fn put_graft(&mut self, g: &packs::Graft, room: Room) {
        let effect = !g.organ.is_instrument();
        let Some(first) = g.organ.chain.first() else { return };
        let plays = |p: &Project, t: &u64| p.track(*t).is_some_and(|t| t.kind == TrackKind::Instrument);
        let track = match room {
            Room::At { track, .. } if effect || plays(&self.p, &track) => Some(track),
            Room::At { .. } => return self.complain("An instrument needs an instrument track."),
            _ if effect => self.sel.track.or(Some(MASTER)),
            Room::Swap => self.sel.track.filter(|t| plays(&self.p, t)),
            Room::Free => self.seat(&first.patch.name),
        };
        let hue = self.next_hue();
        let name = if g.organ.name.is_empty() { first.name.clone() } else { g.organ.name.clone() };
        let old = track.and_then(|t| self.p.track(t)).and_then(|t| t.instrument.as_ref()).map_or(Vec::new(), |d| self.brought_by(d.id));
        let (track, ids) = self.edit(&format!("Add {name}"), |p| {
            let mut devices = g.take_in(p);
            let ids: Vec<u64> = devices.iter().map(|d| d.id).collect();
            for d in &mut devices {
                crate::parts::dress(d, None, p.key);
            }
            let track = track.unwrap_or_else(|| p.add_track(&name, TrackKind::Instrument, hue));
            name_after_sound(p, track, |p| {
                let Some(t) = p.track_mut(track) else { return };
                let mut devices = devices.into_iter();
                let mut at = match room {
                    Room::At { at, .. } if effect => at,
                    _ if effect => t.inserts.len(),
                    _ => 0,
                };
                if !effect {
                    if let Some(old) = t.instrument.take() {
                        t.automation.retain(|l| !matches!(&l.target, Target::Param { device, .. } if *device == old.id));
                    }
                    leave(t, &old);
                    t.instrument = devices.next();
                }
                at = at.min(t.inserts.len());
                t.inserts.splice(at..at, devices);
            });
            for id in &ids {
                crate::parts::listen(p, *id);
            }
            (track, ids)
        });
        if let Some((instrument, others)) = ids.split_first().filter(|_| !effect) {
            self.brought.insert(*instrument, others.to_vec());
        }
        self.show_added(track, ids.first().copied(), effect);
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
        let brought = track.and_then(|t| self.p.track(t)).and_then(|t| t.instrument.as_ref()).map_or(Vec::new(), |d| self.brought_by(d.id));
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
                if let Some(t) = p.track_mut(track).filter(|_| !same) {
                    leave(t, &brought);
                }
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
        self.show_added(track, Some(device), effect);
    }

    fn show_added(&mut self, track: u64, device: Option<u64>, effect: bool) {
        // Show what was added, but leave whoever tries sounds for a clip alone.
        if effect || self.sel.track != Some(track) {
            self.dock = Dock::Devices;
        }
        if self.sel.track != Some(track) {
            self.sel.clips.clear();
        }
        self.select_track(track);
        self.sel.device = device;
        self.aim_live();
    }

    /// An empty device to wire by hand, opened at once: an instrument on a
    /// track of its own, or an effect at the end of the selected track.
    pub fn from_scratch(&mut self, effect: bool) {
        use innards_devices::blocks;
        let patch = if effect { blocks::empty_effect() } else { blocks::empty_instrument() };
        let free = |t: &innards_song::Track| t.kind == TrackKind::Instrument && t.instrument.is_none();
        if !effect && !self.sel.track.and_then(|t| self.p.track(t)).is_some_and(|t| free(t)) {
            self.sel.track = None;
        }
        self.put_device(&patch, None, &patch.name, false);
        if let Some(device) = self.sel.device {
            self.go([Place::Patch { device, path: vec![] }]);
        }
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

    /// A sample came into the pool to be dragged over the song, outside of
    /// any step. It stays if it found a place there, as if it had come with
    /// that step: undo takes it away again.
    pub fn settle_guest(&mut self, name: &str) {
        if self.uses_sample(name) {
            self.history.never_had(name);
        } else {
            self.p.drop_sound(name);
        }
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
        self.stop_recording();
        // The track of this number is another one there.
        self.hear_nobody();
        self.recovery.clear();
        self.studio.stop();
        self.studio.forget();
        self.levels.clear();
        self.p = p;
        pin_sounds(&mut self.p);
        self.demo = false;
        self.forget_hands();
        self.brought.clear();
        self.songs += 1;
        if let Some(dir) = &path {
            self.library.remember(dir, &self.p.name);
        }
        self.path = path;
        self.stamp = None;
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
        self.open_later(title.into(), None, false, || early::for_song(title), move || Ok((build(), None)));
    }

    /// A song has been opened or made since the program started.
    pub fn has_song(&self) -> bool {
        self.history.revision > 0
    }

    /// Build a demo song in the background, then show it.
    pub fn open_demo(&mut self, song: &'static songs::Song, play: bool) {
        let build = song.build;
        self.open_later(song.title.into(), None, play, || early::for_song(song.title), move || Ok((build(), None)));
        if let Some(Job::Open(o)) = self.jobs.last_mut() {
            o.demo = true;
        }
    }

    pub fn is_demo(&self) -> bool {
        self.demo
    }

    pub fn open_file(&mut self, dir: &Path) {
        if midi_file::is_midi(dir) {
            return self.open_midi(dir);
        }
        let d = dir.to_path_buf();
        fs::want(dir);
        let title = title_of(dir);
        let own = file::has_place(dir);
        self.open_later(title, own.then(|| d.clone()), false, || early::for_file(dir), move || {
            // First, so that whatever is written from now on is noticed.
            let stamp = Stamp::of(&d).filter(|_| own);
            Ok((file::load(&d, factory::get)?, stamp))
        });
        if let Some(Job::Open(o)) = self.jobs.last_mut().filter(|_| !own) {
            // There may be other things in it, which saving would remove.
            o.said = Some("This song came in a zip file, which stays as it is. Save the song to give it a file of its own".into());
        }
    }

    fn open_later(
        &mut self,
        title: String,
        path: Option<PathBuf>,
        play: bool,
        sounds: impl FnOnce() -> Vec<String>,
        f: impl FnOnce() -> Result<(Project, Option<Stamp>), String> + std::marker::Send + 'static,
    ) {
        let (tx, result) = channel();
        work::spawn_after(sounds, move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
            let _ = tx.send(r.unwrap_or_else(|_| Err("something went wrong while building it".into())));
        });
        self.jobs.retain(|j| !matches!(j, Job::Open(_)));
        let revision = self.history.revision;
        self.jobs.push(Job::Open(Opening { title, result, path, play, demo: false, leftover: None, said: None, revision }));
    }

    /// Bring back the unsaved work of an earlier run.
    pub fn recover(&mut self, l: Leftover) {
        let from = l.clone();
        from.want();
        let place = l.origin.clone().filter(|o| file::has_place(o));
        let stamp = from.stamp.filter(|_| place.is_some());
        self.open_later("the unsaved song".into(), place, false, || l.sounds(), move || Ok((from.load()?, stamp)));
        if let Some(Job::Open(o)) = self.jobs.last_mut() {
            o.leftover = Some(l);
        }
    }

    /// This file is the open song, and nobody else has changed it since.
    pub fn is_open(&self, file: &Path) -> bool {
        let Some(own) = &self.path else { return false };
        // The same place can be spelled in several ways.
        let real = |p: &Path| std::fs::canonicalize(p).ok();
        let same = own == file || real(own).is_some_and(|p| real(file) == Some(p));
        same && self.opening().is_none() && self.stamp.is_some() && Stamp::of(file) == self.stamp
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
        while !self.jobs.is_empty() || self.saver.is_busy() {
            self.poll_jobs();
            work::rest(Duration::from_millis(5));
        }
    }

    fn poll_jobs(&mut self) {
        self.poll_saves();
        for j in std::mem::take(&mut self.jobs) {
            match j {
                // The song that is being saved has to be safe first.
                Job::Open(o) if self.saver.is_busy() => self.jobs.push(Job::Open(o)),
                Job::Open(o) => match o.result.try_recv() {
                    Err(std::sync::mpsc::TryRecvError::Empty) => self.jobs.push(Job::Open(o)),
                    Ok(Ok((p, stamp))) => self.opened(p, stamp, o),
                    Ok(Err(e)) => self.complain(format!("Can't open {}: {e}", o.title)),
                    Err(_) => self.complain(format!("Can't open {}", o.title)),
                },
                Job::Export { to, result, progress, cancel } => match result.try_recv() {
                    Err(std::sync::mpsc::TryRecvError::Empty) => self.jobs.push(Job::Export { to, result, progress, cancel }),
                    Ok(Ok(Some(over))) => match handover::deliver(&to) {
                        Err(e) => self.complain(format!("Export failed: {e}")),
                        Ok(()) if over > 0.05 => self.complain(format!(
                            "Exported {}, but it is up to {over:.1} dB too loud and distorts there: turn the master down",
                            shown(&to)
                        )),
                        Ok(()) => self.notice(format!("Exported {}", shown(&to))),
                    },
                    Ok(Ok(None)) => self.notice("Export cancelled"),
                    Ok(Err(e)) => self.complain(format!("Export failed: {e}")),
                    Err(_) => self.complain("Export failed"),
                },
                Job::Hear { song, .. } if song != self.songs => {}
                Job::Hear { of, wanted, song, result } => match result.try_recv() {
                    Err(std::sync::mpsc::TryRecvError::Empty) => self.jobs.push(Job::Hear { of, wanted, song, result }),
                    Ok(s) => self.heard(&of, &s, wanted),
                    Err(_) => self.complain(format!("Listening to “{}” failed", of.title())),
                },
            }
        }
    }

    fn opened(&mut self, p: Project, stamp: Option<Stamp>, o: Opening) {
        // Begun while it was loading.
        self.stop_recording();
        if self.is_dirty() && self.history.revision != o.revision {
            // Edited while it was loading, so nobody was asked about that.
            return self.complain(format!("{} wasn't opened, because this song has changed meanwhile", o.title));
        }
        if innards_song::file::is_newer(&p.made_with) {
            self.notice(format!(
                "A newer innards ({}) saved this song. If you save it here, what this one doesn't know is lost: better keep a copy",
                p.made_with
            ));
        }
        self.open(p, o.path);
        self.stamp = stamp;
        self.demo = o.demo;
        if let Some(s) = o.said {
            self.notice(s);
        }
        if o.play {
            self.studio.play();
        }
        if let Some(l) = o.leftover {
            // Not saved yet: the old copy goes when there is a new one.
            self.saved = u64::MAX;
            self.autosave_now();
            // Otherwise the next look at it says why.
            if self.recovery.finish() && !l.has_more(&self.p) {
                l.throw_away();
            }
        }
        self.tell_missing();
    }

    fn tell_missing(&mut self) {
        let names = self.p.missing.iter().map(|d| d.name.as_str());
        if let Some(names) = first_of(names) {
            self.complain(format!("Can't find the sound {names}: silent until its file is back in the song"));
        }
    }

    /// Save to a folder that the user has just chosen, in the background.
    pub fn save(&mut self, dir: &Path) {
        self.order_save(dir.to_path_buf(), false);
    }

    /// Save where the song was opened from or saved before. If that place has
    /// changed since, nothing is written: see [`Self::refusal`].
    pub fn save_again(&mut self) {
        // A place that was chosen a moment ago counts already.
        let next = self.saver.last().filter(|o| o.song == self.songs).map(|o| o.to.clone());
        if let Some(to) = next.or_else(|| self.path.clone()) {
            self.order_save(to, true);
        }
    }

    /// The song has a place, or gets one as soon as it is saved.
    pub fn has_place(&self) -> bool {
        self.path.is_some() || self.saver.last().is_some_and(|o| o.song == self.songs)
    }

    fn order_save(&mut self, to: PathBuf, again: bool) {
        self.refused = None;
        let from = self.path.clone();
        self.saver.order(Order { p: self.p.clone(), to, from, again, song: self.songs, revision: self.history.revision });
        self.next_save();
    }

    fn next_save(&mut self) {
        let (path, stamp, song) = (&self.path, self.stamp, self.songs);
        self.saver.go_on(|o| (path.as_ref() == Some(&o.to) && o.song == song).then_some(stamp));
    }

    /// No song is written while this is locked.
    #[cfg(test)]
    pub fn gate(&self) -> Arc<std::sync::Mutex<()>> {
        self.saver.gate.clone()
    }

    /// Seconds that a running save has taken so far.
    pub fn saving(&self) -> Option<f32> {
        self.saver.is_busy().then(|| self.saver.seconds().unwrap_or(0.0))
    }

    /// All there is now is being saved.
    pub fn is_being_saved(&self) -> bool {
        self.saver.last().is_some_and(|o| (o.song, o.revision) == (self.songs, self.history.revision))
    }

    /// A save has come to nothing. If it failed, the user knows already.
    pub fn refusal(&mut self) -> Option<Refused> {
        self.refused.take()
    }

    fn poll_saves(&mut self) {
        let Some(done) = self.saver.done() else { return };
        let o = done.order;
        match done.result {
            Ok(stamp) => {
                self.library.remember(&o.to, &o.p.name);
                self.notice(format!("Saved {}", shown(&o.to)));
                if o.song == self.songs {
                    self.path = Some(o.to);
                    self.stamp = Some(stamp);
                    // It may have been edited meanwhile.
                    self.saved = o.revision;
                    self.settle_copy();
                    if let Some(names) = first_of(done.found.iter().map(|s| s.name.as_str())) {
                        self.p.found(&done.found);
                        self.history.all(|p| p.found(&done.found));
                        self.sync();
                        self.notice(format!("Found the sound {names} again"));
                    }
                    // It is easily forgotten, and nobody hears silence.
                    self.tell_missing();
                }
            }
            Err(r) => {
                if let Refused::Failed(e) = &r {
                    self.complain(format!("Couldn't save “{}”: {e}", o.p.name));
                }
                self.saver.give_up(&o.to);
                // Whoever wanted another song thought this one was safe.
                self.jobs.retain(|j| !matches!(j, Job::Open(_)));
                self.refused = Some(r);
            }
        }
        self.next_save();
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
        let taping = self.recording.as_ref().is_some_and(|t| t.mic.is_some());
        self.recovery.keep(&self.p, self.path.as_deref(), self.stamp, taping);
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
        while self.saver.is_busy() {
            self.poll_saves();
            work::rest(Duration::from_millis(5));
        }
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
        let ((from, end), map) = (range.unwrap_or((0, p.finish())), p.tempo_map());
        let frames = (map.seconds(end as f64) - map.seconds(from as f64)) * sample_rate as f64;
        let files = if stems { 1 + p.tracks.len() } else { 1 };
        // Rather now than after minutes of work. Six bytes a frame.
        if !handover::fits((frames * 6.0) as u64 * files as u64) {
            let less = if stems { "Leave out the files of the tracks, or export" } else { "Export" };
            return self.complain(format!("That is more than fits into the memory of this browser. {less} a part of the song at a time"));
        }
        let (tx, result) = channel();
        let progress = Arc::new(AtomicU32::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (pr, ca, file) = (progress.clone(), cancel.clone(), to.clone());
        let mut writing = None;
        work::repeat(move || {
            let mut go_on = || {
                let w = match &mut writing {
                    Some(w) => w,
                    None => {
                        // Some may still have been on their way.
                        factory::fill(&mut p);
                        let o = RenderOptions { sample_rate, range, stems, helpers: 2, tail: LONGEST_TAIL };
                        writing.insert(Writing::new(&p, &o, &file)?)
                    }
                };
                w.go_on(|x| {
                    pr.store(x.to_bits(), Ordering::Relaxed);
                    !ca.load(Ordering::Relaxed)
                })
            };
            let done = match go_on() {
                Ok(None) => return Next::Now,
                Ok(Some(Outcome { stopped: true, .. })) => Ok(None),
                Ok(Some(_)) => writing.take().map_or(Ok(None), |w| w.finish().map(Some)),
                Err(e) => Err(e),
            };
            // What isn't finished is removed before anybody hears of it.
            writing = None;
            let _ = tx.send(done);
            Next::Never
        });
        self.jobs.push(Job::Export { to, result, progress, cancel });
    }

    /// Progress of a running export.
    pub fn exporting(&self) -> Option<f32> {
        self.jobs.iter().find_map(|j| match j {
            Job::Export { progress, .. } => Some(f32::from_bits(progress.load(Ordering::Relaxed))),
            _ => None,
        })
    }

    /// Listen to a recording of a voice in the background, and make a track
    /// of what it sings.
    pub fn hear(&mut self, of: Recording, wanted: Wanted) {
        // The last wish counts.
        self.stop_hearing();
        let (p, from) = (self.p.clone(), of.clone());
        let (tx, result) = channel();
        work::spawn(move || {
            let _ = tx.send(from.hear(&p));
        });
        self.jobs.push(Job::Hear { of, wanted, song: self.songs, result });
    }

    /// Name of the recording being listened to.
    pub fn hearing(&self) -> Option<String> {
        self.jobs.iter().find_map(|j| match j {
            Job::Hear { of, .. } => Some(of.title()),
            _ => None,
        })
    }

    pub fn stop_hearing(&mut self) {
        self.jobs.retain(|j| !matches!(j, Job::Hear { .. }));
    }

    fn heard(&mut self, of: &Recording, s: &Singing, wanted: Wanted) {
        let title = of.title();
        if s.notes.is_empty() {
            return self.notice(format!("No melody found in “{title}”. It takes one voice, singing or humming, without other instruments"));
        }
        let (mut p, hue) = (self.p.clone(), self.next_hue());
        let Some((track, clip)) = sung::put(&mut p, of, s, wanted, hue) else {
            return self.notice(format!("“{title}” has changed or gone meanwhile, so nothing was made of it"));
        };
        let name = match wanted {
            Wanted::Voice => "Sing with a voice",
            Wanted::Notes => "Make notes",
        };
        self.edit(name, |now| *now = p);
        self.select_track(track);
        self.sel.clips = [clip].into();
        self.sel.range = None;
        self.notice(sung::report(&self.p, of, s, track, wanted));
    }

    pub fn cancel_export(&mut self) {
        for j in &self.jobs {
            if let Job::Export { cancel, .. } = j {
                cancel.store(true, Ordering::Relaxed);
            }
        }
    }
}

/// A WAV file being rendered, with the stems in a folder beside it.
struct Writing {
    song: Rendering,
    files: Files,
}

impl Writing {
    fn new(p: &Project, o: &RenderOptions, to: &Path) -> Result<Self, String> {
        let stems = o.stems.then(|| to.with_extension("stems"));
        let files = Files::create(p, o.sample_rate, to, stems.as_deref())?;
        Ok(Self { files, song: Rendering::new(p, o) })
    }

    /// The next piece; the outcome after the last one.
    fn go_on(&mut self, progress: impl FnMut(f32) -> bool) -> Result<Option<Outcome>, String> {
        self.song.go_on(progress, |part, l, r| self.files.add(part, l, r))
    }

    /// Tells how many dB it is too loud.
    fn finish(self) -> Result<f32, String> {
        let over = 20.0 * self.files.peak.max(1.0).log10();
        self.files.finish().map(|_| over)
    }
}

/// How messages call a file. In a browser it has no place that would mean
/// something to anybody.
pub fn shown(p: &Path) -> String {
    if innards_host::WEB { title_of(p) } else { p.display().to_string() }
}

/// Songs from before recordings knew by themselves where they begin.
fn pin_sounds(p: &mut Project) {
    let map = p.tempo_map();
    let loose = |c: &Arc<Clip>| c.offset != 0 && c.loop_len.is_none() && c.notes().is_none();
    for t in p.tracks.iter_mut().filter(|t| t.clips.iter().any(loose)) {
        let clips = &mut Arc::make_mut(t).clips;
        clips.iter_mut().filter(|c| loose(c)).for_each(|c| Arc::make_mut(c).pin(&map));
    }
}

/// What a song is called, going by its file. Points in its name are part of it.
pub fn title_of(dir: &Path) -> String {
    let own = dir.extension().is_some_and(|e| e == file::EXTENSION || e == "zip");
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

/// Take away the effects that came with an instrument, which goes. Those that
/// were put on another track since are the user's.
pub fn leave(t: &mut Track, brought: &[u64]) {
    let gone: Vec<u64> = t.inserts.iter().map(|d| d.id).filter(|d| brought.contains(d)).collect();
    t.inserts.retain(|d| !gone.contains(&d.id));
    t.automation.retain(|l| !matches!(&l.target, Target::Param { device, .. } if gone.contains(device)));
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
pub mod tests {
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

    #[test]
    fn a_take_fills_the_empty_clip_it_was_played_into() {
        let mut d = Desk::offline();
        let bar = d.p.bar();
        let (t, clip) = d.edit("Clip", |p| {
            let t = p.add_track("Keys", TrackKind::Instrument, 0.0);
            (t, p.add_notes(t, 4 * bar, 8 * bar, "Verse", vec![]))
        });
        let played = Note { start: 6 * bar + 10, len: 100, key: 60, ..Default::default() };
        d.keep_notes(t, vec![played], 6 * bar, false);
        let clips = &d.p.track(t).unwrap().clips;
        assert_eq!(clips.len(), 1);
        assert_eq!((clips[0].id, clips[0].start, clips[0].len), (clip, 4 * bar, 8 * bar));
        assert_eq!((&*clips[0].name, clips[0].notes().unwrap()[0].start), ("Verse", 2 * bar + 10));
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
                d.finish_jobs();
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

    /// The disk with the song is connected only after the work was brought back.
    #[test]
    fn sounds_on_a_disk_that_was_away_are_not_lost() {
        let dir = folder("away");
        let (song, away) = (dir.join("disk/Song.innards"), dir.join("elsewhere"));
        let sound = |x: f32, name: &str| take::named(Sample::mono("x", 48_000.0, vec![x; 480]), name);
        let mut d = Desk::offline_at(Library::at(&dir.join("library")));
        d.open(crate::fixture::song(), None);
        d.edit("Record audio", |p| p.samples.insert("take 1", sound(0.25, "take 1")));
        d.save(&song);
        d.finish_jobs();
        assert!(!d.is_dirty());
        d.edit("Record audio", |p| p.samples.insert("take 2", sound(0.5, "take 2")));
        d.edit("Record audio", |p| p.samples.insert("take 3", sound(0.75, "take 3")));
        d.autosave_now();
        d.recovery.finish();
        drop(d);
        std::fs::rename(dir.join("disk"), &away).unwrap();
        let mut d = restart(&dir.join("library"));
        let l = d.leftovers.pop().unwrap();
        // One that only the copy has can't be read.
        let samples = std::fs::read_dir(dir.join("library/recovery")).unwrap().flatten().map(|e| e.path().join("samples"));
        let files = samples.flat_map(|s| std::fs::read_dir(s).into_iter().flatten().flatten()).map(|f| f.path());
        let bad = files.into_iter().find(|f| f.file_name().unwrap().to_string_lossy().starts_with("take 3")).unwrap();
        std::fs::write(&bad, "RIFF").unwrap();
        d.recover(l);
        d.finish_jobs();
        assert_eq!(d.p.missing.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["hats", "take 1", "take 3"]);
        assert!(bad.exists());
        std::fs::rename(&away, dir.join("disk")).unwrap();
        d.save_again();
        d.finish_jobs();
        assert!(!d.is_dirty(), "{:?}", d.notices);
        let p = file::load(&song, factory::get).unwrap();
        let level = |n: &str| p.samples.get(n).map(|s| s.left()[7]);
        assert_eq!((level("take 1"), level("take 2"), p.missing.len()), (Some(0.25), Some(0.5), 1));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_zip_file_that_a_song_came_in_stays_as_it_is() {
        let dir = folder("band");
        let mut d = Desk::offline_at(Library::at(&dir.join("library")));
        let one = innards_song::zip::read(&file::pack(&crate::fixture::song()).unwrap()).unwrap();
        let mut all: Vec<_> = one.into_iter().map(|(n, b)| (format!("Band/Song/{n}"), b)).collect();
        all.push(("Band/lyrics.pdf".into(), b"la la la".to_vec()));
        let at = dir.join("band.zip");
        let bytes = innards_song::zip::write(&all).unwrap();
        std::fs::write(&at, &bytes).unwrap();
        d.open_file(&at);
        d.finish_jobs();
        assert!(!d.has_place() && d.p.tracks.len() == crate::fixture::song().tracks.len());
        assert!(d.notices.iter().any(|n| !n.bad && n.text.contains("zip file")), "{:?}", d.notices);
        d.rename("Mine");
        d.save_again();
        d.finish_jobs();
        assert!(d.is_dirty() && std::fs::read(&at).unwrap() == bytes);
        let own = dir.join("Mine.innards");
        d.save(&own);
        d.finish_jobs();
        assert!(!d.is_dirty() && d.path.as_ref() == Some(&own) && std::fs::read(&at).unwrap() == bytes);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// What a microphone would hear, `seconds` of it.
    fn sing(d: &Desk, seconds: f32) {
        let head = &d.recording.as_ref().and_then(|t| t.mic.as_ref()).unwrap().tape.head;
        head.put(5.0, (0..(seconds * 48_000.0) as usize).map(|i| [(i as f32 * 0.03).sin() * 0.5; 2]));
    }

    #[test]
    fn a_take_in_progress_survives_a_crash() {
        let dir = folder("take-crash");
        let audio = |d: &mut Desk| {
            d.open(crate::fixture::song(), None);
            let t = d.edit("Add track", |p| p.add_track("Voice", TrackKind::Audio, 0.0));
            d.select_track(t);
            t
        };
        for saved_meanwhile in [false, true] {
            let mut d = Desk::offline_at(Library::at(&dir));
            let t = audio(&mut d);
            d.locate(PPQ * 4);
            d.record_on(t, Some(Microphone::silent(48_000.0)));
            d.run(0.1);
            sing(&d, 1.0);
            d.tick(0.01);
            if saved_meanwhile {
                d.save(&dir.join("songs/Mine.innards"));
                d.finish_jobs();
                assert!(!d.is_dirty());
            }
            d.recovery.finish();
            sing(&d, 0.5);
            std::thread::sleep(std::time::Duration::from_millis(300));
            // It ends here, with no chance to say goodbye.
            let mut d = {
                std::mem::forget(d.recording.take());
                drop(d);
                restart(&dir)
            };
            let l = d.leftovers.pop().unwrap();
            assert!(l.take);
            d.recover(l);
            d.finish_jobs();
            let c = d.p.track(t).unwrap().clips[0].clone();
            assert_eq!((c.start, c.name.as_str()), (PPQ * 4, "rescued take 1"));
            let s = d.p.samples.get("rescued take 1").unwrap();
            assert_eq!((s.len(), s.sample_rate), (72_000, 48_000.0));
            assert!((s.left()[48_010] - (10.0f32 * 0.03).sin() * 0.5).abs() < 1e-6);
            // Now it is part of the song, and rescued only once.
            d.recovery.finish();
            drop(d);
            let mut d = restart(&dir);
            let l = d.leftovers.pop().unwrap();
            assert!(!l.take);
            d.recover(l);
            d.finish_jobs();
            assert_eq!(d.p.track(t).unwrap().clips.len(), 1);
            d.farewell();
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_take_that_ends_well_leaves_no_file() {
        let dir = folder("take-end");
        let files = || -> Vec<String> {
            let dirs = std::fs::read_dir(dir.join("recovery")).into_iter().flatten().flatten();
            let files = dirs.flat_map(|d| std::fs::read_dir(d.path()).into_iter().flatten().flatten());
            files.map(|f| f.file_name().to_string_lossy().to_string()).filter(|n| n.starts_with("take")).collect()
        };
        let mut d = Desk::offline_at(Library::at(&dir));
        d.open(crate::fixture::song(), None);
        let t = d.edit("Add track", |p| p.add_track("Voice", TrackKind::Audio, 0.0));
        d.select_track(t);
        d.record_on(t, Some(Microphone::silent(48_000.0)));
        d.run(0.1);
        sing(&d, 1.0);
        d.tick(0.01);
        d.recovery.finish();
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(files().len(), 2, "{:?}", files());
        d.stop_recording();
        d.recovery.finish();
        assert_eq!(files().len(), 0, "{:?}", files());
        assert_eq!(d.p.track(t).unwrap().clips.len(), 1);
        assert_eq!(d.p.samples.get("take 1").unwrap().len(), 48_000);
        d.farewell();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_recording_can_be_counted_in() {
        // A recording leaves copies: not in the folder that others share.
        let dir = folder("count-in");
        let mut d = Desk::offline_at(Library::at(&dir));
        d.open(crate::fixture::song(), None);
        let t = d.p.tracks[0].id;
        d.edit("Clear", |p| {
            p.loop_on = false;
            p.track_mut(t).map(|t| t.clips.clear())
        });
        d.select_track(t);
        let bar = d.p.bar();
        let bars = |d: &Desk, n: f64| (n * d.p.tempo_map().seconds(bar as f64)) as f32;
        d.locate(bar);
        d.count_in = 2;
        // Stopped in the middle of the count: no take and no message.
        d.record();
        let half = bars(&d, 0.5);
        d.run(half);
        d.tick(0.01);
        assert!((d.counting().unwrap() / bar as f64 - 1.5).abs() < 0.02);
        assert_eq!((d.is_recording(), d.now()), (true, bar as f64));
        d.stop_recording();
        d.run(0.1);
        assert!(d.p.track(t).unwrap().clips.is_empty() && d.notices.is_empty() && !d.playing());
        // A key a tenth of a second early, held for half a second.
        d.record();
        let keys = d.studio.live_sender();
        let early = bars(&d, 2.0) - 0.1;
        d.run(early);
        d.tick(0.01);
        keys.send(Event::on(60, 0.8));
        d.run(0.5);
        keys.send(Event::off(60));
        d.run(0.5);
        d.tick(0.01);
        d.stop_recording();
        let c = d.p.track(t).unwrap().clips[0].clone();
        let n = c.notes().unwrap();
        assert_eq!((c.start, n.len(), n[0].start), (bar, 1, 0));
        let long = d.p.tempo_map().tick(0.5);
        assert!((n[0].len as f64 - long).abs() < 40.0, "{} for {long}", n[0].len);
        // The microphone listens during the count; its clip starts after it.
        d.run(0.1);
        let v = d.edit("Add track", |p| p.add_track("Voice", TrackKind::Audio, 0.0));
        d.count_in = 1;
        d.record_on(v, Some(Microphone::silent(48_000.0)));
        let whole = bars(&d, 1.0) + 1.0;
        if let Sound::Offline(a) = &mut d.sound {
            // The clocks of the sound card; [`sing`] starts at 5.
            a.set_clock(5.0, 5.0);
        }
        for _ in 0..10 {
            d.run(whole / 10.0);
            d.tick(0.01);
        }
        sing(&d, whole);
        d.stop_recording();
        let c = d.p.track(v).unwrap().clips[0].clone();
        let Content::Audio(a) = &c.content else { panic!() };
        assert_eq!(c.start, bar);
        assert!((a.start as f32 - bars(&d, 1.0)).abs() < 0.02, "{} for {}", a.start, bars(&d, 1.0));
        assert!((c.len as f64 - d.p.tempo_map().tick(1.0)).abs() < 40.0, "{}", c.len);
        d.farewell();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A song that is recorded into from bar 2 on, with 1.5 s that get louder
    /// every quarter of a second, heard a tenth of a second late.
    pub fn singing(name: &str, looped: bool, level: f32) -> (Desk, u64, PathBuf) {
        let dir = folder(name);
        let mut d = Desk::offline_at(Library::at(&dir));
        d.open(crate::fixture::song(), None);
        let bar = d.p.bar();
        let t = d.edit("Add track", |p| {
            p.loop_on = looped;
            // Half a second.
            p.loop_range = (bar, bar + p.tempo_map().tick(0.5).round() as Tick);
            p.add_track("Voice", TrackKind::Audio, 0.0)
        });
        d.select_track(t);
        d.locate(bar);
        d.record_on(t, Some(Microphone::silent(48_000.0)));
        if let Sound::Offline(a) = &mut d.sound {
            a.set_clock(5.1, 5.1);
        }
        for _ in 0..16 {
            d.run(0.1);
            d.tick(0.01);
        }
        let head = &d.recording.as_ref().and_then(|t| t.mic.as_ref()).unwrap().tape.head;
        let wave = |i: usize| (i as f32 * 0.03).sin() * level * (0.1 + 0.15 * ((i as f32 - 4800.0) / 12_000.0).floor().max(0.0));
        head.put(5.0, (0..76_800).map(|i| [wave(i); 2]));
        for _ in 0..200 {
            if head.outline().frames() == 76_800 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        (d, t, dir)
    }

    #[test]
    fn a_take_shows_what_it_will_be() {
        for looped in [false, true] {
            let (mut d, t, dir) = singing("grows", looped, 1.0);
            let bar = d.p.bar();
            let map = d.p.tempo_map();
            let at = |seconds: f64| map.tick(map.seconds(bar as f64) + seconds);
            let steps: Vec<f64> = (0..60).map(|i| i as f64 * 0.025).collect();
            let look = |s: &Growing| steps.iter().map(|x| s.between(at(*x), at(x + 0.0125))).collect::<Vec<_>>();
            let (track, growing) = d.being_sung().unwrap();
            assert_eq!((track, growing.round().is_some()), (t, looped));
            assert_eq!(growing.between(at(-0.1), at(-0.05)), None);
            let live = look(&growing);
            drop(growing);
            d.stop_recording();
            let c = d.p.track(t).unwrap().clips[0].clone();
            let Content::Audio(a) = &c.content else { panic!() };
            let s = d.p.samples.get(&a.sample).unwrap();
            let mut seen = 0;
            for (x, live) in steps.iter().zip(live) {
                let (from, to) = (at(*x), at(x + 0.0125));
                if to >= c.end() as f64 {
                    assert!(!looped || live.is_none(), "{x}: nothing beyond the loop");
                    continue;
                }
                let live = live.unwrap_or_else(|| panic!("nothing at {x}"));
                let frame = |t: f64| ((a.start + map.seconds(t) - map.seconds(c.start as f64)) * 48_000.0) as usize;
                let real = s.left()[frame(from)..frame(to)].iter().fold(0.0f32, |m, v| m.max(*v));
                assert!((live[1] - real).abs() < 0.16, "{x}: {} for {real}", live[1]);
                seen += ((live[1] - real).abs() < 0.02) as usize;
            }
            // The rest is at the edges of a step, where bins are coarse.
            assert!(seen >= if looped { 16 } else { 52 }, "{seen}");
            d.farewell();
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_take_of_the_microphone_ends_where_the_song_jumps() {
        for what in ["the playhead", "the loop", "the tempo"] {
            let (mut whole, t, dir) = singing("stays", true, 1.0);
            whole.stop_recording();
            let clip = |d: &Desk| {
                let c = d.p.track(t).unwrap().clips[0].clone();
                let Content::Audio(a) = &c.content else { panic!() };
                (c.start, a.start)
            };
            let want = clip(&whole);
            whole.farewell();
            let _ = std::fs::remove_dir_all(dir);

            let (mut d, _, dir) = singing("jumps", true, 1.0);
            d.notices.clear();
            match what {
                "the playhead" => d.locate(0),
                "the loop" => d.toggle_loop(),
                _ => d.edit("Tempo", |p| p.tempo[0].bpm *= 1.5),
            }
            d.tick(0.01);
            d.run(0.02);
            assert!(!d.is_recording() && !d.playing(), "{what}");
            let c = clip(&d);
            assert!(c.0 == want.0 && (c.1 - want.1).abs() < 1e-3, "{what}: {c:?} for {want:?}");
            assert!(d.notices.iter().any(|n| n.text.contains("ended")), "{what}: it is said");
            d.farewell();
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_take_has_only_what_was_played_on_its_track() {
        let dir = folder("only-played");
        let mut d = Desk::offline_at(Library::at(&dir));
        d.open(crate::fixture::song(), None);
        d.edit("No loop", |p| p.loop_on = false);
        let keys: Vec<u64> = d.p.tracks.iter().filter(|t| t.instrument.is_some()).map(|t| t.id).take(2).collect();
        let [a, b] = keys[..] else { panic!("two instruments") };
        d.edit("Clear", |p| p.track_mut(a).map(|t| t.clips.clear()));
        d.select_track(a);
        d.locate(0);
        d.set_count_in(0);
        d.record();
        let hands = d.studio.live_sender();
        let step = |d: &mut Desk| {
            d.run(0.1);
            d.tick(0.1);
        };
        step(&mut d);
        hands.send(Event::on(60, 0.8));
        step(&mut d);
        // Heard while editing: elsewhere, and the very key that is held.
        d.strike(b, Event::on(40, 0.8), 0.05);
        d.strike(a, Event::on(60, 0.8), 0.05);
        step(&mut d);
        step(&mut d);
        // Another track is looked at, but the hands stay where they were.
        d.select_track(b);
        assert_eq!(d.played(), Some(a));
        hands.send(Event::on(64, 0.8));
        step(&mut d);
        hands.send(Event::off(64));
        hands.send(Event::off(60));
        step(&mut d);
        d.stop_recording();
        let n = d.p.track(a).unwrap().clips[0].notes().unwrap().clone();
        assert_eq!(n.iter().map(|n| n.key).collect::<Vec<_>>(), [60, 64]);
        let long = d.p.tempo_map().tick(0.4);
        assert!((n[0].len as f64 - long).abs() < 60.0, "{} for {long}", n[0].len);
        d.select_track(b);
        assert_eq!(d.played(), Some(b));
        d.farewell();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn all_sound_off_keeps_the_take_and_closes_the_microphone() {
        let (mut d, t, dir) = singing("silence", false, 1.0);
        d.hear_live(t);
        d.silence();
        assert!(!d.is_recording() && d.singer().is_none());
        assert_eq!(d.p.track(t).unwrap().clips.len(), 1);
        // Nor does it go on in the next song.
        d.hear_live(t);
        d.open(crate::fixture::song(), None);
        assert_eq!(d.singer(), None);
        d.farewell();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_microphone_that_gives_nothing_is_noticed_at_once() {
        let dir = folder("nothing");
        let mut d = Desk::offline_at(Library::at(&dir));
        d.open(crate::fixture::song(), None);
        let t = d.edit("Add track", |p| p.add_track("Voice", TrackKind::Audio, 0.0));
        d.record_on(t, Some(Microphone::silent(48_000.0)));
        let head = d.recording.as_ref().and_then(|t| t.mic.as_ref()).unwrap().tape.head.clone();
        d.notices.clear();
        head.put(5.0, (0..48_000 * 4).map(|_| [0.0; 2]));
        for _ in 0..200 {
            if head.outline().frames() > 48_000 * 3 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
        for _ in 0..5 {
            d.tick(0.01);
        }
        assert_eq!(d.notices.iter().filter(|n| n.text.contains("microphone")).count(), 1);
        assert!(d.is_recording());
        d.farewell();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_song_does_not_start_by_itself_when_the_output_has_gone() {
        let (mut d, t, dir) = singing("output", false, 1.0);
        let (studio, side) = Studio::new(48_000.0, 0);
        d.sound = Sound::Mute(side);
        d.change_studio(studio);
        assert!(!d.is_recording());
        assert_eq!(d.p.track(t).unwrap().clips.len(), 1);
        d.run(0.1);
        d.tick(0.1);
        assert!(!d.playing());
        d.farewell();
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
    fn a_recording_too_long_for_a_song_is_not_taken() {
        let dir = folder("endless");
        std::fs::create_dir_all(&dir).unwrap();
        // Only its head: two channels, 8 bits, eleven hours.
        let bytes: u32 = 4_000_000_000;
        let mut head = b"RIFF".to_vec();
        head.extend((bytes + 36).to_le_bytes());
        head.extend(b"WAVEfmt ");
        head.extend(16u32.to_le_bytes());
        [1u16, 2].iter().for_each(|v| head.extend(v.to_le_bytes()));
        [48_000u32, 96_000].iter().for_each(|v| head.extend(v.to_le_bytes()));
        [2u16, 8].iter().for_each(|v| head.extend(v.to_le_bytes()));
        head.extend(b"data");
        head.extend(bytes.to_le_bytes());
        let wav = dir.join("Night.wav");
        std::fs::write(&wav, head).unwrap();
        let mut d = Desk::offline_at(Library::at(&dir.join("library")));
        assert_eq!(d.import(&wav, None, 0), None);
        let said = &d.notices.last().expect("it says so").text;
        assert!(said.contains("too long for a song"), "{said}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_archive_of_somebody_is_not_written_to() {
        let dir = folder("album");
        std::fs::create_dir_all(&dir).unwrap();
        let mut song = crate::fixture::song();
        song.name = "First".into();
        song.samples.insert("bell", take::named(Sample::mono("x", 48_000.0, vec![0.25; 480]), "bell"));
        file::save(&song, &dir.join("First")).unwrap();
        let mut all = vec![
            ("First/project.ron".to_string(), std::fs::read(dir.join("First/project.ron")).unwrap()),
            ("First and last/words.txt".into(), b"la la".to_vec()),
        ];
        for wav in std::fs::read_dir(dir.join("First/samples")).unwrap().flatten() {
            all.push((format!("First/samples/{}", wav.file_name().to_string_lossy()), std::fs::read(wav.path()).unwrap()));
        }
        let zip = dir.join("Album.zip");
        std::fs::write(&zip, innards_song::zip::write(&all).unwrap()).unwrap();
        let was = std::fs::read(&zip).unwrap();

        let library = dir.join("library");
        let mut d = Desk::offline_at(Library::at(&library));
        d.open_file(&zip);
        d.finish_jobs();
        assert_eq!((d.p.name.as_str(), d.has_place(), d.p.missing.len()), ("First", false, 0));
        d.rename("Mine");
        d.save_again();
        d.finish_jobs();
        assert!(d.is_dirty() && std::fs::read(&zip).unwrap() == was);

        // An older version made a rescue copy that belongs to the archive.
        d.recovery.keep(&d.p, Some(&zip), Stamp::of(&zip), false);
        assert!(d.recovery.finish());
        drop(d);
        let mut d = restart(&library);
        let l = d.leftovers.pop().unwrap();
        d.recover(l);
        d.finish_jobs();
        assert!(!d.has_place() && d.p.missing.is_empty() && d.p.name == "Mine");
        d.farewell();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_rescue_copy_stays_until_there_is_a_new_one() {
        let dir = folder("rescue");
        let mut d = Desk::offline_at(Library::at(&dir));
        d.open(crate::fixture::song(), None);
        d.rename("breaks nothing");
        d.autosave_now();
        assert!(d.recovery.finish());
        drop(d);
        let root = dir.join("recovery");
        let copies = || std::fs::read_dir(&root).unwrap().flatten().filter(|d| d.path().join("project.ron").exists()).count();

        // Nothing can be written there now. An earlier failure was told already.
        let mut d = restart(&dir);
        d.open(crate::fixture::song(), None);
        let l = d.leftovers.pop().unwrap();
        let locked = |on| innards_host::fs::forbid(&root, on);
        locked(true);
        d.rename("x");
        d.autosave_now();
        assert!(!d.recovery.finish());
        d.tick(0.01);
        let told = |d: &Desk| d.notices.iter().filter(|n| n.bad && n.text.contains("copy of unsaved work")).count();
        assert_eq!(told(&d), 1);
        d.recover(l);
        d.finish_jobs();
        assert_eq!((d.p.name.as_str(), copies()), ("breaks nothing", 1), "the only copy is still there");

        // It works again, and the next failure is news.
        locked(false);
        d.autosave_now();
        assert!(d.recovery.finish());
        d.tick(0.01);
        assert_eq!((told(&d), copies()), (1, 2));
        // A mistake of ours costs one copy, and no more.
        d.rename("breaks the writer");
        d.autosave_now();
        assert!(!d.recovery.finish());
        d.tick(0.01);
        assert_eq!(told(&d), 2);
        d.rename("breaks nothing");
        d.autosave_now();
        assert!(d.recovery.finish());
        d.farewell();
        assert_eq!(copies(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// On macOS: `hdiutil create -size 6m -fs HFS+ -volname small small.dmg`,
    /// `hdiutil attach -nobrowse -mountpoint DIR small.dmg`.
    #[test]
    #[ignore = "needs a small empty disk at SMALL_DISK"]
    fn a_full_disk_costs_nothing_that_was_there() {
        let disk = PathBuf::from(std::env::var("SMALL_DISK").expect("SMALL_DISK"));
        let mut d = Desk::offline_at(Library::at(&disk.join("library")));
        d.open(crate::fixture::song(), None);
        let song = disk.join("Song");
        d.save(&song);
        d.finish_jobs();
        assert!(!d.is_dirty(), "{:?}", d.notices);
        let was = std::fs::read_to_string(song.join("project.ron")).unwrap();
        // Ten times as long as there is room for.
        let t = d.edit("Add track", |p| p.add_track("Voice", TrackKind::Audio, 0.0));
        d.record_on(t, Some(Microphone::silent(48_000.0)));
        d.run(0.1);
        for _ in 0..15 {
            sing(&d, 10.0);
            std::thread::sleep(std::time::Duration::from_millis(120));
            d.tick(0.01);
        }
        d.recovery.finish();
        d.tick(0.01);
        let bad = |d: &Desk| d.notices.iter().filter(|n| n.bad).map(|n| n.text.clone()).collect::<Vec<_>>();
        println!("{:?}", bad(&d));
        assert_eq!(bad(&d).len(), 1);
        d.stop_recording();
        assert_eq!(d.p.samples.get("take 1").unwrap().len(), 150 * 48_000);
        d.recovery.finish();
        d.save(&song);
        d.finish_jobs();
        assert!(d.is_dirty() && bad(&d).len() == 2, "{:?}", bad(&d));
        assert_eq!(std::fs::read_to_string(song.join("project.ron")).unwrap(), was);
        file::load(&song, factory::get).unwrap();
        d.export(disk.join("mix.wav"), None, true);
        d.finish_jobs();
        println!("{:?}", bad(&d));
        assert_eq!(bad(&d).len(), 3);
        let mut left: Vec<_> = std::fs::read_dir(&disk).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        left.retain(|n| !n.starts_with('.'));
        left.sort();
        assert_eq!(left, ["Song", "library"]);
        // Without the long take there is room again.
        d.undo();
        d.save(&song);
        d.finish_jobs();
        assert!(!d.is_dirty(), "{:?}", bad(&d));
        d.farewell();
    }

    #[test]
    fn a_song_whose_folder_is_gone_is_saved_whole() {
        let dir = folder("gone");
        let mut d = Desk::offline_at(Library::at(&dir.join("library")));
        d.open(crate::fixture::song(), None);
        let song = dir.join("songs/Song");
        d.save(&song);
        d.finish_jobs();
        d.rename("Later");
        std::fs::remove_dir_all(dir.join("songs")).unwrap();
        d.autosave_now();
        d.recovery.finish();
        d.save(&song);
        d.finish_jobs();
        assert!(!d.is_dirty() && d.notices.iter().all(|n| !n.bad), "{:?}", d.notices);
        assert!(file::load(&song, factory::get).unwrap().missing.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_sound_that_was_away_comes_back_with_the_next_save() {
        let dir = folder("away");
        let mut d = Desk::offline_at(Library::at(&dir.join("library")));
        let p = crate::fixture::song();
        let (song, away) = (dir.join("Song.innards"), dir.join("away"));
        file::save(&p, &song).unwrap();
        // It is opened while its sounds can't be read, as after a crash
        // without the disk.
        let text = file::text_of(&song).unwrap();
        d.open(file::from_text(&text, |n, f| if f.is_none() { factory::get(n) } else { None }).unwrap(), Some(song.clone()));
        d.stamp = Stamp::of(&song);
        d.rename("Later");
        let whole = |at: &Path| file::load(at, factory::get).unwrap().missing.is_empty();
        std::fs::rename(&song, &away).unwrap();
        let other = dir.join("Other.innards");
        d.save(&other);
        d.finish_jobs();
        assert!(!whole(&other));
        assert!(d.notices.last().unwrap().text.contains("Can't find the sound “hats”"), "{:?}", d.notices);
        std::fs::rename(&away, &song).unwrap();
        d.path = Some(song.clone());
        d.stamp = Stamp::of(&song);
        d.save_again();
        d.finish_jobs();
        assert!(whole(&song) && name_in(&song) == "Later");
        assert!(d.p.missing.is_empty() && d.p.samples.get("hats").is_some(), "{:?}", d.notices);
        assert!(d.notices.last().unwrap().text.starts_with("Found the sound"));
        d.undo();
        assert!(d.p.missing.is_empty() && d.p.samples.get("hats").is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A desk with a song that has never been saved, and a folder for it.
    fn unsaved(name: &str) -> (Desk, PathBuf) {
        let dir = folder(name);
        let mut d = Desk::offline_at(Library::at(&dir.join("library")));
        d.open(crate::fixture::song(), None);
        d.rename("First");
        (d, dir)
    }

    fn name_in(song: &Path) -> String {
        file::load(song, factory::get).unwrap().name
    }

    #[test]
    fn work_goes_on_while_a_song_is_saved() {
        let (mut d, dir) = unsaved("while");
        let song = dir.join("Song");
        let gate = d.gate();
        let slow = gate.lock().unwrap();
        d.save(&song);
        for _ in 0..3 {
            d.tick(0.01);
        }
        // Nothing is said before it is true.
        assert!(d.saving().is_some() && d.is_dirty() && d.is_being_saved() && d.notices.is_empty());
        assert!(!song.exists());
        d.rename("Second");
        assert!(!d.is_being_saved());
        d.autosave_now();
        drop(slow);
        d.finish_jobs();
        assert_eq!((name_in(&song).as_str(), d.path.as_ref()), ("First", Some(&song)));
        assert!(d.is_dirty(), "what was changed meanwhile isn't saved");
        // The copy for a crash has that, and knows the new place.
        d.recovery.finish();
        drop(d);
        let mut d = restart(&dir.join("library"));
        let l = d.leftovers.pop().unwrap();
        assert_eq!(l.origin.as_ref(), Some(&song));
        d.recover(l);
        d.finish_jobs();
        assert_eq!(d.p.name, "Second");
        d.save_again();
        d.finish_jobs();
        assert!(!d.is_dirty() && name_in(&song) == "Second", "{:?}", d.notices);
        // With everything on the disk there is nothing to offer any more.
        d.recovery.finish();
        drop(d);
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(Desk::offline_at(Library::at(&dir.join("library"))).leftovers.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn saves_wait_for_each_other() {
        let (mut d, dir) = unsaved("queue");
        let (a, b) = (dir.join("A"), dir.join("B"));
        let gate = d.gate();
        let slow = gate.lock().unwrap();
        d.save(&a);
        for name in ["Second", "Third"] {
            d.rename(name);
            // It goes to the place that was just chosen.
            d.save_again();
        }
        d.rename("Fourth");
        d.save(&b);
        d.tick(0.01);
        assert!(!a.exists() && !b.exists());
        drop(slow);
        d.finish_jobs();
        assert_eq!((name_in(&a), name_in(&b)), ("Third".into(), "Fourth".into()));
        assert!(!d.is_dirty() && d.path == Some(b), "{:?}", d.notices);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn another_song_waits_until_this_one_is_safe() {
        let (mut d, dir) = unsaved("another");
        let song = dir.join("Song");
        let gate = d.gate();
        let slow = gate.lock().unwrap();
        d.save(&song);
        d.open_later("Slow".into(), None, false, Vec::new, || Ok((Project::new("Slow", 120.0), None)));
        std::thread::sleep(std::time::Duration::from_millis(100));
        d.tick(0.01);
        assert_eq!((d.p.name.as_str(), d.opening()), ("First", Some("Slow")));
        drop(slow);
        d.finish_jobs();
        assert_eq!((name_in(&song).as_str(), d.p.name.as_str(), &d.path), ("First", "Slow", &None));
        // It can't be saved: then it stays.
        d.rename("Mine");
        std::fs::write(dir.join("file"), "").unwrap();
        d.save(&dir.join("file/Song"));
        d.open_later("Slow".into(), None, false, Vec::new, || Ok((Project::new("Slow", 120.0), None)));
        d.finish_jobs();
        assert_eq!((d.p.name.as_str(), d.is_dirty()), ("Mine", true));
        assert!(d.notices.last().is_some_and(|n| n.bad && n.text.starts_with("Couldn't save “Mine”: ")), "{:?}", d.notices);
        // Replaced all the same: that is no news about the song that is open.
        d.save(&song);
        d.open(Project::new("New", 120.0), None);
        d.rename("Newer");
        d.finish_jobs();
        assert_eq!((name_in(&song).as_str(), &d.path, d.is_dirty()), ("Mine", &None, true));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_song_that_two_programs_save_is_not_lost() {
        let (mut a, dir) = unsaved("two");
        let song = dir.join("Song");
        a.save(&song);
        a.finish_jobs();
        let mut b = Desk::offline_at(Library::at(&dir.join("library b")));
        b.open_file(&song);
        b.finish_jobs();
        a.rename("From a");
        b.rename("From b");
        // As if this one crashed later on.
        b.autosave_now();
        a.save_again();
        a.finish_jobs();
        assert_eq!((name_in(&song).as_str(), a.refusal()), ("From a", None));
        b.save_again();
        b.finish_jobs();
        assert_eq!((name_in(&song).as_str(), b.refusal(), b.is_dirty()), ("From a", Some(Refused::Changed), true));
        b.recovery.finish();
        drop(b);
        let mut b = restart(&dir.join("library b"));
        let l = b.leftovers.pop().unwrap();
        b.recover(l);
        b.finish_jobs();
        b.save_again();
        b.finish_jobs();
        assert_eq!((name_in(&song).as_str(), b.refusal()), ("From a", Some(Refused::Changed)));
        // The user wants it so.
        b.save(&song);
        b.finish_jobs();
        assert_eq!((name_in(&song).as_str(), b.is_dirty()), ("From b", false));
        b.rename("From b again");
        b.save_again();
        a.save_again();
        b.finish_jobs();
        a.finish_jobs();
        assert_eq!((name_in(&song).as_str(), a.refusal()), ("From b again", Some(Refused::Changed)));
        a.farewell();
        b.farewell();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_song_whose_folder_was_renamed_is_not_saved_twice() {
        let (mut d, dir) = unsaved("renamed");
        let (song, new) = (dir.join("Song"), dir.join("New name"));
        d.save(&song);
        d.finish_jobs();
        std::fs::rename(&song, &new).unwrap();
        d.rename("Later");
        d.save_again();
        d.finish_jobs();
        assert_eq!(d.refusal(), Some(Refused::Gone));
        assert!(!song.exists() && d.is_dirty());
        assert_eq!(name_in(&new), "First");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn nobody_reads_numbers_of_the_system() {
        let (mut d, dir) = unsaved("words");
        std::fs::create_dir_all(dir.join("closed")).unwrap();
        std::fs::write(dir.join("file"), "x").unwrap();
        std::fs::write(dir.join("bad.wav"), "RIFF and nothing else").unwrap();
        std::fs::create_dir_all(dir.join("Bad")).unwrap();
        std::fs::write(dir.join("Bad/project.ron"), "(version: 1, devices: {").unwrap();
        std::fs::write(dir.join("bad.ron"), "(").unwrap();
        let closed = |on| innards_host::fs::forbid(&dir.join("closed"), on);
        closed(true);
        d.save(&dir.join("closed/Song"));
        d.finish_jobs();
        d.save(&dir.join("file/Song"));
        d.finish_jobs();
        for song in ["none", "Bad"] {
            d.open_file(&dir.join(song));
            d.finish_jobs();
        }
        for file in ["none.wav", "bad.wav", "file"] {
            d.import(&dir.join(file), None, 0);
        }
        for path in ["closed/mix.wav", "none/mix.wav"] {
            d.export(dir.join(path), None, true);
            d.finish_jobs();
        }
        for path in ["none.ron", "bad.ron"] {
            d.add_own(&crate::library::Saved { name: "Mine".into(), path: dir.join(path) });
        }
        closed(false);
        let texts: Vec<&str> = d.notices.iter().map(|n| n.text.as_str()).collect();
        println!("{texts:#?}");
        assert_eq!(texts.len(), 11);
        for t in texts {
            for raw in ["os error", "No such", "denied", "expected", "Expected", "parse"] {
                assert!(!t.contains(raw), "{t}");
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn copies_go_on_when_their_folder_is_taken_away() {
        let dir = folder("tidy");
        let mut d = Desk::offline_at(Library::at(&dir));
        d.open(crate::fixture::song(), None);
        d.rename("First");
        d.autosave_now();
        d.recovery.finish();
        std::fs::remove_dir_all(dir.join("recovery")).unwrap();
        d.rename("Second");
        d.autosave_now();
        d.recovery.finish();
        d.tick(0.01);
        assert!(d.notices.iter().all(|n| !n.bad), "{:?}", d.notices);
        drop(d);
        assert_eq!(restart(&dir).leftovers.len(), 1);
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

    /// Counted in or not, in a loop or not, across changes of tempo, from the
    /// middle, joining in while it plays, with and without the metronome.
    #[test]
    fn notes_land_where_the_song_was_whatever_is_going_on() {
        let mut x = 12345u64;
        let mut dice = |n: u64| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (x >> 33) % n
        };
        for round in 0..20 {
            let dir = folder(&format!("land-{round}"));
            let mut d = Desk::offline_at(Library::at(&dir));
            d.open(crate::fixture::song(), None);
            let t = d.p.tracks[0].id;
            let bar = d.p.bar();
            let from = dice(4) as Tick * bar + dice(3) as Tick * PPQ;
            d.edit("Set up", |p| {
                p.track_mut(t).unwrap().clips.clear();
                p.loop_on = dice(2) == 0;
                p.loop_range = (dice(3) as Tick * bar, (3 + dice(2) as Tick) * bar);
                for _ in 0..dice(4) {
                    let tick = (1 + dice(20) as Tick) * PPQ;
                    p.tempo.retain(|x| x.tick != tick);
                    p.tempo.push(TempoPoint::new(tick, 60.0 + dice(140) as f64));
                }
                p.tempo.sort_by_key(|x| x.tick);
            });
            d.select_track(t);
            d.count_in = dice(3) as u8;
            d.metronome = dice(2) == 0;
            d.locate(from);
            if dice(3) == 0 {
                d.toggle_play();
                d.run(0.1 + dice(20) as f32 * 0.1);
                d.tick(0.01);
            }
            let what = format!("round {round}: from {from}, loop {:?}, count {}", take::loop_of(&d.p), d.count_in);
            d.record();
            while d.counting().is_some() || !d.playing() {
                d.run(0.02);
                d.tick(0.01);
            }
            let mut played = Vec::new();
            for key in 60..60 + 1 + dice(4) as u8 {
                d.run(0.05 + dice(12) as f32 * 0.1);
                d.tick(0.01);
                played.push((key, d.studio.position()));
                d.studio.live_sender().send(Event::on(key, 0.8));
                d.run(0.06);
                d.studio.live_sender().send(Event::off(key));
            }
            d.run(0.05);
            d.stop_recording();
            d.run(0.02);
            assert!(!d.playing() && !d.is_recording(), "{what}");
            let clips = &d.p.track(t).unwrap().clips;
            assert_eq!(clips.len(), 1, "{what}");
            assert!(clips[0].start % bar == 0 && clips[0].len % bar == 0, "{what}: {} {}", clips[0].start, clips[0].len);
            let mut got: Vec<_> = clips[0].notes().unwrap().iter().map(|n| (n.key, (clips[0].start + n.start) as f64)).collect();
            got.sort_by_key(|n| n.0);
            assert_eq!(got.len(), played.len(), "{what}");
            for (a, b) in got.iter().zip(&played) {
                // A buffer is 10 ms.
                assert!(a.0 == b.0 && (a.1 - b.1).abs() < 90.0, "{what}: {a:?} was played at {b:?}");
            }
            let _ = std::fs::remove_dir_all(dir);
        }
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
    fn a_take_begun_while_a_song_was_loading_is_kept() {
        let mut d = Desk::offline();
        d.open(crate::fixture::song(), None);
        d.open_later("Slow".into(), None, false, Vec::new, || Ok((Project::new("Slow", 120.0), None)));
        let t = d.p.tracks[0].id;
        d.edit("Clear", |p| p.track_mut(t).map(|t| t.clips.clear()));
        d.jobs.iter_mut().for_each(|j| if let Job::Open(o) = j { o.revision = d.history.revision });
        d.saved = d.history.revision;
        d.select_track(t);
        d.record();
        d.studio.live_sender().send(Event::on(60, 0.8));
        d.run(0.5);
        d.finish_jobs();
        assert!(!d.is_recording() && d.p.name != "Slow", "the take is lost");
        assert_eq!(d.p.track(t).unwrap().clips.len(), 1);
    }

    #[test]
    fn a_take_ends_before_it_is_too_long_for_a_file() {
        let mut d = Desk::offline_at(Library::at(&folder("long")));
        d.open(crate::fixture::song(), None);
        let t = d.edit("Add track", |p| p.add_track("Voice", TrackKind::Audio, 0.0));
        let mut m = Microphone::silent(48_000.0);
        m.tape.cut(96_000);
        d.record_on(t, Some(m));
        d.run(0.1);
        for seconds in [1.0, 1.5] {
            assert!(d.is_recording());
            sing(&d, seconds);
            std::thread::sleep(std::time::Duration::from_millis(200));
            d.tick(0.01);
        }
        // The thread that writes may be late on a busy computer.
        for _ in 0..100 {
            if !d.is_recording() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            d.tick(0.01);
        }
        assert!(!d.is_recording() && d.notices.iter().any(|n| n.bad));
        assert_eq!(d.p.samples.get("take 1").unwrap().len(), 120_000);
        d.farewell();
    }

    #[test]
    #[ignore = "measures; MINUTES of recording take 11 MB of memory and of disk each"]
    fn a_long_take() {
        let minutes: usize = std::env::var("MINUTES").map_or(5, |m| m.parse().unwrap());
        let dir = folder("hours");
        let mut d = Desk::offline_at(Library::at(&dir));
        d.open(crate::fixture::song(), None);
        let t = d.edit("Add track", |p| p.add_track("Voice", TrackKind::Audio, 0.0));
        d.record_on(t, Some(Microphone::silent(48_000.0)));
        d.run(0.1);
        for _ in 0..minutes * 6 {
            sing(&d, 10.0);
            while d.recording.as_ref().and_then(|t| t.mic.as_ref()).is_some_and(|m| m.tape.head.waits()) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        let mut step = |what: &str, f: &mut dyn FnMut(&mut Desk)| {
            let t = Instant::now();
            f(&mut d);
            println!("{what}: {:.2} s", t.elapsed().as_secs_f32());
        };
        step("stop", &mut |d| d.stop_recording());
        step("one frame", &mut |d| d.tick(0.01));
        step("copy", &mut |d| _ = d.recovery.finish());
        for what in ["save", "save again"] {
            step(what, &mut |d| d.save(&dir.join("Song")));
            step("until it is done", &mut |d| d.finish_jobs());
        }
        assert_eq!(d.p.samples.get("take 1").unwrap().len(), minutes * 60 * 48_000);
        d.farewell();
        let _ = std::fs::remove_dir_all(dir);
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
        d.open_later("Slow".into(), None, false, Vec::new, || Ok((crate::fixture::song(), None)));
        d.rename("Edited");
        d.finish_jobs();
        assert_eq!(d.p.name, "Edited");
        assert!(d.notices.iter().any(|n| n.bad));
    }

    #[test]
    fn a_cancelled_export_leaves_nothing_behind() {
        let dir = folder("cancel");
        std::fs::create_dir_all(&dir).unwrap();
        let mut d = Desk::offline_at(Library::at(&dir.join("library")));
        d.open(crate::fixture::song(), None);
        let here = || std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).filter(|n| n != "library").count();
        d.export(dir.join("a.wav"), None, true);
        d.cancel_export();
        d.finish_jobs();
        assert_eq!(here(), 0);
        assert!(d.notices.iter().all(|n| !n.bad), "{:?}", d.notices);
        d.export(dir.join("a.wav"), Some((0, PPQ)), true);
        d.finish_jobs();
        assert_eq!(here(), 2, "the mix and the folder of stems");
        assert_eq!(std::fs::read_dir(dir.join("a.stems")).unwrap().count(), d.p.tracks.len());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_song_that_lost_a_sound_says_so() {
        let dir = folder("lost");
        let at = dir.join("Lost v1.2");
        let mut d = Desk::offline_at(Library::at(&dir));
        d.open(crate::fixture::song(), None);
        d.save(&at);
        d.finish_jobs();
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
