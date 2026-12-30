use std::ffi::c_void;
use std::ptr::null_mut;

use super::Clipboard;

type Handle = *mut c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(window: Handle) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn GetClipboardData(format: u32) -> Handle;
    fn SetClipboardData(format: u32, data: Handle) -> Handle;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> Handle;
    fn GlobalFree(h: Handle) -> Handle;
    fn GlobalLock(h: Handle) -> *mut c_void;
    fn GlobalUnlock(h: Handle) -> i32;
    fn GlobalSize(h: Handle) -> usize;
}

/// UTF-16 that ends in zero.
const TEXT: u32 = 13;
const MOVEABLE: u32 = 2;

#[derive(Default)]
pub struct SystemClipboard {
    /// Used if another program doesn't let go of the clipboard.
    fallback: String,
}

/// It is open while this lives.
struct Open;

impl Open {
    fn new() -> Option<Open> {
        // Others have it for a moment only.
        for _ in 0..10 {
            // SAFETY: for the program as a whole, not for a window.
            if unsafe { OpenClipboard(null_mut()) } != 0 {
                return Some(Open);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        None
    }

    fn read(&self) -> Option<String> {
        // SAFETY: the data belongs to the clipboard, which stays open. It is
        // read no further than it is long.
        unsafe {
            let h = GetClipboardData(TEXT);
            if h.is_null() {
                return None;
            }
            let at = GlobalLock(h) as *const u16;
            if at.is_null() {
                return None;
            }
            let all = std::slice::from_raw_parts(at, GlobalSize(h) / 2);
            let end = all.iter().position(|c| *c == 0).unwrap_or(all.len());
            let text = String::from_utf16_lossy(&all[..end]).replace("\r\n", "\n");
            GlobalUnlock(h);
            Some(text)
        }
    }

    fn write(&self, text: &str) {
        let text: Vec<u16> = text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).collect();
        // SAFETY: as much is written as was asked for. The memory belongs to
        // the clipboard once that has taken it.
        unsafe {
            let h = GlobalAlloc(MOVEABLE, text.len() * 2);
            if h.is_null() {
                return;
            }
            let at = GlobalLock(h) as *mut u16;
            if !at.is_null() {
                std::ptr::copy_nonoverlapping(text.as_ptr(), at, text.len());
                GlobalUnlock(h);
            }
            EmptyClipboard();
            if at.is_null() || SetClipboardData(TEXT, h).is_null() {
                GlobalFree(h);
            }
        }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: it was opened.
        unsafe { CloseClipboard() };
    }
}

impl Clipboard for SystemClipboard {
    fn get(&mut self) -> String {
        match Open::new() {
            // Without text, as after copying a picture, there is nothing.
            Some(c) => c.read().unwrap_or_default(),
            None => self.fallback.clone(),
        }
    }
    fn set(&mut self, text: &str) {
        self.fallback = text.into();
        if let Some(c) = Open::new() {
            c.write(text);
        }
    }
}
