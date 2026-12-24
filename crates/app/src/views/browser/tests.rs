//! The browser, used the way a person would.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use innards_dsp::Sample;
use innards_ui::{Headless, MouseButton, Rect, vec2};

use super::shelf::{Section, Thing};
use super::{Browser, STARS};
use crate::desk::Desk;
use crate::fixture;
use crate::parts::catalogue;
use crate::parts::payload::{DevicePayload, SamplePayload};

/// The drawer alone, beside an empty stage.
struct Drawer {
    browser: Browser,
    desk: Desk,
}

impl innards_ui::App for Drawer {
    fn frame(&mut self, ui: &mut innards_ui::Ui) {
        let r = ui.window().take_right(300.0);
        self.browser.show(ui, &mut self.desk, r);
    }
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("innards-browser-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("folder");
    dir
}

fn drawer(dir: &Path) -> (Drawer, Headless) {
    // Tests of clicks shouldn't wait for devices being built.
    catalogue::stock();
    let mut desk = Desk::offline();
    desk.library = fixture::library(dir, 0);
    desk.open(fixture::song(), None);
    let mut d = Drawer { browser: Browser::default(), desk };
    let mut h = Headless::new(900, 800, 1.0).expect("headless");
    h.wait(300).frame(&mut d).wait(300).frame(&mut d);
    (d, h)
}

/// Every track with its devices and clips.
fn tracks(d: &Drawer) -> Vec<(String, Vec<u64>, usize)> {
    let devices = |t: &innards_song::Track| t.instrument.iter().chain(&t.inserts).map(|d| d.id).collect();
    d.desk.p.all_tracks().map(|t| (t.name.clone(), devices(t), t.clips.len())).collect()
}

fn at(h: &Headless, name: &str) -> Rect {
    h.find(name).unwrap_or_else(|| panic!("no `{name}`"))
}

#[test]
fn search_and_enter_add_a_device_as_one_step() {
    let (mut d, mut h) = drawer(&folder("search"));
    let before = tracks(&d);
    d.browser.find = true;
    h.frame(&mut d).type_text("haze").frame(&mut d).frame(&mut d);
    assert!(h.find("Haze").is_some() && h.find("Subline").is_none());
    // Once to the first hit, once to add it.
    h.key("enter").frame(&mut d).frame(&mut d);
    assert_eq!(d.browser.chosen, Some(Thing::Device { id: "haze", preset: None }));
    assert_eq!(tracks(&d), before);
    h.key("enter").frame(&mut d);
    assert_ne!(tracks(&d), before);
    assert!(d.desk.p.devices().any(|d| d.patch.name.eq_ignore_ascii_case("haze")));
    d.desk.undo();
    assert_eq!(tracks(&d), before);
}

#[test]
fn a_click_chooses_and_a_double_click_adds() {
    let (mut d, mut h) = drawer(&folder("click"));
    let before = tracks(&d);
    let row = at(&h, "Subline").center();
    h.click(row).frame(&mut d);
    assert_eq!(d.browser.chosen, Some(Thing::Device { id: "subline", preset: None }));
    assert_eq!(tracks(&d), before);
    // Unfold with the keyboard, choose the first preset, fold again.
    h.key("right").frame(&mut d).key("down").frame(&mut d);
    assert!(matches!(d.browser.chosen, Some(Thing::Device { id: "subline", preset: Some(_) })));
    h.key("left").frame(&mut d).frame(&mut d);
    assert_eq!(d.browser.chosen, Some(Thing::Device { id: "subline", preset: None }));
    h.wait(1000).frame(&mut d);
    h.double_click(row).frame(&mut d);
    assert_ne!(tracks(&d), before);
    d.desk.undo();
    assert_eq!(tracks(&d), before);
}

#[test]
fn stars_are_remembered() {
    let dir = folder("stars");
    let (mut d, mut h) = drawer(&dir);
    h.move_to(at(&h, "Subline").center()).frame(&mut d).frame(&mut d);
    h.click_on("star Subline").frame(&mut d);
    assert_eq!(d.desk.library.read(STARS), "device subline");
    h.click_on("Only favourites").frame(&mut d).frame(&mut d);
    assert!(h.find("Subline").is_some() && h.find("Haze").is_none());
    h.click_on("star Subline").frame(&mut d).frame(&mut d);
    assert_eq!(d.desk.library.read(STARS), "");
    assert!(h.find("Subline").is_none());
}

#[test]
fn dragging_a_device_carries_it() {
    let (mut d, mut h) = drawer(&folder("drag"));
    let before = tracks(&d);
    h.drag_hold(at(&h, "Subline").center(), vec2(200.0, 300.0)).frame(&mut d).frame(&mut d);
    let held = h.ui().dragged::<DevicePayload>().expect("carries it");
    assert_eq!(*held, DevicePayload { id: "subline".into(), preset: None });
    h.release(MouseButton::Primary).frame(&mut d).frame(&mut d);
    assert!(h.ui().dragged::<DevicePayload>().is_none());
    assert_eq!(tracks(&d), before);
}

#[test]
fn a_dragged_file_leaves_nothing_behind_unless_used() {
    let dir = folder("file");
    let (mut d, mut h) = drawer(&dir);
    let tone = Sample::mono("knock", 48_000.0, (0..4800).map(|i| (i as f32 * 0.05).sin()).collect());
    tone.save_wav(&dir.join("knock.wav")).expect("wav");
    d.browser.enter(dir);
    h.click_on("Files").frame(&mut d).wait(300).frame(&mut d);
    h.drag_hold(at(&h, "knock").center(), vec2(200.0, 300.0)).frame(&mut d).frame(&mut d);
    let held = h.ui().dragged::<SamplePayload>().expect("carries the file");
    assert!(d.desk.p.samples.get(&held.0).is_some());
    h.release(MouseButton::Primary).frame(&mut d).frame(&mut d);
    assert!(d.desk.p.samples.get(&held.0).is_none());
}

/// As when a pack makes way for a newer one.
#[test]
fn a_file_that_was_replaced_is_heard_as_it_is_now() {
    let dir = folder("replaced");
    let (mut d, mut h) = drawer(&dir);
    let at = dir.join("knock.wav");
    let thing = Thing::File(at.clone());
    let mut heard = |frames: usize| {
        Sample::mono("knock", 48_000.0, vec![0.5; frames]).save_wav(&at).expect("wav");
        h.frame(&mut d);
        d.browser.tryout.ask(h.ui(), &d.desk, &thing, true);
        for _ in 0..200 {
            h.wait(10).frame(&mut d);
            if !d.browser.tryout.is_loading(&thing) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        d.browser.tryout.sound(&thing).expect("heard").sample.len()
    };
    assert_eq!((heard(4800), heard(4800), heard(9600)), (4800, 4800, 9600));
}

#[test]
fn undo_takes_a_dropped_file_out_of_the_song() {
    let dir = folder("file-undo");
    let (mut d, mut h) = drawer(&dir);
    let tone = Sample::mono("knock", 48_000.0, (0..4800).map(|i| (i as f32 * 0.05).sin()).collect());
    tone.save_wav(&dir.join("knock.wav")).expect("wav");
    d.browser.enter(dir.clone());
    h.click_on("Files").frame(&mut d).wait(300).frame(&mut d);
    h.drag_hold(at(&h, "knock").center(), vec2(200.0, 300.0)).frame(&mut d).frame(&mut d);
    let name = h.ui().dragged::<SamplePayload>().expect("carries the file").0.clone();
    // It is dropped where something takes it.
    d.desk.add_sample(&name);
    h.release(MouseButton::Primary).frame(&mut d).frame(&mut d);
    assert!(d.desk.uses_sample(&name));
    d.desk.undo();
    assert!(d.desk.p.samples.get(&name).is_none(), "still in the pool");
    d.desk.save(&dir.join("Song"));
    d.desk.finish_jobs();
    let text = std::fs::read_to_string(dir.join("Song/project.ron")).expect("saved");
    let files = std::fs::read_dir(dir.join("Song/samples")).expect("samples").flatten();
    assert!(!text.contains("knock") && files.count() == d.desk.p.samples.names().iter().filter(|n| !n.starts_with("factory/")).count());
    d.desk.redo();
    assert!(d.desk.uses_sample(&name) && d.desk.p.samples.get(&name).is_some());
}

#[test]
fn samples_of_the_song_can_be_added_until_they_vanish() {
    let (mut d, mut h) = drawer(&folder("pool"));
    let click = Sample::mono("click", 48_000.0, vec![0.5; 4800]);
    d.desk.p.samples.insert("Door", Arc::new(click));
    h.click_on("Samples").frame(&mut d).wait(300).frame(&mut d);
    let clips = |d: &Drawer| d.desk.p.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    let before = clips(&d);
    let row = at(&h, "Door").center();
    h.double_click(row).frame(&mut d);
    assert_eq!(clips(&d), before + 1);
    d.desk.undo();
    assert_eq!(clips(&d), before);
    // It goes away while chosen: nothing to add, nothing breaks.
    d.desk.p.samples.remove("Door");
    h.frame(&mut d).key("enter").frame(&mut d);
    assert_eq!((clips(&d), d.browser.filter.section), (before, Section::Samples));
}

#[test]
fn people_find_things_by_the_names_they_know() {
    let (mut d, mut h) = drawer(&folder("words"));
    for (typed, id) in [
        ("808", "kit.eight"),
        ("909", "kit.nine"),
        ("autotune", "tune"),
        ("supersaw", "haze"),
        ("piano", "grand"),
        ("sidechain", "duck"),
        ("distortion", "distortion"),
        ("bass", "subline"),
        ("hall", "hall"),
    ] {
        d.browser.find = true;
        h.frame(&mut d).key("cmd+a").type_text(typed).frame(&mut d).frame(&mut d);
        h.key("enter").frame(&mut d).frame(&mut d);
        assert_eq!(d.browser.chosen, Some(Thing::Device { id, preset: None }), "{typed}");
    }
}

#[test]
fn a_track_that_plays_something_keeps_its_sound() {
    let mut desk = Desk::offline();
    desk.open(innards_song::Project::default(), None);
    desk.add_stock("prism", None);
    let first = desk.sel.track.expect("a track");
    assert_eq!(desk.p.track(first).expect("track").name, "Prism");
    // Nothing is written yet: trying another one takes its place.
    desk.add_stock("subline", None);
    assert_eq!((desk.p.tracks.len(), desk.p.tracks[0].name.as_str()), (1, "Subline"));
    desk.edit("Notes", |p| p.add_notes(first, 0, 960, "Subline", vec![innards_song::Note::default()]));
    desk.add_stock("haze", None);
    assert_eq!(desk.p.tracks.len(), 2);
    assert_ne!(desk.sel.track, Some(first));
    // Unless it is asked for; clips named after the sound follow it.
    desk.select_track(first);
    desk.swap_stock("haze", None);
    let t = desk.p.track(first).expect("track");
    assert_eq!((desk.p.tracks.len(), t.name.as_str(), t.clips[0].name.as_str()), (2, "Haze", "Haze"));
    // A name somebody gave stays.
    desk.edit("Rename", |p| p.track_mut(first).expect("track").name = "Lead".into());
    desk.swap_stock("prism", None);
    assert_eq!(desk.p.track(first).expect("track").name, "Lead");
}

#[test]
fn a_click_into_an_old_search_begins_a_new_one() {
    let (mut d, mut h) = drawer(&folder("again"));
    d.browser.find = true;
    h.frame(&mut d).type_text("bass").frame(&mut d).frame(&mut d);
    // Closed while typing, and opened again.
    let mut nothing = Nothing;
    h.frame(&mut nothing).frame(&mut nothing).frame(&mut d);
    h.wait(700).click_on("browser search").frame(&mut d).frame(&mut d).type_text("hall").frame(&mut d).frame(&mut d);
    assert!(h.find("Hall").is_some() && h.find("Subline").is_none());
}

struct Nothing;
impl innards_ui::App for Nothing {
    fn frame(&mut self, _: &mut innards_ui::Ui) {}
}

#[test]
fn tuning_effects_know_the_key_of_the_song() {
    let mut desk = Desk::offline();
    desk.open(innards_song::Project::default(), None);
    desk.edit("Key", |p| p.key = innards_song::Key { root: 9, scale: 2 });
    desk.add_stock("tune", None);
    let id = desk.sel.device.expect("added");
    let of = |desk: &Desk, k: &str| desk.p.device(id).expect("device").1.params.get(k).copied();
    assert_eq!((of(&desk, "key"), of(&desk, "scale")), (Some(9.0), Some(2.0)));
}

#[test]
fn ducking_settings_listen_to_the_drums() {
    let mut desk = Desk::offline();
    desk.open(innards_song::Project::default(), None);
    desk.add_stock("kit", None);
    let drums = desk.sel.track.expect("drums");
    desk.sel.track = None;
    desk.add_stock("subline", None);
    let bass = desk.sel.track.expect("bass");
    assert_ne!(bass, drums);
    desk.add_stock("comp", Some("Duck under the kick"));
    let id = desk.sel.device.expect("added");
    let ear = |desk: &Desk, id| desk.p.device(id).map(|d| (d.0.id, d.1.sidechain));
    assert_eq!(ear(&desk, id), Some((bass, Some(drums))));
    // Turning it on by hand asks for the same.
    desk.add_stock("comp", None);
    let id = desk.sel.device.expect("added");
    assert_eq!(ear(&desk, id), Some((bass, None)));
    desk.turn(id, "sidechain", 1.0);
    assert_eq!(ear(&desk, id), Some((bass, Some(drums))));
}

#[test]
fn space_in_an_empty_search_plays() {
    let mut desk = Desk::offline();
    desk.open(innards_song::Project::default(), None);
    let mut query = String::from(" ");
    crate::parts::space_plays(&mut desk, &mut query);
    desk.run(0.1);
    assert!(desk.playing() && query.is_empty());
    query.push_str("warm ");
    crate::parts::space_plays(&mut desk, &mut query);
    assert!(desk.playing() && query == "warm ");
}
