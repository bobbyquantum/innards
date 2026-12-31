//! The instrument as a VST3, the kind of plugin that Windows uses.
//!
//! One object is both halves that VST3 knows, the one with the sound and the
//! one with the knobs. The other program can show the knobs in its own way, or
//! the front panel in a window: see `view.rs`.

// The names are Steinberg's. His numbers have a sign on Windows and none on a
// Mac, so what looks needless on one is needed on the other.
#![allow(non_snake_case, non_upper_case_globals, clippy::unnecessary_cast)]

use std::collections::BTreeMap;
use std::ffi::{CStr, c_char, c_void};
use std::ops::Deref;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use innards::desk::spares::SPARES;
use innards_engine::{Clock, ParamSpec, Patch, Unit as Measure, VoiceMode};
use innards_song::pedal::{PEDAL, WHEEL};
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{Class, ComPtr, ComRef, ComWrapper, uid};

use crate::face::{Look, Owner};
use crate::player::{Desk, Hands, Inside, Kind, Panel, fitting};
use crate::view::{HAS_WINDOW, View};

/// Songs in other programs find prism by this. It must never change. The trial
/// before 0.9.5 had another one.
pub const ID: TUID = uid(0x0ADB_8723, 0xFB04_454F, 0x870E_2E19, 0xDD99_CE2D);
const MAKER: &str = "innards";
const PAGE: &str = "https://innards.quantum.observer";
const RATES: std::ops::RangeInclusive<f64> = 8_000.0..=384_000.0;

/// What a song keeps of it begins like this, followed by how long it is.
const MARK: &[u8; 8] = b"innards1";
/// Somebody's own sounds may be in it.
const MOST_KEPT: usize = 1 << 28;

/// Knob numbers of ours stay below; the upper half belongs to the other program.
const OURS: u32 = 0x7FFF_FFFF;
/// The one that picks a preset.
const PRESET: u32 = 0x6970_7265;
/// What a keyboard has beside its keys. VST3 wants a knob for each, which
/// nobody gets to see.
const TOUCHED: [(i16, u32, &str); 6] = [
    (WHEEL as i16, 0x6963_0001, "mod wheel"),
    (PEDAL as i16, 0x6963_0040, "sustain pedal"),
    (120, 0x6963_0078, "all sound off"),
    (123, 0x6963_007B, "all notes off"),
    (128, 0x6963_0080, "pressure"),
    (BEND, 0x6963_0081, "pitch bend"),
];
const BEND: i16 = 129;
/// The first of the spare knobs; the others follow.
const SPARE: u32 = 0x6963_0100;
/// The one list of presets.
const LIST: i32 = 1;

/// An instrument as other programs list it.
pub struct Offer {
    /// Its id in innards.
    pub device: &'static str,
    pub id: TUID,
    pub name: String,
    /// Where it belongs, in words that VST3 knows.
    sort: &'static str,
}

/// The other instruments have the first half in common with prism. The second
/// is made from their id in innards, which never changes either.
const fn id_of(device: &str) -> TUID {
    // FNV-1a.
    let (name, mut h, mut i) = (device.as_bytes(), 0xcbf2_9ce4_8422_2325u64, 0);
    while i < name.len() {
        h = (h ^ name[i] as u64).wrapping_mul(0x0100_0000_01b3);
        i += 1;
    }
    uid(0x0ADB_8723, 0xFB04_454F, (h >> 32) as u32, h as u32)
}

/// Everything that plays from keys alone. Other programs ask for this while
/// they start, so nothing is made ready to play here.
pub fn offers() -> &'static [Offer] {
    static ALL: OnceLock<Vec<Offer>> = OnceLock::new();
    ALL.get_or_init(|| {
        let all = innards_devices::devices().filter_map(|d| {
            let p = innards_devices::patch(d.id).filter(|p| p.inputs.is_empty())?;
            let sort = match p.meta.category.as_str() {
                "drums" => "Instrument|Drum",
                "keys" => "Instrument|Piano",
                "sampler" => "Instrument|Sampler",
                _ => "Instrument|Synth",
            };
            let id = if d.id == "prism" { ID } else { id_of(d.id) };
            Some(Offer { device: d.id, id, name: format!("{MAKER} {}", p.name.to_lowercase()), sort })
        });
        all.collect()
    })
}

/// What there is to know about an instrument; the first time it takes up to a
/// second or so, as long as its sounds take to make.
fn kind(device: &'static str) -> Option<&'static Arc<Kind>> {
    static KNOWN: Mutex<BTreeMap<&str, &Arc<Kind>>> = Mutex::new(BTreeMap::new());
    let mut known = lock(&KNOWN);
    if !known.contains_key(device) {
        let new = Kind::new(device, 44_100.0).ok()?;
        known.insert(device, Box::leak(Box::new(Arc::new(new))));
    }
    known.get(device).copied()
}

/// Behind the lock of those who aren't in a hurry.
struct Control {
    desk: Desk,
    rate: f64,
    most: usize,
}

/// Behind the lock of the thread that makes sound.
struct Sound {
    hands: Hands,
    sides: [Vec<f32>; 2],
}

/// What the other program holds in its hands. The window has a hold on the
/// same.
struct Instrument(Arc<Core>);

impl Deref for Instrument {
    type Target = Core;
    fn deref(&self) -> &Core {
        &self.0
    }
}

pub(crate) struct Core {
    pub(crate) kind: &'static Arc<Kind>,
    pub(crate) panel: Arc<Panel>,
    control: Mutex<Control>,
    sound: Mutex<Option<Sound>>,
    /// Where the other program sees the knobs, 0 to 1: ours, the one for
    /// presets, what is touched, then the spare ones. It says twice where it turns a knob, here
    /// and to the sound, and the two don't come at the same time.
    shown: Box<[AtomicU64]>,
    active: AtomicBool,
    /// Something was played since somebody last asked.
    played: AtomicBool,
    /// The section that somebody looks at in the other program.
    selected: AtomicI32,
    host: Mutex<Option<Host>>,
}

struct Host(ComPtr<IComponentHandler>);
// SAFETY: only ever used by the thread that also gives it to us and takes it
// away; the lock is there because Rust can't know that.
unsafe impl Send for Host {}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) type Done = Result<(), tresult>;

