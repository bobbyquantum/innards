//! macOS moves a window by the top of it, whatever is drawn there: also while
//! somebody drags a number up and down. So the window is held while the
//! pointer is on anything but the empty part of the bar. winit has no word for
//! that.

use std::ffi::{c_char, c_void};

use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use super::opened::ask;

#[link(name = "objc")]
unsafe extern "C" {
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn objc_msgSend();
}

/// May the system move the window by its title bar? Only from the main thread.
pub fn set_movable(window: &Window, yes: bool) {
    let Ok(RawWindowHandle::AppKit(h)) = window.window_handle().map(|h| h.as_raw()) else { return };
    // SAFETY: the view is alive as long as `window`. `window` and
    // `setMovable:` are messages of NSView and NSWindow, and nothing at all
    // may be asked, too.
    unsafe {
        let of: *mut c_void = ask(h.ns_view.as_ptr(), c"window");
        let set: extern "C" fn(*mut c_void, *const c_void, bool) = std::mem::transmute(objc_msgSend as *const c_void);
        set(of, sel_registerName(c"setMovable:".as_ptr()), yes);
    }
}
