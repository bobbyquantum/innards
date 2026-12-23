//! What happens when drawing the interface fails: a mistake in one picture
//! must not take the music and the song with it.

use std::time::Duration;

use innards_host::time::Instant;

use super::Shell;
use crate::views::Views;

/// More falls than this within [`SOON`] and there is no use in getting up.
const PATIENCE: usize = 3;
const SOON: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct Stumbles {
    when: Vec<Instant>,
}

impl Stumbles {
    /// Note another one. False if they come too fast.
    fn again(&mut self, now: Instant) -> bool {
        self.when.retain(|t| now.duration_since(*t) < SOON);
        self.when.push(now);
        self.when.len() <= PATIENCE
    }
}

impl Shell {
    /// Put the work in safety and go back to where it was fine.
    pub(super) fn get_up(&mut self) -> bool {
        if self.desk.is_live() && self.desk.is_dirty() {
            self.desk.autosave_now();
            self.desk.finish_copy();
        }
        // What the views remember may be half done.
        self.views = Views::default();
        self.dialogs = Default::default();
        self.travel = Default::default();
        self.found = None;
        if self.desk.has_song() {
            self.desk.go([]);
        }
        let go_on = self.stumbles.again(Instant::now());
        if go_on {
            self.desk.complain("Something in here broke while it was being drawn, so you're back in the song, which is safe.");
        }
        go_on
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_falls_are_forgiven() {
        let (mut s, t) = (Stumbles::default(), Instant::now());
        assert!((0..PATIENCE).all(|_| s.again(t)));
        assert!(!s.again(t));
        assert!(s.again(t + 2 * SOON), "long ago is forgotten");
    }
}
