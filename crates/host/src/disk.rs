//! A disk in memory with the part of `std::fs` that innards uses.
//!
//! The page fills it when it starts and writes what has changed to the
//! browser's storage ([`changes`]), so for everybody else it is an ordinary
//! disk. Big files are only known by their size until somebody wants them
//! ([`fetch`]), and their contents are let go again once they are stored.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub use std::fs::TryLockError;

use crate::time::{Duration, SystemTime, UNIX_EPOCH};

/// Files up to this size always stay in memory, and so does everything that
/// isn't sound.
pub const SMALL: u64 = 1 << 18;

fn may_leave(p: &Path, len: u64) -> bool {
    len > SMALL && p.extension().is_some_and(|e| e == "wav" || e == "sound")
}

/// What is below these is never stored: files on their way in or out.
pub const PASSING: [&str; 2] = ["/in", "/out"];

/// A file, whatever it is called at the moment.
struct Node {
    data: Data,
    modified: SystemTime,
    locked: bool,
}

enum Data {
    Here(Vec<u8>),
    /// In storage only, with its size.
    Away(u64),
}

/// Open files go along with work that would have a thread of its own on a
/// computer.
type Shared = Arc<Mutex<Node>>;

fn look(f: &Shared) -> MutexGuard<'_, Node> {
    f.lock().unwrap_or_else(PoisonError::into_inner)
}

fn is_passing(p: &Path) -> bool {
    PASSING.iter().any(|t| p.starts_with(t))
}

#[derive(Default)]
struct Disk {
    files: BTreeMap<PathBuf, Shared>,
    folders: BTreeSet<PathBuf>,
    /// Not in storage as they are here.
    changed: BTreeSet<PathBuf>,
    /// On their way to the storage.
    unsafe_yet: BTreeSet<PathBuf>,
    /// Asked for and not there yet.
    waiting: BTreeSet<PathBuf>,
    /// The part of those that nobody has been told of.
    asked: Vec<PathBuf>,
}

thread_local! {
    static DISK: RefCell<Disk> = RefCell::default();
}

fn with<R>(f: impl FnOnce(&mut Disk) -> R) -> R {
    DISK.with_borrow_mut(f)
}

/// The same place always has the same name.
fn clean(p: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for c in p.components() {
        match c {
            std::path::Component::Normal(n) => out.push(n),
            std::path::Component::ParentDir => _ = out.pop(),
            _ => {}
        }
    }
    out
}

fn no<T>(kind: ErrorKind) -> Result<T> {
    Err(Error::from(kind))
}

impl Disk {
    fn is_folder(&self, p: &Path) -> bool {
        p == Path::new("/") || self.folders.contains(p)
    }

    fn below<'a, T>(all: impl Iterator<Item = (&'a PathBuf, T)>, p: &Path) -> Vec<PathBuf> {
        all.map(|x| x.0).filter(|f| *f != p && f.starts_with(p)).cloned().collect()
    }

    fn file(&self, p: &Path) -> Result<Shared> {
        match self.files.get(p) {
            Some(f) => Ok(f.clone()),
            None if self.is_folder(p) => no(ErrorKind::IsADirectory),
            None => no(ErrorKind::NotFound),
        }
    }

    fn create(&mut self, p: &Path) -> Result<Shared> {
        if self.is_folder(p) {
            return no(ErrorKind::IsADirectory);
        }
        if !p.parent().is_some_and(|d| self.is_folder(d)) {
            return no(ErrorKind::NotFound);
        }
        self.changed.insert(p.into());
        let f = self.files.entry(p.into()).or_insert_with(|| {
            Arc::new(Mutex::new(Node { data: Data::Here(Vec::new()), modified: SystemTime::now(), locked: false }))
        });
        let mut node = look(f);
        node.data = Data::Here(Vec::new());
        node.modified = SystemTime::now();
        drop(node);
        Ok(f.clone())
    }

    fn make_folder(&mut self, p: &Path) -> Result<()> {
        for d in p.ancestors().filter(|d| *d != Path::new("/")) {
            if self.files.contains_key(d) {
                return no(ErrorKind::NotADirectory);
            }
        }
        self.folders.extend(p.ancestors().filter(|d| *d != Path::new("/")).map(Path::to_path_buf));
        Ok(())
    }

    fn remove(&mut self, p: &Path) -> Option<Shared> {
        self.waiting.remove(p);
        let f = self.files.remove(p)?;
        self.changed.insert(p.into());
        Some(f)
    }
}

