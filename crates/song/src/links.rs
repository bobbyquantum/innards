//! Which knobs of a song a controller moves: a box with knobs and faders, or
//! those of a keyboard. A device keeps the links of its knobs, so that they
//! go where it goes; a track has those of its volume, pan and sends.

use serde::{Deserialize, Serialize};

use crate::model::{Target, Track, param_specs};

/// One knob or fader of a controller, by the numbers that it sends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Control {
    /// Name of the controller. Only looked at if several are connected.
    #[serde(default)]
    pub from: String,
    /// 0..=15
    pub channel: u8,
    /// Of the control change message, 0..=119: what is above are commands.
    pub number: u8,
    #[serde(default, skip_serializing_if = "Sends::is_usual")]
    pub sends: Sends,
}

/// How a control says where it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sends {
    /// Its place, in 128 steps.
    #[default]
    Place,
    /// Its place in 16384 steps: the rest comes with the number 32 higher.
    Fine,
    /// Steps of a knob without ends: up from 1, down from 127 or 65.
    Steps,
    /// The same, up from 65 and down from 63.
    StepsAround64,
    /// More than 0 when it is pressed, 0 when it is let go.
    Presses,
}

impl Sends {
    fn is_usual(&self) -> bool {
        *self == Sends::Place
    }
}

impl Control {
    fn is_possible(&self) -> bool {
        self.channel < 16 && self.number < if self.sends == Sends::Fine { 32 } else { 120 }
    }
}

impl Track {
    pub fn link(&self, target: &Target) -> Option<&Control> {
        match target {
            Target::Param { device, name } => self.devices().find(|d| d.id == *device)?.links.get(name),
            t => self.links.iter().find(|l| l.0 == *t).map(|l| &l.1),
        }
    }

    /// Every knob here that a controller moves.
    pub fn all_links(&self) -> impl Iterator<Item = (Target, &Control)> {
        let of = |d: &crate::Device, name: &String| Target::Param { device: d.id, name: name.clone() };
        let knobs = self.devices().flat_map(move |d| d.links.iter().map(move |(name, c)| (of(d, name), c)));
        self.links.iter().map(|(t, c)| (t.clone(), c)).chain(knobs)
    }

    /// A knob has one control at most; `None` forgets it.
    pub fn set_link(&mut self, target: &Target, control: Option<Control>) {
        match target {
            Target::Param { device, name } => {
                let Some(d) = self.instrument.iter_mut().chain(&mut self.inserts).find(|d| d.id == *device) else { return };
                match control {
                    Some(c) => drop(d.links.insert(name.clone(), c)),
                    None => drop(d.links.remove(name)),
                }
            }
            // Hands on a wheel are heard as they are.
            Target::Wheel | Target::Bend | Target::Pressure => {}
            t => {
                self.links.retain(|l| l.0 != *t);
                self.links.extend(control.map(|c| (t.clone(), c)));
            }
        }
    }

    /// Links to what isn't there do nothing but would come alive with the
    /// next thing in that place.
    pub(crate) fn repair_links(&mut self) {
        let sends = self.sends.len();
        self.links.retain(|(t, c)| c.is_possible() && matches!(t, Target::Gain | Target::Pan) | matches!(t, Target::Send(i) if *i < sends));
        for d in self.instrument.iter_mut().chain(&mut self.inserts).filter(|d| !d.links.is_empty()) {
            let specs = param_specs(&d.patch);
            d.links.retain(|name, c| c.is_possible() && specs.iter().any(|s| s.name == *name));
        }
    }

    /// The send at `i` is gone, and those after it moved up.
    pub(crate) fn unlink_send(&mut self, i: usize) {
        self.links.retain(|l| l.0 != Target::Send(i));
        for (t, _) in &mut self.links {
            if let Target::Send(k) = t
                && *k > i
            {
                *k -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Send;

    fn control(number: u8) -> Control {
        Control { from: "nano".into(), channel: 0, number, sends: Sends::Place }
    }

    #[test]
    fn links_go_with_their_sends() {
        let mut t = Track { sends: vec![Send { to: 9, gain_db: 0.0, pre: false }; 3], ..Default::default() };
        for i in 0..3 {
            t.set_link(&Target::Send(i), Some(control(20 + i as u8)));
        }
        t.set_link(&Target::Gain, Some(control(7)));
        t.set_link(&Target::Gain, Some(control(8)));
        t.remove_send(1);
        let all: Vec<_> = t.all_links().map(|(t, c)| (t, c.number)).collect();
        assert_eq!(all, [(Target::Send(0), 20), (Target::Send(1), 22), (Target::Gain, 8)]);
        // Nothing is there to be linked.
        t.links.push((Target::Send(9), control(1)));
        t.links.push((Target::Pan, control(123)));
        t.links.push((Target::Pan, Control { sends: Sends::Fine, ..control(40) }));
        t.repair_links();
        assert_eq!(t.links.len(), 3);
        t.set_link(&Target::Gain, None);
        assert_eq!(t.link(&Target::Gain), None);
    }

    #[test]
    fn songs_without_links_say_nothing_of_them() {
        let text = |t: &Track| ron::to_string(t).unwrap();
        let mut t = Track::default();
        assert!(!text(&t).contains("links"));
        t.set_link(&Target::Pan, Some(control(10)));
        let back: Track = ron::from_str(&text(&t)).unwrap();
        assert_eq!(back.link(&Target::Pan), Some(&control(10)));
    }
}
