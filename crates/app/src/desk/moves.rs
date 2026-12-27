//! Hands on knobs while the song runs. Whoever holds an automated knob is
//! heard until letting go, and can then have it stay so; during a recording the move is written into the
//! knob's lane, in place of what was there for as long as it is held.

use std::collections::BTreeMap;
use std::sync::Arc;

use innards_engine::Event;
use innards_song::{PPQ, Point, Project, Target, Tick, Track};

use super::Desk;
use crate::parts::lanes;
use crate::take;
use crate::views::arrange::ops;

/// Seconds without news after which a wheel counts as let go: nobody says so.
pub(super) const WHEEL_REST: f32 = 0.8;
/// Seconds without a button or news after which a hand must have gone: scrolled,
/// and the view was left before it could say that it is over.
const GONE: f32 = 1.0;
/// More knobs of a device than this at once is a preset, not a hand.
const FINGERS: usize = 3;
/// A leap forward by more than this is a place of its own.
const LEAP: Tick = 2 * PPQ;

#[derive(Default)]
pub struct Moves {
    held: Vec<Held>,
    /// The undo step that the recording's moves are in.
    step: Option<u64>,
    /// Lanes made during this recording: what a hand leaves behind stays.
    fresh: Vec<(u64, Target)>,
    /// What was moved during this recording, in plain words.
    names: Vec<String>,
    /// What was let go of last, and moves with its curves again.
    back: Vec<(u64, Target)>,
    /// The user has yet to hear of that.
    untold: bool,
}

struct Held {
    track: u64,
    target: Target,
    value: f32,
    /// How it stood before.
    rest: f32,
    /// Seconds until a wheel counts as let go.
    left: Option<f32>,
    /// Seconds since the last news.
    still: f32,
    /// What is being written.
    stroke: Option<Stroke>,
}

struct Stroke {
    /// The lane without it.
    base: Vec<Point>,
    /// It was switched off.
    off: bool,
    drawn: BTreeMap<Tick, f32>,
    last: Tick,
    /// Its end holds, instead of leading back to the old curve.
    lasting: bool,
}

impl Moves {
    fn find(&mut self, track: u64, target: &Target) -> Option<&mut Held> {
        self.held.iter_mut().find(|h| h.track == track && h.target == *target)
    }

    /// The song for the engine: a control in somebody's hand has no lane.
    pub fn in_hand(&self, p: &Project) -> Option<Project> {
        let held = |h: &&Held| p.track(h.track).is_some_and(|t| t.lane(&h.target).is_some());
        self.held.iter().any(|h| held(&h)).then(|| {
            let mut p = p.clone();
            for h in self.held.iter().filter(held) {
                if let Some(t) = p.track_mut(h.track) {
                    t.automation.retain(|l| l.target != h.target);
                }
            }
            p
        })
    }
}

/// The controls that differ between two states of a song, and by how much:
/// (track, control, before, now).
fn moved(a: &Project, b: &Project) -> Vec<(u64, Target, f32, f32)> {
    let mut out = Vec::new();
    for new in b.all_tracks() {
        let Some(old) = a.all_tracks().find(|t| t.id == new.id).filter(|old| !Arc::ptr_eq(old, new)) else { continue };
        let mut see = |target: Target, was: f32, is: f32| {
            if was != is {
                out.push((new.id, target, was, is));
            }
        };
        see(Target::Gain, old.strip.gain_db, new.strip.gain_db);
        see(Target::Pan, old.strip.pan, new.strip.pan);
        if old.sends.len() == new.sends.len() {
            for (i, (s, n)) in old.sends.iter().zip(&new.sends).enumerate().filter(|(_, (s, n))| s.to == n.to) {
                see(Target::Send(i), s.gain_db, n.gain_db);
            }
        }
        out.extend(turned(old, new));
    }
    out
}

fn turned(old: &Track, new: &Track) -> Vec<(u64, Target, f32, f32)> {
    let mut out = Vec::new();
    for n in new.devices() {
        let Some(o) = old.devices().find(|o| o.id == n.id && o.params != n.params) else { continue };
        let changed: Vec<_> = n.params.iter().filter(|(k, v)| o.params.get(*k) != Some(v)).collect();
        if changed.len() > FINGERS {
            continue;
        }
        for (name, is) in changed {
            let target = Target::Param { device: n.id, name: name.clone() };
            // A knob that was never touched isn't listed.
            let Some(spec) = lanes::spec(new, &target) else { continue };
            let was = o.params.get(name).copied().unwrap_or(spec.default);
            if was != *is {
                out.push((new.id, target, was, *is));
            }
        }
    }
    out
}

