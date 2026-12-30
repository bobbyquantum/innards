//! One instrument, split between two threads like everything that sounds:
//! [`Desk`] for whoever turns knobs and picks presets, [`Hands`] for the
//! thread that makes sound. [`Panel`] is between them and never makes
//! anybody wait.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crossbeam_queue::ArrayQueue;
use innards_devices::Preset;
use innards_engine::{Clock, CompileOptions, Engine, Event, Host, ParamSpec, Patch, Timed, VoiceMode};
use innards_song::Flush;
use innards_song::pedal::Pedal;
use serde::{Deserialize, Serialize};

/// Notes and turns of knobs that can wait for one buffer.
const WAITING: usize = 4096;
/// Messages that can wait for a picture of what is played.
const SEEN: usize = 1024;
/// Everybody lets go of all keys.
const NO_KEYS: ([u8; 3], usize) = ([0xb0, 123, 0], 3);

/// A knob as other programs see it.
pub struct Knob {
    /// Made from the name, so that it stays the same when others come or go:
    /// songs in other programs know a knob by this.
    pub id: u32,
    pub spec: ParamSpec,
    /// Index into [`Kind::sections`].
    pub section: Option<usize>,
}

/// What there is to know about an instrument before it plays.
pub struct Kind {
    /// Its id in innards.
    pub device: &'static str,
    pub patch: Arc<Patch>,
    /// In the order of the front panel.
    pub knobs: Vec<Knob>,
    pub sections: Vec<String>,
    pub presets: Vec<Preset>,
    pub voice: VoiceMode,
    pub latency: usize,
    /// Seconds.
    pub tail: f32,
}

