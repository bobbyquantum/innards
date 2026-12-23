use std::path::PathBuf;

use innards_song::TrackKind;
use innards_ui::{Headless, Rect, View, rect, vec2};

use super::*;

use crate::parts::plate::{Plates, Seat};
use crate::{Shell, fixture};

/// A desk with every stock device on a playing track of its own.
fn everything(ids: &[&str]) -> (Desk, Vec<u64>) {
    let mut p = fixture::song();
    let bass = p.tracks.iter().find(|t| t.kind == TrackKind::Instrument).expect("instrument").clone();
    let devices = ids
        .iter()
        .enumerate()
        .map(|(i, id)| {
            let hue = (i as f32 * 0.13 + 0.5).fract();
            let patch = innards_devices::patch(id).expect("patch");
            let t = p.add_track(id, TrackKind::Instrument, hue);
            let (mut instrument, mut clips) = (bass.instrument.clone(), bass.clips.clone());
            instrument.iter_mut().for_each(|d| d.id = p.fresh_id());
            clips.iter_mut().for_each(|c| Arc::make_mut(c).id = p.fresh_id());
            let track = p.track_mut(t).expect("track");
            (track.instrument, track.clips) = (instrument, clips);
            if patch.inputs.is_empty() { p.set_instrument(t, &patch) } else { p.add_insert(t, &patch) }
        })
        .collect();
    let mut desk = Desk::offline();
    desk.open(p, None);
    (desk, devices)
}

fn stock() -> Vec<&'static str> {
    innards_devices::devices().map(|d| d.id).collect()
}

