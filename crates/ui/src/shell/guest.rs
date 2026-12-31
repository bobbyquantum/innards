//! The app in a window that belongs to another program, which also owns the
//! loop: it says what happens and when there is time for a frame.

use std::ffi::c_void;
use std::num::NonZeroIsize;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use anyhow::{Context, Result};
use wgpu::rwh;

use crate::geom::{Rect, vec2};
use crate::gfx::renderer::Offscreen;
use crate::shell::surface::{Shown, Surface};
use crate::shell::{App, Driver};
use crate::ui::{Cursor, Event, SystemClipboard, Waker};

/// Before the next try to draw when the system refused, in seconds.
const BREATH: f64 = 0.05;

/// The part of the other program's window that is ours.
#[derive(Clone, Copy)]
pub struct Place {
    window: rwh::RawWindowHandle,
    display: rwh::RawDisplayHandle,
}

// SAFETY: these are only numbers; whoever made one promised that the window
// is there for as long as they are used.
unsafe impl Send for Place {}
unsafe impl Sync for Place {}

impl Place {
    /// A window of Windows: its HWND and the HINSTANCE that it was made with.
    ///
    /// # Safety
    /// It must live longer than the [`Guest`] in it.
    pub unsafe fn windows(hwnd: isize, instance: isize) -> Option<Place> {
        let mut h = rwh::Win32WindowHandle::new(NonZeroIsize::new(hwnd)?);
        h.hinstance = NonZeroIsize::new(instance);
        Some(Place { window: h.into(), display: rwh::WindowsDisplayHandle::new().into() })
    }

    /// An NSView of macOS. Only for the main thread.
    ///
    /// # Safety
    /// As above.
    pub unsafe fn mac(view: *mut c_void) -> Option<Place> {
        let h = rwh::AppKitWindowHandle::new(NonNull::new(view)?);
        Some(Place { window: h.into(), display: rwh::AppKitDisplayHandle::new().into() })
    }
}

impl rwh::HasWindowHandle for Place {
    fn window_handle(&self) -> Result<rwh::WindowHandle<'_>, rwh::HandleError> {
        // SAFETY: promised by whoever made it.
        Ok(unsafe { rwh::WindowHandle::borrow_raw(self.window) })
    }
}

impl rwh::HasDisplayHandle for Place {
    fn display_handle(&self) -> Result<rwh::DisplayHandle<'_>, rwh::HandleError> {
        // SAFETY: as above.
        Ok(unsafe { rwh::DisplayHandle::borrow_raw(self.display) })
    }
}

/// Where the pictures go.
enum Canvas {
    Window(Box<Surface<Place>>),
    /// For whoever has the window to paint it there, see [`Guest::picture`].
    Memory { drawer: Box<Offscreen>, picture: Vec<u8>, size: (u32, u32) },
}

/// May pictures be drawn in memory? It takes longer, but always works.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Memory {
    /// Nobody would paint them.
    Never,
    /// If the window can't be drawn to.
    IfNeeded,
    Always,
}

/// An [`App`] in a [`Place`].
pub struct Guest<A> {
    pub app: A,
    driver: Driver,
    canvas: Canvas,
    /// In physical pixels, and how many of them are one of ours.
    size: (u32, u32),
    scale: f32,
    start: Instant,
    /// When the next frame is due, if nothing happens before.
    next: Option<f64>,
    woken: Arc<AtomicBool>,
}

/// What the window has to do after a frame.
#[derive(Clone, Copy, PartialEq)]
pub struct Wants {
    pub cursor: Cursor,
    /// Where text is being typed, if it is.
    pub typing: Option<Rect>,
}

impl<A: App> Guest<A> {
    pub fn open(app: A, place: Place, size: (u32, u32), scale: f32, memory: Memory) -> Result<Self> {
        let woken = Arc::new(AtomicBool::new(false));
        let flag = woken.clone();
        let waker = Waker(Arc::new(move || flag.store(true, Ordering::Relaxed)));
        let driver = Driver::new(Box::<SystemClipboard>::default(), waker)?;
        let window = || pollster::block_on(Surface::open(place, size, crate::gfx::renderer::backends())).map(|s| Canvas::Window(Box::new(s)));
        let drawn = || Ok(Canvas::Memory { drawer: Box::new(Offscreen::blue_first()?), picture: Vec::new(), size });
        let canvas = match memory {
            Memory::Never => window(),
            Memory::IfNeeded => window().or_else(|_| drawn()),
            Memory::Always => drawn(),
        };
        let canvas = canvas.context("nothing to draw with")?;
        Ok(Self { app, driver, canvas, size, scale, start: Instant::now(), next: Some(0.0), woken })
    }

    fn now(&self) -> f64 {
        1.0 + self.start.elapsed().as_secs_f64()
    }

    pub fn resize(&mut self, size: (u32, u32), scale: f32) {
        if (size, scale) != (self.size, self.scale) {
            (self.size, self.scale) = (size, scale);
            if let Canvas::Window(s) = &mut self.canvas {
                s.resize(size.0, size.1);
            }
            self.next = Some(0.0);
        }
    }

    pub fn push(&mut self, e: Event) {
        self.driver.push(e);
        self.next = Some(0.0);
    }

    /// A menu or the like is open.
    pub fn has_popup(&self) -> bool {
        self.driver.ui.any_popup_open()
    }

    /// Is there anything new to draw?
    pub fn is_due(&self) -> bool {
        self.woken.load(Ordering::Relaxed) || self.next.is_some_and(|t| t <= self.now())
    }

    /// The last picture and its size, if somebody else has to paint it. Four
    /// bytes for a pixel, blue first, row by row from the top.
    pub fn picture(&self) -> Option<(&[u8], (u32, u32))> {
        match &self.canvas {
            Canvas::Memory { picture, size, .. } if !picture.is_empty() => Some((picture, *size)),
            _ => None,
        }
    }

    pub fn frame(&mut self) -> Wants {
        self.woken.store(false, Ordering::Relaxed);
        let now = self.now();
        let size = vec2(self.size.0 as f32 / self.scale, self.size.1 as f32 / self.scale);
        self.driver.run(&mut self.app, size, self.scale, now);
        let shown = match &mut self.canvas {
            Canvas::Window(s) => s.present(&mut self.driver, || ()),
            Canvas::Memory { drawer, picture, size } => {
                let new = (self.size.0.max(1), self.size.1.max(1));
                match drawer.pixels(&mut self.driver.ui.p, new) {
                    Ok(p) => {
                        (*picture, *size) = (p, new);
                        Shown::Yes
                    }
                    Err(_) => Shown::Again,
                }
            }
        };
        let out = &self.driver.ui.out;
        self.next = match shown {
            Shown::Yes => out.redraw_at,
            _ => Some(now + BREATH),
        };
        Wants { cursor: out.cursor, typing: out.ime }
    }
}
