//! Tests of the frame used with fingers, on tablets and phones.

use innards_song::Project;
use innards_ui::{Event, Headless, Rect, Touch, Vec2, vec2};

use super::Shell;
use super::small::Shape;
use crate::desk::{Desk, Dock};
use crate::fixture;

struct Glass {
    shell: Shell,
    h: Headless,
}

impl Glass {
    fn new(p: Project, w: u32, h: u32) -> Self {
        let mut desk = Desk::offline();
        desk.open(p, None);
        let mut h = Headless::new(w, h, 1.0).expect("headless");
        h.event(Event::Fingers(true));
        let mut g = Self { shell: Shell::new(desk), h };
        g.go();
        g
    }
    fn go(&mut self) -> &mut Self {
        self.h.wait(600).frame(&mut self.shell);
        self
    }
    fn at(&self, name: &str) -> Rect {
        self.h.find(name).unwrap_or_else(|| panic!("no `{name}`"))
    }
    fn tap(&mut self, p: Vec2) -> &mut Self {
        self.h.tap(p);
        self.go()
    }
    fn tap_on(&mut self, name: &str) -> &mut Self {
        let p = self.at(name).center();
        self.tap(p)
    }
    fn shoot(&mut self, name: &str) -> &mut Self {
        if let Ok(dir) = std::env::var("INNARDS_SHOTS") {
            self.go();
            self.h.screenshot(&std::path::Path::new(&dir).join(format!("{name}.png"))).expect("picture");
        }
        self
    }
    fn p(&self) -> &Project {
        &self.shell.desk.p
    }
    fn clip(&self, track: usize) -> Vec2 {
        self.at(&format!("clip {}", self.p().tracks[track].clips[0].id)).center()
    }
}

const TABLET: (u32, u32) = (1180, 820);

fn tablet() -> Glass {
    Glass::new(fixture::song(), TABLET.0, TABLET.1)
}

#[test]
fn the_strip_is_there_for_fingers_only() {
    let mut g = tablet();
    for name in ["Undo", "Redo", "Duplicate", "Delete", "Split", "Copy", "Several", "Value", "Keys", "Find"] {
        let r = g.at(name);
        assert!(r.w >= 40.0 && r.h >= 40.0, "{name}: {r:?}");
    }
    g.h.move_to(vec2(600.0, 300.0));
    g.go();
    assert!(g.h.find("Several").is_none(), "gone with a mouse");
    g.tap(vec2(600.0, 300.0));
    assert!(g.h.find("Several").is_some(), "back with a finger");
}

#[test]
fn the_strip_works_on_what_is_chosen() {
    let mut g = tablet();
    let n = g.p().tracks[2].clips.len();
    let c = g.clip(2);
    g.tap(c).tap_on("Duplicate");
    assert_eq!(g.p().tracks[2].clips.len(), n + 1);
    g.tap_on("Undo");
    assert_eq!(g.p().tracks[2].clips.len(), n);
    // The copy may have moved the view.
    let c = g.clip(2);
    g.tap(c);
    g.tap_on("Delete");
    assert_eq!(g.p().tracks[2].clips.len(), n - 1);
    // Two fingers together take it back, three bring it again.
    g.h.tap_with(2, vec2(700.0, 300.0));
    g.go();
    assert_eq!(g.p().tracks[2].clips.len(), n);
    g.h.tap_with(3, vec2(700.0, 300.0));
    g.go();
    assert_eq!(g.p().tracks[2].clips.len(), n - 1);
}

#[test]
fn switches_stand_in_for_the_keys_that_are_held() {
    let mut g = tablet();
    let n = g.p().tracks[2].clips.len();
    let c = g.clip(2);
    g.tap_on("Copy");
    g.h.swipe(c, c + vec2(0.0, 1.0) + vec2(160.0, 0.0), true);
    g.go();
    assert_eq!(g.p().tracks[2].clips.len(), n + 1, "dragged with Copy on");
    g.tap_on("Copy").tap_on("Several");
    let (a, b) = (g.clip(1), g.clip(2));
    g.shell.desk.sel.clips.clear();
    g.tap(a).tap(b);
    assert_eq!(g.shell.desk.sel.clips.len(), 2);
    g.tap_on("Several").tap(a);
    assert_eq!(g.shell.desk.sel.clips.len(), 1);
}

