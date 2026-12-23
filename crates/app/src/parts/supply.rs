//! Brings factory sounds into the project as soon as something mentions them:
//! a kit added from the list, a pasted sampler, an undone deletion.
//!
//! A project only names its factory sounds. Making one takes from
//! milliseconds to a second, so that happens on another thread, and the
//! device plays as soon as its sounds arrive.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use innards_content::factory;
use innards_host::work::{self, Next};
use innards_song::file::FACTORY;
use innards_dsp::Sample;
use innards_song::Project;

/// Frames between two looks at the project.
const EVERY: u32 = 10;

type Made = (String, Option<Arc<Sample>>);

pub struct Supply {
    wait: u32,
    /// Being made, or not to be had.
    asked: HashSet<String>,
    /// Not to be had.
    gone: HashSet<String>,
    tx: Sender<Made>,
    rx: Receiver<Made>,
}

impl Default for Supply {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self { wait: 0, asked: HashSet::new(), gone: HashSet::new(), tx, rx }
    }
}

impl Supply {
    /// Once per frame. True if sounds have arrived in the project.
    pub fn tick(&mut self, p: &mut Project) -> bool {
        let mut new = false;
        while let Ok((name, sample)) = self.rx.try_recv() {
            // What doesn't exist stays in `asked`, so nobody asks again.
            if let Some(s) = sample {
                self.asked.remove(&name);
                p.samples.insert(name, s);
                new = true;
            } else {
                self.gone.insert(name);
            }
        }
        if self.wait > 0 {
            self.wait -= 1;
            return new;
        }
        self.wait = EVERY;
        let mut names = Vec::new();
        for d in p.all_tracks().flat_map(|t| t.devices()) {
            factory::mentioned(&d.patch, &mut names);
        }
        names.reverse();
        names.retain(|n| n.starts_with(FACTORY) && p.samples.get(n).is_none() && self.asked.insert(n.clone()));
        if innards_host::WEB {
            while let Some(n) = names.pop() {
                let tx = self.tx.clone();
                let needs = crate::early::for_sound(&n);
                work::spawn_after(|| needs, move || _ = tx.send((n.clone(), factory::get(&n))));
            }
        }
        if !names.is_empty() {
            let tx = self.tx.clone();
            work::repeat(move || {
                let Some(n) = names.pop() else { return Next::Never };
                let s = factory::get(&n);
                if tx.send((n, s)).is_err() { Next::Never } else { Next::Now }
            });
        }
        new
    }

    /// The sound is on its way, or will be at the next look.
    pub fn making(&self, name: &str) -> bool {
        name.starts_with(FACTORY) && !self.gone.contains(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Desk, fixture};

    #[test]
    fn a_new_sampler_gets_its_sounds() {
        let mut desk = Desk::offline();
        desk.open(fixture::song(), None);
        let track = desk.p.tracks[0].id;
        let patch = innards_devices::patch("sampler.flute").expect("sampler");
        desk.edit("Add", |p| p.set_instrument(track, &patch));
        let mut names = Vec::new();
        factory::mentioned(&patch, &mut names);
        assert!(names.iter().any(|n| desk.p.samples.get(n).is_none()));
        let start = std::time::Instant::now();
        while names.iter().any(|n| desk.p.samples.get(n).is_none()) {
            assert!(start.elapsed().as_secs() < 60, "no sounds");
            desk.tick(1.0 / 60.0);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        desk.undo();
        assert_ne!(desk.p.tracks[0].instrument.as_ref().map(|d| d.patch.name.clone()), Some(patch.name.clone()));
    }
}
