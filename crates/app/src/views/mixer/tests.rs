use innards_ui::{Headless, Mods, MouseButton, Vec2, vec2};

use innards_song::Target;

use super::*;
use crate::parts::lanes;
use crate::{Shell, fixture};

struct Stage {
    shell: Shell,
    h: Headless,
}

impl Stage {
    fn new() -> Self {
        let mut desk = Desk::offline();
        desk.open(fixture::song(), None);
        let mut s = Self { shell: Shell::new(desk), h: Headless::new(1440, 900, 1.0).expect("gpu") };
        s.shell.desk.go([Place::Mixer]);
        s.settle();
        s
    }
    fn settle(&mut self) {
        self.h.settle(&mut self.shell, 900);
    }
    fn at(&self, name: &str) -> Vec2 {
        self.h.find(name).unwrap_or_else(|| panic!("no {name}")).center()
    }
    fn gain(&self, i: usize) -> f32 {
        self.shell.desk.p.tracks[i].strip.gain_db
    }
}

#[test]
fn faders_move_alone_and_together() {
    let mut s = Stage::new();
    let was: Vec<f32> = (0..4).map(|i| s.gain(i)).collect();
    let fader = s.h.find("Chords volume").expect("fader");
    let cap = |db: f32, r: Rect| vec2(r.center().x + 9.0, Fader::travel(r).bottom() - Fader::travel(r).h * ValueRange::FADER.position(db));
    let from = cap(was[1], fader);
    s.h.drag(from, from + vec2(0.0, 40.0));
    s.settle();
    assert!(s.gain(1) < was[1] - 1.0 && s.gain(0) == was[0]);
    s.shell.desk.undo();
    assert_eq!(s.gain(1), was[1]);
    s.settle();
    // Three selected with ⇧ move by the same number of dB.
    let title = s.at("title Bass");
    s.h.click(title);
    s.settle();
    let title = s.at("title Lead");
    s.h.mods(Mods { shift: true, ..Default::default() }).click(title).mods(Mods::default());
    s.settle();
    s.h.drag(from, from + vec2(0.0, 40.0));
    s.settle();
    let by = s.gain(1) - was[1];
    assert!(by < -1.0);
    assert!((s.gain(0) - was[0] - by).abs() < 0.01 && (s.gain(2) - was[2] - by).abs() < 0.01);
    assert_eq!(s.gain(3), was[3]);
    s.shell.desk.undo();
    assert_eq!((0..4).map(|i| s.gain(i)).collect::<Vec<_>>(), was);
    // Esc lets go of the selection first, then leaves.
    s.settle();
    s.h.key("escape");
    s.settle();
    assert_eq!(*s.shell.desk.place(), Place::Mixer);
    s.h.key("escape");
    s.settle();
    assert_eq!(*s.shell.desk.place(), Place::Song);
}

/// The card of a group chooses its channels, and folds them away.
#[test]
fn groups_have_a_card() {
    let mut s = Stage::new();
    let ids: Vec<u64> = s.shell.desk.p.tracks.iter().take(3).map(|t| t.id).collect();
    let g = s.shell.desk.edit("Group", |p| {
        let g = crate::views::arrange::ops::make_group(p, &ids).unwrap();
        p.groups[0].name = "Kit".into();
        g
    });
    s.settle();
    let was: Vec<f32> = (0..4).map(|i| s.gain(i)).collect();
    let card = s.at("group Kit");
    s.h.click(card);
    s.settle();
    let fader = s.h.find("Chords volume").expect("fader");
    let travel = Fader::travel(fader);
    let from = vec2(fader.center().x + 9.0, travel.bottom() - travel.h * ValueRange::FADER.position(was[1]));
    s.h.drag(from, from + vec2(0.0, 40.0));
    s.settle();
    let by = s.gain(1) - was[1];
    assert!(by < -1.0 && s.gain(3) == was[3]);
    assert!((s.gain(0) - was[0] - by).abs() < 0.01 && (s.gain(2) - was[2] - by).abs() < 0.01);
    let solo = s.at("solo group Kit");
    s.h.click(solo);
    s.settle();
    assert!(s.shell.desk.p.tracks.iter().all(|t| t.strip.solo == (t.group == Some(g))));
    let fold = s.at("fold group Kit");
    s.h.click(fold);
    s.settle();
    assert!(s.shell.desk.p.groups[0].folded && s.h.find("Chords volume").is_none());
}

