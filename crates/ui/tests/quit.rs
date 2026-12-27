//! "Quit" must ask the app instead of ending the program, and files that the
//! system wants opened must arrive, and a window must hold still when told to.
//! None is ever seen: the event loop is made but never runs.

#[cfg(target_os = "macos")]
fn main() {
    use std::ffi::{c_char, c_void};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use innards_ui::Waker;
    use innards_ui::shell::{handle, opened, quit};

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
    }

    let events = winit::event_loop::EventLoop::<()>::with_user_event().build().expect("event loop");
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

        // As the Finder does it, or the Dock.
        let w = woken.clone();
        assert!(opened::listen(Waker::new(move || w.store(true, Ordering::Relaxed))), "can't hear of files");
        let text: extern "C" fn(*mut c_void, *const c_void, *const c_char) -> *mut c_void = std::mem::transmute(objc_msgSend as *const c_void);
        let make: extern "C" fn(*mut c_void, *const c_void, *mut c_void) -> *mut c_void = std::mem::transmute(objc_msgSend as *const c_void);
        let string = |s: &std::ffi::CStr| text(objc_getClass(c"NSString".as_ptr()), sel_registerName(c"stringWithUTF8String:".as_ptr()), s.as_ptr());
        let url = objc_getClass(c"NSURL".as_ptr());
        let file = make(url, sel_registerName(c"fileURLWithPath:".as_ptr()), string(c"/tmp/Größe 5 %.innards"));
        let page = make(url, sel_registerName(c"URLWithString:".as_ptr()), string(c"https://example.org/x.innards"));
        let list = get(objc_getClass(c"NSMutableArray".as_ptr()), sel_registerName(c"array".as_ptr()));
        send(list, sel_registerName(c"addObject:".as_ptr()), file);
        send(list, sel_registerName(c"addObject:".as_ptr()), page);
        let delegate = get(app, sel_registerName(c"delegate".as_ptr()));
        let open: extern "C" fn(*mut c_void, *const c_void, *mut c_void, *mut c_void) = std::mem::transmute(objc_msgSend as *const c_void);
        open(delegate, sel_registerName(c"application:openURLs:".as_ptr()), app, list);
        assert!(woken.swap(false, Ordering::Relaxed), "nobody was told");
        assert_eq!(opened::take(), [std::path::PathBuf::from("/tmp/Größe 5 %.innards")]);
        assert!(opened::take().is_empty());
        println!("files arrive: ok");

        #[allow(deprecated)]
        let window = events.create_window(winit::window::Window::default_attributes().with_visible(false)).expect("window");
        let all = get(app, sel_registerName(c"windows".as_ptr()));
        let first = get(all, sel_registerName(c"firstObject".as_ptr()));
        let is: extern "C" fn(*mut c_void, *const c_void) -> bool = std::mem::transmute(objc_msgSend as *const c_void);
        let movable = || is(first, sel_registerName(c"isMovable".as_ptr()));
        assert!(!first.is_null() && movable());
        handle::set_movable(&window, false);
        assert!(!movable());
        handle::set_movable(&window, true);
        assert!(movable());
        println!("the window holds still: ok");

        send(app, sel_registerName(c"terminate:".as_ptr()), std::ptr::null_mut());
        assert!(quit::wanted() && woken.load(Ordering::Relaxed) && !quit::wanted());
        println!("quitting asks first: ok");
        libc_exit(0);
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}
