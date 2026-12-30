//! The faceplate of a device: its real wiring, faintly, under a translucent
//! plate with the controls and living pictures its sections ask for. Built
//! entirely from the patch, so every device has one, also the user's own.

pub mod anatomy;
pub mod controls;
mod curves;
mod head;
pub mod layout;
mod views;
pub mod wiring;

pub use head::Keep;

use std::collections::HashMap;
use std::sync::Arc;

use innards_engine::{Patch, VoiceMode};
use innards_song::{Project, Target};
use innards_ui::theme::{self, Hue};
use innards_ui::widgets::{Button, beneath};
use innards_ui::{Edit, Icon, Rect, Sense, Ui, Vec2, rect, vec2};

use crate::desk::{Desk, Place, name_after_sound};
use crate::parts::hand::Hand;
use crate::views::patch::problems;
use anatomy::Anatomy;
use layout::{Plan, plan};

pub const HEAD: f32 = 34.0;

/// Layouts kept per device. The full view tries several heights each frame,
/// and laying out is far too slow to do again and again.
const PLANS: usize = 12;

/// Dragged by its faceplate: a device that is already on a track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeviceMove(pub u64);

/// What the user asked for that concerns the chain and not just the device.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Select,
    Grab,
    Open,
    /// The keys of a sampler.
    Zones,
    Duplicate,
    Copy,
    Paste,
    Replace,
    /// Into the voice of the synth before it.
    Inside,
    /// Into a file for others.
    Give,
    /// To the side bar, or away from it.
    Pin,
    Remove,
}

/// Where a plate is drawn.
#[derive(Clone, Copy)]
pub struct Seat {
    pub r: Rect,
    /// The height at which cables come in and go out.
    pub jack: f32,
    /// Height of the row it was measured for with [`Plate::size`].
    pub row: f32,
    pub full: bool,
}

/// Everything remembered about one device's plate.
#[derive(Default)]
pub struct Plate {
    anatomy: Option<Arc<Anatomy>>,
    /// Layouts for the sizes in use: (body height, full) → plan.
    plans: Vec<((u32, bool), Arc<Plan>)>,
    views: Vec<views::State>,
    head: head::State,
    /// It is all there is: no chain that it could be moved in, no wiring to
    /// open, nothing to bypass it with. So it is as a plugin elsewhere.
    pub alone: bool,
}

/// Automation of a knob.
pub struct Automation {
    /// Value at the playhead, while it is in charge.
    pub now: Option<f32>,
    pub lo: f32,
    pub hi: f32,
}

/// What the parts of a plate share while it is drawn.
pub struct Cx<'a> {
    pub id: u64,
    pub track: u64,
    pub hue: Hue,
    pub full: bool,
    /// Not bypassed.
    pub on: bool,
    pub a: &'a Anatomy,
    /// Knob positions as they are right now, by index into the specs: with
    /// their curves, or where a hand has put them.
    pub values: Vec<f32>,
    pub lanes: Vec<Option<Automation>>,
    pub voice: VoiceMode,
    /// See [`Plate::alone`].
    pub alone: bool,
    pub hand: &'a mut Hand,
}

impl Cx<'_> {
    pub fn turn(&mut self, desk: &mut Desk, i: usize, v: f32, edit: Edit) {
        if edit.changed || edit.ended {
            self.hand.turn(desk, self.id, &self.a.specs[i].name, v, edit);
        }
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.a.spec(name)
    }

    /// The current name of a choice.
    pub fn choice(&self, name: &str) -> Option<&str> {
        let i = self.find(name)?;
        let s = &self.a.specs[i];
        s.choices.get((self.values[i] - s.min).round() as usize).map(String::as_str)
    }
}

impl Plate {
    fn study(&mut self, desk: &Desk, id: u64) -> Option<Arc<Anatomy>> {
        let (_, d) = desk.p.device(id)?;
        if !self.anatomy.as_ref().is_some_and(|a| Arc::ptr_eq(&a.patch, &d.patch)) {
            self.anatomy = Some(Arc::new(Anatomy::of(d)));
            self.plans.clear();
            self.views.clear();
        }
        self.anatomy.clone()
    }

