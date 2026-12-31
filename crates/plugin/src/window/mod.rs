//! A window inside the window of another program.

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};

use anyhow::Result;
use innards_ui::shell::guest::{Guest, Memory, Place, Wants};
use innards_ui::ui::{Event, Key, KeyEvent, Mods};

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
    keys: Cell<Keys>,
}

/// Which keys are for us. The others are for the program around us: space
/// plays its song.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Keys {
    /// Only the panel is seen, which needs none.
    #[default]
    None,
    /// Those that do something in the wiring.
    Some,
    /// Something is typed, or a menu is open.
    All,
}

impl Keys {
    pub fn has(self, key: Key, m: Mods) -> bool {
        match (self, key) {
            (Keys::None, _) => false,
            (Keys::All, _) => true,
            (_, Key::Escape | Key::Backspace | Key::Delete | Key::Left | Key::Right | Key::Up | Key::Down | Key::F(2)) => !m.alt && !m.ctrl,
            (_, Key::Char(c)) if m.alt || m.ctrl => c == '\0',
            (_, Key::Char(c)) if m.cmd => "acdgvxz".contains(c),
            (_, Key::Char(c)) => !m.shift && "0ahimpstvwxz".contains(c),
            _ => false,
        }
    }
}

/// A key as other programs hand it over; `None` if it isn't for us.
pub(crate) fn key_event(keys: Keys, key: Key, mods: Mods, pressed: bool) -> Option<Event> {
    let position = if let Key::Char(c) = key { Some(c) } else { None };
    keys.has(key, mods).then_some(Event::Key(KeyEvent { key, pressed, repeat: false, mods, position }))
}

/// What became of a frame.
enum Seen {
    Drawn(Wants),
    /// There was nothing new.
    Same,
}

impl Stage {
    fn open(&self, face: Face<Link>, place: Place, size: (u32, u32), scale: f32) -> Result<()> {
        // Under Wine a window inside of another one stays empty with some
        // graphics cards, and nobody is told. The variable is for tests, and
        // for whoever sees nothing on Windows.
        let memory = match cfg!(windows) {
            false => Memory::Never,
            true if innards_host::on_wine() || std::env::var_os("INNARDS_PAINT").is_some() => Memory::Always,
            true => Memory::IfNeeded,
        };
        let panel = Guest::open(face, place, size, scale, memory)?;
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

    /// Hands over the last picture, if it is on us to paint it.
    #[cfg(windows)]
    fn paint(&self, how: impl FnOnce(&[u8], (u32, u32))) {
        if let Ok(p) = self.panel.try_borrow()
            && let Some((picture, size)) = p.as_ref().and_then(|p| p.picture())
        {
            how(picture, size);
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
            Ok(wants) => {
                let all = wants.typing.is_some() || panel.has_popup();
                self.keys.set(if all { Keys::All } else if panel.app.is_inside() { Keys::Some } else { Keys::None });
                Seen::Drawn(wants)
            }
            Err(_) => {
                // The last picture stays, and the sound goes on. Nobody knows in
                // what state the rest is, so it isn't touched any more.
                std::mem::forget(place.take());
                Seen::Same
            }
        }
    }
}
