//! Files: `std::fs`, or a disk in memory where there is none.

use std::io;
use std::path::Path;

// Its paths are those of a browser, which Windows writes differently.
#[cfg(any(all(test, not(windows)), target_family = "wasm"))]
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

/// Wait until what was written to a file is on the disk, as far as whoever
/// keeps the file can tell: many network drives don't know what a Mac asks
/// for, and some don't know anything of the kind. Real trouble, such as a full
/// disk or a lost connection, is an error.
pub fn settle(path: &Path) -> io::Result<()> {
    #[cfg(not(windows))]
    let file = File::open(path)?;
    // Windows only does it for somebody who may write.
    #[cfg(windows)]
    let file = OpenOptions::new().write(true).open(path)?;
    settle_file(&file)
}

fn settle_file(file: &File) -> io::Result<()> {
    settle_by(|| file.sync_all(), || plainly(file))
}

fn settle_by(mut whole: impl FnMut() -> io::Result<()>, mut plain: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    match whole() {
        Err(e) if is_unknown(&e) => match plain() {
            Err(e) if is_unknown(&e) => Ok(()),
            done => done,
        },
        done => done,
    }
}

/// Does the error say that the drive doesn't know what was asked?
fn is_unknown(e: &io::Error) -> bool {
    // ENOTTY, EINVAL, ENOTSUP and EOPNOTSUPP; Linux has other numbers for
    // the last two. On Windows a function that is invalid or not supported.
    let known: &[i32] = if cfg!(windows) {
        &[1, 50]
    } else if cfg!(target_os = "linux") {
        &[25, 22, 95]
    } else {
        &[25, 22, 45, 102]
    };
    let number = e.raw_os_error();
    e.kind() == io::ErrorKind::Unsupported || number.is_some_and(|n| known.contains(&n))
}

/// On a Mac `sync_all` asks the disk itself to empty its cache. This only
/// asks the system.
#[cfg(unix)]
fn plainly(file: &File) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    unsafe extern "C" {
        fn fsync(fd: i32) -> i32;
    }
    // SAFETY: the file is open for as long as it is borrowed.
    if unsafe { fsync(file.as_raw_fd()) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}
#[cfg(not(unix))]
fn plainly(file: &File) -> io::Result<()> {
    file.sync_all()
}

/// For tests: a folder in which nothing can be written, or can be again.
#[cfg(not(target_family = "wasm"))]
#[doc(hidden)]
pub fn forbid(folder: &Path, on: bool) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        set_permissions(folder, Permissions::from_mode(if on { 0o555 } else { 0o755 })).unwrap();
    }
    #[cfg(windows)]
    {
        // New files and folders in it, for everybody.
        let how: &[&str] = if on { &["/deny", "*S-1-1-0:(WD,AD)"] } else { &["/remove:d", "*S-1-1-0"] };
        let done = crate::helper("icacls").arg(folder).args(how).output().unwrap();
        assert!(done.status.success(), "{done:?}");
    }
}

/// Are files on their way?
#[cfg(any(test, target_family = "wasm"))]
pub(crate) fn is_fetching() -> bool {
    #[cfg(target_family = "wasm")]
    return disk::is_waiting();
    #[cfg(not(target_family = "wasm"))]
    return false;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drives_that_cannot_wait_for_the_disk_can_be_written_to() {
        let no = |number: i32| move || Err(io::Error::from_raw_os_error(number));
        let unknown = if cfg!(windows) { 50 } else if cfg!(target_os = "linux") { 95 } else { 45 };
        assert!(settle_by(no(unknown), no(unknown)).is_ok());
        assert!(settle_by(no(unknown), || Ok(())).is_ok());
        // A full disk, a broken one.
        for real in [28, 5] {
            assert!(settle_by(no(real), || Ok(())).is_err());
            assert!(settle_by(no(unknown), no(real)).is_err());
        }
        let path = std::env::temp_dir().join(format!("innards-settle-{}", std::process::id()));
        std::fs::write(&path, "x").unwrap();
        assert!(settle(&path).is_ok());
        #[cfg(unix)]
        assert!(plainly(&std::fs::File::open(&path).unwrap()).is_ok());
        std::fs::remove_file(&path).unwrap();
    }
}
