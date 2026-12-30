//! The instrument as an Audio Unit (version 2): a table of functions that
//! macOS calls by number. What they take and give is laid down in Apple's
//! headers `AUComponent.h`, `AudioUnitProperties.h` and `MusicDevice.h`.
//!
//! The thread that makes sound takes the lock on [`Hands`] only if it is
//! free, and gives silence otherwise. The others hold it just to begin, to
//! end and to reset.

use std::ffi::{c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::data::CFData;
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use core_foundation_sys::array::{CFArrayCreate, CFArrayRef};
use core_foundation_sys::base::CFGetTypeID;
use core_foundation_sys::dictionary::{CFDictionaryGetTypeID, CFDictionaryRef};
use core_foundation_sys::string::CFStringRef;
use innards_engine::{Clock, Curve, ParamSpec, Unit as Measure};

use crate::player::{Desk, Hands, Kind, Panel, fitting};

type Status = i32;
type This = *mut c_void;

/// Four letters as a number, which is how Apple names kinds of things.
const fn code(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

/// An instrument that is played by notes.
pub const TYPE: u32 = code(b"aumu");
/// Songs in other programs find the plugin by these two. This one is a trial;
/// the real one will need another.
pub const SUBTYPE: u32 = code(b"tst1");
pub const MAKER: u32 = code(b"Inrd");
pub const NAME: &str = "innards: prism (test)";
const DEVICE: &str = "prism";

const NO_SUCH_PROPERTY: Status = -10879;
const NO_SUCH_KNOB: Status = -10878;
const NO_SUCH_ELEMENT: Status = -10877;
const DOES_NOT_START: Status = -10875;
const TOO_LONG: Status = -10874;
const NO_SUCH_FORMAT: Status = -10868;
const NOT_STARTED: Status = -10867;
const NO_SUCH_SCOPE: Status = -10866;
const READ_ONLY: Status = -10865;
const WRONG_VALUE: Status = -10851;
const STARTED: Status = -10849;
const WRONG_ARGUMENT: Status = -50;

const GLOBAL: u32 = 0;
const INPUT: u32 = 1;
const OUTPUT: u32 = 2;

mod property {
    pub const CLASS_INFO: u32 = 0;
    pub const SAMPLE_RATE: u32 = 2;
    pub const PARAMETER_LIST: u32 = 3;
    pub const PARAMETER_INFO: u32 = 4;
    pub const STREAM_FORMAT: u32 = 8;
    pub const ELEMENT_COUNT: u32 = 11;
    pub const LATENCY: u32 = 12;
    pub const CHANNELS: u32 = 13;
    pub const MOST_FRAMES: u32 = 14;
    pub const VALUE_NAMES: u32 = 16;
    pub const TAIL: u32 = 20;
    pub const LAST_ERROR: u32 = 22;
    pub const PRESETS: u32 = 24;
    pub const HOST: u32 = 27;
    pub const CURRENT_PRESET: u32 = 28;
    pub const TEXT_OF_VALUE: u32 = 33;
    pub const CLUMP_NAME: u32 = 35;
    pub const PRESET: u32 = 36;
    pub const OFFLINE: u32 = 37;
    pub const INSTRUMENTS: u32 = 1000;
    pub const PLAYS_NOTES: u32 = 1014;
}

const PRE_RENDER: u32 = 1 << 2;
const POST_RENDER: u32 = 1 << 3;
const SILENCE: u32 = 1 << 4;
const FAILED: u32 = 1 << 8;

#[repr(C)]
pub struct Description {
    pub kind: u32,
    pub subtype: u32,
    pub maker: u32,
    pub flags: u32,
    pub flags_mask: u32,
}

type Method = *const c_void;

#[repr(C)]
struct Interface {
    open: unsafe extern "C" fn(This, *mut c_void) -> Status,
    close: unsafe extern "C" fn(This) -> Status,
    lookup: unsafe extern "C" fn(i16) -> Method,
    reserved: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreamFormat {
    pub sample_rate: f64,
    pub format: u32,
    pub flags: u32,
    pub bytes_per_packet: u32,
    pub frames_per_packet: u32,
    pub bytes_per_frame: u32,
    pub channels: u32,
    pub bits: u32,
    pub reserved: u32,
}

const PCM: u32 = code(b"lpcm");
/// Floats, packed, each channel in a buffer of its own.
const FLOATS: u32 = 1 | 1 << 3 | 1 << 5;

impl StreamFormat {
    pub fn stereo(sample_rate: f64) -> Self {
        Self { sample_rate, format: PCM, flags: FLOATS, bytes_per_packet: 4, frames_per_packet: 1, bytes_per_frame: 4, channels: 2, bits: 32, reserved: 0 }
    }
}

const RATES: std::ops::RangeInclusive<f64> = 8_000.0..=384_000.0;

#[repr(C)]
#[derive(Clone, Copy)]
struct Buffer {
    channels: u32,
    bytes: u32,
    data: *mut c_void,
}

/// As many buffers follow as it says.
#[repr(C)]
struct Buffers {
    count: u32,
    first: [Buffer; 1],
}

type RenderProc = unsafe extern "C" fn(This, *mut u32, *const c_void, u32, u32, *mut Buffers) -> Status;
type ListenerProc = unsafe extern "C" fn(This, *mut c_void, u32, u32, u32);

#[repr(C)]
#[derive(Clone, Copy)]
struct Preset {
    number: i32,
    name: CFStringRef,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct HostCalls {
    user: *mut c_void,
    beat: Option<unsafe extern "C" fn(*mut c_void, *mut f64, *mut f64) -> Status>,
    bar: Option<unsafe extern "C" fn(*mut c_void, *mut u32, *mut f32, *mut u32, *mut f64) -> Status>,
    transport: Option<unsafe extern "C" fn(*mut c_void, *mut u8, *mut u8, *mut f64, *mut u8, *mut f64, *mut f64) -> Status>,
    transport2: Option<unsafe extern "C" fn(*mut c_void, *mut u8, *mut u8, *mut u8, *mut f64, *mut u8, *mut f64, *mut f64) -> Status>,
}

const NOBODY: HostCalls = HostCalls { user: null_mut(), beat: None, bar: None, transport: None, transport2: None };

#[repr(C)]
struct KnobInfo {
    name: [c_char; 52],
    unit_name: CFStringRef,
    clump: u32,
    cf_name: CFStringRef,
    unit: u32,
    min: f32,
    max: f32,
    default: f32,
    flags: u32,
}

#[repr(C)]
struct TextOfValue {
    knob: u32,
    value: *const f32,
    text: CFStringRef,
}

#[repr(C)]
struct ClumpName {
    id: u32,
    wanted: u32,
    text: CFStringRef,
}

#[repr(C)]
struct KnobEvent {
    scope: u32,
    element: u32,
    knob: u32,
    /// 1 = at once, 2 = over a while.
    kind: u32,
    /// At once: frame, value. Over a while: frame, length, first and last value.
    what: [u32; 4],
}

#[repr(C)]
struct NoteParams {
    count: u32,
    pitch: f32,
    velocity: f32,
}

/// Somebody's knob, for those who listen to it.
#[repr(C)]
struct Address {
    unit: *mut c_void,
    knob: u32,
    scope: u32,
    element: u32,
}

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AUParameterListenerNotify(listener: *mut c_void, object: *mut c_void, what: *const Address) -> Status;
}

/// What stays the same for all that were opened.
struct Common {
    kind: Arc<Kind>,
    names: Vec<CFString>,
    presets: Vec<Preset>,
}

// SAFETY: strings and numbers that nobody changes any more.
unsafe impl Send for Common {}
unsafe impl Sync for Common {}

fn common() -> Option<&'static Common> {
    static COMMON: OnceLock<Option<Common>> = OnceLock::new();
    let make = || {
        let kind = Arc::new(Kind::new(DEVICE, 44_100.0).ok()?);
        let presets = kind.presets.iter().enumerate();
        // Never dropped, so the names stay.
        let presets = presets.map(|(i, p)| Preset { number: i as i32, name: keep(CFString::new(p.name)) }).collect();
        let names = kind.knobs.iter().map(|k| CFString::new(&k.spec.name)).collect();
        Some(Common { kind, names, presets })
    };
    COMMON.get_or_init(make).as_ref()
}

/// For someone else, who has to release it.
fn keep(s: CFString) -> CFStringRef {
    let r = s.as_concrete_TypeRef();
    std::mem::forget(s);
    r
}

/// Behind the lock of those who aren't in a hurry.
struct Control {
    desk: Desk,
    rate: f64,
    most: u32,
    /// Number and name; negative ones are somebody's own.
    preset: (i32, String),
    offline: u32,
}

/// Behind the lock of the thread that makes sound.
struct Sound {
    hands: Hands,
    sides: [Vec<f32>; 2],
}

type Notify = (RenderProc, usize);

#[repr(C)]
struct Unit {
    /// Has to come first.
    interface: Interface,
    instance: AtomicPtr<c_void>,
    common: &'static Common,
    panel: Arc<Panel>,
    control: Mutex<Control>,
    sound: Mutex<Option<Sound>>,
    host: Mutex<HostCalls>,
    listeners: Mutex<Vec<(u32, ListenerProc, usize)>>,
    notify: Mutex<Vec<Notify>>,
    /// What the sound thread has to know without waiting.
    started: AtomicBool,
    most: AtomicU32,
    error: AtomicI32,
}

/// How many may want to know of each buffer.
const NOTIFIED: usize = 16;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// macOS asks this for a new one. Its name is in Info.plist.
///
/// # Safety
/// For macOS to call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn innards_audio_unit(_: *const Description) -> *mut c_void {
    let make = || {
        let common = common()?;
        let desk = Desk::new(common.kind.clone());
        let unit = Unit {
            interface: Interface { open, close, lookup, reserved: null_mut() },
            instance: AtomicPtr::new(null_mut()),
            common,
            panel: desk.panel.clone(),
            control: Mutex::new(Control { desk, rate: 44_100.0, most: 1156, preset: (-1, "Untitled".into()), offline: 0 }),
            sound: Mutex::new(None),
            host: Mutex::new(NOBODY),
            listeners: Mutex::default(),
            notify: Mutex::default(),
            started: AtomicBool::new(false),
            most: AtomicU32::new(1156),
            error: AtomicI32::new(0),
        };
        Some(Box::into_raw(Box::new(unit)) as *mut c_void)
    };
    catch_unwind(make).ok().flatten().unwrap_or(null_mut())
}

unsafe extern "C" fn open(this: This, instance: *mut c_void) -> Status {
    // SAFETY: `this` is what `innards_audio_unit` made.
    unsafe { &*(this as *const Unit) }.instance.store(instance, Ordering::Release);
    0
}

unsafe extern "C" fn close(this: This) -> Status {
    // SAFETY: the last call for it.
    let unit = unsafe { Box::from_raw(this as *mut Unit) };
    let _ = catch_unwind(AssertUnwindSafe(|| drop(unit)));
    0
}

unsafe extern "C" fn lookup(selector: i16) -> Method {
    match selector {
        0x0001 => initialize as *const c_void,
        0x0002 => uninitialize as *const c_void,
        0x0003 => property_info as *const c_void,
        0x0004 => get_property as *const c_void,
        0x0005 => set_property as *const c_void,
        0x0006 => get_parameter as *const c_void,
        0x0007 => set_parameter as *const c_void,
        0x0009 => reset as *const c_void,
        0x000a => add_listener as *const c_void,
        0x000b => remove_listener as *const c_void,
        0x000e => render as *const c_void,
        0x000f => add_notify as *const c_void,
        0x0010 => remove_notify as *const c_void,
        0x0011 => schedule_parameters as *const c_void,
        0x0012 => remove_listener_with_user as *const c_void,
        0x0101 => midi as *const c_void,
        0x0102 => sysex as *const c_void,
        0x0105 => start_note as *const c_void,
        0x0106 => stop_note as *const c_void,
        _ => null(),
    }
}

/// Run `f` for what `this` is. Nothing that goes wrong in here may end the
/// other program.
fn with(this: This, f: impl FnOnce(&Unit) -> Result<(), Status>) -> Status {
    // SAFETY: macOS passes on what `innards_audio_unit` made, until `close`.
    let unit = unsafe { &*(this as *const Unit) };
    match catch_unwind(AssertUnwindSafe(|| f(unit))) {
        Ok(Ok(())) => 0,
        Ok(Err(e)) => e,
        Err(_) => WRONG_ARGUMENT,
    }
}

unsafe extern "C" fn initialize(this: This) -> Status {
    let mut late = false;
    let status = with(this, |u| {
        if u.started.load(Ordering::Acquire) {
            return Ok(());
        }
        let mut c = lock(&u.control);
        let before = c.desk.latency() as f64;
        let rate = c.rate;
        let hands = c.desk.start(rate as f32).map_err(|_| DOES_NOT_START)?;
        let side = || vec![0.0; c.most as usize];
        *lock(&u.sound) = Some(Sound { hands, sides: [side(), side()] });
        u.most.store(c.most, Ordering::Release);
        u.started.store(true, Ordering::Release);
        late = before != c.desk.latency() as f64;
        Ok(())
    });
    if status == 0 && late {
        return with(this, |u| {
            u.tell(property::LATENCY);
            Ok(())
        });
    }
    status
}

unsafe extern "C" fn uninitialize(this: This) -> Status {
    with(this, |u| {
        u.started.store(false, Ordering::Release);
        *lock(&u.sound) = None;
        lock(&u.control).desk.stop();
        Ok(())
    })
}

unsafe extern "C" fn reset(this: This, _scope: u32, _element: u32) -> Status {
    with(this, |u| {
        if let Some(s) = &mut *lock(&u.sound) {
            s.hands.reset();
        }
        Ok(())
    })
}

/// A property's value on its way out.
enum Value {
    Bytes(Vec<u8>),
    /// Retained for the one who asked.
    Object(*const c_void),
}

fn bytes<T: Copy>(x: &[T]) -> Value {
    // SAFETY: only for the plain numbers and pointers above, without gaps.
    Value::Bytes(unsafe { std::slice::from_raw_parts(x.as_ptr() as *const u8, size_of_val(x)) }.to_vec())
}

/// Size, and whether it can be set.
fn describe(u: &Unit, id: u32, scope: u32, element: u32) -> Result<(usize, bool), Status> {
    use property::*;
    let kind = &u.common.kind;
    let global = |x| if scope == GLOBAL { Ok(x) } else { Err(NO_SUCH_SCOPE) };
    let output = |x| match (scope, element) {
        (OUTPUT | GLOBAL, 0) => Ok(x),
        (OUTPUT | GLOBAL | INPUT, _) => Err(NO_SUCH_ELEMENT),
        _ => Err(NO_SUCH_SCOPE),
    };
    let knob = |x| {
        global(x)?;
        kind.knob(element).ok_or(NO_SUCH_KNOB)
    };
    const POINTER: usize = size_of::<*const c_void>();
    match id {
        CLASS_INFO => global((POINTER, true)),
        SAMPLE_RATE => output((8, true)),
        PARAMETER_LIST => Ok((if scope == GLOBAL { kind.knobs.len() * 4 } else { 0 }, false)),
        PARAMETER_INFO => knob((0, false)).map(|_| (size_of::<KnobInfo>(), false)),
        STREAM_FORMAT => output((size_of::<StreamFormat>(), true)),
        ELEMENT_COUNT => if scope <= OUTPUT { Ok((4, false)) } else { Err(NO_SUCH_SCOPE) },
        LATENCY | TAIL => global((8, false)),
        CHANNELS => global((4, false)),
        MOST_FRAMES | OFFLINE => global((4, true)),
        VALUE_NAMES => match kind.knobs[knob((0, false))?].spec.choices.is_empty() {
            true => Err(NO_SUCH_PROPERTY),
            false => Ok((POINTER, false)),
        },
        LAST_ERROR | INSTRUMENTS | PLAYS_NOTES => global((4, false)),
        PRESETS => global((POINTER, false)),
        HOST => global((size_of::<HostCalls>(), true)),
        PRESET | CURRENT_PRESET => global((size_of::<Preset>(), true)),
        TEXT_OF_VALUE => global((size_of::<TextOfValue>(), false)),
        CLUMP_NAME => global((size_of::<ClumpName>(), false)),
        _ => Err(NO_SUCH_PROPERTY),
    }
}

unsafe extern "C" fn property_info(this: This, id: u32, scope: u32, element: u32, size: *mut u32, writable: *mut u8) -> Status {
    with(this, |u| {
        let (n, w) = describe(u, id, scope, element)?;
        // SAFETY: both may be missing.
        unsafe {
            if let Some(s) = size.as_mut() {
                *s = n as u32;
            }
            if let Some(x) = writable.as_mut() {
                *x = w as u8;
            }
        }
        Ok(())
    })
}

unsafe extern "C" fn get_property(this: This, id: u32, scope: u32, element: u32, out: *mut c_void, size: *mut u32) -> Status {
    with(this, |u| {
        let (n, _) = describe(u, id, scope, element)?;
        // SAFETY: always there, as the header says.
        let size = unsafe { size.as_mut() }.ok_or(WRONG_ARGUMENT)?;
        if out.is_null() {
            *size = n as u32;
            return Ok(());
        }
        // Lists may be asked for in part. Half of anything else is no use.
        if (*size as usize) < n && id != property::PARAMETER_LIST {
            return Err(WRONG_VALUE);
        }
        // SAFETY: `out` has room for `size` bytes, which was checked.
        unsafe {
            match id {
                property::TEXT_OF_VALUE => text_of_value(u, &mut *(out as *mut TextOfValue))?,
                property::CLUMP_NAME => clump_name(u, &mut *(out as *mut ClumpName))?,
                _ => match value(u, id, scope, element)? {
                    Value::Bytes(b) => {
                        let n = b.len().min(*size as usize);
                        std::ptr::copy_nonoverlapping(b.as_ptr(), out as *mut u8, n);
                        *size = n as u32;
                        return Ok(());
                    }
                    Value::Object(o) => (out as *mut *const c_void).write_unaligned(o),
                },
            }
        }
        *size = n as u32;
        Ok(())
    })
}

fn value(u: &Unit, id: u32, scope: u32, element: u32) -> Result<Value, Status> {
    use property::*;
    let kind = &u.common.kind;
    Ok(match id {
        CLASS_INFO => Value::Object(class_info(&lock(&u.control))),
        SAMPLE_RATE => bytes(&[lock(&u.control).rate]),
        PARAMETER_LIST if scope == GLOBAL => bytes(&kind.knobs.iter().map(|k| k.id).collect::<Vec<_>>()),
        PARAMETER_LIST => Value::Bytes(Vec::new()),
        PARAMETER_INFO => {
            let i = kind.knob(element).ok_or(NO_SUCH_KNOB)?;
            let info = knob_info(u, i);
            // SAFETY: all of it was zero before it was filled in, gaps too.
            Value::Bytes(unsafe { std::slice::from_raw_parts(info.as_ptr() as *const u8, size_of::<KnobInfo>()) }.to_vec())
        }
        STREAM_FORMAT => {
            let f = StreamFormat::stereo(lock(&u.control).rate);
            // SAFETY: plain numbers without gaps.
            Value::Bytes(unsafe { std::slice::from_raw_parts(&raw const f as *const u8, size_of::<StreamFormat>()) }.to_vec())
        }
        ELEMENT_COUNT => bytes(&[(scope != INPUT) as u32]),
        LATENCY => {
            let c = lock(&u.control);
            bytes(&[c.desk.latency() as f64 / c.rate])
        }
        TAIL => bytes(&[kind.tail as f64]),
        CHANNELS => bytes(&[0i16, 2]),
        MOST_FRAMES => bytes(&[lock(&u.control).most]),
        OFFLINE => bytes(&[lock(&u.control).offline]),
        VALUE_NAMES => {
            let spec = &kind.knobs[kind.knob(element).ok_or(NO_SUCH_KNOB)?].spec;
            let names: Vec<_> = spec.choices.iter().map(|c| CFString::new(c)).collect();
            let list = CFArray::from_CFTypes(&names);
            let r = list.as_concrete_TypeRef();
            std::mem::forget(list);
            Value::Object(r as *const c_void)
        }
        LAST_ERROR => bytes(&[u.error.swap(0, Ordering::Relaxed)]),
        INSTRUMENTS => bytes(&[0u32]),
        PLAYS_NOTES => bytes(&[1u32]),
        PRESETS => {
            let at: Vec<*const c_void> = u.common.presets.iter().map(|p| p as *const Preset as *const c_void).collect();
            // SAFETY: a list of pointers to what is never dropped.
            let list: CFArrayRef = unsafe { CFArrayCreate(null(), at.as_ptr(), at.len() as isize, null()) };
            Value::Object(list as *const c_void)
        }
        PRESET | CURRENT_PRESET => {
            let c = lock(&u.control);
            let mut b = [0u8; size_of::<Preset>()];
            b[..4].copy_from_slice(&c.preset.0.to_ne_bytes());
            let name = CFString::new(&c.preset.1);
            // The older of the two doesn't hand over the name.
            let name = if id == PRESET { keep(name) } else { u.common.presets.get(c.preset.0 as usize).map_or_else(|| keep(name), |p| p.name) };
            b[size_of::<Preset>() - size_of::<CFStringRef>()..].copy_from_slice(&(name as usize).to_ne_bytes());
            Value::Bytes(b.to_vec())
        }
        HOST => {
            let h = *lock(&u.host);
            // SAFETY: five pointers.
            Value::Bytes(unsafe { std::slice::from_raw_parts(&raw const h as *const u8, size_of::<HostCalls>()) }.to_vec())
        }
        _ => return Err(NO_SUCH_PROPERTY),
    })
}

fn measure(s: &ParamSpec) -> u32 {
    match (s.curve, s.unit) {
        (Curve::Switch, _) => 2,
        (Curve::Steps, _) => 1,
        (_, Measure::Hz) => 8,
        (_, Measure::Seconds) => 4,
        (_, Measure::Db) => 13,
        (_, Measure::Semitones) => 10,
        (_, Measure::Cents) => 9,
        (_, Measure::Beats) => 23,
        (_, Measure::Ratio) => 25,
        (_, Measure::Millis) => 24,
        (_, Measure::Metres) => 19,
        // Percent, too: here they go from 0 to 1.
        _ => 0,
    }
}

fn knob_info(u: &Unit, i: usize) -> Box<std::mem::MaybeUninit<KnobInfo>> {
    const HAS_CLUMP: u32 = 1 << 20;
    const HAS_TEXT: u32 = 1 << 21;
    const LOGARITHMIC: u32 = 1 << 22;
    const FINE: u32 = 1 << 23;
    const HAS_NAME: u32 = 1 << 27;
    const READ_AND_WRITE: u32 = 3 << 30;
    let k = &u.common.kind.knobs[i];
    let mut info = Box::new(std::mem::MaybeUninit::<KnobInfo>::zeroed());
    // SAFETY: zero is a fine value for all of it.
    let x = unsafe { info.assume_init_mut() };
    // Cut where a letter ends, with a zero after it.
    let mut end = k.spec.name.len().min(51);
    while !k.spec.name.is_char_boundary(end) {
        end -= 1;
    }
    for (to, from) in x.name.iter_mut().zip(&k.spec.name.as_bytes()[..end]) {
        *to = *from as c_char;
    }
    x.cf_name = u.common.names[i].as_concrete_TypeRef();
    x.unit = measure(&k.spec);
    (x.min, x.max, x.default) = (k.spec.min, k.spec.max, k.spec.default);
    x.flags = READ_AND_WRITE | HAS_NAME | HAS_TEXT;
    if !k.spec.is_stepped() {
        x.flags |= FINE;
    }
    if k.spec.curve == Curve::Log && k.spec.min > 0.0 {
        x.flags |= LOGARITHMIC;
    }
    if let Some(s) = k.section {
        // 0 is Apple's own.
        (x.clump, x.flags) = (s as u32 + 1, x.flags | HAS_CLUMP);
    }
    info
}

/// # Safety
/// `t.value` is a number or null.
unsafe fn text_of_value(u: &Unit, t: &mut TextOfValue) -> Result<(), Status> {
    let i = u.common.kind.knob(t.knob).ok_or(NO_SUCH_KNOB)?;
    let v = unsafe { t.value.as_ref() }.copied().unwrap_or_else(|| u.panel.value(i));
    t.text = keep(CFString::new(&u.common.kind.knobs[i].spec.format(v)));
    Ok(())
}

fn clump_name(u: &Unit, c: &mut ClumpName) -> Result<(), Status> {
    let title = (c.id as usize).checked_sub(1).and_then(|i| u.common.kind.sections.get(i)).ok_or(WRONG_VALUE)?;
    let short: String = title.chars().take(if c.wanted as i32 > 0 { c.wanted as usize } else { usize::MAX }).collect();
    c.text = keep(CFString::new(&short));
    Ok(())
}

/// All that a song in another program keeps, in the shape that Apple wants.
fn class_info(c: &Control) -> *const c_void {
    let number = |x: u32| CFNumber::from(x as i32).as_CFType();
    let data = CFData::from_buffer(c.desk.save().as_bytes()).as_CFType();
    let mut pairs = vec![
        ("version", number(0)),
        ("type", number(TYPE)),
        ("subtype", number(SUBTYPE)),
        ("manufacturer", number(MAKER)),
        ("name", CFString::new(&c.preset.1).as_CFType()),
        ("data", data),
    ];
    if c.preset.0 >= 0 {
        pairs.push(("preset-number", number(c.preset.0 as u32)));
    }
    let pairs: Vec<(CFString, CFType)> = pairs.into_iter().map(|(k, v)| (CFString::new(k), v)).collect();
    let d = CFDictionary::from_CFType_pairs(&pairs);
    let r = d.as_concrete_TypeRef();
    std::mem::forget(d);
    r as *const c_void
}

/// # Safety
/// `at` is an object of Core Foundation or null.
unsafe fn restore(c: &mut Control, at: *const c_void) -> Result<(), Status> {
    // SAFETY: as above.
    let d: CFDictionary<CFString, CFType> = unsafe {
        if at.is_null() || CFGetTypeID(at) != CFDictionaryGetTypeID() {
            return Err(WRONG_VALUE);
        }
        TCFType::wrap_under_get_rule(at as CFDictionaryRef)
    };
    let get = |k: &str| d.find(CFString::new(k)).map(|v| v.clone());
    let number = |k: &str| get(k)?.downcast::<CFNumber>()?.to_i32();
    if number("type") != Some(TYPE as i32) || number("subtype") != Some(SUBTYPE as i32) || number("manufacturer") != Some(MAKER as i32) {
        return Err(WRONG_VALUE);
    }
    let name = get("name").and_then(|v| v.downcast::<CFString>()).map(|s| s.to_string());
    let data = get("data").and_then(|v| v.downcast::<CFData>()).ok_or(WRONG_VALUE)?;
    let text = std::str::from_utf8(data.bytes()).map_err(|_| WRONG_VALUE)?;
    c.desk.restore(text).map_err(|_| WRONG_VALUE)?;
    // Its number counts only as long as it is still the same one.
    let n = number("preset-number").filter(|n| Some(*n as usize) == c.desk.preset_number()).unwrap_or(-1);
    c.preset = (n, name.unwrap_or_else(|| "Untitled".into()));
    Ok(())
}

unsafe extern "C" fn set_property(this: This, id: u32, scope: u32, element: u32, data: *const c_void, size: u32) -> Status {
    use property::*;
    let mut news: &[u32] = &[];
    let mut knobs = false;
    let status = with(this, |u| {
        let (n, writable) = describe(u, id, scope, element)?;
        if !writable {
            return Err(READ_ONLY);
        }
        // Older programs know fewer of the host's calls.
        if data.is_null() || (size as usize) < n && id != HOST {
            return Err(WRONG_VALUE);
        }
        let started = u.started.load(Ordering::Acquire);
        // SAFETY: `data` is as long as it has to be, which was checked.
        unsafe {
            match id {
                SAMPLE_RATE | STREAM_FORMAT => {
                    let rate = if id == SAMPLE_RATE {
                        (data as *const f64).read_unaligned()
                    } else {
                        let f = (data as *const StreamFormat).read_unaligned();
                        // Whether it is packed doesn't matter with 32 of 32 bits.
                        let same = StreamFormat { flags: f.flags | 1 << 3, reserved: 0, ..f } == StreamFormat::stereo(f.sample_rate);
                        same.then_some(f.sample_rate).ok_or(NO_SUCH_FORMAT)?
                    };
                    if !RATES.contains(&rate) {
                        return Err(NO_SUCH_FORMAT);
                    }
                    let mut c = lock(&u.control);
                    if rate != c.rate {
                        if started {
                            return Err(STARTED);
                        }
                        c.rate = rate;
                        news = &[STREAM_FORMAT, SAMPLE_RATE, LATENCY];
                    }
                }
                MOST_FRAMES => {
                    let most = (data as *const u32).read_unaligned();
                    if most == 0 || most > 1 << 20 {
                        return Err(WRONG_VALUE);
                    }
                    let mut c = lock(&u.control);
                    if most != c.most {
                        if started {
                            return Err(STARTED);
                        }
                        c.most = most;
                        news = &[MOST_FRAMES];
                    }
                }
                OFFLINE => lock(&u.control).offline = (data as *const u32).read_unaligned(),
                HOST => {
                    let mut h = NOBODY;
                    std::ptr::copy_nonoverlapping(data as *const u8, &raw mut h as *mut u8, n.min(size as usize) / 8 * 8);
                    *lock(&u.host) = h;
                }
                CLASS_INFO => {
                    let mut c = lock(&u.control);
                    make_room(u, &c.desk);
                    restore(&mut c, (data as *const *const c_void).read_unaligned())?;
                    (news, knobs) = (&[PRESET, CURRENT_PRESET], true);
                }
                PRESET | CURRENT_PRESET => {
                    let p = (data as *const Preset).read_unaligned();
                    let mut c = lock(&u.control);
                    if p.number >= 0 {
                        make_room(u, &c.desk);
                        if !c.desk.load_preset(p.number as usize) {
                            return Err(WRONG_VALUE);
                        }
                        c.preset = (p.number, u.common.kind.presets[p.number as usize].name.into());
                        knobs = true;
                    } else {
                        // Somebody's own, which comes by itself. Only its name is new.
                        if p.name.is_null() {
                            return Err(WRONG_VALUE);
                        }
                        c.preset = (p.number, CFString::wrap_under_get_rule(p.name).to_string());
                    }
                    news = &[PRESET, CURRENT_PRESET];
                }
                _ => return Err(READ_ONLY),
            }
        }
        Ok(())
    });
    if status != 0 {
        return status;
    }
    // Now that all locks are open: they may want to look at it at once.
    with(this, |u| {
        news.iter().for_each(|id| u.tell(*id));
        if knobs {
            let any = Address { unit: u.instance.load(Ordering::Acquire), knob: u32::MAX, scope: GLOBAL, element: 0 };
            // SAFETY: tells whoever listens to any knob of this one.
            unsafe { AUParameterListenerNotify(null_mut(), null_mut(), &any) };
        }
        Ok(())
    })
}

/// Voices that wait to be changed are taken by the thread that makes sound.
/// If nothing plays, nobody takes them.
fn make_room(u: &Unit, desk: &Desk) {
    if !desk.is_free()
        && let Some(s) = &mut *lock(&u.sound)
    {
        s.hands.catch_up();
    }
}

impl Unit {
    fn tell(&self, id: u32) {
        let all = lock(&self.listeners).clone();
        let instance = self.instance.load(Ordering::Acquire);
        let scope = if matches!(id, property::STREAM_FORMAT | property::SAMPLE_RATE) { OUTPUT } else { GLOBAL };
        for (_, proc, user) in all.iter().filter(|l| l.0 == id) {
            // SAFETY: they asked for it.
            unsafe { proc(*user as This, instance, id, scope, 0) };
        }
    }

    /// Song time at the start of this buffer.
    fn clock(&self) -> Clock {
        let mut clock = Clock::default();
        let Some(h) = self.host.try_lock().ok().map(|h| *h) else { return clock };
        // SAFETY: the other program gave these to be called from here.
        unsafe {
            let (mut beat, mut tempo) = (0.0, 0.0);
            if let Some(f) = h.beat
                && f(h.user, &mut beat, &mut tempo) == 0
            {
                if beat.is_finite() {
                    clock.beat = beat;
                }
                if (1.0..=1000.0).contains(&tempo) {
                    clock.bpm = tempo as f32;
                }
            }
            let (mut playing, mut changed, mut looping, mut recording) = (0u8, 0u8, 0u8, 0u8);
            let (mut at, mut from, mut to) = (0.0, 0.0, 0.0);
            let known = if let Some(f) = h.transport2 {
                f(h.user, &mut playing, &mut recording, &mut changed, &mut at, &mut looping, &mut from, &mut to) == 0
            } else if let Some(f) = h.transport {
                f(h.user, &mut playing, &mut changed, &mut at, &mut looping, &mut from, &mut to) == 0
            } else {
                false
            };
            clock.playing = known && playing != 0;
        }
        clock
    }
}

unsafe extern "C" fn add_listener(this: This, id: u32, proc: Option<ListenerProc>, user: *mut c_void) -> Status {
    with(this, |u| {
        lock(&u.listeners).push((id, proc.ok_or(WRONG_ARGUMENT)?, user as usize));
        Ok(())
    })
}

unsafe extern "C" fn remove_listener(this: This, id: u32, proc: Option<ListenerProc>) -> Status {
    with(this, |u| {
        lock(&u.listeners).retain(|l| (l.0, Some(l.1 as usize)) != (id, proc.map(|p| p as usize)));
        Ok(())
    })
}

unsafe extern "C" fn remove_listener_with_user(this: This, id: u32, proc: Option<ListenerProc>, user: *mut c_void) -> Status {
    with(this, |u| {
        lock(&u.listeners).retain(|l| (l.0, Some(l.1 as usize), l.2) != (id, proc.map(|p| p as usize), user as usize));
        Ok(())
    })
}

unsafe extern "C" fn add_notify(this: This, proc: Option<RenderProc>, user: *mut c_void) -> Status {
    with(this, |u| {
        let mut all = lock(&u.notify);
        if all.len() == NOTIFIED {
            return Err(WRONG_ARGUMENT);
        }
        all.push((proc.ok_or(WRONG_ARGUMENT)?, user as usize));
        Ok(())
    })
}

unsafe extern "C" fn remove_notify(this: This, proc: Option<RenderProc>, user: *mut c_void) -> Status {
    with(this, |u| {
        lock(&u.notify).retain(|n| (Some(n.0 as usize), n.1) != (proc.map(|p| p as usize), user as usize));
        Ok(())
    })
}

unsafe extern "C" fn get_parameter(this: This, id: u32, scope: u32, _element: u32, out: *mut f32) -> Status {
    with(this, |u| {
        if scope != GLOBAL {
            return Err(NO_SUCH_SCOPE);
        }
        let i = u.common.kind.knob(id).ok_or(NO_SUCH_KNOB)?;
        // SAFETY: always there, as the header says.
        *unsafe { out.as_mut() }.ok_or(WRONG_ARGUMENT)? = u.panel.value(i);
        Ok(())
    })
}

fn turn(u: &Unit, id: u32, scope: u32, v: f32, frame: u32) -> Result<(), Status> {
    if scope != GLOBAL {
        return Err(NO_SUCH_SCOPE);
    }
    let i = u.common.kind.knob(id).ok_or(NO_SUCH_KNOB)?;
    let v = fitting(&u.common.kind.knobs[i].spec, v).ok_or(WRONG_VALUE)?;
    u.panel.turn(i, v, frame);
    Ok(())
}

unsafe extern "C" fn set_parameter(this: This, id: u32, scope: u32, _element: u32, v: f32, frame: u32) -> Status {
    with(this, |u| turn(u, id, scope, v, frame))
}

unsafe extern "C" fn schedule_parameters(this: This, events: *const KnobEvent, n: u32) -> Status {
    with(this, |u| {
        if n == 0 {
            return Ok(());
        }
        if events.is_null() {
            return Err(WRONG_ARGUMENT);
        }
        // SAFETY: there are as many as it says.
        for e in unsafe { std::slice::from_raw_parts(events, n as usize) } {
            let [a, b, _, d] = e.what;
            match e.kind {
                1 => turn(u, e.knob, e.scope, f32::from_bits(b), a)?,
                // No knob says that it can do this. The end is what counts.
                2 => turn(u, e.knob, e.scope, f32::from_bits(d), (a as i32).max(0) as u32)?,
                _ => return Err(WRONG_ARGUMENT),
            }
        }
        Ok(())
    })
}

fn say(u: &Unit, msg: &[u8], frame: u32) -> Result<(), Status> {
    if !u.started.load(Ordering::Acquire) {
        return Err(NOT_STARTED);
    }
    u.panel.midi(msg, frame);
    Ok(())
}

unsafe extern "C" fn midi(this: This, status: u32, a: u32, b: u32, frame: u32) -> Status {
    with(this, |u| {
        let msg = [status as u8, a as u8 & 0x7f, b as u8 & 0x7f];
        // Programs and pressure have one number less.
        let n = if matches!(msg[0] & 0xf0, 0xc0 | 0xd0) { 2 } else { 3 };
        say(u, &msg[..n], frame)
    })
}

unsafe extern "C" fn sysex(this: This, _data: *const u8, _len: u32) -> Status {
    with(this, |u| if u.started.load(Ordering::Acquire) { Ok(()) } else { Err(NOT_STARTED) })
}

/// A note is known by its key.
unsafe extern "C" fn start_note(this: This, _instrument: u32, _group: u32, id: *mut u32, frame: u32, params: *const NoteParams) -> Status {
    with(this, |u| {
        // SAFETY: as the header says; the number may be missing.
        let p = unsafe { params.as_ref() }.filter(|p| p.count >= 2).ok_or(WRONG_ARGUMENT)?;
        let key = p.pitch.round().clamp(0.0, 127.0) as u8;
        say(u, &[0x90, key, p.velocity.round().clamp(1.0, 127.0) as u8], frame)?;
        if let Some(id) = unsafe { id.as_mut() } {
            *id = key as u32;
        }
        Ok(())
    })
}

unsafe extern "C" fn stop_note(this: This, _group: u32, id: u32, frame: u32) -> Status {
    with(this, |u| say(u, &[0x80, (id & 127) as u8, 0], frame))
}

unsafe extern "C" fn render(this: This, flags: *mut u32, time: *const c_void, bus: u32, frames: u32, out: *mut Buffers) -> Status {
    with(this, |u| {
        // The same ones before and after, whoever comes or goes meanwhile.
        let mut told: [Option<Notify>; NOTIFIED] = [None; NOTIFIED];
        if let Ok(all) = u.notify.try_lock() {
            told.iter_mut().zip(all.iter()).for_each(|(a, b)| *a = Some(*b));
        }
        // SAFETY: may be missing.
        let given = unsafe { flags.as_ref() }.copied().unwrap_or(0);
        let tell = |more: u32| {
            for (proc, user) in told.iter().flatten() {
                let mut f = given | more;
                // SAFETY: they asked for it.
                unsafe { proc(*user as This, &mut f, time, bus, frames, out) };
            }
        };
        tell(PRE_RENDER);
        // SAFETY: `out` is what the header says, or null.
        let done = unsafe { fill(u, bus, frames, out) };
        // SAFETY: may be missing.
        if let (Ok(silent), Some(f)) = (done, unsafe { flags.as_mut() }) {
            *f = if silent { *f | SILENCE } else { *f & !SILENCE };
        }
        if let Err(e) = done {
            u.error.store(e, Ordering::Relaxed);
        }
        tell(POST_RENDER | if done.is_err() { FAILED } else { 0 });
        done.map(|_| ())
    })
}

/// Whether it is silent.
///
/// # Safety
/// `out` is null or a list of buffers for as many frames, or without any.
unsafe fn fill(u: &Unit, bus: u32, frames: u32, out: *mut Buffers) -> Result<bool, Status> {
    if !u.started.load(Ordering::Acquire) {
        return Err(NOT_STARTED);
    }
    if bus != 0 {
        return Err(NO_SUCH_ELEMENT);
    }
    if frames > u.most.load(Ordering::Acquire) {
        return Err(TOO_LONG);
    }
    if out.is_null() || unsafe { (*out).count } != 2 {
        return Err(WRONG_ARGUMENT);
    }
    // SAFETY: there are two, one after the other.
    let buffers = unsafe { std::slice::from_raw_parts_mut(&raw mut (*out).first as *mut Buffer, 2) };
    let n = frames as usize;
    if buffers.iter().any(|b| !b.data.is_null() && (b.bytes as usize) < n * 4) {
        return Err(WRONG_ARGUMENT);
    }
    let clock = u.clock();
    let Some(mut sound) = u.sound.try_lock().ok().filter(|s| s.is_some()) else {
        // Somebody is just resetting it. There is nothing of our own to give.
        if buffers.iter().any(|b| b.data.is_null()) {
            return Err(NOT_STARTED);
        }
        for b in buffers {
            // SAFETY: long enough, which was checked.
            unsafe { std::ptr::write_bytes(b.data as *mut u8, 0, n * 4) };
            b.bytes = frames * 4;
        }
        return Ok(true);
    };
    let Some(Sound { hands, sides: [left, right] }) = &mut *sound else { return Err(NOT_STARTED) };
    hands.play(&clock, &mut left[..n], &mut right[..n]);
    for (b, side) in buffers.iter_mut().zip([left, right]) {
        if b.data.is_null() {
            // It stays as it is until the next call.
            b.data = side.as_mut_ptr() as *mut c_void;
        } else {
            // SAFETY: long enough, which was checked.
            unsafe { std::ptr::copy_nonoverlapping(side.as_ptr(), b.data as *mut f32, n) };
        }
        b.bytes = frames * 4;
    }
    Ok(hands.is_silent())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the headers have it on a Mac with 64 bits.
    #[test]
    fn everything_has_its_size() {
        assert_eq!(size_of::<StreamFormat>(), 40);
        assert_eq!(size_of::<Preset>(), 16);
        assert_eq!(size_of::<HostCalls>(), 40);
        assert_eq!(size_of::<KnobInfo>(), 104);
        assert_eq!(size_of::<TextOfValue>(), 24);
        assert_eq!(size_of::<ClumpName>(), 16);
        assert_eq!(size_of::<KnobEvent>(), 32);
        assert_eq!(size_of::<Address>(), 24);
        assert_eq!(std::mem::offset_of!(Buffers, first), 8);
    }
}
