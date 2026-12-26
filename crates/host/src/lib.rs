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

/// How well the songs are kept that the program saves by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Storage {
    /// Until the browser wants the room, or nobody has come for a while.
    #[default]
    MayGo,
    /// Until the user removes them.
    Stays,
    /// Only as long as the page is open.
    Nothing,
}

pub fn storage() -> Storage {
    #[cfg(target_family = "wasm")]
    return web::storage();
    #[cfg(not(target_family = "wasm"))]
    return Storage::Stays;
}

/// Tells programs apart that run at the same time.
pub fn process_id() -> u32 {
    // Only one page at a time can have the disk.
    if WEB { 1 } else { std::process::id() }
}

/// Where an address sends whoever opens it, without going there. Takes up to ten
/// seconds, so not for the thread that draws. Every Mac has `curl`.
#[cfg(not(target_family = "wasm"))]
pub fn leads_to(url: &str) -> Option<String> {
    let program = if cfg!(target_os = "macos") { "/usr/bin/curl" } else { "curl" };
    // `-q` first: without the user's own settings for it.
    let args = ["-q", "-sS", "--proto", "=https", "--max-time", "10", "-o", if cfg!(windows) { "NUL" } else { "/dev/null" }];
    let out = std::process::Command::new(program).args(args).args(["-w", "%{redirect_url}", url]).output().ok()?;
    let to = String::from_utf8(out.stdout).ok()?;
    (out.status.success() && !to.trim().is_empty()).then(|| to.trim().into())
}
#[cfg(target_family = "wasm")]
pub fn leads_to(_url: &str) -> Option<String> {
    None
}

/// Show a page in the user's browser. False if there is nothing to do that.
pub fn visit(url: &str) -> bool {
    #[cfg(target_family = "wasm")]
    {
        web::visit(url);
        true
    }
    #[cfg(not(target_family = "wasm"))]
    {
        let program = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(windows) {
            "explorer"
        } else {
            "xdg-open"
        };
        let child = std::process::Command::new(program).arg(url).spawn();
        // Somebody has to see it end, or the system keeps it on its list.
        child.map(|mut c| work::spawn(move || _ = c.wait())).is_ok()
    }
}

/// A keyboard with ⌘ and ⌥.
pub fn has_command_key() -> bool {
    #[cfg(target_family = "wasm")]
    return web::has_command_key();
    #[cfg(not(target_family = "wasm"))]
    return cfg!(target_os = "macos");
}
