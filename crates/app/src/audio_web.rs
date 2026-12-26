//! Sound in a browser. The page asks for it piece by piece ([`fill`]) and
//! hands it to its audio thread; there is no sound card to look after. Where
//! the browser has threads with shared memory, one of its own calls
//! [`fill`] and everything beside it, and others help the engine.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use anyhow::{Result, bail};
use crossbeam_queue::SegQueue;
use innards_host::time::Instant;
use innards_song::{AudioSide, EarSender, LiveSender, MAX_FRAMES, Studio};

use crate::chirps;
use crate::delay::Delay;
use crate::library::Library;
use crate::midi::{Access, Hub, Plugs, Sockets};
use crate::tape::{Head, Heard, Tape};

/// How finely sound is made. Less often per second means less work, and
/// nothing above 16 kHz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// The page finds out what this device can do.
    Auto,
    Full,
    Light,
}

impl Quality {
    const FILE: &str = "sound.txt";
    pub const ALL: [(Quality, &str); 3] = [(Quality::Auto, "Automatic"), (Quality::Full, "Full"), (Quality::Light, "Light")];

    pub fn wanted(library: &Library) -> Self {
        let name = library.read(Self::FILE);
        Self::ALL.iter().find(|q| q.1 == name.trim()).map_or(Quality::Auto, |q| q.0)
    }

    pub fn want(self, library: &Library) {
        if let Some((_, name)) = Self::ALL.iter().find(|q| q.0 == self) {
            library.write(Self::FILE, name);
        }
    }
}

thread_local! {
    /// The page's sample rate; known before the program starts.
    static RATE: Cell<f32> = const { Cell::new(48_000.0) };
    /// Threads that help the engine.
    static HELPERS: Cell<usize> = const { Cell::new(0) };
    /// For the thread that makes the sound.
    static PLAYING: RefCell<Option<AudioSide>> = const { RefCell::new(None) };
}

/// Engines on their way to the thread that makes the sound. The page's own
/// thread may not wait for a lock.
static NEXT: SegQueue<AudioSide> = SegQueue::new();

pub fn set_sample_rate(hz: f32) {
    RATE.set(hz);
}

pub fn set_helpers(n: usize) {
    HELPERS.set(n);
}

fn with_playing<T>(f: impl FnOnce(Option<&mut AudioSide>) -> T) -> T {
    PLAYING.with_borrow_mut(|a| {
        while let Some(next) = NEXT.pop() {
            *a = Some(next);
        }
        f(a.as_mut())
    })
}

/// The next piece of sound, of any length. `now` and `heard` tell when it is
/// made and when it will be heard, in seconds on the page's audio clock.
pub fn fill(now: f64, heard: f64, left: &mut [f32], right: &mut [f32]) {
    with_playing(|a| match a {
        Some(a) => {
            a.set_clock(now, heard);
            for (l, r) in left.chunks_mut(MAX_FRAMES).zip(right.chunks_mut(MAX_FRAMES)) {
                a.process(l, r);
            }
        }
        None => {
            left.fill(0.0);
            right.fill(0.0);
        }
    });
}

/// See [`AudioSide::revise`].
pub fn revise(spare: usize) -> usize {
    with_playing(|a| a.map_or(0, |a| a.revise(spare)))
}

/// See [`AudioSide::calm`].
pub fn calm() -> Option<f32> {
    with_playing(|a| a.and_then(|a| a.calm()))
}

pub struct Speakers {
    pub device: String,
}

/// The same as for a sound card, but nothing ever happens to this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    None,
    Moved,
    Gone,
}

pub fn plain(e: &anyhow::Error) -> String {
    e.to_string()
}

pub fn has_output() -> bool {
    true
}

impl Speakers {
    pub fn open() -> Result<(Studio, Speakers)> {
        let (studio, mut audio) = Studio::new(RATE.get(), HELPERS.get());
        audio.go_live();
        NEXT.push(audio);
        Ok((studio, Speakers { device: "This browser".into() }))
    }

    pub fn news(&mut self) -> News {
        News::None
    }
}

/// How far the page has got with the microphone. The same numbers are in
/// `page/mic.js`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    /// This browser has none for pages.
    Missing,
    #[default]
    Off,
    /// The browser is asking the user, or opening it.
    Asking,
    On,
    Refused,
    /// There is none.
    None,
    /// It can't be opened now.
    Busy,
    /// It was unplugged.
    Gone,
}

