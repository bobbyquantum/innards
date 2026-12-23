//! Sound in a browser. The page asks for it piece by piece ([`fill`]) and
//! hands it to its audio thread; there is no sound card to look after. Where
//! the browser has threads with shared memory, one of its own calls
//! [`fill`] and everything beside it, and others help the engine.

use std::cell::{Cell, RefCell};

use anyhow::{Result, bail};
use crossbeam_queue::SegQueue;
use innards_song::{AudioSide, EarSender, LiveSender, MAX_FRAMES, Studio};

use crate::library::Library;
use crate::tape::{Heard, Tape};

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

/// Not in a browser yet.
pub struct Microphone {
    pub tape: Tape,
}

impl Microphone {
    pub fn open() -> Result<Microphone> {
        bail!("in a browser, innards can't hear a microphone yet. Drop a WAV file onto the track instead");
    }

    pub fn is_gone(&self) -> bool {
        false
    }

    pub fn finish(self) -> Heard {
        self.tape.finish()
    }
}

/// Not in a browser yet.
pub struct Ears;

impl Ears {
    pub fn open(_: EarSender) -> Result<Ears> {
        bail!("in a browser, innards can't hear a microphone yet");
    }
    pub fn is_gone(&self) -> bool {
        false
    }
    pub fn is_deaf(&self) -> bool {
        false
    }
}

/// Not in a browser yet.
pub struct Midi {
    pub names: Vec<String>,
}

/// What was plugged in or out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plugs {
    pub names: Vec<String>,
    pub came: Vec<String>,
    pub gone: Vec<String>,
}

impl Midi {
    pub fn open(_: LiveSender) -> Midi {
        Midi { names: Vec::new() }
    }

    pub fn aim(&self, _: LiveSender) {}

    pub fn news(&mut self) -> Vec<Plugs> {
        Vec::new()
    }
}
