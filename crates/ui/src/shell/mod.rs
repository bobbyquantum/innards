//! Running an [`App`]: in a window, or headless for tests and pictures. Both
//! use the same driver, so what works in one works in the other.

#[cfg(not(target_family = "wasm"))]
mod headless;
#[cfg(target_family = "wasm")]
pub mod page;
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
use crate::ui::{Clipboard, Event, Ui, Waker};

/// Smaller windows come from window managers and from being minimized.
const LEAST: Vec2 = vec2(480.0, 320.0);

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
}

impl Driver {
    pub fn new(clipboard: Box<dyn Clipboard>, waker: Waker) -> Result<Self> {
        Ok(Self {
            ui: Ui::new(clipboard, waker)?,
            queue: VecDeque::new(),
        })
    }

    pub fn push(&mut self, e: Event) {
        self.queue.push_back(e);
    }

    /// Events up to and including the first discrete one, plus the text it
    /// produced.
    fn next_events(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        while let Some(e) = self.queue.front() {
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
            let Some(e) = self.queue.pop_front() else {
                break;
            };
            let discrete = e.is_discrete();
            out.push(e);
            if discrete {
                while let Some(Event::Text(_)) = self.queue.front() {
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
        loop {
            let events = self.next_events();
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
            out.title = out.title.take().or(before.title);
            if self.queue.is_empty() {
                break;
            }
        }
    }
}