impl Node {
    fn len(&self) -> u64 {
        match &self.data {
            Data::Here(d) => d.len() as u64,
            Data::Away(n) => *n,
        }
    }

    fn bytes(&mut self) -> Result<&mut Vec<u8>> {
        match &mut self.data {
            Data::Here(d) => Ok(d),
            Data::Away(_) => Err(Error::other("the browser doesn't hand it out at the moment. Try again, or start innards again")),
        }
    }

    /// When it was written, in milliseconds since 1970.
    fn time(&self) -> f64 {
        self.modified.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0
    }
}

// ---- like std::fs ------------------------------------------------------------

pub struct File {
    node: Shared,
    path: PathBuf,
    at: usize,
    writes: bool,
    locks: Cell<bool>,
}

impl File {
    pub fn open(p: impl AsRef<Path>) -> Result<File> {
        let path = clean(p.as_ref());
        let node = with(|d| d.file(&path))?;
        Ok(File { node, path, at: 0, writes: false, locks: Cell::new(false) })
    }

    pub fn create(p: impl AsRef<Path>) -> Result<File> {
        let path = clean(p.as_ref());
        let node = with(|d| d.create(&path))?;
        Ok(File { node, path, at: 0, writes: true, locks: Cell::new(false) })
    }

    pub fn sync_all(&self) -> Result<()> {
        Ok(())
    }

    pub fn sync_data(&self) -> Result<()> {
        Ok(())
    }

    pub fn try_lock(&self) -> std::result::Result<(), TryLockError> {
        if std::mem::replace(&mut look(&self.node).locked, true) {
            return Err(TryLockError::WouldBlock);
        }
        self.locks.set(true);
        Ok(())
    }
}

impl Drop for File {
    fn drop(&mut self) {
        if self.locks.get() {
            look(&self.node).locked = false;
        }
    }
}

impl Read for File {
    fn read(&mut self, out: &mut [u8]) -> Result<usize> {
        let mut node = look(&self.node);
        let rest = node.bytes()?.get(self.at..).unwrap_or(&[]);
        let n = rest.len().min(out.len());
        out[..n].copy_from_slice(&rest[..n]);
        self.at += n;
        Ok(n)
    }
}

impl Write for File {
    fn write(&mut self, x: &[u8]) -> Result<usize> {
        if !self.writes {
            return no(ErrorKind::PermissionDenied);
        }
        let mut node = look(&self.node);
        node.modified = SystemTime::now();
        let data = node.bytes()?;
        if data.len() < self.at {
            data.resize(self.at, 0);
        }
        // Written over as far as there is something, and then longer.
        let over = (data.len() - self.at).min(x.len());
        data[self.at..self.at + over].copy_from_slice(&x[..over]);
        if data.try_reserve(x.len() - over).is_err() {
            return no(ErrorKind::OutOfMemory);
        }
        data.extend_from_slice(&x[over..]);
        self.at += x.len();
        with(|d| d.changed.insert(self.path.clone()));
        Ok(x.len())
    }

    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
}

