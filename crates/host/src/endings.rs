//! Which program Windows opens a file with. Kept for one user, so nobody needs
//! to be an administrator. A Mac reads it from the app, see `cargo mac`.

use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};

/// Where Windows keeps it.
const CLASSES: &str = r"Software\Classes";

/// A kind of file: its ending, a name for Windows, and one for people.
pub type Kind = (&'static str, &'static str, &'static str);

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}

fn done(code: u32) -> io::Result<()> {
    if code == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(code as i32)) }
}

/// What a key says, not one of its named values.
fn get(key: &str) -> Option<OsString> {
    let key = wide(key.as_ref());
    // Twice as long as any path that Explorer can open.
    let mut text = vec![0u16; 2048];
    let mut bytes = 2 * text.len() as u32;
    // SAFETY: the key ends with a zero, and there is room for as much as said.
    let code = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), null(), RRF_RT_REG_SZ, null_mut(), text.as_mut_ptr().cast::<c_void>(), &mut bytes) };
    text.truncate((bytes as usize / 2).saturating_sub(1));
    (code == 0).then(|| OsString::from_wide(&text))
}

fn set(key: &str, text: &OsStr) -> io::Result<()> {
    let (key, text) = (wide(key.as_ref()), wide(text));
    // SAFETY: both end with a zero, and the length is that of the text.
    done(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), null(), REG_SZ, text.as_ptr().cast(), 2 * text.len() as u32) })
}

fn missing_is_fine(code: u32) -> io::Result<()> {
    if code == ERROR_FILE_NOT_FOUND { Ok(()) } else { done(code) }
}

/// The program, and what it is given: one file, whatever is in its name.
fn command(program: &Path) -> OsString {
    let mut c = OsString::from("\"");
    c.push(program);
    c.push("\" \"%1\"");
    c
}

/// Do all of these open in `program`?
pub fn are_ours(kinds: &[Kind], program: &Path) -> bool {
    are_in(CLASSES, kinds, program)
}

fn are_in(root: &str, kinds: &[Kind], program: &Path) -> bool {
    kinds.iter().all(|(ending, name, _)| {
        get(&format!(r"{root}\.{ending}")).is_some_and(|n| n == *name)
            && get(&format!(r"{root}\{name}\shell\open\command")).is_some_and(|c| c == command(program))
    })
}

/// From now on they do.
pub fn take(kinds: &[Kind], program: &Path) -> io::Result<()> {
    take_in(CLASSES, kinds, program)?;
    tell();
    Ok(())
}

fn take_in(root: &str, kinds: &[Kind], program: &Path) -> io::Result<()> {
    let mut icon = OsString::from("\"");
    icon.push(program);
    icon.push("\",0");
    for (ending, name, what) in kinds {
        set(&format!(r"{root}\{name}"), what.as_ref())?;
        set(&format!(r"{root}\{name}\DefaultIcon"), &icon)?;
        set(&format!(r"{root}\{name}\shell\open\command"), &command(program))?;
        // At last: before that nothing leads there.
        set(&format!(r"{root}\.{ending}"), name.as_ref())?;
    }
    Ok(())
}

/// And no longer. What somebody else has made of an ending stays.
pub fn leave(kinds: &[Kind]) -> io::Result<()> {
    leave_in(CLASSES, kinds)?;
    tell();
    Ok(())
}

fn leave_in(root: &str, kinds: &[Kind]) -> io::Result<()> {
    for (ending, name, _) in kinds {
        let at = format!(r"{root}\.{ending}");
        if get(&at).is_some_and(|n| n == *name) {
            let at = wide(at.as_ref());
            // SAFETY: a key that ends with a zero.
            missing_is_fine(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, at.as_ptr(), null()) })?;
        }
        let at = wide(format!(r"{root}\{name}").as_ref());
        // SAFETY: the same. The name is never empty, so only that kind goes.
        missing_is_fine(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, at.as_ptr()) })?;
    }
    Ok(())
}

/// Explorer draws the icons again.
fn tell() {
    // SAFETY: this message has nothing with it.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [Kind; 2] = [("innards", "innards.song", "innards song"), ("organ", "innards.organ", "innards instrument")];

    /// In a corner of its own, where Windows doesn't look.
    #[test]
    fn endings_are_taken_and_left() {
        let root = format!(r"Software\innards test {}", std::process::id());
        let (here, moved) = (Path::new(r"C:\My Müsic\innards.exe"), Path::new(r"D:\innards.exe"));
        assert!(!are_in(&root, &KINDS, here));
        leave_in(&root, &KINDS).unwrap();
        take_in(&root, &KINDS, here).unwrap();
        assert!(are_in(&root, &KINDS, here) && !are_in(&root, &KINDS, moved));
        assert_eq!(get(&format!(r"{root}\innards.song\shell\open\command")).unwrap(), r#""C:\My Müsic\innards.exe" "%1""#);
        assert_eq!(get(&format!(r"{root}\innards.organ")).unwrap(), "innards instrument");
        take_in(&root, &KINDS, moved).unwrap();
        assert!(are_in(&root, &KINDS, moved) && !are_in(&root, &KINDS, here));
        // Another program wants one of them.
        set(&format!(r"{root}\.organ"), "church".as_ref()).unwrap();
        assert!(!are_in(&root, &KINDS, moved));
        leave_in(&root, &KINDS).unwrap();
        assert!(get(&format!(r"{root}\.innards")).is_none() && get(&format!(r"{root}\innards.song")).is_none());
        assert_eq!(get(&format!(r"{root}\.organ")).unwrap(), "church");
        let all = wide(root.as_ref());
        // SAFETY: a key that ends with a zero, made by this test.
        done(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, all.as_ptr()) }).unwrap();
    }
}
