//! Controllers that move knobs. Somebody chooses a knob and turns something
//! on the hardware, and from then on the one moves the other. The links are
//! in the song (`innards_song::links`); what comes from the hardware is in
//! the [`Hub`]. Moves go the way of all moves by hand (`moves.rs`), so that
//! they are heard over automation, recorded and undone like those.
//!
//! A knob doesn't jump to where the hardware happens to stand: it waits until
//! the hardware has come past it.

use std::collections::HashMap;
use std::sync::Arc;

use innards_engine::{Curve, ParamSpec};
use innards_song::{Control, Project, Sends, Target, Track};
use innards_ui::widgets::ValueRange;

use super::{Desk, id_of};
use super::moves::WHEEL_REST;
use crate::midi::{COMMANDS, Hub, PEDAL, Turned, WHEEL, Wire};
use crate::parts::{lanes, plate};

/// So close to its knob a control counts as meeting it, of the whole way:
/// somewhat more than one step of a control that has 128.
const NEAR: f32 = 1.5 / 127.0;
/// The same for one with 16384 steps.
const FINELY: f32 = 0.002;
/// How far one step of a knob without ends goes: a hundred for the whole way.
const STEP: f32 = 0.01;
/// Seconds for which a control that doesn't move its knob yet is shown.
const SHOWN: f32 = 4.0;

#[derive(Default)]
pub struct Links {
    /// Where the controllers' messages come in.
    pub hub: Arc<Hub>,
    learning: Option<Learning>,
    /// What is known of the hardware behind a link.
    ends: HashMap<(u64, Target), End>,
    /// What there was when the hub was last told of the links.
    told: Option<Told>,
    /// Seconds since a controller has moved a knob.
    quiet: f32,
    /// One without hardware, for pictures and tests.
    box_of_knobs: Option<Wire>,
}

#[derive(PartialEq)]
struct Told {
    song: u64,
    revision: u64,
    /// See [`Hub::wired`].
    wired: u64,
    there: Vec<String>,
}

/// Somebody has chosen a knob and is about to turn something.
struct Learning {
    track: u64,
    target: Target,
    song: u64,
    heard: Vec<Turned>,
    /// Seconds since the first and since the last message.
    since: f32,
    quiet: f32,
}

/// What a person who links a knob should do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hint {
    Turn,
    /// More is needed to tell what it is.
    GoOn,
    /// A button, perhaps one that stays down. Pressed again it would look
    /// like one that doesn't.
    Wait,
    /// A knob without ends that could be of two kinds.
    OtherWay,
    /// It speaks a dialect that isn't understood here (NRPN).
    Foreign,
}

/// The hardware's end of a link.
#[derive(Default)]
struct End {
    /// Where it stands, 0 to 1, once it has said so.
    at: Option<f32>,
    /// It has met its knob, and this is where it has put it since.
    gave: Option<f32>,
    /// The coarse and the fine part of its place. The coarse one is only said
    /// when it changes, and without it the other means nothing.
    parts: (Option<u8>, u8),
    /// The fine part is still to come.
    half: bool,
    /// Seconds since its last message.
    still: f32,
}

/// Hardware that hasn't met its knob yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Waiting {
    /// What the knob would be if it followed.
    pub value: f32,
    /// Which way to turn to meet it.
    pub up: bool,
}

/// How the values of a control spread over the way of a knob.
fn range_of(target: &Target, spec: &ParamSpec) -> ValueRange {
    match target {
        Target::Gain | Target::Send(_) => ValueRange::FADER,
        Target::Pan => ValueRange::BIPOLAR,
        _ => plate::controls::range(spec),
    }
}

/// Place 0 to 1 of a number up to `2 * mid - 1`. The one in the middle is the
/// middle, so that pan can be put there.
fn place(v: u16, mid: u16) -> f32 {
    let (v, mid) = (v as f32, mid as f32);
    if v <= mid { v / mid * 0.5 } else { 0.5 + (v - mid) / (mid - 1.0) * 0.5 }
}

/// Steps up or down that a knob without ends says it was turned by.
fn steps(sends: Sends, v: u8) -> i32 {
    let v = v as i32;
    match (sends, v) {
        (Sends::StepsAround64, _) => v - 64,
        (_, 0..64) => v,
        // Down is written in one of two ways, and nobody turns by 32 at once.
        (_, 64..96) => 64 - v,
        _ => v - 128,
    }
}

/// Is a message of `t` meant for this link?
fn is_for(c: &Control, t: &Turned, there: &[String]) -> bool {
    let fine = c.sends == Sends::Fine && t.number == c.number + 32;
    c.channel == t.channel && (c.number == t.number || fine) && answers(c, &t.from, there)
}

/// Another controller stands in for one that isn't there. Only its wheel and
/// its pedal don't: they are for playing.
fn answers(c: &Control, name: &str, there: &[String]) -> bool {
    c.from == name || c.from.is_empty() || (!there.contains(&c.from) && !matches!(c.number, WHEEL | PEDAL))
}

fn links(p: &Project) -> Vec<(u64, Target, Control)> {
    p.all_tracks().flat_map(|t| t.all_links().map(|(target, c)| (t.id, target, c.clone()))).collect()
}