impl Seek for File {
    fn seek(&mut self, to: SeekFrom) -> Result<u64> {
        let at = match to {
            SeekFrom::Start(x) => x as i64,
            SeekFrom::Current(x) => self.at as i64 + x,
            SeekFrom::End(x) => look(&self.node).len() as i64 + x,
        };
        if at < 0 {
            return no(ErrorKind::InvalidInput);
        }
        self.at = at as usize;
        Ok(at as u64)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Metadata {
    len: u64,
    modified: Option<SystemTime>,
}

#[allow(clippy::len_without_is_empty)]
impl Metadata {
    pub fn len(&self) -> u64 {
        self.len
    }
    pub fn is_dir(&self) -> bool {
        self.modified.is_none()
    }
    pub fn is_file(&self) -> bool {
        !self.is_dir()
    }
    pub fn modified(&self) -> Result<SystemTime> {
        self.modified.ok_or(ErrorKind::Unsupported.into())
    }
}

pub fn metadata(p: impl AsRef<Path>) -> Result<Metadata> {
    let p = clean(p.as_ref());
    with(|d| match d.file(&p) {
        Ok(f) => {
            let f = look(&f);
            Ok(Metadata { len: f.len(), modified: Some(f.modified) })
        }
        Err(_) if d.is_folder(&p) => Ok(Metadata { len: 0, modified: None }),
        Err(e) => Err(e),
    })
}

pub fn read(p: impl AsRef<Path>) -> Result<Vec<u8>> {
    let f = with(|d| d.file(&clean(p.as_ref())))?;
    let data = look(&f).bytes()?.clone();
    Ok(data)
}

pub fn read_to_string(p: impl AsRef<Path>) -> Result<String> {
    String::from_utf8(read(p)?).map_err(|_| ErrorKind::InvalidData.into())
}

pub fn write(p: impl AsRef<Path>, data: impl AsRef<[u8]>) -> Result<()> {
    File::create(p)?.write_all(data.as_ref())
}

pub fn create_dir_all(p: impl AsRef<Path>) -> Result<()> {
    with(|d| d.make_folder(&clean(p.as_ref())))
}

pub fn remove_file(p: impl AsRef<Path>) -> Result<()> {
    with(|d| d.remove(&clean(p.as_ref())).map(|_| ()).ok_or(ErrorKind::NotFound.into()))
}

pub fn remove_dir_all(p: impl AsRef<Path>) -> Result<()> {
    let p = clean(p.as_ref());
    with(|d| {
        if !d.is_folder(&p) {
            return no(ErrorKind::NotFound);
        }
        for f in Disk::below(d.files.iter(), &p) {
            d.remove(&f);
        }
        d.folders.retain(|f| !f.starts_with(&p));
        Ok(())
    })
}

/// Of a file or a folder with everything in it.
pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> Result<()> {
    let (from, to) = (clean(from.as_ref()), clean(to.as_ref()));
    with(|d| {
        if !to.parent().is_some_and(|p| d.is_folder(p)) {
            return no(ErrorKind::NotFound);
        }
        let moved = |p: &Path| p.strip_prefix(&from).map_or(to.clone(), |r| if r.as_os_str().is_empty() { to.clone() } else { to.join(r) });
        if d.is_folder(&from) {
            for f in Disk::below(d.files.iter(), &from) {
                if let Some(node) = d.remove(&f) {
                    d.changed.insert(moved(&f));
                    d.files.insert(moved(&f), node);
                }
            }
            let folders: Vec<_> = d.folders.iter().filter(|f| f.starts_with(&from)).cloned().collect();
            for f in folders {
                d.folders.remove(&f);
                d.folders.insert(moved(&f));
            }
            return Ok(());
        }
        let node = d.remove(&from).ok_or(Error::from(ErrorKind::NotFound))?;
        d.changed.insert(to.clone());
        d.files.insert(to, node);
        Ok(())
    })
}

pub struct DirEntry(PathBuf);

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.0.clone()
    }
    pub fn file_name(&self) -> OsString {
        self.0.file_name().unwrap_or_default().into()
    }
    pub fn metadata(&self) -> Result<Metadata> {
        metadata(&self.0)
    }
}

pub fn read_dir(p: impl AsRef<Path>) -> Result<impl Iterator<Item = Result<DirEntry>>> {
    let p = clean(p.as_ref());
    with(|d| {
        if !d.is_folder(&p) {
            return no(if d.files.contains_key(&p) { ErrorKind::NotADirectory } else { ErrorKind::NotFound });
        }
        let all = d.files.keys().chain(&d.folders);
        let here: Vec<_> = all.filter(|f| f.parent() == Some(&p)).map(|f| Ok(DirEntry(f.clone()))).collect();
        Ok(here.into_iter())
    })
}

// ---- between here and the storage ----------------------------------------------

