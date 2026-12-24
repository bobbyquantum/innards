//! Time on the bench: captures what goes into the circuit, has the
//! [`Twin`] replay it, and plays the result back at the chosen speed.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use innards_circuit::{PartKind, PortInfo};
use innards_engine::{level_key, node_key};
use innards_ui::Ui;

use super::node::{Site, Source};
use super::twin::{Order, Reply, Take, Twin, What};
use crate::desk::Desk;
use crate::parts::schematic::{Board, Moment, Motion};

/// (name, seconds of the circuit per second of watching)
pub const SPEEDS: [(&str, f32); 5] =
    [("Stop", 0.0), ("1/1000", 1e-3), ("1/200", 5e-3), ("1/50", 0.02), ("Live", 1.0)];
const LIVE: usize = SPEEDS.len() - 1;
pub const STOP: usize = 0;

/// Seconds per division, ten of them on the scope.
pub const PER_DIV: [f32; 7] = [0.1e-3, 0.2e-3, 0.5e-3, 1e-3, 2e-3, 5e-3, 10e-3];
pub const DIVS: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    Sine,
    Saw,
    Square,
}
pub const SHAPES: [(&str, Shape); 3] = [("Sine", Shape::Sine), ("Saw", Shape::Saw), ("Square", Shape::Square)];

/// What reaches an input port.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Feed {
    /// Stays at this value.
    Level(f32),
    /// Comes from the song: a place among the [`Taps`].
    Probe(usize),
}

/// The signals inside the device that enter the circuit.
type Taps = Vec<(u64, usize)>;

/// Signals of the song on their way into a take.
#[derive(Clone, Default)]
struct Capture {
    /// The circuit's state when they began.
    state: Vec<f32>,
    signals: Vec<Vec<f32>>,
}

impl Capture {
    /// Next to nothing goes on in it.
    fn is_quiet(&self) -> bool {
        self.signals.iter().all(|x| {
            let (lo, hi) = x.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
            hi - lo < 3e-3
        })
    }
}

pub struct Lab {
    twin: Option<Twin>,
    pub speed: usize,
    /// The speed to return to from a stop.
    pub cruise: usize,
    pub per_div: usize,
    /// Watch a test tone even while the song plays.
    pub tone: bool,
    pub shape: Shape,
    pub hz: f32,
    /// Peak level of the tone; 1 is full scale.
    pub level: f32,

    pub take: Option<Arc<Take>>,
    next: Option<Arc<Take>>,
    /// First column shown on the scope, and how many.
    pub start: usize,
    pub shown: usize,
    /// Where we are, in columns from the start of the take.
    pub at: f32,
    /// What the twin was last asked for.
    asked: u64,
    capture: Option<Capture>,
    recorded: Option<Capture>,
    /// The next take comes after silence: show it at once.
    hurry: bool,
    /// Up to where the song has been collected.
    head: Option<u32>,
    /// Seconds without any signal from the song.
    silence: f32,
    raw: Vec<f32>,
    raw_len: usize,
    levels: Vec<Option<f32>>,
    /// The value last heard of every signal that enters the circuit.
    heard: Vec<((u64, usize), f32)>,

    pub now: Moment,
    pub motion: Motion,
    pub broken: Option<String>,
    pub response: Option<(f32, Vec<Vec<f32>>)>,
    pub wants_response: bool,
    response_asked: u64,
    /// Seconds since then.
    response_age: f32,
}

impl Default for Lab {
    fn default() -> Self {
        Self {
            twin: None,
            speed: 2,
            cruise: 2,
            per_div: 4,
            tone: false,
            shape: Shape::Sine,
            hz: 200.0,
            level: 0.25,
            take: None,
            next: None,
            start: 0,
            shown: 1,
            at: 0.0,
            asked: 0,
            capture: None,
            recorded: None,
            hurry: false,
            head: None,
            silence: 1.0,
            raw: vec![0.0; 1024],
            raw_len: 0,
            levels: vec![],
            heard: vec![],
            now: Moment::default(),
            motion: Motion::default(),
            broken: None,
            response: None,
            wants_response: false,
            response_asked: 0,
            response_age: 0.0,
        }
    }
}

/// What a frame needs to know about the circuit.
pub struct Setup<'a> {
    pub site: &'a Site,
    pub board: &'a Board,
    pub circuit: &'a Arc<innards_circuit::Circuit>,
    pub print: u64,
    pub oversample: u32,
    pub sources: &'a [Source],
    /// Net that makes the picture stand still.
    pub trigger: Option<usize>,
}

