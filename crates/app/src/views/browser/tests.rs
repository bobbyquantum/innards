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