impl Way {
    pub const ALL: [Way; 8] = [Way::Missing, Way::Off, Way::Asking, Way::On, Way::Refused, Way::None, Way::Busy, Way::Gone];

    /// Why it won't come.
    fn trouble(self) -> Option<&'static str> {
        Some(match self {
            Way::Off | Way::Asking | Way::On => return None,
            Way::Missing => "this browser gives pages no microphone",
            Way::Refused => "the browser doesn’t allow the microphone. Look for a small sign beside the address, allow it there, and try again",
            Way::None => "there is no microphone",
            Way::Busy => "the microphone doesn’t open. Another program may be using it",
            Way::Gone => "the microphone is gone",
        })
    }
}

/// Finding out how late the microphone is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Measuring {
    #[default]
    No,
    /// As soon as there is one.
    Soon,
    Now,
}

/// The microphone as the page's thread knows it. There is one for all who
/// want to hear it.
#[derive(Default)]
struct Line {
    way: Way,
    name: String,
    rate: f32,
    /// Seconds from the air to the page, beyond what the page knows of.
    late: f32,
    /// Somebody has measured or set that.
    sure: bool,
    /// Who records, by number.
    tapes: Vec<(u64, Head)>,
    count: u64,
    ear: Option<EarSender>,
    works: bool,
    measuring: Measuring,
    /// Of the page's sound: see [`sound_is`].
    out: f32,
    ahead: f32,
    counted: Option<u32>,
    gaps: Vec<Instant>,
}

thread_local! {
    static LINE: RefCell<Line> = RefCell::default();
    static SELF: Cell<Myself> = const { Cell::new(Myself::Plain) };
}

/// How late microphones are here: a line for each, with milliseconds and name.
const LATE: &str = "microphones.txt";

impl Line {
    fn remember(&self, library: &Library) {
        let old = library.read(LATE);
        let others = old.lines().filter(|l| l.split_once('\t').is_some_and(|l| l.1 != self.name));
        let mine = format!("{:.1}\t{}", self.late * 1000.0, self.name);
        library.write(LATE, &std::iter::once(mine.as_str()).chain(others).take(50).map(|l| format!("{l}\n")).collect::<String>());
    }

    /// Whoever wants it asks anew after a no.
    fn ask(&mut self) {
        if self.way.trouble().is_some() && self.way != Way::Missing {
            self.way = Way::Off;
        }
    }
}

/// What the page has to say. `guess` is how late the browser thinks it is.
/// Returns what the user should hear of it.
pub fn microphone_is(way: Way, name: String, guess: f32, library: &Library) -> Option<String> {
    LINE.with_borrow_mut(|l| {
        l.way = way;
        if way == Way::On {
            let known = library.read(LATE);
            let known = known.lines().filter_map(|k| k.split_once('\t')).find(|k| k.1 == name).and_then(|k| k.0.parse::<f32>().ok());
            (l.late, l.sure) = known.map_or((guess, false), |ms| (ms / 1000.0, true));
            l.name = name;
            l.works = false;
            l.counted = None;
        }
        if matches!(way, Way::Asking | Way::On) {
            return None;
        }
        let measured = std::mem::take(&mut l.measuring) != Measuring::No;
        way.trouble().filter(|_| measured).map(|why| format!("Can’t measure: {why}"))
    })
}

/// Whether anybody wants the microphone, and whether whoever sings wants to
/// be heard by the page itself.
pub fn microphone_wish() -> (bool, bool) {
    LINE.with_borrow(|l| {
        let ear = l.ear.is_some();
        (!l.tapes.is_empty() || ear || l.measuring != Measuring::No, ear && SELF.get() == Myself::Plain)
    })
}

/// It has heard this, from `when` on.
pub fn microphone_heard(when: f64, rate: f32, left: &[f32], right: &[f32]) {
    LINE.with_borrow_mut(|l| {
        let frames = || left.iter().zip(right).map(|(l, r)| [*l, *r]);
        l.rate = rate;
        if l.way != Way::On {
            return;
        }
        l.works |= left.iter().chain(right).any(|x| *x != 0.0);
        for (_, head) in &l.tapes {
            head.put(when - l.late as f64, frames());
        }
        if let Some(ear) = l.ear.as_ref().filter(|_| SELF.get() == Myself::Devices) {
            ear.put(rate, frames());
        }
    });
}

/// The page has heard the speakers howl.
pub fn microphone_howls() {
    LINE.with_borrow(|l| l.ear.iter().for_each(EarSender::howl));
}

