//! Finding places for the parts of a patch that has none can take 40 ms:
//! several frames. The window has a thread for that; whatever needs a layout
//! appears when it is there. Tests and pictures simply wait.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use innards_engine::{NodeId, Patch};
use innards_host::{time::Instant, work};

use super::scene::{Key, Scene, key};

pub type Places = HashMap<NodeId, [f32; 2]>;

thread_local! {
    static WORKER: RefCell<Option<Worker>> = const { RefCell::new(None) };
}

struct Worker {
    jobs: work::Worker<(Key, Patch)>,
    done: Receiver<(Key, Places)>,
    /// `None` while it is being worked out.
    known: HashMap<Key, Option<Places>>,
}

/// From now on, nothing on this thread waits for a layout.
pub fn in_background() {
    start(|| ());
}

/// The same, but nothing is worked out before the returned end is dropped or
/// written to: on a busy machine the thread can be quicker than a frame.
#[cfg(test)]
pub fn held_back() -> std::sync::mpsc::Sender<()> {
    let (go, gate) = channel::<()>();
    start(move || {
        let _ = gate.recv();
    });
    go
}

/// Does somebody wait until things are laid out?
pub fn are_waited_for() -> bool {
    WORKER.with_borrow(Option::is_none)
}

fn start(first: impl FnOnce() + Send + 'static) {
    let (tx, done) = channel();
    let jobs = work::Worker::after(first, move |(key, p): (Key, Patch)| tx.send((key, find(&p))).is_ok());
    WORKER.set(Some(Worker { jobs, done, known: HashMap::new() }));
}

fn find(p: &Patch) -> Places {
    Scene::new(p, &mut HashMap::new()).places()
}

/// Places for the parts of `p`, none of which has one, if they are found
/// within `patience`. If not, ask again in the next frame.
pub fn places(p: &Patch, patience: Duration) -> Option<Places> {
    WORKER.with_borrow_mut(|w| match w {
        Some(w) => w.places(p, patience),
        None => Some(find(p)),
    })
}

impl Worker {
    fn places(&mut self, p: &Patch, patience: Duration) -> Option<Places> {
        let key = key(p);
        self.known.extend(self.done.try_iter().map(|(k, places)| (k, Some(places))));
        if !self.known.contains_key(&key) {
            if self.known.len() > 300 {
                self.known.clear();
            }
            self.known.insert(key.clone(), None);
            // Its insides are shared, not copied.
            if !self.jobs.send((key.clone(), p.clone())) {
                return Some(find(p));
            }
        }
        let until = Instant::now() + patience;
        while self.known.get(&key).is_some_and(Option::is_none) {
            let left = until.saturating_duration_since(Instant::now());
            let (k, places) = work::wait_for(&self.done, left).ok()?;
            self.known.insert(k, Some(places));
        }
        self.known.get(&key).cloned().flatten()
    }
}
