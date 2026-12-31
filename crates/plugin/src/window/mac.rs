//! The panel in a view of macOS, inside a window of another program.
//!
//! The class of the view is made while the program runs, with a name of its
//! own: two plugins with this code in one program must not share one.

use std::cell::Cell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::null;
use std::rc::Rc;
use std::sync::OnceLock;

use anyhow::{Context, Result, ensure};
use core_foundation_sys::base::CFRelease;
use core_foundation_sys::date::CFAbsoluteTimeGetCurrent;
use core_foundation_sys::runloop::*;
use innards_ui::shell::guest::Place;
use innards_ui::ui::{Cursor, Event, Key, KeyEvent, Mods, MouseButton};
use innards_ui::{Vec2, vec2};
use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};

use super::{Keys, Seen, Stage, key_event};
use crate::face::Face;
use crate::vst3::Link;

/// Seconds between two looks at whether there is something to draw.
const BEAT: f64 = 1.0 / 60.0;
/// A step of a wheel that has steps, in points.
const STEP: f32 = 40.0;
/// Where the view keeps its [`Inner`].
const OURS: &CStr = c"innards";

/// What the view knows.
struct Inner {
    stage: Stage,
    view: *mut AnyObject,
    /// In points, and how many of them are one of ours.
    size: Cell<(i32, i32)>,
    zoom: Cell<f32>,
    /// Pixels per point, as the screen has them.
    dense: Cell<f32>,
    /// Mouse buttons that are down.
    down: Cell<u32>,
    cursor: Cell<Cursor>,
    /// The keys that macOS knows we want.
    keys: Cell<Keys>,
}

pub(crate) struct Window {
    inner: Rc<Inner>,
    timer: CFRunLoopTimerRef,
}

impl Window {
    /// # Safety
    /// `parent` is an NSView that outlives this, and this is the main thread.
    pub unsafe fn open(face: Face<Link>, parent: *mut c_void, size: (i32, i32), zoom: f32) -> Result<Window> {
        let parent = parent as *mut AnyObject;
        // SAFETY: messages that every view knows. Ours is held once until the end.
        let view: *mut AnyObject = unsafe {
            let view: *mut AnyObject = msg_send![class(), new];
            ensure!(!view.is_null(), "macOS gives us no view");
            let _: () = msg_send![view, setFrame: frame(size)];
            let _: () = msg_send![view, setWantsLayer: true];
            let _: () = msg_send![parent, addSubview: view];
            view
        };
        let inner = Rc::new(Inner {
            stage: Stage::default(),
            view,
            size: Cell::new(size),
            zoom: Cell::new(zoom),
            dense: Cell::new(density(view)),
            down: Cell::new(0),
            cursor: Cell::new(Cursor::Default),
            keys: Cell::new(Keys::None),
        });
        // From here on it is cleaned up if something fails.
        let mut window = Window { inner, timer: std::ptr::null_mut() };
        let inner = &window.inner;
        // SAFETY: the panel is gone before the view is, see `drop`.
        let place = unsafe { Place::mac(view as *mut c_void) }.context("a view that isn't there")?;
        inner.stage.open(face, place, inner.pixels(), inner.scale())?;
        // SAFETY: the pointer is taken away before `inner` ends, see `drop`.
        unsafe {
            keep(view, Rc::as_ptr(inner));
            let options = MOVED | ENTERED | CURSOR | ALWAYS | ALL_OF_IT;
            let area: *mut AnyObject = msg_send![class!(NSTrackingArea), alloc];
            let nobody: *mut AnyObject = std::ptr::null_mut();
            let area: *mut AnyObject = msg_send![area, initWithRect: frame(size), options: options, owner: view, userInfo: nobody];
            let _: () = msg_send![view, addTrackingArea: area];
            let _: () = msg_send![area, release];
            let mut about = CFRunLoopTimerContext { version: 0, info: Rc::as_ptr(inner) as *mut c_void, retain: None, release: None, copyDescription: None };
            let timer = CFRunLoopTimerCreate(null(), CFAbsoluteTimeGetCurrent(), BEAT, 0, 0, tick, &mut about);
            // Also while a menu is open or a window is moved.
            CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
            window.timer = timer;
        }
        Ok(window)
    }

