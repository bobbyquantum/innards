//! The VST3 as another program sees it: found, opened and played by the same
//! calls that Sonar or Reason use.
#![allow(non_snake_case, clippy::unnecessary_cast)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::null_mut;

use innards_plugin::vst3::{GetPluginFactory, ID, offers, read};
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{Class, ComPtr, ComWrapper, Interface};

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

const RATE: f64 = 48_000.0;

/// Somebody's stream.
#[derive(Default)]
struct Stream(RefCell<Vec<u8>>, Cell<usize>);
impl Class for Stream {
    type Interfaces = (IBStream,);
}
impl IBStreamTrait for Stream {
    unsafe fn read(&self, to: *mut c_void, n: i32, done: *mut i32) -> tresult {
        let (all, at) = (self.0.borrow(), self.1.get());
        // In small bites, as some programs do.
        let n = (n as usize).min(100).min(all.len() - at);
        unsafe {
            std::ptr::copy_nonoverlapping(all[at..].as_ptr(), to as *mut u8, n);
            *done = n as i32;
        }
        self.1.set(at + n);
        kResultOk
    }
    unsafe fn write(&self, from: *mut c_void, n: i32, done: *mut i32) -> tresult {
        self.0.borrow_mut().extend_from_slice(unsafe { std::slice::from_raw_parts(from as *const u8, n as usize) });
        unsafe { *done = n };
        kResultOk
    }
    unsafe fn seek(&self, _: i64, _: i32, _: *mut i64) -> tresult {
        kNotImplemented
    }
    unsafe fn tell(&self, _: *mut i64) -> tresult {
        kNotImplemented
    }
}

/// Turns of one knob, or of several with one turn each.
struct Turns(Vec<ComWrapper<Turn>>);
struct Turn(u32, Vec<(i32, f64)>);
impl Class for Turns {
    type Interfaces = (IParameterChanges,);
}
impl Class for Turn {
    type Interfaces = (IParamValueQueue,);
}
impl IParameterChangesTrait for Turns {
    unsafe fn getParameterCount(&self) -> i32 {
        self.0.len() as i32
    }
    unsafe fn getParameterData(&self, i: i32) -> *mut IParamValueQueue {
        self.0[i as usize].as_com_ref::<IParamValueQueue>().unwrap().as_ptr()
    }
    unsafe fn addParameterData(&self, _: *const u32, _: *mut i32) -> *mut IParamValueQueue {
        null_mut()
    }
}
impl IParamValueQueueTrait for Turn {
    unsafe fn getParameterId(&self) -> u32 {
        self.0
    }
    unsafe fn getPointCount(&self) -> i32 {
        self.1.len() as i32
    }
    unsafe fn getPoint(&self, i: i32, at: *mut i32, x: *mut f64) -> tresult {
        unsafe { (*at, *x) = self.1[i as usize] };
        kResultOk
    }
    unsafe fn addPoint(&self, _: i32, _: f64, _: *mut i32) -> tresult {
        kNotImplemented
    }
}

/// Key, how hard (0 lets go), and when.
struct Notes(Vec<(i16, f32, i32)>);
impl Class for Notes {
    type Interfaces = (IEventList,);
}
impl IEventListTrait for Notes {
    unsafe fn getEventCount(&self) -> i32 {
        self.0.len() as i32
    }
    unsafe fn getEvent(&self, i: i32, e: *mut Event) -> tresult {
        let (pitch, velocity, at) = self.0[i as usize];
        let e = unsafe { &mut *e };
        e.sampleOffset = at;
        if velocity > 0.0 {
            e.r#type = Event_::EventTypes_::kNoteOnEvent as u16;
            e.__field0.noteOn = NoteOnEvent { channel: 0, pitch, tuning: 0.0, velocity, length: 0, noteId: -1 };
        } else {
            e.r#type = Event_::EventTypes_::kNoteOffEvent as u16;
            e.__field0.noteOff = NoteOffEvent { channel: 0, pitch, velocity: 0.0, noteId: -1, tuning: 0.0 };
        }
        kResultOk
    }
    unsafe fn addEvent(&self, _: *mut Event) -> tresult {
        kNotImplemented
    }
}