#[test]
fn the_editor_in_the_dock_keeps_the_keys_when_the_strip_is_used() {
    let mut g = tablet();
    let (track, clip, notes) = {
        let t = &g.p().tracks[2];
        (t.id, t.clips[0].id, t.clips[0].notes().expect("notes").len())
    };
    g.shell.desk.select_track(track);
    g.shell.desk.sel.clips = [clip].into();
    g.shell.desk.dock = Dock::Clip;
    g.go();
    let at = {
        let n = &g.p().clip(clip).and_then(|c| c.1.notes()).expect("notes")[0];
        g.shell.views.roll.place_of(n.start + n.len / 3, n.key).expect("drawn")
    };
    let clips = g.p().tracks[2].clips.len();
    g.tap(at).tap_on("Delete");
    assert_eq!(g.p().clip(clip).and_then(|c| c.1.notes()).map(|n| n.len()), Some(notes - 1));
    assert_eq!(g.p().tracks[2].clips.len(), clips);
}

#[test]
fn a_value_can_be_typed_after_a_finger_was_on_it() {
    let mut g = tablet();
    let name = format!("volume {}", g.p().tracks[2].name);
    let r = g.at(&name);
    g.h.swipe(r.center(), r.center() + vec2(-20.0, 0.0), false);
    g.go();
    g.tap_on("Value");
    g.h.type_text("-7").key("enter");
    g.go();
    assert!((g.p().tracks[2].strip.gain_db + 7.0).abs() < 0.01, "{}", g.p().tracks[2].strip.gain_db);
}

#[test]
fn a_fader_wins_over_scrolling() {
    let mut g = tablet();
    let t = g.p().tracks[2].clone();
    let r = g.at(&format!("volume {}", t.name));
    g.h.swipe(r.center(), r.center() + vec2(-30.0, 25.0), false);
    g.go();
    assert_ne!(g.p().tracks[2].strip.gain_db, t.strip.gain_db);
    // Beside it the heads scroll or stay, but nothing changes.
    let before = format!("{:?}", g.p().tracks.iter().map(|t| (t.id, t.strip)).collect::<Vec<_>>());
    let head = g.at(&format!("head {}", t.name));
    g.h.swipe(vec2(head.x + 30.0, head.y + 14.0), vec2(head.x + 30.0, head.y - 80.0), false);
    g.go();
    assert_eq!(format!("{:?}", g.p().tracks.iter().map(|t| (t.id, t.strip)).collect::<Vec<_>>()), before);
}

#[test]
fn chords_can_be_played_on_the_screen() {
    let mut g = tablet();
    let t = g.p().tracks[2].id;
    g.shell.desk.select_track(t);
    // The engine has to have the song before it can be played.
    g.shell.desk.run(0.2);
    g.tap_on("Keys");
    let r = g.at("keyboard");
    assert!(r.h > 90.0 && r.bottom() <= g.at("Several").y + 1.0);
    let y = r.bottom() - 14.0;
    for i in 0..3 {
        g.h.finger(i, Touch::Down, vec2(r.x + 60.0 + 100.0 * i as f32, y)).wait(20);
    }
    g.h.frame(&mut g.shell);
    let mut loudest = 0.0f32;
    for _ in 0..40 {
        g.shell.desk.run(1.0 / 60.0);
        g.h.frame(&mut g.shell);
        loudest = loudest.max(g.shell.desk.level(t).peak[0]);
    }
    assert!(loudest > 0.0, "it sounds");
    for i in 0..3 {
        g.h.finger(i, Touch::Up, Vec2::ZERO);
    }
    g.go();
    g.tap_on("Keys");
    assert!(g.h.find("keyboard").is_none());
}

