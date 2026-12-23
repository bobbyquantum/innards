use crate::geom::{Rect, Vec2};
use crate::ui::Id;

/// What an area reacts to; combine with `|`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sense(pub(crate) u32);

impl Sense {
    /// Knows whether the pointer is over it, without taking anything away
    /// from widgets on or below it.
    pub const HOVER: Self = Self(0);
    pub const CLICK: Self = Self(1);
    /// Drags start after 3 px of movement, less is a click.
    pub const DRAG: Self = Self(2);
    /// Drags start at once (knobs, faders).
    pub const DRAG_NOW: Self = Self(2 | 4);
    /// Gets scroll and pinch when the pointer is on it.
    pub const SCROLL: Self = Self(8);
    /// Can have the keyboard focus (Tab, or click).
    pub const FOCUS: Self = Self(16);
    /// Hides everything below from the pointer.
    pub const BLOCK: Self = Self(32);
    pub(crate) const DROP: Self = Self(64);
    /// Keyboard focus by Tab only.
    pub const TAB: Self = Self(128);

    /// Like [`Sense::DRAG`], for handles: a finger needn't rest on it first.
    pub const GRIP: Self = Self(2 | 256);
    /// Scrolling changes its value. Fingers scroll what is behind it.
    pub const NUDGE: Self = Self(8 | 512);
    /// It scrolls in one direction only; fingers that move across it scroll
    /// what is behind.
    pub const SIDEWAYS: Self = Self(8 | 1024);
    pub const UPRIGHT: Self = Self(8 | 2048);
    /// Every finger on it counts by itself: [`crate::Ui::fingers_on`].
    pub const FINGERS: Self = Self(4096);
    pub(crate) const NUDGE_ONLY: Self = Self(512);
    pub(crate) const GRIP_ONLY: Self = Self(4 | 256);
    pub(crate) const HANDLE_ONLY: Self = Self(256);
    pub(crate) const SIDEWAYS_ONLY: Self = Self(1024);
    pub(crate) const UPRIGHT_ONLY: Self = Self(2048);

    pub(crate) fn has(self, o: Sense) -> bool {
        self.0 & o.0 != 0
    }
}

impl std::ops::BitOr for Sense {
    type Output = Self;
    fn bitor(self, o: Self) -> Self {
        Self(self.0 | o.0)
    }
}

/// Phases of an edit, for grouping undo steps: a drag begins once, changes
/// many times and ends once. Clicks and typed values do all in one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edit {
    /// The value is about to change for the first time in this gesture; take
    /// the undo snapshot now (the value may already have changed this frame).
    pub began: bool,
    pub changed: bool,
    /// The gesture is over: close the undo step.
    pub ended: bool,
}

impl Edit {
    pub const NONE: Self = Self {
        began: false,
        changed: false,
        ended: false,
    };
    /// A complete edit in one frame.
    pub const ONCE: Self = Self {
        began: true,
        changed: true,
        ended: true,
    };
    pub fn or(self, o: Self) -> Self {
        Self {
            began: self.began || o.began,
            changed: self.changed || o.changed,
            ended: self.ended || o.ended,
        }
    }
}

/// What happened to a widget this frame.
#[derive(Clone, Copy, Debug)]
pub struct Response {
    pub id: Id,
    /// Where it is, in local coordinates.
    pub rect: Rect,
    /// The pointer is on it and not busy elsewhere.
    pub hovered: bool,
    /// The primary button went down on it this frame.
    pub pressed: bool,
    /// The primary button is being held since it went down on it.
    pub held: bool,
    pub released: bool,
    /// Pressed and released without dragging.
    pub clicked: bool,
    pub double_clicked: bool,
    /// Right-click, or ctrl-click on macOS.
    pub secondary_clicked: bool,
    pub drag_started: bool,
    pub dragging: bool,
    pub drag_stopped: bool,
    /// Movement in this frame, local units.
    pub drag: Vec2,
    /// Movement since the button went down, local units.
    pub drag_total: Vec2,
    /// Pointer position in local coordinates (far away if outside).
    pub pointer: Vec2,
    pub focused: bool,
    pub edit: Edit,
}

impl Response {
    pub fn changed(&self) -> bool {
        self.edit.changed
    }
    /// Where the current drag started, in local coordinates.
    pub fn drag_origin(&self) -> Vec2 {
        self.pointer - self.drag_total
    }
}
