//! An instrument with its effects, opened up: the same wiring as on the
//! wiring screen, but with every sub-patch and circuit open in its place, so
//! that a camera can fly right down into them.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use innards_engine::{NodeId, NodeKind, Patch, Port, Prim, Signal, level_key, node_key};
use innards_dsp::{Sample, SamplePool};
use innards_host::work;
use innards_song::{Device, Track};
use innards_ui::theme::{self, Hue};
use innards_ui::{Cable, CableKind, Rect, Transform, Ui, Vec2, smoothstep, vec2};

use super::tour::{Area, Look, Stop};
use crate::desk::Desk;
use crate::parts::nodeface::{self, Live, Outline, Role, Scene, Shape, Style};
use crate::parts::probes::Probes;
use crate::parts::{lanes, schematic};

/// Between two devices.
const APART: f64 = 160.0;
/// Smaller than this, a patch is only its outline.
const FAR: f32 = 0.12;
/// From here on a sub-patch shows its real insides.
const NEAR: f32 = 0.17;
/// How deep it opens.
const DEEP: usize = 5;

/// One wiring in its place.
struct Level {
    path: Vec<NodeId>,
    key: u64,
    patch: Arc<Patch>,
    scene: Scene,
    /// Where its zero is in the units of the machine, and its scale there.
    zero: [f64; 2],
    scale: f64,
    inside: HashMap<NodeId, usize>,
}

struct Unit {
    id: u64,
    name: String,
    patch: Arc<Patch>,
    /// The outermost first.
    levels: Vec<Level>,
    probes: Probes,
    /// Light of notes that have just arrived.
    struck: HashMap<u64, f32>,
}

/// A wiring that has no place yet.
struct Job {
    unit: usize,
    path: Vec<NodeId>,
    patch: Arc<Patch>,
}

/// A wiring laid out, and the small picture of it.
type Made = (Scene, Outline);

/// How loud a sound is from its beginning to its end, 0..1.
fn shape_of(x: &Sample) -> Vec<f32> {
    let v: Vec<f32> = x.overview(0, x.len(), 160).into_iter().map(|(a, b)| a.abs().max(b.abs())).collect();
    let peak = v.iter().copied().fold(1e-3, f32::max);
    v.iter().map(|x| x / peak).collect()
}

fn lay_out(p: &Patch) -> Made {
    let s = Scene::new(p, &mut HashMap::new());
    let o = Outline::of(&s);
    (s, o)
}

/// This wiring and all in it, from the outside in.
fn all_in(unit: usize, path: Vec<NodeId>, patch: &Arc<Patch>, out: &mut VecDeque<Job>) {
    out.push_back(Job { unit, path: path.clone(), patch: patch.clone() });
    if path.len() < DEEP {
        for n in &patch.nodes {
            if let NodeKind::Sub(s) = &n.kind {
                all_in(unit, [&path[..], &[n.id]].concat(), s, out);
            }
        }
    }
}

pub struct Machine {
    units: Vec<Unit>,
    jobs: VecDeque<Job>,
    /// They come in the order of `jobs`, from a thread of their own: a big
    /// one takes longer than a frame.
    made: Option<Receiver<Made>>,
    pub stops: Vec<Stop>,
    /// The instrument itself.
    pub whole: Area,
    samples: HashMap<String, Vec<f32>>,
    shapes: Receiver<(String, Vec<f32>)>,
}

/// How a level lies on the screen.
#[derive(Clone, Copy)]
struct View {
    look: Look,
    middle: Vec2,
    scale: f64,
}

impl View {
    fn of(&self, l: &Level) -> Transform {
        let at = |i: usize, to: f64| ((l.zero[i] - to) * self.scale) as f32;
        Transform { offset: self.middle + vec2(at(0, self.look.x), at(1, self.look.y)), scale: (l.scale * self.scale) as f32 }
    }
}