/// Upright, on its side, and a small one.
const PHONES: [(u32, u32); 3] = [(412, 915), (915, 412), (360, 780)];

#[test]
fn only_small_windows_are_for_phones() {
    let shape = |w: f32, h: f32| Shape::of(Rect { x: 0.0, y: 0.0, w, h });
    for (w, h) in [(900.0, 600.0), (820.0, 1180.0), (1180.0, 820.0), (744.0, 1133.0)] {
        assert_eq!(shape(w, h), Shape::Full, "{w}x{h}");
    }
    assert_eq!(PHONES.map(|(w, h)| shape(w as f32, h as f32)), [Shape::Tall, Shape::Wide, Shape::Tall]);
}

#[test]
fn on_a_phone_the_bar_leads_everywhere() {
    for (w, h) in PHONES {
        let mut g = Glass::new(fixture::song(), w, h);
        let window = Rect { x: 0.0, y: 0.0, w: w as f32, h: h as f32 };
        for name in ["Song", "Devices", "Clip", "Mixer", "Home", "Play / stop", "Undo", "Menu", "Several"] {
            let r = g.at(name);
            assert!(r.w >= 38.0 && r.h >= 38.0 && window.union(r) == window, "{name} in {w}x{h}: {r:?}");
        }
        for (page, there) in [("Devices", "rack"), ("Clip", "track choice"), ("Mixer", "channel Bass"), ("Song", "head Bass")] {
            g.tap_on(page);
            assert!(g.h.find(there).is_some(), "{page} in {w}x{h}");
            assert_eq!(g.h.find("head Bass").is_some(), page == "Song", "one thing at a time");
        }
        g.tap_on("Home");
        assert_eq!(g.shell.desk.depth().len(), 1);
        g.tap_on("Mixer");
        assert!(g.h.find("channel Bass").is_some(), "straight back in");
    }
}

#[test]
fn the_menu_of_a_phone_has_the_rest() {
    for (w, h) in PHONES {
        let mut g = Glass::new(fixture::song(), w, h);
        g.tap_on("Menu");
        let window = Rect { x: 0.0, y: 0.0, w: w as f32, h: h as f32 };
        let all: Vec<_> = g.h.names().filter(|n| n.0.starts_with("menu ")).map(|n| (n.0.to_string(), n.1)).collect();
        assert!(all.len() >= 6, "{all:?}");
        for (name, r) in all {
            assert!(r.h >= 36.0 && window.union(r) == window, "{name} in {w}x{h}: {r:?}");
        }
        g.tap_on("menu Settings");
        assert!(g.h.find("menu Settings").is_none() && g.shell.dialogs.settings_open);
        g.h.key("escape");
        g.go();
        g.tap_on("Menu").tap_on("menu Find…");
        assert!(g.h.ui().is_typing(), "the search is open");
    }
}

#[test]
fn sounds_are_heard_with_a_tap_and_taken_with_two() {
    let song = innards_content::songs::SONGS.iter().find(|s| s.id == "mouths").expect("a song");
    let mut g = Glass::new((song.build)(), 412, 915);
    let i = g.p().tracks.iter().position(|t| t.name == "The singer").expect("a singer");
    let t = g.p().tracks[i].id;
    g.shell.desk.select_track(t);
    g.tap_on("Devices").tap_on("presets").shoot("sounds on a phone");
    let sound = |g: &Glass| g.p().tracks[i].instrument.as_ref().and_then(|d| d.preset.clone());
    let r = g.at("preset 2");
    assert!(r.h >= 36.0 && r.right() <= 412.0, "{r:?}");
    g.tap_on("preset 2");
    let third = sound(&g);
    assert!(third.is_some() && g.h.find("preset 2").is_some(), "the list stays to hear another");
    g.tap_on("preset 1");
    assert_ne!(sound(&g), third);
    let at = g.at("preset 2").center();
    g.h.tap(at).wait(80).tap(at);
    g.go();
    assert_eq!(sound(&g), third);
    assert!(g.h.find("preset 2").is_none(), "taken");
    g.tap_on("Menu").tap_on("menu Find…").shoot("search on a phone");
}