/// Find out how late it is.
pub fn measure() {
    LINE.with_borrow_mut(|l| {
        l.ask();
        l.measuring = Measuring::Soon;
    });
}

pub fn is_measuring() -> bool {
    LINE.with_borrow(|l| l.measuring != Measuring::No)
}

/// What the page has to play for that, once.
pub fn chirps() -> Option<Vec<f32>> {
    LINE.with_borrow_mut(|l| {
        if l.measuring != Measuring::Soon {
            return None;
        }
        l.measuring = Measuring::Now;
        Some(chirps::sound(l.rate))
    })
}

/// What came of it. `known`: seconds from the page to the ear, of which the
/// song knows already.
pub fn measured(heard: &[f32], rate: f32, known: f32, library: &Library) -> Result<String, &'static str> {
    LINE.with_borrow_mut(|l| {
        if std::mem::take(&mut l.measuring) != Measuring::Now {
            return Err("The microphone was closed meanwhile");
        }
        let all = chirps::find(heard, rate).ok_or("The chirps didn’t reach the microphone. Turn the speakers up, or hold one side of the headphones to it, and measure again")?;
        l.late = all - known;
        l.sure = true;
        l.remember(library);
        Ok(format!("Measured: {:.0} ms. From now on your takes are moved by that", l.late * 1000.0))
    })
}

/// The microphone for the settings: what it is or why there is none, and how
/// late it is in milliseconds, and whether that is more than a guess.
pub fn microphone() -> (String, Option<(f32, bool)>) {
    LINE.with_borrow(|l| {
        let text = match l.way {
            Way::Off if l.name.is_empty() => "asks when you record".into(),
            Way::Asking => "the browser is asking you".into(),
            Way::On | Way::Off => l.name.clone(),
            Way::Missing => "not in this browser".into(),
            Way::Refused => "the browser doesn’t allow it".into(),
            Way::None => "there is none".into(),
            Way::Busy | Way::Gone => "it doesn’t open now".into(),
        };
        (text, (!l.name.is_empty()).then_some((l.late * 1000.0, l.sure)))
    })
}

/// Takes come so many milliseconds later or sooner than they should.
pub fn nudge(by: f32, library: &Library) {
    LINE.with_borrow_mut(|l| {
        l.late = ((l.late * 1000.0 + by).round() / 1000.0).clamp(-0.2, 1.0);
        l.sure = true;
        l.remember(library);
    });
}

/// What the page finds out about its sound while the microphone is open:
/// seconds to the ear, seconds made ahead, and how many gaps there were.
pub fn sound_is(out: f32, ahead: f32, gaps: u32) {
    LINE.with_borrow_mut(|l| {
        (l.out, l.ahead) = (out, ahead);
        // It counts from the start again when the sound is opened anew.
        match l.counted {
            Some(before) if gaps > before => l.gaps.push(Instant::now()),
            Some(before) if gaps < before => l.gaps.clear(),
            _ => {}
        }
        l.counted = Some(gaps);
        l.gaps.retain(|g| g.elapsed().as_secs() < 60);
    });
}

/// All of that together, once there was a microphone.
pub fn delay() -> Option<Delay> {
    LINE.with_borrow(|l| {
        let devices = SELF.get() == Myself::Devices;
        let gaps = l.gaps.iter().filter(|g| g.elapsed().as_secs() < 60).count();
        l.counted.map(|_| Delay { out: l.out, late: l.late, sure: l.sure, ahead: l.ahead, devices, gaps })
    })
}

/// How somebody hears themselves in a browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Myself {
    /// By the page, as they are.
    Plain,
    /// Through the devices of the track, which takes a tenth of a second.
    Devices,
}

impl Myself {
    const FILE: &str = "myself.txt";
    pub const ALL: [(Myself, &str); 2] = [(Myself::Plain, "Plain"), (Myself::Devices, "With devices")];

    pub fn wanted(library: &Library) -> Self {
        let name = library.read(Self::FILE);
        let now = Self::ALL.iter().find(|m| m.1 == name.trim()).map_or(Myself::Plain, |m| m.0);
        SELF.set(now);
        now
    }

    pub fn want(self, library: &Library) {
        SELF.set(self);
        if let Some((_, name)) = Self::ALL.iter().find(|m| m.0 == self) {
            library.write(Self::FILE, name);
        }
    }
}

/// Its place in the line, until it is dropped.
struct Plug(u64);

impl Drop for Plug {
    fn drop(&mut self) {
        LINE.with_borrow_mut(|l| l.tapes.retain(|t| t.0 != self.0));
    }
}

