//! The helper threads of a pool.

use std::sync::Arc;
use std::thread::JoinHandle;

use super::{Round, helper};

pub(super) struct Crew(Vec<JoinHandle<()>>);

impl Crew {
    pub fn hire(helpers: usize, round: &Arc<Round>) -> Self {
        let hire = |i| {
            let s = round.clone();
            std::thread::Builder::new().name(format!("innards-dsp-{i}")).spawn(move || helper(&s)).ok()
        };
        Self((0..helpers).filter_map(hire).collect())
    }

    /// Wake that many of them.
    pub fn wake(&self, n: usize) {
        self.0.iter().take(n).for_each(|j| j.thread().unpark());
    }

    /// Wait until all are gone, after they were told to go.
    pub fn leave(&mut self) {
        self.wake(self.0.len());
        for j in self.0.drain(..) {
            let _ = j.join();
        }
    }
}