impl Learning {
    /// What was turned, if that can be told already.
    fn learned(&self) -> Result<Control, Hint> {
        let mut groups: Vec<(&Turned, Vec<u8>)> = Vec::new();
        for t in &self.heard {
            match groups.iter_mut().find(|(g, _)| (&g.from, g.channel, g.number) == (&t.from, t.channel, t.number)) {
                Some((_, values)) => values.push(t.value),
                None => groups.push((t, vec![t.value])),
            }
        }
        if groups.iter().any(|(t, _)| matches!(t.number, 98 | 99)) {
            return Err(Hint::Foreign);
        }
        // Whatever else moved a little: this moved the most. Of equals, the first.
        let most = groups.iter().rev().max_by_key(|g| g.1.len());
        let Some((t, values)) = most else { return Err(Hint::Turn) };
        let control = |number, sends| Control { from: t.from.to_string(), channel: t.channel, number, sends };
        let has = |n: u8| groups.iter().any(|(g, _)| (&g.from, g.channel, g.number) == (&t.from, t.channel, n));
        // Two that belong together never come alone.
        match t.number {
            n @ 0..32 if has(n + 32) => return Ok(control(n, Sends::Fine)),
            n @ 32..64 if has(n - 32) => return Ok(control(n - 32, Sends::Fine)),
            _ => {}
        }
        let n = t.number;
        let long = self.since > 1.4;
        match values[..] {
            // Pressed and let go, or a pad.
            [v, 0, ..] if v >= 20 && values.chunks(2).all(|c| c[0] >= 20 && c.get(1).is_none_or(|v| *v == 0)) => {
                return Ok(control(n, Sends::Presses));
            }
            // A button that stays down until it is pressed again. One that is
            // only held would have come up by now.
            [0 | 127] if long => return Ok(control(n, Sends::Place)),
            [0 | 127] => return Err(Hint::Wait),
            _ if values.len() < 3 => return Err(Hint::GoOn),
            _ => {}
        }
        // A knob without ends says the same again and again, one with ends
        // never does.
        let same = values.windows(2).filter(|w| w[0] == w[1]).count();
        let all = |f: fn(u8) -> bool| values.iter().all(|v| f(*v));
        if same * 3 < values.len() - 1 {
            return Ok(control(n, Sends::Place));
        }
        if all(|v| matches!(v, 1..=20 | 108..=127 | 65..=84)) {
            if all(|v| matches!(v, 65..=84)) {
                return Err(Hint::OtherWay);
            }
            return Ok(control(n, Sends::Steps));
        }
        if all(|v| (44..=84).contains(&v) && v != 64) {
            return Ok(control(n, Sends::StepsAround64));
        }
        Ok(control(n, Sends::Place))
    }

    /// The hand has stopped, or has turned for long enough.
    fn is_enough(&self) -> bool {
        !self.heard.is_empty() && (self.quiet > 0.35 || self.since > 1.4)
    }
}

impl End {
    /// A message. Returns the place where its knob has to go, given the one
    /// where that is.
    fn hear(&mut self, c: &Control, v: u8, number: u8, knob: f32, spec: &ParamSpec, range: &ValueRange) -> Option<f32> {
        self.still = 0.0;
        match c.sends {
            Sends::Place => self.go(place(v as u16, 64), knob, NEAR, spec, range),
            Sends::Fine => {
                if number == c.number {
                    (self.parts.0, self.half) = (Some(v), true);
                } else {
                    (self.parts.1, self.half) = (v, false);
                }
                None
            }
            Sends::Steps | Sends::StepsAround64 => {
                let by = steps(c.sends, v) as f32;
                Some((knob + by * range.steps().map_or(STEP, |n| 1.0 / n.max(1) as f32)).clamp(0.0, 1.0))
            }
            // The next choice, and after the last one the first.
            Sends::Presses => (v > 0).then(|| match range.steps() {
                Some(n) if n > 1 => ((knob * n as f32).round() as usize + 1) as f32 % (n + 1) as f32 / n as f32,
                _ => (knob < 0.5) as u8 as f32,
            }),
        }
    }

    /// Both parts of the place have come, or the second one doesn't.
    fn settle(&mut self, knob: f32, spec: &ParamSpec, range: &ValueRange) -> Option<f32> {
        let at = place((self.parts.0? as u16) << 7 | self.parts.1 as u16, 8192);
        (self.at != Some(at)).then(|| self.go(at, knob, FINELY, spec, range))?
    }

    /// The hardware is at `at` now. Closer than `near` is close enough.
    fn go(&mut self, at: f32, knob: f32, near: f32, spec: &ParamSpec, range: &ValueRange) -> Option<f32> {
        let was = self.at.replace(at);
        if spec.curve == Curve::Switch {
            // On or off, but only when it goes from one half to the other.
            let on = at >= 0.5;
            return was.is_none_or(|w| (w >= 0.5) != on).then_some(on as u8 as f32);
        }
        // Somebody or something else has moved the knob: they are apart again.
        self.gave = self.gave.filter(|g| (g - knob).abs() < 1e-3);
        let near = range.steps().map_or(near, |n| near.max(0.51 / n.max(1) as f32));
        let passed = was.is_some_and(|w| (w - knob) * (at - knob) <= 0.0);
        if self.gave.is_none() && !passed && (at - knob).abs() > near {
            return None;
        }
        self.gave = Some(at);
        Some(at)
    }
}

