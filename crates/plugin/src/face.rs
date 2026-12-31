//! What somebody sees of the instrument: its front panel, drawn by the same
//! code as in innards.
//!
//! The panel belongs to a song with nothing else in it, which nobody hears.
//! It follows the [`Owner`], who has the knobs that count, and tells what
//! somebody does to it. Notes are played to it as well, so that its pictures
//! move.
//!
//! Behind the panel is the wiring, in the same views as in innards. Whatever
//! somebody changes there is told to the owner as a whole: see [`Inside`].

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use innards::desk::Listen;
use innards::desk::spares::{SPARES, Spares};
use innards::library::Library;
use innards::parts::hand::Hand;
use innards::parts::plate::{Act, Plate, Seat};
use innards::parts::travel::Travel;
use innards::parts::zones::Sampler;
use innards::parts::{dive, dress, place_name};
use innards::views::{Views, zones};
use innards::{Desk, Place};
use innards_engine::{Event, ParamSpec, Patch, VoiceMode};
use innards_song::pack::mentioned;
use innards_song::pedal::Pedal;
use innards_song::{Device, Project, TrackKind, param_specs};
use innards_ui::widgets::Button;
use innards_ui::{App, Command, Headless, Icon, Key, Rect, Toast, ToastKind, Transform, Ui, Vec2, rect, theme, vec2};

use crate::player::{Inside, Kind, Knob, fitting};

/// Places that everything else is in: the start of the app, which isn't here,
/// and the song, which is the panel.
const OUTSIDE: usize = 2;
/// Around the panel.
const MARGIN: f32 = 10.0;
/// The height at which it is laid out: as high and as wide as fits a screen.
const ROW: f32 = 640.0;
/// Seconds that the pictures go on after the last note: the longest release.
const RINGS: f32 = 12.0;
/// Frames per second while nothing moves: knobs may be turned elsewhere, and
/// notes come at any time.
const CALM: f32 = 1.0 / 30.0;
/// The panel is shown so much smaller or larger than it is laid out.
const ZOOM: std::ops::RangeInclusive<f32> = 0.3..=4.0;
/// Height of the bar over the wiring.
const BAR: f32 = 38.0;

/// How the instrument stands. Knobs go from 0 to 1, in the order of the kind,
/// and after them come the spare ones.
#[derive(Clone)]
pub struct Look {
    pub knobs: Vec<f64>,
    pub preset: Option<usize>,
    pub voice: VoiceMode,
    pub inside: Arc<Inside>,
}

impl std::fmt::Debug for Look {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Look({:?}, {:?}, {:?}, {:?})", self.knobs, self.preset, self.voice, self.inside.spares)
    }
}

impl PartialEq for Look {
    fn eq(&self, o: &Look) -> bool {
        (&self.knobs, self.preset, self.voice) == (&o.knobs, o.preset, o.voice) && Arc::ptr_eq(&self.inside, &o.inside)
    }
}

/// Who has the real knobs.
pub trait Owner {
    /// `None` if that can't be told at the moment.
    fn look(&mut self) -> Option<Look>;
    /// A hand is on this knob.
    fn grab(&mut self, knob: usize);
    fn turn(&mut self, knob: usize, to: f64);
    fn let_go(&mut self, knob: usize);
    fn pick(&mut self, preset: usize);
    fn set_voice(&mut self, voice: VoiceMode);
    /// Take this wiring from now on, and play `heard` in its place if there is
    /// one. False: not now, ask again.
    fn rewire(&mut self, inside: Arc<Inside>, heard: Option<Arc<Patch>>) -> bool;
    /// Somebody is done with a change that is more than a turn of a knob.
    fn changed(&mut self);
    /// Something that went wrong, to be told once.
    fn trouble(&mut self) -> Option<String>;
    /// The next message that a keyboard or a song has sent.
    fn heard(&mut self) -> Option<([u8; 3], usize)>;
}

/// What a wiring has in it.
struct Has {
    patch: Arc<Patch>,
    knobs: Vec<ParamSpec>,
    /// Names of the sounds it plays.
    sounds: Vec<String>,
}

