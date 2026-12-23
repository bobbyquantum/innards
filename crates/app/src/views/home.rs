//! Start screen.

use innards_ui::{Rect, Ui};

use crate::desk::Desk;

#[derive(Default)]
pub struct Home;

impl Home {
    pub fn show(&mut self, ui: &mut Ui, _desk: &mut Desk, r: Rect) {
        super::hint(ui, r, "home");
    }
}
