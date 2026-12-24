//! A copy of unsaved work, for when the program ends without being asked to:
//! a crash, an empty battery. Written on a thread of its own, so that a big
//! song or a slow disk never holds up the interface.
//!
//! Every running program has its own folder below `recovery/` in the user's
//! library, with a locked file in it. A folder that isn't locked was left
//! behind by a program that is gone.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use innards_content::factory;
use innards_dsp::words::plain;
use innards_host::fs::{self, File};
use innards_host::time::{SystemTime, UNIX_EPOCH};
use innards_host::work::{self, Worker};
use innards_song::file::Stamp;
use innards_song::{Project, file};

use crate::early;
use crate::tape::{self, Safe};
use crate::take;

const LOCK: &str = "lock";
/// Holds the path of the project folder the work belongs to, if it has one.
const ORIGIN: &str = "origin.txt";
/// What the project file there was like: see [`Stamp`].
const STAMP: &str = "origin-stamp.txt";

enum Order {
    /// The project, where it belongs and what is there, and whether a take is being recorded:
    /// otherwise what is left of the last one is in the project.
    Keep(Box<Project>, Option<PathBuf>, Option<Stamp>, bool),
    /// Tell which folder this program has.
    Folder(Sender<PathBuf>),
    Clear,
    /// Answer when everything before is done.
    Tell(Sender<()>),
}

const BUG: &str = "innards ran into a bug while writing it";

pub struct Recovery {
    root: PathBuf,
    /// The thread starts with the first copy.
    worker: Option<Worker<Order>>,
    trouble: (Sender<String>, Receiver<String>),
    complained: bool,
    /// Whether the last copy went well.
    well: Arc<AtomicBool>,
    /// The same at the last look.
    was_well: bool,
}

impl Recovery {
    pub fn new(library: &Path) -> Self {
        Self { root: library.join("recovery"), worker: None, trouble: channel(), complained: false, well: Arc::new(AtomicBool::new(true)), was_well: true }
    }

    /// Replace the copy. A take that is still `recording` stays beside it.
    pub fn keep(&mut self, p: &Project, origin: Option<&Path>, stamp: Option<Stamp>, recording: bool) {
        self.order(Order::Keep(Box::new(p.clone()), origin.map(Into::into), stamp, recording));
    }

    /// Where a take can be written to while it is recorded. The project it
    /// belongs to has to be there first: see [`Self::keep`].
    pub fn safe(&mut self) -> Safe {
        // Whoever records has to hear of it again.
        self.complained = false;
        let (tx, folder) = channel();
        self.order(Order::Folder(tx));
        Safe { folder, trouble: self.trouble.0.clone() }
    }

    fn order(&mut self, o: Order) {
        let (root, trouble, well) = (self.root.clone(), self.trouble.0.clone(), self.well.clone());
        let orders = self.worker.get_or_insert_with(|| {
            let mut mine = None;
            Worker::new(move |o| {
                let is_copy = matches!(o, Order::Keep(..));
                // After a mistake of ours the next copy may work, and the
                // folder and its lock are still good.
                let done = catch_unwind(AssertUnwindSafe(|| obey(&root, &mut mine, o))).unwrap_or_else(|_| Err(BUG.into()));
                if is_copy {
                    well.store(done.is_ok(), Ordering::Relaxed);
                }
                if let Err(e) = done {
                    let _ = trouble.send(e);
                }
                true
            })
        });
        if !orders.send(o) {
            // A new one next time.
            self.worker = None;
            let _ = self.trouble.0.send(BUG.into());
        }
    }

    /// The work is safe or not wanted any more.
    pub fn clear(&self) {
        if let Some(orders) = &self.worker {
            orders.send(Order::Clear);
        }
    }

    /// Wait until everything ordered so far is done. False if the last copy
    /// failed.
    pub fn finish(&self) -> bool {
        let (tx, done) = channel();
        let Some(orders) = &self.worker else { return true };
        orders.send(Order::Tell(tx)) && work::wait(&done).is_ok() && self.well.load(Ordering::Relaxed)
    }

    /// Why no copy can be made; told once until it works again, and once more
    /// for every take.
    pub fn trouble(&mut self) -> Option<String> {
        let e = self.trouble.1.try_iter().last();
        let known = self.complained;
        let well = self.well.load(Ordering::Relaxed);
        let was = std::mem::replace(&mut self.was_well, well);
        let again = well && !was;
        self.complained = !again && (known || e.is_some());
        e.filter(|_| !known)
    }

    /// What other programs left behind, oldest first.
    pub fn leftovers(&self) -> Vec<Leftover> {
        let dirs = fs::read_dir(&self.root).into_iter().flatten().flatten().map(|e| e.path());
        let mut dirs: Vec<PathBuf> = dirs.filter(|d| fs::is_folder(d)).collect();
        dirs.sort();
        dirs.into_iter().filter_map(Leftover::at).collect()
    }
}

