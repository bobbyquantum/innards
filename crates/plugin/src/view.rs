//! The front panel as VST3 wants it: something that another program puts into
//! a window of its own.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::{CStr, c_void};
use std::sync::{Arc, Mutex};

use innards_ui::{Vec2, ui::Event, vec2};
use vst3::Class;
use vst3::Steinberg::*;

use innards::library::Library;
use innards_ui::ui::{Key, Mods};

use crate::face::{Face, size_of};
use crate::vst3::{Core, Link, lock, safely, to};
use crate::window::{Keys, Window, key_event};

/// Systems that there is a window for.
pub(crate) const HAS_WINDOW: bool = cfg!(any(windows, target_os = "macos"));
/// Smaller than this nothing can be read, in points.
const LEAST: Vec2 = vec2(560.0, 380.0);
/// A step of the wheel, in points, as for a window of our own.
const STEP: f32 = 40.0;

pub(crate) struct View {
    core: Arc<Core>,
    /// Of the panel, in points.
    full: Vec2,
    /// Of the window, in pixels; on a Mac in points.
    size: Cell<(i32, i32)>,
    /// Pixels per point, as the other program says; on a Mac always 1.
    scale: Cell<f32>,
    window: RefCell<Option<Window>>,
}

impl View {
    pub fn new(core: Arc<Core>) -> Option<View> {
        // It takes a moment, and is the same every time.
        static FULL: Mutex<BTreeMap<&str, Vec2>> = Mutex::new(BTreeMap::new());
        let known = lock(&FULL).get(core.kind.device).copied();
        let full = known.or_else(|| size_of(core.kind))?;
        lock(&FULL).insert(core.kind.device, full);
        Some(View { core, full, size: Cell::new((full.x as i32, full.y as i32)), scale: Cell::new(1.0), window: RefCell::new(None) })
    }

    fn pixels(&self, points: Vec2) -> (i32, i32) {
        let s = points * self.scale.get();
        (s.x.round() as i32, s.y.round() as i32)
    }
}

/// A key as VST3 names it: a letter, or else a number for what has none.
fn key(letter: char16, code: int16) -> Option<Key> {
    use VirtualKeyCodes_::*;
    let named = [
        (KEY_BACK, Key::Backspace),
        (KEY_ESCAPE, Key::Escape),
        (KEY_DELETE, Key::Delete),
        (KEY_LEFT, Key::Left),
        (KEY_RIGHT, Key::Right),
        (KEY_UP, Key::Up),
        (KEY_DOWN, Key::Down),
        (KEY_F2, Key::F(2)),
    ];
    let named = named.into_iter().find(|n| n.0 as i64 == code as i64 && code != 0).map(|n| n.1);
    let letter = || char::from_u32(letter as u32).filter(|c| c.is_ascii_graphic()).map(|c| Key::Char(c.to_ascii_lowercase()));
    named.or_else(letter)
}

fn mods(with: int16) -> Mods {
    use KeyModifier_::*;
    let has = |m: KeyModifier| with as i64 & m as i64 != 0;
    // The one that most shortcuts have: Ctrl on Windows, ⌘ on a Mac.
    Mods { shift: has(kShiftKey), alt: has(kAlternateKey), cmd: has(kCommandKey), ctrl: has(kControlKey) }
}

fn is_ours(kind: FIDString) -> bool {
    let ours = if cfg!(target_os = "macos") { kPlatformTypeNSView } else { kPlatformTypeHWND };
    // SAFETY: names that end with a zero, or null.
    HAS_WINDOW && !kind.is_null() && unsafe { CStr::from_ptr(kind) == CStr::from_ptr(ours) }
}

impl View {
    fn key(&self, letter: char16, code: int16, with: int16, pressed: bool) -> tresult {
        safely(|| {
            let w = self.window.borrow();
            let w = w.as_ref().filter(|w| w.keys() == Keys::Some).ok_or(kResultFalse)?;
            let e = key(letter, code).and_then(|k| key_event(Keys::Some, k, mods(with), pressed)).ok_or(kResultFalse)?;
            w.push(e);
            Ok(())
        })
    }
}

impl Class for View {
    type Interfaces = (IPlugView, IPlugViewContentScaleSupport);
}