impl Has {
    fn of(patch: &Arc<Patch>) -> Has {
        let mut sounds = Vec::new();
        mentioned(patch, &mut sounds);
        Has { patch: patch.clone(), knobs: param_specs(patch), sounds }
    }

    fn knob(&self, name: &str) -> bool {
        self.knobs.iter().any(|s| s.name == name)
    }
}

pub struct Face<O> {
    pub owner: O,
    kind: Arc<Kind>,
    desk: Desk,
    plate: Plate,
    hand: Hand,
    track: u64,
    device: u64,
    /// What the owner said last, or was told.
    seen: Option<Look>,
    /// The same knobs as they are written on the panel; spare ones that turn
    /// nothing are at 0.
    shown: Vec<f32>,
    has: Has,
    /// What is listened to inside, as the owner knows it.
    ear: Option<(Listen, Arc<Patch>)>,
    /// The owner has a new wiring, but nobody told the other program yet.
    news: bool,
    views: Views,
    travel: Travel,
    held: BTreeSet<usize>,
    pedal: Pedal,
    /// Keys that are down, one bit for each.
    keys: u128,
    /// Seconds for which there is still something to hear.
    ringing: f32,
}

impl<O: Owner> Face<O> {
    pub fn new(kind: Arc<Kind>, owner: O) -> Self {
        let mut p = Project::new(kind.device, 120.0);
        let track = p.add_track(kind.device, TrackKind::Instrument, kind.patch.meta.hue);
        let device = p.fresh_id();
        if let Some(t) = p.track_mut(track) {
            t.instrument = Some(Device::new(device, kind.patch.clone()));
        }
        let mut desk = Desk::offline();
        desk.open(p, None);
        desk.go([]);
        // It is there from the start, and nobody has to see how it gets there.
        let mut travel = Travel::default();
        travel.update(&mut desk, rect(0.0, 0.0, 1.0, 1.0), 0.0);
        travel.arrive();
        desk.spares = Some(Spares::new(kind.knobs.iter().map(|k| k.spec.name.clone()).collect()));
        Face {
            owner,
            desk,
            plate: Plate::default(),
            hand: Hand::default(),
            track,
            device,
            seen: None,
            shown: Vec::new(),
            has: Has::of(&kind.patch),
            ear: None,
            news: false,
            views: Views::default(),
            travel,
            held: BTreeSet::new(),
            pedal: Pedal::default(),
            keys: 0,
            ringing: 0.0,
            kind,
        }
    }

    /// Where parts and devices are kept that somebody has made. Without this
    /// there is nothing in it, and what is put there is gone in the end.
    pub fn use_library(&mut self, l: Library) {
        self.desk.library = l;
    }

    /// Somebody looks at the wiring, or at something in it.
    pub fn is_inside(&self) -> bool {
        self.desk.depth().len() > OUTSIDE
    }

    /// The place that somebody looks at, for tests.
    pub fn place(&self) -> &Place {
        self.desk.place()
    }

    /// The device, for tests.
    pub fn device(&self) -> Option<&Device> {
        self.desk.p.device(self.device).map(|d| d.1)
    }

    /// The window that it needs.
    pub fn size(&mut self, ui: &mut Ui) -> Vec2 {
        let s = self.plate.size(ui, &self.desk, self.device, ROW, true);
        vec2((s.x + MARGIN * 2.0).ceil(), (s.y + MARGIN * 2.0).ceil())
    }

