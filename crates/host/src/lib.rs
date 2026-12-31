//! What the program runs on: files, clocks, and work beside the interface.
//!
//! On a computer all of this is the standard library and nothing else. A
//! browser has no files, no clock that std knows and only one thread; there
//! the same names stand for a disk in memory that the page keeps in the
//! browser's storage ([`fs`]), the page's clock ([`time`]) and a queue that
//! is worked off between frames ([`work`]). Everybody else can go on as if
//! nothing had changed.

#[cfg(windows)]
pub mod endings;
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
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default()
}

/// Where innards keeps what the user has no need to look at.
pub fn own_folder() -> PathBuf {
    if WEB {
        return home().join("library");
    }
    if cfg!(windows) {
        let data = std::env::var_os("APPDATA").map(PathBuf::from);
        return data.unwrap_or_else(|| home().join("AppData/Roaming")).join("innards");
    }
    home().join("Library/Application Support/innards")
}

/// Where programs on Windows put what others use, too. Asked from Windows
/// itself: a variable could lead somewhere else.
pub fn common_files() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::System::Com::CoTaskMemFree;
        use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramFilesCommon, SHGetKnownFolderPath};
        let mut name = std::ptr::null_mut();
        // SAFETY: the name ends with a zero, is only read before it is given
        // back, and has to be given back even if there is none.
        return unsafe {
            let done = SHGetKnownFolderPath(&FOLDERID_ProgramFilesCommon, 0, std::ptr::null_mut(), &mut name);
            let path = (done == 0 && !name.is_null()).then(|| {
                let len = (0..).take_while(|i| *name.add(*i) != 0).count();
                PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(name, len)))
            });
            CoTaskMemFree(name.cast());
            path
        };
    }
    #[cfg(not(windows))]
    None
}

/// Start this program once more with the rights of an administrator, which
/// Windows asks the user for, and wait until it has ended.
pub fn as_administrator(_args: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::io::Error;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{INFINITE, WaitForSingleObject};
        use windows_sys::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
        let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
        let (how, program, args) = (wide("runas".as_ref()), wide(std::env::current_exe()?.as_os_str()), wide(_args.as_ref()));
        // SAFETY: only numbers and pointers, for which zero is allowed. The
        // names live until the call is over.
        return unsafe {
            let mut what: SHELLEXECUTEINFOW = std::mem::zeroed();
            what.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
            what.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
            (what.lpVerb, what.lpFile, what.lpParameters) = (how.as_ptr(), program.as_ptr(), args.as_ptr());
            what.nShow = SW_HIDE;
            if ShellExecuteExW(&mut what) == 0 {
                return Err(Error::last_os_error());
            }
            if !what.hProcess.is_null() {
                WaitForSingleObject(what.hProcess, INFINITE);
                CloseHandle(what.hProcess);
            }
            Ok(())
        };
    }
    #[cfg(not(windows))]
    Err(std::io::ErrorKind::Unsupported.into())
}

/// `name` as a file can be called here, without the dots that would hide it.
/// May be empty. Windows allows less than others.
pub fn file_name(name: &str) -> String {
    name_for(name, cfg!(windows))
}

fn name_for(name: &str, windows: bool) -> String {
    let taboo = if windows { "/:\\<>\"|?*" } else { "/:\\" };
    let name: String = name.chars().map(|c| if taboo.contains(c) || c.is_control() { '-' } else { c }).collect();
    let name = name.trim().trim_start_matches('.').trim_start();
    if !windows {
        return name.into();
    }
    let name = name.trim_end_matches(['.', ' ']);
    // These have been devices since the days of DOS, whatever their ending.
    let first = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let numbered = |s: &str| first.strip_prefix(s).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit());
    let device = matches!(&first[..], "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT");
    if device { format!("{name}-").replacen('.', "-", 1) } else { name.into() }
}

/// Other programs that only do a small job for us. On Windows each would open
/// a black window for a moment.
#[cfg(not(target_family = "wasm"))]
pub fn helper(program: &str) -> std::process::Command {
    #[allow(unused_mut)]
    let mut c = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// What the program is called that shows files and folders.
pub fn file_browser() -> &'static str {
    if cfg!(target_os = "macos") {
        "Finder"
    } else if cfg!(windows) {
        "Explorer"
    } else {
        "the file manager"
    }
}

