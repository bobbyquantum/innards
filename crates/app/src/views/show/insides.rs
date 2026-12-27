//! What is to be seen when nobody sings: the instruments, opened up. One has
//! the middle, where a camera flies through its wiring and down into its
//! circuits; the others that play are at the sides, as small x-rays, and wait
//! for their turn.

use std::collections::HashMap;

use innards_engine::Port;
use innards_song::Tick;
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::trigger;
use innards_ui::{Align, Paint, Rect, Ui, Vec2, rect, smoothstep, vec2};

use super::output;
use super::machine::{Machine, film, signals};
use super::score::{Lane, Score};
use super::stage::Live;
use super::tour;
use crate::desk::Desk;
use crate::parts::nodeface;
use crate::parts::plate::wiring::level;

/// Instruments on each side.
const SIDE: usize = 3;
/// Cables of a small picture that are measured.
const LIT: usize = 8;
/// Somebody comes this much before their first note, and stays so long.
const EARLY: f32 = 0.5;
const LATE: f32 = 2.5;

#[derive(Default)]
pub struct Insides {
    /// By device of the instrument.
    machines: HashMap<u64, Machine>,
    seats: HashMap<u64, Seat>,
}

#[derive(Default)]
struct Seat {
    at: Option<Rect>,
    seen: f32,
    /// 0: a small picture; 1: opened up in the middle.
    open: f32,
    lights: Vec<(Port, f32)>,
    wave: Vec<f32>,
}

/// Where the pictures may be.
pub struct Room {
    middle: Rect,
    /// None on small screens.
    sides: Option<[Rect; 2]>,
}

/// The song at this moment.
pub struct Scene<'a> {
    pub score: &'a Score,
    pub live: &'a [Live<'a>],
    pub now: f32,
    pub tick: f64,
    /// Seconds of a shot.
    pub shot: f32,
    /// Somebody has the middle already.
    pub sung: bool,
}

impl Room {
    /// `bare`: no words need the bottom of the screen.
    pub fn new(r: Rect, tall: bool, simple: bool, bare: bool) -> Self {
        if tall {
            let w = r.w * 0.94;
            let middle = rect(r.center().x - w * 0.5, r.y + r.h * 0.10, w, (r.h * 0.36).min(w * 1.1));
            return Self { middle, sides: None };
        }
        let share = if simple { 0.80 } else { 0.60 };
        let w = r.w * share;
        let middle = rect(r.center().x - w * 0.5, r.y + r.h * 0.055, w, r.h * if bare { 0.53 } else { 0.47 });
        let gap = r.w * 0.018;
        let side = rect(r.x + gap, middle.y, middle.x - r.x - gap * 2.0, middle.h * 0.94);
        let sides = [side, Rect { x: middle.right() + gap, ..side }];
        Self { middle, sides: (!simple).then_some(sides) }
    }
}

impl Insides {
    /// This device is measured here.
    pub fn has(&self, device: u64) -> bool {
        self.opened().any(|m| m.has(device))
    }

    /// The latest moments of what an opened instrument plays.
    pub fn wave(&self, device: u64, out: &mut [f32]) -> bool {
        self.opened().any(|m| m.wave(device, out))
    }

    fn opened(&self) -> impl Iterator<Item = &Machine> {
        self.seats.iter().filter(|s| s.1.open > 0.0 && s.1.seen > 0.0).filter_map(|s| self.machines.get(s.0))
    }