/// Only a copy can fail.
fn obey(root: &Path, mine: &mut Option<(PathBuf, File)>, order: Order) -> Result<(), String> {
    match order {
        Order::Keep(p, origin, stamp, recording) => {
            let mut done = keep(root, mine, &p, origin.as_deref(), stamp);
            if let (false, Some((dir, _))) = (recording, &mine) {
                // It is in the project now. If there was no room for
                // that, there may be without it: for this copy, or for
                // whatever the person removes next.
                tape::forget(dir);
                if done.is_err() {
                    done = keep(root, mine, &p, origin.as_deref(), stamp);
                }
            }
            return done;
        }
        Order::Folder(tell) => {
            if let Some((dir, _)) = &mine {
                let _ = tell.send(dir.clone());
            }
        }
        Order::Clear => {
            if let Some((dir, _lock)) = mine.take() {
                let _ = fs::remove_dir_all(dir);
            }
        }
        Order::Tell(done) => {
            let _ = done.send(());
        }
    }
    Ok(())
}

fn keep(root: &Path, mine: &mut Option<(PathBuf, File)>, p: &Project, origin: Option<&Path>, stamp: Option<Stamp>) -> Result<(), String> {
    #[cfg(test)]
    assert!(p.name != "breaks the writer", "this one was ordered by a test");
    let text = |e: std::io::Error| plain(&e);
    // Somebody may have tidied up; another program that starts right now also
    // removes a folder that isn't locked yet.
    if mine.as_ref().is_none_or(|(dir, _)| !fs::is_there(&dir.join(LOCK))) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let dir = root.join(format!("{now:020}-{}", innards_host::process_id()));
        fs::create_dir_all(&dir).map_err(text)?;
        let lock = File::create(dir.join(LOCK)).map_err(text)?;
        lock.try_lock().map_err(|e| text(e.into()))?;
        *mine = Some((dir, lock));
    }
    let Some((dir, _)) = mine else { return Err("no folder".into()) };
    let name = origin.map_or(String::new(), |o| o.display().to_string());
    file::write_text(&dir.join(ORIGIN), &name)?;
    file::write_text(&dir.join(STAMP), &stamp.map_or(String::new(), |s| s.0.to_string()))?;
    file::save_beside(p, dir, origin)
}

/// Unsaved work of a program that is gone.
#[derive(Clone, Debug, PartialEq)]
pub struct Leftover {
    dir: PathBuf,
    /// The project folder it belongs to, if it was ever saved.
    pub origin: Option<PathBuf>,
    /// What was there when it was opened or saved last.
    pub stamp: Option<Stamp>,
    /// Something was just being recorded.
    pub take: bool,
}

impl Leftover {
    fn at(dir: PathBuf) -> Option<Self> {
        let free = File::open(dir.join(LOCK)).is_ok_and(|f| f.try_lock().is_ok());
        if !free {
            return None;
        }
        if !fs::is_there(&dir.join("project.ron")) {
            // It never got as far as having something in it.
            let _ = fs::remove_dir_all(&dir);
            return None;
        }
        let origin = fs::read_to_string(dir.join(ORIGIN)).ok().filter(|o| !o.is_empty()).map(PathBuf::from);
        let stamp = fs::read_to_string(dir.join(STAMP)).ok().and_then(|s| s.parse().ok()).map(Stamp);
        let take = tape::is_in(&dir);
        Some(Self { dir, origin, stamp, take })
    }

    /// When the copy was made.
    pub fn age(&self) -> Option<std::time::Duration> {
        fs::metadata(self.dir.join("project.ron")).ok()?.modified().ok()?.elapsed().ok()
    }

    /// Factory sounds that it plays.
    pub fn sounds(&self) -> Vec<String> {
        early::for_file(&self.dir)
    }

    /// All of it is about to be read.
    pub fn want(&self) {
        fs::want(&self.dir);
        self.origin.iter().for_each(|o| fs::want(o));
    }

    pub fn load(&self) -> Result<Project, String> {
        let mut p = file::load_beside(&self.dir, self.origin.as_deref(), factory::get)?;
        if let Some((heard, spot)) = tape::read(&self.dir) {
            let taken = |p: &Project, n: &str| p.samples.get(n).is_some() || p.missing.iter().any(|d| d.name == n);
            let name = (1..).map(|i| format!("rescued take {i}")).find(|n| !taken(&p, n)).unwrap_or_default();
            let tempo = p.tempo_map();
            take::lay(&mut p, heard, &spot, &tempo, &name, 0.0);
        }
        Ok(p)
    }

    /// Sounds are in it that couldn't be read, but perhaps rescued.
    pub fn has_more(&self, p: &Project) -> bool {
        file::holds_missing(&self.dir, p)
    }

    pub fn throw_away(&self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