/// Put a control where it was. Wheels have no place of their own.
fn set(t: &mut Track, target: &Target, value: f32) {
    match target {
        Target::Gain => t.strip.gain_db = value,
        Target::Pan => t.strip.pan = value,
        Target::Send(i) => {
            if let Some(s) = t.sends.get_mut(*i) {
                s.gain_db = value;
            }
        }
        Target::Param { device, name } => {
            if let Some(d) = t.instrument.iter_mut().chain(&mut t.inserts).find(|d| d.id == *device) {
                d.params.insert(name.clone(), value);
            }
        }
        Target::Wheel | Target::Bend | Target::Pressure => {}
    }
}

impl Desk {
    /// Knob moves are being written down right now.
    pub fn is_writing(&self) -> bool {
        self.recording.as_ref().is_some_and(|t| t.begun) && self.playing() && self.studio.counting().is_none()
    }

    /// Somebody's hand is on this control.
    pub fn holds(&self, track: u64, target: &Target) -> bool {
        self.moves_held.held.iter().any(|h| h.track == track && h.target == *target)
    }

    /// Change the project by hand. During a recording, moves belong to it.
    pub(super) fn by_hand<R>(&mut self, name: &str, key: u64, f: impl FnOnce(&mut Project) -> R) -> R {
        let before = self.p.clone();
        let r = f(&mut self.p);
        ops::keep_ends(self.history.began(key).unwrap_or(&before), &before, &mut self.p);
        let moved = moved(&before, &self.p);
        if self.is_writing() && !moved.is_empty() {
            self.take_step(&before);
        } else {
            self.history.record(name, Some(key), &before);
        }
        for (track, target, was, is) in moved {
            self.hold(track, target, was, is, None);
        }
        r
    }

    /// Controls that a controller has moved. That is by hand, too, but as with
    /// wheels nobody says when it lets go.
    pub(super) fn by_controller(&mut self, name: &str, key: u64, to: &[(u64, Target, f32)]) {
        let before = self.p.clone();
        let mut told = Vec::new();
        for (track, target, value) in to {
            let spec = self.p.track(*track).and_then(|t| Some((t, lanes::spec(t, target)?)));
            let Some(was) = spec.map(|(t, s)| lanes::resting(t, target, &s)) else { continue };
            if was != *value
                && let Some(t) = self.p.track_mut(*track)
            {
                set(t, target, *value);
                if let Target::Param { device, name } = target
                    && name == "sidechain"
                {
                    crate::parts::listen(&mut self.p, *device);
                }
            }
            told.push((*track, target.clone(), was, *value));
        }
        if told.is_empty() {
            return;
        }
        if self.is_writing() {
            self.take_step(&before);
        } else if told.iter().any(|t| t.2 != t.3) {
            self.history.record(name, Some(key), &before);
        }
        for (track, target, was, is) in told {
            self.hold(track, target, was, is, Some(WHEEL_REST));
        }
        self.sync();
    }

    /// All moves of a recording are one undo step, as long as nothing else
    /// happened between them.
    fn take_step(&mut self, before: &Project) {
        if self.moves_held.step == Some(self.history.top()) {
            self.history.revision += 1;
        } else {
            self.history.record("Record moves", None, before);
            self.moves_held.step = Some(self.history.top());
        }
    }

    fn hold(&mut self, track: u64, target: Target, was: f32, is: f32, left: Option<f32>) {
        if let Some(h) = self.moves_held.find(track, &target) {
            (h.value, h.left, h.still) = (is, left, 0.0);
        } else {
            self.moves_held.held.push(Held { track, target, value: is, rest: was, left, still: 0.0, stroke: None });
        }
        self.write_moves();
    }

