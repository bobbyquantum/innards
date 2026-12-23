//! ⌘Q, "Quit" in the menu or the Dock, and logging out all end a macOS
//! program at once, without closing its window first: unsaved work would be
//! gone. winit has no event for it, so the application delegate it installs
//! is taught to say "not now", and the window is asked to close instead.

use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::ui::Waker;

static WANTED: AtomicBool = AtomicBool::new(false);
static WAKER: OnceLock<Waker> = OnceLock::new();

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn class_addMethod(class: *mut c_void, name: *const c_void, imp: *const c_void, types: *const c_char) -> bool;
}

/// `NSTerminateCancel`
const NOT_NOW: usize = 0;

/// `applicationShouldTerminate:`
extern "C" fn should_terminate(_this: *mut c_void, _name: *const c_void, _app: *mut c_void) -> usize {
    WANTED.store(true, Ordering::Relaxed);
    if let Some(w) = WAKER.get() {
        w.wake();
    }
    NOT_NOW
}

/// Call after the event loop was made. False if quitting can't be caught.
pub fn catch(waker: Waker) -> bool {
    const DELEGATE: &CStr = c"WinitApplicationDelegate";
    const METHOD: &CStr = c"applicationShouldTerminate:";
    // Returns an unsigned long; takes self, the selector and an object.
    const TYPES: &CStr = c"Q@:@";
    let _ = WAKER.set(waker);
    // SAFETY: plain calls into the Objective-C runtime with valid strings;
    // the function has the signature that `TYPES` describes.
    unsafe {
        let class = objc_getClass(DELEGATE.as_ptr());
        !class.is_null()
            && class_addMethod(class, sel_registerName(METHOD.as_ptr()), should_terminate as *const c_void, TYPES.as_ptr())
    }
}

/// Has the user wanted to quit since the last call?
pub fn wanted() -> bool {
    WANTED.swap(false, Ordering::Relaxed)
}
