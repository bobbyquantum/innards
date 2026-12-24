//! Which sound a sampler plays on which key and how hard it is struck. Keys
//! run across, strength runs up, so layers lie on top of each other; below
//! are the keys to play and everything about the zone that is chosen.

mod fields;
mod map;

use innards_dsp::{Config, Zone};
use innards_engine::{NodeId, level_key, node_key};
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::{Button, ScrollArea};
use innards_ui::{Align, Icon, Key, Rect, Ui, rect, vec2};

use crate::desk::{Desk, Place};
use crate::parts::pick::Wish;
use crate::parts::zones::{self, At, Sampler};
use map::Drag;

#[derive(Default)]
pub struct Zones {
    of: Option<Sampler>,
    chosen: Option<usize>,
    /// Keys shown, first and last. It stays while zones are dragged about.
    range: (u8, u8),
    every_key: bool,
    drag: Option<Drag>,
    /// Counts gestures: each is an undo step of its own.
    stroke: u64,
    /// The key held down with the mouse.
    down: Option<u8>,
    /// Bring the chosen zone into view.
    reveal: bool,
    /// How much each zone sounds.
    lit: Vec<f32>,
    /// Waveform of the chosen zone: name, columns, peaks.
    wave: Option<(String, u32, Vec<[f32; 2]>)>,
}

const STRIP: f32 = 44.0;
const KEYS: f32 = 56.0;
/// Width of a key that has room for the name of a drum.
const NAMED: f32 = 42.0;

/// What is shown and where.
struct Scene {
    sampler: Sampler,
    track: u64,
    zones: Vec<Zone>,
    kit: bool,
    hue: Hue,
}

/// Whole octaves around every zone, two at least. A kit begins and ends with
/// its drums, with a little room beside them.
fn span(zones: &[Zone], kit: bool) -> (u8, u8) {
    let lo = zones.iter().map(|z| z.lo).min().unwrap_or(48);
    let hi = zones.iter().map(|z| z.hi).max().unwrap_or(71);
    if kit {
        let first = lo.saturating_sub(2).min(104);
        return (first, hi.saturating_add(2).max(first + 23).min(127));
    }
    let first = (lo / 12 * 12).min(96);
    let last = (hi / 12 * 12 + 11).max(first + 23).min(127);
    (first, last)
}

/// One recording for the whole keyboard, written as a zone that can be edited.
fn spelled_out(c: &mut Config, root: f32, looped: bool) {
    if let Some(sample) = c.sample.take().filter(|_| c.zones.is_empty()) {
        c.zones.push(Zone { sample, root, looped, ..Default::default() });
    }
}

