//! "Quit" must ask the app instead of ending the program. No window opens:
//! the event loop is made but never runs.

#[cfg(target_os = "macos")]
fn main() {
    use std::ffi::{c_char, c_void};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use innards_ui::{Waker, shell::quit};

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
    }

    let _loop = winit::event_loop::EventLoop::<()>::with_user_event().build().expect("event loop");
    let woken = Arc::new(AtomicBool::new(false));
    let w = woken.clone();
    assert!(quit::catch(Waker::new(move || w.store(true, Ordering::Relaxed))), "can't catch quitting");
    unsafe extern "C" fn too_early() {
        eprintln!("the program was ended without being asked");
        unsafe { libc_exit(1) };
    }
    unsafe extern "C" {
        fn atexit(f: unsafe extern "C" fn()) -> i32;
        #[link_name = "_exit"]
        fn libc_exit(code: i32) -> !;
    }
    // SAFETY: message sends with the signatures of the methods called.
    unsafe {
        atexit(too_early);
        let get: extern "C" fn(*mut c_void, *const c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as *const c_void);
        let app = get(objc_getClass(c"NSApplication".as_ptr()), sel_registerName(c"sharedApplication".as_ptr()));
        let send: extern "C" fn(*mut c_void, *const c_void, *mut c_void) = std::mem::transmute(objc_msgSend as *const c_void);
        send(app, sel_registerName(c"terminate:".as_ptr()), std::ptr::null_mut());
        assert!(quit::wanted() && woken.load(Ordering::Relaxed) && !quit::wanted());
        println!("quitting asks first: ok");
        libc_exit(0);
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}
