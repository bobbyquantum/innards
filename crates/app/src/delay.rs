//! What a browser makes of a microphone, in numbers and in words: how late
//! whoever sings hears themselves, and whether this computer keeps up.

/// Seconds that the page and the devices of a track need on top of what is
/// made ahead: a piece from the microphone, and the reserve in `ear.rs`.
const ON_ITS_WAY: f32 = 0.035;
/// Seconds late that singers hardly notice, and that they can live with.
const SOON: f32 = 0.02;
const SINGABLE: f32 = 0.045;
const HARD: f32 = 0.08;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grade {
    Good,
    Fair,
    Bad,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Delay {
    /// Seconds from the page to the ear, as the browser says.
    pub out: f32,
    /// Seconds from the air to the page.
    pub late: f32,
    /// `late` was measured, or set by somebody.
    pub sure: bool,
    /// Seconds that sound is made ahead.
    pub ahead: f32,
    /// Heard through the devices of the track.
    pub devices: bool,
    /// How often the sound had a gap in the last minute.
    pub gaps: usize,
}

impl Delay {
    /// Seconds until somebody hears themselves.
    pub fn heard(&self) -> f32 {
        let way = if self.devices { self.ahead + ON_ITS_WAY } else { 0.0 };
        (self.out + self.late + way).max(0.0)
    }

    pub fn ms(&self) -> String {
        format!("about {:.0} ms late", self.heard() * 1000.0)
    }

    pub fn singing(&self) -> (Grade, &'static str) {
        match self.heard() {
            s if s < SOON => (Grade::Good, "As good as at once."),
            s if s < SINGABLE => (Grade::Fair, "Fine to sing to. Fast rhythms may feel a little soft."),
            s if s < HARD => (Grade::Fair, "You will notice it. Slow tunes work, fast ones are hard."),
            _ if self.devices => (Grade::Bad, "Good for trying out sounds, too late to sing to. Plain is much sooner."),
            _ => (Grade::Bad, "Too late to sing to. Leave it off, or use headphones with a wire: those without one are always late."),
        }
    }

    /// What to show of it: the gaps, if there are any.
    pub fn work(&self, busy: f32) -> String {
        match self.gaps {
            0 => format!("{:.0}% busy", busy * 100.0),
            1 => "1 gap".into(),
            n => format!("{n} gaps"),
        }
    }

    /// `busy` is the share of its time that the engine needs.
    pub fn pace(&self, busy: f32) -> (Grade, String) {
        match (self.gaps, busy) {
            (0, b) if b <= 0.7 => (Grade::Good, "Keeps up, with room to spare.".into()),
            (0, b) if b <= 0.95 => (Grade::Fair, "Keeps up, but only just.".into()),
            (0, _) => (Grade::Bad, "At its limit. Takes may get holes.".into()),
            (1, _) => (Grade::Fair, "The sound broke off once in the last minute.".into()),
            (n, _) => (Grade::Bad, format!("The sound broke off {n} times in the last minute. Takes get holes.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_take_longer_and_headphones_without_a_wire_too_long() {
        let wire = Delay { out: 0.012, late: 0.02, ahead: 0.1, ..Default::default() };
        assert_eq!((wire.ms().as_str(), wire.singing().0), ("about 32 ms late", Grade::Fair));
        let devices = Delay { devices: true, ..wire };
        assert_eq!((devices.ms().as_str(), devices.singing().0), ("about 167 ms late", Grade::Bad));
        assert_eq!(Delay { out: 0.04, ..wire }.singing().0, Grade::Fair);
        assert_eq!(Delay { out: 0.18, ..wire }.singing().0, Grade::Bad);
        // Somebody has moved the takes the other way.
        assert_eq!(Delay { late: -0.2, ..wire }.ms(), "about 0 ms late");
    }

    #[test]
    fn gaps_count_for_more_than_the_load() {
        let d = |gaps| Delay { gaps, ..Default::default() };
        assert_eq!(d(0).pace(0.3).0, Grade::Good);
        assert_eq!(d(0).pace(0.8).0, Grade::Fair);
        assert_eq!(d(0).pace(1.2).0, Grade::Bad);
        assert_eq!(d(1).pace(0.3).0, Grade::Fair);
        assert_eq!(d(5).pace(0.3).0, Grade::Bad);
        assert_eq!([0, 1, 5].map(|n| d(n).work(0.3)), ["30% busy", "1 gap", "5 gaps"]);
    }
}