impl Level {
    fn area(&self, r: Rect) -> Area {
        let at = |i: usize, v: f32| self.zero[i] + v as f64 * self.scale;
        Area { x: at(0, r.x), y: at(1, r.y), w: r.w as f64 * self.scale, h: r.h as f64 * self.scale }
    }
}

/// Where a part has its picture.
fn window(i: &nodeface::Item) -> Rect {
    i.face.picture.translate(i.at).inset_xy(8.0, 7.0)
}

/// What is heard of a track, in order.
fn chain(t: &Track) -> impl Iterator<Item = &Device> {
    t.instrument.iter().chain(&t.inserts).filter(|d| !d.bypass)
}

impl Machine {
    pub fn of(t: &Track, pool: &SamplePool) -> Self {
        let unit = |d: &Device| Unit {
            id: d.id,
            name: d.name.clone(),
            patch: d.patch.clone(),
            levels: Vec::new(),
            probes: Probes::default(),
            struck: HashMap::new(),
        };
        let units: Vec<Unit> = chain(t).map(unit).collect();
        let mut jobs = VecDeque::new();
        units.iter().enumerate().for_each(|(i, u)| all_in(i, Vec::new(), &u.patch, &mut jobs));
        let mut sounds: Vec<_> = jobs.iter().flat_map(|j| &j.patch.nodes).filter_map(sample_of).collect();
        sounds.sort();
        sounds.dedup();
        let sounds: Vec<_> = sounds.into_iter().filter_map(|s| pool.get(&s).cloned().map(|x| (s, x))).collect();
        let (tx, shapes) = channel();
        let measure = move || sounds.into_iter().for_each(|(s, x)| _ = tx.send((s, shape_of(&x))));
        let wait = nodeface::layouts::are_waited_for();
        if wait { measure() } else { work::spawn(measure) }
        let made = (!wait).then(|| {
            let (tx, rx) = channel();
            let worker = work::Worker::new(move |p: Arc<Patch>| tx.send(lay_out(&p)).is_ok());
            jobs.iter().for_each(|j| _ = worker.send(j.patch.clone()));
            rx
        });
        Self { units, jobs, made, stops: Vec::new(), whole: Area { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }, samples: HashMap::new(), shapes }
    }

    pub fn is_of(&self, t: &Track) -> bool {
        self.units.len() == chain(t).count() && self.units.iter().zip(chain(t)).all(|(u, d)| u.id == d.id && Arc::ptr_eq(&u.patch, &d.patch))
    }

    /// Is this device on show?
    pub fn has(&self, device: u64) -> bool {
        self.units.iter().any(|u| u.id == device)
    }

    pub fn is_ready(&self) -> bool {
        self.jobs.is_empty()
    }

    /// Put in its place what has been laid out since the last frame.
    pub fn grow(&mut self) {
        if self.jobs.is_empty() {
            return;
        }
        let made: Vec<Made> = match &self.made {
            Some(rx) => rx.try_iter().collect(),
            None => self.jobs.iter().map(|j| lay_out(&j.patch)).collect(),
        };
        for (scene, outline) in made {
            if let Some(j) = self.jobs.pop_front() {
                nodeface::keep_outline(&j.patch, outline);
                self.open(j, scene);
            }
        }
        if self.jobs.is_empty() {
            self.survey();
        }
    }

