//! What keyboards and controllers say, whoever brings it here: the system
//! (`audio.rs`) or a page (`audio_web.rs`). Notes, pedal and wheels go straight
//! to the engine. Knobs and faders wait in the [`Hub`] for the desk, which
//! moves what they are linked with; what is linked loses the meaning it had.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use crossbeam_queue::ArrayQueue;
use innards_song::Event;

/// What was plugged in or out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plugs {
    /// All inputs that are connected now.
    pub names: Vec<String>,
    pub came: Vec<String>,
    pub gone: Vec<String>,
}

/// A knob, fader, button or pedal was moved: a control change message.
#[derive(Clone, Debug, PartialEq)]
pub struct Turned {
    /// Name of the controller.
    pub from: Arc<str>,
    pub channel: u8,
    pub number: u8,
    pub value: u8,
}

/// Numbers from here on are commands, such as “all notes off”.
pub const COMMANDS: u8 = 120;
pub const WHEEL: u8 = 1;
pub const PEDAL: u8 = 64;

/// The controls of one controller that are linked, a bit for each of 128 on
/// 16 channels. Read for every message, so it must not make anyone wait.
#[derive(Default)]
struct Taken([AtomicU64; 32]);

impl Taken {
    fn bit(channel: u8, number: u8) -> (usize, u64) {
        let n = (channel & 15) as usize * 128 + (number & 127) as usize;
        (n / 64, 1 << (n % 64))
    }
    fn has(&self, channel: u8, number: u8) -> bool {
        let (i, bit) = Self::bit(channel, number);
        self.0[i].load(Ordering::Relaxed) & bit != 0
    }
}

/// Where controllers and the desk meet.
pub struct Hub {
    turned: ArrayQueue<Turned>,
    /// Of those that are connected, by name. Two of the same name are one.
    taken: Mutex<HashMap<String, Weak<Taken>>>,
    /// How often something was connected.
    wired: AtomicU64,
}

impl Default for Hub {
    fn default() -> Self {
        // More than anyone can turn between two frames.
        Self { turned: ArrayQueue::new(4096), taken: Mutex::default(), wired: AtomicU64::new(0) }
    }
}

impl Hub {
    /// For a controller that has just been connected.
    pub fn wire(self: &Arc<Self>, name: &str) -> Wire {
        let mut all = self.taken.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, t| t.strong_count() > 0);
        self.wired.fetch_add(1, Ordering::Relaxed);
        let known = all.get(name).and_then(Weak::upgrade);
        let taken = known.unwrap_or_else(|| {
            let new = Arc::<Taken>::default();
            all.insert(name.into(), Arc::downgrade(&new));
            new
        });
        Wire { name: name.into(), hub: self.clone(), taken, pedal: Pedal::default() }
    }

    /// Another number whenever something was connected since, even if that has
    /// the name of what was there before.
    pub fn wired(&self) -> u64 {
        self.wired.load(Ordering::Relaxed)
    }

    /// Who is connected, in no particular order.
    pub fn names(&self) -> Vec<String> {
        let all = self.taken.lock().unwrap_or_else(PoisonError::into_inner);
        all.iter().filter(|(_, t)| t.strong_count() > 0).map(|(name, _)| name.clone()).collect()
    }

    /// What was turned since the last call.
    pub fn turned(&self) -> Vec<Turned> {
        std::iter::from_fn(|| self.turned.pop()).collect()
    }

    /// Which controls are linked: for a controller of this name, (channel,
    /// number). They don't mean anything else any more.
    pub fn take(&self, linked: impl Fn(&str) -> Vec<(u8, u8)>) {
        for (name, taken) in self.taken.lock().unwrap_or_else(PoisonError::into_inner).iter() {
            let Some(taken) = taken.upgrade() else { continue };
            let mut bits = [0; 32];
            for (channel, number) in linked(name) {
                let (i, bit) = Taken::bit(channel, number);
                bits[i] |= bit;
            }
            taken.0.iter().zip(bits).for_each(|(a, b)| a.store(b, Ordering::Relaxed));
        }
    }
}

/// One input, with what it holds.
pub struct Wire {
    name: Arc<str>,
    hub: Arc<Hub>,
    taken: Arc<Taken>,
    pedal: Pedal,
}

impl Wire {
    /// One message, as it arrives.
    pub fn hear(&mut self, msg: &[u8], send: impl FnMut(Event)) {
        if let [s @ 0xb0..=0xbf, number @ 0..COMMANDS, value] = *msg {
            let channel = s & 0x0f;
            self.hub.turned.force_push(Turned { from: self.name.clone(), channel, number, value: value & 0x7f });
            if self.taken.has(channel, number) {
                return self.pedal.lose(number, send);
            }
        }
        self.pedal.follow(msg, send);
    }

    pub fn let_go(&mut self, send: impl FnMut(Event)) {
        self.pedal.let_go(send);
    }
}