impl Desk {
    /// Link this knob with whatever is turned next.
    pub fn learn(&mut self, track: u64, target: &Target) {
        // Where things stand is not heard meanwhile.
        self.links.ends.clear();
        let song = self.songs;
        self.links.learning = Some(Learning { track, target: target.clone(), song, heard: Vec::new(), since: 0.0, quiet: 0.0 });
    }

    /// The knob that waits for a link, and what to do about it.
    pub fn learning(&self) -> Option<(u64, &Target, Hint)> {
        let l = self.links.learning.as_ref()?;
        let hint = if l.is_enough() { l.learned().err().unwrap_or(Hint::Turn) } else { Hint::Turn };
        Some((l.track, &l.target, hint))
    }

    /// In plain words. Every track has a volume, so it takes the track's name.
    pub fn what_is_linked(&self, track: u64, target: &Target) -> String {
        let Some(t) = self.p.track(track) else { return String::new() };
        let (name, _) = lanes::target_name(&self.p, t, target);
        match target {
            Target::Param { .. } => name,
            Target::Send(_) => format!("{} {}", t.name, name.replacen('T', "t", 1)),
            _ => format!("{name} of {}", t.name),
        }
    }

    pub fn stop_learning(&mut self) {
        self.links.learning = None;
    }

    pub fn forget_link(&mut self, track: u64, target: &Target) {
        let what = self.what_is_linked(track, target);
        self.edit(&format!("Unlink “{what}”"), |p| {
            if let Some(t) = p.track_mut(track) {
                t.set_link(target, None);
            }
        });
        self.links.ends.remove(&(track, target.clone()));
    }

    /// Hardware that was just turned but hasn't met its knob yet.
    pub fn waiting(&self, t: &Track, target: &Target) -> Option<Waiting> {
        let end = self.links.ends.get(&(t.id, target.clone())).filter(|e| e.still < SHOWN)?;
        let (_, range, knob) = self.stand(t, target)?;
        let at = end.at.filter(|_| end.gave.is_none() && range.steps() != Some(1))?;
        t.link(target)?;
        Some(Waiting { value: range.value(at), up: at < knob })
    }

    /// A controller is moving something, or could any moment.
    pub fn is_turned(&self) -> bool {
        self.links.learning.is_some() || self.links.ends.values().any(|e| e.still < SHOWN)
    }

    /// Turn a knob on a controller that isn't there (pictures, tests).
    pub fn pretend_turn(&mut self, number: u8, value: u8) {
        let hub = &self.links.hub;
        let live = self.studio.live_sender();
        let wire = self.links.box_of_knobs.get_or_insert_with(|| hub.wire("Box of knobs"));
        wire.hear(&[0xb0, number, value], |e| {
            live.send(e);
        });
    }

    /// Controllers and keyboards that are connected.
    pub fn controllers(&self) -> Vec<String> {
        self.links.hub.names()
    }

    /// Where a knob is: as heard, whoever put it there.
    fn stand(&self, t: &Track, target: &Target) -> Option<(ParamSpec, ValueRange, f32)> {
        let spec = lanes::spec(t, target)?;
        let range = range_of(target, &spec);
        let v = lanes::moved(self, t, target).unwrap_or_else(|| lanes::resting(t, target, &spec));
        let at = range.position(v);
        Some((spec, range, at))
    }

    /// Once per frame: what was turned on controllers.
    pub(super) fn follow_controllers(&mut self, dt: f32) {
        // In this order: whoever sent these is counted, and who comes in after
        // the count is noticed in the next frame.
        let turned = self.links.hub.turned();
        let wired = self.links.hub.wired();
        let now = Told { song: self.songs, revision: self.history.revision, wired, there: self.links.hub.names() };
        // While a controller is away, it can be moved without anybody hearing.
        let same = |t: &Told| (t.song, t.wired, &t.there) == (now.song, now.wired, &now.there);
        if !self.links.told.as_ref().is_some_and(same) {
            self.links.ends.clear();
        }
        self.links.ends.values_mut().for_each(|e| e.still += dt);
        self.links.quiet += dt;
        if self.links.quiet > WHEEL_REST && self.history.open() == Some(gesture()) {
            self.history.seal();
        }
        if self.links.learning.is_some() {
            self.follow_learning(turned, dt);
        } else if !turned.is_empty() || self.links.ends.values().any(|e| e.half) {
            self.follow_turned(&turned, &now.there);
        }
        let now = Told { revision: self.history.revision, ..now };
        if self.links.told.as_ref() != Some(&now) {
            let all = links(&self.p);
            self.links.hub.take(|name| {
                let mine = all.iter().map(|l| &l.2).filter(|c| answers(c, name, &now.there));
                mine.flat_map(|c| [Some(c.number), (c.sends == Sends::Fine).then_some(c.number + 32)].into_iter().flatten().map(|n| (c.channel, n))).collect()
            });
            self.links.told = Some(now);
        }
    }

