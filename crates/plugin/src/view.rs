//! The front panel as VST3 wants it: something that another program puts into
//! a window of its own.

use std::cell::{Cell, RefCell};
use std::ffi::{CStr, c_void};
use std::sync::{Arc, OnceLock};

use innards_ui::{Vec2, ui::Event, vec2};
use vst3::Class;
use vst3::Steinberg::*;

use crate::face::{Face, size_of};
use crate::vst3::{Core, Link, safely, to};
use crate::window::Window;

/// Systems that there is a window for.
pub(crate) const HAS_WINDOW: bool = cfg!(any(windows, target_os = "macos"));
/// How much smaller or larger than drawn it may be.
const ZOOM: std::ops::RangeInclusive<f32> = 0.6..=3.0;
/// A step of the wheel, in points, as for a window of our own.
const STEP: f32 = 40.0;

pub(crate) struct View {
    core: Arc<Core>,
    /// Of the panel, in points.
    full: Vec2,
    /// Of the window, in pixels; on a Mac in points.
    size: Cell<(i32, i32)>,
    window: RefCell<Option<Window>>,
}

impl View {
    pub fn new(core: Arc<Core>) -> Option<View> {
        // It takes a moment, and is the same every time.
        static FULL: OnceLock<Option<Vec2>> = OnceLock::new();
        let full = (*FULL.get_or_init(|| size_of(core.kind)))?;
        Some(View { core, full, size: Cell::new((full.x as i32, full.y as i32)), window: RefCell::new(None) })
    }

    fn zoomed(&self, by: f32) -> (i32, i32) {
        let s = self.full * by.clamp(*ZOOM.start(), *ZOOM.end());
        (s.x.round() as i32, s.y.round() as i32)
    }

    /// Pixels per point in a window of this size: all of it is seen.
    fn scale(&self, (w, h): (i32, i32)) -> f32 {
        (w as f32 / self.full.x).min(h as f32 / self.full.y).max(0.1)
    }
}

fn is_ours(kind: FIDString) -> bool {
    let ours = if cfg!(target_os = "macos") { kPlatformTypeNSView } else { kPlatformTypeHWND };
    // SAFETY: names that end with a zero, or null.
    HAS_WINDOW && !kind.is_null() && unsafe { CStr::from_ptr(kind) == CStr::from_ptr(ours) }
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
            let face = Face::new(self.core.kind.clone(), Link(self.core.clone()));
            self.core.panel.watch(true);
            // SAFETY: the other program keeps its window until `removed`.
            match unsafe { Window::open(face, parent, size, self.scale(size)) } {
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
            let _window = self.window.borrow_mut().take();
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

    // Keys come to the window by themselves while something is typed there.
    // All others are for the other program: space plays its song.
    unsafe fn onKeyDown(&self, _key: char16, _code: int16, _with: int16) -> tresult {
        kResultFalse
    }

    unsafe fn onKeyUp(&self, _key: char16, _code: int16, _with: int16) -> tresult {
        kResultFalse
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
                w.resize(size, self.scale(size));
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

    /// The panel keeps its shape.
    unsafe fn checkSizeConstraint(&self, r: *mut ViewRect) -> tresult {
        safely(|| {
            let r = unsafe { to(r) }?;
            let new = vec2((r.right - r.left) as f32 / self.full.x, (r.bottom - r.top) as f32 / self.full.y);
            let now = self.scale(self.size.get());
            // Follow the side that somebody pulls at.
            let by = if (new.x - now).abs() >= (new.y - now).abs() { new.x } else { new.y };
            let (w, h) = self.zoomed(by);
            (r.right, r.bottom) = (r.left + w, r.top + h);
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
            if self.window.borrow().is_none() && !cfg!(target_os = "macos") {
                self.size.set(self.zoomed(by));
            }
            Ok(())
        })
    }
}