/// Nothing that goes wrong in here may end the other program.
pub(crate) fn safely(f: impl FnOnce() -> Done) -> tresult {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(())) => kResultOk,
        Ok(Err(e)) => e,
        Err(_) => kInternalError,
    }
}

/// # Safety
/// `p` is null or as the header says.
pub(crate) unsafe fn to<'a, T>(p: *mut T) -> Result<&'a mut T, tresult> {
    unsafe { p.as_mut() }.ok_or(kInvalidArgument)
}

/// Cut where a letter ends, with a zero after it.
fn wide(s: &str, out: &mut [TChar]) {
    let mut n = 0;
    for c in s.chars() {
        if n + c.len_utf16() >= out.len() {
            break;
        }
        for x in c.encode_utf16(&mut [0; 2]) {
            out[n] = *x as TChar;
            n += 1;
        }
    }
    out[n..].fill(0);
}

/// Only plain letters come here.
fn narrow(s: &str, out: &mut [c_char]) {
    out.fill(0);
    let most = out.len() - 1;
    out[..most].iter_mut().zip(s.bytes()).for_each(|(a, b)| *a = b as c_char);
}

/// What somebody typed as the value of a knob, in the way that knobs show it.
pub fn read(spec: &ParamSpec, text: &str) -> Option<f32> {
    let text = text.trim().replace('−', "-").to_lowercase();
    if let Some(i) = spec.choices.iter().position(|c| c.to_lowercase() == text) {
        return fitting(spec, spec.min + i as f32);
    }
    match text.as_str() {
        "on" => return fitting(spec, 1.0),
        "off" => return fitting(spec, 0.0),
        _ if text.contains('∞') => return Some(spec.min),
        _ => {}
    }
    let end = text.find(|c: char| !(c.is_ascii_digit() || "+-.".contains(c))).unwrap_or(text.len());
    let (number, rest) = (text[..end].parse::<f32>().ok()?, text[end..].trim());
    let v = match spec.unit {
        Measure::Percent => number / 100.0,
        Measure::Hz if rest.starts_with('k') => number * 1000.0,
        Measure::Seconds if rest.starts_with("ms") => number / 1000.0,
        Measure::Beats if rest.starts_with("beat") => number,
        // A whole note has four beats.
        Measure::Beats => {
            let part = rest.strip_prefix('/').map_or(rest, str::trim);
            let end = part.find(|c: char| !c.is_ascii_digit()).unwrap_or(part.len());
            let of = part[..end].parse::<f32>().unwrap_or(1.0).max(1.0);
            let longer = if rest.contains("dot") { 1.5 } else if rest.contains("trip") { 2.0 / 3.0 } else { 1.0 };
            number * 4.0 / of * longer
        }
        _ => number,
    };
    fitting(spec, v)
}

/// A knob as the other program names it.
#[derive(Clone, Copy)]
enum Which {
    Ours(usize),
    Preset,
    Touched(usize),
    Spare(usize),
}

impl Core {
    fn new(kind: &'static Arc<Kind>) -> Core {
        let desk = Desk::new(kind.clone());
        let shown = (0..kind.knobs.len() + 1 + TOUCHED.len() + SPARES).map(|_| AtomicU64::new(0)).collect();
        let me = Core {
            kind,
            panel: desk.panel.clone(),
            control: Mutex::new(Control { desk, rate: 44_100.0, most: 1024 }),
            sound: Mutex::new(None),
            shown,
            active: AtomicBool::new(false),
            played: AtomicBool::new(false),
            selected: AtomicI32::new(kRootUnitId),
            host: Mutex::new(None),
        };
        me.show_all(None);
        for (i, t) in TOUCHED.iter().enumerate() {
            me.show(Which::Touched(i), if t.0 == BEND { 0.5 } else { 0.0 });
        }
        me
    }

    fn nth(&self, i: i32) -> Option<Which> {
        let (i, n) = (usize::try_from(i).ok()?, self.kind.knobs.len());
        match i {
            _ if i < n => Some(Which::Ours(i)),
            _ if i == n => Some(Which::Preset),
            // At the end: some programs know a knob by its place.
            _ if i - n - 1 < TOUCHED.len() => Some(Which::Touched(i - n - 1)),
            _ => Some(i - n - 1 - TOUCHED.len()).filter(|i| *i < SPARES).map(Which::Spare),
        }
    }

    fn which(&self, id: u32) -> Result<Which, tresult> {
        if id == PRESET {
            return Ok(Which::Preset);
        }
        if (SPARE..SPARE + SPARES as u32).contains(&id) {
            return Ok(Which::Spare((id - SPARE) as usize));
        }
        let touched = TOUCHED.iter().position(|t| t.1 == id).map(Which::Touched);
        let ours = || self.kind.knobs.iter().position(|k| k.id & OURS == id).map(Which::Ours);
        touched.or_else(ours).ok_or(kInvalidArgument)
    }

    fn place(&self, w: Which) -> &AtomicU64 {
        let n = self.kind.knobs.len();
        &self.shown[match w {
            Which::Ours(i) => i,
            Which::Preset => n,
            Which::Touched(i) => n + 1 + i,
            Which::Spare(i) => n + 1 + TOUCHED.len() + i,
        }]
    }

    fn show(&self, w: Which, x: f64) {
        self.place(w).store(x.to_bits(), Ordering::Relaxed);
    }

    fn shown(&self, w: Which) -> f64 {
        f64::from_bits(self.place(w).load(Ordering::Relaxed))
    }

    /// After all knobs were set at once.
    fn show_all(&self, preset: Option<usize>) {
        for (i, k) in self.kind.knobs.iter().enumerate() {
            self.show(Which::Ours(i), k.spec.to_unit(self.panel.value(i)) as f64);
        }
        self.show(Which::Preset, preset.map_or(0.0, |p| (p + 1) as f64 / self.kind.presets.len() as f64));
        self.show_spares();
    }

    fn show_spares(&self) {
        for i in 0..SPARES {
            self.show(Which::Spare(i), self.panel.value(self.kind.knobs.len() + i) as f64);
        }
    }