impl IPlugViewTrait for View {
    unsafe fn isPlatformTypeSupported(&self, kind: FIDString) -> tresult {
        if is_ours(kind) { kResultTrue } else { kResultFalse }
    }

    unsafe fn attached(&self, parent: *mut c_void, kind: FIDString) -> tresult {
        safely(|| {
            if !is_ours(kind) || parent.is_null() || self.window.borrow().is_some() {
                return Err(kInvalidArgument);
            }
            let size = self.size.get();
            let mut face = Face::new(self.core.kind.clone(), Link(self.core.clone()));
            face.use_library(Library::user());
            self.core.panel.watch(true);
            // SAFETY: the other program keeps its window until `removed`.
            match unsafe { Window::open(face, parent, size, self.scale.get()) } {
                Ok(w) => {
                    *self.window.borrow_mut() = Some(w);
                    Ok(())
                }
                Err(e) => {
                    eprintln!("innards can't show its panel: {e:#}");
                    self.core.panel.watch(false);
                    Err(kResultFalse)
                }
            }
        })
    }

    unsafe fn removed(&self) -> tresult {
        safely(|| {
            self.core.panel.watch(false);
            // It ends after it is no longer borrowed: Windows calls back.
            let window = self.window.borrow_mut().take();
            drop(window);
            self.core.stop_listening();
            Ok(())
        })
    }

    unsafe fn onWheel(&self, by: f32) -> tresult {
        safely(|| {
            let w = self.window.borrow();
            let w = w.as_ref().filter(|_| by.is_finite()).ok_or(kResultFalse)?;
            w.push(Event::Scroll { delta: vec2(0.0, by * STEP), precise: false });
            Ok(())
        })
    }

    // Some programs ask here first, others leave keys to the window. While
    // something is typed only the window knows what the letters are.
    unsafe fn onKeyDown(&self, letter: char16, code: int16, with: int16) -> tresult {
        self.key(letter, code, with, true)
    }

    unsafe fn onKeyUp(&self, letter: char16, code: int16, with: int16) -> tresult {
        self.key(letter, code, with, false)
    }

    unsafe fn getSize(&self, out: *mut ViewRect) -> tresult {
        safely(|| {
            let (right, bottom) = self.size.get();
            *unsafe { to(out) }? = ViewRect { left: 0, top: 0, right, bottom };
            Ok(())
        })
    }

    unsafe fn onSize(&self, new: *mut ViewRect) -> tresult {
        safely(|| {
            let r = unsafe { to(new) }?;
            let size = ((r.right - r.left).clamp(1, 16_000), (r.bottom - r.top).clamp(1, 16_000));
            self.size.set(size);
            if let Some(w) = &*self.window.borrow() {
                w.resize(size, self.scale.get());
            }
            Ok(())
        })
    }

    unsafe fn onFocus(&self, _on: TBool) -> tresult {
        kResultOk
    }

    unsafe fn setFrame(&self, _frame: *mut IPlugFrame) -> tresult {
        // It never asks for another size by itself.
        kResultOk
    }

    unsafe fn canResize(&self) -> tresult {
        kResultTrue
    }

    /// Any shape will do: the panel is as large as fits, and the wiring uses
    /// all of it.
    unsafe fn checkSizeConstraint(&self, r: *mut ViewRect) -> tresult {
        safely(|| {
            let r = unsafe { to(r) }?;
            let (w, h) = self.pixels(LEAST);
            (r.right, r.bottom) = (r.right.max(r.left + w), r.bottom.max(r.top + h));
            Ok(())
        })
    }
}

impl IPlugViewContentScaleSupportTrait for View {
    /// Screens with small pixels need more of them. Programs say so before
    /// they show it.
    unsafe fn setContentScaleFactor(&self, by: f32) -> tresult {
        safely(|| {
            if !by.is_finite() || by <= 0.0 {
                return Err(kInvalidArgument);
            }
            // A Mac counts in points anyway.
            if !cfg!(target_os = "macos") {
                self.scale.set(by.clamp(0.5, 4.0));
                match &*self.window.borrow() {
                    // It gets another size as well, if that is wanted.
                    Some(w) => w.resize(self.size.get(), self.scale.get()),
                    None => self.size.set(self.pixels(self.full)),
                }
            }
            Ok(())
        })
    }
}
