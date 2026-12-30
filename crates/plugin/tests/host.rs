//! The Audio Unit as another program sees it: found, opened and played by the
//! same calls that Logic or GarageBand use.
#![cfg(target_os = "macos")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};

use core_foundation::base::TCFType;
use core_foundation::string::{CFString, CFStringRef};
use innards_engine::{Clock, CompileOptions, Event, Host, Timed};
use innards_plugin::au::{Description, MAKER, NAME, SUBTYPE, StreamFormat, TYPE, innards_audio_unit};

thread_local!(static ASKED: Cell<usize> = const { Cell::new(0) });

/// Counts how often a thread asks for memory.
struct Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let _ = ASKED.try_with(|a| a.set(a.get() + 1));
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let _ = ASKED.try_with(|a| a.set(a.get() + 1));
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static MEMORY: Counting = Counting;

#[repr(C)]
struct Buffers {
    count: u32,
    sides: [Side; 2],
}

#[repr(C)]
struct Side {
    channels: u32,
    bytes: u32,
    data: *mut f32,
}

#[repr(C)]
struct Stamp {
    sample: f64,
    rest: [u64; 5],
    flags: u32,
    reserved: u32,
}

#[repr(C)]
struct Preset {
    number: i32,
    name: CFStringRef,
}

type Raw = *mut c_void;

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioComponentRegister(d: *const Description, name: CFStringRef, version: u32, make: unsafe extern "C" fn(*const Description) -> Raw) -> Raw;
    fn AudioComponentFindNext(after: Raw, d: *const Description) -> Raw;
    fn AudioComponentInstanceNew(c: Raw, out: *mut Raw) -> i32;
    fn AudioComponentInstanceDispose(u: Raw) -> i32;
    fn AudioUnitInitialize(u: Raw) -> i32;
    fn AudioUnitUninitialize(u: Raw) -> i32;
    fn AudioUnitReset(u: Raw, scope: u32, element: u32) -> i32;
    fn AudioUnitGetProperty(u: Raw, id: u32, scope: u32, element: u32, out: *mut c_void, size: *mut u32) -> i32;
    fn AudioUnitSetProperty(u: Raw, id: u32, scope: u32, element: u32, data: *const c_void, size: u32) -> i32;
    fn AudioUnitGetParameter(u: Raw, id: u32, scope: u32, element: u32, out: *mut f32) -> i32;
    fn AudioUnitSetParameter(u: Raw, id: u32, scope: u32, element: u32, v: f32, frame: u32) -> i32;
    fn AudioUnitRender(u: Raw, flags: *mut u32, t: *const Stamp, bus: u32, frames: u32, out: *mut Buffers) -> i32;
    fn MusicDeviceMIDIEvent(u: Raw, status: u32, a: u32, b: u32, frame: u32) -> i32;
}

const RATE: f64 = 48_000.0;

struct Unit(Raw, f64);
unsafe impl Send for Unit {}
unsafe impl Sync for Unit {}