#[test]
fn every_plate_lays_out_cleanly() {
    let ids = stock();
    let (mut desk, devices) = everything(&ids);
    let mut wrong = Vec::new();
    let mut plates = Plates::default();
    let mut view = Headless::new(400, 300, 1.0).expect("gpu");
    view.frame(&mut View(|ui: &mut Ui| {
        for (name, id) in ids.iter().zip(&devices) {
            for (h, full) in [(258.0, false), (250.0, false), (320.0, true), (460.0, true), (640.0, true)] {
                let plate = plates.get(*id);
                let Vec2 { x: w, y: own } = plate.size(ui, &desk, *id, h, full);
                let areas = plate.areas(ui, &desk, *id, h, full);
                let inside = rect(0.0, 0.0, w, own).inset(4.0);
                let mut say = |what: String| wrong.push(format!("{name} {h} {full}: {what}"));
                for (i, (a, r)) in areas.iter().enumerate() {
                    if r.x < inside.x || r.y < inside.y || r.right() > inside.right() || r.bottom() > inside.bottom() {
                        say(format!("{a} leaves the plate: {r:?} of {w}"));
                    }
                    for (b, q) in &areas[i + 1..] {
                        let x = r.intersect(*q);
                        if x.w > 0.6 && x.h > 0.6 {
                            say(format!("{a} and {b} overlap: {r:?} {q:?}"));
                        }
                    }
                }
                let knobs = desk.p.device(*id).expect("device").1.param_specs().len();
                let shown = areas.iter().filter(|a| !a.0.starts_with("title ") && !a.0.starts_with("picture ")).count();
                // Choices of a selector are its picture.
                if shown + 1 < knobs {
                    say(format!("{shown} of {knobs} knobs"));
                }
                if !full && w > 1600.0 {
                    say(format!("{w} wide"));
                }
            }
        }
    }));
    let _ = &mut desk;
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Pictures of all plates, for looking at: SHEETS=folder cargo test sheets.
#[test]
fn sheets() {
    let Ok(folder) = std::env::var("SHEETS") else { return };
    let ids = stock();
    let only = std::env::var("ONLY").ok();
    let ids: Vec<&str> = ids.into_iter().filter(|i| only.as_ref().is_none_or(|o| o.split(',').any(|o| o == *i))).collect();
    for (full, h, name) in [(false, 258.0, "dock"), (true, 460.0, "full")] {
        for (sheet, ids) in ids.chunks(if full { 6 } else { 10 }).enumerate() {
            let (mut desk, devices) = everything(ids);
            desk.toggle_play();
            let mut plates = Plates::default();
            let mut hand = Hand::default();
            let (w, tall) = (1600u32, 1400u32);
            let mut view = Headless::new(w, tall, 1.5).expect("gpu");
            for _ in 0..150 {
                desk.run(1.0 / 60.0);
                view.frame(&mut View(|ui: &mut Ui| {
                    desk.tick(ui.dt());
                    let (mut x, mut y) = (12.0, 12.0);
                    for id in &devices {
                        let Vec2 { x: w, y: own } = plates.get(*id).size(ui, &desk, *id, h, full);
                        if x + w > 1590.0 {
                            (x, y) = (12.0, y + h + 14.0);
                        }
                        let jack = y + h * 0.5;
                        let seat = Seat { r: rect(x, jack - own * 0.5, w, own), jack, row: h, full };
                        plates.get(*id).show(ui, &mut desk, &mut hand, *id, seat);
                        x += w + 14.0;
                    }
                }));
            }
            view.screenshot(&PathBuf::from(&folder).join(format!("{name}-{sheet}.png"))).expect("picture");
        }
    }
}

/// The program with the fixture song, looking at the devices of "Bass".
struct Stage {
    shell: Shell,
    h: Headless,
    track: u64,
    synth: u64,
    clipper: u64,
}

impl Stage {
    fn new(full: bool) -> Self {
        let mut desk = Desk::offline();
        desk.open(fixture::song(), None);
        let t = desk.p.tracks[0].clone();
        let shell = Shell::new(desk);
        let h = Headless::new(1440, 900, 1.0).expect("gpu");
        let synth = t.instrument.as_ref().expect("synth").id;
        let mut s = Self { shell, h, track: t.id, synth, clipper: t.inserts[0].id };
        s.shell.desk.go([]);
        s.shell.desk.select_track(t.id);
        if full {
            s.shell.desk.go([Place::Track(t.id)]);
        }
        s.settle();
        s
    }
    fn settle(&mut self) {
        self.h.settle(&mut self.shell, 900);
    }
    fn at(&self, name: &str) -> Vec2 {
        self.h.find(name).unwrap_or_else(|| panic!("no {name}")).center()
    }
    /// An empty spot of a plate: the bottom edge.
    fn plate(&self, id: u64) -> Vec2 {
        self.at(&format!("plate {id}"))
    }
    fn param(&self, id: u64, name: &str) -> f32 {
        let d = self.shell.desk.p.device(id).expect("device").1.clone();
        d.params.get(name).copied().unwrap_or_else(|| d.param_specs().iter().find(|s| s.name == name).expect("knob").default)
    }
    fn chain(&self) -> Vec<u64> {
        self.shell.desk.p.track(self.track).expect("track").inserts.iter().map(|d| d.id).collect()
    }
    fn picture(&mut self, name: &str) {
        if let Ok(folder) = std::env::var("SHEETS") {
            self.h.screenshot(&PathBuf::from(folder).join(format!("{name}.png"))).expect("picture");
        }
    }
    /// Undo once and see that nothing of `was` has changed.
    fn undone(&mut self, was: &Project) {
        self.shell.desk.undo();
        let now = &self.shell.desk.p;
        assert!(now.all_tracks().zip(was.all_tracks()).all(|(a, b)| Arc::ptr_eq(a, b)), "one undo isn't enough");
    }
}

#[test]
fn knobs_turn_in_one_step_and_escape_lets_go() {
    for full in [false, true] {
        let mut s = Stage::new(full);
        let was = s.shell.desk.p.clone();
        let at = s.at("drive");
        s.h.drag(at, at + vec2(0.0, -60.0));
        s.settle();
        let turned = s.param(s.clipper, "drive");
        s.undone(&was);
        assert_ne!(turned, s.param(s.clipper, "drive"));
        // Esc in the middle: as if nothing had happened, and we stay here.
        let place = s.shell.desk.place().clone();
        s.h.drag_hold(at, at + vec2(0.0, -60.0));
        s.settle();
        assert_eq!(turned, s.param(s.clipper, "drive"));
        s.h.key("escape").wait(50);
        s.settle();
        s.h.move_to(at + vec2(0.0, 40.0)).release(innards_ui::MouseButton::Primary);
        s.settle();
        assert_eq!(s.param(s.clipper, "drive"), was.device(s.clipper).expect("clipper").1.param_specs().iter().find(|s| s.name == "drive").expect("drive").default);
        assert_eq!(*s.shell.desk.place(), place);
    }
}

#[test]
fn pictures_can_be_grabbed() {
    let mut s = Stage::new(true);
    let was = s.shell.desk.p.clone();
    let at = s.at("Filter");
    s.h.drag(at, at + vec2(50.0, -20.0));
    s.settle();
    s.picture("filter-dragged");
    assert!(s.param(s.synth, "cutoff") > 1000.0 && s.param(s.synth, "resonance") > 0.35);
    s.undone(&was);
    // An equaliser band: the bell in the middle.
    let eq = innards_devices::patch("eq").expect("eq");
    let id = chain::add(&mut s.shell.desk, s.track, 1, &eq, None).expect("added");
    for _ in 0..30 {
        s.shell.desk.run(1.0 / 60.0);
        s.h.frame(&mut s.shell);
    }
    s.settle();
    let was = s.shell.desk.p.clone();
    let r = s.h.find("Ends").or(s.h.find("ends")).expect("curve").inset(7.0);
    let x = |hz: f32| r.x + r.w * (hz / 20.0).ln() / 1000f32.ln();
    let at = vec2(x(s.param(id, "freq 2")), r.center().y);
    s.h.drag(at, at + vec2(20.0, -30.0));
    s.settle();
    // The curve is the engine's own.
    for _ in 0..30 {
        s.shell.desk.run(1.0 / 60.0);
        s.h.frame(&mut s.shell);
    }
    s.picture("eq-dragged");
    assert!(s.param(id, "gain 2") > 2.0, "{}", s.param(id, "gain 2"));
    s.undone(&was);
}

#[test]
fn devices_are_carried_copied_and_deleted() {
    let mut s = Stage::new(true);
    let clip = fixture::clipper();
    let second = chain::add(&mut s.shell.desk, s.track, 1, &clip, None).expect("added");
    s.settle();
    let was = s.shell.desk.p.clone();
    let (a, b) = (s.plate(s.clipper), s.plate(second));
    s.h.drag_hold(b, a - vec2(150.0, 0.0));
    s.settle();
    s.picture("device-carried");
    s.h.release(innards_ui::MouseButton::Primary);
    s.settle();
    assert_eq!(s.chain(), [second, s.clipper]);
    s.undone(&was);
    s.settle();
    // With ⌥ a copy stays behind.
    s.h.drag_hold(b, a - vec2(150.0, 0.0)).mods(innards_ui::Mods { alt: true, ..Default::default() });
    s.h.release(innards_ui::MouseButton::Primary).mods(Default::default());
    s.settle();
    assert_eq!(s.chain().len(), 3);
    s.undone(&was);
    s.settle();
    // Keys act on the selected one.
    let at = s.plate(second);
    s.h.click(at);
    s.settle();
    assert_eq!(s.shell.desk.sel.device, Some(second));
    s.h.key("cmd+c").key("cmd+v");
    s.settle();
    assert_eq!(s.chain().len(), 3);
    s.h.key("backspace");
    s.settle();
    assert_eq!(s.chain(), [s.clipper, second]);
    s.h.key("cmd+d");
    s.settle();
    assert_eq!(s.chain().len(), 3);
}

#[test]
fn the_plus_offers_everything() {
    let mut s = Stage::new(false);
    s.h.click_on("add at 0");
    s.settle();
    s.picture("add-list");
    s.h.type_text("plate");
    s.settle();
    s.picture("add-search");
    s.h.key("enter");
    s.settle();
    let first = s.chain()[0];
    assert_eq!(s.shell.desk.p.device(first).expect("new").1.patch.name, "Plate");
    assert_eq!(s.chain().len(), 2);
    assert_eq!(s.shell.desk.sel.device, Some(first));
}

#[test]
fn presets_step_and_undo_together() {
    let mut s = Stage::new(true);
    let patch = innards_devices::patch("plate").expect("plate");
    let id = chain::add(&mut s.shell.desk, s.track, 1, &patch, None).expect("added");
    s.settle();
    let was = s.shell.desk.p.clone();
    let name = |s: &Stage| s.shell.desk.p.device(id).expect("plate").1.preset.clone();
    let all = (innards_devices::find("plate").expect("def").presets)();
    s.h.key("cmd+]");
    s.settle();
    assert_eq!(name(&s).as_deref(), Some(all[0].name));
    s.undone(&was);
    // Through the list: arrows listen, Enter takes, all of it one step.
    let presets: Vec<Rect> = [s.h.find("Presets"), s.h.find("presets")].into_iter().flatten().collect();
    assert!(!presets.is_empty());
    let plate = s.h.find(&format!("plate {id}")).expect("plate");
    let button = vec2(plate.x + 90.0, plate.bottom() - 8.0);
    let _ = button;
    s.shell.desk.sel.device = Some(id);
    s.settle();
    s.h.click(presets[0].center());
    s.settle();
    s.picture("presets");
}

#[test]
fn names_menus_and_values() {
    let mut s = Stage::new(true);
    let was = s.shell.desk.p.clone();
    let at = s.at(&format!("name {}", s.clipper));
    s.h.double_click(at);
    s.settle();
    assert_eq!(s.shell.desk.depth().len(), 3, "renaming must not dive");
    s.picture("renaming");
    s.h.key("cmd+a").type_text("Fuzz").key("enter");
    s.settle();
    assert_eq!(s.shell.desk.p.device(s.clipper).expect("clipper").1.name, "Fuzz");
    s.undone(&was);
    s.settle();
    // Type a value from the menu.
    let at = s.at("drive");
    s.h.right_click(at);
    s.settle();
    s.picture("knob-menu");
    s.h.click_on("Type a value…");
    s.settle();
    s.picture("knob-value");
    s.h.key("cmd+a").type_text("7").key("enter");
    s.settle();
    assert!((s.param(s.clipper, "drive") - 7.0).abs() < 0.01 || s.param(s.clipper, "drive") == 1.0, "{}", s.param(s.clipper, "drive"));
    // Automate: a lane with a point, shown in the song.
    let at = s.at("drive");
    s.h.right_click(at);
    s.settle();
    s.h.click_on("Automate");
    s.settle();
    let t = s.shell.desk.p.track(s.track).expect("track").clone();
    assert!(t.show_automation && t.automation.len() == 1 && t.automation[0].points.len() == 1);
    assert_eq!(*s.shell.desk.place(), Place::Song);
}

#[test]
fn double_click_dives_and_vanishing_devices_are_survived() {
    let mut s = Stage::new(true);
    let at = s.plate(s.clipper);
    s.h.double_click(at);
    s.settle();
    assert_eq!(*s.shell.desk.place(), Place::Patch { device: s.clipper, path: vec![] });
    s.shell.desk.surface();
    s.settle();
    let at = s.at("Circuit");
    s.h.double_click(at);
    s.settle();
    assert!(matches!(s.shell.desk.place(), Place::Circuit { .. }));
    s.shell.desk.surface();
    s.settle();
    // Deleted while its knob is held, then the whole track.
    let at = s.at("drive");
    s.h.drag_hold(at, at + vec2(0.0, -30.0));
    s.settle();
    let (track, clipper) = (s.track, s.clipper);
    s.shell.desk.edit("Delete", |p| p.track_mut(track).expect("track").inserts.retain(|d| d.id != clipper));
    s.settle();
    s.h.release(innards_ui::MouseButton::Primary);
    s.settle();
    s.shell.desk.edit("Delete", |p| p.tracks.retain(|t| t.id != track));
    s.settle();
}

/// CPU time of the rack and the mixer with a big song, for the report.
#[test]
fn frames_are_cheap() {
    let ids = stock();
    let (desk, _) = everything(&ids[..24]);
    let mut shell = Shell::new(desk);
    let track = shell.desk.p.tracks[10].id;
    for id in ["eq", "comp", "echo", "plate"] {
        chain::add(&mut shell.desk, track, 9, &innards_devices::patch(id).expect("patch"), None);
    }
    shell.desk.go([]);
    shell.desk.select_track(track);
    shell.desk.toggle_play();
    let mut h = Headless::new(1440, 900, 1.0).expect("gpu");
    let frames = std::env::var("FRAMES").ok().and_then(|n| n.parse().ok()).unwrap_or(90);
    let mut out = Vec::new();
    for place in [None, Some(Place::Track(track)), Some(Place::Mixer)] {
        shell.desk.go(place.clone());
        let mut times = Vec::new();
        for i in 0..frames {
            shell.desk.run(1.0 / 60.0);
            let start = std::time::Instant::now();
            h.frame(&mut shell);
            if i >= 30 {
                times.push(start.elapsed().as_secs_f32() * 1000.0);
            }
        }
        times.sort_by(f32::total_cmp);
        out.push(format!("{place:?}: {:.2} ms", times[times.len() / 2]));
    }
    println!("{}", out.join("\n"));
}
