//! Files: `std::fs`, or a disk in memory where there is none.

use std::path::Path;

#[cfg(any(test, target_family = "wasm"))]
#[path = "disk.rs"]
pub mod disk;

#[cfg(target_family = "wasm")]
pub use disk::*;
#[cfg(not(target_family = "wasm"))]
pub use std::fs::*;

/// Like `Path::exists`, which knows only the real disk.
pub fn is_there(p: &Path) -> bool {
    metadata(p).is_ok()
}

/// Like `Path::is_dir`.
pub fn is_folder(p: &Path) -> bool {
    metadata(p).is_ok_and(|m| m.is_dir())
}

/// This file or everything in this folder is about to be read. In a browser
/// the contents of big files are only fetched then, and all [`crate::work`]
/// waits for them.
pub fn want(p: &Path) {
    #[cfg(target_family = "wasm")]
    disk::fetch(p);
    #[cfg(not(target_family = "wasm"))]
    let _ = p;
}

/// Are files on their way?
#[cfg(any(test, target_family = "wasm"))]
pub(crate) fn is_fetching() -> bool {
    #[cfg(target_family = "wasm")]
    return disk::is_waiting();
    #[cfg(not(target_family = "wasm"))]
    return false;
}
