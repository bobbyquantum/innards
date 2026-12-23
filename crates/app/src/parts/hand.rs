//! Gestures that change the project: one undo step each, and Esc lets go.

use innards_song::Project;
use innards_ui::{Edit, Key, Ui};

use crate::desk::{Desk, id_of};

/// Follows the gesture in progress. Views keep one and call
/// [`Hand::frame`] before anything that edits.
#[derive(Default)]
pub struct Hand {
    /// Something has been changed and not sealed yet.
    live: bool,
    /// Esc was pressed: ignore the rest until the button comes up.
    dropped: bool,
    /// The button was up in the last frame. Widgets still report the end of
    /// a drag in the frame in which it comes up.
    idle: bool,
    /// Seconds without a change while the button is up.
    quiet: f32,
}

/// Scrolling over a knob is one gesture as long as it goes on.
const PAUSE: f32 = 0.8;

impl Hand {
    pub fn frame(&mut self, ui: &Ui, desk: &mut Desk) {
        if self.live && ui.pointer_down() && ui.key_pressed(Key::Escape) {
            desk.abort();
            (self.live, self.dropped) = (false, true);
        }
        let up = !ui.pointer_down();
        if up && self.idle {
            self.dropped = false;
        }
        self.idle = up;
        // The widget may have vanished before it could report the end.
        self.quiet = if up { self.quiet + ui.dt() } else { 0.0 };
        if self.live && self.quiet > PAUSE {
            desk.seal();
            self.live = false;
        }
    }

    /// Esc belongs to the gesture.
    pub fn busy(&self) -> bool {
        self.live || self.dropped
    }

    /// Change the project as told by a widget's [`Edit`].
    pub fn change(&mut self, desk: &mut Desk, name: &str, key: u64, edit: Edit, f: impl FnOnce(&mut Project)) {
        if edit.changed && !self.dropped {
            desk.drag(name, key, f);
            self.live = true;
            self.quiet = 0.0;
        }
        if edit.ended && self.live {
            desk.seal();
            self.live = false;
        }
    }

    /// Turn a device's knob.
    pub fn turn(&mut self, desk: &mut Desk, device: u64, knob: &str, value: f32, edit: Edit) {
        self.change(desk, &format!("Change {knob}"), id_of(&(device, knob)), edit, |p| {
            if let Some(d) = p.device_mut(device) {
                d.params.insert(knob.into(), value);
            }
        });
    }
}
