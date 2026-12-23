//! Patch editor.

use innards_ui::{Rect, Ui};

use crate::desk::Desk;

#[derive(Default)]
pub struct PatchView;

impl PatchView {
    pub fn show(&mut self, ui: &mut Ui, _desk: &mut Desk, r: Rect, _device: u64, _path: &[innards_engine::NodeId]) {
        super::hint(ui, r, "patch");
    }
    pub fn wants_escape(&self) -> bool {
        false
    }
}
