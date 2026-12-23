//! Arrangement.

use innards_ui::{Rect, Ui};

use crate::desk::Desk;

#[derive(Default)]
pub struct Arrange;

impl Arrange {
    pub fn show(&mut self, ui: &mut Ui, _desk: &mut Desk, r: Rect) {
        super::hint(ui, r, "arrange");
    }
    /// Track and time at a point of the window.
    pub fn at(&self, _desk: &Desk, _p: innards_ui::Vec2) -> Option<(Option<u64>, innards_song::Tick)> {
        None
    }
}
