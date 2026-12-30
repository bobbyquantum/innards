//! What went wrong, for a program that was started without a terminal: from
//! the Finder it says nothing to anybody, and would be gone without a word.

use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{env, fs};

use anyhow::{Result, anyhow};

/// Then the file begins anew.
const LARGE: u64 = 1 << 20;
/// A mistake that happens again and again needn't fill the disk.
const MOST: usize = 50;

/// Where it is written down. On a Mac the program "Console" shows it, too.
pub fn file() -> PathBuf {
    if cfg!(target_os = "macos") {
        return innards_host::home().join("Library/Logs/innards.log");
    }
    crate::library::Library::user().root().join("innards.log")
}

/// Run the studio. Whatever goes wrong in it is written down, and what ends
/// it is also said in a window if there is no terminal to say it in.
pub fn watched(studio: impl FnOnce() -> Result<()>) -> Result<()> {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        write_down(&file(), &format!("{p}\n{}", std::backtrace::Backtrace::force_capture()));
        before(p);
    }));
    let e = match catch_unwind(AssertUnwindSafe(studio)) {
        Ok(Ok(())) => return Ok(()),
        Ok(Err(e)) => {
            write_down(&file(), &format!("ended: {e:#}"));
            e
        }
        // The hook has written it down.
        Err(_) => anyhow!("Something in innards broke. Unsaved work was copied not long ago; it will be offered when you start again"),
    };
    if in_bundle(&env::current_exe().unwrap_or_default()) {
        let at = file();
        let at = match at.strip_prefix(innards_host::home()) {
            Ok(rest) => format!("{} in your home folder", rest.display()),
            Err(_) => at.display().to_string(),
        };
        let more = format!("{e:#}.\n\nMore about it is in {at}. Please report it: {}/issues", crate::links::HOME_IS);
        rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("innards had to stop").set_description(more).show();
    }
    Err(e)
}

/// Started as an app rather than as a command?
fn in_bundle(program: &Path) -> bool {
    use std::io::IsTerminal;
    // On Windows there is no telling, but only commands have a terminal.
    let app = cfg!(windows) || program.parent().is_some_and(|p| p.ends_with("Contents/MacOS"));
    app && !std::io::stderr().is_terminal()
}

fn write_down(file: &Path, what: &str) {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    if COUNT.fetch_add(1, Ordering::Relaxed) >= MOST {
        return;
    }
    let anew = fs::metadata(file).is_ok_and(|m| m.len() > LARGE);
    let _ = file.parent().map(fs::create_dir_all);
    let mut open = fs::OpenOptions::new();
    let open = if anew { open.write(true).truncate(true) } else { open.append(true).create(true) };
    // If that fails, too, there is nobody left to tell.
    if let Ok(mut f) = open.open(file) {
        let when = date(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default());
        let _ = writeln!(f, "{when}  innards {}, {} {}\n{what}\n", crate::news::version(), env::consts::OS, env::consts::ARCH);
    }
}

/// `2026-12-24 17:03:59 UTC`
fn date(since_1970: Duration) -> String {
    let s = since_1970.as_secs();
    // Years begin in March here, so that the odd day comes last. After
    // Howard Hinnant, "chrono-compatible low-level date algorithms".
    let days = s / 86_400 + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let d = day - (153 * month + 2) / 5 + 1;
    let m = if month < 10 { month + 3 } else { month - 9 };
    let y = era * 400 + year + (m <= 2) as u64;
    format!("{y}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC", s / 3600 % 24, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_right() {
        for (s, text) in [
            (0, "1970-01-01 00:00:00 UTC"),
            (951_782_400, "2000-02-29 00:00:00 UTC"),
            (1_798_131_839, "2026-12-24 17:03:59 UTC"),
            (4_107_542_400, "2100-03-01 00:00:00 UTC"),
        ] {
            assert_eq!(date(Duration::from_secs(s)), text);
        }
    }

    #[test]
    fn mishaps_are_written_down_but_not_without_end() {
        let dir = env::temp_dir().join(format!("innards-mishap-{}", std::process::id()));
        let file = dir.join("Logs/innards.log");
        write_down(&file, "one");
        write_down(&file, "two");
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("\none\n") && text.contains("\ntwo\n") && text.contains(crate::news::VERSION), "{text}");
        fs::write(&file, vec![b'x'; LARGE as usize + 1]).unwrap();
        write_down(&file, "three");
        assert!(fs::metadata(&file).unwrap().len() < 200);
        (0..2 * MOST).for_each(|_| write_down(&file, "again"));
        assert!(fs::read_to_string(&file).unwrap().matches("again").count() < MOST);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[cfg(not(windows))]
    fn only_an_app_shows_a_window() {
        assert!(!in_bundle(Path::new("/usr/local/bin/innards")));
    }
}