    pub fn push(&self, e: Event) {
        self.inner.stage.push(e);
    }

    pub fn keys(&self) -> Keys {
        self.inner.stage.keys.get()
    }

    pub fn resize(&self, size: (i32, i32), zoom: f32) {
        // SAFETY: our own view.
        let _: () = unsafe { msg_send![self.inner.view, setFrame: frame(size)] };
        self.inner.size.set(size);
        self.inner.zoom.set(zoom);
        self.inner.stage.resize(self.inner.pixels(), self.inner.scale());
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let view = self.inner.view;
        // SAFETY: all of it is ours, and nobody calls back once it is done.
        unsafe {
            if !self.timer.is_null() {
                CFRunLoopTimerInvalidate(self.timer);
                CFRelease(self.timer as *const c_void);
            }
            if self.inner.keys.get() != Keys::None {
                give_keys_back(view);
            }
            keep(view, null());
            self.inner.stage.close();
            let _: () = msg_send![view, removeFromSuperview];
            let _: () = msg_send![view, release];
        }
    }
}

// NSTrackingAreaOptions
const ENTERED: usize = 0x01;
const MOVED: usize = 0x02;
const CURSOR: usize = 0x04;
const ALWAYS: usize = 0x80;
const ALL_OF_IT: usize = 0x200;

fn frame(size: (i32, i32)) -> CGRect {
    CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: size.0 as f64, height: size.1 as f64 } }
}

/// Pixels per point where the view is, or on the main screen.
fn density(view: *mut AnyObject) -> f32 {
    // SAFETY: nothing at all may be asked, too, and answers 0.
    let of = unsafe {
        let window: *mut AnyObject = msg_send![view, window];
        if window.is_null() {
            let screen: *mut AnyObject = msg_send![class!(NSScreen), mainScreen];
            if screen.is_null() { 1.0 } else { msg_send![screen, backingScaleFactor] }
        } else {
            msg_send![window, backingScaleFactor]
        }
    };
    let of: f64 = of;
    if of > 0.0 { of as f32 } else { 1.0 }
}

/// # Safety
/// `view` is ours, and `inner` lives until this is called with nothing.
unsafe fn keep(view: *mut AnyObject, inner: *const Inner) {
    if let Some(v) = class().instance_variable(OURS) {
        // SAFETY: the class has it, with this type.
        unsafe { *v.load_ptr::<*mut c_void>(&*view) = inner as *mut c_void };
    }
}

/// Keys go to our view at the moment.
fn has_keys(view: *mut AnyObject) -> bool {
    // SAFETY: our own view, and the window it is in. No window has no view.
    unsafe {
        let window: *mut AnyObject = msg_send![view, window];
        let first: *mut AnyObject = if window.is_null() { std::ptr::null_mut() } else { msg_send![window, firstResponder] };
        first == view
    }
}

/// # Safety
/// `view` is ours, which is in a window or not.
unsafe fn give_keys_back(view: *mut AnyObject) {
    // SAFETY: as said.
    unsafe {
        let window: *mut AnyObject = msg_send![view, window];
        if !window.is_null() {
            let nobody: *mut AnyObject = std::ptr::null_mut();
            let first: *mut AnyObject = msg_send![window, firstResponder];
            if first == view {
                let _: Bool = msg_send![window, makeFirstResponder: nobody];
            }
        }
    }
}

extern "C" fn tick(_: CFRunLoopTimerRef, inner: *mut c_void) {
    // SAFETY: it lives longer than the timer. Held once more, since the window
    // may be closed by what happens in here.
    let inner = unsafe {
        Rc::increment_strong_count(inner as *const Inner);
        Rc::from_raw(inner as *const Inner)
    };
    // Nothing that goes wrong in here may end the other program.
    let _ = catch_unwind(AssertUnwindSafe(|| autoreleasepool(|_| inner.frame())));
}

impl Inner {
    fn scale(&self) -> f32 {
        self.zoom.get() * self.dense.get()
    }

    fn pixels(&self) -> (u32, u32) {
        let ((w, h), d) = (self.size.get(), self.dense.get());
        ((w as f32 * d).round() as u32, (h as f32 * d).round() as u32)
    }

