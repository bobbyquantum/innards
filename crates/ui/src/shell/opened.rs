//! Files that somebody double-clicks in the Finder, or drops on the icon in
//! the Dock. macOS doesn't start a second program for them and tells no
//! arguments either: it sends the running one a message, which goes to the
//! application delegate. winit's has no ear for it, so it is given one, as in
//! `quit.rs`.

use std::ffi::{CStr, OsStr, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use crate::ui::Waker;

static FILES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static WAKER: OnceLock<Waker> = OnceLock::new();

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn class_addMethod(class: *mut c_void, name: *const c_void, imp: *const c_void, types: *const c_char) -> bool;
    fn objc_msgSend();
}

/// Send a message without arguments.
///
/// # Safety
/// `R` has to be what that method returns, and no larger than a pointer.
pub(super) unsafe fn ask<R>(of: *mut c_void, name: &CStr) -> R {
    // SAFETY: the caller vouches for the signature.
    unsafe {
        let send: extern "C" fn(*mut c_void, *const c_void) -> R = std::mem::transmute(objc_msgSend as *const c_void);
        send(of, sel_registerName(name.as_ptr()))
    }
}

/// Where a file is. macOS likes to spell ö as an o and two dots. The name goes
/// into the list of recent songs and onto the screen, so it is put together
/// again, unless there is a file only under the other spelling.
///
/// # Safety
/// `url` has to be an NSURL.
unsafe fn path(url: *mut c_void) -> Option<PathBuf> {
    let read = |text: *const c_char| {
        // SAFETY: a C string that lives as long as the object it came from.
        (!text.is_null()).then(|| PathBuf::from(OsStr::from_bytes(unsafe { CStr::from_ptr(text) }.to_bytes())))
    };
    // SAFETY: the messages are those of NSURL and NSString. Nothing at all
    // answers with nothing.
    let (raw, whole) = unsafe {
        let name = ask::<*mut c_void>(ask(url, c"path"), c"precomposedStringWithCanonicalMapping");
        (read(ask(url, c"fileSystemRepresentation")), read(ask(name, c"UTF8String")))
    };
    let only_raw = raw.as_ref().is_some_and(|r| r.exists()) && !whole.as_ref().is_some_and(|w| w.exists());
    if only_raw { raw } else { whole.or(raw) }
}

/// `application:openURLs:`
extern "C" fn open_urls(_this: *mut c_void, _name: *const c_void, _app: *mut c_void, urls: *mut c_void) {
    // SAFETY: `urls` is an NSArray of NSURL, and the messages are theirs. The
    // text lives as long as its URL, which the array holds.
    let files = unsafe {
        let at: extern "C" fn(*mut c_void, *const c_void, usize) -> *mut c_void = std::mem::transmute(objc_msgSend as *const c_void);
        let nth = sel_registerName(c"objectAtIndex:".as_ptr());
        let url = |i| Some(at(urls, nth, i)).filter(|u| ask::<bool>(*u, c"isFileURL"));
        (0..ask::<usize>(urls, c"count")).filter_map(url).filter_map(|u| path(u)).collect::<Vec<_>>()
    };
    if let Ok(mut all) = FILES.lock() {
        all.extend(files);
    }
    if let Some(w) = WAKER.get() {
        w.wake();
    }
}

/// Call after the event loop was made and before it runs: what the program
/// was started with comes first of all. False if there is no such delegate.
pub fn listen(waker: Waker) -> bool {
    const DELEGATE: &CStr = c"WinitApplicationDelegate";
    const METHOD: &CStr = c"application:openURLs:";
    // Returns nothing; takes self, the selector and two objects.
    const TYPES: &CStr = c"v@:@@";
    let _ = WAKER.set(waker);
    // SAFETY: plain calls into the Objective-C runtime with valid strings;
    // the function has the signature that `TYPES` describes.
    unsafe {
        let class = objc_getClass(DELEGATE.as_ptr());
        !class.is_null()
            && class_addMethod(class, sel_registerName(METHOD.as_ptr()), open_urls as *const c_void, TYPES.as_ptr())
    }
}

/// What was opened since the last call.
pub fn take() -> Vec<PathBuf> {
    FILES.lock().map(|mut f| std::mem::take(&mut *f)).unwrap_or_default()
}