    /// Bring every lane that is being written up to now.
    fn write_moves(&mut self) {
        if !self.is_writing() || self.moves_held.held.is_empty() {
            return;
        }
        let now = self.now.max(0.0) as Tick;
        let looped = take::loop_of(&self.p);
        let mut held = std::mem::take(&mut self.moves_held.held);
        let map = self.p.tempo_map();
        for h in &mut held {
            // What the knob did was to a sound that the song had asked for a
            // little earlier; wheels go in together with the notes.
            let mut at = now;
            if !matches!(h.target, Target::Wheel | Target::Bend | Target::Pressure) {
                let late = self.studio.track_latency(h.track) as f64 / self.studio.sample_rate() as f64;
                at = map.tick((map.seconds(now as f64) - late).max(0.0)) as Tick;
                // Still the end of the last time round the loop.
                if let Some((a, b)) = looped.filter(|l| now >= l.0 && at < l.0)
                    && h.stroke.as_ref().is_some_and(|s| at < s.last)
                {
                    at = (b - (a - at)).max(a);
                }
            }
            self.write(h, at, looped);
        }
        self.moves_held.held = held;
    }

    fn write(&mut self, h: &mut Held, now: Tick, looped: Option<(Tick, Tick)>) {
        let Some(spec) = self.p.track(h.track).and_then(|t| lanes::spec(t, &h.target)) else { return };
        let unit = spec.to_unit(h.value);
        let mut from = now;
        if let Some(s) = h.stroke.as_mut().filter(|s| now < s.last || now > s.last + LEAP) {
            // Around the loop, or elsewhere: the next stroke goes over this one.
            if let Some((a, b)) = looped.filter(|l| now < s.last && s.last < l.1 && now >= l.0) {
                s.drawn.insert(b - 1, unit);
                from = a;
            }
            self.put(h);
            h.stroke = None;
        }
        if h.stroke.is_none() {
            let before = self.p.clone();
            self.take_step(&before);
            let Some(t) = self.p.track_mut(h.track) else { return };
            let of = (h.track, h.target.clone());
            let l = t.lane_mut(h.target.clone());
            let off = std::mem::take(&mut l.off);
            let base = l.points.clone();
            if base.is_empty() && !self.moves_held.fresh.contains(&of) {
                self.moves_held.fresh.push(of.clone());
                t.show_automation = true;
            }
            let (name, _) = lanes::target_name(&before, t, &h.target);
            if !self.moves_held.names.contains(&name) {
                self.moves_held.names.push(name);
            }
            let lasting = self.moves_held.fresh.contains(&of);
            h.stroke = Some(Stroke { base, off, drawn: [(from, unit)].into(), last: from, lasting });
        }
        if let Some(s) = &mut h.stroke {
            s.drawn.insert(now, unit);
            s.last = now;
        }
        self.put(h);
    }

    /// The lane as it is with what was written so far. The engine doesn't
    /// need to know before the hand lets go.
    fn put(&mut self, h: &Held) {
        let Some(s) = &h.stroke else { return };
        let Some(t) = self.p.track_mut(h.track) else { return };
        let Some(spec) = lanes::spec(t, &h.target) else { return };
        let l = t.lane_mut(h.target.clone());
        l.points.clone_from(&s.base);
        lanes::draw_into(l, &spec, spec.to_unit(h.rest), &s.drawn, s.lasting);
        self.history.revision += 1;
    }

    /// Let go of the controls that `which` says: the curve takes over again.
    fn release(&mut self, which: impl Fn(&Held) -> bool) {
        if !self.moves_held.held.iter().any(&which) {
            return;
        }
        self.write_moves();
        let (gone, kept) = std::mem::take(&mut self.moves_held.held).into_iter().partition(which);
        self.moves_held.held = kept;
        // Whoever turned something down and hears it all the same wants to know.
        let back: Vec<_> = gone.iter().filter(|h| self.goes_back(h)).map(|h| (h.track, h.target.clone())).collect();
        if !back.is_empty() {
            (self.moves_held.back, self.moves_held.untold) = (back, true);
        }
        for mut h in gone {
            if let Some(s) = &mut h.stroke
                && let [(_, unit)] = s.drawn.iter().map(|(t, u)| (*t, *u)).collect::<Vec<_>>()[..]
                && !s.lasting
            {
                // A click, on a switch for example, is good for more than a
                // moment: until the old curve has its next point.
                match s.base.iter().find(|q| q.tick > s.last + 1) {
                    Some(q) => drop(s.drawn.insert(q.tick - 1, unit)),
                    None => s.lasting = true,
                }
            }
            self.put(&h);
        }
        self.sync();
    }