    fn plan(&mut self, ui: &mut Ui, desk: &Desk, id: u64, a: &Anatomy, h: f32, full: bool) -> Arc<Plan> {
        let key = (h.round() as u32, full);
        if let Some((_, p)) = self.plans.iter().find(|p| p.0 == key) {
            return p.clone();
        }
        let least = head::least(ui, desk, id, a);
        let p = Arc::new(plan(ui, a, h - HEAD, full, least));
        if self.plans.len() >= PLANS {
            self.plans.remove(0);
        }
        self.plans.push((key, p.clone()));
        p
    }

    /// The size it takes in a row of this height.
    pub fn size(&mut self, ui: &mut Ui, desk: &Desk, id: u64, row: f32, full: bool) -> Vec2 {
        let Some(a) = self.study(desk, id) else { return Vec2::ZERO };
        let p = self.plan(ui, desk, id, &a, row, full);
        vec2(p.w, p.h + HEAD)
    }

    /// Signals to show on the cables before and after this device.
    pub fn ends(&mut self, desk: &Desk, id: u64) -> [Option<(u64, usize)>; 2] {
        self.study(desk, id).map_or([None; 2], |a| [a.wiring.input, a.wiring.output])
    }

    /// Everything laid out, for tests: (what, where), relative to the plate.
    pub fn areas(&mut self, ui: &mut Ui, desk: &Desk, id: u64, h: f32, full: bool) -> Vec<(String, Rect)> {
        let Some(a) = self.study(desk, id) else { return Vec::new() };
        let p = self.plan(ui, desk, id, &a, h, full);
        let mut out = Vec::new();
        for s in &p.sections {
            let title = &a.sections[s.section].title;
            out.extend(s.title.map(|r| (format!("title {title}"), r)));
            out.extend(s.display.map(|r| (format!("picture {title}"), r)));
            out.extend(s.items.iter().map(|i| (a.specs[i.param].name.clone(), i.at)));
        }
        out.iter_mut().for_each(|o| o.1.y += HEAD);
        out
    }