    /// Returns whether anybody is there.
    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, room: &Room) -> bool {
        let score = s.score;
        let turn = score.turn(s.tick).filter(|_| !s.sung);
        let front = turn.map(|t| t.lane);
        // Whoever comes next is laid out in good time.
        let soon = score.turn(s.tick + score.shot as f64 * 2.0).map(|t| t.lane);
        for i in front.into_iter().chain(soon) {
            let l = &score.lanes[i];
            let (Some(d), Some(t)) = (l.device, desk.p.track(l.track)) else { continue };
            if self.machines.get(&d).is_none_or(|m| !m.is_of(t)) {
                self.machines.insert(d, Machine::of(t, &desk.p.samples));
            }
            if let Some(m) = self.machines.get_mut(&d).filter(|m| !m.is_ready()) {
                m.grow();
                ui.request_redraw();
                break;
            }
        }
        // The others keep their side.
        let plays = |l: &Lane| l.device.is_some() && l.mouth.is_none() && l.is_busy(s.now, EARLY, LATE);
        let band: Vec<usize> = (0..score.lanes.len()).filter(|i| score.lanes[*i].device.is_some() && score.lanes[*i].mouth.is_none()).collect();
        let mut sides: [Vec<usize>; 2] = Default::default();
        if room.sides.is_some() && !s.sung {
            for (k, i) in band.iter().enumerate().filter(|b| Some(*b.1) != front && plays(&score.lanes[*b.1])) {
                if sides[k % 2].len() < SIDE {
                    sides[k % 2].push(*i);
                }
            }
        }
        let dt = ui.dt();
        let mut order = band;
        // The one in the middle in front of the others, and before it those
        // on their way out.
        let open = |i: &usize| score.lanes[*i].device.and_then(|d| self.seats.get(&d)).map_or(0.0, |s| s.open);
        order.sort_by(|a, b| (Some(*a) == front).cmp(&(Some(*b) == front)).then(open(a).total_cmp(&open(b))));
        let mut any = false;
        for i in order {
            let lane = &score.lanes[i];
            let Some(device) = lane.device else { continue };
            let middle = Some(i) == front;
            let place = (0..2).find_map(|q| Some((q, sides[q].iter().position(|o| *o == i)?)));
            let to = match (place, room.sides) {
                _ if middle => Some(room.middle),
                (Some((q, k)), Some(r)) => Some(small(r[q], k)),
                _ => None,
            };
            let me = self.seats.entry(device).or_default();
            if me.seen < 0.01 && to.is_none() {
                *me = Seat::default();
                continue;
            }
            any = true;
            let near = 1.0 - (-5.0 * dt).exp();
            let at = match (me.at, to) {
                (Some(a), Some(to)) => a.lerp(to, near),
                // It opens towards us.
                (None, Some(to)) => to.centered(to.w * 0.92, to.h * 0.92),
                (Some(a), None) => a,
                (None, None) => continue,
            };
            me.at = Some(at);
            let ease = |x: &mut f32, to: f32, k: f32| {
                *x += (to - *x) * (1.0 - (-k * dt).exp());
                if (*x - to).abs() < 4e-3 {
                    *x = to;
                }
            };
            ease(&mut me.seen, if to.is_some() { 1.0 } else { 0.0 }, 5.0);
            let ready = self.machines.get(&device).is_some_and(Machine::is_ready);
            ease(&mut me.open, if middle && ready { 1.0 } else { 0.0 }, if middle { 3.5 } else { 9.0 });
            let loud = s.live.get(i).map_or(0.0, |l| l.level[0].max(l.level[1]));
            let (seen, open) = (me.seen, me.open);
            ui.opacity(seen, |ui| {
                let glow = at.w * 0.62;
                let light = lane.hue.base.alpha(0.05 + 0.10 * loud);
                ui.p.circle(at.center(), glow, Paint::radial(light, lane.hue.base.alpha(0.0), glow));
                film(ui, at, lane.hue, 0.6 + 0.4 * loud);
                if open < 1.0 {
                    ui.opacity(1.0 - open, |ui| me.small(ui, desk, lane, at));
                }
                if let (true, Some(m)) = (open > 0.0, self.machines.get_mut(&device)) {
                    ui.opacity(open, |ui| ui.inert(|ui| fly(ui, desk, m, s, i, at)));
                }
            });
            ui.name(&lane.name, at);
        }
        any
    }
}

/// The place of the `k`-th picture at a side.
fn small(r: Rect, k: usize) -> Rect {
    let room = rect(r.x, r.y + r.h / SIDE as f32 * k as f32, r.w, r.h / SIDE as f32);
    room.inset_xy(0.0, r.h * 0.02)
}

/// Through the opened machine.
fn fly(ui: &mut Ui, desk: &mut Desk, m: &mut Machine, s: &Scene, lane: usize, r: Rect) {
    let hue = s.score.lanes[lane].hue;
    // On its way out it stays with its own last turn.
    let turns = s.score.turns.iter().rev();
    let Some(turn) = turns.clone().find(|t| t.lane == lane && t.start as f64 <= s.tick).or(turns.clone().next_back()) else { return };
    let next: Tick = s.score.turns.iter().map(|t| t.start).find(|t| *t > turn.start).unwrap_or(Tick::MAX);
    let (shot, into) = s.score.shot(turn, s.tick.min(next as f64 - 1.0));
    let aspect = (r.w / r.h) as f64;
    let (look, stop) = tour::camera(&m.stops, &m.whole, aspect, turn.visit, shot, into, s.shot as f64);
    m.draw(ui, desk, r, look, hue);
    // Where we are, on a dark edge.
    let row = rect(r.x, r.bottom() - 26.0, r.w, 26.0);
    ui.p.fill(row, 0.0, Paint::vertical(theme::FILM.alpha(0.0), theme::FILM.alpha(0.9)));
    let names: Vec<String> = stop.and_then(|i| m.stops.get(i)).map_or(Vec::new(), |s| s.names.clone());
    path(ui, row.inset_xy(12.0, 0.0), &s.score.lanes[lane].name, &names, hue, smoothstep(0.0, 0.18, into as f32));
}

