//! Running an [`App`]: in a window, or headless for tests and pictures. Both
//! use the same driver, so what works in one works in the other.

#[cfg(not(target_family = "wasm"))]
mod awake;
#[cfg(not(target_family = "wasm"))]
pub mod canvas;
#[cfg(not(target_family = "wasm"))]
pub mod guest;
#[cfg(not(target_family = "wasm"))]
mod headless;
#[cfg(target_os = "macos")]
#[doc(hidden)]
pub mod handle;
#[cfg(target_family = "wasm")]
pub mod page;
#[cfg(target_os = "macos")]
#[doc(hidden)]
pub mod opened;
#[cfg(target_os = "macos")]
#[doc(hidden)]
pub mod quit;
mod surface;
#[cfg(not(target_family = "wasm"))]
mod window;

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::PathBuf;

use anyhow::Result;

#[cfg(not(target_family = "wasm"))]
pub use headless::Headless;
#[cfg(not(target_family = "wasm"))]
pub use window::{WindowOptions, run_window};

use crate::geom::{Vec2, vec2};
use crate::ui::{Clipboard, Event, Touch, Ui, Waker};

/// The smallest phones, with a keyboard over half of the screen. Smaller
/// windows come from window managers and from being minimized.
const LEAST: Vec2 = vec2(340.0, 300.0);

/// An application, or a single view of one.
pub trait App {
    /// Draw the interface and react to it. Called whenever something
    /// happened; call [`Ui::request_redraw`] to be called again at once.
    fn frame(&mut self, ui: &mut Ui);

    /// The user wants to close the window; return false to stay open (and
    /// ask about unsaved work in the next frames).
    fn close_requested(&mut self) -> bool {
        true
    }

    /// The last frame panicked. Return true if the app has put itself in
    /// order and the next frame can be tried; otherwise the panic goes on.
    fn recovered(&mut self) -> bool {
        false
    }

    /// Files were dropped on the window, after the frame in which no widget
    /// took them with [`Ui::files_dropped_on`].
    fn files_dropped(&mut self, files: &[PathBuf], at: Vec2) {
        let _ = (files, at);
    }

    /// The system wants these files opened: somebody double-clicked them, or
    /// dropped them on the program's icon.
    fn files_opened(&mut self, files: &[PathBuf]) {
        let _ = files;
    }
}

/// Lets a closure be an app: `h.frame(&mut View(|ui| …))`.
pub struct View<F>(pub F);

impl<F: FnMut(&mut Ui)> App for View<F> {
    fn frame(&mut self, ui: &mut Ui) {
        (self.0)(ui);
    }
}

/// Feeds events to the [`Ui`] and runs frames.
pub(crate) struct Driver {
    pub ui: Ui,
    queue: VecDeque<Event>,
    /// What fingers did, translated: comes before the rest of the queue.
    inner: VecDeque<Event>,
    /// Time has been told to the fingers in this run.
    ticked: bool,
}

impl Driver {
    pub fn new(clipboard: Box<dyn Clipboard>, waker: Waker) -> Result<Self> {
        Ok(Self {
            ui: Ui::new(clipboard, waker)?,
            queue: VecDeque::new(),
            inner: VecDeque::new(),
            ticked: false,
        })
    }

    pub fn push(&mut self, e: Event) {
        self.queue.push_back(e);
    }

    /// Events up to and including the first discrete one, plus the text it
    /// produced.
    fn next_events(&mut self, now: f64) -> Vec<Event> {
        let mut out = Vec::new();
        loop {
            if self.inner.is_empty() {
                match self.queue.front() {
                    Some(&Event::Touch { finger, what, at }) => {
                        // What a finger is on can depend on what came before.
                        if what != Touch::Moved && !out.is_empty() {
                            break;
                        }
                        self.queue.pop_front();
                        self.inner.extend(self.ui.touched(finger, what, at, now));
                        if what != Touch::Moved && self.inner.is_empty() {
                            break;
                        }
                        // And what it does next on how the first touch was seen.
                        if what == Touch::Down {
                            out.extend(self.inner.drain(..));
                            break;
                        }
                        continue;
                    }
                    Some(_) => {
                        let e = self.queue.pop_front();
                        if matches!(e, Some(Event::PointerMoved(_) | Event::Button { .. } | Event::Scroll { .. } | Event::Pinch(_))) {
                            self.ui.mouse_used();
                        }
                        self.inner.extend(e);
                    }
                    None if self.ticked => break,
                    None => {
                        self.ticked = true;
                        self.inner.extend(self.ui.touch_tick(now));
                        continue;
                    }
                }
            }
            let Some(e) = self.inner.front() else { break };
            // A key goes to what the pointer is on: let that settle first.
            // And zooming happens where the pointer was, not where it goes.
            let split = match e {
                Event::Key(_) => !out.is_empty(),
                Event::PointerMoved(_) => out
                    .iter()
                    .any(|e| matches!(e, Event::Scroll { .. } | Event::Pinch(_))),
                _ => false,
            };
            if split {
                break;
            }
            let Some(e) = self.inner.pop_front() else {
                break;
            };
            let discrete = e.is_discrete();
            out.push(e);
            if discrete {
                while let (true, Some(Event::Text(_))) = (self.inner.is_empty(), self.queue.front()) {
                    out.extend(self.queue.pop_front());
                }
                break;
            }
        }
        out
    }

    /// Run frames until all events are used. Only the last one is left in
    /// the painter to be drawn. No app has to think of windows smaller than
    /// [`LEAST`]: it draws for that, and what doesn't fit isn't seen.
    pub fn run(&mut self, app: &mut dyn App, size: Vec2, scale: f32, now: f64) {
        let size = vec2(size.x.max(LEAST.x), size.y.max(LEAST.y));
        self.ticked = false;
        // What was asked last time is done or refused.
        (self.ui.out.zoom_window, self.ui.out.full_screen) = (false, None);
        self.ui.out.install = false;
        loop {
            let events = self.next_events(now);
            // Requests of frames that aren't shown must not get lost.
            let before = std::mem::take(&mut self.ui.out);
            self.ui.begin(size, scale, now, events);
            let drawn = catch_unwind(AssertUnwindSafe(|| app.frame(&mut self.ui)));
            if let Err(why) = drawn {
                if !app.recovered() {
                    resume_unwind(why);
                }
                // The next frame starts from scratch.
                self.ui.request_redraw();
            }
            // What nothing on the way wanted.
            let files = self.ui.take_dropped();
            if !files.is_empty() {
                let at = self.ui.pointer().unwrap_or_default();
                app.files_dropped(&files, at);
                self.ui.request_redraw();
            }
            self.ui.end();
            let out = &mut self.ui.out;
            out.quit |= before.quit;
            out.install |= before.install;
            out.zoom_window |= before.zoom_window;
            out.full_screen = out.full_screen.or(before.full_screen);
            out.title = out.title.take().or(before.title);
            if self.queue.is_empty() && self.inner.is_empty() && self.ticked {
                break;
            }
        }
    }
}