/// What the storage has to do.
#[derive(Debug, PartialEq)]
pub enum Change {
    /// Keep this, with the time in milliseconds since 1970.
    Put(PathBuf, Vec<u8>, f64),
    Remove(PathBuf),
}

/// What has changed since the last call. Every one of them ends with
/// [`stored`] or [`unstored`].
pub fn changes() -> Vec<Change> {
    with(|d| {
        // What was removed may be the last copy of something that is still on
        // its way, like the rescue copy of a song.
        let busy = !d.unsafe_yet.is_empty();
        let (later, now): (BTreeSet<_>, BTreeSet<_>) =
            std::mem::take(&mut d.changed).into_iter().filter(|p| !is_passing(p)).partition(|p| busy && !d.files.contains_key(p));
        d.changed = later;
        let change = |p: PathBuf| {
            let Some(f) = d.files.get(&p) else { return Some(Change::Remove(p)) };
            let f = look(f);
            match &f.data {
                Data::Here(x) => Some(Change::Put(p, x.clone(), f.time())),
                // It was only renamed, and nobody has read it. Never happens
                // to files of songs, whose folders keep their names.
                Data::Away(_) => None,
            }
        };
        let all: Vec<_> = now.into_iter().filter_map(change).collect();
        d.unsafe_yet.extend(all.iter().map(|c| match c {
            Change::Put(p, ..) | Change::Remove(p) => p.clone(),
        }));
        all
    })
}

/// A file is in storage now as it was at `modified`, or isn't there any more
/// as it was removed. The contents of big ones go when nobody needs them any
/// longer: [`let_go`].
pub fn stored(p: &Path, modified: f64) {
    with(|d| {
        if d.files.get(p).is_none_or(|f| look(f).time() == modified) {
            d.unsafe_yet.remove(p);
        }
    });
}

/// That went wrong: it is among the next changes again.
pub fn unstored(p: &Path) {
    with(|d| {
        d.unsafe_yet.remove(p);
        d.changed.insert(p.into());
    });
}

/// Something below `p` isn't in the storage as it is here.
pub fn is_unsafe(p: &Path) -> bool {
    with(|d| d.changed.iter().chain(&d.unsafe_yet).any(|f| f.starts_with(p) && !is_passing(f)))
}

/// A file that was in storage when the page began; without `data` only its
/// size is known.
pub fn restore(p: &Path, len: u64, modified: f64, data: Option<Vec<u8>>) {
    let p = clean(p);
    with(|d| {
        if let Some(dir) = p.parent() {
            let _ = d.make_folder(dir);
        }
        let modified = UNIX_EPOCH + Duration::from_secs_f64(modified.max(0.0) / 1000.0);
        let data = data.map_or(Data::Away(len), Data::Here);
        d.files.insert(p, Arc::new(Mutex::new(Node { data, modified, locked: false })));
    });
}

/// Ask for the contents of this file, or of all in this folder.
pub fn fetch(p: &Path) {
    let p = clean(p);
    with(|d| {
        let away = |f: &Shared| matches!(look(f).data, Data::Away(_));
        let new: Vec<_> = d.files.iter().filter(|(q, f)| q.starts_with(&p) && away(f)).map(|(q, _)| q.clone()).collect();
        for q in new {
            if d.waiting.insert(q.clone()) {
                d.asked.push(q);
            }
        }
    });
}

/// Files that somebody has asked for since the last call.
pub fn asked() -> Vec<PathBuf> {
    with(|d| std::mem::take(&mut d.asked))
}

/// One of them can't be read at the moment. It stays in the list, so that
/// nothing takes its place, and can be asked for again.
pub fn is_stuck(p: &Path) {
    with(|d| _ = d.waiting.remove(p));
}

/// Here is one. Without `data` it is lost.
pub fn arrived(p: &Path, data: Option<Vec<u8>>) {
    with(|d| {
        d.waiting.remove(p);
        match data {
            Some(x) => {
                if let Some(f) = d.files.get(p).filter(|f| matches!(look(f).data, Data::Away(_))) {
                    look(f).data = Data::Here(x);
                }
            }
            None => _ = d.files.remove(p),
        }
    });
}

