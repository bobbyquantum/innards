//! What somebody sees of the instrument: its front panel, drawn by the same
//! code as in innards.
//!
//! The panel belongs to a song with nothing else in it, which nobody hears.
//! It follows the [`Owner`], who has the knobs that count, and tells what
//! somebody does to it. Notes are played to it as well, so that its pictures
//! move.

use std::collections::BTreeSet;
use std::sync::Arc;

use innards::parts::hand::Hand;
use innards::parts::plate::{Plate, Seat};
use innards::parts::dress;
use innards::Desk;
use innards_engine::{Event, ParamSpec, VoiceMode};
use innards_song::pedal::Pedal;
use innards_song::{Device, Project, TrackKind};
use innards_ui::{App, Headless, Ui, Vec2, rect, vec2};

use crate::player::{Kind, Knob, fitting};

/// Around the panel.
const MARGIN: f32 = 10.0;
/// The height at which it is laid out: as high and as wide as fits a screen.
const ROW: f32 = 640.0;
/// Seconds that the pictures go on after the last note: the longest release.
const RINGS: f32 = 12.0;
/// Frames per second while nothing moves: knobs may be turned elsewhere, and
/// notes come at any time.
const CALM: f32 = 1.0 / 30.0;

/// How the instrument stands. Knobs go from 0 to 1, in the order of the kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub knobs: Vec<f64>,
    pub preset: Option<usize>,
    pub voice: VoiceMode,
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
    /// The next message that a keyboard or a song has sent.
    fn heard(&mut self) -> Option<([u8; 3], usize)>;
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
    /// The same knobs as they are written on the panel.
    shown: Vec<f32>,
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
        let mut plate = Plate::default();
        plate.alone = true;
        Face { owner, kind, desk, plate, hand: Hand::default(), track, device, seen: None, shown: Vec::new(), held: BTreeSet::new(), pedal: Pedal::default(), keys: 0, ringing: 0.0 }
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
        let (old, held, kind) = (self.seen.take(), &self.held, &self.kind);
        let moved = |i: &usize| !held.contains(i) && old.as_ref().is_none_or(|o| o.knobs[*i] != new.knobs[*i]);
        let moved: Vec<usize> = (0..kind.knobs.len()).filter(moved).collect();
        let id = self.device;
        self.desk.drag("Follow", 1, |p| {
            let Some(d) = p.device_mut(id) else { return };
            for i in moved {
                let spec = &kind.knobs[i].spec;
                let v = fitting(spec, spec.from_unit(new.knobs[i] as f32)).unwrap_or(spec.default);
                d.params.insert(spec.name.clone(), v);
            }
            d.voice = new.voice;
            d.preset = new.preset.and_then(|i| kind.presets.get(i)).map(|p| p.name.into());
        });
        self.shown = self.values();
        self.seen = Some(new);
    }

    /// A knob, and where it stands on the panel.
    pub fn knob(&self, i: usize) -> (&ParamSpec, f32) {
        (&self.kind.knobs[i].spec, self.values()[i])
    }

    pub fn is_playing(&self) -> bool {
        self.ringing > 0.0
    }

    /// The knobs on the panel, in the order of the kind.
    fn values(&self) -> Vec<f32> {
        let d = self.desk.p.device(self.device).map(|d| d.1);
        let value = |k: &Knob| d.and_then(|d| d.params.get(&k.spec.name)).copied().unwrap_or(k.spec.default);
        self.kind.knobs.iter().map(value).collect()
    }

    /// Tell the owner what somebody did.
    fn tell(&mut self, down: bool) {
        let values = self.values();
        let (Some(seen), Some((_, d))) = (&mut self.seen, self.desk.p.device(self.device)) else { return };
        let preset = self.kind.presets.iter().position(|p| Some(p.name) == d.preset.as_deref());
        if let Some(i) = preset.filter(|_| preset != seen.preset) {
            self.owner.pick(i);
            // The owner has set all knobs by itself.
            match self.owner.look() {
                Some(l) => *seen = l,
                None => (seen.preset, seen.voice) = (preset, d.voice),
            }
            self.shown.clone_from(&values);
        }
        if d.voice != seen.voice {
            self.owner.set_voice(d.voice);
            seen.voice = d.voice;
        }
        for (i, k) in self.kind.knobs.iter().enumerate() {
            if values[i] != self.shown[i] {
                if self.held.insert(i) {
                    self.owner.grab(i);
                }
                let x = k.spec.to_unit(values[i]) as f64;
                self.owner.turn(i, x);
                (self.shown[i], seen.knobs[i]) = (values[i], x);
            }
        }
        if !down && !self.hand.busy() {
            while let Some(i) = self.held.pop_first() {
                self.owner.let_go(i);
            }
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
        let r = ui.window();
        ui.p.film(r);
        let s = self.plate.size(ui, &self.desk, self.device, ROW, true);
        let at = rect(((r.w - s.x) * 0.5).max(0.0), ((r.h - s.y) * 0.5).max(0.0), s.x, s.y);
        let seat = Seat { r: at, jack: at.y + s.y * 0.52, row: ROW, full: true };
        self.plate.show(ui, &mut self.desk, &mut self.hand, self.device, seat);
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
        let look = Look { knobs: kind.knobs.iter().map(value).collect(), preset, voice: d.voice };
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
    fn heard(&mut self) -> Option<([u8; 3], usize)> {
        (!self.notes.is_empty()).then(|| self.notes.remove(0))
    }
}