impl Lab {
    pub fn window(&self) -> f32 {
        PER_DIV[self.per_div] * DIVS as f32
    }
    pub fn is_live(&self) -> bool {
        self.speed == LIVE
    }
    /// The song is what we see, not the test tone.
    pub fn hears_song(&self) -> bool {
        !self.tone && self.silence < 0.4
    }
    /// The tone's real frequency: whole cycles fill the scope, so that it
    /// repeats without a seam.
    pub fn tone_hz(&self) -> f32 {
        (self.hz * self.window()).round().max(1.0) / self.window()
    }
    pub fn set_speed(&mut self, speed: usize) {
        if speed != STOP {
            self.cruise = speed;
        }
        self.speed = speed;
    }
    /// Column of the scope's position `t`, 0..1.
    pub fn column(&self, t: f32) -> f32 {
        self.start as f32 + t.clamp(0.0, 1.0) * self.shown.saturating_sub(1) as f32
    }

    /// Current position of input port `p`: a pot's angle.
    pub fn port(&self, p: usize) -> Option<f32> {
        let level = self.levels.get(p).copied().flatten();
        level.or_else(|| self.take.as_ref().and_then(|t| t.port(self.at, p)))
    }

    pub fn update(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Setup) {
        let dt = ui.dt().min(0.1);
        let ports = s.circuit.inputs();
        let (feeds, taps) = self.listen(desk, s, &ports);
        self.levels = feeds.iter().map(|f| if let Feed::Level(v) = f { Some(*v) } else { None }).collect();
        let patient = desk.is_offline();
        // A picture must be right at once, so work ordered now is awaited.
        self.receive(false, s);
        // Pots give a steady level even in silence.
        let pots = feeds.iter().zip(&ports).filter(|(_, p)| p.min >= 0.0);
        let pots: Vec<usize> = pots.filter_map(|(f, _)| if let Feed::Probe(i) = f { Some(*i) } else { None }).collect();
        self.gather(desk, s, &taps, &pots, dt);
        self.response_age += dt;
        self.order(ui, desk, s, &feeds, &taps, &ports);
        if patient {
            self.receive(true, s);
        }
        self.play(ui, s, dt);
    }

    /// Find everything that enters the circuit, and look at its state.
    fn listen(&mut self, desk: &mut Desk, s: &Setup, ports: &[PortInfo]) -> (Vec<Feed>, Taps) {
        let level = level_key(&s.site.path);
        let knobs = desk.p.device(s.site.device).map(|d| d.1.params.clone()).unwrap_or_default();
        let mut taps = Vec::new();
        let feeds = ports.iter().zip(s.sources).map(|(p, from)| match from {
            Source::Free => Feed::Level(p.default),
            Source::Knob { name, default, .. } => Feed::Level(knobs.get(name).copied().unwrap_or(*default)),
            Source::Signal { from, .. } => {
                taps.push((node_key(level, from.node), from.port));
                Feed::Probe(taps.len() - 1)
            }
        });
        let feeds = feeds.collect();
        self.raw_len = desk.watch(s.site.device, node_key(level, s.site.node), &mut self.raw);
        (feeds, taps)
    }

    /// Collect what the song sends into the circuit.
    fn gather(&mut self, desk: &mut Desk, s: &Setup, taps: &Taps, pots: &[usize], dt: f32) {
        let Some(host) = desk.studio.device(s.site.device) else { return };
        let (mut head, rate) = (host.end(desk.studio.shown()), host.sample_rate());
        // Recording starts a moment after it is asked for, and all have to
        // tell of the same time.
        let mut ready = taps.iter().filter(|t| !desk.probe(s.site.device, **t, &mut [])).count() == 0;
        let ends: Vec<_> = taps.iter().map(|t| desk.probe_end(s.site.device, *t)).collect();
        if let Some(first) = ends.first() {
            ready &= first.is_some() && ends.iter().all(|e| e == first);
            head = first.unwrap_or(head);
        }
        if !ready {
            (self.head, self.capture) = (None, None);
            return;
        }
        let len = innards_engine::PROBE_LEN;
        let mut new = self.head.replace(head).map_or(0, |h| head.wrapping_sub(h) as usize);
        // Too slow to have seen everything, or back to what is heard only
        // now: start over.
        if new > len || dt * rate > len as f32 * 0.9 {
            (self.capture, new) = (None, new.min(len));
        }
        let mut heard: Vec<Vec<f32>> = taps.iter().map(|_| vec![0.0; new]).collect();
        let mut loud = false;
        for (i, (t, x)) in taps.iter().zip(&mut heard).enumerate() {
            let known = desk.probe(s.site.device, *t, x);
            if let (true, Some(v)) = (known, x.last()) {
                self.heard.retain(|h| h.0 != *t);
                self.heard.push((*t, *v));
            }
            loud |= known && !pots.contains(&i) && x.iter().any(|v| v.abs() > 1e-5);
        }
        // Circuits without a signal input make sound by themselves.
        let alive = if taps.len() == pots.len() { desk.playing() && new > 0 } else { loud };
        self.silence = if alive { 0.0 } else { self.silence + dt };
        let capture = self.capture.get_or_insert_with(|| {
            let nets = s.board.source.1;
            let state = 2 * nets + s.board.circuit.parts.len() + s.board.terminals();
            Capture { state: self.raw.get(state..self.raw_len).unwrap_or_default().to_vec(), signals: vec![] }
        });
        if capture.signals.is_empty() {
            // Signals that begin after the state was read.
            capture.signals = vec![vec![]; taps.len().max(1)];
            return;
        }
        if taps.is_empty() {
            capture.signals[0].extend(std::iter::repeat_n(0.0, new));
        } else if capture.signals.len() == heard.len() {
            capture.signals.iter_mut().zip(heard).for_each(|(c, x)| c.extend(x));
        } else {
            self.capture = None;
        }
    }

