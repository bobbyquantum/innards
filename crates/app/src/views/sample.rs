//! Sample editor.

use innards_ui::{Rect, Ui};

use crate::desk::Desk;

#[derive(Default)]
pub struct SampleView;

impl SampleView {
    pub fn show(&mut self, ui: &mut Ui, _desk: &mut Desk, r: Rect, _name: &str) {
        super::hint(ui, r, "sample");
    }
    pub fn show_clip(&mut self, ui: &mut Ui, _desk: &mut Desk, r: Rect, _clip: u64) {
        super::hint(ui, r, "audio clip");
    }
}
