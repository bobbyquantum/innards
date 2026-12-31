//! The panel in a window of macOS, as another program would show it. Needs the
//! main thread, so it has no harness. The window is never put on the screen.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    mac::run();
    println!("test its_own_window ... ok");
}

#[cfg(target_os = "macos")]
#[allow(non_snake_case)]
mod mac {
    use std::cell::RefCell;
    use std::ffi::{CStr, c_void};
    use std::ptr::null_mut;
    use std::sync::Arc;

    use core_foundation_sys::runloop::{CFRunLoopRunInMode, kCFRunLoopDefaultMode};
    use innards_plugin::face::{Face, Nobody};
    use innards_plugin::player::Kind;
    use innards_plugin::vst3::{GetPluginFactory, ID};
    use innards_ui::{Headless, Vec2};
    use objc2::rc::autoreleasepool;
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};
    use vst3::Steinberg::Vst::*;
    use vst3::Steinberg::*;
    use vst3::{Class, ComPtr, ComWrapper, Interface};

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {}

    #[derive(Default)]
    struct Ear(RefCell<Vec<(&'static str, u32, f64)>>);
    impl Class for Ear {
        type Interfaces = (IComponentHandler,);
    }
    impl IComponentHandlerTrait for Ear {
        unsafe fn beginEdit(&self, id: u32) -> tresult {
            self.0.borrow_mut().push(("begin", id, 0.0));
            kResultOk
        }
        unsafe fn performEdit(&self, id: u32, x: f64) -> tresult {
            self.0.borrow_mut().push(("turn", id, x));
            kResultOk
        }
        unsafe fn endEdit(&self, id: u32) -> tresult {
            self.0.borrow_mut().push(("end", id, 0.0));
            kResultOk
        }
        unsafe fn restartComponent(&self, _: i32) -> tresult {
            self.0.borrow_mut().push(("all", 0, 0.0));
            kResultOk
        }
    }

    /// Somebody's stream.
    #[derive(Default)]
    struct Stream(RefCell<Vec<u8>>);
    impl Class for Stream {
        type Interfaces = (IBStream,);
    }
    impl IBStreamTrait for Stream {
        unsafe fn read(&self, _: *mut c_void, _: i32, _: *mut i32) -> tresult {
            kNotImplemented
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

    fn wait(ms: u64) {
        autoreleasepool(|_| unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, ms as f64 / 1000.0, 0) });
    }

    // NSEventType
    const DOWN: usize = 1;
    const UP: usize = 2;
    const MOVED: usize = 5;
    const DRAGGED: usize = 6;

    /// Somebody's mouse, without moving the real one. `at` is in points from
    /// the top of the view, which fills the window.
    unsafe fn mouse(window: *mut AnyObject, view: *mut AnyObject, kind: usize, at: Vec2) {
        unsafe {
            let nobody: *mut AnyObject = null_mut();
            let p: CGPoint = msg_send![view, convertPoint: CGPoint { x: at.x as f64, y: at.y as f64 }, toView: nobody];
            let number: isize = msg_send![window, windowNumber];
            let e: *mut AnyObject = msg_send![class!(NSEvent), mouseEventWithType: kind, location: p, modifierFlags: 0usize,
                timestamp: 0.0f64, windowNumber: number, context: nobody, eventNumber: 0isize, clickCount: 1isize, pressure: 1.0f32];
            assert!(!e.is_null());
            match kind {
                DOWN => msg_send![view, mouseDown: e],
                UP => msg_send![view, mouseUp: e],
                DRAGGED => msg_send![view, mouseDragged: e],
                _ => msg_send![view, mouseMoved: e],
            }
        }
        wait(60);
    }

    unsafe fn type_key(window: *mut AnyObject, view: *mut AnyObject, text: &CStr, code: u16) {
        unsafe {
            let nobody: *mut AnyObject = null_mut();
            let s: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()];
            let number: isize = msg_send![window, windowNumber];
            for kind in [10usize, 11] {
                let e: *mut AnyObject = msg_send![class!(NSEvent), keyEventWithType: kind, location: CGPoint { x: 0.0, y: 0.0 }, modifierFlags: 0usize,
                    timestamp: 0.0f64, windowNumber: number, context: nobody, characters: s, charactersIgnoringModifiers: s, isARepeat: false, keyCode: code];
                assert!(!e.is_null());
                let _: () = if kind == 10 { msg_send![view, keyDown: e] } else { msg_send![view, keyUp: e] };
            }
        }
        wait(60);
    }

    pub fn run() {
        // The same panel without a window tells where things are.
        let kind = Arc::new(Kind::new("prism", 48_000.0).unwrap());
        let nobody = Nobody::new(&kind, None);
        let mut face = Face::new(kind.clone(), nobody);
        let mut h = Headless::new(1000, 800, 1.0).unwrap();
        h.frame(&mut face);
        let full = face.size(h.ui());
        h.resize(full.x as u32, full.y as u32);
        h.frame(&mut face);
        let (cutoff, presets) = (h.find("cutoff").unwrap().center(), h.find("presets").unwrap().center());
        let open = h.find("Open the wiring").unwrap().center();
        h.click(open);
        h.frame(&mut face);
        for _ in 0..40 {
            h.wait(16);
            h.frame(&mut face);
        }
        let chorus = h.find("chorus").unwrap();
        let chorus = Vec2 { x: chorus.center().x, y: chorus.y + 5.0 };
        // Where something of the panel is in a window of another size: it has
        // the same margin around it, and is in the middle.
        let place = |p: Vec2, w: i32, h: i32, by: f32| {
            let (w, h) = (w as f32, h as f32);
            let s = Vec2 { x: full.x - 20.0, y: full.y - 20.0 };
            let k = ((w - 20.0) / s.x).min((h - 20.0) / s.y);
            Vec2 { x: (w - s.x * k) * 0.5 + (p.x - 10.0) * k, y: (h - s.y * k) * 0.5 + (p.y - 10.0 + by) * k }
        };

        unsafe {
            let _: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let nothing: *mut AnyObject = null_mut();
            let frame = CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: full.x as f64, height: full.y as f64 } };
            let window: *mut AnyObject = msg_send![class!(NSWindow), alloc];
            let window: *mut AnyObject = msg_send![window, initWithContentRect: frame, styleMask: 1usize, backing: 2usize, defer: false];
            let content: *mut AnyObject = msg_send![window, contentView];

            let factory = ComPtr::from_raw(GetPluginFactory()).unwrap();
            let (mut p, iid) = (null_mut(), IComponent::IID);
            assert_eq!(factory.createInstance(ID.as_ptr(), iid.as_ptr() as FIDString, &mut p), kResultOk);
            let whole = ComPtr::from_raw(p as *mut IComponent).unwrap();
            assert_eq!(whole.initialize(null_mut()), kResultOk);
            let knobs: ComPtr<IEditController> = whole.cast().unwrap();
            let ear = ComWrapper::new(Ear::default());
            assert_eq!(knobs.setComponentHandler(ear.as_com_ref::<IComponentHandler>().unwrap().as_ptr()), kResultOk);

            for (round, zoom) in [1.0f32, 1.25].into_iter().enumerate() {
                let view = ComPtr::from_raw(knobs.createView(c"editor".as_ptr())).unwrap();
                assert_eq!(view.isPlatformTypeSupported(kPlatformTypeNSView), kResultTrue);
                assert_ne!(view.isPlatformTypeSupported(kPlatformTypeHWND), kResultTrue);
                let mut r: ViewRect = std::mem::zeroed();
                assert_eq!(view.getSize(&mut r), kResultOk);
                assert_eq!((r.right, r.bottom), (full.x as i32, full.y as i32));
                assert_eq!(view.attached(content as *mut c_void, kPlatformTypeNSView), kResultOk);
                let all: *mut AnyObject = msg_send![content, subviews];
                let ours: *mut AnyObject = msg_send![all, lastObject];
                assert!(!ours.is_null());
                // Any size will do, but not a tiny one.
                (r.right, r.bottom) = (10, 10);
                assert_eq!(view.checkSizeConstraint(&mut r), kResultOk);
                assert!(r.right > 400 && r.bottom > 300);
                (r.right, r.bottom) = ((full.x * zoom) as i32, (full.y * zoom) as i32);
                let asked = (r.right, r.bottom);
                assert_eq!(view.checkSizeConstraint(&mut r), kResultOk);
                assert_eq!((r.right, r.bottom), asked);
                assert_eq!(view.onSize(&mut r), kResultOk);
                let now: CGRect = msg_send![ours, frame];
                assert_eq!((now.size.width as i32, now.size.height as i32), (r.right, r.bottom));
                wait(300);

                // Turn a knob.
                ear.0.borrow_mut().clear();
                let way = if round == 0 { -1.0 } else { 1.0 };
                let at = |y: f32| place(cutoff, r.right, r.bottom, y);
                mouse(window, ours, MOVED, at(0.0));
                mouse(window, ours, DOWN, at(0.0));
                for i in 1..=6 {
                    mouse(window, ours, DRAGGED, at(way * i as f32 * 8.0));
                }
                mouse(window, ours, UP, at(way * 48.0));
                wait(200);
                let told = ear.0.take();
                assert!(told.len() > 3 && told.iter().all(|t| t.1 == told[0].1), "{told:?}");
                assert_eq!((told[0].0, told[told.len() - 1].0), ("begin", "end"), "{told:?}");
                let last = told[told.len() - 2];
                assert!((last.2 - told[1].2) as f32 * way < -0.02, "{told:?}");
                assert_eq!(knobs.getParamNormalized(last.1), last.2);

                // Keys are only ours while something is typed.
                let asks = |v: *mut AnyObject| -> bool {
                    let b: Bool = msg_send![v, acceptsFirstResponder];
                    b.as_bool()
                };
                assert!(!asks(ours));
                let there = place(presets, r.right, r.bottom, 0.0);
                mouse(window, ours, MOVED, there);
                mouse(window, ours, DOWN, there);
                mouse(window, ours, UP, there);
                wait(300);
                assert!(asks(ours), "the list of presets isn't open");
                let first: *mut AnyObject = msg_send![window, firstResponder];
                assert_eq!(first, ours);
                let wanted = kind.presets[3 + round].name;
                for c in wanted.chars() {
                    let text = std::ffi::CString::new(c.to_string()).unwrap();
                    type_key(window, ours, &text, if c == ' ' { 49 } else { 0 });
                }
                type_key(window, ours, c"\r", 36);
                wait(300);
                assert!(!asks(ours));
                let first: *mut AnyObject = msg_send![window, firstResponder];
                assert_ne!(first, ours);
                let told = ear.0.take();
                assert!(told.iter().any(|t| t.0 == "all"), "{told:?}");
                let x = told.iter().find(|t| t.0 == "turn").unwrap();
                assert_eq!((x.2 * kind.presets.len() as f64).round() as usize, 4 + round, "{wanted}: {told:?}");

                // Into the wiring, where some keys are ours and others aren't.
                (r.right, r.bottom) = (full.x as i32, full.y as i32);
                assert_eq!(view.onSize(&mut r), kResultOk);
                wait(200);
                let click = |at: Vec2| {
                    mouse(window, ours, MOVED, at);
                    mouse(window, ours, DOWN, at);
                    mouse(window, ours, UP, at);
                };
                let state = || {
                    let s = ComWrapper::new(Stream::default());
                    assert_eq!(whole.getState(s.as_com_ref::<IBStream>().unwrap().as_ptr()), kResultOk);
                    s.0.take()
                };
                let first = || -> bool {
                    let first: *mut AnyObject = msg_send![window, firstResponder];
                    first == ours
                };
                click(open);
                wait(700);
                assert!(first(), "the wiring has no keys");
                let stock = state();
                click(chorus);
                wait(100);
                // Space plays the other program's song; so says the view.
                assert_ne!(view.onKeyDown(b' ' as _, 0, 0), kResultTrue);
                ear.0.take();
                type_key(window, ours, c"\x7f", 51);
                wait(200);
                let cut = state();
                assert!(cut.len() > stock.len() + 1000, "no wiring was saved");
                // As a program does that asks the view first.
                assert_eq!(view.onKeyDown(b'z' as _, 0, KeyModifier_::kCommandKey as i16), kResultTrue);
                assert_eq!(view.onKeyUp(b'z' as _, 0, KeyModifier_::kCommandKey as i16), kResultTrue);
                wait(200);
                assert_eq!(state(), stock);
                type_key(window, ours, c"\x1b", 53);
                wait(100);
                type_key(window, ours, c"\x1b", 53);
                wait(700);
                assert!(!first(), "the panel keeps the keys");
                assert_ne!(view.onKeyDown(b'z' as _, 0, KeyModifier_::kCommandKey as i16), kResultTrue);

                assert_eq!(view.removed(), kResultOk);
                drop(view);
                let all: *mut AnyObject = msg_send![content, subviews];
                let count: usize = msg_send![all, count];
                assert_eq!(count, 0);
                wait(100);
            }
            assert_eq!(whole.terminate(), kResultOk);
            let _: () = msg_send![window, setReleasedWhenClosed: false];
            let _: () = msg_send![window, release];
            let _ = nothing;
        }
    }
}
