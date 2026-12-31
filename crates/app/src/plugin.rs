//! innards as an instrument in other music programs: this program brings the
//! plugin along, and puts it where those programs look for one. In the app for
//! Macs it is a folder beside the program, on Windows it hangs at the end of
//! `innards.exe` as a zip file. See docs/PLUGIN.md.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use innards_host::fs;
use innards_song::zip::Reader;
use innards_ui::Waker;

use crate::desk::Desk;

/// One of the instruments in it, as other programs call it.
pub const ONE: &str = "innards prism";
/// The folder that is the plugin.
pub const FOLDER: &str = "innards.vst3";
/// A file in it that says which version it is.
pub const SAID: &str = "Contents/Resources/version.txt";

/// Where the plugin that came with this program is.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Folder(PathBuf),
    /// At the end of a program.
    Behind(PathBuf),
}

type Files = Vec<(String, Vec<u8>)>;

impl Source {
    /// None in a program that was built without it.
    pub fn of_this_program() -> Option<Source> {
        Self::with(&std::env::current_exe().ok()?.canonicalize().ok()?)
    }

    fn with(program: &Path) -> Option<Source> {
        let beside = program.parent()?.parent()?.join("PlugIns").join(FOLDER);
        let all = [Source::Folder(beside), Source::Behind(program.into())];
        all.into_iter().find(|s| s.version().is_some())
    }

    pub fn version(&self) -> Option<String> {
        match self {
            Source::Folder(f) => version_of(f),
            Source::Behind(p) => {
                let mut zip = Reader::new(fs::File::open(p).ok()?).ok()?;
                let i = zip.find(&format!("{FOLDER}/{SAID}"))?;
                Some(String::from_utf8(zip.get(i).ok()?).ok()?.trim().into())
            }
        }
    }

    /// All of it, named as in the folder.
    fn files(&self) -> Result<Files, String> {
        match self {
            Source::Folder(f) => {
                let mut all = Vec::new();
                collect(f, "", &mut all).map_err(plain)?;
                Ok(all)
            }
            Source::Behind(p) => {
                let mut zip = Reader::new(fs::File::open(p).map_err(plain)?)?;
                let names: Vec<_> = zip.names().iter().enumerate().filter_map(|(i, n)| Some((i, n.strip_prefix(FOLDER)?.strip_prefix('/')?.to_string()))).collect();
                names.into_iter().map(|(i, n)| Ok((n, zip.get(i)?))).collect()
            }
        }
    }
}

fn collect(folder: &Path, name: &str, all: &mut Files) -> std::io::Result<()> {
    for f in fs::read_dir(folder)? {
        let f = f?;
        let inner = format!("{name}{}", f.file_name().to_string_lossy());
        if fs::is_folder(&f.path()) {
            collect(&f.path(), &format!("{inner}/"), all)?;
        } else {
            all.push((inner, fs::read(f.path())?));
        }
    }
    Ok(())
}

fn plain(e: std::io::Error) -> String {
    innards_dsp::words::plain(&e)
}

fn version_of(plugin: &Path) -> Option<String> {
    Some(fs::read_to_string(plugin.join(SAID)).ok()?.trim().into())
}

/// Where programs look for plugins. On a Mac everybody has such a folder; on
/// Windows only the one for everybody is looked into by all programs.
pub fn place() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        return Some(innards_host::home().join("Library/Audio/Plug-Ins/VST3"));
    }
    Some(innards_host::common_files()?.join("VST3"))
}

/// What is in that place.
#[derive(Clone, Debug, PartialEq)]
pub enum There {
    Nothing,
    /// The one that came with this program.
    Ours,
    /// Another version. Empty if it doesn't say which.
    Other(String),
}

fn there(place: &Path, ours: Option<&str>) -> There {
    let plugin = place.join(FOLDER);
    // A link to nowhere is something, too.
    if fs::symlink_metadata(&plugin).is_err() {
        return There::Nothing;
    }
    match version_of(&plugin) {
        Some(v) if Some(&v[..]) == ours => There::Ours,
        v => There::Other(v.unwrap_or_default()),
    }
}