/// Whether keyboards can be used here. On a computer they just can; a page
/// has to ask its browser first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Access {
    On,
    /// Nobody has asked yet.
    #[default]
    Off,
    /// The browser is asking the user.
    Asking,
    Refused,
    /// This browser has no such thing.
    Missing,
}

/// The inputs of a page, which tells by id what there is and what they say.
pub struct Sockets {
    hub: Arc<Hub>,
    wires: Vec<(String, Wire)>,
}

impl Sockets {
    pub fn new(hub: Arc<Hub>) -> Self {
        Self { hub, wires: Vec::new() }
    }

    /// These are connected now, by id and name. Keys of those that have gone
    /// are let go.
    pub fn look(&mut self, there: &[(String, String)], mut send: impl FnMut(Event)) -> Plugs {
        let mut plugs = Plugs::default();
        self.wires.retain_mut(|(id, wire)| {
            let stays = there.iter().any(|t| t.0 == *id);
            if !stays {
                wire.let_go(&mut send);
                plugs.gone.push(wire.name.to_string());
            }
            stays
        });
        for (id, name) in there {
            if self.wires.iter().all(|w| w.0 != *id) {
                self.wires.push((id.clone(), self.hub.wire(name)));
                plugs.came.push(name.clone());
            }
        }
        plugs.names = self.wires.iter().map(|w| w.1.name.to_string()).collect();
        plugs
    }

    pub fn hear(&mut self, id: &str, msg: &[u8], send: impl FnMut(Event)) {
        if let Some((_, wire)) = self.wires.iter_mut().find(|w| w.0 == id) {
            wire.hear(msg, send);
        }
    }
}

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
    fn lose(&mut self, number: u8, mut send: impl FnMut(Event)) {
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

    #[test]
    fn a_page_plugs_and_unplugs() {
        let hub = Arc::new(Hub::default());
        let mut s = Sockets::new(hub.clone());
        let port = |id: &str, name: &str| (id.to_string(), name.to_string());
        let (keys, box_) = (port("1", "Keys"), port("2", "Box"));
        assert_eq!(s.look(&[], |_| {}), Plugs::default());
        assert_eq!(s.look(&[keys.clone(), box_.clone()], |_| {}).came, ["Keys", "Box"]);
        assert_eq!(s.look(&[keys.clone(), box_.clone()], |_| {}).came, [""; 0]);
        let mut out = Vec::new();
        s.hear("1", &[0x90, 60, 127], |e| out.push(e));
        s.hear("2", &[0xb0, 21, 5], |e| out.push(e));
        s.hear("3", &[0x90, 61, 127], |e| out.push(e));
        let plugs = s.look(&[box_], |e| out.push(e));
        assert_eq!((&plugs.gone[..], &plugs.names[..]), (&["Keys".to_string()][..], &["Box".to_string()][..]));
        assert_eq!(out, [Event::on(60, 1.0), Event::off(60)]);
        assert_eq!(hub.names(), ["Box"]);
        assert_eq!(hub.turned()[0].number, 21);
    }

    #[test]
    fn what_is_linked_means_nothing_else() {
        let hub = Arc::new(Hub::default());
        let (mut a, mut b) = (hub.wire("a"), hub.wire("b"));
        fn say(w: &mut Wire, msg: [u8; 3]) -> Vec<Event> {
            let mut out = Vec::new();
            w.hear(&msg, |e| out.push(e));
            out
        }
        assert_eq!(say(&mut a, [0xb0, 1, 127]), [Event::ModWheel(1.0)]);
        say(&mut a, [0xb0, 64, 127]);
        say(&mut a, [0x90, 60, 100]);
        say(&mut a, [0x80, 60, 0]);
        hub.take(|name| if name == "a" { vec![(0, 1), (0, 64), (3, 74)] } else { vec![] });
        // The pedal was down and the wheel up when they were taken.
        assert_eq!(say(&mut a, [0xb0, 64, 120]), [Event::off(60)]);
        assert_eq!(say(&mut a, [0xb0, 1, 126]), [Event::ModWheel(0.0)]);
        assert_eq!(say(&mut a, [0xb0, 1, 125]), []);
        say(&mut a, [0x90, 62, 100]);
        assert_eq!(say(&mut a, [0x80, 62, 0]), [Event::off(62)]);
        // The same numbers elsewhere stay what they are.
        assert_eq!(say(&mut a, [0xb1, 1, 0]), [Event::ModWheel(0.0)]);
        assert_eq!(say(&mut b, [0xb0, 1, 0]), [Event::ModWheel(0.0)]);
        assert_eq!(say(&mut b, [0xb0, 123, 0]), [Event::AllNotesOff]);
        // The desk hears of all but commands.
        let numbers: Vec<_> = hub.turned().iter().map(|t| (t.from.to_string(), t.channel, t.number, t.value)).collect();
        assert_eq!(numbers.len(), 7);
        assert_eq!(numbers[6], ("b".into(), 0, 1, 0));
        assert!(hub.turned().is_empty());
        hub.take(|_| Vec::new());
        assert_eq!(say(&mut a, [0xb0, 1, 127]), [Event::ModWheel(1.0)]);
    }
}