/// The way in: track › device › part.
fn path(ui: &mut Ui, r: Rect, track: &str, names: &[String], hue: Hue, seen: f32) {
    let st = theme::engraved().size(theme::T_SMALL);
    let mut x = r;
    let used = ui.p.text_in(x, Align::Left, track, &st.color(hue.base));
    x.skip_left(used + 8.0);
    for (i, n) in names.iter().enumerate() {
        let last = i + 1 == names.len();
        let c = if last { theme::BONE } else { theme::BONE_DIM }.alpha(seen);
        let w = ui.p.text_width(n, &st) + 18.0;
        if w > x.w {
            break;
        }
        let y = x.center().y;
        let ink = (1.0, theme::BONE_FAINT.alpha(seen));
        ui.p.polyline(&[vec2(x.x, y - 3.0), vec2(x.x + 3.0, y), vec2(x.x, y + 3.0)], ink);
        x.skip_left(10.0);
        ui.p.text_in(x, Align::Left, n, &st.color(c));
        x.skip_left(w - 10.0);
    }
}

impl Seat {
    /// The wiring from afar, lit by what runs through it, with the sound
    /// that comes out right across it.
    fn small(&mut self, ui: &mut Ui, desk: &mut Desk, lane: &Lane, r: Rect) {
        let Some((_, d)) = lane.device.and_then(|d| desk.p.device(d)) else { return };
        let (id, patch) = (d.id, d.patch.clone());
        let key = innards_engine::level_key(&[]);
        // One that is opened up is measured there.
        if self.open <= 0.0 {
            if let Some(at) = output(&patch) {
                let mut x = [0.0f32; 2048];
                self.wave.clear();
                if desk.probe(id, at, &mut x) {
                    level(&mut x);
                    // It stands still, as on a scope.
                    let from = trigger(&x[..1024]);
                    self.wave.extend(x[from..from + 1024].iter().step_by(8));
                }
            }
            if self.lights.is_empty() {
                self.lights = signals(&patch).into_iter().take(LIT).map(|p| (p, 0.0)).collect();
            }
            let mut x = [0.0f32; 256];
            for (port, light) in &mut self.lights {
                let to = if desk.probe(id, (innards_engine::node_key(key, port.node), port.port), &mut x) {
                    let (lo, hi) = x.iter().fold((f32::MAX, f32::MIN), |m, v| (m.0.min(*v), m.1.max(*v)));
                    ((hi - lo) * 0.5).clamp(0.0, 1.0).sqrt()
                } else {
                    0.0
                };
                *light = if to > *light { to } else { *light + (to - *light) * (1.0 - (-6.0 * ui.dt()).exp()) };
            }
        }
        let light = |p: Port| self.lights.iter().find(|l| l.0 == p).map_or(0.0, |l| l.1);
        let foot = 16.0;
        let inner = Rect { h: r.h - foot, ..r }.inset_xy(8.0, 6.0);
        nodeface::xray(&mut ui.p, &patch, inner, lane.hue, 0.55, &light);
        if self.wave.len() > 1 {
            let n = self.wave.len() as f32 - 1.0;
            let line: Vec<Vec2> = self.wave.iter().enumerate().map(|(i, v)| vec2(inner.x + inner.w * i as f32 / n, inner.center().y - v * inner.h * 0.40)).collect();
            ui.p.with_glow(0.8, |p| p.polyline(&line, (1.3, lane.hue.bright.alpha(0.9))));
        }
        let st = theme::engraved().color(lane.hue.base);
        let label = rect(r.x + 8.0, r.bottom() - foot - 2.0, r.w - 16.0, foot);
        let name = ui.p.ellipsize(&lane.name, &st, label.w);
        ui.p.text_in(label, Align::Left, &name, &st);
    }
}