    fn follow_turned(&mut self, turned: &[Turned], there: &[String]) {
        let mut to = Vec::new();
        for (track, target, c) in links(&self.p) {
            let end = (track, target.clone());
            let half = self.links.ends.get(&end).is_some_and(|e| e.half);
            let mine: Vec<&Turned> = turned.iter().filter(|t| is_for(&c, t, there)).collect();
            if mine.is_empty() && !half {
                continue;
            }
            let Some((spec, range, mut knob)) = self.p.track(track).and_then(|t| self.stand(t, &target)) else { continue };
            let end = self.links.ends.entry(end).or_default();
            let mut new = None;
            for t in &mine {
                if let Some(at) = end.hear(&c, t.value, t.number, knob, &spec, &range) {
                    (new, knob) = (Some(at), at);
                }
            }
            // A coarse part waits a frame for the fine one.
            if c.sends == Sends::Fine && (!end.half || mine.is_empty()) {
                end.half = false;
                new = end.settle(knob, &spec, &range);
            }
            let Some(at) = new else { continue };
            let mut v = range.value(at);
            // Between two of 128 steps, 0 dB for example would be out of reach.
            let rest = range.position(spec.default);
            if c.sends == Sends::Place && (at - rest).abs() < 0.5 / 127.0 {
                v = spec.default;
            }
            end.gave = end.gave.map(|_| range.position(v));
            to.push((track, target, v));
        }
        if to.is_empty() {
            return;
        }
        self.links.quiet = 0.0;
        let name = match &to[..] {
            [(track, target, _)] => {
                let what = self.p.track(*track).map(|t| lanes::target_name(&self.p, t, target).0);
                format!("Change {}", what.unwrap_or_default().to_lowercase())
            }
            _ => "Turn knobs".into(),
        };
        // While a mouse holds something, both are one gesture.
        let key = self.history.open().unwrap_or(gesture());
        self.by_controller(&name, key, &to);
    }

    fn follow_learning(&mut self, turned: Vec<Turned>, dt: f32) {
        let Some(l) = &mut self.links.learning else { return };
        let gone = l.song != self.songs || self.p.track(l.track).is_none_or(|t| lanes::spec(t, &l.target).is_none());
        if gone {
            return self.stop_learning();
        }
        if !l.heard.is_empty() {
            l.since += dt;
            l.quiet += dt;
        }
        let new = turned.into_iter().filter(|t| t.number < COMMANDS);
        let before = l.heard.len();
        l.heard.extend(new);
        if l.heard.len() > before {
            l.quiet = 0.0;
        }
        if !l.is_enough() {
            return;
        }
        match l.learned() {
            Ok(c) => {
                let (track, target) = (l.track, l.target.clone());
                let last = l.heard.iter().rev().find(|t| t.number == c.number && t.channel == c.channel).map(|t| t.value);
                self.link(track, &target, c, last);
            }
            // It may be of any age: only the next messages count.
            Err(Hint::Foreign) if l.quiet > 1.0 => (l.heard, l.since) = (Vec::new(), 0.0),
            Err(_) => {}
        }
    }

    fn link(&mut self, track: u64, target: &Target, c: Control, last: Option<u8>) {
        self.links.learning = None;
        let what = self.what_is_linked(track, target);
        let others = links(&self.p).into_iter().filter(|(t, g, o)| (*t, g) != (track, target) && (&o.from, o.channel, o.number) == (&c.from, c.channel, c.number));
        let more = match others.count() {
            0 => "",
            1 => " It moves another knob as well.",
            _ => " It moves other knobs as well.",
        };
        // Said by the hardware already, so that it can tell where it passes.
        let at = last.filter(|_| c.sends == Sends::Place).map(|v| place(v as u16, 64));
        self.links.ends.insert((track, target.clone()), End { at, ..Default::default() });
        self.edit(&format!("Link “{what}” with a controller"), |p| {
            if let Some(t) = p.track_mut(track) {
                t.set_link(target, Some(c));
            }
        });
        self.notice(format!("“{what}” is linked.{more}"));
    }
}

