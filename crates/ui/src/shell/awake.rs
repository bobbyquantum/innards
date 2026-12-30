//! Keeps the screen on while somebody only watches.

use std::process::{Child, Command, Stdio};

#[derive(Default)]
pub(crate) struct Awake {
    /// Asks the system for us as long as it runs.
    helper: Option<Child>,
    failed: bool,
    #[cfg(windows)]
    asked: bool,
}

impl Awake {
    pub fn set(&mut self, on: bool) {
        #[cfg(windows)]
        if on != self.asked {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn SetThreadExecutionState(flags: u32) -> u32;
            }
            const CONTINUOUS: u32 = 0x8000_0000;
            const DISPLAY: u32 = 2;
            // SAFETY: only says what this thread needs until it says otherwise.
            unsafe { SetThreadExecutionState(CONTINUOUS | if on { DISPLAY } else { 0 }) };
            self.asked = on;
        }
        if !on {
            if let Some(mut h) = self.helper.take() {
                // Fails only when it is gone already.
                let _ = h.kill();
                let _ = h.wait();
            }
        } else if self.helper.is_none() && !self.failed && cfg!(target_os = "macos") {
            // Ends with us even if we can't end it.
            let us = std::process::id().to_string();
            let mut c = Command::new("/usr/bin/caffeinate");
            c.args(["-d", "-w", &us]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            self.helper = c.spawn().ok();
            self.failed = self.helper.is_none();
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.set(false);
    }
}