    pub fn show(&mut self, ui: &mut Ui, desk: &mut Desk, hand: &mut Hand, id: u64, seat: Seat) -> Option<Act> {
        let Seat { r, jack, row, full } = seat;
        let a = self.study(desk, id)?;
        let plan = self.plan(ui, desk, id, &a, row, full);
        let (track, d) = desk.p.device(id)?;
        let hue = theme::hue(track.hue);
        let now = desk.now();
        let lanes = a.specs.iter().map(|s| {
            let target = Target::Param { device: id, name: s.name.clone() };
            // Most devices have no automation at all.
            if track.automation.is_empty() { None } else { track.lane(&target) }.filter(|l| !l.points.is_empty()).map(|l| {
                let ends = l.points.iter().fold((f32::MAX, f32::MIN), |m, p| (m.0.min(p.value), m.1.max(p.value)));
                let now = automated(l, s, now).filter(|_| !desk.holds(track.id, &target));
                Automation { now, lo: ends.0, hi: ends.1 }
            })
        });
        let lanes: Vec<Option<Automation>> = lanes.collect();
        let set = |s: &innards_engine::ParamSpec| d.params.get(&s.name).copied().unwrap_or(s.default);
        let mut cx = Cx {
            id,
            track: track.id,
            hue,
            full,
            on: !d.bypass,
            values: a.specs.iter().zip(&lanes).map(|(s, l)| l.as_ref().and_then(|l| l.now).unwrap_or(set(s))).collect(),
            lanes,
            voice: d.voice,
            alone: self.alone,
            a: &a,
            hand,
        };
        let selected = desk.sel.device == Some(id);
        ui.scope(("plate", id), |ui| self.draw(ui, desk, &mut cx, &plan, r, jack, selected))
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(&mut self, ui: &mut Ui, desk: &mut Desk, cx: &mut Cx, plan: &Plan, r: Rect, jack: f32, selected: bool) -> Option<Act> {
        let mut act = None;
        let ground = ui.interact(ui.id("ground"), r, Sense::CLICK | Sense::DRAG);
        ui.name(&format!("plate {}", cx.id), rect(r.x, r.bottom() - 8.0, r.w, 6.0));
        if ground.pressed {
            act = Some(Act::Select);
        }
        if ground.double_clicked && !self.alone {
            act = Some(Act::Open);
        }
        if ground.drag_started {
            act = Some(Act::Grab);
        }
        let hair = ui.p.hair();
        let mut body = r;
        let head = body.take_top(HEAD);
        ui.p.fill(r, theme::R_PLATE, theme::PLATE.alpha(0.6));
        let dim = if cx.on { 1.0 } else { 0.35 };
        let knobs = plan.knobs(cx.a.specs.len(), body, cx.full);
        beneath(ui, r, 0.62 * dim, |ui| cx.a.wiring.draw(ui, desk, cx.id, body, jack, &plan.boxes, &knobs, cx.hue));
        let edge = theme::BONE_FAINT.alpha(0.75).mix(theme::BONE, ui.animate_bool(ui.id("selected"), selected));
        ui.p.plate(r, theme::R_PLATE, theme::PLATE_HI.alpha(0.2), hair.max(0.75), edge);
        ui.p.hline(head.x + 12.0, head.right() - 12.0, head.bottom(), hair, theme::EDGE);
        if !self.alone {
            ui.context_menu(&ground, |m| act = head::device_menu(m, desk, cx.id).or(act));
        }

        let height = body.bottom() - 1.0;
        ui.opacity(0.4 + 0.6 * dim.min(1.0), |ui| {
            for x in &plan.rules {
                ui.p.vline(body.x + x, body.y + 14.0, height - 14.0, hair, theme::EDGE.alpha(0.7));
            }
            self.views.resize_with(cx.a.sections.len(), Default::default);
            for s in &plan.sections {
                let section = &cx.a.sections[s.section];
                ui.scope(s.section, |ui| {
                    if let Some(t) = s.title {
                        controls::title(ui, t.translate(body.min()), &section.title);
                    }
                    if let Some(d) = s.display {
                        let d = d.translate(body.min());
                        if let Some(a) = views::show(ui, desk, cx, section, &mut self.views[s.section], d) {
                            act = Some(a);
                        }
                    }
                    for i in &s.items {
                        controls::show(ui, desk, cx, i, i.at.translate(body.min()));
                    }
                });
            }
        });
        if let Some(a) = self.head(ui, desk, cx, head) {
            act = Some(a);
        }
        self.trouble(ui, desk, cx, r);
        act
    }

    /// A patch that doesn't compile says so, and so does one that is held
    /// down for being far too loud.
    fn trouble(&self, ui: &mut Ui, desk: &mut Desk, cx: &Cx, r: Rect) {
        let loud = problems::held_down(ui, desk, cx.id);
        let (text, fix) = match (desk.studio.error(cx.id), loud) {
            (Some(e), _) => (format!("{} You hear the last version that worked.", plainly(e)), None),
            (None, Some(peak)) => {
                let Some((_, d)) = desk.p.device(cx.id) else { return };
                let (text, fix) = problems::loudness(&d.patch, peak);
                (text, fix.map(|f| (f, peak)))
            }
            _ => return,
        };
        let st = theme::small().color(theme::BONE);
        let w = r.w - 60.0;
        let words = ui.p.paragraph_height(w, &text, &st);
        let h = words + 16.0 + if fix.is_some() { 30.0 } else { 0.0 };
        // Over the first picture; the knobs still work.
        let bar = rect(r.x + 8.0, r.y + HEAD + 8.0, r.w - 16.0, h);
        let hair = ui.p.hair();
        ui.p.plate(bar, theme::R_CONTROL, theme::FILM.alpha(0.96), hair.max(1.0), theme::WARN.alpha(0.7));
        ui.p.icon(Icon::Warning, vec2(bar.x + 17.0, bar.y + 8.0 + words * 0.5), 15.0, theme::WARN);
        ui.p.paragraph(rect(bar.x + 34.0, bar.y + 8.0, w, words), innards_ui::Align::Left, &text, &st);
        let resp = ui.interact(ui.id("trouble"), bar, Sense::CLICK);
        ui.name("trouble", bar);
        if resp.hovered {
            ui.set_cursor(innards_ui::Cursor::Pointer);
        }
        if let Some((name, peak)) = fix {
            let bw = (ui.p.text_width(name, &theme::strong()) + 28.0).min(w);
            let at = rect(bar.x + 34.0, bar.bottom() - 32.0, bw, 24.0);
            if Button::new(name).framed().show(ui, at).clicked {
                return problems::calm(ui, desk, cx.id, peak);
            }
        }
        if resp.clicked && !self.alone {
            crate::parts::dive(ui, desk, Place::Patch { device: cx.id, path: vec![] }, r);
        }
    }
}

/// What is wrong with a patch, without node paths and port numbers.
fn plainly(e: &str) -> &'static str {
    let known = [
        ("feedback loop", "The signal runs in a circle: put a one-sample delay into the loop."),
        ("polyphonic", "The voices need to be added together before the output."),
        ("missing node", "A cable leads to a module that is gone."),
        ("missing port", "A cable leads to a socket that is gone."),
        ("more than one cable", "Two cables end in the same socket."),
        ("no outputs", "The wiring has no way out for the sound."),
        ("too many parameters", "The wiring has too many knobs."),
        ("nesting too deep", "There are too many modules inside modules."),
        ("busy", "The sound engine is busy; it will try again."),
    ];
    known.iter().find(|k| e.contains(k.0)).map_or("The wiring can't work like this.", |k| k.1)
}