    /// Do as the owner says, except for what somebody has in their hand.
    fn follow(&mut self) {
        let Some(new) = self.owner.look() else { return };
        if self.seen.as_ref() == Some(&new) {
            return;
        }
        let old = self.seen.take();
        let other = old.as_ref().is_none_or(|o| !Arc::ptr_eq(&o.inside, &new.inside));
        if other {
            self.move_in(&new.inside);
        }
        let moved = |i: &usize| !self.held.contains(i) && (other || old.as_ref().is_none_or(|o| o.knobs[*i] != new.knobs[*i]));
        let moved = (0..new.knobs.len()).filter(moved).filter_map(|i| {
            let spec = self.spec(i)?;
            Some((spec.name.clone(), fitting(spec, spec.from_unit(new.knobs[i] as f32)).unwrap_or(spec.default)))
        });
        let moved: Vec<(String, f32)> = moved.collect();
        let preset = new.preset.and_then(|i| self.kind.presets.get(i)).map(|p| p.name.to_string());
        self.desk.follow(self.device, false, |d| {
            d.params.extend(moved.iter().cloned());
            d.voice = new.voice;
            d.preset.clone_from(&preset);
        });
        self.shown = self.values();
        self.seen = Some(new);
    }

    /// Have the wiring that the owner has.
    fn move_in(&mut self, new: &Inside) {
        let ours = self.device().map(|d| d.patch.clone());
        let afresh = !ours.is_some_and(|p| Arc::ptr_eq(&p, &new.patch));
        for (name, s) in new.samples.iter() {
            if !self.desk.p.samples.get(name).is_some_and(|x| Arc::ptr_eq(x, s)) {
                self.desk.p.samples.insert(name.clone(), s.clone());
            }
        }
        let kind = self.kind.clone();
        self.desk.follow(self.device, afresh, |d| {
            d.patch = new.patch.clone();
            d.params.retain(|name, _| kind.knobs.iter().any(|k| k.spec.name == *name));
            d.params.extend(new.knobs.iter().map(|(k, v)| (k.clone(), *v)));
        });
        if let Some(s) = &mut self.desk.spares {
            s.names.clone_from(&new.spares);
        }
        self.learn();
    }

    /// Which knobs there are now.
    fn learn(&mut self) {
        if let Some(p) = self.device().map(|d| d.patch.clone())
            && !Arc::ptr_eq(&p, &self.has.patch)
        {
            self.has = Has::of(&p);
        }
    }

    /// What a knob turns; `None` for spare ones that turn nothing.
    fn spec(&self, i: usize) -> Option<&ParamSpec> {
        let Some(n) = i.checked_sub(self.kind.knobs.len()) else { return Some(&self.kind.knobs[i].spec) };
        let name = self.desk.spares.as_ref()?.names.get(n)?.as_ref()?;
        self.has.knobs.iter().find(|s| s.name == *name)
    }

    /// A knob, and where it stands on the panel.
    pub fn knob(&self, i: usize) -> (&ParamSpec, f32) {
        (&self.kind.knobs[i].spec, self.values()[i])
    }

    pub fn is_playing(&self) -> bool {
        self.ringing > 0.0
    }

    /// All knobs that the owner has, in its order.
    fn values(&self) -> Vec<f32> {
        let d = self.device();
        let value = |s: &ParamSpec| d.and_then(|d| d.params.get(&s.name)).copied().unwrap_or(s.default);
        (0..self.kind.knobs.len() + SPARES).map(|i| self.spec(i).map_or(0.0, value)).collect()
    }

    /// What there is behind the panel now.
    fn inside(&self) -> Option<Inside> {
        let d = self.device()?;
        let spares = self.desk.spares.as_ref()?;
        let added = self.has.knobs.iter().filter(|s| !spares.is_known(&s.name));
        // The same pool as long as the same sounds are in it.
        let mut samples = self.seen.as_ref().map(|s| s.inside.samples.clone()).unwrap_or_default();
        for n in &self.has.sounds {
            let Some(s) = self.desk.p.samples.get(n) else { continue };
            if !samples.get(n).is_some_and(|x| Arc::ptr_eq(x, s)) {
                samples.insert(n.clone(), s.clone());
            }
        }
        Some(Inside {
            patch: d.patch.clone(),
            knobs: added.filter_map(|s| Some((s.name.clone(), *d.params.get(&s.name)?))).collect::<BTreeMap<_, _>>(),
            spares: spares.names.clone(),
            samples,
        })
    }