#[test]
fn a_narrow_head_brings_out_its_controls() {
    let mut g = Glass::new(fixture::song(), 412, 915);
    assert!(g.h.find("mute Bass").is_none());
    g.tap_on("head Bass");
    for name in ["mute Bass", "solo Bass", "volume Bass"] {
        let r = g.at(name);
        assert!(r.h >= 36.0 && r.right() <= 412.0, "{name}: {r:?}");
    }
    g.tap_on("mute Bass");
    assert!(g.p().tracks[0].strip.mute);
    assert!(g.h.find("mute Bass").is_some(), "stays out");
    // Beside it: away.
    g.tap(vec2(300.0, 700.0));
    assert!(g.h.find("mute Bass").is_none());
}

#[test]
fn on_a_phone_the_editor_has_the_keys_to_itself() {
    let mut g = Glass::new(fixture::song(), 412, 915);
    let c = g.clip(2);
    g.tap(c).tap_on("Clip");
    let before = g.p().tracks[2].clips.len();
    g.h.key("cmd+a");
    g.go();
    g.tap_on("Delete");
    assert_eq!(g.p().tracks[2].clips.len(), before, "the clip stays");
    assert!(g.p().tracks[2].clips[0].notes().is_some_and(|n| n.is_empty()), "its notes are gone");
}

#[test]
fn texts_speak_of_what_is_there() {
    let mut g = Glass::new(fixture::song(), 412, 915);
    assert_eq!(g.h.ui().hands("Double-click to write notes here, or press R to record"), "Double-tap to write notes here");
    assert_eq!(g.h.ui().hands("Click to hear it, right-click to automate it."), "Tap to hear it, hold it to automate it.");
    g.h.move_to(vec2(200.0, 300.0));
    g.go();
    assert_eq!(g.h.ui().hands("Click to hear it."), "Click to hear it.");
}

#[test]
fn a_knobs_curve_is_shown_in_the_song() {
    let mut g = Glass::new(fixture::song(), 412, 915);
    let t = g.p().tracks[0].id;
    g.tap_on("Devices");
    g.shell.desk.show_lane = Some((t, None));
    g.go();
    assert!(g.h.find("head Bass").is_some(), "the song");
    g.h.key("cmd+3");
    g.go();
    assert!(g.h.find("channel Bass").is_some(), "the keys work as well");
}

#[test]
fn a_hold_on_a_short_clip_opens_its_menu_wherever_it_is() {
    let mut p = fixture::song();
    let id = p.tracks[0].clips[0].id;
    let c = p.clip_mut(id).unwrap();
    c.len /= 8;
    let name = format!("clip {}", c.id);
    let mut g = Glass::new(p, 412, 915);
    let r = g.at(&name);
    assert!(r.w < 50.0, "{r:?}");
    g.tap(r.center());
    // Right beside the meter of the track.
    for x in [0.2, 0.35, 0.5, 0.65, 0.9] {
        let at = vec2(r.x + r.w * x, r.y + r.h * 0.4);
        g.h.long_press(at);
        g.go();
        assert!(g.h.find("Open notes").is_some(), "{at:?}");
        g.tap(vec2(350.0, 760.0));
    }
}

#[test]
fn another_song_begins_with_the_song() {
    let mut g = Glass::new(fixture::song(), 412, 915);
    g.tap_on("Clip");
    assert!(g.h.find("head Bass").is_none(), "the page of the clip");
    g.shell.desk.open(fixture::song(), None);
    g.go();
    assert!(g.h.find("head Bass").is_some(), "the song");
}