/// FNV-1a.
fn number(name: &str) -> u32 {
    name.bytes().fold(0x811c_9dc5, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

impl Kind {
    pub fn new(device: &'static str, sample_rate: f32) -> Result<Kind, String> {
        let def = innards_devices::find(device).ok_or("no such instrument")?;
        let patch = innards_devices::patch(device).ok_or("no such instrument")?;
        let voice = patch.meta.voice.unwrap_or_default();
        let (host, _) = Host::new(&patch, CompileOptions::new(sample_rate, 1), voice).map_err(|e| e.0)?;
        let meta = &patch.meta.sections;
        let place = |name: &str| {
            let of = |s: &innards_engine::Section| s.params.iter().position(|p| p == name);
            meta.iter().enumerate().find_map(|(i, s)| Some((i, of(s)?)))
        };
        let mut knobs: Vec<Knob> = (host.info().params.iter())
            .map(|p| Knob { id: number(&p.spec.name), section: place(&p.spec.name).map(|x| x.0), spec: p.spec.clone() })
            .collect();
        knobs.sort_by_key(|k| (place(&k.spec.name).unwrap_or((usize::MAX, 0)), k.spec.name.clone()));
        let (latency, tail) = (host.latency(), host.info().doze);
        let sections = meta.iter().map(|s| s.title.clone()).collect();
        Ok(Kind { device, knobs, sections, presets: (def.presets)(), voice, latency, tail, patch })
    }

    pub fn knob(&self, id: u32) -> Option<usize> {
        self.knobs.iter().position(|k| k.id == id)
    }

    fn named(&self, name: &str) -> Option<usize> {
        self.knobs.iter().position(|k| k.spec.name == name)
    }
}

/// Something to do at a frame of the next buffer.
#[derive(Clone, Copy, Debug)]
enum Said {
    Midi([u8; 3], u8),
    Knob(u32, f32),
}

/// Where the knobs stand, and what was played since the last buffer. Any
/// thread may use it at any time.
pub struct Panel {
    values: Box<[AtomicU32]>,
    said: ArrayQueue<(u32, Said)>,
    /// All knobs were set at once: what was said about them no longer counts.
    all: AtomicBool,
    /// More was played than fits, so nobody knows which keys are still down.
    lost: AtomicBool,
    /// The same messages once more for somebody who watches, if anybody does.
    seen: ArrayQueue<([u8; 3], usize)>,
    watched: AtomicBool,
    missed: AtomicBool,
}

impl Panel {
    fn new(kind: &Kind) -> Panel {
        Panel {
            values: kind.knobs.iter().map(|k| AtomicU32::new(k.spec.default.to_bits())).collect(),
            said: ArrayQueue::new(WAITING),
            all: AtomicBool::new(true),
            lost: AtomicBool::new(false),
            seen: ArrayQueue::new(SEEN),
            watched: AtomicBool::new(false),
            missed: AtomicBool::new(false),
        }
    }

    pub fn value(&self, knob: usize) -> f32 {
        f32::from_bits(self.values[knob].load(Ordering::Relaxed))
    }

    /// `value` must be one that the knob can have.
    pub fn turn(&self, knob: usize, value: f32, frame: u32) {
        self.values[knob].store(value.to_bits(), Ordering::Release);
        if self.said.push((frame, Said::Knob(knob as u32, value))).is_err() {
            self.all.store(true, Ordering::Release);
        }
    }

    /// One message, up to three bytes long.
    pub fn midi(&self, msg: &[u8], frame: u32) {
        let mut bytes = [0; 3];
        let n = msg.len().min(3);
        bytes[..n].copy_from_slice(&msg[..n]);
        if self.said.push((frame, Said::Midi(bytes, n as u8))).is_err() {
            self.lost.store(true, Ordering::Release);
        }
        self.show((bytes, n));
    }

    fn show(&self, msg: ([u8; 3], usize)) {
        if self.watched.load(Ordering::Relaxed) && self.seen.push(msg).is_err() {
            self.missed.store(true, Ordering::Release);
        }
    }

    /// From now on, or no longer, [`Self::heard`] tells what is played.
    pub fn watch(&self, on: bool) {
        self.watched.store(on, Ordering::Relaxed);
        while self.seen.pop().is_some() {}
    }

    /// The next message that was played, and how long it is.
    pub fn heard(&self) -> Option<([u8; 3], usize)> {
        if self.missed.swap(false, Ordering::AcqRel) {
            while self.seen.pop().is_some() {}
            return Some(NO_KEYS);
        }
        self.seen.pop()
    }
}

/// A value that this knob can have.
pub fn fitting(spec: &ParamSpec, v: f32) -> Option<f32> {
    let v = v.is_finite().then(|| v.clamp(spec.min, spec.max))?;
    Some(if spec.is_stepped() { v.round() } else { v })
}

/// What a song in another program keeps of the instrument.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// The innards that wrote it.
    pub innards: String,
    pub device: String,
    pub preset: Option<String>,
    pub voice: VoiceMode,
    /// All of them, also those at their default: that may change one day.
    pub knobs: BTreeMap<String, f32>,
}

pub struct Desk {
    pub kind: Arc<Kind>,
    pub panel: Arc<Panel>,
    pub voice: VoiceMode,
    pub preset: Option<String>,
    host: Option<Host>,
}

impl Desk {
    pub fn new(kind: Arc<Kind>) -> Desk {
        let panel = Arc::new(Panel::new(&kind));
        Desk { voice: kind.voice, panel, preset: None, host: None, kind }
    }

    /// Get ready to play at this rate.
    pub fn start(&mut self, sample_rate: f32) -> Result<Hands, String> {
        let options = CompileOptions::new(sample_rate, 1);
        let (host, mut engine) = Host::new(&self.kind.patch, options, self.voice).map_err(|e| e.0)?;
        engine.protect();
        let slots = self.kind.knobs.iter().map(|k| host.slot(&k.spec.name).unwrap_or(u32::MAX)).collect();
        while self.panel.said.pop().is_some() {}
        self.panel.all.store(true, Ordering::Release);
        self.host = Some(host);
        Ok(Hands {
            engine,
            slots,
            panel: self.panel.clone(),
            pedal: Pedal::default(),
            said: Vec::with_capacity(WAITING),
            events: Vec::with_capacity(WAITING + 256),
            sample_rate,
        })
    }

    pub fn stop(&mut self) {
        self.host = None;
        self.panel.show(NO_KEYS);
    }

    /// How notes share the instrument.
    pub fn set_voice(&mut self, voice: VoiceMode) {
        self.voice = voice;
        if let Some(h) = &mut self.host
            && h.voice_mode() != voice
        {
            // It was compiled before, and still is if this fails.
            let _ = h.set_voice_mode(&self.kind.patch, voice);
        }
    }

    /// Samples by which it is late.
    pub fn latency(&self) -> usize {
        self.host.as_ref().map_or(self.kind.latency, Host::latency)
    }

    /// False if so many changes wait for the sound that it has to take them
    /// first; see [`Hands::catch_up`].
    pub fn is_free(&self) -> bool {
        self.host.as_ref().is_none_or(|h| !h.is_busy())
    }

    fn set_all(&mut self, voice: VoiceMode, value: impl Fn(&ParamSpec) -> Option<f32>) {
        for (k, at) in self.kind.knobs.iter().zip(&self.panel.values) {
            let v = value(&k.spec).and_then(|v| fitting(&k.spec, v)).unwrap_or(k.spec.default);
            at.store(v.to_bits(), Ordering::Relaxed);
        }
        self.panel.all.store(true, Ordering::Release);
        self.set_voice(voice);
    }

    pub fn load_preset(&mut self, i: usize) -> bool {
        let kind = self.kind.clone();
        let Some(p) = kind.presets.get(i) else { return false };
        self.set_all(p.voice.unwrap_or(kind.voice), |s| p.params.iter().find(|x| x.0 == s.name).map(|x| x.1));
        self.preset = Some(p.name.into());
        true
    }

    pub fn save(&self) -> String {
        let knobs = self.kind.knobs.iter().enumerate();
        let state = State {
            innards: env!("CARGO_PKG_VERSION").into(),
            device: self.kind.device.into(),
            preset: self.preset.clone(),
            voice: self.voice,
            knobs: knobs.map(|(i, k)| (k.spec.name.clone(), self.panel.value(i))).collect(),
        };
        ron::to_string(&state).unwrap_or_default()
    }

    /// Knobs that aren't mentioned go to their default, and those that don't
    /// exist any more are passed over.
    pub fn restore(&mut self, text: &str) -> Result<(), String> {
        let s: State = ron::from_str(text).map_err(|e| e.to_string())?;
        if s.device != self.kind.device {
            return Err(format!("this is “{}”, not “{}”", s.device, self.kind.device));
        }
        let or = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        let voice = VoiceMode {
            voices: s.voice.voices.clamp(1, 32),
            unison: s.voice.unison.clamp(1, 8),
            detune: or(s.voice.detune, 0.0, 1200.0, 0.0),
            glide: or(s.voice.glide, 0.0, 60.0, 0.0),
            legato: s.voice.legato,
        };
        self.set_all(voice, |k| s.knobs.get(&k.name).copied());
        self.preset = s.preset;
        Ok(())
    }

    /// Which of the kind's presets is on, by number.
    pub fn preset_number(&self) -> Option<usize> {
        self.kind.presets.iter().position(|p| Some(p.name) == self.preset.as_deref())
    }

    /// A knob by its name in innards.
    pub fn knob(&self, name: &str) -> Option<usize> {
        self.kind.named(name)
    }
}

/// The part that makes sound. It never allocates and never waits.
pub struct Hands {
    engine: Engine,
    /// Per knob, where the engine keeps it.
    slots: Vec<u32>,
    panel: Arc<Panel>,
    pedal: Pedal,
    said: Vec<(u32, Said)>,
    events: Vec<Timed>,
    sample_rate: f32,
}

impl Hands {
    /// Fill both sides, which are equally long.
    pub fn play(&mut self, clock: &Clock, left: &mut [f32], right: &mut [f32]) {
        let _flush = Flush::on();
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        let all = self.panel.all.swap(false, Ordering::AcqRel);
        if all {
            for (slot, v) in self.slots.iter().zip(&self.panel.values) {
                self.engine.automate(*slot, f32::from_bits(v.load(Ordering::Relaxed)));
            }
        }
        self.said.clear();
        // No more than were there at first: somebody may be adding to it.
        for _ in 0..self.panel.said.len().min(WAITING) {
            let Some((at, what)) = self.panel.said.pop() else { break };
            if !(all && matches!(what, Said::Knob(..))) {
                self.said.push((at.min(frames as u32 - 1), what));
            }
        }
        // Mostly in order already, and `sort_by_key` would allocate.
        for i in 1..self.said.len() {
            let mut j = i;
            while j > 0 && self.said[j - 1].0 > self.said[j].0 {
                self.said.swap(j - 1, j);
                j -= 1;
            }
        }
        self.events.clear();
        if self.panel.lost.swap(false, Ordering::AcqRel) {
            self.pedal = Pedal::default();
            self.events.push(Timed { frame: 0, event: Event::AllNotesOff });
        }

        // A knob takes effect where it was turned, so the buffer is played in
        // parts that begin there.
        let mut from = 0;
        for i in 0..self.said.len() {
            let (at, what) = self.said[i];
            match what {
                Said::Knob(k, v) => {
                    if at as usize > from {
                        self.part(clock, from, at as usize, left, right);
                        from = at as usize;
                    }
                    if let Some(slot) = self.slots.get(k as usize) {
                        self.engine.automate(*slot, v);
                    }
                }
                Said::Midi(msg, n) => {
                    let events = &mut self.events;
                    self.pedal.follow(&msg[..n as usize], |event| {
                        if events.len() < events.capacity() {
                            events.push(Timed { frame: at - from as u32, event });
                        }
                    });
                }
            }
        }
        self.part(clock, from, frames, left, right);
    }

    fn part(&mut self, clock: &Clock, from: usize, to: usize, left: &mut [f32], right: &mut [f32]) {
        let beat = clock.beat + if clock.playing { from as f64 * clock.bpm as f64 / 60.0 / self.sample_rate as f64 } else { 0.0 };
        let (l, r) = (&mut left[from..to], &mut right[from..to]);
        self.engine.process(&Clock { beat, ..*clock }, &[], &self.events, &mut [l, r]);
        self.events.clear();
    }

    pub fn is_silent(&self) -> bool {
        self.engine.asleep()
    }

    /// Take changes that wait without playing anything.
    pub fn catch_up(&mut self) {
        self.engine.process(&Clock::default(), &[], &[], &mut []);
    }

    /// Stop everything that sounds, at once.
    pub fn reset(&mut self) {
        while self.panel.said.pop().is_some() {}
        self.panel.show(NO_KEYS);
        // Turns of knobs were among them.
        self.panel.all.store(true, Ordering::Release);
        self.pedal = Pedal::default();
        self.engine.reset();
    }
}
