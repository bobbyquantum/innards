//! One instrument, split between two threads like everything that sounds:
//! [`Desk`] for whoever turns knobs and picks presets, [`Hands`] for the
//! thread that makes sound. [`Panel`] is between them and never makes
//! anybody wait.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crossbeam_queue::ArrayQueue;
use innards::desk::spares::SPARES;
use innards_devices::Preset;
use innards_dsp::SamplePool;
use innards_engine::{Clock, CompileOptions, Engine, Event, Host, ParamSpec, Patch, Timed, VoiceMode};
use innards_song::pack::mentioned;
use innards_song::pedal::Pedal;
use innards_song::{Device, Flush, Project, TrackKind, file, param_specs, silent_patch};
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
    /// Sounds that it came with.
    pub samples: SamplePool,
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
        let (mut names, mut samples) = (Vec::new(), SamplePool::default());
        mentioned(&patch, &mut names);
        for n in names {
            if let Some(s) = innards_content::factory::get(&n) {
                samples.insert(n, s);
            }
        }
        let options = CompileOptions { samples: samples.clone(), ..CompileOptions::new(sample_rate, 1) };
        let (host, _) = Host::new(&patch, options, voice).map_err(|e| e.0)?;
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
        Ok(Kind { device, samples, knobs, sections, presets: (def.presets)(), voice, latency, tail, patch })
    }

    pub fn knob(&self, id: u32) -> Option<usize> {
        self.knobs.iter().position(|k| k.id == id)
    }

    fn named(&self, name: &str) -> Option<usize> {
        self.knobs.iter().position(|k| k.spec.name == name)
    }
}

/// What somebody made of the wiring. It is never changed, only replaced.
#[derive(Clone)]
pub struct Inside {
    pub patch: Arc<Patch>,
    /// Knobs that the instrument didn't come with, where somebody turned them.
    pub knobs: BTreeMap<String, f32>,
    /// What each of the spare knobs turns, by name.
    pub spares: Vec<Option<String>>,
    /// Sounds that the wiring plays.
    pub samples: SamplePool,
}

impl Inside {
    pub fn stock(kind: &Kind) -> Self {
        Self { patch: kind.patch.clone(), knobs: BTreeMap::new(), spares: vec![None; SPARES], samples: kind.samples.clone() }
    }

    /// Nothing to tell apart. Where a spare knob is in charge it counts, and
    /// not what is written here.
    pub fn is_same(&self, other: &Inside) -> bool {
        let free = |i: &Inside| -> Vec<(String, f32)> {
            i.knobs.iter().filter(|k| !i.spares.iter().flatten().any(|n| n == k.0)).map(|k| (k.0.clone(), *k.1)).collect()
        };
        Arc::ptr_eq(&self.patch, &other.patch) && self.samples.same(&other.samples) && self.spares == other.spares && free(self) == free(other)
    }

    /// The knobs of the wiring that the instrument didn't come with.
    fn added(&self, kind: &Kind) -> Vec<ParamSpec> {
        param_specs(&self.patch).into_iter().filter(|s| kind.named(&s.name).is_none()).collect()
    }

    fn value(&self, spec: &ParamSpec) -> f32 {
        self.knobs.get(&spec.name).and_then(|v| fitting(spec, *v)).unwrap_or(spec.default)
    }
}

/// Where the engine keeps what the knobs turn: first those of the kind, then
/// the spare ones, which count from 0 to 1.
#[derive(Default)]
struct Table(Vec<Option<(u32, Option<ParamSpec>)>>);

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
    /// A new table for the thread that makes sound, and old ones on their way
    /// back: it neither makes nor drops any.
    table: ArrayQueue<Box<Table>>,
    used: ArrayQueue<Box<Table>>,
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
            values: kind.knobs.iter().map(|k| k.spec.default).chain([0.0; SPARES]).map(|v| AtomicU32::new(v.to_bits())).collect(),
            said: ArrayQueue::new(WAITING),
            all: AtomicBool::new(true),
            table: ArrayQueue::new(1),
            used: ArrayQueue::new(4),
            lost: AtomicBool::new(false),
            seen: ArrayQueue::new(SEEN),
            watched: AtomicBool::new(false),
            missed: AtomicBool::new(false),
        }
    }

    /// The spare knobs come after all others.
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
    /// What the spare knobs turn.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spares: Vec<Option<String>>,
}