impl Unit {
    fn open() -> Unit {
        static ONCE: Once = Once::new();
        let d = Description { kind: TYPE, subtype: SUBTYPE, maker: MAKER, flags: 0, flags_mask: 0 };
        ONCE.call_once(|| {
            let name = CFString::new(NAME);
            assert!(!unsafe { AudioComponentRegister(&d, name.as_concrete_TypeRef(), 1, innards_audio_unit) }.is_null());
        });
        let mut u = null_mut();
        unsafe {
            let c = AudioComponentFindNext(null_mut(), &d);
            assert!(!c.is_null());
            assert_eq!(AudioComponentInstanceNew(c, &mut u), 0);
        }
        Unit(u, 0.0)
    }
    fn ready() -> Unit {
        let u = Unit::open();
        assert_eq!(u.set(8, 2, 0, &StreamFormat::stereo(RATE)), 0);
        assert_eq!(u.set(14, 0, 0, &1024u32), 0);
        assert_eq!(unsafe { AudioUnitInitialize(u.0) }, 0);
        u
    }
    fn set<T>(&self, id: u32, scope: u32, element: u32, x: &T) -> i32 {
        unsafe { AudioUnitSetProperty(self.0, id, scope, element, x as *const T as *const c_void, size_of::<T>() as u32) }
    }
    fn get<T: Copy>(&self, id: u32, scope: u32, element: u32, start: T) -> T {
        let (mut x, mut n) = (start, size_of::<T>() as u32);
        assert_eq!(unsafe { AudioUnitGetProperty(self.0, id, scope, element, &raw mut x as *mut c_void, &mut n) }, 0, "property {id}");
        x
    }
    fn knobs(&self) -> Vec<u32> {
        self.get(3, 0, 0, [0u32; 256]).into_iter().take_while(|id| *id != 0).collect()
    }
    fn range(&self, knob: u32) -> (f32, f32) {
        let info: [u32; 26] = self.get(4, 0, knob, [0; 26]);
        // After the name, two pointers with a number between them, and the unit.
        (f32::from_bits(info[21]), f32::from_bits(info[22]))
    }
    fn turn(&self, knob: u32, v: f32, frame: u32) {
        assert_eq!(unsafe { AudioUnitSetParameter(self.0, knob, 0, 0, v, frame) }, 0);
    }
    fn value(&self, knob: u32) -> f32 {
        let mut v = 0.0;
        assert_eq!(unsafe { AudioUnitGetParameter(self.0, knob, 0, 0, &mut v) }, 0);
        v
    }
    fn midi(&self, msg: [u32; 3], frame: u32) {
        assert_eq!(unsafe { MusicDeviceMIDIEvent(self.0, msg[0], msg[1], msg[2], frame) }, 0);
    }
    fn preset(&self, number: i32) -> i32 {
        let name = CFString::new("");
        self.set(36, 0, 0, &Preset { number, name: name.as_concrete_TypeRef() })
    }
    fn render(&mut self, l: &mut [f32], r: &mut [f32]) -> i32 {
        let (frames, bytes) = (l.len() as u32, l.len() as u32 * 4);
        let mut b = Buffers { count: 2, sides: [l, r].map(|x| Side { channels: 1, bytes, data: x.as_mut_ptr() }) };
        let t = Stamp { sample: self.1, rest: [0; 5], flags: 1, reserved: 0 };
        self.1 += frames as f64;
        unsafe { AudioUnitRender(self.0, &mut 0, &t, 0, frames, &mut b) }
    }
    /// The left side, in buffers of `n`.
    fn play(&mut self, frames: usize, n: usize) -> Vec<f32> {
        let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
        for (l, r) in l.chunks_mut(n).zip(r.chunks_mut(n)) {
            assert_eq!(self.render(l, r), 0);
        }
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
        l
    }
}

impl Drop for Unit {
    fn drop(&mut self) {
        unsafe {
            AudioUnitUninitialize(self.0);
            AudioComponentInstanceDispose(self.0);
        }
    }
}

fn loudest(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |a, b| a.max(b.abs()))
}

fn apart(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).fold(0.0, |m, (a, b)| m.max((a - b).abs()))
}

/// What innards itself makes of these notes.
fn innards(frames: usize, n: usize, notes: &[(usize, Event)]) -> Vec<f32> {
    let p = innards_devices::patch("prism").unwrap();
    let (_host, mut engine) = Host::new(&p, CompileOptions::new(RATE as f32, 1), p.meta.voice.unwrap()).unwrap();
    let (mut l, mut r) = (vec![0.0; frames], vec![0.0; frames]);
    for (i, (l, r)) in l.chunks_mut(n).zip(r.chunks_mut(n)).enumerate() {
        let of = notes.iter().filter(|x| x.0 / n == i);
        let events: Vec<_> = of.map(|(at, event)| Timed { frame: (at % n) as u32, event: *event }).collect();
        engine.process(&Clock::default(), &[], &events, &mut [l, r]);
    }
    l
}

#[test]
fn it_sounds_like_innards() {
    let mut u = Unit::ready();
    u.midi([0x90, 60, 100], 77);
    u.midi([0x90, 67, 100], 77);
    let mut heard = u.play(512 * 40, 512);
    u.midi([0x80, 60, 0], 300);
    u.midi([0x80, 67, 0], 300);
    heard.extend(u.play(512 * 60, 512));
    let v = 100.0 / 127.0;
    let off = 512 * 40 + 300;
    let own = innards(512 * 100, 512, &[(77, Event::on(60, v)), (77, Event::on(67, v)), (off, Event::off(60)), (off, Event::off(67))]);
    println!("loudest {:.3}, apart {:.2e}", loudest(&own), apart(&heard, &own));
    assert!(loudest(&own) > 0.05);
    assert!(apart(&heard, &own) < 1e-6);
}