    fn frame(&self) {
        let dense = density(self.view);
        if dense != self.dense.replace(dense) {
            self.stage.resize(self.pixels(), self.scale());
        }
        let Seen::Drawn(wants) = self.stage.frame() else { return };
        if wants.cursor != self.cursor.replace(wants.cursor) {
            show(wants.cursor);
        }
        let (keys, had) = (self.stage.keys.get(), self.keys.replace(self.stage.keys.get()));
        if keys != had && (keys == Keys::None || had == Keys::None || keys == Keys::All) {
            // SAFETY: our own view, and the window it is in.
            unsafe {
                if keys != Keys::None {
                    let window: *mut AnyObject = msg_send![self.view, window];
                    if !window.is_null() {
                        let _: Bool = msg_send![window, makeFirstResponder: self.view];
                    }
                } else {
                    give_keys_back(self.view);
                }
            }
        }
    }

    fn at(&self, e: &AnyObject) -> Vec2 {
        let nobody: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: messages of events and views.
        let p: CGPoint = unsafe {
            let p: CGPoint = msg_send![e, locationInWindow];
            msg_send![self.view, convertPoint: p, fromView: nobody]
        };
        vec2(p.x as f32, p.y as f32) * (1.0 / self.zoom.get())
    }

    fn moved(&self, e: &AnyObject) {
        self.stage.push(Event::Mods(mods(e)));
        self.stage.push(Event::PointerMoved(self.at(e)));
    }

    fn pinch(&self, e: &AnyObject) {
        self.moved(e);
        // SAFETY: a message of this kind of event.
        let by: f64 = unsafe { msg_send![e, magnification] };
        if by.is_finite() && by != 0.0 {
            self.stage.push(Event::Pinch((by as f32).exp()));
        }
    }

    fn button(&self, e: &AnyObject, button: MouseButton, pressed: bool) {
        self.moved(e);
        self.stage.push(Event::Button { button, pressed });
        let bit = 1 << button as u32;
        self.down.set(if pressed { self.down.get() | bit } else { self.down.get() & !bit });
    }

    fn scroll(&self, e: &AnyObject) {
        self.moved(e);
        // SAFETY: messages of this kind of event.
        let (x, y, precise): (f64, f64, Bool) =
            unsafe { (msg_send![e, scrollingDeltaX], msg_send![e, scrollingDeltaY], msg_send![e, hasPreciseScrollingDeltas]) };
        let precise = precise.as_bool();
        let delta = vec2(x as f32, y as f32) * if precise { 1.0 / self.zoom.get() } else { STEP };
        if delta != Vec2::ZERO {
            self.stage.push(Event::Scroll { delta, precise });
        }
    }

    /// False if it is for the other program.
    fn key(&self, e: &AnyObject, pressed: bool) -> bool {
        let mods = mods(e);
        // SAFETY: messages of this kind of event.
        let (code, repeat): (u16, Bool) = unsafe { (msg_send![e, keyCode], msg_send![e, isARepeat]) };
        let plain = letters(e, sel!(charactersIgnoringModifiers));
        let key = named(code).or_else(|| plain.chars().next().filter(|c| !c.is_control()).map(|c| Key::Char(c.to_ascii_lowercase())));
        let keys = self.stage.keys.get();
        match key.and_then(|k| key_event(keys, k, mods, pressed)) {
            Some(Event::Key(k)) => self.stage.push(Event::Key(KeyEvent { repeat: repeat.as_bool(), ..k })),
            _ if keys != Keys::All => return false,
            _ => {}
        }
        let typed = letters(e, sel!(characters));
        // Arrows and the like have characters, too, that nobody can read.
        let readable = |c: char| !c.is_control() && !('\u{F700}'..='\u{F8FF}').contains(&c);
        if pressed && !mods.cmd && !mods.ctrl && !typed.is_empty() && typed.chars().all(readable) {
            self.stage.push(Event::Text(typed));
        }
        true
    }
}

fn letters(e: &AnyObject, which: Sel) -> String {
    // SAFETY: both answer with a string, or nothing.
    unsafe {
        let s: *mut AnyObject = msg_send![e, performSelector: which];
        if s.is_null() {
            return String::new();
        }
        let s: *const c_char = msg_send![s, UTF8String];
        if s.is_null() { String::new() } else { CStr::from_ptr(s).to_string_lossy().into_owned() }
    }
}