    fn open(&mut self, j: Job, scene: Scene) {
        let b = scene.bounds;
        let up = &self.units[j.unit].levels;
        let parent = j.path.split_last().map(|(n, above)| (*n, up.iter().position(|l| l.path == above)));
        let (zero, scale) = match parent {
            None => {
                // In a row, the middles in one line.
                let end = |u: &Unit| u.levels.first().map(|l| l.area(l.scene.bounds)).map(|a| a.x + a.w + APART);
                let x = self.units[..j.unit].iter().filter_map(end).fold(0.0, f64::max);
                ([x - b.x as f64, -b.center().y as f64], 1.0)
            }
            Some((n, p)) => {
                // Exactly where the part has the small picture of it.
                let Some(up) = p.map(|p| &up[p]) else { return };
                let Some(r) = up.scene.get(n).map(window) else { return };
                let k = nodeface::outline_scale(b, r) as f64;
                let at = |i: usize, r: f32, b: f32| up.zero[i] + (r as f64 - b as f64 * k) * up.scale;
                ([at(0, r.center().x, b.center().x), at(1, r.center().y, b.center().y)], up.scale * k)
            }
        };
        let levels = &mut self.units[j.unit].levels;
        let me = levels.len();
        if let Some((n, Some(p))) = parent {
            levels[p].inside.insert(n, me);
        }
        levels.push(Level { key: level_key(&j.path), path: j.path, patch: j.patch, scene, zero, scale, inside: HashMap::new() });
    }

    /// Find out what there is to see.
    fn survey(&mut self) {
        let mut stops = Vec::new();
        for (i, u) in self.units.iter().enumerate() {
            let Some(l) = u.levels.first() else { continue };
            let area = l.area(l.scene.bounds);
            let names = vec![u.name.clone()];
            if i == 0 {
                self.whole = area;
            } else {
                stops.push(Stop { area, air: 1.08, board: false, names: names.clone() });
            }
            look_around(u, 0, &names, &mut stops);
        }
        self.stops = stops;
    }

    /// All of it in `r`, as the camera sees it from `look`.
    pub fn draw(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, look: Look, hue: Hue) {
        let view = View { look, middle: r.center(), scale: r.w as f64 / look.w };
        let seen = |l: &Level| view.of(l).apply_rect(l.scene.bounds).inset(-30.0).intersects(r);
        let mut ends: Option<Vec2> = None;
        self.samples.extend(self.shapes.try_iter());
        for u in &mut self.units {
            let Some(l) = u.levels.first() else { continue };
            let here = view.of(l);
            // The cable from the device before.
            let y = |want: fn(&Shape) -> bool| {
                let ys: Vec<f32> = l.scene.items.iter().filter(|i| want(&i.face.shape)).map(|i| i.rect().center().y).collect();
                (!ys.is_empty()).then(|| ys.iter().sum::<f32>() / ys.len() as f32)
            };
            let b = l.scene.bounds;
            let (from, to) = (y(|s| *s == Shape::Output).unwrap_or(b.center().y), y(|s| *s == Shape::Input).unwrap_or(b.center().y));
            let wave = u.probes.get(first_in(l)).map(|t| t.shape.clone()).unwrap_or_default();
            if let Some(a) = ends.replace(here.apply(vec2(b.right(), from))) {
                let to = here.apply(vec2(b.x, to));
                let k = here.scale.clamp(0.4, 2.5);
                let cable = Cable::new(a, to, hue).signal(&wave).swing(9.0 * k).width(2.2 * k);
                ui.p.with_clip(r, 0.0, |p| cable.draw(p));
            }
            if !seen(l) {
                continue;
            }
            u.probes.update(ui.time(), u.id, &mut desk.studio);
            let Some((track, device)) = desk.p.device(u.id) else { continue };
            let mut at = Site { desk, track, device, levels: &u.levels, probes: &mut u.probes, struck: &mut u.struck, samples: &self.samples, view, hue, clip: r };
            ui.scope(u.id, |ui| at.level(ui, 0, r));
        }
    }

    /// The latest moments of what the instrument plays.
    pub fn wave(&self, device: u64, out: &mut [f32]) -> bool {
        let of = |u: &Unit| {
            let l = u.levels.first()?;
            let t = u.probes.get(last_out(l)?)?;
            let from = t.raw.len().checked_sub(out.len())?;
            out.copy_from_slice(&t.raw[from..]);
            Some(())
        };
        self.units.iter().find(|u| u.id == device).and_then(of).is_some()
    }
}