    /// What a spare knob turns at the moment.
    fn spare(&self, i: usize) -> Option<ParamSpec> {
        lock(&self.control).desk.spare(i)
    }

    /// 0 is somebody's own sound, then come the presets.
    fn preset(&self, x: f64) -> usize {
        (x.clamp(0.0, 1.0) * self.kind.presets.len() as f64).round() as usize
    }

    fn preset_name(&self, i: usize) -> Option<&str> {
        if i == 0 { Some("your own") } else { self.kind.presets.get(i - 1).map(|p| p.name) }
    }

    fn text(&self, w: Which, x: f64) -> String {
        match w {
            Which::Ours(i) => {
                let spec = &self.kind.knobs[i].spec;
                spec.format(spec.from_unit(x as f32))
            }
            Which::Preset => self.preset_name(self.preset(x)).unwrap_or_default().into(),
            Which::Spare(i) => self.spare(i).map_or_else(|| format!("{:.0} %", x * 100.0), |s| s.format(s.from_unit(x as f32))),
            Which::Touched(i) if TOUCHED[i].0 == BEND => format!("{:.0}%", x * 200.0 - 100.0),
            Which::Touched(_) => format!("{:.0}%", x * 100.0),
        }
    }

    /// As it is on the knob, instead of 0 to 1.
    fn plain(&self, w: Which, x: f64) -> f64 {
        match w {
            Which::Ours(i) => self.kind.knobs[i].spec.from_unit(x as f32) as f64,
            Which::Preset => self.preset(x) as f64,
            // What it turns may change, so it has no other scale.
            Which::Touched(_) | Which::Spare(_) => x,
        }
    }

    fn unplain(&self, w: Which, v: f64) -> f64 {
        match w {
            Which::Ours(i) => {
                let spec = &self.kind.knobs[i].spec;
                fitting(spec, v as f32).map_or(0.0, |v| spec.to_unit(v) as f64)
            }
            Which::Preset => (v / self.kind.presets.len().max(1) as f64).clamp(0.0, 1.0),
            Which::Touched(_) | Which::Spare(_) => v.clamp(0.0, 1.0),
        }
    }

    /// Turn it where it is heard. Presets aren't picked in here: that takes
    /// longer than the sound can wait.
    fn turn(&self, w: Which, x: f64, frame: u32) {
        let x = if x.is_finite() { x.clamp(0.0, 1.0) } else { return };
        match w {
            Which::Ours(i) => self.panel.turn(i, self.kind.knobs[i].spec.from_unit(x as f32), frame),
            Which::Spare(i) => self.panel.turn(self.kind.knobs.len() + i, x as f32, frame),
            Which::Preset => {}
            Which::Touched(i) => {
                let seven = (x * 127.0).round() as u8;
                match TOUCHED[i].0 {
                    BEND => {
                        let v = (x * 16383.0).round() as u16;
                        self.panel.midi(&[0xe0, (v & 127) as u8, (v >> 7) as u8], frame);
                    }
                    128 => self.panel.midi(&[0xd0, seven], frame),
                    // These two aren't turned but pressed.
                    n @ (120 | 123) if x > 0.0 => self.panel.midi(&[0xb0, n as u8, 0], frame),
                    120 | 123 => {}
                    n => self.panel.midi(&[0xb0, n as u8, seven], frame),
                }
            }
        }
    }

    /// Voices that wait to be changed are taken by the thread that makes sound.
    /// If nothing plays, nobody takes them.
    fn make_room(&self, desk: &Desk) {
        if !desk.is_free()
            && let Some(s) = &mut *lock(&self.sound)
        {
            s.hands.catch_up();
        }
    }

    fn pick(&self, preset: usize) {
        let late = {
            let mut c = lock(&self.control);
            self.make_room(&c.desk);
            let before = c.desk.latency();
            if !c.desk.load_preset(preset) {
                return;
            }
            self.show_all(Some(preset));
            before != c.desk.latency()
        };
        self.announce(RestartFlags_::kParamValuesChanged as i32 | if late { RestartFlags_::kLatencyChanged as i32 } else { 0 });
    }