fn mods(e: &AnyObject) -> Mods {
    // SAFETY: every event knows this.
    let f: usize = unsafe { msg_send![e, modifierFlags] };
    Mods { shift: f >> 17 & 1 == 1, ctrl: f >> 18 & 1 == 1, alt: f >> 19 & 1 == 1, cmd: f >> 20 & 1 == 1 }
}

fn named(code: u16) -> Option<Key> {
    Some(match code {
        36 | 76 => Key::Enter,
        48 => Key::Tab,
        49 => Key::Space,
        51 => Key::Backspace,
        53 => Key::Escape,
        115 => Key::Home,
        116 => Key::PageUp,
        117 => Key::Delete,
        120 => Key::F(2),
        119 => Key::End,
        121 => Key::PageDown,
        123 => Key::Left,
        124 => Key::Right,
        125 => Key::Down,
        126 => Key::Up,
        _ => return None,
    })
}

fn show(c: Cursor) {
    let which = match c {
        Cursor::Default | Cursor::None => sel!(arrowCursor),
        Cursor::Pointer => sel!(pointingHandCursor),
        Cursor::Text => sel!(IBeamCursor),
        Cursor::Grab | Cursor::Move => sel!(openHandCursor),
        Cursor::Grabbing => sel!(closedHandCursor),
        Cursor::Crosshair | Cursor::ZoomIn | Cursor::ZoomOut | Cursor::ResizeXY => sel!(crosshairCursor),
        Cursor::ResizeX => sel!(resizeLeftRightCursor),
        Cursor::ResizeY => sel!(resizeUpDownCursor),
        Cursor::NotAllowed => sel!(operationNotAllowedCursor),
        Cursor::Copy => sel!(dragCopyCursor),
    };
    // SAFETY: NSCursor has all of these.
    unsafe {
        let cursor: *mut AnyObject = msg_send![class!(NSCursor), performSelector: which];
        if !cursor.is_null() {
            let _: () = msg_send![cursor, set];
        }
    }
}

/// Lets the view's own [`Inner`] do something, if it still has one.
fn with(view: &AnyObject, f: impl FnOnce(&Inner)) {
    let Some(v) = class().instance_variable(OURS) else { return };
    // SAFETY: nothing, or what `open` has put there and `drop` takes away. It
    // is held once more meanwhile.
    let inner = unsafe {
        let p = *v.load::<*mut c_void>(view) as *const Inner;
        if p.is_null() {
            return;
        }
        Rc::increment_strong_count(p);
        Rc::from_raw(p)
    };
    let _ = catch_unwind(AssertUnwindSafe(|| f(&inner)));
}