#[test]
fn faders_stand_where_their_curves_are() {
    let mut s = Stage::new();
    let bar = s.shell.desk.p.bar();
    let id = s.shell.desk.p.tracks[1].id;
    s.shell.desk.edit("Curve", |p| {
        let t = p.track_mut(id).expect("track");
        t.strip.gain_db = -60.0;
        t.lane_mut(Target::Gain).points = [(0, -20.0), (bar, -20.0), (2 * bar, 0.0)].map(|(tick, value)| innards_song::Point { tick, value, bend: 0.0, hold: false }).into();
    });
    let shown = |s: &Stage| lanes::shown(&s.shell.desk, &s.shell.desk.p.tracks[1], &Target::Gain, s.gain(1));
    s.shell.desk.locate(0);
    s.settle();
    assert!((shown(&s) + 20.0).abs() < 0.1);
    s.shell.desk.locate(2 * bar);
    s.settle();
    assert!(shown(&s).abs() < 0.1);
    // Its cap is where one sees it, and a hand goes on from there. The others
    // that are selected move by as much.
    let was = s.gain(0);
    let title = s.at("title Bass");
    s.h.click(title);
    s.settle();
    let title = s.at("title Chords");
    s.h.mods(Mods { shift: true, ..Default::default() }).click(title).mods(Mods::default());
    s.settle();
    let r = s.h.find("Chords volume").expect("fader");
    let way = Fader::travel(r);
    let from = vec2(r.center().x + 9.0, way.bottom() - way.h * ValueRange::FADER.position(0.0));
    s.h.drag_hold(from, from + vec2(0.0, 40.0));
    s.h.frame(&mut s.shell);
    let by = s.gain(1);
    assert!((-30.0..-1.0).contains(&by), "{by}");
    assert!((s.gain(0) - was - by).abs() < 0.01, "{} {was} {by}", s.gain(0));
    assert_eq!(shown(&s), by, "in the hand");
    s.h.release(MouseButton::Primary);
    s.settle();
    assert!(shown(&s).abs() < 0.1, "with its curve again");
    // Unless one says so.
    s.h.click_on("Keep my setting");
    s.settle();
    assert_eq!(shown(&s), by);
    assert!(s.shell.desk.p.tracks[1].lane(&Target::Gain).expect("lane").off);
}

#[test]
fn one_and_two_go_to_the_ends_of_the_loop() {
    let mut s = Stage::new();
    s.shell.desk.go([]);
    let bar = s.shell.desk.p.bar();
    s.shell.desk.edit("Loop", |p| p.loop_range = (bar, 3 * bar));
    s.h.event(innards_ui::Event::PointerLeft);
    s.settle();
    s.h.key("2");
    s.settle();
    assert_eq!(s.shell.desk.cursor, 3 * bar);
    s.h.key("1");
    s.settle();
    assert_eq!(s.shell.desk.cursor, bar);
}

#[test]
fn escape_puts_a_held_fader_back() {
    let mut s = Stage::new();
    let was = s.gain(0);
    let r = s.h.find("Bass volume").expect("fader");
    let from = r.center();
    s.h.drag_hold(from, from + vec2(0.0, 60.0));
    s.settle();
    assert_ne!(s.gain(0), was);
    s.h.key("escape");
    s.settle();
    s.h.release(MouseButton::Primary);
    s.settle();
    assert_eq!(s.gain(0), was);
    assert_eq!(*s.shell.desk.place(), Place::Mixer);
}

#[test]
fn solo_mute_sends_and_outputs() {
    let mut s = Stage::new();
    s.h.click_on("Solo Bass");
    s.settle();
    s.h.click_on("Solo Lead");
    s.settle();
    let solo: Vec<bool> = s.shell.desk.p.tracks.iter().map(|t| t.strip.solo).collect();
    assert_eq!(solo, [false, false, true, false]);
    s.h.click_on("Mute Hats");
    s.settle();
    assert!(s.shell.desk.p.tracks[3].strip.mute);
    // A send makes a bus, which other channels can then go to.
    s.h.click_on("add send Bass");
    s.settle();
    s.h.click_on("New bus");
    s.settle();
    let bus = s.shell.desk.p.tracks.last().expect("bus").clone();
    assert_eq!(bus.kind, TrackKind::Bus);
    assert_eq!(s.shell.desk.p.tracks[0].sends[0].to, bus.id);
    let r = s.h.find(&format!("send Bass {}", bus.name)).expect("send");
    let was = s.shell.desk.p.tracks[0].sends[0].gain_db;
    s.h.drag(r.center(), r.center() + vec2(25.0, 0.0));
    s.settle();
    assert!(s.shell.desk.p.tracks[0].sends[0].gain_db > was);
    // Before or after the fader.
    s.h.click_on(&format!("pre Bass {}", bus.name));
    s.settle();
    assert!(s.shell.desk.p.tracks[0].sends[0].pre);
    s.h.click_on(&format!("pre Bass {}", bus.name));
    s.settle();
    assert!(!s.shell.desk.p.tracks[0].sends[0].pre);
    s.h.click_on("output Lead");
    s.settle();
    let menu = s.at(&bus.name);
    s.h.click(menu);
    s.settle();
    assert_eq!(s.shell.desk.p.tracks[2].output, Some(bus.id));
}