/// Show a folder there, or the folder of a file with the file picked out. If
/// that fails there is nothing useful to say.
#[cfg(not(target_family = "wasm"))]
pub fn show_file(path: &std::path::Path) {
    let folder = path.is_dir();
    #[cfg(windows)]
    let c = {
        use std::os::windows::process::CommandExt;
        // It wants its own kind of quotes, and only backslashes.
        let at = path.to_string_lossy().replace('/', "\\");
        let mut c = helper("explorer");
        c.raw_arg(if folder { format!("\"{at}\"") } else { format!("/select,\"{at}\"") });
        c
    };
    #[cfg(not(windows))]
    let c = {
        let mut c = helper(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
        match (folder, cfg!(target_os = "macos")) {
            (true, _) => c.arg(path),
            (false, true) => c.arg("-R").arg(path),
            (false, false) => c.arg(path.parent().unwrap_or(path)),
        };
        c
    };
    let _ = start(c);
}
#[cfg(target_family = "wasm")]
pub fn show_file(_path: &std::path::Path) {}

#[cfg(not(target_family = "wasm"))]
fn start(mut c: std::process::Command) -> std::io::Result<()> {
    // Somebody has to see it end, or the system keeps it on its list.
    c.spawn().map(|mut c| work::spawn(move || _ = c.wait()))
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
/// seconds, so not for the thread that draws. Every Mac has `curl`, and so has
/// every Windows since 2018.
#[cfg(not(target_family = "wasm"))]
pub fn leads_to(url: &str) -> Option<String> {
    let program = if cfg!(target_os = "macos") { "/usr/bin/curl" } else { "curl" };
    // `-q` first: without the user's own settings for it.
    let args = ["-q", "-sS", "--proto", "=https", "--max-time", "10", "-o", if cfg!(windows) { "NUL" } else { "/dev/null" }];
    let out = helper(program).args(args).args(["-w", "%{redirect_url}", url]).output().ok()?;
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
        let mut c = if cfg!(windows) {
            // Explorer itself stumbles over what comes after a `?`.
            let mut c = helper("rundll32");
            c.arg("url.dll,FileProtocolHandler");
            c
        } else {
            helper(if cfg!(target_os = "macos") { "open" } else { "xdg-open" })
        };
        c.arg(url);
        start(c).is_ok()
    }
}

/// A Windows program on Wine, which is Linux underneath?
pub fn on_wine() -> bool {
    #[cfg(windows)]
    {
        use std::ffi::{CStr, c_char, c_void};
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetModuleHandleA(name: *const c_char) -> *mut c_void;
            fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
        }
        let (system, theirs): (&CStr, &CStr) = (c"ntdll.dll", c"wine_get_version");
        // SAFETY: names that end in zero, and a module that is always there.
        return unsafe { !GetProcAddress(GetModuleHandleA(system.as_ptr()), theirs.as_ptr()).is_null() };
    }
    #[cfg(not(windows))]
    false
}

/// A keyboard with ⌘ and ⌥.
pub fn has_command_key() -> bool {
    #[cfg(target_family = "wasm")]
    return web::has_command_key();
    #[cfg(not(target_family = "wasm"))]
    return cfg!(target_os = "macos");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_files_can_have() {
        for windows in [false, true] {
            assert_eq!(name_for(" Somewhere Magic · Afterglow III ", windows), "Somewhere Magic · Afterglow III");
            assert_eq!(name_for("AC/DC: live", windows), "AC-DC- live");
            assert_eq!(name_for("..hidden", windows), "hidden");
            assert_eq!(name_for(" .. ", windows), "");
        }
        assert_eq!(name_for("Why? \"Because\"...", false), "Why? \"Because\"...");
        assert_eq!(name_for("Why? \"Because\"...", true), "Why- -Because-");
        assert_eq!(name_for("Aux", true), "Aux-");
        assert_eq!(name_for("con.song", true), "con-song-");
        assert_eq!(name_for("Com4", true), "Com4-");
        assert_eq!(name_for("Conga", true), "Conga");
    }
}
