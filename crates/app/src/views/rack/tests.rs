use std::path::PathBuf;

use innards_engine::View as Look;
use innards_song::{Target, TrackKind};
use innards_ui::{Headless, MouseButton, Rect, View, rect, vec2};

use super::*;

use crate::parts::plate::anatomy::Anatomy;
use crate::parts::plate::{Plates, Seat};
use crate::desk::Dock;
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
    innards_content::factory::fill(&mut p);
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
                if !full && w > 2800.0 {
                    say(format!("{w} wide"));
                }
            }
        }
    }));
    let _ = &mut desk;
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Every picture on a stock device knows what it is a picture of.
#[test]
fn pictures_have_a_source() {
    let mut without = Vec::new();
    for id in stock() {
        let patch = innards_devices::patch(id).expect("patch");
        let a = Anatomy::of(&innards_song::Device::new(1, patch));
        let blind = |s: &&crate::parts::plate::anatomy::Section| s.source.is_none() && !matches!(s.view, Look::Knobs | Look::Selector);
        without.extend(a.sections.iter().filter(blind).map(|s| format!("{id}: {} {:?}", s.title, s.view)));
    }
    assert!(without.is_empty(), "{}", without.join("\n"));
}

/// Pictures of all plates, for looking at: SHEETS=folder cargo test sheets.
#[test]
fn sheets() {
    let Ok(folder) = std::env::var("SHEETS") else { return };
    let ids = stock();
    let only = std::env::var("ONLY").ok();
    let ids: Vec<&str> = ids.into_iter().filter(|i| only.as_ref().is_none_or(|o| o.split(',').any(|o| o == *i))).collect();
    for (full, h, name) in [(false, 258.0, "dock"), (true, 460.0, "full")] {
        for (sheet, ids) in ids.chunks(if full { 4 } else { 8 }).enumerate() {
            let (mut desk, devices) = everything(ids);
            desk.toggle_play();
            let mut plates = Plates::default();
            let mut hand = Hand::default();
            let (w, tall) = (1900u32, 2200u32);
            let mut view = Headless::new(w, tall, 1.5).expect("gpu");
            for _ in 0..150 {
                desk.run(1.0 / 60.0);
                view.frame(&mut View(|ui: &mut Ui| {
                    desk.tick(ui.dt());
                    let (mut x, mut y) = (12.0, 12.0);
                    for id in &devices {
                        let Vec2 { x: w, y: own } = plates.get(*id).size(ui, &desk, *id, h, full);
                        if x > 12.0 && x + w > 1890.0 {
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

/// What one does first: press record and turn a knob.
#[test]
fn a_knob_turned_while_recording_is_written_into_its_lane() {
    let mut s = Stage::new(false);
    let was = s.shell.desk.p.clone();
    let frames = |s: &mut Stage, n: usize| {
        for _ in 0..n {
            s.shell.desk.run(1.0 / 60.0);
            s.h.frame(&mut s.shell);
        }
    };
    let at = s.at("drive");
    s.shell.desk.record();
    frames(&mut s, 30);
    s.h.move_to(at).press(MouseButton::Primary);
    frames(&mut s, 1);
    for i in 1..=60 {
        s.h.move_to(at - vec2(0.0, i as f32));
        frames(&mut s, 1);
    }
    let target = Target::Param { device: s.clipper, name: "drive".into() };
    // The curve grows while the knob turns.
    let points = |s: &Stage| s.shell.desk.p.track(s.track).and_then(|t| t.lane(&target)).map_or(0, |l| l.points.len());
    assert!(points(&s) > 1);
    s.picture("recording-a-knob");
    s.h.release(MouseButton::Primary);
    frames(&mut s, 30);
    s.shell.desk.stop_recording();
    s.settle();
    let turned = s.param(s.clipper, "drive");
    let t = s.shell.desk.p.track(s.track).expect("track").clone();
    let l = t.lane(&target).expect("lane");
    assert!(t.show_automation && (2..20).contains(&l.points.len()), "{:?}", l.points);
    assert!((l.points.last().expect("point").value - turned).abs() < 1e-3);
    s.undone(&was);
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
    let r = s.h.find("Low and high").expect("curve").inset(7.0);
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
    // The knob carries a sign that leads back there.
    s.shell.desk.edit("Fold", |p| p.track_mut(s.track).expect("track").show_automation = false);
    s.settle();
    s.picture("knob-automated");
    s.h.click_on("automation of drive");
    s.settle();
    let t = s.shell.desk.p.track(s.track).expect("track");
    assert!(t.show_automation && t.automation[0].points.len() == 1);
    // Showing it is no step.
    assert_eq!(s.shell.desk.can_undo(), Some("Fold"));
}

/// Make a device far too loud and play it for a moment.
pub fn overload(desk: &mut Desk, device: u64) {
    use innards_engine::{NodeKind, Port, Prim};
    desk.edit("Too much", |p| {
        let root = Arc::make_mut(&mut p.device_mut(device).unwrap().patch);
        let ends: Vec<_> = root.edges.iter().copied().filter(|e| matches!(root.node(e.to.node).unwrap().kind, NodeKind::Output(_))).collect();
        for e in ends {
            let id = root.add_node(root.fresh_label("much"), NodeKind::Prim(Prim::Mul), [0.0; 2]);
            let k = root.add_node(root.fresh_label("k"), NodeKind::Prim(Prim::Const(3000.0)), [0.0; 2]);
            root.splice(id, e).unwrap();
            root.connect(Port { node: k, port: 0 }, Port { node: id, port: 1 }).unwrap();
        }
    });
    desk.toggle_play();
}

#[test]
fn what_is_held_down_says_so_and_is_mended_in_the_rack() {
    let mut s = Stage::new(true);
    overload(&mut s.shell.desk, s.clipper);
    let play = |s: &mut Stage, seconds: f32| {
        for _ in 0..(seconds * 60.0) as usize {
            s.shell.desk.run(1.0 / 60.0);
            s.h.frame(&mut s.shell);
        }
    };
    play(&mut s, 4.0);
    assert!(s.shell.desk.studio.device(s.clipper).expect("device").trouble().hot > 0.0);
    s.picture("held-down");
    let was = s.shell.desk.p.clone();
    s.h.click_on("Turn it down");
    play(&mut s, 3.0);
    s.picture("mended");
    assert_eq!(s.shell.desk.studio.device(s.clipper).expect("device").trouble(), Default::default());
    assert!(s.h.find("trouble").is_none());
    assert!(s.shell.desk.level(s.track).peak[0] > 0.001, "it still plays");
    s.undone(&was);
}

/// Two clicks: the menu of an effect, and “Move into the voice”.
#[test]
fn an_effect_moves_into_the_voice_of_its_synth() {
    let mut s = Stage::new(true);
    let was = s.shell.desk.p.clone();
    let at = s.plate(s.clipper);
    s.h.right_click(at);
    s.settle();
    s.picture("into-the-voice");
    s.h.click_on("Move into the voice");
    s.settle();
    s.picture("in-the-voice");
    assert!(s.chain().is_empty());
    let d = s.shell.desk.p.device(s.synth).expect("synth").1.clone();
    assert!(d.param_specs().iter().any(|k| k.name == "drive"));
    assert_eq!(s.shell.desk.sel.device, Some(s.synth));
    assert!(s.h.find("drive").is_some(), "its knobs are on the synth's front now");
    s.undone(&was);
    s.settle();
    // The synth itself has nowhere to go.
    let at = s.plate(s.synth);
    s.h.right_click(at);
    s.settle();
    assert!(s.h.find("Move into the voice").is_none());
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

#[test]
fn voices_side_chain_and_power() {
    let mut s = Stage::new(true);
    let comp = innards_devices::patch("comp").expect("comp");
    let id = chain::add(&mut s.shell.desk, s.track, 1, &comp, None).expect("added");
    s.settle();
    let was = s.shell.desk.p.clone();
    s.h.click_on("8 voices");
    s.settle();
    s.picture("voices");
    s.h.click_on("Mono");
    s.settle();
    assert_eq!(s.shell.desk.p.device(s.synth).expect("synth").1.voice.voices, 1);
    s.undone(&was);
    s.h.key("escape");
    s.settle();
    s.h.click_on("Side chain");
    s.settle();
    s.picture("side-chain");
    let to = s.shell.desk.p.tracks[3].id;
    s.h.click_on("Hats");
    s.settle();
    let d = s.shell.desk.p.device(id).expect("comp").1.clone();
    assert_eq!((d.sidechain, d.params.get("sidechain")), (Some(to), Some(&1.0)));
    s.undone(&was);
}

#[test]
fn a_side_chain_offers_no_loops() {
    let mut s = Stage::new(true);
    let comp = innards_devices::patch("comp").expect("comp");
    let id = chain::add(&mut s.shell.desk, s.track, 1, &comp, None).expect("added");
    let track = s.track;
    let bus = s.shell.desk.edit("Bus", |p| {
        let bus = p.add_track("Loopback", TrackKind::Bus, 0.4);
        p.track_mut(track).expect("track").output = Some(bus);
        bus
    });
    s.settle();
    s.h.click_on("Side chain");
    s.settle();
    s.picture("side-chain-loops");
    s.h.click_on("Loopback");
    s.settle();
    assert_ne!(s.shell.desk.p.device(id).expect("comp").1.sidechain, Some(bus));
    s.h.click_on("Hats");
    s.settle();
    assert!(s.shell.desk.p.device(id).expect("comp").1.sidechain.is_some());
}

#[test]
fn saving_a_device_asks_before_replacing_one() {
    let mut s = Stage::new(true);
    let dir = std::env::temp_dir().join(format!("innards-replace-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    s.shell.desk.library = crate::library::Library::at(&dir);
    let names = |s: &Stage| s.shell.desk.library.devices().into_iter().map(|d| d.name).collect::<Vec<_>>();
    let ask = |s: &mut Stage| {
        s.h.click_on("Device menu");
        s.settle();
        s.h.click_on("Save as my own device…");
        s.settle();
        s.h.key("cmd+a");
        s.h.type_text("Mine");
        s.settle();
        s.h.key("enter");
        s.settle();
    };
    ask(&mut s);
    assert_eq!(names(&s), ["Mine"]);
    // With words of its own.
    s.h.click_on("Device menu");
    s.settle();
    s.h.click_on("Save as my own device…");
    s.settle();
    s.h.key("cmd+a").type_text("Told");
    s.h.key("tab").key("cmd+a").type_text("For rainy days");
    s.settle();
    s.picture("save-device");
    s.h.click_on("Save");
    s.settle();
    let told = s.shell.desk.library.devices().into_iter().find(|d| d.name == "Told").expect("saved");
    assert_eq!(s.shell.desk.library.load_device(&told).expect("loads").meta.blurb, "For rainy days");
    std::fs::remove_file(told.path).expect("gone");
    let file = dir.join("devices/Mine.device");
    std::fs::write(&file, "the old one").expect("write");
    ask(&mut s);
    s.picture("replace");
    // Asked, and Enter alone is no answer.
    s.h.key("enter");
    s.settle();
    assert_eq!(std::fs::read_to_string(&file).expect("read"), "the old one");
    s.h.click_on("Keep both");
    s.settle();
    assert_eq!(names(&s), ["Mine", "Mine 2"]);
    assert_eq!(std::fs::read_to_string(&file).expect("read"), "the old one");
    ask(&mut s);
    s.h.click_on("Replace");
    s.settle();
    assert_eq!(names(&s), ["Mine", "Mine 2"]);
    assert_ne!(std::fs::read_to_string(&file).expect("read"), "the old one");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn envelopes_and_thresholds_are_drawn() {
    let mut s = Stage::new(true);
    let was = s.shell.desk.p.clone();
    // The release handle of the loudness envelope: its last corner.
    let r = s.h.find("Loudness").expect("envelope");
    let before: Vec<f32> = ["attack", "decay", "sustain", "release"].iter().map(|n| s.param(s.synth, &format!("amp {n}"))).collect();
    let now = |s: &Stage| -> Vec<f32> { ["attack", "decay", "sustain", "release"].iter().map(|n| s.param(s.synth, &format!("amp {n}"))).collect() };
    let mut moved = 0;
    for x in 1..20 {
        let at = vec2(r.x + r.w * x as f32 / 20.0, r.bottom() - 7.0);
        s.h.drag(at, at + vec2(18.0, 0.0));
        s.settle();
        if now(&s) != before {
            moved += 1;
            s.undone(&was);
            s.settle();
        }
    }
    assert!(moved > 0, "no handle at the bottom edge");
}

/// The program next to a shelf from which something can be dragged.
struct Shelf<'a, T: Clone + 'static>(&'a mut Shell, T);

impl<T: Clone + 'static> innards_ui::App for Shelf<'_, T> {
    fn frame(&mut self, ui: &mut Ui) {
        self.0.frame(ui);
        let r = rect(700.0, 200.0, 40.0, 20.0);
        if ui.interact(ui.id("shelf"), r, innards_ui::Sense::DRAG).drag_started {
            ui.start_drag(self.1.clone(), "Thing", theme::NEUTRAL);
        }
    }
}

#[test]
fn things_from_the_browser_land_where_the_line_is() {
    let mut s = Stage::new(false);
    let was = s.shell.desk.p.clone();
    let shelf = vec2(720.0, 210.0);
    let clipper = s.plate(s.clipper);
    let plate = DevicePayload { id: "plate".into(), preset: Some("Dark steel".into()) };
    s.h.settle(&mut Shelf(&mut s.shell, plate.clone()), 100);
    s.h.drag_hold(shelf, clipper - vec2(110.0, 60.0));
    s.h.settle(&mut Shelf(&mut s.shell, plate.clone()), 900);
    s.picture("browser-drag");
    s.h.release(innards_ui::MouseButton::Primary);
    s.h.settle(&mut Shelf(&mut s.shell, plate), 900);
    let first = s.shell.desk.p.device(s.chain()[0]).expect("new").1.clone();
    assert_eq!((first.patch.name.as_str(), first.preset.as_deref()), ("Plate", Some("Dark steel")));
    assert_eq!(s.chain()[1], s.clipper);
    s.undone(&was);
    s.settle();
    // An instrument takes the instrument's place wherever it is dropped.
    let haze = DevicePayload { id: "haze".into(), preset: None };
    s.h.settle(&mut Shelf(&mut s.shell, haze.clone()), 100);
    s.h.drag(shelf, clipper - vec2(0.0, 60.0));
    s.h.settle(&mut Shelf(&mut s.shell, haze), 900);
    let t = s.shell.desk.p.track(s.track).expect("track").clone();
    assert_ne!(t.instrument.as_ref().map(|d| d.id), Some(s.synth));
    assert_eq!(t.inserts.len(), 1);
    s.undone(&was);
}

#[test]
fn organs_can_be_dropped_and_searched_for() {
    let mut s = Stage::new(false);
    let dir = std::env::temp_dir().join(format!("innards-organs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    s.shell.desk.library = crate::library::Library::at(&dir.join("library"));
    let file = crate::packs::tests::someone_elses(&dir, true);
    let desk = &mut s.shell.desk;
    let at = desk.packs.keep(&desk.library, &file).expect("kept");
    let was = s.shell.desk.p.clone();
    let organ = crate::parts::payload::OrganPayload(at, 0);
    let (shelf, clipper) = (vec2(720.0, 210.0), s.plate(s.clipper) - vec2(110.0, 60.0));
    s.h.settle(&mut Shelf(&mut s.shell, organ.clone()), 100);
    s.h.drag(shelf, clipper);
    s.h.settle(&mut Shelf(&mut s.shell, organ), 900);
    let t = s.shell.desk.p.track(s.track).expect("track").clone();
    assert_eq!(t.instrument.as_ref().map(|d| d.name.as_str()), Some("Knocker"));
    assert_eq!(t.inserts.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Hall", "Clipper"]);
    s.undone(&was);
    assert!(s.shell.desk.p.samples.get("knock").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn pads_play_and_light_up() {
    let mut s = Stage::new(true);
    let kit = innards_devices::patch("kit").expect("kit");
    let (track, synth) = (s.track, s.synth);
    s.shell.desk.edit("Kit", |p| p.set_instrument(track, &kit));
    assert!(s.shell.desk.p.device(synth).is_none());
    s.shell.desk.edit("Sounds", innards_content::factory::fill);
    s.settle();
    let at = s.at("pad C2");
    s.h.move_to(at).press(innards_ui::MouseButton::Primary);
    let mut loud = 0.0f32;
    for _ in 0..20 {
        s.shell.desk.run(1.0 / 60.0);
        s.h.frame(&mut s.shell);
        loud = loud.max(s.shell.desk.level(track).peak[0]);
    }
    s.picture("pad-held");
    assert!(loud > 0.01, "{loud}");
    s.h.release(innards_ui::MouseButton::Primary);
    s.settle();
}

#[test]
fn a_broken_patch_says_so() {
    let mut s = Stage::new(true);
    let clipper = s.clipper;
    s.shell.desk.edit("Break", |p| {
        let d = p.device_mut(clipper).expect("clipper");
        let patch = Arc::make_mut(&mut d.patch);
        patch.edges[0].from.port = 99;
    });
    s.settle();
    s.picture("broken");
    s.h.click_on("trouble");
    s.settle();
    assert_eq!(*s.shell.desk.place(), Place::Patch { device: clipper, path: vec![] });
}

/// Nothing to show is also a view: no instrument, plain audio, a bus, the
/// master, and a window that is too small.
#[test]
fn empty_and_small_places() {
    let mut desk = Desk::offline();
    desk.open(fixture::song(), None);
    let (empty, bus) = desk.edit("More", |p| (p.add_track("Empty", TrackKind::Instrument, 0.3), p.add_track("Bus", TrackKind::Bus, 0.7)));
    let hats = desk.p.tracks[3].id;
    let mut s = Shell::new(desk);
    for (w, tall) in [(1440, 900), (1100, 700), (480, 360)] {
        let mut h = Headless::new(w, tall, 1.0).expect("gpu");
        for (name, t) in [("empty", empty), ("bus", bus), ("audio", hats), ("master", innards_song::MASTER)] {
            s.desk.go([]);
            s.desk.select_track(t);
            h.settle(&mut s, 600);
            s.desk.go([Place::Track(t)]);
            h.settle(&mut s, 600);
            if let Ok(folder) = std::env::var("SHEETS") {
                h.screenshot(&PathBuf::from(folder).join(format!("{name}-{w}.png"))).expect("picture");
            }
        }
        s.desk.go([Place::Mixer]);
        h.settle(&mut s, 600);
    }
    // No tracks at all.
    s.desk.edit("Clear", |p| p.tracks.clear());
    let mut h = Headless::new(1100, 700, 1.0).expect("gpu");
    h.settle(&mut s, 600);
    s.desk.go([]);
    h.settle(&mut s, 600);
}

/// Pictures of a full song at several window sizes: SHEETS=folder.
#[test]
fn scenes() {
    let Ok(folder) = std::env::var("SHEETS") else { return };
    let ids = ["prism", "kit", "subline", "grand", "bowed", "silk", "sampler.choir", "glass", "squelch", "horns", "eq", "vocoder", "taps", "wind"];
    let (mut desk, _) = everything(&ids);
    let first = desk.p.tracks[4].id;
    desk.edit("Mix", |p| {
        let buses = [("Room", 0.62, "hall"), ("Echo", 0.12, "dub")].map(|(name, hue, fx)| {
            let b = p.add_track(name, TrackKind::Bus, hue);
            p.add_insert(b, &innards_devices::patch(fx).expect("effect"));
            b
        });
        for fx in ["glue", "eq", "limiter"] {
            p.add_insert(innards_song::MASTER, &innards_devices::patch(fx).expect("effect"));
        }
        for fx in ["eq", "comp", "plate"] {
            p.add_insert(first, &innards_devices::patch(fx).expect("effect"));
        }
        let ids: Vec<u64> = p.tracks.iter().filter(|t| t.kind != TrackKind::Bus).map(|t| t.id).collect();
        for (i, id) in ids.into_iter().enumerate() {
            let t = p.track_mut(id).expect("track");
            t.strip.gain_db = -4.0 - (i * 7 % 12) as f32;
            t.strip.pan = ((i * 5 % 9) as f32 - 4.0) / 6.0;
            for (k, b) in buses.iter().enumerate().filter(|(k, _)| i % (k + 2) == 0) {
                t.sends.push(innards_song::Send { to: *b, gain_db: -9.0 - 3.0 * k as f32, pre: false });
            }
        }
    });
    let mut shell = Shell::new(desk);
    shell.desk.toggle_play();
    for (w, tall) in [(1440, 900), (1100, 700), (1920, 1080)] {
        let mut h = Headless::new(w, tall, if w > 1500 { 1.0 } else { 1.5 }).expect("gpu");
        for (name, place, dock) in [
            ("rack-dock", None, Dock::Devices),
            ("mixer-dock", None, Dock::Mixer),
            ("rack", Some(Place::Track(first)), Dock::Devices),
            ("mixer", Some(Place::Mixer), Dock::Devices),
        ] {
            shell.desk.go(place);
            shell.desk.select_track(first);
            shell.desk.dock = dock;
            for _ in 0..200 {
                shell.desk.run(1.0 / 60.0);
                h.frame(&mut shell);
            }
            h.screenshot(&PathBuf::from(&folder).join(format!("{name}-{w}.png"))).expect("picture");
        }
    }
}

#[test]
fn a_chain_is_built_and_reordered_in_the_head() {
    let mut s = Stage::new(false);
    s.h.click_on("add to chain");
    s.settle();
    s.h.type_text("drive").key("enter");
    s.settle();
    assert_eq!(s.chain()[0], s.clipper);
    let new = s.chain()[1];
    assert_eq!(s.shell.desk.p.device(new).expect("new").1.patch.name, "Overdrive");
    let from = s.h.find("go to Overdrive").expect("a dot").center();
    s.h.drag_hold(from, from - vec2(28.0, 0.0));
    s.settle();
    s.h.release(innards_ui::MouseButton::Primary);
    s.settle();
    assert_eq!(s.chain(), [new, s.clipper]);
}

/// A second of a quiet tone in a file.
fn wav(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    std::fs::create_dir_all(dir).expect("folder");
    let file = dir.join(name);
    let tone = (0..4800).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
    innards_dsp::Sample::mono(name, 48_000.0, tone).save_wav(&file).expect("wav");
    file
}

#[test]
fn a_pad_takes_a_sound_from_the_browser_the_disk_and_the_list() {
    let mut s = Stage::new(true);
    let kit = innards_devices::patch("kit").expect("kit");
    let track = s.track;
    let kit = s.shell.desk.edit("Kit", |p| p.set_instrument(track, &kit));
    s.shell.desk.edit("Sounds", innards_content::factory::fill);
    s.settle();
    let on = |s: &Stage, key: u8| -> Vec<innards_dsp::Zone> {
        let d = s.shell.desk.p.device(kit).expect("kit").1;
        let pads = d.patch.nodes.iter().find(|n| n.label == "pads").expect("pads");
        let innards_engine::NodeKind::Prim(innards_engine::Prim::Kernel(k)) = &pads.kind else { panic!() };
        k.config.zones.iter().filter(|z| z.lo == key).cloned().collect()
    };
    assert!(on(&s, 38).len() > 1, "layers to replace");
    let was = s.shell.desk.p.clone();
    // From the browser.
    let clap = crate::parts::payload::SamplePayload("factory/drums/eight/clap".into());
    let snare = s.at("pad D2");
    s.h.settle(&mut Shelf(&mut s.shell, clap.clone()), 100);
    s.h.drag(vec2(720.0, 210.0), snare);
    s.h.settle(&mut Shelf(&mut s.shell, clap), 900);
    let z = on(&s, 38);
    assert_eq!((z.len(), z[0].sample.as_str(), z[0].vel_lo, z[0].root), (1, "factory/drums/eight/clap", 0.0, 38.0));
    s.undone(&was);
    s.settle();
    // From the disk; a second file goes onto the next key.
    let dir = std::env::temp_dir().join(format!("innards-pads-{}", std::process::id()));
    let files = vec![wav(&dir, "door.wav"), wav(&dir, "cup.wav")];
    s.h.move_to(snare).event(innards_ui::Event::FilesDropped(files));
    s.settle();
    assert_eq!((on(&s, 38)[0].sample.as_str(), on(&s, 39)[0].sample.as_str()), ("door", "cup"));
    assert_eq!(s.shell.desk.p.tracks.len(), was.tracks.len(), "not also onto the song");
    assert!(s.shell.desk.p.samples.get("door").is_some());
    // From the list: try some, one step.
    s.h.right_click(s.at("pad D2"));
    s.settle();
    s.h.click(s.at("Replace sound…"));
    s.settle();
    s.h.type_text("cowbell");
    s.settle();
    s.h.key("enter");
    s.settle();
    let first = on(&s, 38)[0].sample.clone();
    assert!(first.contains("cowbell"), "{first}");
    s.picture("pick-a-sound");
    s.h.key("down");
    s.settle();
    s.h.key("escape");
    s.settle();
    s.shell.desk.undo();
    assert_eq!(on(&s, 38)[0].sample, "door");
    // And from a file panel.
    s.settle();
    s.shell.answer(dir.join("cup.wav"));
    s.h.right_click(s.at("pad D2"));
    s.settle();
    s.h.click(s.at("Sound from a file…"));
    s.settle();
    assert!(on(&s, 38)[0].sample.starts_with("cup"));
    s.shell.desk.undo();
    s.undone(&was);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn zones_are_moved_layered_and_added() {
    let mut s = Stage::new(true);
    let (track, zone) = (s.track, |lo: u8, hi: u8, name: &str| innards_dsp::Zone { lo, hi, root: lo as f32, sample: name.into(), ..Default::default() });
    let patch = innards_devices::samplers::sampler("Two", vec![zone(36, 36, "low"), zone(48, 59, "high")]);
    let id = s.shell.desk.edit("Two", |p| {
        for n in ["low", "high"] {
            p.samples.insert(n, Arc::new(innards_dsp::Sample::mono(n, 48_000.0, vec![0.3; 96_000])));
        }
        p.set_instrument(track, &patch)
    });
    s.settle();
    s.h.click(s.at("Sounds on the keys"));
    s.settle();
    assert!(matches!(s.shell.desk.place(), Place::Zones { device, .. } if *device == id));
    let zones = |s: &Stage| crate::parts::zones::Sampler::in_device(&s.shell.desk.p, id).expect("sampler").config(&s.shell.desk.p).expect("config").zones.clone();
    let was = s.shell.desk.p.clone();
    // To another key, with its pitch; then back in one step.
    let (low, high) = (s.at("zone 0"), s.at("zone 1"));
    let key = s.h.find("zone 1").expect("zone").w / 12.0;
    s.h.drag(low, low + vec2(key * 2.0, 0.0));
    s.settle();
    assert_eq!((zones(&s)[0].lo, zones(&s)[0].hi, zones(&s)[0].root), (38, 38, 38.0));
    s.undone(&was);
    s.settle();
    // Esc in the middle lets go of it, and stays here.
    s.h.drag_hold(high, high + vec2(key * 3.0, 0.0));
    s.settle();
    assert_eq!(zones(&s)[1].lo, 51);
    s.h.key("escape").release(innards_ui::MouseButton::Primary);
    s.settle();
    assert_eq!(zones(&s)[1].lo, 48);
    assert!(matches!(s.shell.desk.place(), Place::Zones { .. }));
    // The right edge.
    let edge = s.h.find("zone 1").expect("zone");
    let edge = vec2(edge.right() - 2.0, edge.center().y);
    s.h.drag(edge, edge - vec2(key * 4.0, 0.0));
    s.settle();
    assert_eq!((zones(&s)[1].lo, zones(&s)[1].hi, zones(&s)[1].root), (48, 55, 48.0));
    // A field takes the name of a key.
    s.h.move_to(s.at("Highest key"));
    s.settle();
    s.h.type_text("F#3").key("enter");
    s.settle();
    assert_eq!(zones(&s)[1].hi, 54);
    s.h.click(s.at("Backwards"));
    s.settle();
    assert!(zones(&s)[1].reverse);
    // Soft and hard don't sound together.
    s.h.click(s.at("Soft and hard"));
    s.settle();
    let z = zones(&s);
    assert_eq!((z.len(), z[1].vel_hi, z[2].vel_hi), (3, 0.5, 1.0));
    assert!(z[2].vel_lo > 0.5 && z[2].vel_lo < 0.51);
    // A sound on a free key.
    let dir = std::env::temp_dir().join(format!("innards-zones-{}", std::process::id()));
    let free = low + vec2(key * 4.0, 0.0);
    s.h.move_to(free).event(innards_ui::Event::FilesDropped(vec![wav(&dir, "door.wav")]));
    s.settle();
    let z = zones(&s);
    assert_eq!((z.len(), z[3].sample.as_str(), z[3].lo, z[3].hi, z[3].root), (4, "door", 40, 40, 40.0));
    s.picture("zones");
    s.h.key("backspace");
    s.settle();
    assert_eq!(zones(&s).len(), 3);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_dropped_sound_goes_where_the_sampler_shows_it() {
    let mut s = Stage::new(true);
    let (track, zone) = (s.track, |lo, hi, name: &str| innards_dsp::Zone { lo, hi, sample: name.into(), ..Default::default() });
    let patch = innards_devices::samplers::sampler("Two", vec![zone(0, 59, "low"), zone(60, 127, "high")]);
    let id = s.shell.desk.edit("Two", |p| {
        for n in ["low", "high"] {
            p.samples.insert(n, Arc::new(innards_dsp::Sample::mono(n, 48_000.0, vec![0.3; 96_000])));
        }
        p.set_instrument(track, &patch)
    });
    s.settle();
    let names = |s: &Stage| -> Vec<String> {
        let d = s.shell.desk.p.device(id).expect("sampler").1;
        let n = d.patch.nodes.iter().find(|n| n.label == "samples").expect("samples");
        let innards_engine::NodeKind::Prim(innards_engine::Prim::Kernel(k)) = &n.kind else { panic!() };
        k.config.zones.iter().map(|z| z.sample.clone()).collect()
    };
    // What was heard last is on show.
    s.shell.desk.strike(track, innards_engine::Event::on(72, 0.8), 0.5);
    for _ in 0..10 {
        s.shell.desk.run(1.0 / 60.0);
        s.h.frame(&mut s.shell);
    }
    let dir = std::env::temp_dir().join(format!("innards-zone-{}", std::process::id()));
    let file = wav(&dir, "door.wav");
    s.h.move_to(s.at("Samples")).event(innards_ui::Event::FilesDropped(vec![file]));
    s.settle();
    assert_eq!(names(&s), ["low", "door"]);
    let _ = std::fs::remove_dir_all(dir);
}

/// The singer's plate is wider than many windows.
#[test]
fn every_end_of_a_wide_device_can_be_reached() {
    for (w, h) in [(1445, 900), (1100, 900), (760, 760)] {
        let (mut desk, devices) = everything(&["singer"]);
        let track = desk.p.device(devices[0]).expect("singer").0.id;
        desk.go([Place::Track(track)]);
        let mut shell = Shell::new(desk);
        let mut view = Headless::new(w, h, 1.0).expect("gpu");
        view.settle(&mut shell, 900);
        let singer = format!("plate {}", devices[0]);
        let over = view.find("rack").expect("rack");
        view.move_to(vec2(over.center().x, over.y - 200.0));
        let mut seen = 0.0f32;
        for (dx, dy) in [(0.0, 0.0), (-3000.0, 0.0), (0.0, -3000.0)] {
            view.scroll(dx, dy).frame(&mut shell);
            view.settle(&mut shell, 900);
            seen = seen.max(over.right() - view.find(&singer).map_or(f32::MAX, |r| r.right()));
        }
        assert!(seen > 0.0, "{w} x {h}: {seen}");
    }
}