/// All that controllers turn without a pause is one undo step.
fn gesture() -> u64 {
    id_of(&"turned by a controller")
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_engine::Event;
    use innards_song::Point;

    const FRAME: f32 = 1.0 / 60.0;

    struct Rig {
        d: Desk,
        /// The hardware.
        nano: Wire,
        track: u64,
        cutoff: Target,
        /// What still reached the engine.
        played: Vec<Event>,
    }

    /// A song whose instrument has a knob with a wide range, by its name.
    fn rig() -> Rig {
        let mut d = Desk::offline();
        d.open(crate::fixture::song(), None);
        let t = d.p.tracks.iter().find(|t| t.instrument.is_some()).unwrap();
        let (track, i) = (t.id, t.instrument.as_ref().unwrap());
        let even = |s: &&ParamSpec| matches!(s.curve, Curve::Linear | Curve::Log);
        let name = i.param_specs().iter().find(even).unwrap().name.clone();
        let cutoff = Target::Param { device: i.id, name };
        let nano = d.links.hub.wire("nano");
        let mut r = Rig { d, nano, track, cutoff, played: Vec::new() };
        r.wait(0.1);
        r
    }

    impl Rig {
        fn send(&mut self, msg: &[u8]) {
            self.nano.hear(msg, |e| self.played.push(e));
        }
        fn cc(&mut self, number: u8, value: u8) {
            self.send(&[0xb0, number, value]);
        }
        fn wait(&mut self, seconds: f32) {
            for _ in 0..(seconds / FRAME).ceil() as usize {
                self.d.run(FRAME);
                self.d.tick(FRAME);
            }
        }
        /// One value per frame.
        fn turn(&mut self, number: u8, values: impl IntoIterator<Item = u8>) {
            for v in values {
                self.cc(number, v);
                self.wait(FRAME);
            }
        }
        fn at(&self, target: &Target) -> f32 {
            self.d.stand(self.d.p.track(self.track).unwrap(), target).unwrap().2
        }
        fn learn(&mut self, target: &Target, number: u8, values: impl IntoIterator<Item = u8>) {
            self.d.learn(self.track, target);
            self.turn(number, values);
            self.wait(0.5);
        }
        fn link(&self, target: &Target) -> Option<Control> {
            self.d.p.track(self.track).unwrap().link(target).cloned()
        }
        fn put(&mut self, target: &Target, at: f32) {
            let v = {
                let t = self.d.p.track(self.track).unwrap();
                range_of(target, &lanes::spec(t, target).unwrap()).value(at)
            };
            let (track, target) = (self.track, target.clone());
            let Target::Param { device, name } = &target else {
                return self.d.edit("put", |p| match target {
                    Target::Gain => p.track_mut(track).unwrap().strip.gain_db = v,
                    _ => p.track_mut(track).unwrap().strip.pan = v,
                });
            };
            self.d.turn(*device, name, v);
            self.d.seal();
        }
    }

    #[test]
    fn a_knob_is_linked_and_picked_up_when_passed() {
        let mut r = rig();
        let knob = r.cutoff.clone();
        r.put(&knob, 0.6);
        let steps = r.d.history.top();
        r.learn(&knob, 21, 10..20);
        assert!(r.d.learning().is_none());
        assert_eq!(r.link(&knob), Some(Control { from: "nano".into(), channel: 0, number: 21, sends: Sends::Place }));
        assert_eq!(r.d.history.top(), steps + 1);
        // It is lower than the knob, which stays where it is.
        r.turn(21, 20..70);
        assert!((r.at(&knob) - 0.6).abs() < 1e-3, "{}", r.at(&knob));
        let w = r.d.waiting(r.d.p.track(r.track).unwrap(), &knob).unwrap();
        assert!(w.up);
        // In big steps past it, as fast hands do.
        r.turn(21, [72, 84]);
        assert!((r.at(&knob) - place(84, 64)).abs() < 1e-3);
        assert_eq!(r.d.waiting(r.d.p.track(r.track).unwrap(), &knob), None);
        r.turn(21, (0..=84).rev());
        assert_eq!(r.at(&knob), 0.0);
        r.turn(21, 1..=127);
        assert_eq!(r.at(&knob), 1.0);
        // All of that is one step to undo, and the link stays.
        r.wait(1.0);
        assert_eq!(r.d.history.top(), steps + 2);
        r.d.undo();
        r.wait(0.1);
        assert!((r.at(&knob) - 0.6).abs() < 1e-3);
        assert!(r.link(&knob).is_some());
        // Undo has taken the knob away from the hardware, which is far now.
        r.turn(21, [126, 125]);
        assert!((r.at(&knob) - 0.6).abs() < 1e-3);
    }

    #[test]
    fn a_mouse_takes_a_knob_away_from_its_controller() {
        let mut r = rig();
        r.put(&Target::Gain, 0.5);
        r.learn(&Target::Gain, 7, [60, 61, 62, 63, 64, 65]);
        r.turn(7, [64, 66, 70]);
        assert!((r.at(&Target::Gain) - place(70, 64)).abs() < 1e-3);
        r.wait(1.0);
        r.put(&Target::Gain, 0.2);
        r.turn(7, [71, 72]);
        assert!((r.at(&Target::Gain) - 0.2).abs() < 1e-3);
        r.turn(7, [40, 20]);
        assert!((r.at(&Target::Gain) - place(20, 64)).abs() < 1e-3);
        // 0 dB and the middle can be found again.
        r.turn(7, 0..=127);
        let zero = ValueRange::FADER.position(0.0);
        let near = (0..=127).min_by(|a, b| (place(*a, 64) - zero).abs().total_cmp(&(place(*b, 64) - zero).abs())).unwrap();
        r.turn(7, [near as u8]);
        r.turn(7, (near as u8..127).rev());
        assert_eq!(r.d.p.track(r.track).unwrap().strip.gain_db, 0.0);
        r.learn(&Target::Pan, 10, [70, 69, 68, 67]);
        r.turn(10, (64..68).rev());
        assert_eq!(r.d.p.track(r.track).unwrap().strip.pan, 0.0);
    }

    #[test]
    fn all_kinds_of_hardware_are_told_apart() {
        let kind = |all: &[(u8, u8)]| {
            let heard = all.iter().map(|(number, value)| Turned { from: "x".into(), channel: 2, number: *number, value: *value }).collect();
            let l = Learning { track: 1, target: Target::Gain, song: 0, heard, since: 0.5, quiet: 0.4 };
            l.learned().map(|c| (c.number, c.sends))
        };
        let of = |v: &[u8]| kind(&v.iter().map(|v| (20, *v)).collect::<Vec<_>>()).map(|k| k.1);
        assert_eq!(of(&[]), Err(Hint::Turn));
        assert_eq!(of(&[50]), Err(Hint::GoOn));
        assert_eq!(of(&[1]), Err(Hint::GoOn));
        assert_eq!(of(&[50, 52, 55]), Ok(Sends::Place));
        assert_eq!(of(&[3, 2, 1, 0]), Ok(Sends::Place));
        assert_eq!(of(&[124, 125, 126, 127]), Ok(Sends::Place));
        assert_eq!(of(&[62, 63, 64, 65, 66]), Ok(Sends::Place));
        assert_eq!(of(&[127, 0]), Ok(Sends::Presses));
        assert_eq!(of(&[84, 0, 99, 0]), Ok(Sends::Presses));
        assert_eq!(of(&[1, 1, 2, 1, 1]), Ok(Sends::Steps));
        assert_eq!(of(&[127, 127, 126, 127]), Ok(Sends::Steps));
        assert_eq!(of(&[65, 65, 66, 65]), Err(Hint::OtherWay));
        assert_eq!(of(&[65, 65, 65, 63, 63]), Ok(Sends::StepsAround64));
        assert_eq!(of(&[65, 65, 65, 1, 1]), Ok(Sends::Steps));
        assert_eq!(of(&[63, 63, 62]), Ok(Sends::StepsAround64));
        // Two parts of one place, whichever comes first or more often.
        assert_eq!(kind(&[(5, 40), (37, 3), (5, 40), (37, 90)]), Ok((5, Sends::Fine)));
        assert_eq!(kind(&[(5, 40), (37, 3), (37, 90), (37, 91)]), Ok((5, Sends::Fine)));
        // A neighbour that was touched, and a dialect.
        assert_eq!(kind(&[(30, 9), (20, 40), (20, 41), (20, 42), (30, 8)]), Ok((20, Sends::Place)));
        assert_eq!(kind(&[(99, 1), (98, 8), (6, 40), (38, 2)]), Err(Hint::Foreign));
        // A button that stays down says one thing only; that takes a while.
        let heard = vec![Turned { from: "x".into(), channel: 0, number: 9, value: 127 }];
        let l = |since| Learning { track: 1, target: Target::Gain, song: 0, heard: heard.clone(), since, quiet: since };
        assert_eq!(l(0.5).learned(), Err(Hint::Wait));
        assert_eq!(l(1.5).learned().unwrap().sends, Sends::Place);
    }

    #[test]
    fn knobs_without_ends_start_where_the_knob_is() {
        assert_eq!([1, 5, 127, 120, 65, 70].map(|v| steps(Sends::Steps, v)), [1, 5, -1, -8, -1, -6]);
        assert_eq!([65, 63, 70].map(|v| steps(Sends::StepsAround64, v)), [1, -1, 6]);
        let mut r = rig();
        let knob = r.cutoff.clone();
        r.put(&knob, 0.5);
        r.learn(&knob, 30, [1, 1, 1, 1]);
        assert_eq!(r.link(&knob).unwrap().sends, Sends::Steps);
        r.turn(30, [1; 10]);
        assert!((r.at(&knob) - 0.6).abs() < 2e-3, "{}", r.at(&knob));
        r.put(&knob, 0.3);
        r.turn(30, [127; 10]);
        assert!((r.at(&knob) - 0.2).abs() < 2e-3, "{}", r.at(&knob));
        // Many in one frame count, too.
        (0..30).for_each(|_| r.cc(30, 1));
        r.wait(FRAME);
        assert!((r.at(&knob) - 0.5).abs() < 2e-3, "{}", r.at(&knob));
    }

    #[test]
    fn two_parts_make_a_fine_knob() {
        let mut r = rig();
        let knob = r.cutoff.clone();
        r.put(&knob, 0.5);
        r.d.learn(r.track, &knob);
        for v in (8000..8100).step_by(9) {
            r.cc(5, (v >> 7) as u8);
            r.cc(37, (v & 127) as u8);
            r.wait(FRAME);
        }
        r.wait(0.5);
        assert_eq!(r.link(&knob).unwrap().sends, Sends::Fine);
        let mut last = 0.5;
        // The two parts may come in different frames: nothing leaps.
        for v in (8100..9500).step_by(7) {
            r.cc(5, (v >> 7) as u8);
            if v % 2 == 0 {
                r.wait(FRAME);
            }
            r.cc(37, (v & 127) as u8);
            r.wait(FRAME);
            let now = r.at(&knob);
            assert!(now >= last - 0.0021 && now - last < 0.012, "{last} {now}");
            last = now;
        }
        assert!((last - place(9493, 8192)).abs() < 1e-3, "{last}");
    }

    #[test]
    fn buttons_switch() {
        let mut r = rig();
        r.d.p.set_instrument(r.track, &innards_devices::patch("chip").unwrap());
        let i = r.d.p.track(r.track).unwrap().instrument.clone().unwrap();
        let s = i.param_specs().into_iter().find(|s| s.curve == Curve::Steps && s.max - s.min >= 2.0).unwrap();
        let choice = Target::Param { device: i.id, name: s.name.clone() };
        r.put(&choice, 0.0);
        r.learn(&choice, 40, [127, 0]);
        assert_eq!(r.link(&choice).unwrap().sends, Sends::Presses);
        let n = (s.max - s.min) as usize;
        let mut seen = Vec::new();
        for _ in 0..=n {
            r.turn(40, [127, 0]);
            seen.push((r.at(&choice) * n as f32).round() as usize);
        }
        // Every choice once, and back to the first.
        assert_eq!(seen, (1..=n).chain([0]).collect::<Vec<_>>());
        // A knob that is a switch goes over in the middle, and only there.
        let s = ParamSpec::switch("on", false);
        let (range, mut e) = (range_of(&choice, &s), End::default());
        let mut go = |at, knob| e.go(at, knob, NEAR, &s, &range);
        assert_eq!([go(0.1, 1.0), go(0.4, 0.0), go(0.6, 0.0), go(0.9, 0.0), go(0.2, 1.0)], [Some(0.0), None, Some(1.0), None, Some(0.0)]);
    }

    #[test]
    fn turning_is_recorded_as_automation() {
        let mut r = rig();
        r.put(&Target::Gain, 0.5);
        r.learn(&Target::Gain, 7, [60, 61, 62, 63, 64]);
        r.wait(1.0);
        r.d.record();
        r.wait(0.5);
        let from = r.d.now();
        assert!(r.d.is_writing());
        let steps = r.d.history.top();
        r.turn(7, 65..=110);
        let to = r.d.now();
        r.wait(1.2);
        r.turn(7, (90..110).rev());
        r.wait(1.2);
        r.d.toggle_play();
        r.wait(0.2);
        let t = r.d.p.track(r.track).unwrap();
        let l = t.lane(&Target::Gain).expect("a lane");
        let s = lanes::spec(t, &Target::Gain).unwrap();
        let at = |tick: f64| ValueRange::FADER.position(s.from_unit(lanes::position(&l.points, &s, tick).unwrap()));
        assert!(at(from + 30.0) < 0.56, "{}", at(from + 30.0));
        assert!((at(to + 20.0) - place(110, 64)).abs() < 0.02, "{}", at(to + 20.0));
        assert_eq!(r.d.history.top(), steps + 1);
        r.d.undo();
        assert!(r.d.p.track(r.track).unwrap().lane(&Target::Gain).is_none());
    }

    #[test]
    fn a_curve_waits_until_the_hand_is_gone() {
        let mut r = rig();
        r.learn(&Target::Gain, 7, [60, 61, 62, 63]);
        let end = r.d.p.bar() * 64;
        let quiet = ValueRange::FADER.value(0.4);
        r.d.edit("curve", |p| {
            p.track_mut(r.track).unwrap().lane_mut(Target::Gain).points = vec![Point::new(0.0, quiet), Point::new(end as f64, quiet + 0.1)];
        });
        r.d.toggle_play();
        r.wait(0.2);
        // From above to where the curve is, and past it.
        r.turn(7, (30..60).rev());
        let heard = |r: &Rig| ValueRange::FADER.position(20.0 * r.d.level(r.track).gain.log10());
        r.wait(0.1);
        assert!((heard(&r) - place(30, 64)).abs() < 0.02, "{}", heard(&r));
        r.wait(1.5);
        assert!((heard(&r) - 0.4).abs() < 0.02, "{}", heard(&r));
        // The curve has taken it away: from 30 it must be met again.
        r.turn(7, [31, 32]);
        r.wait(0.1);
        assert!((heard(&r) - 0.4).abs() < 0.02, "{}", heard(&r));
    }

    #[test]
    fn wheel_and_pedal_mean_what_they_did_until_they_are_linked() {
        let mut r = rig();
        r.turn(1, [10, 20]);
        assert_eq!(r.played.len(), 2);
        let knob = r.cutoff.clone();
        r.learn(&knob, 1, [30, 40, 50]);
        r.turn(1, [55]);
        // One 0 for what the wheel had left behind.
        assert_eq!(r.played.last(), Some(&Event::ModWheel(0.0)));
        let n = r.played.len();
        r.turn(1, [60, 70]);
        assert_eq!(r.played.len(), n);
        r.d.undo();
        r.d.undo();
        r.wait(0.1);
        assert_eq!(r.link(&knob), None);
        r.turn(1, [80]);
        assert_eq!(r.played.last(), Some(&Event::ModWheel(80.0 / 127.0)));
    }

    #[test]
    fn links_are_saved_and_outlive_their_controller() {
        let mut r = rig();
        let knob = r.cutoff.clone();
        r.put(&knob, 0.5);
        r.learn(&knob, 21, [60, 61, 62, 63]);
        r.learn(&Target::Pan, 22, [60, 61, 62, 63]);
        let dir = std::env::temp_dir().join(format!("innards-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        innards_song::file::save(&r.d.p, &dir).unwrap();
        let p = innards_song::file::load(&dir, |_| None).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        r.d.open(p, None);
        r.nano = r.d.links.hub.wire("another");
        r.wait(0.1);
        r.turn(21, [60, 70, 90]);
        assert!((r.at(&knob) - place(90, 64)).abs() < 1e-3);
        // With the right one there, too, the other one is something else.
        let nano = r.d.links.hub.wire("nano");
        r.wait(0.1);
        r.turn(21, [91, 100]);
        assert!((r.at(&knob) - place(90, 64)).abs() < 1e-3);
        r.nano = nano;
        r.turn(21, [89, 95]);
        assert!((r.at(&knob) - place(95, 64)).abs() < 1e-3);
        // Copies come along with their links, and removed ones are gone.
        let copy = r.d.edit("copy", |p| crate::views::arrange::ops::duplicate_track(p, r.track)).unwrap();
        r.turn(21, [80]);
        let all = links(&r.d.p);
        assert_eq!(all.iter().filter(|l| l.0 == copy).count(), 2);
        r.d.edit("remove", |p| p.track_mut(r.track).unwrap().instrument = None);
        r.turn(21, [70]);
        assert_eq!(links(&r.d.p).iter().filter(|l| l.0 == r.track).count(), 1);
    }

    #[test]
    fn a_controller_that_was_away_has_to_meet_its_knob_again() {
        // Gone for a while, and gone and back between two frames.
        for seconds in [0.1, 0.0] {
            let mut r = rig();
            r.put(&Target::Gain, 0.5);
            r.learn(&Target::Gain, 7, [60, 61, 62, 63, 64]);
            r.learn(&Target::Pan, 1, [60, 61, 62, 63, 64]);
            r.turn(7, (30..64).rev());
            r.turn(1, [64, 65]);
            let at = place(30, 64);
            assert!((r.at(&Target::Gain) - at).abs() < 1e-3);
            r.nano = Arc::new(Hub::default()).wire("nothing");
            r.wait(seconds);
            // It was moved meanwhile, and speaks before the next frame.
            r.nano = r.d.links.hub.wire("nano");
            r.turn(7, [126, 125]);
            assert!((r.at(&Target::Gain) - at).abs() < 1e-3, "{}", r.at(&Target::Gain));
            // What is linked still is, and doesn't mean the wheel as well.
            r.played.clear();
            r.turn(1, [66, 67]);
            assert_eq!(r.played, []);
            r.turn(7, [80, 20]);
            assert!((r.at(&Target::Gain) - place(20, 64)).abs() < 1e-3);
        }
    }

    #[test]
    fn a_fine_part_alone_is_no_place() {
        let mut r = rig();
        r.put(&Target::Gain, 0.3);
        r.d.learn(r.track, &Target::Gain);
        for v in 0..6 {
            r.cc(5, 90);
            r.cc(37, v);
            r.wait(FRAME);
        }
        r.wait(0.5);
        assert_eq!(r.link(&Target::Gain).unwrap().sends, Sends::Fine);
        // It leaves out the coarse part for as long as that is the same.
        r.turn(37, [7, 8]);
        assert_eq!(r.d.waiting(r.d.p.track(r.track).unwrap(), &Target::Gain), None);
        r.cc(5, 91);
        r.cc(37, 0);
        r.wait(0.1);
        assert!((r.at(&Target::Gain) - 0.3).abs() < 1e-3, "{}", r.at(&Target::Gain));
        assert!(!r.d.waiting(r.d.p.track(r.track).unwrap(), &Target::Gain).unwrap().up);
    }

    #[test]
    fn wheel_and_pedal_of_a_stranger_are_its_own() {
        let mut r = rig();
        r.learn(&Target::Gain, 1, [60, 61, 62, 63, 64]);
        r.learn(&Target::Pan, 64, [60, 61, 62, 63, 64]);
        let (gain, pan) = (r.at(&Target::Gain), r.at(&Target::Pan));
        r.nano = r.d.links.hub.wire("a keyboard");
        r.wait(0.1);
        r.played.clear();
        r.turn(1, [0, 127]);
        assert_eq!(r.played, [Event::ModWheel(0.0), Event::ModWheel(1.0)]);
        r.send(&[0x90, 60, 100]);
        r.turn(64, [0, 127]);
        r.send(&[0x80, 60, 0]);
        assert_eq!(r.played.len(), 3, "the pedal holds the note");
        assert_eq!((r.at(&Target::Gain), r.at(&Target::Pan)), (gain, pan));
    }

    #[test]
    fn waiting_for_a_controller_can_end_in_many_ways() {
        let mut r = rig();
        let knob = r.cutoff.clone();
        r.d.learn(r.track, &knob);
        r.turn(98, [1, 2, 3]);
        r.wait(0.5);
        assert_eq!(r.d.learning().unwrap().2, Hint::Foreign);
        r.wait(1.0);
        r.turn(25, [1, 2, 3]);
        r.wait(0.5);
        assert_eq!(r.link(&knob).unwrap().number, 25);
        let steps = r.d.history.top();
        r.d.learn(r.track, &knob);
        // Commands are no knobs, and nothing is not enough.
        r.turn(123, [0, 0, 0, 0]);
        r.wait(2.0);
        assert!(r.d.learning().is_some());
        r.d.stop_learning();
        r.turn(26, [1, 2, 3]);
        r.wait(0.5);
        assert_eq!(r.link(&knob).unwrap().number, 25);
        r.d.learn(r.track, &knob);
        r.d.edit("remove", |p| p.track_mut(r.track).unwrap().instrument = None);
        r.wait(0.1);
        assert!(r.d.learning().is_none());
        r.d.learn(r.track, &Target::Pan);
        r.d.open(crate::fixture::song(), None);
        r.wait(0.1);
        assert!(r.d.learning().is_none());
        assert!(r.d.history.top() > steps);
    }
}