/// As exactly as innards does it, whatever the other program's buffers are.
#[test]
fn notes_start_when_they_should() {
    let starts = |x: &[f32]| x.iter().position(|x| x.abs() > 1e-7).unwrap() as i32;
    let first = starts(&innards(4096, 1024, &[(0, Event::on(60, 1.0))]));
    let mut off = 0;
    for at in [0, 1, 5, 15, 16, 17, 31, 32, 33, 63, 64, 65, 500, 777, 1023] {
        let own = innards(4096, 1024, &[(at, Event::on(60, 1.0))]);
        let mut u = Unit::ready();
        u.midi([0x90, 60, 127], at as u32);
        assert_eq!(u.play(4096, 1024), own, "note at {at}");
        off = off.max((starts(&own) - first - at as i32).abs());
    }
    println!("at most {off} samples off");
    assert!(off <= innards_engine::dsp::BLOCK as i32);
}

/// A song in another program is closed and opened again.
#[test]
fn a_song_brings_it_back() {
    let mut a = Unit::ready();
    assert_eq!(a.preset(4), 0);
    let knob = a.knobs()[3];
    let (lo, hi) = a.range(knob);
    assert!(hi > lo);
    a.turn(knob, lo + (hi - lo) * 0.3, 0);
    let kept: *const c_void = a.get(0, 0, 0, null());

    let mut b = Unit::ready();
    let plain = b.value(knob);
    assert_ne!(plain, a.value(knob));
    assert_eq!(b.set(0, 0, 0, &kept), 0);
    unsafe { core_foundation_sys::base::CFRelease(kept) };
    for k in a.knobs() {
        assert_eq!(a.value(k), b.value(k));
    }
    let p = b.get(36, 0, 0, Preset { number: -5, name: null() });
    assert_eq!(p.number, 4);
    unsafe { core_foundation_sys::base::CFRelease(p.name as *const c_void) };
    for u in [&a, &b] {
        u.midi([0x90, 50, 90], 0);
    }
    let (x, y) = (a.play(24_000, 480), b.play(24_000, 480));
    assert!(loudest(&x) > 0.01);
    assert_eq!(x, y);
    // That was no accident: without any of it, it sounds different.
    let mut c = Unit::ready();
    c.midi([0x90, 50, 90], 0);
    assert!(apart(&x, &c.play(24_000, 480)) > 0.01);
}

impl Clone for Preset {
    fn clone(&self) -> Self {
        *self
    }
}
impl Copy for Preset {}

#[test]
fn what_makes_no_sense_is_refused() {
    let mut u = Unit::ready();
    let mut long = vec![0.0; 1025];
    assert_ne!(u.render(&mut long.clone(), &mut long), 0);
    assert_ne!(u.preset(10_000), 0);
    assert_ne!(u.set(0, 0, 0, &null::<c_void>()), 0);
    let text = CFString::new("not a song");
    assert_ne!(u.set(0, 0, 0, &text.as_concrete_TypeRef()), 0);
    // The rate is fixed while it plays.
    assert_ne!(u.set(8, 2, 0, &StreamFormat::stereo(96_000.0)), 0);
    let mono = StreamFormat { channels: 1, ..StreamFormat::stereo(RATE) };
    assert_ne!(u.set(8, 2, 0, &mono), 0);
    let knob = u.knobs()[0];
    let before = u.value(knob);
    assert_ne!(unsafe { AudioUnitSetParameter(u.0, knob, 0, 0, f32::NAN, 0) }, 0);
    assert_eq!(u.value(knob), before);
    u.turn(knob, 1e30, 0);
    assert_eq!(u.value(knob), u.range(knob).1);
    // None of it did any harm.
    u.midi([0x90, 60, 100], 0);
    assert!(loudest(&u.play(9600, 480)) > 0.001);
}

/// Browsing presets while nothing plays: nobody takes the changes.
#[test]
fn presets_can_be_tried_without_playing() {
    let mut u = Unit::ready();
    let mut n = 0;
    while u.preset(n) == 0 {
        n += 1;
    }
    println!("{n} presets, {} knobs", u.knobs().len());
    assert!(n > 10);
    for i in 0..n * 3 {
        assert_eq!(u.preset(i % n), 0);
    }
    assert_eq!(u.preset(0), 0);
    let mut fresh = Unit::ready();
    assert_eq!(fresh.preset(0), 0);
    unsafe { AudioUnitReset(u.0, 0, 0) };
    let (a, b) = (u.play(48_000, 480), fresh.play(48_000, 480));
    println!("without a note {:.1e} and {:.1e}", loudest(&a), loudest(&b));
    for x in [&mut u, &mut fresh] {
        x.midi([0x90, 60, 100], 0);
        let heard = x.play(24_000, 480);
        assert!(loudest(&heard) > 0.005);
    }
}