/// What comes into a patch.
fn first_in(l: &Level) -> (u64, usize) {
    let input = l.patch.nodes.iter().find(|n| matches!(n.kind, NodeKind::Input(0)));
    input.map_or((0, usize::MAX), |n| (node_key(l.key, n.id), 0))
}

/// What goes out of it.
fn last_out(l: &Level) -> Option<(u64, usize)> {
    let out = l.patch.nodes.iter().find(|n| matches!(n.kind, NodeKind::Output(0)))?;
    let e = l.patch.edges.iter().find(|e| e.to.node == out.id)?;
    Some((node_key(l.key, e.from.node), e.from.port))
}

fn sample_of(n: &innards_engine::Node) -> Option<String> {
    match &n.kind {
        NodeKind::Prim(Prim::Kernel(k)) => k.config.sample.clone().or(k.config.zones.first().map(|z| z.sample.clone())),
        _ => None,
    }
}

/// Parts that do their work without anything to look at.
const PLAIN: [&str; 6] = ["dcblock", "allpass", "slew", "quantize", "eqband", "tilt"];

fn look_around(u: &Unit, level: usize, names: &[String], stops: &mut Vec<Stop>) {
    let l = &u.levels[level];
    let mut order: Vec<&nodeface::Item> = l.scene.items.iter().filter(|i| i.face.shape.is_plate()).collect();
    // As the signal goes.
    order.sort_by(|a, b| a.at.x.total_cmp(&b.at.x));
    for i in order {
        let Some(n) = l.patch.node(i.id) else { continue };
        let names = [names, &[nodeface::name_of(n)]].concat();
        match &n.kind {
            NodeKind::Prim(Prim::Circuit { .. }) => stops.push(Stop { area: l.area(window(i)), air: 1.12, board: true, names }),
            NodeKind::Prim(Prim::Kernel(k)) if !PLAIN.contains(&k.kind.as_str()) => {
                stops.push(Stop { area: l.area(i.rect()), air: 1.45, board: false, names });
            }
            NodeKind::Sub(_) => {
                let Some(inner) = l.inside.get(&i.id) else { continue };
                let s = &u.levels[*inner];
                if s.scene.items.iter().filter(|i| i.face.shape.is_plate()).count() > 1 {
                    stops.push(Stop { area: s.area(s.scene.bounds), air: 1.1, board: false, names: names.clone() });
                }
                look_around(u, *inner, &names, stops);
            }
            _ => {}
        }
    }
}

/// One device while it is drawn.
struct Site<'a> {
    desk: &'a Desk,
    track: &'a Track,
    device: &'a Device,
    levels: &'a [Level],
    probes: &'a mut Probes,
    struck: &'a mut HashMap<u64, f32>,
    samples: &'a HashMap<String, Vec<f32>>,
    view: View,
    hue: Hue,
    /// The picture's frame, in the window.
    clip: Rect,
}

