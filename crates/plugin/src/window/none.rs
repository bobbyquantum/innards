//! No window: for systems that no plugin is built for.

use std::ffi::c_void;

use innards_ui::ui::Event;

use crate::face::Face;
use crate::vst3::Link;

pub(crate) struct Window(super::Stage);

impl Window {
    /// # Safety
    /// There is nothing to take care of here.
    pub unsafe fn open(_: Face<Link>, _: *mut c_void, _: (i32, i32), _: f32) -> anyhow::Result<Window> {
        anyhow::bail!("there is no window for this system")
    }
    pub fn push(&self, e: Event) {
        self.0.push(e);
    }
    pub fn keys(&self) -> super::Keys {
        self.0.keys.get()
    }
    pub fn resize(&self, _: (i32, i32), _: f32) {}
}
