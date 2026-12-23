//! Piano roll.

use innards_ui::{Rect, Ui};

use crate::desk::Desk;

#[derive(Default)]
pub struct Roll;

impl Roll {
    pub fn show(&mut self, ui: &mut Ui, _desk: &mut Desk, r: Rect, _clip: u64) {
        super::hint(ui, r, "roll");
    }
    pub fn wants_escape(&self) -> bool {
        false
    }
}