/// After the text comes the wiring, if it isn't the stock one: a song with
/// nothing else in it. No text has a letter like this.
const BEHIND: u8 = 0;

pub struct Desk {
    pub kind: Arc<Kind>,
    pub panel: Arc<Panel>,
    pub voice: VoiceMode,
    pub preset: Option<String>,
    inside: Arc<Inside>,
    /// The wiring to be heard, if not the one inside.
    heard: Option<Arc<Patch>>,
    /// The last one that could be compiled, and by how much it is late.
    works: Arc<Patch>,
    late: usize,
    /// What a song keeps of the wiring. `None`: to be written again.
    packed: Option<Vec<u8>>,
    /// Something that whoever looks at it should know.
    pub trouble: Option<String>,
    host: Option<Host>,
}

impl Desk {
    pub fn new(kind: Arc<Kind>) -> Desk {
        let panel = Arc::new(Panel::new(&kind));
        Desk {
            voice: kind.voice,
            panel,
            preset: None,
            inside: Arc::new(Inside::stock(&kind)),
            heard: None,
            works: kind.patch.clone(),
            late: kind.latency,
            packed: None,
            trouble: None,
            host: None,
            kind,
        }
    }

    /// Get ready to play at this rate.
    pub fn start(&mut self, sample_rate: f32) -> Result<Hands, String> {
        let (host, mut engine) = self.compile(sample_rate)?;
        engine.protect();
        self.host = Some(host);
        while self.panel.said.pop().is_some() {}
        self.tell();
        Ok(Hands {
            engine,
            table: Box::default(),
            panel: self.panel.clone(),
            pedal: Pedal::default(),
            said: Vec::with_capacity(WAITING),
            events: Vec::with_capacity(WAITING + 256),
            sample_rate,
        })
    }

    /// What is heard, or else the last that worked, or else nothing.
    fn compile(&mut self, sample_rate: f32) -> Result<(Host, Engine), String> {
        let mut options = CompileOptions::new(sample_rate, 1);
        options.samples = self.inside.samples.clone();
        let mut why = String::new();
        for p in [self.wanted(), self.works.clone(), silent_patch()] {
            match Host::new(&p, options.clone(), self.voice) {
                Ok(made) => {
                    (self.works, self.late) = (p, made.0.latency());
                    return Ok(made);
                }
                Err(e) => why = e.0,
            }
        }
        Err(why)
    }

    fn wanted(&self) -> Arc<Patch> {
        self.heard.as_ref().unwrap_or(&self.inside.patch).clone()
    }

    /// Set the knobs that the instrument didn't come with, and let the sound
    /// know where all of them are.
    fn tell(&mut self) {
        let Some(host) = &self.host else { return };
        let added = self.inside.added(&self.kind);
        for s in &added {
            host.set_param(&s.name, self.inside.value(s));
        }
        let ours = self.kind.knobs.iter().map(|k| Some((host.slot(&k.spec.name)?, None)));
        let spare = self.inside.spares.iter().map(|n| {
            let spec = added.iter().find(|s| Some(&s.name) == n.as_ref())?;
            Some((host.slot(&spec.name)?, Some(spec.clone())))
        });
        while self.panel.used.pop().is_some() {}
        self.panel.table.force_push(Box::new(Table(ours.chain(spare).collect())));
        self.panel.all.store(true, Ordering::Release);
    }

    pub fn inside(&self) -> &Arc<Inside> {
        &self.inside
    }

    /// Another wiring is heard in place of the one inside.
    pub fn listens(&self) -> bool {
        self.heard.is_some()
    }

    /// What a spare knob turns.
    pub fn spare(&self, i: usize) -> Option<ParamSpec> {
        let name = self.inside.spares.get(i)?.as_ref()?;
        param_specs(&self.inside.patch).into_iter().find(|s| s.name == *name)
    }