    /// Where each input port rests: pots moved by a signal where it was last.
    fn rests(&self, feeds: &[Feed], taps: &Taps, ports: &[PortInfo]) -> Vec<f32> {
        let last = |i: usize| taps.get(i).and_then(|t| self.heard.iter().find(|h| h.0 == *t)).map(|h| h.1);
        let rest = |(f, p): (&Feed, &PortInfo)| match f {
            Feed::Level(v) => *v,
            Feed::Probe(_) if p.min < 0.0 => 0.0,
            Feed::Probe(i) => last(*i).unwrap_or(p.default).clamp(p.min, p.max),
        };
        feeds.iter().zip(ports).map(rest).collect()
    }

    fn order(&mut self, ui: &Ui, desk: &Desk, s: &Setup, feeds: &[Feed], taps: &Taps, ports: &[PortInfo]) {
        let sample_rate = desk.studio.sample_rate();
        let window = (self.window() * sample_rate) as usize;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (s.print, self.per_div, self.hears_song()).hash(&mut h);
        feeds.iter().for_each(|f| if let Feed::Level(v) = f { v.to_bits().hash(&mut h) });
        if !self.hears_song() {
            (self.shape, self.hz.to_bits(), self.level.to_bits()).hash(&mut h);
        }
        let key = h.finish();
        let changed = key != self.asked;
        let watched = self.window();
        let song = self.hears_song();
        // The response has a key of its own: a pot that moves all the time
        // asks for a new curve now and then, but not for new takes.
        let rests = self.rests(feeds, taps, ports);
        rests.iter().for_each(|v| ((v * 50.0).round() as i32).hash(&mut h));
        let curve = h.finish();
        let twin = self.twin.get_or_insert_with(|| Twin::new(ui.waker()));
        if twin.waiting > 0 {
            return;
        }
        let base = Order {
            circuit: Arc::new(s.board.circuit.clone()),
            print: s.print,
            sample_rate,
            oversample: s.oversample,
            state: None,
            inputs: vec![],
            lead: 0,
            what: What::Take,
            song,
        };
        if song {
            let need = window + window / 4 + 64;
            let full = self.capture.as_ref().is_some_and(|c| c.signals.first().is_some_and(|x| x.len() >= need));
            if full {
                let done = self.capture.take();
                // A pause in the music is not worth looking at for seconds.
                let quiet = done.as_ref().is_some_and(Capture::is_quiet);
                let was_quiet = self.recorded.as_ref().is_none_or(Capture::is_quiet);
                if quiet && !was_quiet && !changed {
                    return;
                }
                self.hurry = was_quiet && !quiet;
                // While a take still plays, only its successor is worth making.
                let left = (self.start + self.shown) as f32 - self.at;
                let step = self.take.as_ref().map_or(0.0, |t| t.step);
                let soon = left * step / SPEEDS[self.speed].1.max(1e-9) < watched * 2.0 + 0.2;
                if changed || self.recorded.is_none() || soon || self.hurry {
                    self.recorded = done;
                } else if !changed {
                    return;
                }
            }
            // Between takes there is time for the curve, but not for one with
            // every step of a pot that something moves.
            if !(changed || full) && self.wants_response && self.response_asked != curve && self.response_age > 0.2 {
                let inputs = rests.into_iter().map(|v| vec![v]).collect();
                twin.order(Order { inputs, what: What::Response, ..base });
                (self.response_asked, self.response_age) = (curve, 0.0);
                return;
            }
            if !(changed || full) {
                return;
            }
            let Some(c) = self.recorded.as_ref().filter(|c| c.signals[0].len() >= need) else { return };
            let of = |f: &Feed| match f {
                Feed::Level(v) => vec![*v; need],
                Feed::Probe(i) => c.signals.get(*i).map_or(vec![0.0; need], |x| x[..need].to_vec()),
            };
            twin.order(Order { state: Some(c.state.clone()), inputs: feeds.iter().map(of).collect(), lead: 64, ..base });
            self.asked = key;
        } else if changed {
            // Long enough for coupling capacitors to charge.
            let periods = ((0.15 * sample_rate) as usize).div_ceil(window.max(1));
            let (lead, hz) = (periods * window, self.tone_hz());
            let mut heard = 0;
            let of = ports.iter().zip(feeds).map(|(p, f)| match f {
                Feed::Level(v) => vec![*v; lead + window],
                Feed::Probe(_) => {
                    heard += 1;
                    let hz = hz * if heard == 2 { 1.5 } else { 1.0 };
                    (0..lead + window).map(|i| self.wave(p, hz * i as f32 / sample_rate)).collect()
                }
            });
            let inputs = of.collect();
            if let Some(t) = &mut self.twin {
                t.order(Order { inputs, lead, ..base });
            }
            self.asked = key;
        } else if self.wants_response && self.response_asked != curve {
            let inputs = rests.into_iter().map(|v| vec![v]).collect();
            twin.order(Order { inputs, what: What::Response, ..base });
            self.response_asked = curve;
        }
    }