#[test]
fn the_sound_thread_never_asks_for_memory() {
    let mut u = Unit::ready();
    let knobs = u.knobs();
    let (mut l, mut r) = ([0.0; 256], [0.0; 256]);
    // The first call may set things up.
    assert_eq!(u.render(&mut l, &mut r), 0);
    let before = ASKED.with(Cell::get);
    let mut worst = 0;
    for i in 0..400u32 {
        u.midi([0x90, 40 + i % 40, 100], i % 256);
        u.midi([0x80, 40 + (i + 20) % 40, 0], (i * 7) % 256);
        u.midi([0xe0, 0, i % 128], 3);
        let k = knobs[i as usize % knobs.len()];
        u.turn(k, u.value(k), (i * 13) % 256);
        let at = ASKED.with(Cell::get);
        assert_eq!(u.render(&mut l, &mut r), 0);
        worst = worst.max(ASKED.with(Cell::get) - at);
    }
    println!("asked {} times, at most {worst} in one buffer", ASKED.with(Cell::get) - before);
    assert_eq!(worst, 0);
}

/// Several at once, each on its own thread, while somebody else turns their
/// knobs, picks presets and saves.
#[test]
fn many_play_while_others_turn_knobs() {
    let units: Vec<Unit> = (0..4).map(|_| Unit::ready()).collect();
    let raw: Vec<Unit> = units.iter().map(|u| Unit(u.0, 0.0)).collect();
    let done = AtomicBool::new(false);
    std::thread::scope(|s| {
        let played: Vec<_> = raw
            .into_iter()
            .map(|mut u| {
                s.spawn(move || {
                    let mut loud = 0f32;
                    for i in 0..600u32 {
                        if i % 20 == 0 {
                            u.midi([0x90, 48 + i % 24, 100], 0);
                        }
                        if i % 20 == 15 {
                            u.midi([0x80, 48 + (i - 15) % 24, 0], 0);
                        }
                        loud = loud.max(loudest(&u.play(256, 256)));
                    }
                    // `units` still has it.
                    std::mem::forget(u);
                    loud
                })
            })
            .collect();
        s.spawn(|| {
            let knobs = units[0].knobs();
            let mut i = 0usize;
            while !done.load(Ordering::Relaxed) {
                let u = &units[i % units.len()];
                let k = knobs[i * 7 % knobs.len()];
                let (lo, hi) = u.range(k);
                u.turn(k, lo + (hi - lo) * (i % 11) as f32 / 10.0, 0);
                if i.is_multiple_of(50) {
                    assert_eq!(u.preset((i / 50 % 12) as i32), 0);
                    let kept: *const c_void = u.get(0, 0, 0, null());
                    assert_eq!(u.set(0, 0, 0, &kept), 0);
                    unsafe { core_foundation_sys::base::CFRelease(kept) };
                }
                i += 1;
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
        });
        let loud: Vec<f32> = played.into_iter().map(|t| t.join().unwrap()).collect();
        done.store(true, Ordering::Relaxed);
        println!("loudest of each: {loud:?}");
        assert!(loud.iter().all(|x| *x > 0.001 && *x < 8.0));
    });
}

/// `cargo test --release -p innards-plugin -- --ignored --nocapture cost`
#[test]
#[ignore = "only measures"]
fn what_it_costs() {
    for n in [64, 128, 512] {
        let mut u = Unit::ready();
        for k in [36, 43, 48, 52, 55, 60, 64, 67] {
            u.midi([0x90, k, 100], 0);
        }
        u.play(48_000, n);
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        let (mut worst, start) = (0.0f64, std::time::Instant::now());
        for _ in 0..480_000 / n {
            let t = std::time::Instant::now();
            assert_eq!(u.render(&mut l, &mut r), 0);
            worst = worst.max(t.elapsed().as_secs_f64());
        }
        let share = start.elapsed().as_secs_f64() / 10.0;
        println!("buffers of {n}: {:.1}% of one core, the slowest {:.0}%", share * 100.0, worst * 100.0 * RATE / n as f64);
    }
}