impl Site<'_> {
    fn knob(&self, name: &str, default: f32) -> f32 {
        let set = self.device.params.get(name).copied().unwrap_or(default);
        if self.track.automation.is_empty() {
            return set;
        }
        lanes::shown(self.desk, self.track, &innards_song::Target::Param { device: self.device.id, name: name.into() }, set)
    }

    fn tap(&self, key: (u64, usize)) -> Option<innards_engine::Tap> {
        self.desk.studio.device(self.device.id)?.info().signals.get(&key).copied()
    }

    /// What a socket gets right now.
    fn value(&self, l: &Level, from: Port) -> f32 {
        let key = (node_key(l.key, from.node), from.port);
        if let Some(t) = self.tap(key).filter(|t| t.signal == Signal::Const) {
            return t.value;
        }
        if let Some(t) = self.probes.get(key) {
            return t.value;
        }
        match l.patch.node(from.node).map(|n| &n.kind) {
            Some(NodeKind::Prim(Prim::Const(v))) => *v,
            Some(NodeKind::Prim(Prim::Param(s))) => self.knob(&s.name, s.default),
            _ => 0.0,
        }
    }

    /// Draw a level and all that is open in it, inside `clip` (in the window).
    fn level(&mut self, ui: &mut Ui, i: usize, clip: Rect) {
        let levels = self.levels;
        let l = &levels[i];
        let t = self.view.of(l);
        let zoom = t.scale;
        let on_screen = t.apply_rect(l.scene.bounds);
        if zoom < FAR {
            return self.outline(ui, l, on_screen);
        }
        ui.clip(clip, 0.0, |ui| {
            ui.transform(t, |ui| {
                self.cables(ui, l, zoom);
                self.parts(ui, l, zoom);
            });
        });
        // The insides, over their small pictures.
        for item in l.scene.items.iter().filter(|i| i.face.shape.is_plate()) {
            let glass = t.apply_rect(item.face.picture.translate(item.at));
            let frame = glass.intersect(clip);
            if frame.is_empty() || frame.w < 2.0 || frame.h < 2.0 {
                continue;
            }
            if let Some(inner) = l.inside.get(&item.id) {
                let seen = smoothstep(FAR, NEAR, self.view.of(&levels[*inner]).scale);
                if seen > 0.0 {
                    ui.opacity(seen, |ui| {
                        ui.p.fill(frame, 0.0, theme::FILM.mix(self.hue.ink, 0.12));
                        ui.scope(item.id, |ui| self.level(ui, *inner, frame));
                    });
                }
            } else if let Some(NodeKind::Prim(Prim::Circuit { circuit, .. })) = l.patch.node(item.id).map(|n| &n.kind) {
                let seen = smoothstep(220.0, 340.0, glass.w);
                if seen > 0.0 {
                    let live = self.probes.telemetry(node_key(l.key, item.id));
                    let detail = if glass.w > 620.0 { schematic::Detail::Full } else { schematic::Detail::Parts };
                    ui.opacity(seen, |ui| {
                        ui.p.fill(frame, 0.0, theme::FILM);
                        ui.clip(frame, 0.0, |ui| {
                            ui.scope(item.id, |ui| schematic::draw(ui, circuit, glass.inset(glass.w * 0.03), Some(live), detail));
                        });
                    });
                }
            }
        }
    }

    /// Seen from far away.
    fn outline(&mut self, ui: &mut Ui, l: &Level, r: Rect) {
        let Some(o) = nodeface::outline_soon(&l.patch) else { return };
        let key = |q: Port| (node_key(l.key, q.node), q.port);
        o.signals().for_each(|q| self.probes.want(key(q), 0.6));
        let light = |q: Port| self.probes.get(key(q)).map_or(0.0, |t| t.loud);
        ui.p.with_clip(self.clip, 0.0, |p| o.draw(p, r, self.hue, 0.8, &light));
    }

    fn cables(&mut self, ui: &mut Ui, l: &Level, zoom: f32) {
        let view = ui.p.clip_bounds();
        let now = ui.time();
        let voices = self.desk.studio.device(self.device.id).map_or(0, |d| d.sounding_voices());
        let strands = if voices == 0 { 3 } else { voices.clamp(2, 5) as usize };
        for w in &l.scene.wires {
            let cable = l.scene.cable(w);
            if !cable.reaches().inset(-24.0).intersects(view) {
                continue;
            }
            let e = w.edge;
            let key = (node_key(l.key, e.from.node), e.from.port);
            let (from, to) = (&l.scene.items[w.from].face, &l.scene.items[w.to].face);
            let from_knob = matches!(from.shape, Shape::Knob | Shape::Number);
            let event = from.outputs[e.from.port].role == Role::Trigger || to.inputs[e.to.port].role == Role::Trigger;
            let tap = self.tap(key).map(|t| t.signal);
            let trace = self.probes.get(key);
            let sound = if event { 0.0 } else { trace.map_or(0.0, |t| t.sound) };
            let kind = match tap {
                Some(Signal::Const) => CableKind::Constant,
                Some(Signal::Unused) => CableKind::Unused,
                _ if event => CableKind::Event(trace.is_some_and(|t| t.value > 0.5 && t.light > 0.1)),
                Some(Signal::Poly) => CableKind::Poly,
                _ => CableKind::Mono,
            };
            let slow = sound < 0.5;
            let (light, loud) = trace.map_or((0.0, 0.0), |t| (t.light, t.loud * t.light));
            let signal: Vec<f32> = match trace.filter(|t| t.light > 0.03 && !event) {
                Some(t) => t.shape.iter().map(|v| v * light).collect(),
                None => Vec::new(),
            };
            let (width, swing) = match (slow, from_knob) {
                (_, true) => (0.9, 1.5),
                (true, _) => (1.15, 2.5),
                (false, _) => (1.8 + 1.4 * loud, 9.0),
            };
            let most = if kind == CableKind::Poly { 1.7 } else { 2.6 };
            let width = width * (0.8 / zoom).clamp(1.0, most);
            let bright = match kind {
                CableKind::Unused => 1.0,
                _ if from_knob => 0.42,
                _ if slow => 0.55 + 0.3 * loud,
                _ => 0.5 + 0.7 * loud,
            };
            // A struck note runs along the cable as a bead of light.
            let tells = event || matches!(from.shape, Shape::Tag);
            let travel = (cable.from.distance(cable.to) / 1900.0).clamp(0.14, 0.5) as f64;
            let mut beads = [(9.0f32, 0.0f32); 4];
            let mut flash = 0.0f32;
            if let Some(t) = trace.filter(|_| tells) {
                for (b, (at, k)) in beads.iter_mut().zip(t.strikes.iter().rev()) {
                    let since = now - at;
                    *b = ((since / travel) as f32, *k * if event { 1.0 } else { 0.6 });
                    if event && since > travel {
                        flash = flash.max((-(since - travel) / 0.16).exp() as f32 * k);
                    }
                }
            }
            let old = self.struck.entry(node_key(l.key, e.to.node)).or_default();
            *old = old.max(flash);
            let cable = Cable { hue: self.hue, ..cable }.kind(kind).signal(&signal).swing(swing).width(width);
            let cable = cable.reach(if slow { 640.0 } else { 420.0 }).strands(if slow { strands.min(3) } else { strands }).beads(&beads);
            ui.p.with_opacity(bright.min(1.0), |p| cable.draw(p));
            self.probes.want(key, if from_knob { 1.0 } else if event { 3.5 } else { 2.0 + sound } + zoom.min(2.0));
        }
    }

    fn parts(&mut self, ui: &mut Ui, l: &Level, zoom: f32) {
        let view = ui.p.clip_bounds().inset(-20.0);
        for item in l.scene.items.iter().filter(|i| i.rect().intersects(view)) {
            let Some(n) = l.patch.node(item.id) else { continue };
            let (face, r) = (&item.face, item.rect());
            let key = node_key(l.key, item.id);
            let plate = face.shape.is_plate();
            if plate {
                self.probes.want_watch(key, 300.0 * zoom + r.w * r.h * 1e-4);
                (0..face.outputs.len()).for_each(|o| self.probes.want((key, o), 3.0 + zoom.min(2.0)));
            } else if face.shape == Shape::Tag {
                self.probes.want((key, 0), 2.5);
            }
            let value = |k: usize| match &face.inputs[k].rest {
                Some(rest) => rest.value,
                None => l.patch.edge_into(Port { node: item.id, port: k }).map_or(0.0, |e| self.value(l, e.from)),
            };
            let values: Vec<f32> = (0..face.inputs.len()).map(value).collect();
            let knob = match &n.kind {
                NodeKind::Prim(Prim::Param(s)) => self.knob(&s.name, s.default),
                _ => 0.0,
            };
            let inner = level_key(&[&l.path[..], &[item.id]].concat());
            if let NodeKind::Sub(s) = &n.kind
                && let Some(o) = nodeface::outline_soon(s)
            {
                o.signals().for_each(|q| self.probes.want((node_key(inner, q.node), q.port), 0.5));
            }
            let probes = &*self.probes;
            let inside = |q: Port| probes.get((node_key(inner, q.node), q.port)).map_or(0.0, |t| t.loud);
            // Idle parts step back while others sound.
            let loud = (0..face.outputs.len()).filter_map(|o| probes.get((key, o))).map(|t| t.loud).reduce(f32::max);
            let busy = match face.shape {
                Shape::Output | Shape::Input => 1.0,
                Shape::Knob | Shape::Number => 0.45,
                _ => loud.map_or(0.6, |v| (v * 5.0).min(1.0)),
            };
            let sample = sample_of(n).and_then(|s| self.samples.get(&s));
            let live = Live {
                inside: Some(&inside),
                values,
                knob,
                telemetry: probes.telemetry(key),
                outs: (0..face.outputs.len()).map(|o| probes.get((key, o)).map(|t| if t.sound > 0.5 { t.raw.as_slice() } else { t.history.as_slice() })).collect(),
                history: probes.get((key, 0)).map_or(&[], |t| &t.history),
                sample: sample.map_or(&[], |v| v),
                time: ui.time() as f32,
            };
            let struck = self.struck.remove(&key).unwrap_or(0.0);
            let style = Style { hue: self.hue, zoom, selected: false, hovered: false, fault: false, struck };
            if busy < 1.0 {
                // Nothing shines through a part that steps back.
                ui.p.fill(r, if plate { theme::R_PLATE } else { r.h * 0.5 }, theme::FILM);
            }
            ui.opacity(0.62 + 0.38 * busy, |ui| ui.scope(item.id, |ui| nodeface::draw(ui, n, face, item.at, &live, &style)));
            for (s, output) in face.inputs.iter().map(|s| (s, false)).chain(face.outputs.iter().map(|s| (s, true))).filter(|_| plate && zoom > 0.3) {
                let on = s.rest.is_none();
                let light = if output { loud.unwrap_or(0.0) } else { 0.0 };
                nodeface::socket(&mut ui.p, item.at + s.at, s.role, self.hue, on, light, 0.0);
            }
        }
    }
}