    /// Its curve takes over from where a hand has put it.
    fn goes_back(&self, h: &Held) -> bool {
        let wheel = matches!(h.target, Target::Wheel | Target::Bend | Target::Pressure);
        let lane = self.p.track(h.track).and_then(|t| t.lane(&h.target));
        h.stroke.is_none() && !wheel && lane.is_some_and(|l| !l.off && !l.points.is_empty())
    }

    /// Once for each time: which controls went back to their curves.
    pub fn went_back(&mut self) -> Option<String> {
        if !std::mem::take(&mut self.moves_held.untold) {
            return None;
        }
        match &self.moves_held.back[..] {
            [(track, target)] => {
                let t = self.p.track(*track)?;
                let (name, on) = lanes::target_name(&self.p, t, target);
                let on = if matches!(target, Target::Param { .. }) { &on } else { &t.name };
                Some(format!("{name} of “{on}” follows its curve again."))
            }
            all => Some(format!("{} controls follow their curves again.", all.len())),
        }
    }

    pub fn can_keep(&self) -> bool {
        !self.moves_held.back.is_empty()
    }

    /// The hand was right: what it let go of last stays where it was put, and
    /// the curves are switched off.
    pub fn keep_setting(&mut self) {
        let back = std::mem::take(&mut self.moves_held.back);
        if back.is_empty() {
            return;
        }
        self.edit("Keep my setting", |p| {
            for (track, target) in back {
                if let Some(t) = p.track_mut(track)
                    && t.lane(&target).is_some()
                {
                    t.lane_mut(target).off = true;
                }
            }
        });
    }

    /// The button came up.
    pub(super) fn open_hand(&mut self) {
        self.release(|h| h.left.is_none());
    }

    /// Once per frame without a pressed button: nobody can hold a knob for long.
    /// Returns whether something is held still.
    pub fn no_button(&mut self, dt: f32) -> bool {
        for h in &mut self.moves_held.held {
            h.still += dt;
        }
        self.release(|h| h.left.is_none() && h.still > GONE);
        !self.moves_held.held.is_empty()
    }

    /// Everything is let go, wheels too.
    pub(super) fn hands_off(&mut self) {
        self.release(|_| true);
    }

    /// Esc while a move is written: lane and control are as they were before
    /// it. Returns whether there was one.
    pub(super) fn drop_moves(&mut self) -> bool {
        let held = std::mem::take(&mut self.moves_held.held);
        let mut written = false;
        for h in held {
            let (Some(s), Some(t)) = (h.stroke, self.p.track_mut(h.track)) else { continue };
            if s.base.is_empty() {
                t.automation.retain(|l| l.target != h.target);
                self.moves_held.fresh.retain(|f| *f != (h.track, h.target.clone()));
            } else {
                let l = t.lane_mut(h.target.clone());
                (l.points, l.off) = (s.base, s.off);
            }
            set(t, &h.target, h.rest);
            self.history.revision += 1;
            written = true;
        }
        written
    }

    /// Undo and other songs: nothing is held any more.
    pub(super) fn forget_hands(&mut self) {
        self.moves_held.held.clear();
        self.moves_held.back.clear();
        self.moves_held.untold = false;
    }

    pub(super) fn begin_moves(&mut self) {
        let m = &mut self.moves_held;
        (m.step, m.fresh, m.names) = (None, Vec::new(), Vec::new());
    }

    /// What was moved during the recording, and whether it is still the last
    /// undo step.
    pub(super) fn end_moves(&mut self) -> (Vec<String>, bool) {
        let step = self.moves_held.step == Some(self.history.top());
        let names = std::mem::take(&mut self.moves_held.names);
        self.begin_moves();
        (names, step)
    }