pub fn is_waiting() -> bool {
    with(|d| !d.waiting.is_empty())
}

/// Whoever wanted files has read them: what the storage has, too, may go.
pub fn let_go() {
    with(|d| {
        let kept = |p: &Path| d.changed.contains(p) || d.unsafe_yet.contains(p) || is_passing(p);
        for (p, f) in &d.files {
            let n = look(f).len();
            if may_leave(p, n) && Arc::strong_count(f) == 1 && !kept(p) {
                look(f).data = Data::Away(n);
            }
        }
    });
}

/// All files below a folder.
pub fn all_below(p: &Path) -> Vec<PathBuf> {
    let p = clean(p);
    with(|d| Disk::below(d.files.iter(), &p))
}

/// Bytes that contents of files take in memory.
pub fn memory() -> u64 {
    let here = |f: &Shared| if let Data::Here(x) = &look(f).data { x.len() as u64 } else { 0 };
    with(|d| d.files.values().map(here).sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_a_disk() {
        let a = Path::new("/songs/a.innards");
        assert_eq!(write(a.join("x"), "1").unwrap_err().kind(), ErrorKind::NotFound);
        create_dir_all(a.join("samples")).unwrap();
        write(a.join("x"), "hello").unwrap();
        let mut f = File::create(a.join("samples/y")).unwrap();
        f.write_all(b"0123456789").unwrap();
        f.seek(SeekFrom::Start(3)).unwrap();
        f.write_all(b"abc").unwrap();
        f.seek(SeekFrom::End(0)).unwrap();
        f.write_all(b"!").unwrap();
        assert_eq!(read_to_string(a.join("samples/../samples/y")).unwrap(), "012abc6789!");
        let names = |p: &Path| read_dir(p).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>();
        assert_eq!(names(a), ["x", "samples"]);
        assert!(metadata(a).unwrap().is_dir() && metadata(a.join("x")).unwrap().len() == 5);
        assert_eq!(File::open(a).err().unwrap().kind(), ErrorKind::IsADirectory);
        assert_eq!(create_dir_all(a.join("x/z")).unwrap_err().kind(), ErrorKind::NotADirectory);

        rename(a, "/songs/b").unwrap();
        assert!(metadata(a).is_err() && read_to_string("songs/b/x").unwrap() == "hello");
        rename("/songs/b/x", "/songs/b/samples/y").unwrap();
        assert_eq!(read("/songs/b/samples/y").unwrap(), b"hello");
        remove_dir_all("/songs").unwrap();
        assert!(read_dir("/songs").is_err() && all_below(Path::new("/")).is_empty());
    }

    #[test]
    fn locks_end_with_their_file() {
        create_dir_all("/l").unwrap();
        let a = File::create("/l/lock").unwrap();
        a.try_lock().unwrap();
        assert!(File::open("/l/lock").unwrap().try_lock().is_err());
        drop(a);
        assert!(File::open("/l/lock").unwrap().try_lock().is_ok());
    }

    #[test]
    fn the_storage_gets_what_changed_and_big_files_leave() {
        create_dir_all("/s").unwrap();
        create_dir_all("/out").unwrap();
        let (big, small) = (Path::new("/s/big.wav"), Path::new("/s/small"));
        write(big, vec![7; SMALL as usize + 1]).unwrap();
        write("/s/small.tmp", "x").unwrap();
        rename("/s/small.tmp", small).unwrap();
        write("/out/song.wav", "x").unwrap();
        let first = changes();
        let what: Vec<_> = first
            .iter()
            .map(|c| match c {
                Change::Put(p, d, _) => (p.to_str().unwrap(), d.len()),
                Change::Remove(p) => (p.to_str().unwrap(), 0),
            })
            .collect();
        assert_eq!(what, [("/s/big.wav", SMALL as usize + 1), ("/s/small", 1), ("/s/small.tmp", 0)]);
        assert!(changes().is_empty());
        for c in &first {
            match c {
                Change::Put(p, _, at) => stored(p, *at),
                Change::Remove(p) => stored(p, 0.0),
            }
        }
        // Whoever began to write a song with it may be about to read it.
        assert!(read(big).is_ok());
        let_go();
        // Only its size is left, until it is wanted.
        assert_eq!(metadata(big).unwrap().len(), SMALL + 1);
        assert!(read(big).is_err() && read(small).is_ok());
        fetch(Path::new("/s"));
        assert!(is_waiting());
        assert_eq!((asked(), asked()), (vec![big.to_path_buf()], vec![]));
        arrived(big, Some(vec![7; SMALL as usize + 1]));
        assert!(!is_waiting() && read(big).unwrap().len() as u64 == SMALL + 1);
        let open = File::open(big).unwrap();
        let_go();
        assert!(read(big).is_ok());
        drop(open);
        let_go();
        assert!(read(big).is_err() && read(small).is_ok());
        remove_dir_all("/s").unwrap();
        assert_eq!(changes().len(), 2);
    }

    #[test]
    fn what_could_not_be_stored_is_tried_again() {
        create_dir_all("/songs/a").unwrap();
        create_dir_all("/library/recovery").unwrap();
        create_dir_all("/in").unwrap();
        let (song, copy) = (Path::new("/songs/a/big.wav"), Path::new("/library/recovery/x"));
        write(copy, "x").unwrap();
        let first = changes();
        assert!(is_unsafe(copy) && !is_unsafe(Path::new("/songs")));
        // What is passing through is nobody's worry.
        write("/in/file", "x").unwrap();
        assert!(!is_unsafe(Path::new("/in")));
        let Change::Put(_, _, at) = first[0] else { panic!() };
        stored(copy, at);
        assert!(!is_unsafe(Path::new("/")));

        write(song, vec![7; SMALL as usize + 1]).unwrap();
        assert_eq!(changes().len(), 1);
        // The song isn't safe yet, so its rescue copy stays in the storage.
        remove_file(copy).unwrap();
        assert!(changes().is_empty() && is_unsafe(copy));
        unstored(song);
        let_go();
        assert!(read(song).is_ok());
        assert!(is_unsafe(Path::new("/songs")));
        let again = changes();
        assert!(matches!(&again[..], [Change::Remove(r), Change::Put(p, d, _)] if r == copy && p == song && d.len() as u64 == SMALL + 1));

        // It was written once more while the last one was on its way.
        std::thread::sleep(Duration::from_millis(2));
        write(song, "new").unwrap();
        assert_eq!(changes().len(), 1);
        let Change::Put(_, _, old) = again[1] else { panic!() };
        stored(copy, 0.0);
        stored(song, old);
        assert!(is_unsafe(song) && !is_unsafe(copy));
        remove_dir_all("/songs").unwrap();
        stored(song, 0.0);
        remove_dir_all("/library").unwrap();
        changes();
    }

    #[test]
    fn a_file_that_can_not_be_read_now_keeps_its_place() {
        let p = Path::new("/kept/a");
        restore(p, 3, 1000.0, None);
        fetch(p);
        is_stuck(p);
        assert!(!is_waiting() && metadata(p).unwrap().len() == 3 && read(p).is_err());
        assert_eq!(asked(), [p]);
        fetch(p);
        assert_eq!(asked(), [p]);
        arrived(p, Some(b"abc".to_vec()));
        assert_eq!(read(p).unwrap(), b"abc");
        remove_dir_all("/kept").unwrap();
        changes();
    }

    #[test]
    fn what_was_stored_is_there_again() {
        restore(Path::new("/lib/devices/a.device"), 3, 1000.0, Some(b"abc".to_vec()));
        restore(Path::new("/lib/big"), 1 << 20, 2000.0, None);
        assert_eq!(read_to_string("/lib/devices/a.device").unwrap(), "abc");
        assert_eq!(metadata("/lib/big").unwrap().modified().unwrap(), UNIX_EPOCH + Duration::from_secs(2));
        assert!(changes().is_empty());
        fetch(Path::new("/lib/big"));
        arrived(Path::new("/lib/big"), None);
        assert!(metadata("/lib/big").is_err());
        remove_dir_all("/lib").unwrap();
    }
}
