//! Songs on their way to the disk. An hour of recorded sound takes a while to
//! write, so a thread does it, on a copy of the song as it was when that was
//! asked for. One after the other: whoever saves twice gets both, in order.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use innards_host::{time::Instant, work};
use innards_song::Project;
use innards_song::file::{self, Refused, Stamp};

/// A song that is to be saved.
pub struct Order {
    pub p: Project,
    pub to: PathBuf,
    /// It was there before, so what is there now has to be what is expected.
    /// Otherwise the user has just chosen this place.
    pub again: bool,
    /// Which song this is, and which state of it.
    pub song: u64,
    pub revision: u64,
}

pub struct Done {
    pub order: Order,
    pub result: Result<Stamp, Refused>,
}

struct Running {
    order: Order,
    result: Receiver<Result<Stamp, Refused>>,
    since: Instant,
}

#[derive(Default)]
pub struct Saver {
    running: Option<Running>,
    waiting: VecDeque<Order>,
    /// Held by tests to make a save take as long as they need.
    #[cfg(test)]
    pub gate: std::sync::Arc<std::sync::Mutex<()>>,
}

impl Saver {
    pub fn order(&mut self, o: Order) {
        // One that hasn't begun yet may as well write the newer state.
        match self.waiting.back_mut().filter(|w| w.to == o.to && w.song == o.song) {
            Some(w) => *w = Order { again: o.again && w.again, ..o },
            None => self.waiting.push_back(o),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.running.is_some() || !self.waiting.is_empty()
    }

    /// What will be the last one on the disk.
    pub fn last(&self) -> Option<&Order> {
        self.waiting.back().or(self.running.as_ref().map(|r| &r.order))
    }

    /// Seconds that the running one has taken.
    pub fn seconds(&self) -> Option<f32> {
        self.running.as_ref().map(|r| r.since.elapsed().as_secs_f32())
    }

    /// Begin with the next one if nothing is running. `known` tells which
    /// project file is expected at a place, if any.
    pub fn go_on(&mut self, known: impl FnOnce(&Order) -> Option<Option<Stamp>>) {
        if self.running.is_some() {
            return;
        }
        let Some(order) = self.waiting.pop_front() else { return };
        let (p, to) = (order.p.clone(), order.to.clone());
        let known = known(&order).filter(|_| order.again);
        let (tx, result) = channel();
        #[cfg(test)]
        let gate = self.gate.clone();
        work::spawn(move || {
            #[cfg(test)]
            let _open = gate.lock();
            let write = std::panic::AssertUnwindSafe(|| match known {
                Some(stamp) => file::save_again(&p, &to, stamp),
                None => file::save(&p, &to).map_err(Refused::Failed),
            });
            // Without an answer it counts as failed.
            if let Ok(r) = std::panic::catch_unwind(write) {
                let _ = tx.send(r);
            }
        });
        self.running = Some(Running { order, result, since: Instant::now() });
    }

    /// The one that was running, once it is over.
    pub fn done(&mut self) -> Option<Done> {
        let result = match self.running.as_ref()?.result.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(Refused::Failed("innards ran into a bug while writing it".into())),
            Ok(r) => r,
        };
        let order = self.running.take()?.order;
        Some(Done { order, result })
    }

    /// Forget what still waits to be saved again to `to`: it would be refused
    /// as well.
    pub fn give_up(&mut self, to: &Path) {
        self.waiting.retain(|o| !o.again || o.to != to);
    }
}
