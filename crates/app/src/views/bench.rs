//! Circuit bench.

use innards_ui::{Rect, Ui};

use crate::desk::Desk;

#[derive(Default)]
pub struct Bench;

impl Bench {
    pub fn show(&mut self, ui: &mut Ui, _desk: &mut Desk, r: Rect, _device: u64, _path: &[innards_engine::NodeId], _node: innards_engine::NodeId) {
        super::hint(ui, r, "bench");
    }
    pub fn wants_escape(&self) -> bool {
        false
    }
}