    /// Tell the owner about the wiring. False if it has to wait.
    fn tell_inside(&mut self) -> bool {
        let was = (self.has.patch.clone(), self.has.knobs.clone());
        self.learn();
        let Some(seen) = &self.seen else { return true };
        // A knob that is new gets a spare one, as long as there are any.
        if !Arc::ptr_eq(&was.0, &self.has.patch)
            && let Some(spares) = &mut self.desk.spares
        {
            let is_there = |n: &str| self.has.knob(n);
            for s in self.has.knobs.iter().filter(|s| !was.1.iter().any(|w| w.name == s.name)) {
                spares.give(&s.name, is_there);
            }
        }
        let listens = self.desk.listening().map(|l| (l.clone(), self.has.patch.clone()));
        let same_ear = match (&listens, &self.ear) {
            (Some(a), Some(b)) => a.0 == b.0 && Arc::ptr_eq(&a.1, &b.1),
            (a, b) => a.is_none() && b.is_none(),
        };
        let Some(new) = self.inside() else { return true };
        let same = new.is_same(&seen.inside);
        if same && same_ear {
            return true;
        }
        let new = if same { seen.inside.clone() } else { Arc::new(new) };
        let heard = listens.as_ref().and_then(|_| self.desk.heard_wiring(self.device));
        if !self.owner.rewire(new.clone(), heard) {
            return false;
        }
        self.ear = listens;
        self.news |= !same;
        let (values, first) = (self.values(), self.kind.knobs.len());
        let Some(seen) = &mut self.seen else { return true };
        for i in (0..SPARES).filter(|i| new.spares[*i] != seen.inside.spares[*i]) {
            // The owner begins with what is written on the panel.
            let i = first + i;
            self.shown[i] = values[i];
            self.held.remove(&i);
        }
        seen.inside = new;
        true
    }

    /// Tell the owner what somebody did.
    fn tell(&mut self, down: bool) {
        let values = self.values();
        let (Some(seen), Some((_, d))) = (&mut self.seen, self.desk.p.device(self.device)) else { return };
        let voice = d.voice;
        let preset = self.kind.presets.iter().position(|p| Some(p.name) == d.preset.as_deref());
        if let Some(i) = preset.filter(|_| preset != seen.preset) {
            self.owner.pick(i);
            // The owner has set all knobs by itself.
            match self.owner.look() {
                Some(l) => *seen = l,
                None => (seen.preset, seen.voice) = (preset, voice),
            }
            self.shown.clone_from(&values);
        }
        if voice != seen.voice {
            self.owner.set_voice(voice);
            seen.voice = voice;
        }
        let told = self.tell_inside();
        let values = self.values();
        for (i, v) in values.into_iter().enumerate() {
            if v == self.shown[i] || i >= self.kind.knobs.len() && !told {
                continue;
            }
            let Some(x) = self.spec(i).map(|s| s.to_unit(v) as f64) else { continue };
            if self.held.insert(i) {
                self.owner.grab(i);
            }
            self.owner.turn(i, x);
            self.shown[i] = v;
            if let Some(s) = &mut self.seen {
                s.knobs[i] = x;
            }
        }
        if !down && !self.hand.busy() {
            while let Some(i) = self.held.pop_first() {
                self.owner.let_go(i);
            }
            if std::mem::take(&mut self.news) {
                self.owner.changed();
            }
        }
    }

    // ---- what is seen -----------------------------------------------------------

