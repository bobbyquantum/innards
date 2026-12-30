//! What a keyboard says in MIDI, read as what instruments understand. For
//! innards itself, and for its instruments inside other programs.

use innards_engine::Event;

pub const WHEEL: u8 = 1;
pub const PEDAL: u8 = 64;

/// The sustain pedal: while it is down, keys that are let go sound on.
#[derive(Default)]
pub struct Pedal {
    down: bool,
    /// Keys let go meanwhile, one bit each.
    waiting: u128,
    /// Keys that sound, whether held or only by the pedal.
    sounding: u128,
    bent: bool,
    swaying: bool,
    pressed: bool,
}

impl Pedal {
    pub fn follow(&mut self, msg: &[u8], mut send: impl FnMut(Event)) {
        if let [s, 64, v] = *msg
            && s & 0xf0 == 0xb0
        {
            self.down = v >= 64;
            if !self.down {
                let keys = std::mem::take(&mut self.waiting);
                self.sounding &= !keys;
                (0..128).filter(|k| keys >> k & 1 == 1).for_each(|k| send(Event::off(k)));
            }
            return;
        }
        let Some(ev) = parse(msg) else { return };
        match ev {
            Event::NoteOff { key } if self.down => {
                self.waiting |= 1 << (key & 127);
                return;
            }
            Event::NoteOff { key } => self.sounding &= !(1 << (key & 127)),
            Event::NoteOn { key, .. } => {
                self.waiting &= !(1 << (key & 127));
                self.sounding |= 1 << (key & 127);
            }
            Event::AllNotesOff => (self.waiting, self.sounding) = (0, 0),
            Event::Bend(x) => self.bent = x != 0.0,
            Event::ModWheel(x) => self.swaying = x != 0.0,
            Event::Pressure(x) => self.pressed = x != 0.0,
        }
        send(ev);
    }

    /// The keyboard is gone: nobody will let go of its keys any more.
    pub fn let_go(&mut self, mut send: impl FnMut(Event)) {
        let was = std::mem::take(self);
        (0..128).filter(|k| was.sounding >> k & 1 == 1).for_each(|k| send(Event::off(k)));
        if was.bent {
            send(Event::Bend(0.0));
        }
        if was.swaying {
            send(Event::ModWheel(0.0));
        }
        if was.pressed {
            send(Event::Pressure(0.0));
        }
    }
}

impl Pedal {
    /// This control is something else from now on: what it held is let go.
    pub fn lose(&mut self, number: u8, mut send: impl FnMut(Event)) {
        if number == PEDAL && self.down {
            self.follow(&[0xb0, PEDAL, 0], send);
        } else if number == WHEEL && std::mem::take(&mut self.swaying) {
            send(Event::ModWheel(0.0));
        }
    }
}

fn parse(msg: &[u8]) -> Option<Event> {
    let unit = |v: u8| v as f32 / 127.0;
    Some(match *msg {
        [s, k, 0] if s & 0xf0 == 0x90 => Event::off(k),
        [s, k, v] if s & 0xf0 == 0x90 => Event::on(k, unit(v)),
        [s, k, _] if s & 0xf0 == 0x80 => Event::off(k),
        [s, 1, v] if s & 0xf0 == 0xb0 => Event::ModWheel(unit(v)),
        [s, 120 | 123, _] if s & 0xf0 == 0xb0 => Event::AllNotesOff,
        [s, v] if s & 0xf0 == 0xd0 => Event::Pressure(unit(v)),
        [s, lo, hi] if s & 0xf0 == 0xe0 => {
            let v = (hi as i32) << 7 | lo as i32;
            Event::Bend((v - 8192) as f32 / 8192.0 * 2.0)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midi_messages() {
        assert_eq!(parse(&[0x93, 60, 127]), Some(Event::on(60, 1.0)));
        assert_eq!(parse(&[0x90, 60, 0]), Some(Event::off(60)));
        assert_eq!(parse(&[0xe0, 0, 64]), Some(Event::Bend(0.0)));
        assert_eq!(parse(&[0xf8]), None);
    }

    #[test]
    fn the_pedal_holds_notes() {
        let (mut p, mut out) = (Pedal::default(), Vec::new());
        let mut send = |m: &[u8]| {
            p.follow(m, |e| out.push(e));
            std::mem::take(&mut out)
        };
        send(&[0x90, 60, 100]);
        assert_eq!(send(&[0xb0, 64, 127]), []);
        send(&[0x90, 64, 100]);
        assert_eq!(send(&[0x80, 60, 0]), []);
        assert_eq!(send(&[0x90, 64, 0]), []);
        // Struck again and held: this one isn't let go by the pedal.
        assert_eq!(send(&[0x90, 64, 127]), [Event::on(64, 1.0)]);
        assert_eq!(send(&[0xb0, 64, 0]), [Event::off(60)]);
        assert_eq!(send(&[0x80, 64, 0]), [Event::off(64)]);
    }
}