/// For a picture beside the stage: what runs through a wiring.
pub fn signals(p: &Patch) -> Vec<Port> {
    let mut out: Vec<Port> = Vec::new();
    for e in &p.edges {
        let quiet = p.node(e.from.node).is_none_or(|n| matches!(n.kind, NodeKind::Prim(Prim::Param(_) | Prim::Const(_))));
        if !quiet && !out.contains(&e.from) {
            out.push(e.from);
        }
    }
    out
}

/// The outermost frame of a picture: an exposed sheet of film.
pub fn film(ui: &mut Ui, r: Rect, hue: Hue, seen: f32) {
    let long = (r.h * 0.07).clamp(5.0, 14.0);
    ui.p.plate(r, 3.0, theme::FILM.mix(hue.ink, 0.16).alpha(0.88), ui.p.hair(), theme::EDGE);
    // Registration marks.
    for (c, d) in [(r.min(), vec2(1.0, 1.0)), (vec2(r.right(), r.y), vec2(-1.0, 1.0)), (vec2(r.x, r.bottom()), vec2(1.0, -1.0)), (r.max(), vec2(-1.0, -1.0))] {
        let ink = (1.2, hue.base.alpha(0.55 * seen));
        ui.p.line(c, c + vec2(d.x * long, 0.0), ink);
        ui.p.line(c, c + vec2(0.0, d.y * long), ink);
    }
}