    /// The panel, as large as fits.
    fn panel(&mut self, ui: &mut Ui, r: Rect) {
        let s = self.plate.size(ui, &self.desk, self.device, ROW, true);
        let k = ((r.w - MARGIN * 2.0) / s.x).min((r.h - MARGIN * 2.0) / s.y).clamp(*ZOOM.start(), *ZOOM.end());
        // Letters are sharpest at the size they are made for.
        let k = if (k - 1.0).abs() < 0.01 { 1.0 } else { k };
        let at = rect(((r.w - s.x * k) * 0.5).max(0.0).round(), ((r.h - s.y * k) * 0.5).max(0.0).round(), s.x, s.y);
        let seat = Seat { r: rect(0.0, 0.0, s.x, s.y), jack: s.y * 0.52, row: ROW, full: true };
        ui.transform(Transform { offset: r.min() + at.min(), scale: k }, |ui| {
            let to = match self.plate.show(ui, &mut self.desk, &mut self.hand, self.device, seat) {
                Some(Act::Open) => Place::Patch { device: self.device, path: vec![] },
                Some(Act::Zones) => match Sampler::in_device(&self.desk.p, self.device) {
                    Some(s) => zones::place(&s),
                    None => return,
                },
                _ => return,
            };
            dive(ui, &mut self.desk, to, seat.r);
        });
    }

    fn show(&mut self, ui: &mut Ui, whole: Rect, stage: Rect, place: &Place) {
        ui.scope(format!("{place:?}"), |ui| match place {
            Place::Song => self.panel(ui, whole),
            other => self.views.show(ui, &mut self.desk, stage, other),
        });
    }

    /// The way back to the place `above`, and what else belongs to no view.
    fn bar(&mut self, ui: &mut Ui, r: Rect, above: &Place) {
        ui.p.fill(r, 0.0, theme::PLATE.alpha(0.72));
        ui.p.hline(r.x, r.right(), r.bottom(), ui.p.hair(), theme::EDGE);
        let mut x = r.inset_xy(8.0, 5.0);
        let name = if *above == Place::Song { "Front panel".to_string() } else { place_name(&self.desk, above) };
        let up = Button::new(&name).with_icon(Icon::Surface).id("up").tip_key("Back out", "To where you came from.", "esc");
        let w = up.width(ui, x.h).min(240.0);
        if up.show(ui, x.take_left(w)).clicked {
            self.desk.surface();
        }
        x.take_left(12.0);
        let (undo, redo) = (self.desk.can_undo().map(str::to_string), self.desk.can_redo().map(str::to_string));
        let b = Button::icon(Icon::Undo).id("undo").enabled(undo.is_some());
        if b.tip_key("Undo", undo.as_deref().unwrap_or(""), "cmd+z").show(ui, x.take_left(28.0)).clicked {
            self.desk.undo();
        }
        let b = Button::icon(Icon::Redo).id("redo").enabled(redo.is_some());
        if b.tip_key("Redo", redo.as_deref().unwrap_or(""), "cmd+shift+z").show(ui, x.take_left(28.0)).clicked {
            self.desk.redo();
        }
        self.spare_button(ui, &mut x);
        if self.device().is_some_and(|d| !Arc::ptr_eq(&d.patch, &self.kind.patch)) {
            x.take_right(6.0);
            let b = Button::new("As it came").id("stock").tip("As it came", "Puts the original wiring back. The knobs stay, and you can undo it.");
            let w = b.width(ui, x.h);
            if b.show(ui, x.take_right(w)).clicked {
                let (id, stock) = (self.device, self.kind.patch.clone());
                self.desk.edit("As it came", |p| {
                    if let Some(d) = p.device_mut(id) {
                        d.patch = stock;
                    }
                });
                // What one looked at may be gone.
                while !self.is_there() {
                    self.desk.surface();
                }
            }
        }
    }

    fn is_there(&self) -> bool {
        let Some(d) = self.device() else { return true };
        let at = |path: &[_]| innards_engine::patch_at(&d.patch, path);
        match self.desk.place() {
            Place::Patch { path, .. } => at(path).is_some(),
            Place::Circuit { path, node, .. } | Place::Zones { path, node, .. } => at(path).is_some_and(|p| p.node(*node).is_some()),
            _ => true,
        }
    }