    /// The test tone after `cycles`. Trigger inputs get short pulses.
    fn wave(&self, port: &PortInfo, cycles: f32) -> f32 {
        let name = port.name.to_lowercase();
        let x = cycles.fract();
        if name.contains("trig") || name.contains("gate") || name.contains("hit") {
            return if cycles % 2.0 < 0.2 { 1.0 } else { 0.0 };
        }
        if port.min >= 0.0 {
            return port.default;
        }
        self.level
            * match self.shape {
                Shape::Sine => (x * std::f32::consts::TAU).sin(),
                Shape::Saw => 1.0 - 2.0 * x,
                Shape::Square => if x < 0.5 { 1.0 } else { -1.0 },
            }
    }

    fn receive(&mut self, patient: bool, s: &Setup) {
        let Some(twin) = &mut self.twin else { return };
        for r in twin.collect(patient) {
            match r {
                Reply::Take(t) => {
                    self.broken = None;
                    let same = self.take.as_ref().is_some_and(|old| (old.print, old.song) == (t.print, t.song));
                    let wait = self.hears_song() && same && !self.is_live() && t.print == s.print && !std::mem::take(&mut self.hurry);
                    if wait && self.speed != STOP { self.next = Some(t) } else { self.show(t, s) }
                }
                Reply::Response { nyquist, db } => self.response = Some((nyquist, db)),
                Reply::Broken { print, why } if print == s.print => {
                    self.broken = Some(why);
                    self.take = None;
                    self.next = None;
                }
                Reply::Broken { .. } => {}
            }
        }
    }

    /// Put a take on the scope, at the same place of the picture.
    fn show(&mut self, t: Arc<Take>, s: &Setup) {
        let place = (self.at - self.start as f32) / self.shown.max(1) as f32;
        self.shown = ((self.window() / t.step) as usize).clamp(1, t.columns);
        let free = t.columns - self.shown;
        self.start = s.trigger.filter(|_| free > 0).map_or(0, |n| t.trigger(n)).min(free);
        self.at = self.start as f32 + place.clamp(0.0, 1.0) * self.shown as f32;
        self.next = None;
        let supply = s.board.circuit.parts.iter().map(|p| match p.kind {
            PartKind::Rail(v) | PartKind::Battery(v) => v.abs() as f32,
            _ => 0.0,
        });
        self.motion.limit = Some(supply.fold(t.mean().top(), f32::max));
        self.take = Some(t);
    }

    fn play(&mut self, ui: &mut Ui, s: &Setup, dt: f32) {
        let Some(t) = self.take.clone().filter(|t| t.print == s.print) else { return };
        let (_, slow) = SPEEDS[self.speed];
        if self.is_live() {
            self.at = (self.start + self.shown) as f32;
            if self.hears_song() {
                self.now.follow(s.board, &self.raw[..self.raw_len], dt);
            } else {
                self.now = t.mean().clone();
            }
        } else {
            self.at += dt * slow / t.step;
            let end = (self.start + self.shown) as f32;
            if self.at >= end {
                let over = (self.at - end) % self.shown as f32;
                if let Some(next) = self.next.take() {
                    self.show(next, s);
                }
                self.at = self.start as f32 + over;
            }
            t.at(self.at, &mut self.now);
        }
        self.now.turns = s.board.circuit.parts.iter().map(|p| {
            let port = super::node::port_of(s.circuit, p.id);
            port.and_then(|i| self.port(i)).unwrap_or(crate::parts::schematic::turn(&p.kind))
        }).collect();
        self.motion.advance(s.board, &self.now, if self.speed == STOP { 0.0 } else { dt });
        let runs = self.speed != STOP && (self.motion.alive() || !self.is_live());
        if runs {
            ui.request_redraw();
        }
    }
}
