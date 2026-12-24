//! Which version this is, and what is new in it: read from `CHANGES.md`,
//! which people can also read outside of the program.

use crate::library::Library;

const CHANGES: &str = include_str!("../../../CHANGES.md");

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The commit this was built from, if `cargo mac` or `cargo web` built it.
/// They say so themselves: other builds shouldn't start over with every commit.
const BUILD: Option<&str> = option_env!("INNARDS_BUILD");

/// The version whose news were shown last.
const SEEN: &str = "version.txt";
/// Things that only somebody who was here before has in the library. Versions
/// before 0.9 didn't write down which one they were.
const TRACES: [&str; 6] = ["recent.txt", "first-steps.txt", "demos-read.txt", "count-in.txt", "sound.txt", "favourites.txt"];

/// The version for people: `0.9.0, build 1a2b3c4`.
pub fn version() -> String {
    match BUILD.filter(|b| !b.is_empty()) {
        Some(b) => format!("{VERSION}, build {b}"),
        None => VERSION.into(),
    }
}

/// What a version brought.
#[derive(Clone, Debug, PartialEq)]
pub struct Changes {
    pub version: String,
    pub date: String,
    /// In a few words, and in one or two sentences.
    pub points: Vec<(String, String)>,
}

/// All versions, newest first.
pub fn all() -> Vec<Changes> {
    read(CHANGES)
}

fn read(text: &str) -> Vec<Changes> {
    let mut all: Vec<Changes> = Vec::new();
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(v) = l.strip_prefix("## ") {
            all.push(Changes { version: v.into(), date: String::new(), points: Vec::new() });
            continue;
        }
        let Some(c) = all.last_mut() else { continue };
        let l = l.replace('`', "");
        if let Some(point) = l.strip_prefix("- ") {
            let (short, long) = point.strip_prefix("**").and_then(|p| p.split_once("**")).unwrap_or(("", point));
            c.points.push((short.trim_end_matches('.').into(), long.trim().into()));
        } else if let Some(p) = c.points.last_mut() {
            // A long one goes on in the next line of the file.
            p.1 = format!("{} {l}", p.1).trim().into();
        } else {
            c.date = l;
        }
    }
    all
}

/// Whether there is something to tell this person.
#[derive(Debug, Default)]
pub struct News {
    /// They have been here before, but not since these came.
    fresh: bool,
    /// All of it is being shown.
    pub open: bool,
}

impl News {
    /// Somebody who starts for the first time has no use for it: everything
    /// is new to them.
    pub fn look(library: &Library) -> Self {
        let seen = library.read(SEEN);
        let before = !seen.is_empty() || TRACES.iter().any(|t| !library.read(t).is_empty());
        if !before {
            library.write(SEEN, VERSION);
        }
        Self { fresh: before && seen.trim() != VERSION, open: false }
    }

    /// The start page should mention it.
    pub fn is_fresh(&self) -> bool {
        self.fresh
    }

    /// It is on the screen now, so the next start needn't mention it.
    pub fn shown(library: &Library) {
        if library.read(SEEN) != VERSION {
            library.write(SEEN, VERSION);
        }
    }

    pub fn put_away(&mut self) {
        self.fresh = false;
    }

    pub fn read(&mut self) {
        *self = Self { fresh: false, open: true };
    }

    /// As after an update (pictures, tests).
    pub fn again(&mut self) {
        self.fresh = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_version_has_its_news() {
        let all = all();
        let c = &all[0];
        assert_eq!(c.version, VERSION, "CHANGES.md begins with the version in Cargo.toml");
        assert!(c.date.ends_with(|c: char| c.is_ascii_digit()) && !c.points.is_empty(), "{c:?}");
        for c in &all {
            for (short, long) in &c.points {
                assert!(!short.is_empty() && !long.is_empty() && !long.contains("**"), "{short}: {long}");
            }
        }
        assert!(version().starts_with(VERSION));
    }

    #[test]
    fn the_file_is_read_as_it_is_written() {
        let all = read("# x\n\nwords\n\n## 2.0\n\n1 May\n\n- **A `b`.** One\n  two.\n- Plain.\n\n## 1.0\n2 April\n- **C.** D.\n");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].points, [("A b".into(), "One two.".into()), (String::new(), "Plain.".into())]);
        assert_eq!((all[0].date.as_str(), all[1].date.as_str()), ("1 May", "2 April"));
    }

    #[test]
    fn news_are_for_those_who_were_here_before_and_only_once() {
        let dir = std::env::temp_dir().join(format!("innards-news-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lib = Library::at(&dir);
        assert!(!News::look(&lib).is_fresh() && !News::look(&lib).is_fresh(), "the first start, and the second");
        lib.write(SEEN, "0.8.0");
        assert!(News::look(&lib).is_fresh(), "an update");
        assert!(News::look(&lib).is_fresh(), "nobody has seen them yet");
        News::shown(&lib);
        assert!(!News::look(&lib).is_fresh());
        std::fs::remove_file(dir.join(SEEN)).unwrap();
        lib.write("recent.txt", "/a song");
        assert!(News::look(&lib).is_fresh(), "from a version that kept no record");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