    /// Which knobs of the wiring the other program can turn.
    fn spare_button(&mut self, ui: &mut Ui, x: &mut Rect) {
        let Some(spares) = &mut self.desk.spares else { return };
        let used = spares.names.iter().flatten().count();
        let text = format!("Spare knobs {used}/{SPARES}");
        let b = Button::new(&text).with_icon(Icon::Automation).id("spares").menu_arrow();
        let b = b.tip("Spare knobs", "Your music program knows the knobs on the front as it came. Knobs that you add can be automated there under the name of a spare one.");
        let w = b.width(ui, x.h);
        let at = x.take_right(w);
        let menu = ui.id("spare knobs");
        if b.show(ui, at).clicked {
            ui.toggle_popup(menu, at);
        }
        let is_there = |n: &str| self.has.knob(n);
        let left: Vec<&ParamSpec> = self.has.knobs.iter().filter(|s| !spares.is_known(&s.name) && spares.of(&s.name).is_none()).collect();
        let (mut give, mut back) = (None, None);
        ui.menu(menu, |m| {
            if used == 0 && left.is_empty() {
                m.heading("Every knob you add gets one of them");
                m.heading("Right-click an input: “Make a knob on the front”");
                return;
            }
            for (i, n) in spares.names.iter().enumerate() {
                let Some(n) = n else { continue };
                let gone = if is_there(n) { "" } else { " (gone)" };
                if m.item_with(Icon::Close, &format!("{}  {n}{gone}", i + 1), "take back") {
                    back = Some(i);
                }
            }
            if !left.is_empty() && spares.free(is_there).is_some() {
                m.separator();
                for s in &left {
                    if m.item_with(Icon::Plus, &s.name, "") {
                        give = Some(s.name.clone());
                    }
                }
            }
        });
        if let Some(i) = back {
            spares.take_back(i);
        }
        if let Some(n) = give {
            spares.give(&n, is_there);
        }
    }

    fn commands(&mut self, ui: &mut Ui) {
        let edit = |name| Command::new(name).category("Edit");
        let (undo, redo) = (self.desk.can_undo().is_some(), self.desk.can_redo().is_some());
        if ui.command(edit("Undo").shortcut("cmd+z").enabled(undo).repeats()) {
            self.desk.undo();
        }
        if ui.command(edit("Redo").shortcut("cmd+shift+z").enabled(redo).repeats()) {
            self.desk.redo();
        }
        if ui.command(Command::new("Up one level").category("View").shortcut("cmd+up")) {
            self.desk.surface();
        }
        // Views use Esc first, to let go of a selection.
        if !ui.any_popup_open() && !ui.is_typing() && ui.key_pressed(Key::Escape) && !self.views.wants_escape(&self.desk) {
            ui.consume_key(Key::Escape);
            self.desk.surface();
        }
    }

    /// Play along, for the pictures.
    fn listen(&mut self, dt: f32) {
        while let Some((msg, n)) = self.owner.heard() {
            let (studio, track) = (&mut self.desk.studio, self.track);
            self.pedal.follow(&msg[..n.min(3)], |e| {
                match e {
                    Event::NoteOn { key, .. } => self.keys |= 1 << (key & 127),
                    Event::NoteOff { key, .. } => self.keys &= !(1 << (key & 127)),
                    Event::AllNotesOff => self.keys = 0,
                    _ => {}
                }
                studio.strike(track, e);
            });
            self.ringing = RINGS;
        }
        if self.keys != 0 {
            self.ringing = RINGS;
        }
        if self.ringing > 0.0 {
            self.ringing -= dt;
            self.desk.run(dt.min(0.1));
        }
    }
}