// Only as macOS names them: what is behind them lives for one call.
type Told = extern "C-unwind" fn(&'static AnyObject, Sel, &'static AnyObject);
type Asked = extern "C-unwind" fn(&'static AnyObject, Sel) -> Bool;

macro_rules! told {
    ($name:ident, $inner:ident, $e:ident, $do:expr) => {
        extern "C-unwind" fn $name(view: &AnyObject, _: Sel, $e: &AnyObject) {
            with(view, |$inner| $do);
        }
    };
}
told!(moved, i, e, i.moved(e));
told!(left, i, _e, if i.down.get() == 0 { i.stage.push(Event::PointerLeft) });
told!(down, i, e, i.button(e, MouseButton::Primary, true));
told!(up, i, e, i.button(e, MouseButton::Primary, false));
told!(right_down, i, e, i.button(e, MouseButton::Secondary, true));
told!(right_up, i, e, i.button(e, MouseButton::Secondary, false));
told!(middle_down, i, e, i.button(e, MouseButton::Middle, true));
told!(middle_up, i, e, i.button(e, MouseButton::Middle, false));
told!(scrolled, i, e, i.scroll(e));
told!(pinched, i, e, i.pinch(e));

macro_rules! key {
    ($name:ident, $pressed:expr, $message:ident) => {
        extern "C-unwind" fn $name(view: &AnyObject, _: Sel, e: &AnyObject) {
            let mut ours = false;
            with(view, |i| ours = i.key(e, $pressed));
            if !ours {
                // SAFETY: what every view does with keys that it doesn't know:
                // the one around it gets them.
                let _: () = unsafe { msg_send![super(view, class!(NSView)), $message: e] };
            }
        }
    };
}
key!(key_down, true, keyDown);
key!(key_up, false, keyUp);
told!(mods_changed, i, e, i.stage.push(Event::Mods(mods(e))));
told!(cursor_wanted, i, _e, show(i.cursor.get()));

extern "C-unwind" fn yes(_: &AnyObject, _: Sel) -> Bool {
    Bool::YES
}

/// While only the panel is seen, all keys are for the other program.
extern "C-unwind" fn wants_keys(view: &AnyObject, _: Sel) -> Bool {
    let mut some = false;
    with(view, |i| some = i.stage.keys.get() != Keys::None);
    Bool::new(some)
}

extern "C-unwind" fn lost_keys(view: &AnyObject, _: Sel) -> Bool {
    with(view, |i| i.stage.push(Event::FocusLost));
    Bool::YES
}

/// Keys with ⌘ go through all views before the menu gets them.
extern "C-unwind" fn shortcut(view: &AnyObject, _: Sel, e: &AnyObject) -> Bool {
    let mut ours = false;
    with(view, |i| {
        // What closes windows and saves songs stays with the other program.
        let c = letters(e, sel!(charactersIgnoringModifiers)).to_lowercase();
        let known = c.chars().next().is_some_and(|c| Keys::Some.has(Key::Char(c), mods(e)));
        let first = has_keys(i.view);
        ours = first && mods(e).cmd && known && i.key(e, true);
    });
    Bool::new(ours)
}

fn class() -> &'static AnyClass {
    static OURSELVES: OnceLock<&'static AnyClass> = OnceLock::new();
    OURSELVES.get_or_init(|| {
        let name = CString::new(format!("InnardsPanel{:p}", &OURSELVES)).unwrap_or_default();
        let Some(mut c) = ClassBuilder::new(&name, class!(NSView)) else { return class!(NSView) };
        c.add_ivar::<*mut c_void>(OURS);
        // SAFETY: each has what macOS gives to a method of that name, and
        // answers with what it wants.
        unsafe {
            for (name, f) in [
                (sel!(mouseMoved:), moved as Told),
                (sel!(mouseEntered:), moved),
                (sel!(mouseExited:), left),
                (sel!(mouseDragged:), moved),
                (sel!(rightMouseDragged:), moved),
                (sel!(otherMouseDragged:), moved),
                (sel!(mouseDown:), down),
                (sel!(mouseUp:), up),
                (sel!(rightMouseDown:), right_down),
                (sel!(rightMouseUp:), right_up),
                (sel!(otherMouseDown:), middle_down),
                (sel!(otherMouseUp:), middle_up),
                (sel!(scrollWheel:), scrolled),
                (sel!(magnifyWithEvent:), pinched),
                (sel!(keyDown:), key_down),
                (sel!(keyUp:), key_up),
                (sel!(flagsChanged:), mods_changed),
                (sel!(cursorUpdate:), cursor_wanted),
            ] {
                c.add_method::<AnyObject, Told>(name, f);
            }
            // Counted from the top, like everything of ours.
            c.add_method::<AnyObject, Asked>(sel!(isFlipped), yes);
            c.add_method::<AnyObject, Asked>(sel!(isOpaque), yes);
            c.add_method::<AnyObject, Asked>(sel!(acceptsFirstResponder), wants_keys);
            c.add_method::<AnyObject, Asked>(sel!(resignFirstResponder), lost_keys);
            c.add_method(sel!(acceptsFirstMouse:), first_click as extern "C-unwind" fn(_, _, _) -> _);
            c.add_method(sel!(performKeyEquivalent:), shortcut as extern "C-unwind" fn(_, _, _) -> _);
        }
        c.register()
    })
}

/// A click counts, also if it brings the window to the front.
extern "C-unwind" fn first_click(_: &AnyObject, _: Sel, _: *mut AnyObject) -> Bool {
    Bool::YES
}
