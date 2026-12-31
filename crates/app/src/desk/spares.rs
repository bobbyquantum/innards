//! An instrument on its own inside another program.
//!
//! That program knows the knobs that the instrument came with, and may never
//! see others. Knobs that somebody adds inside need one of a few spare ones,
//! which it knows from the start as well and which turn whatever they are told.

/// So many there are.
pub const SPARES: usize = 16;

#[derive(Clone, Debug, PartialEq)]
pub struct Spares {
    /// Knobs that need none, by name.
    pub known: Vec<String>,
    /// What each of the others turns.
    pub names: Vec<Option<String>>,
}

impl Spares {
    pub fn new(known: Vec<String>) -> Self {
        Self { known, names: vec![None; SPARES] }
    }

    /// The spare one that turns this knob.
    pub fn of(&self, knob: &str) -> Option<usize> {
        self.names.iter().position(|n| n.as_deref() == Some(knob))
    }

    pub fn is_known(&self, knob: &str) -> bool {
        self.known.iter().any(|k| k == knob)
    }

    /// The one that would be next: rather one that was never used than one
    /// whose knob is gone, since that may come back.
    pub fn free(&self, is_there: impl Fn(&str) -> bool) -> Option<usize> {
        let unused = self.names.iter().position(Option::is_none);
        unused.or_else(|| self.names.iter().position(|n| n.as_deref().is_some_and(|n| !is_there(n))))
    }

    /// Let a spare one turn this knob, if it needs one and there is one left.
    pub fn give(&mut self, knob: &str, is_there: impl Fn(&str) -> bool) -> Option<usize> {
        if self.is_known(knob) {
            return None;
        }
        let i = self.of(knob).or_else(|| self.free(is_there))?;
        self.names[i] = Some(knob.into());
        Some(i)
    }

    pub fn take_back(&mut self, i: usize) {
        self.names[i] = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spare_knob_is_kept_for_what_may_come_back() {
        let mut s = Spares::new(vec!["cutoff".into()]);
        assert_eq!(s.give("cutoff", |_| true), None);
        assert_eq!(s.give("drift", |_| true), Some(0));
        assert_eq!(s.give("drift", |_| true), Some(0));
        // “drift” is gone, but there are others that nobody had yet.
        for i in 1..SPARES {
            assert_eq!(s.give(&format!("knob {i}"), |n| n != "drift"), Some(i));
        }
        assert_eq!(s.give("one more", |_| true), None);
        assert_eq!(s.give("one more", |n| n != "drift"), Some(0));
        assert_eq!((s.of("drift"), s.of("one more")), (None, Some(0)));
        s.take_back(3);
        assert_eq!(s.give("drift", |_| true), Some(3));
    }
}