/// The plates in use, by device.
#[derive(Default)]
pub struct Plates {
    map: HashMap<u64, Plate>,
}

impl Plates {
    pub fn get(&mut self, id: u64) -> &mut Plate {
        self.map.entry(id).or_default()
    }

    pub fn forget_all_but(&mut self, keep: impl Fn(u64) -> bool) {
        self.map.retain(|id, _| keep(*id));
    }

    /// The preset after (or before) the current one.
    pub fn step_preset(&mut self, desk: &mut Desk, id: u64, by: i32) {
        let plate = self.get(id);
        if let Some(a) = plate.study(desk, id) {
            head::step(desk, &a, id, by);
        }
    }
}

/// Load a stock or saved patch into an existing device, keeping its place.
pub fn replace(desk: &mut Desk, id: u64, patch: &Arc<Patch>, preset: Option<&innards_devices::Preset>) {
    let brought = desk.brought_by(id);
    desk.edit(&format!("Replace with {}", patch.name), |p| {
        let (track, same) = p.device(id).map_or((0, true), |d| (d.0.id, d.1.patch.name == patch.name));
        if let Some(t) = p.track_mut(track).filter(|_| !same) {
            crate::desk::leave(t, &brought);
        }
        name_after_sound(p, track, |p| exchange(p, id, patch, preset));
    });
}

/// The change that [`replace`] makes.
pub fn exchange(p: &mut Project, id: u64, patch: &Arc<Patch>, preset: Option<&innards_devices::Preset>) {
    let key = p.key;
    if let Some(d) = p.device_mut(id) {
        let (side, links) = (d.sidechain, std::mem::take(&mut d.links));
        *d = innards_song::Device::new(id, patch.clone());
        d.sidechain = side.filter(|_| d.has_sidechain());
        super::dress(d, preset, key);
        let knobs = d.param_specs();
        d.links = links.into_iter().filter(|(name, _)| knobs.iter().any(|s| s.name == *name)).collect();
    }
    super::listen(p, id);
    // Knobs of the old one are gone, and so is their automation.
    let names: Vec<String> = p.device(id).map_or(Vec::new(), |d| d.1.param_specs().into_iter().map(|s| s.name).collect());
    if let Some(t) = p.device(id).map(|d| d.0.id).and_then(|t| p.track_mut(t)) {
        t.automation.retain(|l| !matches!(&l.target, Target::Param { device, name } if *device == id && !names.contains(name)));
    }
}

/// What a lane makes of its knob right now, if it does anything.
pub fn automated(l: &innards_song::Lane, s: &innards_engine::ParamSpec, tick: f64) -> Option<f32> {
    (!l.off && !l.points.is_empty()).then(|| curves::lane_value(l, s, tick))
}