/// Whoever has one wants it: the page then asks for it.
pub struct Microphone {
    pub tape: Tape,
    _plug: Plug,
}

impl Microphone {
    /// Hears nothing before it [`Self::is_ready`].
    pub fn open() -> Result<Microphone> {
        LINE.with_borrow_mut(|l| {
            l.ask();
            if let Some(why) = l.way.trouble() {
                bail!(why);
            }
            // Known when it is ready, and whoever waited opens another one.
            let tape = Tape::new(if l.way == Way::On { l.rate } else { RATE.get() });
            l.count += 1;
            l.tapes.push((l.count, tape.head.clone()));
            Ok(Microphone { tape, _plug: Plug(l.count) })
        })
    }

    pub fn is_ready(&self) -> bool {
        LINE.with_borrow(|l| l.way == Way::On)
    }

    /// Why it won't be.
    pub fn trouble(&self) -> Option<&'static str> {
        LINE.with_borrow(|l| l.way.trouble())
    }

    pub fn is_gone(&self) -> bool {
        !self.is_ready()
    }

    pub fn finish(self) -> Heard {
        self.tape.finish()
    }
}

/// Whoever sings is heard while this exists: see [`Myself`].
pub struct Ears(());

impl Ears {
    pub fn open(to: EarSender, library: &Library) -> Result<Ears> {
        Myself::wanted(library);
        LINE.with_borrow_mut(|l| {
            l.ask();
            if let Some(why) = l.way.trouble() {
                bail!(why);
            }
            l.ear = Some(to);
            l.works = false;
            Ok(Ears(()))
        })
    }

    pub fn trouble(&self) -> Option<&'static str> {
        LINE.with_borrow(|l| l.way.trouble())
    }

    pub fn is_gone(&self) -> bool {
        self.trouble().is_some()
    }

    pub fn is_deaf(&self) -> bool {
        LINE.with_borrow(|l| l.way == Way::On && !l.works)
    }
}

impl Drop for Ears {
    fn drop(&mut self) {
        LINE.with_borrow_mut(|l| l.ear = None);
    }
}

/// Keyboards and controllers, where the browser has them and the user wants
/// them. The page tells what happens; asking is up to it, too.
pub struct Midi {
    live: RefCell<LiveSender>,
    sockets: Sockets,
    news: Vec<Plugs>,
    pub names: Vec<String>,
    access: Access,
    /// What the user has just wished for.
    wish: Option<bool>,
    /// Somebody has pressed the button, and wants to hear what came of it.
    asked: bool,
}

impl Midi {
    const FILE: &str = "midi.txt";

    pub fn open(live: LiveSender, hub: Arc<Hub>) -> Midi {
        let live = RefCell::new(live);
        Midi { live, sockets: Sockets::new(hub), news: Vec::new(), names: Vec::new(), access: Access::Missing, wish: None, asked: false }
    }

    pub fn aim(&self, live: LiveSender) {
        *self.live.borrow_mut() = live;
    }

    pub fn news(&mut self) -> Vec<Plugs> {
        std::mem::take(&mut self.news)
    }

    pub fn access(&self) -> Access {
        self.access
    }

    /// The user has allowed it once before.
    pub fn remembered(library: &Library) -> bool {
        library.read(Self::FILE).trim() == "on"
    }

    /// Ask the browser for them, or do without from now on.
    pub fn want(&mut self, on: bool, library: &Library) {
        library.write(Self::FILE, if on { "on" } else { "off" });
        self.access = if on { Access::Asking } else { Access::Off };
        (self.wish, self.asked) = (Some(on), on);
    }

    /// For the page, once.
    pub fn wish(&mut self) -> Option<bool> {
        self.wish.take()
    }

    /// What the browser has said.
    pub fn answer(&mut self, access: Access) {
        self.access = access;
    }

    /// These are connected now, by id and name.
    pub fn plugged(&mut self, there: &[(String, String)]) {
        let live = self.live.get_mut();
        let mut plugs = self.sockets.look(there, |e| {
            live.send(e);
        });
        self.names.clone_from(&plugs.names);
        if !std::mem::replace(&mut self.asked, true) {
            // They have been there all the time.
            plugs.came.clear();
        }
        self.news.push(plugs);
    }

    pub fn hear(&mut self, id: &str, msg: &[u8]) {
        let live = self.live.get_mut();
        self.sockets.hear(id, msg, |e| {
            live.send(e);
        });
    }
}
