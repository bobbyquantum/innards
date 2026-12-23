//! The helper threads of a pool in a browser. Only the page can start
//! threads. Those it has call [`help`], and pools hire them from there.

use std::sync::{Arc, OnceLock};
use std::thread::Thread;
use std::time::Duration;

use crossbeam_queue::SegQueue;

use super::{Round, helper};

/// Pools that want help.
static WANTED: SegQueue<Place> = SegQueue::new();

/// A helper's place in a crew. It is empty until somebody comes.
#[derive(Clone)]
struct Place {
    round: Arc<Round>,
    who: Arc<OnceLock<Thread>>,
}

pub(super) struct Crew(Vec<Place>);

impl Crew {
    pub fn hire(helpers: usize, round: &Arc<Round>) -> Self {
        let places: Vec<_> = (0..helpers).map(|_| Place { round: round.clone(), who: Arc::default() }).collect();
        places.iter().for_each(|p| WANTED.push(p.clone()));
        Self(places)
    }

    /// Wake that many of them.
    pub fn wake(&self, n: usize) {
        self.0.iter().filter_map(|p| p.who.get()).take(n).for_each(Thread::unpark);
    }

    /// They were told to go. Nobody has to wait for that.
    pub fn leave(&mut self) {
        self.wake(self.0.len());
    }
}

/// Help whoever makes sound, for ever. For threads of their own.
pub fn help() -> ! {
    loop {
        match WANTED.pop() {
            Some(p) => {
                let _ = p.who.set(std::thread::current());
                helper(&p.round);
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}
