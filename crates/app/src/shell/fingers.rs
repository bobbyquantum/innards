//! Tests of the frame used with fingers, on tablets and phones.

use innards_song::Project;
use innards_ui::{Event, Headless, Rect, Touch, Vec2, vec2};

use super::Shell;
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
    let before = format!("{:?}", g.p().tracks.iter().map(|t| (t.id, t.strip.clone())).collect::<Vec<_>>());
    let head = g.at(&format!("head {}", t.name));
    g.h.swipe(vec2(head.x + 30.0, head.y + 14.0), vec2(head.x + 30.0, head.y - 80.0), false);
    g.go();
    assert_eq!(format!("{:?}", g.p().tracks.iter().map(|t| (t.id, t.strip.clone())).collect::<Vec<_>>()), before);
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