impl<O: Owner> App for Face<O> {
    fn frame(&mut self, ui: &mut Ui) {
        self.follow();
        self.listen(ui.dt());
        self.desk.tick(ui.dt());
        self.hand.frame(ui, &mut self.desk);
        if let Some(text) = self.owner.trouble() {
            ui.toast(Toast::new(text).kind(ToastKind::Error));
        }
        let r = ui.window();
        ui.p.film(r);
        let mut stage = r;
        let bar = stage.take_top(BAR);
        let now = ui.time();
        self.travel.update(&mut self.desk, stage, now);
        // Asked before anything is drawn: a click may change it.
        let inside = self.is_inside();
        let here = self.desk.place().clone();
        let mut moment = self.travel.moment(stage, now);
        // The panel has the whole window, so the bar comes and goes with what
        // is under it.
        let leaves = moment.as_ref().is_some_and(|m| m.1 == Place::Song);
        if leaves {
            moment = self.travel.moment(r, now);
        }
        match moment {
            Some((dive, outer, inner)) => {
                ui.request_redraw();
                let me = RefCell::new(&mut *self);
                dive.show(ui, |ui| me.borrow_mut().show(ui, r, stage, &outer), |ui| {
                    let mut me = me.borrow_mut();
                    me.show(ui, r, stage, &inner);
                    if leaves {
                        me.bar(ui, bar, &outer);
                    }
                });
            }
            None => ui.clip(if inside { stage } else { r }, 0.0, |ui| self.show(ui, r, stage, &here)),
        }
        if inside && !leaves {
            let way = self.desk.depth();
            let above = way[way.len().saturating_sub(2)].clone();
            self.bar(ui, bar, &above);
        }
        if inside {
            self.commands(ui);
        }
        for n in std::mem::take(&mut self.desk.notices) {
            ui.toast(Toast::new(n.text).kind(if n.bad { ToastKind::Error } else { ToastKind::Ok }));
        }
        self.tell(ui.pointer_down());
        if self.ringing > 0.0 {
            ui.request_redraw();
        } else {
            ui.request_redraw_after(CALM);
        }
    }

    /// The other program must not go down with it.
    fn recovered(&mut self) -> bool {
        false
    }
}

/// The window that the panel of an instrument needs, before there is one.
pub fn size_of(kind: &Arc<Kind>) -> Option<Vec2> {
    let mut face = Face::new(kind.clone(), Nobody::new(kind, None));
    let mut h = Headless::new(1000, 800, 1.0).ok()?;
    h.frame(&mut face);
    Some(face.size(h.ui()))
}

/// An owner without any sound, for pictures and tests.
pub struct Nobody {
    pub look: Look,
    /// What it was told.
    pub told: Vec<String>,
    pub notes: Vec<([u8; 3], usize)>,
}

impl Nobody {
    pub fn new(kind: &Kind, preset: Option<usize>) -> Self {
        let mut d = Device::new(1, kind.patch.clone());
        dress(&mut d, preset.and_then(|i| kind.presets.get(i)), Project::new("", 120.0).key);
        let value = |k: &Knob| k.spec.to_unit(d.params.get(&k.spec.name).copied().unwrap_or(k.spec.default)) as f64;
        let knobs = kind.knobs.iter().map(value).chain([0.0; SPARES]).collect();
        let look = Look { knobs, preset, voice: d.voice, inside: Arc::new(Inside::stock(kind)) };
        Self { look, told: Vec::new(), notes: Vec::new() }
    }
}

impl Owner for Nobody {
    fn look(&mut self) -> Option<Look> {
        Some(self.look.clone())
    }
    fn grab(&mut self, knob: usize) {
        self.told.push(format!("grab {knob}"));
    }
    fn turn(&mut self, knob: usize, to: f64) {
        self.look.knobs[knob] = to;
        self.told.push(format!("turn {knob}"));
    }
    fn let_go(&mut self, knob: usize) {
        self.told.push(format!("let go {knob}"));
    }
    fn pick(&mut self, preset: usize) {
        self.told.push(format!("pick {preset}"));
        self.look.preset = Some(preset);
    }
    fn set_voice(&mut self, voice: VoiceMode) {
        self.look.voice = voice;
        self.told.push("voice".into());
    }
    fn rewire(&mut self, inside: Arc<Inside>, heard: Option<Arc<Patch>>) -> bool {
        self.told.push(if heard.is_some() { "listen" } else { "rewire" }.into());
        self.look.inside = inside;
        true
    }
    fn changed(&mut self) {
        self.told.push("changed".into());
    }
    fn trouble(&mut self) -> Option<String> {
        None
    }
    fn heard(&mut self) -> Option<([u8; 3], usize)> {
        (!self.notes.is_empty()).then(|| self.notes.remove(0))
    }
}
