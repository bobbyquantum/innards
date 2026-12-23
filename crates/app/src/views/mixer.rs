//! Mixer.

use innards_ui::{Rect, Ui};

use crate::desk::Desk;

#[derive(Default)]
pub struct Mixer;

impl Mixer {
    pub fn show(&mut self, ui: &mut Ui, _desk: &mut Desk, r: Rect) {
        super::hint(ui, r, "mixer");
    }
}