    /// All of it is heard again: nobody is left to say so once the window is
    /// closed.
    pub fn stop_listening(&self) {
        for _ in 0..50 {
            let inside = {
                let c = lock(&self.control);
                if !c.desk.listens() {
                    return;
                }
                c.desk.inside().clone()
            };
            if self.rewire(inside, None) {
                return;
            }
            // The next buffer makes room.
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Not while anything is locked: the other program may want to look at once.
    fn announce(&self, news: i32) {
        let host = lock(&self.host).as_ref().map(|h| h.0.clone());
        if let Some(h) = host.filter(|_| news != 0) {
            // SAFETY: it gave us this to be told.
            unsafe { h.restartComponent(news) };
        }
    }

    fn rewire(&self, inside: Arc<Inside>, heard: Option<Arc<Patch>>) -> bool {
        let news = {
            let mut c = lock(&self.control);
            if !c.desk.is_free() {
                // The sound takes what waits by itself. Taking it here would
                // make a hole in it.
                if self.active.load(Ordering::Acquire) && self.played.swap(false, Ordering::AcqRel) {
                    return false;
                }
                self.make_room(&c.desk);
            }
            let (before, spares) = (c.desk.latency(), c.desk.inside().spares.clone());
            if !c.desk.rewire(inside, heard) {
                return false;
            }
            let mut news = 0;
            if c.desk.inside().spares != spares {
                self.show_spares();
                news |= RestartFlags_::kParamTitlesChanged as i32 | RestartFlags_::kParamValuesChanged as i32;
            }
            if c.desk.latency() != before {
                news |= RestartFlags_::kLatencyChanged as i32;
            }
            news
        };
        self.announce(news);
        true
    }

    /// # Safety
    /// `d` is what the header says.
    unsafe fn listen(&self, d: &ProcessData) {
        let frame = |at: i32| at.clamp(0, d.numSamples.max(1) - 1) as u32;
        // SAFETY: the lists are null or there for as long as this call takes.
        unsafe {
            if let Some(all) = ComRef::from_raw(d.inputParameterChanges) {
                for i in 0..all.getParameterCount() {
                    let Some(one) = ComRef::from_raw(all.getParameterData(i)) else { continue };
                    let Ok(w) = self.which(one.getParameterId()) else { continue };
                    for p in 0..one.getPointCount() {
                        let (mut at, mut x) = (0, 0.0);
                        if one.getPoint(p, &mut at, &mut x) == kResultOk {
                            self.turn(w, x, frame(at));
                        }
                    }
                }
            }
            if let Some(all) = ComRef::from_raw(d.inputEvents) {
                for i in 0..all.getEventCount() {
                    let mut e: Event = std::mem::zeroed();
                    if all.getEvent(i, &mut e) != kResultOk || e.busIndex != 0 {
                        continue;
                    }
                    let at = frame(e.sampleOffset);
                    let key = |k: i16| k.clamp(0, 127) as u8;
                    let hard = |v: f32| (v * 127.0).round() as u8;
                    match e.r#type as Event_::EventTypes {
                        Event_::EventTypes_::kNoteOnEvent => {
                            let n = e.__field0.noteOn;
                            self.panel.midi(&[0x90, key(n.pitch), hard(n.velocity).clamp(1, 127)], at);
                        }
                        Event_::EventTypes_::kNoteOffEvent => {
                            let n = e.__field0.noteOff;
                            self.panel.midi(&[0x80, key(n.pitch), hard(n.velocity).min(127)], at);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// Where the song is as this buffer begins.
    fn clock(c: Option<&ProcessContext>) -> Clock {
        use ProcessContext_::StatesAndFlags_::*;
        let mut clock = Clock::default();
        let Some(c) = c else { return clock };
        let says = |flag| c.state & flag as u32 != 0;
        clock.playing = says(kPlaying);
        if says(kProjectTimeMusicValid) && c.projectTimeMusic.is_finite() {
            clock.beat = c.projectTimeMusic;
        }
        if says(kTempoValid) && (1.0..=1000.0).contains(&c.tempo) {
            clock.bpm = c.tempo as f32;
        }
        clock
    }

    /// # Safety
    /// `d` is what the header says.
    unsafe fn play(&self, d: &ProcessData) -> Done {
        if d.symbolicSampleSize != SymbolicSampleSizes_::kSample32 as i32 {
            return Err(kInvalidArgument);
        }
        // Also without any sound: programs do that to turn knobs.
        unsafe { self.listen(d) };
        let n = d.numSamples.max(0) as usize;
        if n == 0 {
            return Ok(());
        }
        self.played.store(true, Ordering::Release);
        // SAFETY: there are as many as it says.
        let outs = if d.outputs.is_null() { &mut [][..] } else { unsafe { std::slice::from_raw_parts_mut(d.outputs, d.numOutputs.max(0) as usize) } };
        // SAFETY: may be missing.
        let clock = Self::clock(unsafe { d.processContext.as_ref() });
        // If somebody just stops it there is silence.
        let mut sound = self.sound.try_lock().ok();
        let mut sides = None;
        let mut silent = true;
        let mut done = Ok(());
        if let Some(Sound { hands, sides: [l, r] }) = sound.as_deref_mut().and_then(Option::as_mut) {
            if n <= l.len() {
                hands.play(&clock, &mut l[..n], &mut r[..n]);
                silent = hands.is_silent();
                sides = Some([&l[..n], &r[..n]]);
            } else {
                done = Err(kInvalidArgument);
            }
        }
        for (b, bus) in outs.iter_mut().enumerate() {
            // SAFETY: 32 bits, which was checked; each has as many frames as said.
            unsafe {
                let all = bus.__field0.channelBuffers32;
                let count = if all.is_null() { 0 } else { bus.numChannels.clamp(0, 64) as usize };
                for c in 0..count {
                    let to = *all.add(c);
                    match &sides {
                        _ if to.is_null() => {}
                        Some(s) if b == 0 && c < 2 => std::ptr::copy_nonoverlapping(s[c].as_ptr(), to, n),
                        _ => std::ptr::write_bytes(to, 0, n),
                    }
                }
                bus.silenceFlags = if silent || b > 0 { u64::MAX.checked_shr(64 - count as u32).unwrap_or(0) } else { 0 };
            }
        }
        done
    }

    fn save(&self) -> Vec<u8> {
        let kept = lock(&self.control).desk.save();
        [&MARK[..], &(kept.len() as u32).to_le_bytes(), &kept].concat()
    }

    fn restore(&self, kept: &[u8]) -> Done {
        let rest = kept.strip_prefix(MARK).ok_or(kResultFalse)?;
        let (len, rest) = rest.split_first_chunk::<4>().ok_or(kResultFalse)?;
        let kept = rest.get(..u32::from_le_bytes(*len) as usize).ok_or(kResultFalse)?;
        let named = {
            let mut c = lock(&self.control);
            self.make_room(&c.desk);
            let spares = c.desk.inside().spares.clone();
            c.desk.restore(kept).map_err(|_| kResultFalse)?;
            self.show_all(c.desk.preset_number());
            spares != c.desk.inside().spares
        };
        if named {
            self.announce(RestartFlags_::kParamTitlesChanged as i32);
        }
        Ok(())
    }
}

/// # Safety
/// `s` is null or somebody's stream.
unsafe fn write_all(s: *mut IBStream, mut bytes: &[u8]) -> Done {
    let s = unsafe { ComRef::from_raw(s) }.ok_or(kInvalidArgument)?;
    while !bytes.is_empty() {
        let mut n = 0;
        // SAFETY: it only reads from it.
        let e = unsafe { s.write(bytes.as_ptr() as *mut c_void, bytes.len() as i32, &mut n) };
        if e != kResultOk || n <= 0 {
            return Err(kResultFalse);
        }
        bytes = bytes.get(n as usize..).unwrap_or_default();
    }
    Ok(())
}

/// # Safety
/// `s` is null or somebody's stream.
unsafe fn read_all(s: *mut IBStream) -> Result<Vec<u8>, tresult> {
    let s = unsafe { ComRef::from_raw(s) }.ok_or(kInvalidArgument)?;
    let (mut all, mut part) = (Vec::new(), [0u8; 4096]);
    while all.len() < MOST_KEPT {
        let mut n = 0;
        // SAFETY: there is room for as many.
        let e = unsafe { s.read(part.as_mut_ptr() as *mut c_void, part.len() as i32, &mut n) };
        // Some say at the end that it went wrong.
        if e != kResultOk || n <= 0 {
            break;
        }
        all.extend_from_slice(&part[..(n as usize).min(part.len())]);
    }
    Ok(all)
}

/// The front panel's way to the instrument. All of it is called by the thread
/// that has the windows, as the other program does with everything here that
/// isn't sound.
pub(crate) struct Link(pub Arc<Core>);

impl Link {
    fn host(&self) -> Option<ComPtr<IComponentHandler>> {
        // Not while it is locked: the other program may answer at once.
        lock(&self.0.host).as_ref().map(|h| h.0.clone())
    }

    fn id(&self, knob: usize) -> u32 {
        match self.0.kind.knobs.get(knob) {
            Some(k) => k.id & OURS,
            None => SPARE + (knob - self.0.kind.knobs.len()) as u32,
        }
    }

    fn which(&self, knob: usize) -> Which {
        knob.checked_sub(self.0.kind.knobs.len()).map_or(Which::Ours(knob), Which::Spare)
    }

    /// Nobody else can know that there is something new to save.
    fn say_dirty(&self) {
        if let Some(h) = self.host().and_then(|h| h.cast::<IComponentHandler2>()) {
            // SAFETY: the other program gave us this to be told.
            unsafe { h.setDirty(1) };
        }
    }
}

// SAFETY for all calls in here: the other program gave us this to be told.
impl Owner for Link {
    fn look(&mut self) -> Option<Look> {
        let c = self.0.control.try_lock().ok()?;
        let knobs = (0..self.0.kind.knobs.len() + SPARES).map(|i| self.0.shown(self.which(i))).collect();
        Some(Look { knobs, preset: c.desk.preset_number(), voice: c.desk.voice, inside: c.desk.inside().clone() })
    }

    fn grab(&mut self, knob: usize) {
        if let Some(h) = self.host() {
            unsafe { h.beginEdit(self.id(knob)) };
        }
    }

    fn turn(&mut self, knob: usize, x: f64) {
        self.0.show(self.which(knob), x);
        if let Some(h) = self.host() {
            unsafe { h.performEdit(self.id(knob), x) };
        }
        // While it plays, the other program passes it on to the sound.
        if !self.0.active.load(Ordering::Acquire) {
            self.0.turn(self.which(knob), x, 0);
        }
    }

    fn let_go(&mut self, knob: usize) {
        if let Some(h) = self.host() {
            unsafe { h.endEdit(self.id(knob)) };
        }
    }

    fn pick(&mut self, preset: usize) {
        self.0.pick(preset);
        if let Some(h) = self.host() {
            let x = self.0.shown(Which::Preset);
            unsafe {
                h.beginEdit(PRESET);
                h.performEdit(PRESET, x);
                h.endEdit(PRESET);
            }
        }
    }

    fn set_voice(&mut self, voice: VoiceMode) {
        {
            let mut c = lock(&self.0.control);
            self.0.make_room(&c.desk);
            c.desk.set_voice(voice);
        }
        self.say_dirty();
    }

    fn rewire(&mut self, inside: Arc<Inside>, heard: Option<Arc<Patch>>) -> bool {
        self.0.rewire(inside, heard)
    }

    fn changed(&mut self) {
        self.say_dirty();
    }

    fn trouble(&mut self) -> Option<String> {
        self.0.control.try_lock().ok()?.desk.trouble.take()
    }

    fn heard(&mut self) -> Option<([u8; 3], usize)> {
        self.0.panel.heard()
    }
}

impl Class for Instrument {
    type Interfaces = (IComponent, IAudioProcessor, IProcessContextRequirements, IEditController, IUnitInfo, IMidiMapping);
}

impl IPluginBaseTrait for Instrument {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        safely(|| {
            self.stop();
            let host = lock(&self.host).take();
            drop(host);
            Ok(())
        })
    }
}

impl Core {
    fn start(&self) -> Done {
        if self.active.load(Ordering::Acquire) {
            return Ok(());
        }
        let mut c = lock(&self.control);
        let rate = c.rate as f32;
        let hands = c.desk.start(rate).map_err(|_| kInternalError)?;
        let side = || vec![0.0; c.most];
        *lock(&self.sound) = Some(Sound { hands, sides: [side(), side()] });
        self.active.store(true, Ordering::Release);
        Ok(())
    }

    fn stop(&self) {
        self.active.store(false, Ordering::Release);
        *lock(&self.sound) = None;
        lock(&self.control).desk.stop();
    }
}

fn is_sound(media: MediaType) -> bool {
    media == MediaTypes_::kAudio as MediaType
}

fn is_output(dir: BusDirection) -> bool {
    dir == BusDirections_::kOutput as BusDirection
}

/// Notes go in and sound comes out.
fn has_bus(media: MediaType, dir: BusDirection) -> bool {
    match is_sound(media) {
        true => is_output(dir),
        false => media == MediaTypes_::kEvent as MediaType && dir == BusDirections_::kInput as BusDirection,
    }
}

impl IComponentTrait for Instrument {
    unsafe fn getControllerClassId(&self, _id: *mut TUID) -> tresult {
        // There is no other: it is this one.
        kResultFalse
    }

    unsafe fn setIoMode(&self, _mode: IoMode) -> tresult {
        kResultOk
    }

    unsafe fn getBusCount(&self, media: MediaType, dir: BusDirection) -> i32 {
        has_bus(media, dir) as i32
    }

    unsafe fn getBusInfo(&self, media: MediaType, dir: BusDirection, index: i32, out: *mut BusInfo) -> tresult {
        safely(|| {
            if !has_bus(media, dir) || index != 0 {
                return Err(kInvalidArgument);
            }
            let b = unsafe { to(out) }?;
            (b.mediaType, b.direction) = (media, dir);
            b.channelCount = if is_sound(media) { 2 } else { 16 };
            wide(if is_sound(media) { "Out" } else { "Notes" }, &mut b.name);
            b.busType = BusTypes_::kMain as BusType;
            b.flags = BusInfo_::BusFlags_::kDefaultActive as u32;
            Ok(())
        })
    }

    unsafe fn getRoutingInfo(&self, _from: *mut RoutingInfo, _to: *mut RoutingInfo) -> tresult {
        kNotImplemented
    }

    unsafe fn activateBus(&self, media: MediaType, dir: BusDirection, index: i32, _on: TBool) -> tresult {
        if has_bus(media, dir) && index == 0 { kResultOk } else { kInvalidArgument }
    }

    unsafe fn setActive(&self, on: TBool) -> tresult {
        safely(|| {
            if on != 0 {
                return self.start();
            }
            self.stop();
            Ok(())
        })
    }

    unsafe fn setState(&self, from: *mut IBStream) -> tresult {
        safely(|| self.restore(&unsafe { read_all(from) }?))
    }

    unsafe fn getState(&self, out: *mut IBStream) -> tresult {
        safely(|| unsafe { write_all(out, &self.save()) })
    }
}

impl IAudioProcessorTrait for Instrument {
    unsafe fn setBusArrangements(&self, _ins: *mut SpeakerArrangement, ins: i32, outs: *mut SpeakerArrangement, count: i32) -> tresult {
        // SAFETY: there are as many as it says.
        let fits = ins == 0 && count == 1 && unsafe { outs.as_ref() } == Some(&SpeakerArr::kStereo);
        if fits { kResultOk } else { kResultFalse }
    }

    unsafe fn getBusArrangement(&self, dir: BusDirection, index: i32, out: *mut SpeakerArrangement) -> tresult {
        safely(|| {
            if !is_output(dir) || index != 0 {
                return Err(kInvalidArgument);
            }
            *unsafe { to(out) }? = SpeakerArr::kStereo;
            Ok(())
        })
    }

    unsafe fn canProcessSampleSize(&self, size: i32) -> tresult {
        if size == SymbolicSampleSizes_::kSample32 as i32 { kResultOk } else { kResultFalse }
    }

    unsafe fn getLatencySamples(&self) -> u32 {
        lock(&self.control).desk.latency() as u32
    }

    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        safely(|| {
            let s = unsafe { to(setup) }?;
            let fits = s.symbolicSampleSize == SymbolicSampleSizes_::kSample32 as i32 && RATES.contains(&s.sampleRate);
            if !fits || !(1..=1 << 20).contains(&s.maxSamplesPerBlock) || self.active.load(Ordering::Acquire) {
                return Err(kResultFalse);
            }
            let mut c = lock(&self.control);
            (c.rate, c.most) = (s.sampleRate, s.maxSamplesPerBlock as usize);
            Ok(())
        })
    }

    unsafe fn setProcessing(&self, on: TBool) -> tresult {
        safely(|| {
            // Whatever still rings doesn't belong to what comes next.
            if on == 0
                && let Ok(mut s) = self.sound.try_lock()
                && let Some(s) = &mut *s
            {
                s.hands.reset();
            }
            Ok(())
        })
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        safely(|| unsafe { self.play(to(data)?) })
    }

    unsafe fn getTailSamples(&self) -> u32 {
        (self.kind.tail as f64 * lock(&self.control).rate) as u32
    }
}

impl IProcessContextRequirementsTrait for Instrument {
    unsafe fn getProcessContextRequirements(&self) -> u32 {
        use IProcessContextRequirements_::Flags_::*;
        (kNeedTempo | kNeedProjectTimeMusic | kNeedTransportState) as u32
    }
}

impl IEditControllerTrait for Instrument {
    unsafe fn setComponentState(&self, _state: *mut IBStream) -> tresult {
        // The other half is this one, and knows already.
        kResultOk
    }

    unsafe fn setState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn getState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn getParameterCount(&self) -> i32 {
        self.shown.len() as i32
    }

    unsafe fn getParameterInfo(&self, index: i32, out: *mut ParameterInfo) -> tresult {
        use ParameterInfo_::ParameterFlags_::*;
        safely(|| {
            let w = self.nth(index).ok_or(kInvalidArgument)?;
            let p = unsafe { to(out) }?;
            // Every value is written out with its unit.
            wide("", &mut p.units);
            p.unitId = kRootUnitId;
            let named;
            let title = match w {
                Which::Ours(i) => {
                    let k = &self.kind.knobs[i];
                    p.id = k.id & OURS;
                    p.stepCount = if k.spec.is_stepped() { (k.spec.max - k.spec.min).round() as i32 } else { 0 };
                    p.defaultNormalizedValue = k.spec.to_unit(k.spec.default) as f64;
                    p.unitId = k.section.map_or(kRootUnitId, |s| s as i32 + 1);
                    p.flags = (kCanAutomate | if k.spec.choices.is_empty() { 0 } else { kIsList }) as i32;
                    &k.spec.name
                }
                Which::Preset => {
                    p.id = PRESET;
                    p.stepCount = self.kind.presets.len() as i32;
                    p.defaultNormalizedValue = 0.0;
                    p.flags = (kIsProgramChange | kIsList) as i32;
                    "preset"
                }
                Which::Touched(i) => {
                    p.id = TOUCHED[i].1;
                    p.stepCount = 0;
                    p.defaultNormalizedValue = if TOUCHED[i].0 == BEND { 0.5 } else { 0.0 };
                    // Hidden ones have to say this too. A keyboard still turns them.
                    p.flags = (kIsHidden | kIsReadOnly) as i32;
                    TOUCHED[i].2
                }
                Which::Spare(i) => {
                    p.id = SPARE + i as u32;
                    p.stepCount = 0;
                    p.defaultNormalizedValue = 0.0;
                    p.flags = kCanAutomate as i32;
                    named = match self.spare(i) {
                        Some(s) => format!("{} (spare {})", s.name, i + 1),
                        None => format!("spare {}", i + 1),
                    };
                    &named
                }
            };
            wide(title, &mut p.title);
            wide(title, &mut p.shortTitle);
            Ok(())
        })
    }

    unsafe fn getParamStringByValue(&self, id: u32, x: f64, out: *mut String128) -> tresult {
        safely(|| {
            let text = self.text(self.which(id)?, x);
            wide(&text, unsafe { to(out) }?);
            Ok(())
        })
    }

    unsafe fn getParamValueByString(&self, id: u32, text: *mut TChar, out: *mut f64) -> tresult {
        safely(|| {
            let w = self.which(id)?;
            if text.is_null() {
                return Err(kInvalidArgument);
            }
            // SAFETY: it ends with a zero. Nobody types more than fits.
            let letters: Vec<u16> = (0..128).map(|i| unsafe { *text.add(i) } as u16).take_while(|c| *c != 0).collect();
            let text = String::from_utf16_lossy(&letters);
            let x = match w {
                Which::Ours(i) => {
                    let spec = &self.kind.knobs[i].spec;
                    read(spec, &text).map(|v| spec.to_unit(v) as f64)
                }
                Which::Preset => (0..=self.kind.presets.len()).find(|i| self.preset_name(*i) == Some(text.trim())).map(|i| self.unplain(w, i as f64)),
                Which::Spare(i) => match self.spare(i) {
                    Some(s) => read(&s, &text).map(|v| s.to_unit(v) as f64),
                    None => text.trim().trim_end_matches('%').trim().parse::<f64>().ok().map(|v| (v / 100.0).clamp(0.0, 1.0)),
                },
                Which::Touched(i) => {
                    let v = text.trim().trim_end_matches('%').parse::<f64>().ok().filter(|v| v.is_finite());
                    v.map(|v| if TOUCHED[i].0 == BEND { v / 200.0 + 0.5 } else { v / 100.0 }.clamp(0.0, 1.0))
                }
            };
            *unsafe { to(out) }? = x.ok_or(kResultFalse)?;
            Ok(())
        })
    }

    unsafe fn normalizedParamToPlain(&self, id: u32, x: f64) -> f64 {
        self.which(id).map_or(0.0, |w| self.plain(w, x))
    }

    unsafe fn plainParamToNormalized(&self, id: u32, v: f64) -> f64 {
        self.which(id).map_or(0.0, |w| self.unplain(w, v))
    }

    unsafe fn getParamNormalized(&self, id: u32) -> f64 {
        self.which(id).map_or(0.0, |w| self.shown(w))
    }

    unsafe fn setParamNormalized(&self, id: u32, x: f64) -> tresult {
        safely(|| {
            let w = self.which(id)?;
            if !x.is_finite() {
                return Err(kInvalidArgument);
            }
            let x = x.clamp(0.0, 1.0);
            if let Which::Preset = w {
                let (was, now) = (self.preset(self.shown(w)), self.preset(x));
                self.show(w, x);
                if now != was && now > 0 {
                    self.pick(now - 1);
                }
                return Ok(());
            }
            self.show(w, x);
            // While it plays, the sound hears of it at the right moment. This
            // here comes too late then and would turn the knob back.
            if !self.active.load(Ordering::Acquire) && matches!(w, Which::Ours(_) | Which::Spare(_)) {
                self.turn(w, x, 0);
            }
            Ok(())
        })
    }

    unsafe fn setComponentHandler(&self, handler: *mut IComponentHandler) -> tresult {
        safely(|| {
            // SAFETY: somebody's, or null.
            let new = unsafe { ComRef::from_raw(handler) }.map(|h| Host(h.to_com_ptr()));
            // Let go of the old one after the lock is open again.
            let old = std::mem::replace(&mut *lock(&self.host), new);
            drop(old);
            Ok(())
        })
    }

    unsafe fn createView(&self, name: *const c_char) -> *mut IPlugView {
        // SAFETY: a name that ends with a zero, or null.
        let is_panel = !name.is_null() && unsafe { CStr::from_ptr(name) } == c"editor";
        if !HAS_WINDOW || !is_panel {
            return null_mut();
        }
        let make = || Some(ComWrapper::new(View::new(self.0.clone())?).to_com_ptr::<IPlugView>()?.into_raw());
        catch_unwind(AssertUnwindSafe(make)).ok().flatten().unwrap_or(null_mut())
    }
}

/// Sections of the front panel are units here, and so knobs come in groups.
impl IUnitInfoTrait for Instrument {
    unsafe fn getUnitCount(&self) -> i32 {
        self.kind.sections.len() as i32 + 1
    }

    unsafe fn getUnitInfo(&self, index: i32, out: *mut UnitInfo) -> tresult {
        safely(|| {
            let name = match index {
                0 => self.kind.device,
                i => usize::try_from(i - 1).ok().and_then(|i| self.kind.sections.get(i)).ok_or(kInvalidArgument)?,
            };
            let u = unsafe { to(out) }?;
            u.id = index;
            (u.parentUnitId, u.programListId) = if index == 0 { (kNoParentUnitId, LIST) } else { (kRootUnitId, kNoProgramListId) };
            wide(name, &mut u.name);
            Ok(())
        })
    }

    unsafe fn getProgramListCount(&self) -> i32 {
        1
    }

    unsafe fn getProgramListInfo(&self, index: i32, out: *mut ProgramListInfo) -> tresult {
        safely(|| {
            if index != 0 {
                return Err(kInvalidArgument);
            }
            let l = unsafe { to(out) }?;
            l.id = LIST;
            l.programCount = self.kind.presets.len() as i32 + 1;
            wide("presets", &mut l.name);
            Ok(())
        })
    }

    unsafe fn getProgramName(&self, list: ProgramListID, index: i32, out: *mut String128) -> tresult {
        safely(|| {
            let name = usize::try_from(index).ok().filter(|_| list == LIST).and_then(|i| self.preset_name(i));
            wide(name.ok_or(kInvalidArgument)?, unsafe { to(out) }?);
            Ok(())
        })
    }

    unsafe fn getProgramInfo(&self, _list: ProgramListID, _index: i32, _what: vst3::Steinberg::Vst::CString, _out: *mut String128) -> tresult {
        kResultFalse
    }

    unsafe fn hasProgramPitchNames(&self, _list: ProgramListID, _index: i32) -> tresult {
        kResultFalse
    }

    unsafe fn getProgramPitchName(&self, _list: ProgramListID, _index: i32, _key: i16, _out: *mut String128) -> tresult {
        kResultFalse
    }

    unsafe fn getSelectedUnit(&self) -> UnitID {
        self.selected.load(Ordering::Relaxed)
    }

    unsafe fn selectUnit(&self, unit: UnitID) -> tresult {
        if !(0..=self.kind.sections.len() as i32).contains(&unit) {
            return kInvalidArgument;
        }
        self.selected.store(unit, Ordering::Relaxed);
        kResultOk
    }

    unsafe fn getUnitByBus(&self, media: MediaType, dir: BusDirection, bus: i32, _channel: i32, out: *mut UnitID) -> tresult {
        safely(|| {
            if !has_bus(media, dir) || bus != 0 {
                return Err(kResultFalse);
            }
            *unsafe { to(out) }? = kRootUnitId;
            Ok(())
        })
    }

    unsafe fn setUnitProgramData(&self, _unit: i32, _index: i32, _data: *mut IBStream) -> tresult {
        kResultFalse
    }
}

impl IMidiMappingTrait for Instrument {
    unsafe fn getMidiControllerAssignment(&self, bus: i32, _channel: i16, number: CtrlNumber, out: *mut ParamID) -> tresult {
        safely(|| {
            let t = TOUCHED.iter().find(|t| bus == 0 && t.0 == number).ok_or(kResultFalse)?;
            *unsafe { to(out) }? = t.1;
            Ok(())
        })
    }
}

struct Factory;

impl Class for Factory {
    type Interfaces = (IPluginFactory3,);
}

const CATEGORY: &str = "Audio Module Class";
const SDK: &str = "VST 3.8.0";
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn nth(index: i32) -> Result<&'static Offer, tresult> {
    usize::try_from(index).ok().and_then(|i| offers().get(i)).ok_or(kInvalidArgument)
}

impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, out: *mut PFactoryInfo) -> tresult {
        safely(|| {
            let f = unsafe { to(out) }?;
            narrow(MAKER, &mut f.vendor);
            narrow(PAGE, &mut f.url);
            narrow("", &mut f.email);
            f.flags = PFactoryInfo_::FactoryFlags_::kUnicode as i32;
            Ok(())
        })
    }

    unsafe fn countClasses(&self) -> i32 {
        catch_unwind(|| offers().len() as i32).unwrap_or(0)
    }

    unsafe fn getClassInfo(&self, index: i32, out: *mut PClassInfo) -> tresult {
        safely(|| {
            let (c, o) = (unsafe { to(out) }?, nth(index)?);
            c.cid = o.id;
            c.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as i32;
            narrow(CATEGORY, &mut c.category);
            narrow(&o.name, &mut c.name);
            Ok(())
        })
    }

    unsafe fn createInstance(&self, class: FIDString, interface: FIDString, out: *mut *mut c_void) -> tresult {
        safely(|| {
            let out = unsafe { to(out) }?;
            *out = null_mut();
            // SAFETY: both are ids, although they are called strings.
            if class.is_null() || interface.is_null() {
                return Err(kInvalidArgument);
            }
            let class = unsafe { *(class as *const TUID) };
            let offer = offers().iter().find(|o| o.id == class).ok_or(kInvalidArgument)?;
            let new = ComWrapper::new(Instrument(Arc::new(Core::new(kind(offer.device).ok_or(kInternalError)?))));
            let new = new.to_com_ptr::<FUnknown>().ok_or(kInternalError)?;
            // SAFETY: it was only just made.
            match unsafe { ((*(*new.as_ptr()).vtbl).queryInterface)(new.as_ptr(), interface as *const TUID, out) } {
                kResultOk => Ok(()),
                e => Err(e),
            }
        })
    }
}

impl IPluginFactory2Trait for Factory {
    unsafe fn getClassInfo2(&self, index: i32, out: *mut PClassInfo2) -> tresult {
        safely(|| {
            let (c, o) = (unsafe { to(out) }?, nth(index)?);
            c.cid = o.id;
            c.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as i32;
            c.classFlags = 0;
            narrow(CATEGORY, &mut c.category);
            narrow(&o.name, &mut c.name);
            narrow(o.sort, &mut c.subCategories);
            narrow(MAKER, &mut c.vendor);
            narrow(VERSION, &mut c.version);
            narrow(SDK, &mut c.sdkVersion);
            Ok(())
        })
    }
}

impl IPluginFactory3Trait for Factory {
    unsafe fn getClassInfoUnicode(&self, index: i32, out: *mut PClassInfoW) -> tresult {
        safely(|| {
            let (c, o) = (unsafe { to(out) }?, nth(index)?);
            c.cid = o.id;
            c.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as i32;
            c.classFlags = 0;
            narrow(CATEGORY, &mut c.category);
            narrow(o.sort, &mut c.subCategories);
            wide(&o.name, &mut c.name);
            wide(MAKER, &mut c.vendor);
            wide(VERSION, &mut c.version);
            wide(SDK, &mut c.sdkVersion);
            Ok(())
        })
    }

    unsafe fn setHostContext(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }
}

/// Every program that opens the plugin asks this first.
#[unsafe(no_mangle)]
pub extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    let make = || Some(ComWrapper::new(Factory).to_com_ptr::<IPluginFactory>()?.into_raw());
    catch_unwind(make).ok().flatten().unwrap_or(null_mut())
}

#[cfg(windows)]
mod doors {
    #[unsafe(no_mangle)]
    extern "system" fn InitDll() -> bool {
        true
    }
    #[unsafe(no_mangle)]
    extern "system" fn ExitDll() -> bool {
        true
    }
}

#[cfg(target_os = "macos")]
mod doors {
    #[unsafe(no_mangle)]
    extern "C" fn bundleEntry(_: *mut std::ffi::c_void) -> bool {
        true
    }
    #[unsafe(no_mangle)]
    extern "C" fn bundleExit() -> bool {
        true
    }
}

#[cfg(target_os = "linux")]
mod doors {
    #[unsafe(no_mangle)]
    extern "C" fn ModuleEntry(_: *mut std::ffi::c_void) -> bool {
        true
    }
    #[unsafe(no_mangle)]
    extern "C" fn ModuleExit() -> bool {
        true
    }
}