    /// Once per frame: wheels of a keyboard, and what is being written.
    pub(super) fn follow_moves(&mut self, dt: f32) {
        let live = self.sel.track.filter(|t| self.p.track(*t).is_some_and(|t| t.instrument.is_some()));
        if let Some(track) = live {
            for e in self.heard.clone() {
                let (target, value) = match e {
                    Event::ModWheel(v) => (Target::Wheel, v),
                    Event::Bend(v) => (Target::Bend, v),
                    Event::Pressure(v) => (Target::Pressure, v),
                    _ => continue,
                };
                // Without a curve to fight or to write there is nothing to do.
                if self.is_writing() || self.p.track(track).is_some_and(|t| t.lane(&target).is_some()) {
                    let new = !self.holds(track, &target);
                    // Bends and pressure spring back.
                    let done = value == 0.0 && target != Target::Wheel;
                    self.hold(track, target, 0.0, value, Some(if done { 0.0 } else { WHEEL_REST }));
                    if new {
                        self.sync();
                    }
                }
            }
        }
        self.write_moves();
        for left in self.moves_held.held.iter_mut().filter_map(|h| h.left.as_mut()) {
            *left -= dt;
        }
        self.release(|h| h.left.is_some_and(|l| l < 0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_song::Lane;

    const FRAME: f32 = 1.0 / 60.0;

    fn desk(points: &[(f64, f32)]) -> (Desk, u64) {
        let mut p = crate::fixture::song();
        let t = p.tracks.iter().find(|t| t.instrument.is_some()).unwrap().id;
        if !points.is_empty() {
            p.track_mut(t).unwrap().lane_mut(Target::Gain).points = points.iter().map(|q| Point::new(q.0, q.1)).collect();
        }
        let mut d = Desk::offline();
        d.open(p, None);
        d.select_track(t);
        for _ in 0..10 {
            go(&mut d);
        }
        (d, t)
    }
    fn go(d: &mut Desk) {
        d.run(FRAME);
        d.tick(FRAME);
    }
    fn gain(d: &mut Desk, t: u64, v: f32) {
        d.drag("Volume", 1, |p| p.track_mut(t).unwrap().strip.gain_db = v);
    }
    /// What the engine makes of it, in dB.
    fn volume(d: &Desk, t: u64) -> f32 {
        20.0 * d.level(t).gain.log10()
    }
    fn lane(d: &Desk, t: u64) -> Lane {
        d.p.track(t).unwrap().lane(&Target::Gain).cloned().unwrap_or(Lane::new(Target::Gain))
    }
    fn at(d: &Desk, t: u64, tick: Tick) -> f32 {
        let s = innards_song::score::gain_spec();
        s.from_unit(lanes::position(&lane(d, t).points, &s, tick as f64).unwrap())
    }
    /// Move the fader from one value to another in `n` frames.
    fn sweep(d: &mut Desk, t: u64, a: f32, b: f32, n: usize) -> (Tick, Tick) {
        let from = d.now() as Tick;
        for i in 0..n {
            gain(d, t, a + (b - a) * (i + 1) as f32 / n as f32);
            go(d);
        }
        d.seal();
        (from, d.now() as Tick)
    }

    #[test]
    fn a_hand_is_heard_over_the_curve_until_it_lets_go() {
        let (mut d, t) = desk(&[(0.0, -20.0)]);
        let heard = |d: &Desk| volume(d, t);
        for playing in [false, true] {
            if playing {
                d.toggle_play();
            }
            (0..20).for_each(|_| go(&mut d));
            assert!((heard(&d) + 20.0).abs() < 0.5, "{}", heard(&d));
            gain(&mut d, t, -3.0);
            assert!(d.holds(t, &Target::Gain));
            (0..20).for_each(|_| go(&mut d));
            assert!((heard(&d) + 3.0).abs() < 0.5, "{} playing {playing}", heard(&d));
            d.seal();
            (0..20).for_each(|_| go(&mut d));
            assert!((heard(&d) + 20.0).abs() < 0.5, "{}", heard(&d));
            // Nothing was written.
            assert_eq!(lane(&d, t).points.len(), 1);
            d.undo();
        }
    }

    #[test]
    fn what_a_hand_has_let_go_of_can_stay_there() {
        let (mut d, t) = desk(&[(0.0, -20.0)]);
        let settle = |d: &mut Desk| (0..20).for_each(|_| go(d));
        assert!(!d.can_keep() && d.went_back().is_none());
        gain(&mut d, t, -3.0);
        assert!(d.went_back().is_none(), "still held");
        d.seal();
        // It is said once.
        let said = d.went_back().expect("it is said");
        assert!(said.starts_with("Volume of “") && d.went_back().is_none(), "{said}");
        d.keep_setting();
        settle(&mut d);
        assert!(lane(&d, t).off && !d.can_keep());
        assert!((volume(&d, t) + 3.0).abs() < 0.5, "{}", volume(&d, t));
        // The curve is still there, and one step back it counts again.
        d.undo();
        settle(&mut d);
        assert!(!lane(&d, t).off && (volume(&d, t) + 20.0).abs() < 0.5);
        // With the curve switched off there is nothing to say.
        d.keep_setting();
        assert!(!lane(&d, t).off);
        d.edit("Off", |p| p.track_mut(t).unwrap().lane_mut(Target::Gain).off = true);
        gain(&mut d, t, -6.0);
        d.seal();
        assert!(d.went_back().is_none() && !d.can_keep());
    }

    #[test]
    fn a_hand_that_never_said_goodbye_lets_go_too() {
        let (mut d, t) = desk(&[(0.0, -20.0)]);
        gain(&mut d, t, -3.0);
        assert!((0..30).all(|_| d.no_button(FRAME)));
        assert!(d.holds(t, &Target::Gain));
        // Still scrolling.
        gain(&mut d, t, -4.0);
        assert!((0..50).all(|_| d.no_button(FRAME)));
        assert!(d.holds(t, &Target::Gain));
        assert!(!(0..20).all(|_| d.no_button(FRAME)));
        assert!(!d.holds(t, &Target::Gain));
        (0..20).for_each(|_| go(&mut d));
        assert!((volume(&d, t) + 20.0).abs() < 0.5);
    }

    #[test]
    fn a_recording_writes_what_hands_do() {
        let (mut d, t) = desk(&[]);
        let was = format!("{:?}", d.p.track(t).unwrap());
        d.record();
        (0..30).for_each(|_| go(&mut d));
        let (a, b) = sweep(&mut d, t, 0.0, -12.0, 60);
        let l = lane(&d, t);
        assert!(d.p.track(t).unwrap().show_automation);
        assert!((2..12).contains(&l.points.len()), "{:?}", l.points);
        assert!((at(&d, t, (a + b) / 2) + 6.0).abs() < 1.0, "{}", at(&d, t, (a + b) / 2));
        (0..30).for_each(|_| go(&mut d));
        // It stays where it was left, and that is heard.
        assert!((at(&d, t, b + PPQ) + 12.0).abs() < 0.2);
        assert!((volume(&d, t) + 12.0).abs() < 0.5);
        assert!(at(&d, t, 0).abs() < 0.5, "before the move it is as it was");
        // A second move and a click belong to the same step.
        sweep(&mut d, t, -12.0, 0.0, 20);
        let pan = |p: &mut Project| p.track_mut(t).unwrap().strip.pan = 0.5;
        d.drag("Pan", 2, pan);
        d.seal();
        (0..5).for_each(|_| go(&mut d));
        d.stop_recording();
        assert_eq!(d.p.track(t).unwrap().automation.len(), 2);
        assert!(d.notices.iter().any(|n| n.text.contains("Volume") && n.text.contains("Pan")), "{:?}", d.notices);
        assert!(!d.notices.iter().any(|n| n.text.contains("No notes")));
        d.undo();
        assert_eq!(format!("{:?}", d.p.track(t).unwrap()), was);
        assert_eq!(d.can_undo(), None);
    }

    /// A singer thinks a quarter of a second ahead. What is played back is
    /// what was heard while the hand moved, not a quarter of a second later.
    #[test]
    fn moves_on_a_singer_are_written_where_they_were_heard() {
        let written = |device: &str| {
            let (mut d, t) = desk(&[]);
            d.p.set_instrument(t, &innards_devices::patch(device).unwrap());
            d.sync();
            // It is built on a thread of its own.
            let from = std::time::Instant::now();
            while d.studio.track_latency(t) == 0 && device == "singer" && from.elapsed().as_secs() < 20 {
                go(&mut d);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            d.record();
            (0..40).for_each(|_| go(&mut d));
            let (from, _) = sweep(&mut d, t, 0.0, -12.0, 40);
            let l = lane(&d, t);
            let first = l.points.iter().find(|q| q.value < lanes::spec(d.p.track(t).unwrap(), &Target::Gain).unwrap().to_unit(-0.2)).unwrap().tick;
            from - first
        };
        let (plain, singer) = (written("prism"), written("singer"));
        // 0.24 s at the 120 bpm of the song.
        assert!(((singer - plain) as f64 / PPQ as f64 - 0.48).abs() < 0.1, "{plain} and {singer}");
    }

    #[test]
    fn what_was_there_goes_on_after_a_move() {
        let (mut d, t) = desk(&[(0.0, -10.0), (64.0, -10.0)]);
        d.record();
        (0..30).for_each(|_| go(&mut d));
        let (a, b) = sweep(&mut d, t, 1.0, 1.0, 40);
        (0..10).for_each(|_| go(&mut d));
        d.stop_recording();
        assert!((at(&d, t, a - 60) + 10.0).abs() < 0.1);
        assert!((at(&d, t, (a + b) / 2) - 1.0).abs() < 0.1, "{:?}", lane(&d, t).points);
        assert!((at(&d, t, b + 200) + 10.0).abs() < 0.1, "{:?}", lane(&d, t).points);
        // Esc puts back what a move has overwritten, and only that.
        let points = lane(&d, t).points;
        go(&mut d);
        d.record();
        (0..30).for_each(|_| go(&mut d));
        gain(&mut d, t, 3.0);
        go(&mut d);
        assert_ne!(lane(&d, t).points, points);
        d.abort();
        assert_eq!(lane(&d, t).points, points);
        assert_eq!(d.p.track(t).unwrap().strip.gain_db, 1.0);
    }

    #[test]
    fn around_the_loop_the_last_pass_counts() {
        let (mut d, t) = desk(&[]);
        d.edit("Loop", |p| (p.loop_range, p.loop_on) = ((0, 2 * PPQ), true));
        d.record();
        let mut i = 0;
        // Two rounds and a bit, louder all the time.
        let mut rounds = 0;
        let mut last = 0.0;
        while rounds < 2 || d.now() < PPQ as f64 {
            gain(&mut d, t, -40.0 + i as f32 * 0.1);
            go(&mut d);
            rounds += (d.now() < last) as i32;
            last = d.now();
            i += 1;
            assert!(i < 1000);
        }
        d.seal();
        d.stop_recording();
        let end = -40.0 + i as f32 * 0.1;
        assert!((at(&d, t, PPQ - 100) - end).abs() < 1.5, "{} {end}", at(&d, t, PPQ - 100));
        // The rest is from the round before.
        assert!(at(&d, t, 2 * PPQ - 100) < at(&d, t, PPQ / 4), "{:?}", lane(&d, t).points);
        assert!(lane(&d, t).points.iter().all(|q| q.tick < 2 * PPQ + 2));
    }

    #[test]
    fn a_keyboards_wheel_is_written_too() {
        let (mut d, t) = desk(&[]);
        let keys = d.studio.live_sender();
        d.record();
        (0..20).for_each(|_| go(&mut d));
        for i in 0..=20 {
            keys.send(Event::ModWheel(i as f32 / 20.0));
            keys.send(Event::Bend(2.0));
            go(&mut d);
        }
        keys.send(Event::Bend(0.0));
        (0..80).for_each(|_| go(&mut d));
        d.stop_recording();
        let of = |target| d.p.track(t).unwrap().lane(&target).cloned().unwrap().points;
        assert_eq!(of(Target::Wheel).last().unwrap().value, 1.0);
        let bend = of(Target::Bend);
        assert_eq!(bend.last().unwrap().value, 0.0);
        assert!(bend.iter().any(|q| q.value == 2.0));
    }

    #[test]
    fn a_preset_is_not_a_hand() {
        let (mut d, t) = desk(&[]);
        let id = d.p.track(t).unwrap().instrument.as_ref().unwrap().id;
        let names: Vec<_> = d.p.device(id).unwrap().1.param_specs().iter().map(|s| (s.name.clone(), s.max * 0.5 + s.min * 0.5)).collect();
        assert!(names.len() > FINGERS);
        d.record();
        (0..20).for_each(|_| go(&mut d));
        d.drag("Choose preset", 5, |p| p.device_mut(id).unwrap().params.extend(names));
        go(&mut d);
        assert!(d.p.track(t).unwrap().automation.is_empty());
    }
}
