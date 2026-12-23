//! What the program runs on: files, clocks, and work beside the interface.
//!
//! On a computer all of this is the standard library and nothing else. A
//! browser has no files, no clock that std knows and only one thread; there
//! the same names stand for a disk in memory that the page keeps in the
//! browser's storage ([`fs`]), the page's clock ([`time`]) and a queue that
//! is worked off between frames ([`work`]). Everybody else can go on as if
//! nothing had changed.

pub mod fs;
pub mod work;
#[cfg(target_family = "wasm")]
pub mod web;

/// Clocks: `std::time`, or the page's.
pub mod time {
    #[cfg(not(target_family = "wasm"))]
    pub use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    #[cfg(target_family = "wasm")]
    pub use web_time::{Duration, Instant, SystemTime, UNIX_EPOCH};
}

use std::path::PathBuf;

/// Running in a browser?
pub const WEB: bool = cfg!(target_family = "wasm");

/// The user's own folder. In a browser there is only the one disk.
pub fn home() -> PathBuf {
    if WEB {
        return PathBuf::from("/");
    }
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// Tells programs apart that run at the same time.
pub fn process_id() -> u32 {
    // Only one page at a time can have the disk.
    if WEB { 1 } else { std::process::id() }
}

/// A keyboard with ⌘ and ⌥.
pub fn has_command_key() -> bool {
    #[cfg(target_family = "wasm")]
    return web::has_command_key();
    #[cfg(not(target_family = "wasm"))]
    return cfg!(target_os = "macos");
}