/// In place of whatever is there. The new one is complete before the old one
/// goes, and if anything fails the old one stays.
fn put(files: &Files, place: &Path) -> std::io::Result<()> {
    let [new, now, old] = ["innards.new", FOLDER, "innards.old"].map(|n| place.join(n));
    clear(&new)?;
    clear(&old)?;
    let done = write(files, &new).and_then(|_| {
        let was = fs::symlink_metadata(&now).is_ok();
        if was {
            fs::rename(&now, &old)?;
        }
        fs::rename(&new, &now).inspect_err(|_| {
            if was {
                _ = fs::rename(&old, &now);
            }
        })
    });
    if done.is_err() {
        _ = clear(&new);
        return done;
    }
    // Windows keeps what a program has open; the next time will do.
    _ = clear(&old);
    Ok(())
}

fn write(files: &Files, folder: &Path) -> std::io::Result<()> {
    for (name, data) in files {
        let to = folder.join(name);
        fs::create_dir_all(to.parent().unwrap_or(folder))?;
        fs::write(&to, data)?;
        #[cfg(unix)]
        if name.starts_with("Contents/MacOS/") {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&to, fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(())
}

/// Remove a folder, a file or a link, but not what a link leads to.
fn clear(path: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(_) => Ok(()),
        Ok(m) if m.is_dir() => fs::remove_dir_all(path),
        // Windows has two kinds of links.
        Ok(_) => fs::remove_file(path).or_else(|e| fs::remove_dir(path).map_err(|_| e)),
    }
}

/// First out of the way in one step, so that never only half of it is there.
fn remove(place: &Path) -> std::io::Result<()> {
    let [now, old] = [FOLDER, "innards.old"].map(|n| place.join(n));
    clear(&old)?;
    if fs::symlink_metadata(&now).is_ok() {
        fs::rename(&now, &old)?;
        _ = clear(&old);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Job {
    Install,
    Remove,
}

impl Job {
    fn word(self) -> &'static str {
        match self {
            Job::Install => "install",
            Job::Remove => "remove",
        }
    }

    fn done(self, place: &Path, source: &Source) -> bool {
        there(place, source.version().as_deref()) == if self == Job::Install { There::Ours } else { There::Nothing }
    }

    /// With the rights that this program has.
    fn work(self, place: &Path, source: &Source) -> Result<(), String> {
        let done = match self {
            Job::Install => put(&source.files()?, place),
            Job::Remove => remove(place),
        };
        done.map_err(plain)
    }

    /// The same, but ask for an administrator where that helps.
    fn work_or_ask(self, place: &Path, source: &Source) -> Result<(), String> {
        let Err(e) = self.work(place, source) else { return Ok(()) };
        if !cfg!(windows) {
            return Err(e);
        }
        match innards_host::as_administrator(&format!("plugin {}", self.word())) {
            Err(e) if e.raw_os_error() == Some(CANCELLED) => Err("Windows needs your permission for that folder".into()),
            Err(e) => Err(plain(e)),
            // It ended, well or not: what counts is what is there now.
            Ok(()) if self.done(place, source) => Ok(()),
            Ok(()) => Err("a music program may have it open. Close that and try again".into()),
        }
    }
}

/// What Windows says if somebody clicks on No.
const CANCELLED: i32 = 1223;

/// `innards plugin install`, for people and for the copy of the program that
/// Windows gives more rights. It takes no other words: whoever starts it can't
/// say what is written or where.
pub fn command(word: &str) -> anyhow::Result<()> {
    use anyhow::{Context, anyhow, bail};
    let job = match word {
        "install" => Job::Install,
        "remove" => Job::Remove,
        _ => bail!("usage: innards plugin install, or innards plugin remove"),
    };
    let source = Source::of_this_program().context("this innards was built without the plugin")?;
    let place = place().context("nobody knows where plugins belong on this system")?;
    job.work(&place, &source).map_err(|e| anyhow!("{}: {e}", place.join(FOLDER).display()))?;
    println!("{} {}", if job == Job::Install { "Installed" } else { "Removed" }, place.join(FOLDER).display());
    Ok(())
}

/// What the settings know about it.
#[derive(Default)]
pub struct Plugin {
    /// The version that came with this program; none if none did.
    ours: Option<(Source, String)>,
    there: Option<There>,
    working: Option<(Job, Receiver<Result<(), String>>)>,
}

impl Plugin {
    /// Look for both of them.
    pub fn look(&mut self) {
        let source = Source::of_this_program();
        self.ours = source.and_then(|s| s.version().map(|v| (s, v)));
        self.there = place().map(|p| there(&p, self.ours.as_ref().map(|o| &o.1[..])));
    }

    #[cfg(test)]
    pub fn pretend(ours: &str, there: There) -> Self {
        Self { ours: Some((Source::Folder("/nowhere".into()), ours.into())), there: Some(there), working: None }
    }

    /// Is there anything to say about it?
    pub fn is_here(&self) -> bool {
        self.ours.is_some() && self.there.is_some()
    }

    pub fn is_working(&self) -> bool {
        self.working.is_some()
    }

    pub fn there(&self) -> &There {
        self.there.as_ref().unwrap_or(&There::Nothing)
    }

    /// The one in the other programs comes from an earlier innards.
    pub fn is_old(&self) -> bool {
        let Some((_, ours)) = &self.ours else { return false };
        let number = |v: &str| crate::updates::number(v.split(' ').next().unwrap_or_default());
        matches!(self.there(), There::Other(v) if number(v) < number(ours))
    }

    pub fn text(&self) -> String {
        match (&self.working, self.there()) {
            (Some((Job::Install, _)), _) => "Installing…".into(),
            (Some((Job::Remove, _)), _) => "Removing…".into(),
            (_, There::Nothing) => "Not installed".into(),
            (_, There::Ours) => "Installed".into(),
            (_, There::Other(v)) if v.is_empty() => "Another version is installed".into(),
            // The number is enough for people.
            (_, There::Other(v)) => match v.split(' ').next().unwrap_or_default() {
                n if self.ours.as_ref().is_some_and(|o| o.1.split(' ').next() == Some(n)) => format!("Another build of {n} is installed"),
                n => format!("{n} is installed"),
            },
        }
    }
}

impl Desk {
    pub fn work_on_plugin(&mut self, job: Job, waker: Waker) {
        let (Some((source, _)), Some(place), None, false) = (self.plugin.ours.clone(), place(), &self.plugin.working, self.is_offline()) else { return };
        let (tx, rx) = channel();
        self.plugin.working = Some((job, rx));
        innards_host::work::spawn(move || {
            // Nobody waits any more when the program was closed.
            _ = tx.send(job.work_or_ask(&place, &source));
            waker.wake();
        });
    }

    /// Say how it went, once it is over.
    pub fn follow_plugin(&mut self) {
        let Some((job, rx)) = &self.plugin.working else { return };
        let (job, done) = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Ok(done) => (*job, done),
            Err(TryRecvError::Disconnected) => (*job, Err("something went wrong".into())),
        };
        self.plugin.working = None;
        self.plugin.look();
        match (job, done) {
            (Job::Install, Ok(())) => self.notice(format!("Have your music program look for new plugins, then pick an instrument, such as “{ONE}”")),
            (Job::Remove, Ok(())) => self.notice("The plugin is gone. Songs that use it keep what they know about it"),
            (_, Err(e)) => self.complain(format!("The plugin is as it was: {e}")),
        }
    }

    /// At the start: a plugin from an older innards is easily forgotten.
    pub fn mind_plugin(&mut self) {
        self.plugin.look();
        if self.plugin.is_old() {
            self.notice("The plugin in your music programs is older than this innards. The settings can update it");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let f = std::env::temp_dir().join(format!("innards-plugin-{name}-{}", innards_host::process_id()));
            _ = fs::remove_dir_all(&f);
            fs::create_dir_all(&f).unwrap();
            Self(f)
        }
        fn names(&self) -> Vec<String> {
            let mut all: Vec<_> = fs::read_dir(&self.0).unwrap().map(|f| f.unwrap().file_name().to_string_lossy().to_string()).collect();
            all.sort();
            all
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            _ = fs::remove_dir_all(&self.0);
        }
    }

    fn plugin(version: &str) -> Files {
        vec![("Contents/MacOS/innards".into(), vec![7; 100_000]), (SAID.into(), format!("{version}\n").into())]
    }

    #[test]
    fn it_goes_in_is_replaced_and_goes_out() {
        let f = Folder::new("out and in");
        let place = f.0.join("VST3");
        assert_eq!(there(&place, Some("1.0.0 a")), There::Nothing);
        put(&plugin("1.0.0 a"), &place).unwrap();
        assert_eq!(there(&place, Some("1.0.0 a")), There::Ours);
        assert_eq!(there(&place, Some("1.0.1 b")), There::Other("1.0.0 a".into()));
        // What the old one had and the new one hasn't is gone.
        fs::write(place.join(FOLDER).join("Contents/more"), "x").unwrap();
        put(&plugin("1.0.1 b"), &place).unwrap();
        assert_eq!(there(&place, Some("1.0.1 b")), There::Ours);
        assert!(!fs::is_there(&place.join(FOLDER).join("Contents/more")));
        assert_eq!(Folder(place.clone()).names(), [FOLDER]);
        // The line before took the folder away with it.
        put(&plugin("1.0.1 b"), &place).unwrap();
        fs::write(place.join("somebody else.vst3"), "x").unwrap();
        remove(&place).unwrap();
        remove(&place).unwrap();
        assert_eq!(there(&place, None), There::Nothing);
        assert!(fs::is_there(&place.join("somebody else.vst3")));
    }

    #[test]
    fn the_old_one_stays_if_the_new_one_fails() {
        let f = Folder::new("fails");
        put(&plugin("1.0.0 a"), &f.0).unwrap();
        fs::forbid(&f.0, true);
        let done = (put(&plugin("1.0.1 b"), &f.0), remove(&f.0));
        fs::forbid(&f.0, false);
        assert!(done.0.is_err());
        assert_eq!(there(&f.0, Some("1.0.0 a")), There::Ours);
        assert_eq!(f.names(), [FOLDER]);
    }

    #[test]
    fn it_is_found_in_the_app_and_behind_the_program() {
        let f = Folder::new("found");
        let program = f.0.join("innards.app/Contents/MacOS/innards");
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::write(&program, vec![1; 5000]).unwrap();
        assert_eq!(Source::with(&program), None);

        // As `cargo web windows` does it.
        let mut to = fs::read(&program).unwrap();
        let at = to.len() as u64;
        let mut zip = innards_song::zip::Writer::behind(&mut to, at);
        for (name, data) in plugin("1.2.3 c") {
            zip.put_packed(&format!("{FOLDER}/{name}"), &data).unwrap();
        }
        zip.finish().unwrap();
        assert!(to.len() < 10_000, "it is packed");
        fs::write(&program, to).unwrap();
        let behind = Source::with(&program).unwrap();
        assert_eq!(behind, Source::Behind(program.clone()));
        assert_eq!(behind.version().as_deref(), Some("1.2.3 c"));
        assert_eq!(behind.files().unwrap(), plugin("1.2.3 c"));

        put(&plugin("1.2.4 d"), &f.0.join("innards.app/Contents/PlugIns")).unwrap();
        let beside = Source::with(&program).unwrap();
        assert_eq!(beside.version().as_deref(), Some("1.2.4 d"));
        let (mut a, mut b) = (beside.files().unwrap(), plugin("1.2.4 d"));
        a.sort();
        b.sort();
        assert_eq!(a, b);
        // From there to where the programs look.
        let place = f.0.join("VST3");
        assert!(Job::Install.work(&place, &beside).is_ok() && Job::Install.done(&place, &beside));
        assert!(Job::Remove.work(&place, &beside).is_ok() && Job::Remove.done(&place, &beside));
    }

    #[test]
    fn it_says_what_is_there() {
        let say = |there| Plugin::pretend("0.9.6 abc", there);
        let other = |v: &str| say(There::Other(v.into()));
        assert_eq!(say(There::Nothing).text(), "Not installed");
        assert_eq!(say(There::Ours).text(), "Installed");
        assert_eq!(other("0.9.5 fff").text(), "0.9.5 is installed");
        assert_eq!(other("0.9.6 fff").text(), "Another build of 0.9.6 is installed");
        assert_eq!(other("").text(), "Another version is installed");
        assert!(other("0.9.5 fff").is_old() && other("").is_old());
        assert!(!other("0.9.6 fff").is_old() && !other("0.10.0 fff").is_old() && !say(There::Ours).is_old() && !say(There::Nothing).is_old());
        assert!(!Plugin::default().is_here());
    }
}