/// Is told what is done in the window, and when many knobs were set at once.
#[derive(Default)]
struct Ear(Cell<i32>, RefCell<Vec<(&'static str, u32, f64)>>);
impl Class for Ear {
    type Interfaces = (IComponentHandler,);
}
impl IComponentHandlerTrait for Ear {
    unsafe fn beginEdit(&self, id: u32) -> tresult {
        self.1.borrow_mut().push(("begin", id, 0.0));
        kResultOk
    }
    unsafe fn performEdit(&self, id: u32, x: f64) -> tresult {
        self.1.borrow_mut().push(("turn", id, x));
        kResultOk
    }
    unsafe fn endEdit(&self, id: u32) -> tresult {
        self.1.borrow_mut().push(("end", id, 0.0));
        kResultOk
    }
    unsafe fn restartComponent(&self, news: i32) -> tresult {
        self.0.set(self.0.get() | news);
        kResultOk
    }
}

struct Plugin {
    sound: ComPtr<IAudioProcessor>,
    whole: ComPtr<IComponent>,
    knobs: ComPtr<IEditController>,
    units: ComPtr<IUnitInfo>,
}

fn text(s: &[TChar]) -> String {
    let s: Vec<u16> = s.iter().take_while(|c| **c != 0).map(|c| *c as u16).collect();
    String::from_utf16(&s).unwrap()
}

impl Plugin {
    fn open() -> Plugin {
        Plugin::open_as(&ID)
    }
    fn open_as(id: &TUID) -> Plugin {
        unsafe {
            let factory = ComPtr::from_raw(GetPluginFactory()).unwrap();
            let mut p = null_mut();
            let iid = IComponent::IID;
            assert_eq!(factory.createInstance(id.as_ptr(), iid.as_ptr() as FIDString, &mut p), kResultOk);
            let whole = ComPtr::from_raw(p as *mut IComponent).unwrap();
            assert_eq!(whole.initialize(null_mut()), kResultOk);
            Plugin { sound: whole.cast().unwrap(), knobs: whole.cast().unwrap(), units: whole.cast().unwrap(), whole }
        }
    }
    fn ready() -> Plugin {
        Plugin::ready_as(&ID)
    }
    fn ready_as(id: &TUID) -> Plugin {
        let p = Plugin::open_as(id);
        let mut s = ProcessSetup { processMode: 0, symbolicSampleSize: 0, maxSamplesPerBlock: 512, sampleRate: RATE };
        unsafe {
            assert_eq!(p.sound.setupProcessing(&mut s), kResultOk);
            assert_eq!(p.whole.setActive(1), kResultOk);
            assert_eq!(p.sound.setProcessing(1), kResultOk);
        }
        p
    }
    fn info(&self) -> Vec<ParameterInfo> {
        unsafe {
            let get = |i| {
                let mut x: ParameterInfo = std::mem::zeroed();
                assert_eq!(self.knobs.getParameterInfo(i, &mut x), kResultOk);
                x
            };
            (0..self.knobs.getParameterCount()).map(get).collect()
        }
    }
    fn id(&self, title: &str) -> u32 {
        self.info().iter().find(|i| text(&i.title) == title).unwrap_or_else(|| panic!("no {title}")).id
    }
    fn value(&self, id: u32) -> f64 {
        unsafe { self.knobs.getParamNormalized(id) }
    }
    fn set(&self, id: u32, x: f64) {
        assert_eq!(unsafe { self.knobs.setParamNormalized(id, x) }, kResultOk);
    }
    fn written(&self, id: u32, x: f64) -> String {
        let mut s = [0; 128];
        assert_eq!(unsafe { self.knobs.getParamStringByValue(id, x, &mut s) }, kResultOk);
        text(&s)
    }
    fn save(&self) -> Vec<u8> {
        let s = ComWrapper::new(Stream::default());
        assert_eq!(unsafe { self.whole.getState(s.as_com_ref::<IBStream>().unwrap().as_ptr()) }, kResultOk);
        s.0.take()
    }
    fn restore(&self, kept: &[u8]) -> tresult {
        let s = ComWrapper::new(Stream(RefCell::new(kept.to_vec()), Cell::new(0)));
        unsafe { self.whole.setState(s.as_com_ref::<IBStream>().unwrap().as_ptr()) }
    }
    /// Both sides of the next buffer, and how often it asked for memory.
    fn play(&self, n: usize, notes: &[(i16, f32, i32)], turns: &[(u32, i32, f64)]) -> (Vec<[f32; 2]>, usize) {
        let notes = ComWrapper::new(Notes(notes.to_vec()));
        let turns = ComWrapper::new(Turns(turns.iter().map(|t| ComWrapper::new(Turn(t.0, vec![(t.1, t.2)]))).collect()));
        let (mut l, mut r) = (vec![9.0f32; n], vec![9.0f32; n]);
        let mut sides = [l.as_mut_ptr(), r.as_mut_ptr()];
        let mut bus: AudioBusBuffers = unsafe { std::mem::zeroed() };
        bus.numChannels = 2;
        bus.__field0.channelBuffers32 = sides.as_mut_ptr();
        let mut d: ProcessData = unsafe { std::mem::zeroed() };
        (d.numSamples, d.numOutputs, d.outputs) = (n as i32, 1, &mut bus);
        d.inputEvents = notes.as_com_ref::<IEventList>().unwrap().as_ptr();
        d.inputParameterChanges = turns.as_com_ref::<IParameterChanges>().unwrap().as_ptr();
        let before = ASKED.get();
        assert_eq!(unsafe { self.sound.process(&mut d) }, kResultOk);
        let asked = ASKED.get() - before;
        if bus.silenceFlags != 0 {
            assert!(l.iter().chain(&r).all(|x| *x == 0.0), "it is not as silent as it says");
        }
        (l.into_iter().zip(r).map(|(a, b)| [a, b]).collect(), asked)
    }
    fn loud(&self, buffers: usize) -> f32 {
        let all = (0..buffers).flat_map(|_| self.play(512, &[], &[]).0);
        all.map(|x| x[0].abs().max(x[1].abs())).fold(0.0, f32::max)
    }
}

impl Drop for Plugin {
    fn drop(&mut self) {
        unsafe {
            self.sound.setProcessing(0);
            assert_eq!(self.whole.setActive(0), kResultOk);
            assert_eq!(self.whole.terminate(), kResultOk);
        }
    }
}

#[test]
fn all_instruments_are_on_the_list() {
    let factory = unsafe { ComPtr::from_raw(GetPluginFactory()).unwrap() }.cast::<IPluginFactory3>().unwrap();
    let mut names = std::collections::BTreeSet::new();
    unsafe {
        let n = factory.countClasses();
        assert!(n > 60 && n as usize == offers().len());
        for (i, o) in offers().iter().enumerate() {
            let (mut a, mut b, mut c) = std::mem::zeroed::<(PClassInfo, PClassInfo2, PClassInfoW)>();
            assert_eq!(factory.getClassInfo(i as i32, &mut a), kResultOk);
            assert_eq!(factory.getClassInfo2(i as i32, &mut b), kResultOk);
            assert_eq!(factory.getClassInfoUnicode(i as i32, &mut c), kResultOk);
            assert!(a.cid == o.id && b.cid == o.id && c.cid == o.id);
            let said = std::ffi::CStr::from_ptr(b.name.as_ptr()).to_str().unwrap();
            assert_eq!((said, text(&c.name)), (o.name.as_str(), o.name.clone()));
            assert!(std::ffi::CStr::from_ptr(b.subCategories.as_ptr()).to_str().unwrap().starts_with("Instrument|"));
            assert!(names.insert(said.to_string()), "two are called {said}");
        }
        let mut none = std::mem::zeroed::<PClassInfo>();
        assert!([-1, n].iter().all(|i| factory.getClassInfo(*i, &mut none) != kResultOk));
    }
    assert!(["innards prism", "innards grand", "innards studio kit"].iter().all(|n| names.contains(*n)), "{names:?}");
}

/// Each of them, a few at a time, as some take a while.
fn each_plays_and_is_kept(part: usize) {
    for o in offers().iter().skip(part).step_by(4) {
        let p = Plugin::ready_as(&o.id);
        // Some hum or hiss a little, as what they are made after does.
        let rest = p.loud(200);
        if rest > 0.0 {
            eprintln!("{} at rest: {:.0} dB", o.name, 20.0 * rest.log10());
        }
        assert!(rest < 1e-3, "{} sounds by itself: {rest}", o.name);
        let keys = [36, 48, 60];
        let mut loudest: f32 = 0.0;
        for k in keys {
            let (first, asked) = p.play(512, &[(k, 0.8, 0)], &[]);
            assert_eq!(asked, 0, "{} asked for memory while it played", o.name);
            loudest = first.iter().flatten().fold(loudest, |m, x| m.max(x.abs())).max(p.loud(60));
            p.play(512, &[(k, 0.0, 0)], &[]);
        }
        assert!((0.01..4.0).contains(&loudest), "{}: {loudest}", o.name);
        // The first knob that it lets others see.
        let id = p.info().iter().find(|i| i.flags & ParameterInfo_::ParameterFlags_::kCanAutomate as i32 != 0).unwrap().id;
        p.set(id, 0.75);
        p.play(512, &[], &[(id, 0, 0.75)]);
        let (at, kept) = (p.value(id), p.save());
        assert!(kept.len() < 20_000, "{} keeps {} bytes of what everybody has", o.name, kept.len());
        let q = Plugin::ready_as(&o.id);
        assert_eq!(q.restore(&kept), kResultOk, "{}", o.name);
        let title = text(&p.info().iter().find(|i| i.id == id).unwrap().title);
        assert_eq!((q.written(id, q.value(id)), String::from_utf8_lossy(&q.save()).into_owned()), (p.written(id, at), String::from_utf8_lossy(&kept).into_owned()), "{}: {title}, {at} became {}", o.name, q.value(id));
        q.play(512, &[(48, 0.8, 0)], &[]);
        assert!(q.loud(60) > 0.003, "{} is silent after it was opened again", o.name);
    }
}

#[test]
fn each_plays_and_is_kept_1() {
    each_plays_and_is_kept(0);
}
#[test]
fn each_plays_and_is_kept_2() {
    each_plays_and_is_kept(1);
}
#[test]
fn each_plays_and_is_kept_3() {
    each_plays_and_is_kept(2);
}
#[test]
fn each_plays_and_is_kept_4() {
    each_plays_and_is_kept(3);
}

#[test]
fn keys_sound_until_they_are_let_go() {
    let p = Plugin::ready();
    assert_eq!(p.loud(4), 0.0);
    let (first, asked) = p.play(512, &[(60, 0.8, 100)], &[]);
    assert_eq!(asked, 0, "the thread with the sound asked for memory");
    assert!(first[..100].iter().all(|x| *x == [0.0; 2]), "too early");
    assert!(p.loud(20) > 0.01);
    // The pedal holds it.
    p.play(512, &[(60, 0.0, 10)], &[(p.id("sustain pedal"), 0, 1.0)]);
    p.loud(300);
    assert!(p.loud(4) > 0.01);
    p.play(512, &[], &[(p.id("sustain pedal"), 0, 0.0)]);
    p.loud(1500);
    assert!(p.loud(4) < 1e-4, "it never ends");
}

#[test]
fn every_knob_is_told_apart_and_read_back() {
    let p = Plugin::open();
    let all = p.info();
    let mut ids: Vec<u32> = all.iter().map(|i| i.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), all.len());
    let hidden = ParameterInfo_::ParameterFlags_::kIsHidden as i32;
    for i in all.iter().filter(|i| i.flags & hidden == 0) {
        let title = text(&i.title);
        assert!(!title.is_empty() && i.id < 1 << 31);
        assert!((p.value(i.id) - i.defaultNormalizedValue).abs() < 1e-6, "{title}");
        for step in 0..=20 {
            let x = step as f64 / 20.0;
            unsafe {
                let there = p.knobs.plainParamToNormalized(i.id, p.knobs.normalizedParamToPlain(i.id, x));
                if i.stepCount == 0 {
                    assert!((there - x).abs() < 1e-4, "{title}: {x} became {there}");
                }
                // What it shows can be typed.
                let shown = p.written(i.id, x);
                let mut typed: Vec<TChar> = shown.encode_utf16().map(|c| c as TChar).chain([0]).collect();
                let mut back = -1.0;
                assert_eq!(p.knobs.getParamValueByString(i.id, typed.as_mut_ptr(), &mut back), kResultOk, "{title}: {shown}");
                // As well as it was written: in a few digits.
                let again = p.written(i.id, back);
                assert!(again == shown || i.stepCount == 0 && (back - x).abs() < 0.03, "{title}: {shown} became {again}");
            }
        }
    }
}

#[test]
fn a_song_keeps_it() {
    let (a, b) = (Plugin::ready(), Plugin::open());
    let knob = a.info()[3].id;
    // While it plays, the sound is told by itself.
    a.set(knob, 0.77);
    a.play(64, &[], &[(knob, 0, 0.77)]);
    let kept = a.save();
    assert_eq!(b.restore(&kept), kResultOk);
    let close = |x: f64| assert!((x - 0.77).abs() < 1e-4, "{x}");
    if a.info()[3].stepCount == 0 {
        close(b.value(knob));
    }
    assert_eq!(b.save(), kept);
    for bad in [&b""[..], b"innards1", &kept[..kept.len() - 1], b"innards1\xff\xff\xff\xffx", &[0; 40]] {
        assert_ne!(b.restore(bad), kResultOk);
    }
    assert_eq!(b.save(), kept);
}

#[test]
fn a_late_word_about_a_knob_does_not_turn_it_back() {
    let p = Plugin::ready();
    let knob = p.info()[0].id;
    p.play(64, &[], &[(knob, 0, 1.0)]);
    let kept = p.save();
    p.set(knob, 0.0);
    p.play(64, &[], &[]);
    assert_eq!(p.save(), kept);
}

#[test]
fn presets_are_a_list() {
    let p = Plugin::ready();
    let ear = ComWrapper::new(Ear::default());
    unsafe {
        assert_eq!(p.knobs.setComponentHandler(ear.as_com_ref::<IComponentHandler>().unwrap().as_ptr()), kResultOk);
        let mut l: ProgramListInfo = std::mem::zeroed();
        assert_eq!(p.units.getProgramListInfo(0, &mut l), kResultOk);
        assert!(l.programCount > 5);
        let before = p.save();
        let mut name = [0; 128];
        assert_eq!(p.units.getProgramName(l.id, 3, &mut name), kResultOk);
        let x = 3.0 / (l.programCount - 1) as f64;
        p.set(p.id("preset"), x);
        assert_eq!(p.written(p.id("preset"), x), text(&name));
        assert_eq!(p.value(p.id("preset")), x);
        assert_ne!(p.save(), before);
        assert_eq!(ear.0.get() & RestartFlags_::kParamValuesChanged as i32, RestartFlags_::kParamValuesChanged as i32);
        // It is still that one when the song is opened again.
        let q = Plugin::open();
        assert_eq!(q.restore(&p.save()), kResultOk);
        assert!((q.value(q.id("preset")) - x).abs() < 1e-9);
    }
    p.play(512, &[(48, 1.0, 0)], &[]);
    assert!(p.loud(40) > 0.01);
}

/// A knob that somebody added inside goes by the name of a spare one.
#[test]
fn spare_knobs_take_the_name_of_what_they_turn() {
    use std::sync::Arc;

    use innards_engine::{NodeKind, ParamSpec, Port, Prim};
    use innards_plugin::player::{Desk, Inside, Kind};

    let kind = Arc::new(Kind::new("prism", RATE as f32).unwrap());
    let mut d = Desk::new(kind.clone());
    let mut patch = (*kind.patch).clone();
    let knob = patch.add_node("wobble".into(), NodeKind::Prim(Prim::Param(ParamSpec::new("wobble", 100.0, 0.0, 100.0))), [0.0; 2]);
    let out = patch.nodes.iter().find(|n| matches!(n.kind, NodeKind::Output(0))).unwrap().id;
    let to = Port { node: out, port: 0 };
    let from = patch.disconnect(to).unwrap().from;
    let times = patch.add_node("times".into(), NodeKind::Prim(Prim::Mul), [0.0; 2]);
    patch.connect(from, Port { node: times, port: 0 }).unwrap();
    patch.connect(Port { node: knob, port: 0 }, Port { node: times, port: 1 }).unwrap();
    patch.connect(Port { node: times, port: 0 }, to).unwrap();
    let mut inside = Inside { patch: Arc::new(patch), ..(**d.inside()).clone() };
    inside.spares[4] = Some("wobble".into());
    inside.knobs.insert("wobble".into(), 0.0);
    assert!(d.rewire(Arc::new(inside), None));
    let kept = d.save();
    let kept = [b"innards1", &(kept.len() as u32).to_le_bytes()[..], &kept].concat();

    let p = Plugin::ready();
    let ear = ComWrapper::new(Ear::default());
    assert_eq!(unsafe { p.knobs.setComponentHandler(ear.as_com_ref::<IComponentHandler>().unwrap().as_ptr()) }, kResultOk);
    let id = p.id("spare 5");
    assert_eq!(p.written(id, 0.5), "50 %");
    assert_eq!(p.restore(&kept), kResultOk);
    assert_ne!(ear.0.get() & RestartFlags_::kParamTitlesChanged as i32, 0);
    assert_eq!(p.id("wobble (spare 5)"), id);
    assert_eq!((p.value(id), p.written(id, 0.5).as_str()), (0.0, "50.0"));
    assert_eq!(p.save(), kept);
    // Closed, then opened by a turn from outside.
    p.play(512, &[(60, 0.8, 0)], &[]);
    let left = |n: usize| (0..n).flat_map(|_| p.play(512, &[], &[]).0).map(|x| x[0].abs()).fold(0.0, f32::max);
    left(10);
    assert!(left(10) < 1e-4);
    let (_, asked) = p.play(512, &[], &[(id, 0, 0.01)]);
    assert_eq!(asked, 0);
    left(10);
    assert!(left(10) > 0.001);
}

#[test]
fn typed_values() {
    use innards_engine::{ParamSpec, Unit};
    let hz = ParamSpec::new("f", 100.0, 20.0, 20_000.0).log().unit(Unit::Hz);
    assert_eq!(read(&hz, "1.5 kHz"), Some(1500.0));
    assert_eq!(read(&hz, " 440"), Some(440.0));
    assert_eq!(read(&hz, "99999"), Some(20_000.0));
    assert_eq!(read(&hz, "loud"), None);
    let beats = ParamSpec::new("t", 1.0, 0.0, 16.0).unit(Unit::Beats);
    assert_eq!(read(&beats, "1/8 dotted"), Some(0.75));
    assert_eq!(read(&beats, "2.00 beats"), Some(2.0));
    assert_eq!(read(&beats, "2 bars"), Some(8.0));
}

/// The window is opened in one of ours, and a knob in it turned with the mouse.
#[cfg(windows)]
#[test]
fn its_own_window() {
    use std::ptr::null;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use innards_plugin::face::{Face, Nobody};
    use innards_plugin::player::Kind;
    use innards_ui::Headless;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    // Where the knob is: in the same panel without a window.
    let kind = Arc::new(Kind::new("prism", 48_000.0).unwrap());
    let nobody = Nobody::new(&kind, None);
    let mut face = Face::new(kind, nobody);
    let mut h = Headless::new(1000, 800, 1.0).unwrap();
    h.frame(&mut face);
    let full = face.size(h.ui());
    h.resize(full.x as u32, full.y as u32);
    h.frame(&mut face);
    let at = h.find("cutoff").unwrap().center();

    let name: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let frame = unsafe { CreateWindowExW(0, name.as_ptr(), null(), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 1300, 900, null_mut(), null_mut(), null_mut(), null()) };
    assert!(!frame.is_null());
    let wait = |ms| {
        let (end, late) = (Instant::now() + Duration::from_millis(ms), Instant::now() + Duration::from_secs(60));
        while Instant::now() < end {
            unsafe {
                let mut m: MSG = std::mem::zeroed();
                while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&m);
                    assert!(Instant::now() < late, "the window keeps us from everything else");
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    };

    let p = Plugin::ready();
    let ear = ComWrapper::new(Ear::default());
    unsafe {
        assert_eq!(p.knobs.setComponentHandler(ear.as_com_ref::<IComponentHandler>().unwrap().as_ptr()), kResultOk);
        for round in 0..2 {
            let view = ComPtr::from_raw(p.knobs.createView(c"editor".as_ptr())).unwrap();
            assert_eq!(view.isPlatformTypeSupported(kPlatformTypeHWND), kResultTrue);
            assert_ne!(view.isPlatformTypeSupported(kPlatformTypeNSView), kResultTrue);
            let mut r: ViewRect = std::mem::zeroed();
            assert_eq!(view.getSize(&mut r), kResultOk);
            assert_eq!((r.right, r.bottom), (full.x as i32, full.y as i32));
            assert_eq!(view.attached(frame as *mut c_void, kPlatformTypeHWND), kResultOk);
            let child: HWND = GetWindow(frame, GW_CHILD);
            assert!(!child.is_null());
            wait(500);
            // A little larger in the second round.
            let zoom = if round == 0 { 1.0 } else { 1.25 };
            (r.right, r.bottom) = ((full.x * zoom) as i32, (full.y * zoom) as i32);
            assert_eq!(view.checkSizeConstraint(&mut r), kResultOk);
            assert_eq!((r.right, r.bottom), ((full.x * zoom) as i32, (full.y * zoom) as i32));
            assert_eq!(view.onSize(&mut r), kResultOk);
            wait(200);

            ear.1.borrow_mut().clear();
            let before = p.value(p.id("cutoff"));
            let mouse = |msg, up: f32| {
                // The margin stays as wide, and the panel fills the rest.
                let k = ((full.x * zoom - 20.0) / (full.x - 20.0)).min((full.y * zoom - 20.0) / (full.y - 20.0));
                let x = (full.x * zoom - (full.x - 20.0) * k) * 0.5 + (at.x - 10.0) * k;
                let y = (full.y * zoom - (full.y - 20.0) * k) * 0.5 + (at.y - 10.0 - up) * k;
                let (x, y) = (x as isize, y as isize);
                SendMessageW(child, msg, 0, y << 16 | x & 0xffff);
                wait(60);
            };
            // Painted by hand, it can be read back like any other window.
            if std::env::var_os("INNARDS_PAINT").is_some() {
                let dc = GetDC(child);
                let seen: std::collections::HashSet<u32> = (0..r.right).step_by(9).flat_map(|x| (0..r.bottom).step_by(9).map(move |y| GetPixel(dc, x, y))).collect();
                ReleaseDC(child, dc);
                assert!(seen.len() > 50, "the window stays empty: {seen:?}");
            }
            mouse(WM_MOUSEMOVE, 0.0);
            mouse(WM_LBUTTONDOWN, 0.0);
            let way = if round == 0 { 1.0 } else { -1.0 };
            for i in 1..=6 {
                p.play(512, &[(60, 0.8, 0)], &[]);
                mouse(WM_MOUSEMOVE, way * i as f32 * 8.0);
            }
            mouse(WM_LBUTTONUP, way * 48.0);
            wait(200);
            let told = ear.1.borrow();
            let id = p.id("cutoff");
            assert!(told.iter().all(|t| t.1 == id) && told.len() > 3, "{told:?}");
            assert_eq!((told[0].0, told[told.len() - 1].0), ("begin", "end"), "{told:?}");
            let after = p.value(id);
            assert!((after - before) as f32 * way > 0.05, "{before} became {after}");
            drop(told);
            assert_eq!(view.removed(), kResultOk);
            wait(100);
        }
        DestroyWindow(frame);
    }
}