    /// Change the wiring while it plays. `heard` is another one to play in its
    /// place for now. The last one that worked goes on where the new one
    /// can't. False if too much is waiting already: try again later.
    pub fn rewire(&mut self, inside: Arc<Inside>, heard: Option<Arc<Patch>>) -> bool {
        if !self.is_free() {
            return false;
        }
        let old = std::mem::replace(&mut self.inside, inside);
        let (before, new) = (self.heard.as_ref().unwrap_or(&old.patch).clone(), &self.inside);
        self.heard = heard;
        // Spare knobs that turn something else now begin where that is.
        for (i, name) in new.spares.iter().enumerate().filter(|(i, n)| old.spares.get(*i) != Some(n)) {
            let x = name.as_ref().and_then(|_| self.spare(i)).map_or(0.0, |s| s.to_unit(self.inside.value(&s)));
            self.panel.values[self.kind.knobs.len() + i].store(x.to_bits(), Ordering::Relaxed);
        }
        if !Arc::ptr_eq(&old.patch, &new.patch) || !old.samples.same(&new.samples) {
            self.packed = None;
        }
        let wanted = self.wanted();
        let mut names = Vec::new();
        mentioned(&wanted, &mut names);
        let other = |n: &String| match (old.samples.get(n), self.inside.samples.get(n)) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            (a, b) => a.is_some() != b.is_some(),
        };
        let sounds = names.iter().any(other);
        if let Some(host) = &mut self.host {
            host.set_samples(self.inside.samples.clone(), sounds);
            if (sounds || !Arc::ptr_eq(&before, &wanted)) && host.load_as(&wanted, self.voice).is_ok() {
                (self.works, self.late) = (wanted, host.latency());
            }
            self.tell();
        } else if sounds || !Arc::ptr_eq(&before, &wanted) {
            // Only to know how late it is, and whether it works at all.
            let _ = self.compile(48_000.0);
        }
        true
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
            let _ = h.set_voice_mode(&self.works, voice);
        }
    }

    /// Samples by which it is late.
    pub fn latency(&self) -> usize {
        self.late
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
        // It knows nothing of what somebody added.
        if !self.inside.knobs.is_empty() || self.inside.spares.iter().any(Option::is_some) {
            self.inside = Arc::new(Inside { knobs: BTreeMap::new(), ..(*self.inside).clone() });
            self.rest_spares();
            self.tell();
        }
        true
    }

    /// The spare knobs go where the wiring has what they turn.
    fn rest_spares(&self) {
        for i in 0..SPARES {
            let x = self.spare(i).map_or(0.0, |s| s.to_unit(self.inside.value(&s)));
            self.panel.values[self.kind.knobs.len() + i].store(x.to_bits(), Ordering::Relaxed);
        }
    }

    /// The knobs that somebody added, as they are at the moment.
    fn added(&self) -> BTreeMap<String, f32> {
        let mut all = self.inside.knobs.clone();
        for i in 0..SPARES {
            if let Some(s) = self.spare(i) {
                let v = s.from_unit(self.panel.value(self.kind.knobs.len() + i));
                all.insert(s.name, v);
            }
        }
        all
    }

    /// What a song keeps of the wiring; nothing if it is the stock one.
    fn wiring(&mut self) -> &[u8] {
        if self.packed.is_none() {
            let mut names = Vec::new();
            mentioned(&self.inside.patch, &mut names);
            let mut p = Project::new(self.kind.device, 120.0);
            for n in names {
                if let Some(s) = self.inside.samples.get(&n) {
                    p.samples.insert(n.clone(), s.clone());
                }
            }
            let track = p.add_track(self.kind.device, TrackKind::Instrument, self.kind.patch.meta.hue);
            let device = p.fresh_id();
            if let Some(t) = p.track_mut(track) {
                t.instrument = Some(Device::new(device, self.inside.patch.clone()));
            }
            let stock = Arc::ptr_eq(&self.inside.patch, &self.kind.patch);
            self.packed = Some(if stock { Vec::new() } else { file::pack(&p).unwrap_or_default() });
        }
        self.packed.as_deref().unwrap_or_default()
    }

    pub fn save(&mut self) -> Vec<u8> {
        let mut all = self.text().into_bytes();
        let wiring = self.wiring();
        if !wiring.is_empty() {
            all.push(BEHIND);
            all.extend_from_slice(wiring);
        }
        all
    }

    fn text(&self) -> String {
        let knobs = self.kind.knobs.iter().enumerate();
        let mut added = self.added();
        let state = State {
            innards: env!("CARGO_PKG_VERSION").into(),
            device: self.kind.device.into(),
            preset: self.preset.clone(),
            voice: self.voice,
            knobs: {
                added.extend(knobs.map(|(i, k)| (k.spec.name.clone(), self.panel.value(i))));
                added
            },
            spares: if self.inside.spares.iter().any(Option::is_some) { self.inside.spares.clone() } else { Vec::new() },
        };
        ron::to_string(&state).unwrap_or_default()
    }

    /// Knobs that aren't mentioned go to their default, and those that don't
    /// exist any more are passed over.
    pub fn restore(&mut self, kept: &[u8]) -> Result<(), String> {
        let (text, wiring) = match kept.iter().position(|b| *b == BEHIND) {
            Some(i) => (&kept[..i], &kept[i + 1..]),
            None => (kept, &[][..]),
        };
        let text = std::str::from_utf8(text).map_err(|e| e.to_string())?;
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
        self.unpack(wiring, &s);
        self.set_all(voice, |k| s.knobs.get(&k.name).copied());
        self.preset = s.preset;
        Ok(())
    }

    fn unpack(&mut self, wiring: &[u8], s: &State) {
        // Mostly it is about knobs only: other programs undo that way, too.
        let (mut patch, mut samples) = (self.inside.patch.clone(), self.inside.samples.clone());
        let mut lost = false;
        if self.wiring() != wiring {
            (patch, samples) = (self.kind.patch.clone(), self.kind.samples.clone());
            if !wiring.is_empty() {
                match read_wiring(wiring) {
                    Ok(w) => (patch, samples) = w,
                    Err(e) => {
                        let text = "The wiring that was saved here can't be read";
                        self.trouble = Some(format!("{text}: {e}. You hear the instrument as it came. What was saved stays in there until you change the wiring."));
                        lost = true;
                    }
                }
            }
        }
        let mut spares: Vec<Option<String>> = s.spares.iter().take(SPARES).cloned().collect();
        spares.resize(SPARES, None);
        let mut new = Inside { patch, samples, spares, knobs: BTreeMap::new() };
        new.knobs = new.added(&self.kind).iter().filter_map(|k| Some((k.name.clone(), fitting(k, *s.knobs.get(&k.name)?)?))).collect();
        let same = !lost && new.is_same(&self.inside) && self.heard.is_none();
        if !same {
            // Whoever calls has made room for it.
            self.rewire(Arc::new(new), None);
            self.packed = Some(wiring.to_vec());
        } else {
            self.inside = Arc::new(new);
        }
        self.rest_spares();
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

/// The wiring that [`Desk::save`] wrote, and its sounds. It may come from
/// anywhere, and is looked through like any song.
fn read_wiring(song: &[u8]) -> Result<(Arc<Patch>, SamplePool), String> {
    let p = file::unpack(song, innards_content::factory::get)?;
    let d = p.tracks.iter().find_map(|t| t.instrument.as_ref()).ok_or("there is none in it")?;
    Ok((d.patch.clone(), p.samples.clone()))
}

/// The part that makes sound. It never allocates and never waits.
pub struct Hands {
    engine: Engine,
    table: Box<Table>,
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
            // The knobs of a new wiring may be at other places.
            self.engine.take_in();
            self.look_up();
            for i in 0..self.table.0.len().min(self.panel.values.len()) {
                self.turn(i, self.panel.value(i));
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
                    self.turn(k as usize, v);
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

    /// Take the new table, if there is one.
    fn look_up(&mut self) {
        let Some(new) = self.panel.table.pop() else { return };
        let old = std::mem::replace(&mut self.table, new);
        // What nobody turns from now on goes back to its own knob.
        for (slot, _) in old.0.iter().flatten() {
            self.engine.automate(*slot, f32::NAN);
        }
        // There is always room: it is emptied before a new one comes.
        if let Err(old) = self.panel.used.push(old) {
            std::mem::forget(old);
        }
    }

    fn turn(&mut self, knob: usize, v: f32) {
        if let Some(Some((slot, spec))) = self.table.0.get(knob) {
            self.engine.automate(*slot, spec.as_ref().map_or(v, |s| s.from_unit(v)));
        }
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