#[test]
fn slots_carry_devices_between_channels() {
    let mut s = Stage::new();
    let id = s.shell.desk.p.tracks[0].inserts[0].id;
    let synth = s.shell.desk.p.tracks[2].instrument.as_ref().expect("synth").id;
    let from = s.at(&format!("slot {id}")) + vec2(20.0, 0.0);
    let to = s.at(&format!("slot {synth}")) + vec2(0.0, 12.0);
    s.h.drag(from, to);
    s.settle();
    assert_eq!(s.shell.desk.p.tracks[2].inserts[0].id, id);
    s.shell.desk.undo();
    s.settle();
    s.h.click_on(&format!("power {id}"));
    s.settle();
    assert!(s.shell.desk.p.tracks[0].inserts[0].bypass);
    s.h.click_on("add effect Hats");
    s.settle();
    s.h.type_text("gate").key("enter");
    s.settle();
    assert_eq!(s.shell.desk.p.tracks[3].inserts.len(), 1);
}

/// A channel whose device is held down says so in every width.
#[test]
fn what_is_held_down_says_so_and_is_mended_in_the_mixer() {
    let mut s = Stage::new();
    let t = s.shell.desk.p.tracks[0].clone();
    let clipper = t.inserts[0].id;
    crate::views::rack::tests::overload(&mut s.shell.desk, clipper);
    let play = |s: &mut Stage, seconds: f32| {
        for _ in 0..(seconds * 60.0) as usize {
            s.shell.desk.run(1.0 / 60.0);
            s.h.frame(&mut s.shell);
        }
    };
    play(&mut s, 4.0);
    if let Ok(dir) = std::env::var("SHEETS") {
        s.h.screenshot(&std::path::Path::new(&dir).join("mixer-held.png")).unwrap();
    }
    s.h.click_on(&format!("too loud {}", t.name));
    play(&mut s, 0.5);
    if let Ok(dir) = std::env::var("SHEETS") {
        s.h.screenshot(&std::path::Path::new(&dir).join("mixer-held-menu.png")).unwrap();
    }
    s.h.click_on("Turn it down");
    play(&mut s, 3.0);
    assert!(s.h.find(&format!("too loud {}", t.name)).is_none());
    assert_eq!(s.shell.desk.studio.device(clipper).unwrap().trouble(), Default::default());
}

#[test]
fn channels_are_renamed() {
    let mut s = Stage::new();
    let title = s.at("title Lead");
    s.h.double_click(title - vec2(10.0, 0.0));
    s.settle();
    s.h.key("cmd+a").type_text("Voice").key("enter");
    s.settle();
    assert_eq!(s.shell.desk.p.tracks[2].name, "Voice");
    assert_eq!(*s.shell.desk.place(), Place::Mixer);
    s.shell.desk.undo();
    assert_eq!(s.shell.desk.p.tracks[2].name, "Lead");
}

#[test]
fn opening_shows_the_selected_channel() {
    let mut desk = Desk::offline();
    desk.open(fixture::song(), None);
    let mut last = 0;
    desk.edit("Many", |p| {
        for i in 0..24 {
            last = p.add_track(&format!("Extra {i}"), TrackKind::Instrument, 0.3);
        }
    });
    desk.select_track(last);
    let mut s = Stage { shell: Shell::new(desk), h: Headless::new(1440, 900, 1.0).expect("gpu") };
    s.shell.desk.go([Place::Mixer]);
    s.settle();
    let x = s.at("title Extra 23").x;
    assert!(x > 0.0 && x < s.at("title Master").x, "at {x}");
}

#[test]
fn a_send_can_bring_its_own_reverb() {
    let mut s = Stage::new();
    s.h.click_on("add send Bass");
    s.settle();
    s.h.click_on("New reverb");
    s.settle();
    let bus = s.shell.desk.p.tracks.last().expect("bus").clone();
    assert_eq!((bus.kind, bus.name.as_str(), bus.inserts.len()), (TrackKind::Bus, "Reverb", 1));
    assert_eq!(bus.inserts[0].params.get("mix"), Some(&1.0));
    assert_eq!(s.shell.desk.p.tracks[0].sends[0].to, bus.id);
    s.shell.desk.undo();
    assert!(s.shell.desk.p.tracks[0].sends.is_empty());
}

#[test]
fn slim_strips_unfold_when_chosen() {
    let mut desk = Desk::offline();
    desk.open(fixture::song(), None);
    desk.edit("Many", |p| {
        for i in 0..14 {
            p.add_track(&format!("Extra {i}"), TrackKind::Instrument, 0.3);
        }
    });
    let id = desk.p.tracks[0].id;
    desk.select_track(id);
    let mut mixer = Mixer::default();
    let mut h = Headless::new(1200, 300, 1.0).expect("gpu");
    let mut run = |h: &mut Headless, desk: &mut Desk| {
        for _ in 0..20 {
            h.wait(17).frame(&mut innards_ui::View(|ui: &mut innards_ui::Ui| mixer.show(ui, desk, rect(0.0, 0.0, 1200.0, 300.0))));
        }
    };
    run(&mut h, &mut desk);
    let name = desk.p.tracks[0].name.clone();
    let bus = h.find(&format!("add send {name}"));
    assert!(bus.is_some());
    assert!(h.find("Width").is_some());
    assert!(h.find("add send Extra 0").is_none());
}
