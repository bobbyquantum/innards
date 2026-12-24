//! Places in a song that are kept at hand: the pins at the bottom of the bar
//! that shows how deep one is.

use serde::{Deserialize, Serialize};

use innards_engine::{NodeId, patch_at};

use crate::model::Project;

/// More than anybody finds their way in.
pub const MOST_PINS: usize = 32;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Pin {
    Mixer,
    /// All devices of a track.
    Track(u64),
    Clip(u64),
    /// Inside a device: its wiring, or that of a part in it.
    Wiring { device: u64, path: Vec<NodeId> },
    Circuit { device: u64, path: Vec<NodeId>, node: NodeId },
    /// The sounds on the keys of a sampler.
    Keys { device: u64, path: Vec<NodeId>, node: NodeId },
    Sample(String),
}

impl Project {
    /// Is there something at the other end of a pin? Undo can bring back what
    /// was deleted, so that a pin that leads nowhere is only not shown.
    pub fn leads_somewhere(&self, pin: &Pin) -> bool {
        let patch = |device: &u64, path: &[NodeId]| self.device(*device).and_then(|d| patch_at(&d.1.patch, path).cloned());
        match pin {
            Pin::Mixer => true,
            Pin::Track(t) => self.track(*t).is_some(),
            Pin::Clip(c) => self.clip(*c).is_some(),
            Pin::Wiring { device, path } => patch(device, path).is_some(),
            Pin::Circuit { device, path, node } | Pin::Keys { device, path, node } => {
                patch(device, path).is_some_and(|p| p.node(*node).is_some())
            }
            // It may be on a disk that is away.
            Pin::Sample(s) => self.samples.get(s).is_some() || self.missing.iter().any(|d| d.name == *s),
        }
    }

    /// Let go of pins that lead nowhere, and of doubles.
    pub(crate) fn repair_pins(&mut self) {
        let mut good: Vec<Pin> = Vec::new();
        for pin in std::mem::take(&mut self.pins) {
            if good.len() < MOST_PINS && !good.contains(&pin) && self.leads_somewhere(&pin) {
                good.push(pin);
            }
        }
        self.pins = good;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TrackKind;

    #[test]
    fn pins_that_lead_nowhere_go_when_a_song_is_opened() {
        let mut p = Project::default();
        let t = p.add_track("Bass", TrackKind::Instrument, 0.1);
        let keep = [Pin::Track(t), Pin::Mixer];
        p.pins = vec![Pin::Track(t), Pin::Track(999), Pin::Mixer, Pin::Clip(5), Pin::Track(t), Pin::Sample("no".into())];
        p.pins.push(Pin::Wiring { device: 7, path: vec![] });
        p.repair_pins();
        assert_eq!(p.pins, keep);
        p.pins = vec![Pin::Mixer; 1000];
        p.repair_pins();
        assert_eq!(p.pins, [Pin::Mixer]);
    }
}