impl Zones {
    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, r: Rect, device: u64, path: &[NodeId], node: NodeId) {
        let sampler = Sampler { device, path: path.to_vec(), node };
        let Some((config, track, hue)) = desk.p.device(device).and_then(|(t, _)| {
            Some((sampler.config(&desk.p)?.clone(), t.id, crate::parts::hue_of(t)))
        }) else {
            return;
        };
        let kit = zones::is_kit(&desk.p, device);
        if self.of.as_ref() != Some(&sampler) {
            self.let_go(desk, track);
            let chosen = (!config.zones.is_empty()).then_some(0);
            let range = span(&config.zones, kit);
            *self = Self { of: Some(sampler.clone()), chosen, range, stroke: self.stroke, reveal: true, ..Self::default() };
        }
        let s = Scene { sampler, track, zones: config.zones.clone(), kit, hue };
        self.chosen = self.chosen.filter(|i| *i < s.zones.len());
        if self.drag.is_none() {
            let (lo, hi) = span(&s.zones, kit);
            self.range = if self.every_key { (0, 127) } else { (self.range.0.min(lo), self.range.1.max(hi)) };
        }
        self.listen(ui, desk, &s);

        let mut r = r;
        self.strip(ui, desk, &s, r.take_top(STRIP));
        let narrow = r.w < 900.0;
        let mut foot = r.take_bottom(if narrow { 262.0 } else { 178.0 });
        let hair = ui.p.hair();
        ui.p.hline(foot.x, foot.right(), foot.y, hair, theme::EDGE);
        foot = foot.inset_xy(16.0, 12.0);
        let body = r.inset_xy(16.0, 10.0);
        let whole = config.zones.is_empty().then_some(config.sample.as_deref()).flatten();
        // Drums need room for their names.
        let count = (self.range.1 - self.range.0 + 1) as f32;
        let w = if kit && !self.every_key { body.w.max(count * NAMED) } else { body.w };
        let show = self.chosen.and_then(|i| s.zones.get(i)).filter(|_| std::mem::take(&mut self.reveal));
        let part = show.map(|z| {
            let x = |k: u8| (k - self.range.0) as f32 * w / count;
            rect(x(z.lo.max(self.range.0)) - w / count, 0.0, (z.hi - z.lo + 3) as f32 * w / count, 1.0)
        });
        ScrollArea::new("zones").horizontal().scroll_to(part).show(ui, body, |ui, c| {
            let mut c = rect(c.x, c.y, w, c.h);
            let keys = c.take_bottom(KEYS);
            c.take_bottom(3.0);
            self.map(ui, desk, &s, c);
            self.keys(ui, desk, &s, keys);
            vec2(w, body.h)
        });
        if let Some(name) = whole {
            self.one_for_all(ui, desk, &s, body, name);
        }
        match self.chosen.filter(|i| *i < s.zones.len()) {
            Some(i) => self.fields(ui, desk, &s, i, foot, narrow),
            None => {
                let text = if s.zones.is_empty() { "Drop a sound on a key, or add one." } else { "Click a zone to change it." };
                ui.p.text_in(foot, Align::Center, &ui.hands(text), &theme::body().color(theme::BONE_DIM));
            }
        }
        self.shortcuts(ui, desk, &s);
    }

    /// Esc lets go of a zone being dragged before it leads upwards.
    pub fn wants_escape(&self) -> bool {
        self.drag.is_some()
    }

    fn strip(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, r: Rect) {
        let hair = ui.p.hair();
        ui.p.hline(r.x, r.right(), r.bottom(), hair, theme::EDGE);
        let mut r = r.inset_xy(16.0, 8.0);
        let w = ui.p.text_in(r, Align::Left, "Sounds on the keys", &theme::title());
        r.skip_left(w + 14.0);
        let add = Button::new("Add a sound…").with_icon(Icon::Plus).tip("Add a sound", if innards_host::WEB { "On the next free key. Or drop one on a key, from the browser here or a folder." } else { "On the next free key. Or drop one on a key, from the browser or the Finder." });
        let aw = add.width(ui, r.h);
        let at = r.take_right(aw);
        if add.show(ui, at).clicked {
            let key = self.free_key(s);
            let to = s.sampler.at(At::Pad(key));
            self.chosen = None;
            desk.pick = Some(Wish { to, near: ui.p.to_window().apply_rect(at) });
        }
        r.take_right(8.0);
        let all = Button::new("Every key").on(self.every_key).tip("Every key", "Show the whole keyboard, or only the octaves in use.");
        let w = all.width(ui, r.h);
        if all.show(ui, r.take_right(w)).clicked {
            self.every_key = !self.every_key;
            self.range = span(&s.zones, s.kit);
            self.reveal = true;
        }
        r.take_right(12.0);
        let facts = match s.zones.len() {
            0 => String::new(),
            1 => "1 zone  ·  drag its edges and corners".into(),
            n => format!("{n} zones  ·  higher is struck harder"),
        };
        let faint = theme::small().color(theme::BONE_DIM);
        let facts = ui.p.ellipsize(&facts, &faint, r.w);
        ui.p.text_in(r, Align::Left, &facts, &faint);
    }

    /// After the last one in use, or the first that has nothing.
    fn free_key(&self, s: &Scene) -> u8 {
        let taken = |k: u8| s.zones.iter().any(|z| (z.lo..=z.hi).contains(&k));
        let from = self.chosen.and_then(|i| s.zones.get(i)).map_or(if s.kit { 36 } else { 60 }, |z| z.hi);
        (from..=127).chain((0..from).rev()).find(|k| !taken(*k)).unwrap_or(from)
    }

    /// A single recording has no zones yet.
    fn one_for_all(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene, r: Rect, name: &str) {
        let text = format!("{} plays on every key.", crate::parts::sample_name(name));
        let line = Rect::from_center(r.center() - vec2(0.0, 20.0), r.w, 20.0);
        ui.p.text_in(line, Align::Center, &text, &theme::body());
        let b = Button::new("Make it a zone").primary().tip("Make it a zone", "It sounds the same, and can then be given a range of keys, with other sounds beside it.");
        let at = Rect::from_center(r.center() + vec2(0.0, 16.0), b.width(ui, 28.0), 28.0);
        if b.show(ui, at).clicked {
            let (root, looped) = desk.p.samples.get(name).map_or((60.0, false), |s| (s.root, s.loop_points.is_some()));
            desk.edit("Make a zone", |p| s.sampler.change(p, |c| spelled_out(c, root, looped)));
            self.chosen = Some(0);
        }
    }

    /// Which zones sound now.
    fn listen(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene) {
        let mut out = [0.0; 96];
        let chip = node_key(level_key(&s.sampler.path), s.sampler.node);
        let n = desk.watch(s.sampler.device, chip, &mut out);
        self.lit.resize(s.zones.len(), 0.0);
        let fall = (-ui.dt() * 9.0).exp();
        self.lit.iter_mut().for_each(|l| *l *= fall);
        for z in out[..n].chunks_exact(3) {
            if let Some(l) = self.lit.get_mut(z[0] as usize) {
                *l = l.max(z[2].min(1.0));
            }
        }
        if desk.playing() || self.lit.iter().any(|l| *l > 0.01) {
            ui.request_redraw();
        }
    }

    fn let_go(&mut self, desk: &Desk, track: u64) {
        if let Some(k) = self.down.take() {
            desk.studio.live(track, innards_engine::Event::off(k));
        }
    }

    fn shortcuts(&mut self, ui: &mut Ui, desk: &mut Desk, s: &Scene) {
        let Some(i) = self.chosen.filter(|_| self.drag.is_none() && !ui.is_typing()) else { return };
        if ui.key_pressed(Key::Delete) || ui.key_pressed(Key::Backspace) {
            self.remove(desk, s, i);
        }
    }

    fn remove(&mut self, desk: &mut Desk, s: &Scene, i: usize) {
        desk.edit("Remove zone", |p| s.sampler.change(p, |c| _ = (i < c.zones.len()).then(|| c.zones.remove(i))));
        self.chosen = None;
    }

    /// The upper half of its strengths becomes a zone of its own.
    fn split_by_strength(&mut self, desk: &mut Desk, s: &Scene, i: usize) {
        desk.edit("Add layer", |p| {
            s.sampler.change(p, |c| {
                let middle = ((c.zones[i].vel_lo + c.zones[i].vel_hi) * 50.0).round() / 100.0;
                let hard = Zone { vel_lo: middle + map::STEP, ..c.zones[i].clone() };
                c.zones[i].vel_hi = middle;
                c.zones.push(hard);
            })
        });
        self.chosen = Some(s.zones.len());
    }

    /// Another zone in the same place that takes turns with it.
    fn take_turns(&mut self, desk: &mut Desk, s: &Scene, i: usize) {
        desk.edit("Add turn", |p| {
            s.sampler.change(p, |c| {
                if c.zones[i].round_robin == 0 {
                    let used = |g: u8| c.zones.iter().any(|z| z.round_robin == g);
                    c.zones[i].round_robin = (1..=255).find(|g| !used(*g)).unwrap_or(255);
                }
                c.zones.push(c.zones[i].clone());
            })
        });
        self.chosen = Some(s.zones.len());
    }

    /// Changes to one zone. Steps of one gesture are one undo step.
    fn change(&self, desk: &mut Desk, s: &Scene, i: usize, name: &str, f: impl FnOnce(&mut Zone)) {
        let key = crate::desk::id_of(&("zone", &s.sampler, i, name, self.stroke));
        desk.drag(name, key, |p| s.sampler.change(p, |c| _ = c.zones.get_mut(i).map(f)));
    }
}

/// Where the zones of a sampler are edited.
pub fn place(s: &Sampler) -> Place {
    Place::Zones { device: s.device, path: s.path.clone(), node: s.node }
}
