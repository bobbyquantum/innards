//! A window inside the window of another program.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};

use anyhow::Result;
use innards_ui::shell::guest::{Guest, Place, Wants};
use innards_ui::ui::Event;

use crate::face::Face;
use crate::vst3::Link;

#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;
#[cfg(not(any(windows, target_os = "macos")))]
#[path = "none.rs"]
mod system;

pub(crate) use system::Window;

/// The panel in its window. The system calls back in the middle of other
/// calls, so everything is borrowed for a moment only, and events wait for the
/// next frame.
#[derive(Default)]
struct Stage {
    panel: RefCell<Option<Guest<Face<Link>>>>,
    events: RefCell<Vec<Event>>,
}

/// What became of a frame.
enum Seen {
    Drawn(Wants),
    /// There was nothing new.
    Same,
}

impl Stage {
    fn open(&self, face: Face<Link>, place: Place, size: (u32, u32), scale: f32) -> Result<()> {
        let panel = Guest::open(face, place, size, scale)?;
        *self.panel.borrow_mut() = Some(panel);
        Ok(())
    }

    fn push(&self, e: Event) {
        self.events.borrow_mut().push(e);
    }

    fn resize(&self, size: (u32, u32), scale: f32) {
        if let Ok(mut p) = self.panel.try_borrow_mut()
            && let Some(p) = &mut *p
        {
            p.resize(size, scale);
        }
    }

    /// The panel goes before its window does.
    fn close(&self) {
        // Closed from within its own frame, that goes on to its end, and the
        // panel goes with the last hold on this.
        if let Ok(mut p) = self.panel.try_borrow_mut() {
            drop(p.take());
        }
    }

    fn frame(&self) -> Seen {
        // The other program may let time pass while it is told something.
        let Ok(mut place) = self.panel.try_borrow_mut() else { return Seen::Same };
        let Some(panel) = &mut *place else { return Seen::Same };
        let events = std::mem::take(&mut *self.events.borrow_mut());
        events.into_iter().for_each(|e| panel.push(e));
        if !panel.is_due() {
            return Seen::Same;
        }
        match catch_unwind(AssertUnwindSafe(|| panel.frame())) {
            Ok(wants) => Seen::Drawn(wants),
            Err(_) => {
                // The last picture stays, and the sound goes on. Nobody knows in
                // what state the rest is, so it isn't touched any more.
                std::mem::forget(place.take());
                Seen::Same
            }
        }
    }
}
