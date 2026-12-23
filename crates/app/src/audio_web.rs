//! Sound in a browser. The page asks for it piece by piece ([`fill`]) and
//! hands it to its audio thread; there is no sound card to look after.

use std::cell::{Cell, RefCell};

use anyhow::{Result, bail};
use innards_song::{AudioSide, EarSender, LiveSender, MAX_FRAMES, Studio};

use crate::tape::{Heard, Tape};

thread_local! {
    /// The page's sample rate; known before the program starts.
    static RATE: Cell<f32> = const { Cell::new(48_000.0) };
    static PLAYING: RefCell<Option<AudioSide>> = const { RefCell::new(None) };
}

pub fn set_sample_rate(hz: f32) {
    RATE.set(hz);
}

/// The next piece of sound, of any length. `now` and `heard` tell when it is
/// made and when it will be heard, in seconds on the page's audio clock.
pub fn fill(now: f64, heard: f64, left: &mut [f32], right: &mut [f32]) {
    PLAYING.with_borrow_mut(|a| match a {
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
        let (studio, mut audio) = Studio::new(RATE.get(), 0);
        audio.go_live();
        PLAYING.set(Some(audio));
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
