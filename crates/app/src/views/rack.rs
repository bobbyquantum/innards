//! Devices of a track.

use innards_ui::{Rect, Ui};

use crate::desk::Desk;

#[derive(Default)]
pub struct Rack;

impl Rack {
    pub fn show(&mut self, ui: &mut Ui, _desk: &mut Desk, r: Rect, _track: u64, _full: bool) {
        super::hint(ui, r, "rack");
    }
    /// Controls beside the dock's tabs.
    pub fn head(&mut self, _ui: &mut Ui, _desk: &mut Desk, _r: Rect, _track: u64) {}
}
