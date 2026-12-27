//! The arrangement used by hand: a script of pointer and keys, then a look
//! at what became of the song.

use std::sync::Arc;

use innards_dsp::Sample;
use innards_song::*;
use innards_ui::{App, Headless, Mods, MouseButton, Rect, Ui, Vec2, vec2};

use super::Arrange;
use crate::desk::{Desk, Dock, Place};
use crate::fixture;
use crate::parts::payload::{DevicePayload, SamplePayload};

/// The arrangement alone in a window.
struct Page {
    desk: Desk,
    view: Arrange,
    /// Dragged from a source in the corner of the window, as the browser does.
    sample: Option<String>,
    device: Option<String>,
}

impl App for Page {
    fn frame(&mut self, ui: &mut Ui) {
        self.desk.tick(ui.dt());
        let mut r = ui.window();
        ui.p.film(r);
        let shelf = r.take_top(20.0);
        let id = ui.id("shelf");
        if ui.interact(id, shelf, innards_ui::Sense::DRAG).drag_started {
            if let Some(s) = self.sample.clone() {
                ui.start_drag(SamplePayload(s), "sample", innards_ui::theme::NEUTRAL);
            }
            if let Some(d) = self.device.clone() {
                ui.start_drag(DevicePayload { id: d, preset: None }, "device", innards_ui::theme::NEUTRAL);
            }
        }
        ui.clip(r, 0.0, |ui| self.view.show(ui, &mut self.desk, r));
    }
}

const CMD: Mods = Mods { cmd: true, ..Mods::NONE };
const ALT: Mods = Mods { alt: true, ..Mods::NONE };
const SHIFT: Mods = Mods { shift: true, ..Mods::NONE };

struct Test {
    page: Page,
    h: Headless,
}

impl Test {
    fn new(p: Project) -> Self {
        let mut desk = Desk::offline();
        desk.open(p, None);
        let page = Page { desk, view: Arrange::default(), sample: None, device: None };
        let mut t = Self { page, h: Headless::new(1200, 700, 1.0).expect("headless") };
        t.go();
        t
    }
    fn go(&mut self) {
        self.h.settle(&mut self.page, 700);
    }
    fn p(&self) -> &Project {
        &self.page.desk.p
    }
    fn clip(&self, track: usize, n: usize) -> Clip {
        (*self.p().tracks[track].clips[n]).clone()
    }
    fn rect(&self, name: &str) -> Rect {
        self.h.find(name).unwrap_or_else(|| panic!("no {name}"))
    }
    fn clip_rect(&self, id: u64) -> Rect {
        self.rect(&format!("clip {id}"))
    }
    /// A place on a track's row.
    fn at(&self, track: usize, bar: f64) -> Vec2 {
        let v = &self.page.view;
        let row = v.layout.row(self.p().tracks[track].id).expect("row");
        vec2(v.time.pxf(bar * self.p().bar() as f64), row.main.center().y)
    }
    fn bars(&self, n: f64) -> f32 {
        self.page.view.time.width((n * self.p().bar() as f64) as Tick)
    }
    fn drag(&mut self, a: Vec2, b: Vec2) {
        self.h.drag(a, b);
        self.go();
        // Not the first half of a double-click.
        self.h.wait(600);
        self.go();
    }
    fn click(&mut self, a: Vec2) {
        self.h.click(a).wait(600);
        self.go();
    }
    fn with(&mut self, m: Mods, f: impl FnOnce(&mut Self)) {
        self.h.mods(m);
        f(self);
        self.h.mods(Mods::NONE);
        self.go();
    }
    fn key(&mut self, k: &str) {
        self.h.key(k);
        self.go();
    }
    /// The last step can be undone, and only that.
    fn undoes_to(&mut self, before: &Project) {
        self.page.desk.undo();
        assert_eq!(shape(self.p()), shape(before));
    }
}

/// Everything about a song that the arrangement changes.
fn shape(p: &Project) -> String {
    let tracks = p.all_tracks().map(|t| {
        let clips: Vec<_> = t.clips.iter().map(|c| (c.id, c.start, c.len, c.offset, c.loop_len, c.transpose, c.muted)).collect();
        format!("{} {} {:?} {:?} {:?} {} {:?}", t.id, t.name, clips, t.automation, t.strip, t.height, t.group)
    });
    let song = format!("{:?} {:?} {:?} {:?} {:?}", p.groups, p.ends_at, p.markers, p.loop_range, p.tempo.iter().map(|q| (q.tick, q.bpm)).collect::<Vec<_>>());
    tracks.chain([song]).collect::<Vec<_>>().join("\n")
}

#[test]
fn clips_move_snap_and_copy() {
    let mut t = Test::new(fixture::song());
    let bar = t.p().bar();
    let c = t.clip(2, 0);
    let before = t.p().clone();
    let from = t.clip_rect(c.id).center();
    t.drag(from, from + vec2(-t.bars(2.0) + 3.0, 0.0));
    assert_eq!(t.clip(2, 0).start, bar * 2);
    assert_eq!(t.page.desk.can_undo(), Some("Move clips"));
    t.undoes_to(&before);
    // Free of the grid.
    t.h.settle(&mut t.page, 100);
    t.h.move_to(from).press(MouseButton::Primary);
    t.h.mods(CMD).move_to(from + vec2(-31.0, 0.0)).wait(32).release(MouseButton::Primary).mods(Mods::NONE);
    t.go();
    assert_ne!(t.clip(2, 0).start % (PPQ / 4), 0);
    t.undoes_to(&before);
    // To another instrument track; the audio track is skipped.
    t.go();
    let to = t.at(1, 0.0);
    t.drag(from, vec2(from.x, to.y));
    assert!(t.p().tracks[2].clips.is_empty());
    assert!(t.p().tracks[1].clips.iter().any(|x| x.id == c.id));
    // It replaced what was there.
    assert_eq!(t.p().tracks[1].clips.len(), 2);
    t.undoes_to(&before);
    t.go();
    t.with(ALT, |t| t.drag(from, from + vec2(-t.bars(4.0), 0.0)));
    assert_eq!(t.p().tracks[2].clips.len(), 2);
    assert_eq!(t.page.desk.sel.clips.len(), 1);
    t.undoes_to(&before);
}

#[test]
fn escape_forgets_a_gesture() {
    let mut t = Test::new(fixture::song());
    let before = shape(t.p());
    let from = t.clip_rect(t.clip(2, 0).id).center();
    t.h.drag_hold(from, from + vec2(-200.0, 0.0)).key("escape");
    t.h.move_to(from + vec2(-240.0, 0.0)).wait(32).release(MouseButton::Primary);
    t.go();
    assert_eq!(shape(t.p()), before);
    assert_eq!(t.page.desk.can_undo(), None);
    // Then the selection, then nothing.
    assert!(!t.page.desk.sel.clips.is_empty());
    t.key("escape");
    assert!(t.page.desk.sel.clips.is_empty());
}

#[test]
fn a_clip_that_vanishes_ends_its_gesture() {
    let mut t = Test::new(fixture::song());
    let id = t.clip(2, 0).id;
    let from = t.clip_rect(id).center();
    t.h.drag_hold(from, from + vec2(-100.0, 0.0));
    t.go();
    let track = t.p().tracks[2].id;
    t.page.desk.edit("gone", |p| p.remove_track(track));
    t.h.move_to(from + vec2(-150.0, 0.0)).release(MouseButton::Primary);
    t.go();
    assert_eq!(t.page.desk.can_undo(), Some("gone"));
}

#[test]
fn edges_resize_and_loop() {
    let mut t = Test::new(fixture::song());
    let bar = t.p().bar();
    let c = t.clip(1, 0);
    let before = t.p().clone();
    let r = t.clip_rect(c.id);
    t.drag(vec2(r.right() - 2.0, r.bottom() - 8.0), vec2(r.right() - 2.0 - t.bars(1.0), r.bottom() - 8.0));
    assert_eq!((t.clip(1, 0).len, t.clip(1, 0).loop_len), (bar * 3, None));
    t.undoes_to(&before);
    t.go();
    let r = t.clip_rect(c.id);
    t.drag(vec2(r.x + 2.0, r.center().y), vec2(r.x + 2.0 + t.bars(1.0), r.center().y));
    let id = c.id;
    let left = t.p().clip(id).unwrap().1.clone();
    assert_eq!((left.start, left.offset, left.len), (bar, bar, bar * 3));
    t.undoes_to(&before);
    // The upper corner repeats: over the clip that follows, which makes room.
    t.go();
    let r = t.clip_rect(c.id);
    t.drag(vec2(r.right() - 2.0, r.y + 5.0), vec2(r.right() - 2.0 + t.bars(2.0), r.y + 5.0));
    let long = t.p().clip(id).unwrap().1.clone();
    assert_eq!((long.len, long.loop_len), (bar * 6, Some(bar * 4)));
    let next = t.p().tracks[1].clips.iter().find(|x| x.id != id).unwrap().clone();
    assert_eq!((next.start, next.offset), (bar * 6, bar * 2));
    t.undoes_to(&before);
}

#[test]
fn selecting_with_clicks_and_a_band() {
    let mut t = Test::new(fixture::song());
    let (a, b) = (t.clip(0, 0).id, t.clip(1, 0).id);
    t.click(t.clip_rect(a).center());
    assert_eq!(t.page.desk.sel.clips, [a].into());
    assert_eq!(t.page.desk.dock, Dock::Clip);
    t.with(SHIFT, |t| t.click(t.clip_rect(b).center()));
    assert_eq!(t.page.desk.sel.clips, [a, b].into());
    t.with(SHIFT, |t| t.click(t.clip_rect(a).center()));
    assert_eq!(t.page.desk.sel.clips, [b].into());
    // From the free half of the lead up over the chords.
    let (from, to) = (t.at(2, 1.0), t.at(1, 2.0));
    t.drag(from, to);
    assert_eq!(t.page.desk.sel.clips, [b].into());
    let bar = t.p().bar();
    assert_eq!(t.page.desk.sel.range, Some((bar, bar * 2)));
    assert_eq!(t.page.desk.can_undo(), None);
    t.key("cmd+a");
    assert_eq!(t.page.desk.sel.clips.len(), 5);
    // A click on nothing lets go and sets the cursor.
    let at = t.at(2, 3.0);
    t.click(at);
    assert!(t.page.desk.sel.clips.is_empty() && t.page.desk.sel.range.is_none());
    assert_eq!(t.page.desk.cursor, bar * 3);
}

#[test]
fn swept_time_can_be_deleted_and_inserted() {
    let mut t = Test::new(fixture::song());
    let bar = t.p().bar();
    let before = t.p().clone();
    let (from, to) = (t.at(2, 1.0), t.at(2, 3.0));
    t.drag(from, to);
    t.key("cmd+shift+backspace");
    assert_eq!(t.p().markers[1].tick, bar * 2);
    assert_eq!(t.p().end(), bar * 6);
    t.undoes_to(&before);
    t.go();
    let (from, to) = (t.at(2, 1.0), t.at(2, 3.0));
    t.drag(from, to);
    t.key("cmd+shift+enter");
    assert_eq!(t.p().end(), bar * 10);
    t.undoes_to(&before);
}

#[test]
fn drawing_a_clip() {
    let mut t = Test::new(fixture::song());
    let bar = t.p().bar();
    let before = t.p().clone();
    // Double-click: one bar.
    let at = t.at(2, 1.4);
    t.h.double_click(at).wait(600);
    t.go();
    let c = t.p().tracks[2].clips.iter().find(|c| c.start == bar).expect("a new clip").clone();
    assert_eq!(c.len, bar);
    assert_eq!(t.page.desk.sel.clips, [c.id].into());
    t.undoes_to(&before);
    // Held and dragged: longer.
    let at = t.at(2, 0.4);
    t.h.click(at).press(MouseButton::Primary);
    t.h.move_to(at + vec2(t.bars(2.6), 0.0)).wait(32).release(MouseButton::Primary).wait(600);
    t.go();
    assert_eq!(t.p().tracks[2].clips.iter().find(|c| c.start == 0).map(|c| c.len), Some(bar * 3));
    t.undoes_to(&before);
    // Below the tracks: with a new one.
    let below = vec2(t.at(0, 2.2).x, t.page.view.layout.add.bottom() + 20.0);
    t.h.double_click(below).wait(600);
    t.go();
    assert_eq!(t.p().tracks.len(), 5);
    assert_eq!(t.p().tracks[4].clips[0].start, bar * 2);
    t.undoes_to(&before);
}

#[test]
fn a_new_clip_takes_only_the_free_part_of_a_bar() {
    let mut p = fixture::song();
    let (bar, lead) = (p.bar(), p.tracks[2].id);
    p.add_notes(lead, bar, bar / 2, "Fill", vec![Note::new(0.0, 1.0, 60, 0.8)]);
    p.add_notes(lead, bar * 7 / 4, bar / 4, "Hit", vec![Note::new(0.0, 0.5, 62, 0.8)]);
    let all = |t: &Test| {
        let mut v: Vec<_> = t.p().tracks[2].clips.iter().map(|c| (c.start * 4 / bar, c.len * 4 / bar)).collect();
        v.sort();
        v
    };
    let mut t = Test::new(p);
    let before = all(&t);
    // From close by, and from so far away that the grid is coarser than bars.
    for _ in 0..2 {
        let at = t.at(2, 1.6);
        t.h.double_click(at).wait(600);
        t.go();
        assert_eq!(all(&t), [(4, 2), (6, 1), (7, 1), (16, 16)]);
        t.page.desk.undo();
        t.go();
        t.h.right_click(at);
        t.go();
        let row = t.rect("New clip here").center();
        t.click(row);
        assert_eq!(all(&t), [(4, 2), (6, 1), (7, 1), (16, 16)]);
        t.page.desk.undo();
        assert_eq!(all(&t), before);
        t.page.view.axis.scale = 4.0;
        t.go();
    }
}

#[test]
fn what_is_copied_brings_its_sounds_into_another_song() {
    let mut t = Test::new(fixture::song());
    let take = |level: f32| Arc::new(Sample::mono("take 1", 8000.0, vec![level; 8000]));
    let hats = t.p().tracks[3].id;
    let mine = t.page.desk.edit("Sing", |p| super::ops::add_sample(p, Some(hats), 0, "take 1", &take(0.1), 0.2)).1;
    t.go();
    t.click(t.clip_rect(mine).center());
    t.key("cmd+c");
    // The other song has a take of its own by that name.
    let mut other = fixture::song();
    let theirs = super::ops::add_sample(&mut other, Some(hats), 0, "take 1", &take(0.7), 0.2).1;
    t.page.desk.open(other, None);
    t.go();
    let before = t.p().clone();
    t.page.desk.select_track(hats);
    t.page.desk.locate(before.bar() * 20);
    t.key("cmd+v");
    let new = *t.page.desk.sel.clips.first().expect("pasted");
    let level = |t: &Test, id: u64| {
        let Content::Audio(a) = &t.p().clip(id).expect("clip").1.content else { panic!() };
        t.p().samples.get(&a.sample).expect("its sound").left()[0]
    };
    assert_eq!((level(&t, new), level(&t, theirs)), (0.1, 0.7));
    t.page.desk.undo();
    assert_eq!((t.p().samples.names(), shape(t.p())), (before.samples.names(), shape(&before)));
    // A song without one gets it, by its name.
    t.page.desk.open(fixture::song(), None);
    t.go();
    t.key("cmd+v");
    assert!(t.p().samples.get("take 1").is_some_and(|s| s.left()[0] == 0.1));
}

#[test]
fn cutting_in_two_and_joining() {
    let mut t = Test::new(fixture::song());
    let bar = t.p().bar();
    let id = t.clip(0, 0).id;
    let at = t.at(0, 2.0);
    t.with(CMD, |t| t.click(at));
    let starts = |t: &Test| {
        let mut v: Vec<_> = t.p().tracks[0].clips.iter().map(|c| c.start / bar).collect();
        v.sort();
        v
    };
    assert_eq!(starts(&t), [0, 2]);
    // By key at the playhead, whatever is on the track.
    t.key("escape");
    t.page.desk.locate(bar * 5);
    t.key("s");
    assert_eq!(starts(&t), [0, 2, 5]);
    t.key("cmd+a");
    t.with(SHIFT, |t| {
        for (track, n) in [(1, 0), (1, 1), (2, 0), (3, 0)] {
            t.click(t.clip_rect(t.clip(track, n).id).center());
        }
    });
    t.key("j");
    assert_eq!(starts(&t), [0]);
    assert_eq!(t.p().tracks[0].clips[0].id, id);
    assert_eq!(t.clip(0, 0).len, bar * 8);
}

#[test]
fn shift_selects_everything_up_to_the_click() {
    let mut p = fixture::song();
    let bar = p.bar();
    let track = p.add_track("Beat", innards_song::TrackKind::Instrument, 0.3);
    let ids: Vec<u64> = (0..5).map(|i| p.add_notes(track, i * bar, bar, "Beat", vec![])).collect();
    let mut t = Test::new(p);
    t.click(t.clip_rect(ids[1]).center());
    t.with(SHIFT, |t| t.click(t.clip_rect(ids[4]).center()));
    assert_eq!(t.page.desk.sel.clips, ids[1..].iter().copied().collect());
    t.with(SHIFT, |t| t.click(t.clip_rect(ids[2]).center()));
    assert_eq!(t.page.desk.sel.clips, [ids[1], ids[3], ids[4]].into());
}

#[test]
fn keys_work_on_the_selection() {
    let mut t = Test::new(fixture::song());
    let bar = t.p().bar();
    let id = t.clip(2, 0).id;
    t.click(t.clip_rect(id).center());
    let before = t.p().clone();
    t.key("shift+left");
    t.key("shift+left");
    assert_eq!(t.clip(2, 0).start, bar * 2);
    t.undoes_to(&before);
    t.h.wait(1000);
    t.key("alt+up");
    assert_eq!(t.clip(2, 0).transpose, 1);
    t.key("0");
    assert!(t.clip(2, 0).muted);
    t.key("0");
    t.key("cmd+d");
    assert_eq!(t.clip(2, 1).start, bar * 8);
    t.key("backspace");
    assert_eq!(t.p().tracks[2].clips.len(), 1);
    t.click(t.clip_rect(id).center());
    t.key("cmd+x");
    assert!(t.p().tracks[2].clips.is_empty());
    t.key("z");
    let at = t.at(2, 1.0);
    t.click(at);
    assert_eq!(t.page.desk.cursor, bar);
    t.key("cmd+v");
    t.key("cmd+v");
    assert_eq!(t.p().tracks[2].clips.iter().map(|c| c.start / bar).collect::<Vec<_>>(), [1, 5]);
    t.key("cmd+l");
    assert_eq!(t.p().loop_range, (bar * 5, bar * 9));
}

#[test]
fn double_click_dives_into_a_clip() {
    let mut t = Test::new(fixture::song());
    let id = t.clip(1, 0).id;
    let at = t.clip_rect(id).center();
    t.h.double_click(at);
    t.go();
    assert_eq!(*t.page.desk.place(), Place::Clip(id));
    assert!(t.page.desk.dive_from.is_some());
    assert_eq!(t.page.desk.can_undo(), None);
}

#[test]
fn the_ruler() {
    let mut t = Test::new(fixture::song());
    let bar = t.p().bar();
    let bars = t.rect("bars");
    let x = |t: &Test, b: f64| t.at(0, b).x;
    let low = bars.bottom() - 5.0;
    t.click(vec2(x(&t, 3.0) + 2.0, low));
    assert_eq!(t.page.desk.cursor, bar * 3);
    let before = t.p().clone();
    t.drag(vec2(x(&t, 1.0), low), vec2(x(&t, 3.0), low));
    assert_eq!(t.p().loop_range, (bar, bar * 3));
    t.undoes_to(&before);
    t.go();
    let high = bars.y + 4.0;
    t.drag(vec2(x(&t, 8.0) - 2.0, high), vec2(x(&t, 6.0), high));
    assert_eq!(t.p().loop_range, (0, bar * 6));
    t.drag(vec2(x(&t, 3.0), high), vec2(x(&t, 4.0), high));
    assert_eq!(t.p().loop_range, (bar, bar * 7));
    // Markers.
    let m = t.rect("marker Chorus").center();
    t.drag(m, m + vec2(-t.bars(1.0), 0.0));
    assert_eq!(t.p().markers[1].tick, bar * 3);
    let m = t.rect("marker Chorus").center();
    t.h.double_click(m);
    t.go();
    t.h.type_text("Refrain").key("enter");
    t.go();
    assert_eq!(t.p().markers[1].name, "Refrain");
    let lane = t.rect("markers");
    let new = vec2(x(&t, 6.0) + 2.0, lane.center().y);
    t.h.double_click(new);
    t.go();
    t.h.type_text("End").key("enter");
    t.go();
    assert_eq!(t.p().markers[2], Marker { tick: bar * 6, name: "End".into() });
    let m = t.rect("marker End").center();
    t.h.right_click(m);
    t.go();
    t.h.click_on("Delete marker");
    t.go();
    assert_eq!(t.p().markers.len(), 2);
}

/// The flag at the end of the song: moved, put somewhere, and let go again.
#[test]
fn the_end_can_be_set() {
    let mut t = Test::new(fixture::song());
    let (bar, last) = (t.p().bar(), t.p().end());
    assert_eq!((t.p().ends_at, t.p().finish()), (None, last));
    let before = t.p().clone();
    let flag = t.rect("song end").center();
    t.drag(flag, flag - vec2(t.bars(2.0), 0.0));
    assert_eq!(t.p().ends_at, Some(last - 2 * bar));
    t.undoes_to(&before);
    t.go();
    let bars = t.rect("bars");
    t.h.right_click(vec2(t.at(0, 3.0).x + 1.0, bars.bottom() - 5.0));
    t.go();
    t.h.click_on("End the song here");
    t.go();
    assert_eq!(t.p().ends_at, Some(3 * bar));
    let flag = t.rect("song end").center();
    t.h.right_click(flag);
    t.go();
    t.h.click_on("End when it has rung out");
    t.go();
    assert_eq!(t.p().ends_at, None);
}

/// Tracks picked by hand become a group, which is folded, filled, emptied,
/// moved and taken apart again.
#[test]
fn tracks_are_grouped() {
    let mut t = Test::new(fixture::song());
    // On its icon, away from the controls.
    let grip = |r: Rect| vec2(r.x + 16.0, r.y + 14.0);
    let head = |t: &Test, i: usize| grip(t.rect(&format!("head {}", t.p().tracks[i].name)));
    let order = |t: &Test| t.p().tracks.iter().filter(|t| t.kind != TrackKind::Bus).map(|t| t.id).collect::<Vec<_>>();
    let was = t.p().clone();
    let ids = order(&t);
    let (a, c) = (head(&t, 0), head(&t, 2));
    t.click(a);
    t.with(SHIFT, |t| t.click(c));
    assert_eq!(t.page.view.picked(&t.page.desk), ids[..3]);
    // Without the one in the middle, and with it again.
    let b = head(&t, 1);
    t.with(CMD, |t| t.click(b));
    assert_eq!(t.page.view.picked(&t.page.desk), [ids[0], ids[2]]);
    t.key("cmd+g");
    t.h.type_text("Kit").key("enter");
    t.go();
    let g = t.p().groups[0].id;
    let members = |t: &Test| t.p().members(g).map(|t| t.id).collect::<Vec<_>>();
    assert_eq!((t.p().groups[0].name.as_str(), members(&t)), ("Kit", vec![ids[0], ids[2]]));
    assert_eq!(order(&t)[..3], [ids[0], ids[2], ids[1]], "those of a group are together");
    t.page.desk.undo();
    t.undoes_to(&was);
    t.page.desk.redo();
    t.page.desk.redo();
    t.go();

    // Folded: one strip, no rows, and nothing to undo.
    let fold = t.rect("fold group Kit").center();
    let open = t.page.view.layout.height;
    t.click(fold);
    assert!(t.p().groups[0].folded && t.page.view.layout.row(ids[0]).is_none());
    assert!(t.page.view.layout.height < open);
    assert!(t.h.find(&format!("head {}", t.p().track(ids[0]).unwrap().name)).is_none());
    // A track dropped on it is in it.
    let (from, onto) = (head(&t, 2), t.rect("group Kit").center());
    t.drag(from, onto);
    assert_eq!(members(&t), [ids[0], ids[2], ids[1]]);
    // All at once.
    let mute = t.rect("mute group Kit").center();
    t.click(mute);
    assert!(t.p().members(g).all(|t| t.strip.mute));
    t.page.desk.undo();
    assert!(t.p().members(g).all(|t| !t.strip.mute) && t.p().groups[0].folded, "folding is no step");
    t.go();

    // As a whole below the next track.
    let next = t.p().tracks.iter().find(|t| t.group.is_none() && t.kind != TrackKind::Bus).unwrap().id;
    let below = t.page.view.layout.row(next).unwrap().bottom() - 4.0;
    let from = t.rect("group Kit").center() + vec2(-40.0, 0.0);
    t.drag(from, vec2(from.x, below));
    assert_eq!(order(&t)[0], next);
    assert_eq!(members(&t), [ids[0], ids[2], ids[1]]);
    t.key("shift+g");
    assert!(!t.p().groups[0].folded);

    // Out of it over the title, which is the place above.
    let title = t.rect("group Kit");
    let name = t.p().track(ids[1]).unwrap().name.clone();
    let from = grip(t.rect(&format!("head {name}")));
    t.drag(from, vec2(from.x, title.y + 4.0));
    assert_eq!(members(&t), [ids[0], ids[2]]);
    assert_eq!(order(&t)[..2], [next, ids[1]]);
    let title = t.rect("group Kit").center() + vec2(-40.0, 0.0);
    t.h.right_click(title);
    t.go();
    t.h.click_on("Ungroup");
    t.go();
    assert!(t.p().groups.is_empty() && t.p().tracks.iter().all(|t| t.group.is_none()));
}

#[test]
fn tempo_changes() {
    let mut t = Test::new(fixture::song());
    let bar = t.p().bar();
    let bars = t.rect("bars");
    let at = vec2(t.at(0, 4.0).x + 1.0, bars.bottom() - 5.0);
    t.h.right_click(at);
    t.go();
    t.h.click_on("Change tempo here");
    t.go();
    assert_eq!(t.p().tempo.len(), 2);
    let lane = t.rect("tempo");
    let grip = vec2(t.at(0, 4.0).x, lane.center().y);
    t.drag(grip, grip + vec2(t.bars(1.0), 0.0));
    assert_eq!(t.p().tempo[1].tick, bar * 5);
    let number = grip + vec2(t.bars(1.0) + 20.0, 0.0);
    t.drag(number, number + vec2(0.0, -30.0));
    assert!(t.p().tempo[1].bpm > 112.0);
    // Get there gradually.
    let first = t.rect("tempo point 0");
    let first = vec2(first.x.max(lane.x) + 3.0, first.center().y);
    t.h.right_click(first);
    t.go();
    t.h.click_on("Glide to the next");
    t.go();
    assert!(t.p().tempo[0].glide && !t.p().tempo[1].glide);
    let map = t.p().tempo_map();
    let (a, b) = (t.p().tempo[0].bpm, t.p().tempo[1].bpm);
    assert!((map.bpm_at((bar * 5) as f64 / 2.0) - (a + b) / 2.0).abs() < 0.1);
    // Moving the other point keeps it.
    let grip = vec2(t.at(0, 5.0).x, lane.center().y);
    t.drag(grip, grip + vec2(t.bars(1.0), 0.0));
    assert_eq!((t.p().tempo[1].tick, t.p().tempo[0].glide), (bar * 6, true));
}

#[test]
fn track_heads() {
    let mut t = Test::new(fixture::song());
    let before = t.p().clone();
    t.h.click_on("mute Bass");
    t.go();
    assert!(t.p().tracks[0].strip.mute);
    t.h.click_on("solo Chords");
    t.go();
    assert!(t.p().tracks[1].strip.solo);
    t.page.desk.undo();
    t.undoes_to(&before);
    t.go();
    let v = t.rect("volume Bass").center();
    t.drag(v, v + vec2(-40.0, 0.0));
    assert!(t.p().tracks[0].strip.gain_db < -1.0);
    t.undoes_to(&before);
    t.go();
    // Rename in place.
    let name = t.rect("head Bass");
    t.h.double_click(vec2(name.x + 50.0, name.y + 16.0));
    t.go();
    t.h.type_text("Low").key("enter");
    t.go();
    assert_eq!(t.p().tracks[0].name, "Low");
    t.undoes_to(&before);
    t.go();
    // Clicking away keeps what was typed.
    t.h.wait(600).double_click(vec2(name.x + 50.0, name.y + 16.0));
    t.go();
    t.h.type_text("Deep");
    t.go();
    let away = t.at(2, 1.0);
    t.click(away);
    assert_eq!(t.p().tracks[0].name, "Deep");
    t.undoes_to(&before);
    // Reorder and height.
    t.go();
    let (a, b) = (t.rect("head Bass"), t.rect("head Lead"));
    t.drag(vec2(a.x + 60.0, a.y + 16.0), vec2(a.x + 60.0, b.bottom() - 10.0));
    let names: Vec<_> = t.p().tracks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Chords", "Lead", "Bass", "Hats"]);
    t.undoes_to(&before);
    t.h.settle(&mut t.page, 1000);
    let a = t.rect("head Bass");
    t.drag(vec2(a.x + 60.0, a.bottom() - 1.0), vec2(a.x + 60.0, a.bottom() + 49.0));
    let h = t.rect("head Bass").h;
    assert!((h - a.h - 50.0).abs() < 2.0, "{h} {}", a.h);
    t.undoes_to(&before);
}

#[test]
fn track_menu() {
    let mut t = Test::new(fixture::song());
    let head = t.rect("head Chords");
    t.h.right_click(vec2(head.x + 70.0, head.y + 14.0));
    t.go();
    t.h.click_on("Duplicate");
    t.go();
    assert_eq!(t.p().tracks.len(), 5);
    assert_eq!(t.p().tracks[2].name, "Chords");
    assert_eq!(t.page.desk.sel.track, Some(t.p().tracks[2].id));
    t.key("cmd+backspace");
    assert_eq!(t.p().tracks.len(), 4);
    assert!(t.page.desk.sel.track.is_some());
}

#[test]
fn automation_is_found_from_the_track_head() {
    let mut p = fixture::song();
    let id = p.tracks[2].id;
    for target in [Target::Gain, Target::Pan, Target::Bend] {
        let l = p.track_mut(id).unwrap().lane_mut(target);
        l.points = vec![Point::new(0.0, 0.0), Point::new(8.0, 1.0)];
    }
    let name = p.tracks[2].name.clone();
    let mut t = Test::new(p);
    let lanes = |t: &Test| t.page.view.layout.row(id).unwrap().lanes.len();
    assert_eq!(lanes(&t), 0);
    let button = t.rect(&format!("automation {name}"));
    assert!(button.right() < t.rect(&format!("mute {name}")).x + 1.0);
    t.click(button.center());
    // All at once, in view, on the track that is now selected.
    assert_eq!(lanes(&t), 3);
    assert_eq!(t.page.desk.sel.track, Some(id));
    let (row, seen) = (t.page.view.layout.row(id).unwrap().clone(), t.page.view.layout.lanes);
    assert!(row.main.y >= seen.y - 1.0 && row.lanes[0].bottom() <= seen.bottom() + 1.0, "{row:?} {seen:?}");
    t.click(t.rect(&format!("automation {name}")).center());
    assert_eq!(lanes(&t), 0);
    // Asked for from elsewhere, the lane itself comes into view.
    t.page.view.zoom = 1.6;
    t.page.desk.edit("Show", |p| p.track_mut(id).unwrap().show_automation = true);
    t.page.desk.show_lane = Some((id, Some(Target::Bend)));
    t.go();
    let r = t.page.view.layout.row(id).unwrap().lanes[2];
    let seen = t.page.view.layout.lanes;
    assert!(r.y >= seen.y - 1.0 && r.bottom() <= seen.bottom() + 1.0, "{r:?} {seen:?}");
}

/// A track with six lanes, the third of which moves the least.
fn many_lanes() -> (Project, u64) {
    let mut p = fixture::song();
    let id = p.tracks[0].id;
    let t = p.track_mut(id).unwrap();
    let targets = [(Target::Gain, -50.0, 5.0), (Target::Pan, -0.8, 0.8), (Target::Bend, 0.0, 0.1), (Target::Wheel, 0.0, 0.8), (Target::Pressure, 0.0, 0.2)];
    for (target, low, high) in targets {
        t.lane_mut(target).points = vec![Point::new(0.0, low), Point::new(8.0, high)];
    }
    let d = t.instrument.as_ref().unwrap().id;
    t.lane_mut(Target::Param { device: d, name: "cutoff".into() }).points = vec![Point::new(0.0, 200.0), Point::new(9.0, 9000.0)];
    (p, id)
}

#[test]
fn lanes_fold_without_a_step_or_a_change() {
    let (p, id) = many_lanes();
    let name = p.tracks[0].name.clone();
    let mut t = Test::new(p);
    let folded = |t: &Test| t.p().track(id).unwrap().automation.iter().map(|l| l.folded).collect::<Vec<_>>();
    let steps = |t: &Test| (t.page.desk.can_undo().map(str::to_string), t.page.desk.is_dirty());
    // One real step before, which undo is to find.
    t.page.desk.edit("Rename", |p| p.track_mut(id).unwrap().name = "Other".into());
    t.page.desk.edit("Rename", |p| p.track_mut(id).unwrap().name = name.clone());
    let was = steps(&t);
    let heights = |t: &Test| t.page.view.layout.row(id).unwrap().lanes.iter().map(|r| r.h).collect::<Vec<_>>();
    t.go();
    t.click(t.rect(&format!("automation {name}")).center());
    // Four that move are open, the rest is slim.
    assert_eq!(folded(&t).iter().filter(|f| !**f).count(), 4);
    assert!(folded(&t)[2] && !folded(&t)[5], "{:?}", folded(&t));
    assert_eq!(heights(&t).iter().filter(|h| **h == super::layout::SLIM).count(), 2);
    // Chevron, then a double-click on the slim head.
    t.click(t.rect(&format!("fold {name} 1")).center());
    assert!(folded(&t)[1]);
    let r = t.page.view.layout.row(id).unwrap().lanes[1];
    t.h.double_click(vec2(60.0, r.center().y)).wait(600);
    t.go();
    assert!(!folded(&t)[1]);
    // The strip itself unfolds too, and can't be drawn on by accident.
    let r = t.page.view.layout.row(id).unwrap().lanes[2];
    let at = vec2(t.at(0, 3.0).x, r.center().y);
    t.drag(at, at + vec2(t.bars(1.0), 5.0));
    t.h.double_click(at).wait(600);
    t.go();
    assert!(!folded(&t)[2]);
    // With alt all of them.
    let at = t.rect(&format!("fold {name} 0")).center();
    t.with(ALT, |t| t.click(at));
    assert_eq!(folded(&t), [true; 6]);
    // Closing and opening leaves them as they were.
    t.click(t.rect(&format!("automation {name}")).center());
    t.click(t.rect(&format!("automation {name}")).center());
    assert_eq!(folded(&t), [true; 6]);
    let at = t.rect(&format!("fold {name} 0")).center();
    t.with(ALT, |t| t.click(at));
    t.click(t.rect(&format!("automation {name}")).center());
    t.click(t.rect(&format!("automation {name}")).center());
    assert_eq!(folded(&t), [false; 6]);
    // None of that was an edit, and undoing one leaves the lanes alone.
    assert_eq!(steps(&t), was);
    t.page.desk.undo();
    let track = t.p().track(id).unwrap();
    assert_eq!((track.name.as_str(), track.show_automation), ("Other", true));
}

#[test]
fn all_automation_is_shown_and_hidden_at_once() {
    let (mut p, id) = many_lanes();
    let other = p.tracks[2].id;
    p.track_mut(other).unwrap().lane_mut(Target::Pan).points = vec![Point::new(0.0, 0.0), Point::new(8.0, 0.5)];
    let mut t = Test::new(p);
    let shown = |t: &Test| t.p().all_tracks().filter(|t| t.show_automation).map(|t| t.id).collect::<Vec<_>>();
    t.click(t.rect("all automation").center());
    assert_eq!(shown(&t), [id, other]);
    assert!(t.p().track(id).unwrap().automation.iter().any(|l| l.folded));
    t.key("shift+a");
    assert!(shown(&t).is_empty());
    assert!(!t.page.desk.is_dirty() && t.page.desk.can_undo().is_none());
}

#[test]
fn removing_a_lane_takes_the_menu_and_says_how_to_get_it_back() {
    let (mut p, id) = many_lanes();
    p.track_mut(id).unwrap().automation.truncate(2);
    p.track_mut(id).unwrap().show_automation = true;
    let name = p.tracks[0].name.clone();
    let mut t = Test::new(p);
    let before = t.p().clone();
    t.click(t.rect(&format!("lane menu {name} 0")).center());
    t.h.click_on("Remove this automation");
    t.go();
    assert_eq!(t.p().track(id).unwrap().automation.len(), 1);
    assert!(t.page.desk.notices.iter().any(|n| n.text.contains("Volume") && n.text.contains("Undo")));
    t.undoes_to(&before);
}

/// The lead with its volume going up from -20 to 0 dB over bars `a` to `b`
/// and back at once.
fn ridden(a: f64, b: f64) -> (Project, u64) {
    let mut p = fixture::song();
    let id = p.tracks[2].id;
    p.loop_on = false;
    let t = p.track_mut(id).unwrap();
    t.show_automation = true;
    t.lane_mut(Target::Gain).points =
        vec![Point::new(0.0, -20.0), Point::new(a * 4.0, -20.0), Point::new(b * 4.0 - 0.01, 0.0), Point::new(b * 4.0, -20.0)];
    (p, id)
}

/// The volume the engine gives a track at some bars, in dB.
fn heard(p: &Project, track: u64, bars: &[f64]) -> Vec<f32> {
    let mut d = Desk::offline();
    d.open(p.clone(), None);
    let mut out = Vec::new();
    for b in bars {
        d.locate((b * p.bar() as f64) as Tick);
        d.toggle_play();
        (0..12).for_each(|_| {
            d.run(1.0 / 60.0);
            d.tick(1.0 / 60.0);
        });
        out.push(20.0 * d.level(track).gain.log10());
        d.toggle_play();
        d.run(1.0 / 60.0);
    }
    out
}

fn hears(p: &Project, track: u64, what: &[(f64, f32)]) {
    let bars: Vec<f64> = what.iter().map(|w| w.0).collect();
    let got = heard(p, track, &bars);
    // The engine is a few frames further on when it is asked.
    let near = got.iter().zip(what).all(|(g, w)| (g - w.1).abs() < 1.6);
    assert!(near, "{got:?} for {what:?}, {:?}", p.track(track).unwrap().automation[0].points);
}

/// Blocks of the first lane of a track, in bars.
fn found(p: &Project, track: u64) -> Vec<(f64, f64)> {
    let t = p.track(track).unwrap();
    let l = &t.automation[0];
    let bars = |t: Tick| (t as f64 / p.bar() as f64 * 100.0).round() / 100.0;
    super::lanes::blocks::blocks(l, &super::lanes::spec(t, &l.target).unwrap(), p.bar()).iter().map(|b| (bars(b.from), bars(b.to))).collect()
}

#[test]
fn a_block_of_automation_is_used_like_a_clip() {
    let (p, id) = ridden(2.0, 4.0);
    hears(&p, id, &[(1.0, -20.0), (3.0, -10.0), (5.0, -20.0)]);
    let mut t = Test::new(p.clone());
    let head = |t: &Test, bar: f64| vec2(t.at(2, bar).x, t.page.view.layout.row(id).unwrap().lanes[0].y + 7.0);
    let spots = |t: &Test| t.page.view.blocks.len();
    // By its header, with the grid.
    t.drag(head(&t, 2.5), head(&t, 5.45));
    assert_eq!(found(t.p(), id), [(5.0, 7.0)]);
    assert_eq!(t.page.desk.can_undo(), Some("Move automation"));
    hears(t.p(), id, &[(1.0, -20.0), (3.0, -20.0), (6.0, -10.0), (7.2, -20.0)]);
    t.undoes_to(&p);
    // A point in it is still a point.
    let r = t.page.view.layout.row(id).unwrap().lanes[0];
    let spec = innards_song::score::gain_spec();
    let point = vec2(t.at(2, 2.0).x, super::lanes::y_of(super::lanes::area(r), spec.to_unit(-20.0)));
    t.drag(point, point - vec2(0.0, 12.0));
    assert!(t.p().track(id).unwrap().automation[0].points[1].value > -18.0);
    assert_eq!((spots(&t), t.p().track(id).unwrap().automation[0].points[1].tick), (0, 2 * p.bar()));
    t.undoes_to(&p);
    // Copied with alt, then again with the key, and moved by one step.
    t.with(ALT, |t| t.drag(head(t, 2.5), head(t, 4.5)));
    assert_eq!(found(t.p(), id), [(2.0, 4.0), (4.0, 6.0)]);
    assert_eq!(spots(&t), 1);
    hears(t.p(), id, &[(3.0, -10.0), (5.0, -10.0), (6.2, -20.0)]);
    t.key("cmd+d");
    assert_eq!(found(t.p(), id), [(2.0, 4.0), (4.0, 6.0), (6.0, 8.0)]);
    t.key("shift+right");
    assert_eq!(found(t.p(), id), [(2.0, 4.0), (4.0, 6.0), (7.0, 9.0)]);
    t.key("backspace");
    assert_eq!(found(t.p(), id), [(2.0, 4.0), (4.0, 6.0)]);
    // Chosen with shift, both go.
    t.click(head(&t, 2.5));
    t.with(SHIFT, |t| t.click(head(t, 4.5)));
    assert_eq!(spots(&t), 2);
    t.key("backspace");
    assert_eq!(found(t.p(), id), []);
    hears(t.p(), id, &[(3.0, -20.0), (5.0, -20.0)]);
    assert_eq!(t.p().tracks[2].clips.len(), 1);
}

#[test]
fn blocks_are_stretched_repeated_cut_and_joined() {
    let (p, id) = ridden(2.0, 4.0);
    let mut t = Test::new(p.clone());
    let head = |t: &Test, bar: f64| vec2(t.at(2, bar).x, t.page.view.layout.row(id).unwrap().lanes[0].y + 7.0);
    let end = |t: &Test| head(t, 4.0) - vec2(3.0, 0.0);
    t.drag(end(&t), head(&t, 6.0));
    assert_eq!(found(t.p(), id), [(2.0, 6.0)]);
    hears(t.p(), id, &[(1.0, -20.0), (4.0, -10.0), (6.2, -20.0)]);
    t.undoes_to(&p);
    t.with(ALT, |t| t.drag(end(t), head(t, 8.0)));
    assert_eq!(t.page.desk.can_undo(), Some("Repeat automation"));
    hears(t.p(), id, &[(3.0, -10.0), (5.0, -10.0), (7.0, -10.0), (8.2, -20.0)]);
    t.undoes_to(&p);
    t.go();
    // With the scissors, like clips.
    t.with(CMD, |t| t.click(head(t, 3.0)));
    assert_eq!(found(t.p(), id), [(2.0, 3.0), (3.0, 4.0)]);
    t.drag(head(&t, 3.5), head(&t, 6.5));
    // What it leaves is where the curve was before it, up to where the curve
    // goes on: a jump.
    assert_eq!(found(t.p(), id), [(2.0, 3.0), (4.0, 5.0), (6.0, 7.0)]);
    hears(t.p(), id, &[(2.5, -15.0), (3.5, -10.0), (6.5, -5.0), (7.2, -20.0)]);
    t.page.desk.undo();
    t.go();
    t.click(head(&t, 2.5));
    t.with(SHIFT, |t| t.click(head(t, 3.5)));
    t.key("j");
    assert_eq!(found(t.p(), id), [(2.0, 4.0)]);
    assert!(t.p().track(id).unwrap().automation[0].cuts.is_empty());
}

#[test]
fn a_block_can_be_pasted_onto_another_control() {
    let (mut p, id) = ridden(2.0, 4.0);
    p.track_mut(id).unwrap().lane_mut(Target::Pan);
    let mut t = Test::new(p);
    let lane = |t: &Test, i: usize| t.page.view.layout.row(id).unwrap().lanes[i];
    t.click(vec2(t.at(2, 2.5).x, lane(&t, 0).y + 7.0));
    t.key("cmd+c");
    let at = vec2(t.at(2, 5.0).x, lane(&t, 1).bottom() - 8.0);
    t.h.right_click(at);
    t.go();
    t.h.click_on("Paste here");
    t.go();
    let pan = &t.p().track(id).unwrap().automation[1];
    let spec = innards_song::score::pan_spec();
    let at = |bar: f64| super::lanes::position(&pan.points, &spec, bar * 3840.0).unwrap();
    // From -20 to 0 dB on the way from -60 to 12.
    assert!((at(5.0) - 40.0 / 72.0).abs() < 0.01 && (at(6.99) - 60.0 / 72.0).abs() < 0.01, "{:?}", pan.points);
    assert!((at(4.0) - 0.5).abs() < 0.01 && (at(8.0) - 0.5).abs() < 0.01);
    // Without a lane that was clicked it goes back to its own.
    t.click(vec2(t.at(2, 6.5).x, t.at(0, 0.0).y + 200.0));
    t.page.view.chosen = Default::default();
    t.page.desk.locate(0);
    t.key("cmd+v");
    assert_eq!(found(t.p(), id), [(0.0, 2.0), (2.0, 4.0)]);
}

#[test]
fn clips_take_their_automation_along() {
    // The clip is on bars 4 to 8.
    let (mut p, id) = ridden(5.0, 7.0);
    let synth = p.tracks[2].instrument.as_ref().unwrap().id;
    let cutoff = Target::Param { device: synth, name: "cutoff".into() };
    p.track_mut(id).unwrap().lane_mut(cutoff.clone()).points = vec![Point::new(20.0, 200.0), Point::new(24.0, 9000.0), Point::new(25.0, 200.0)];
    let clip = p.tracks[2].clips[0].id;
    let mut t = Test::new(p.clone());
    let on = |t: &Test, bar: f64| t.at(2, bar) + vec2(0.0, 12.0);
    t.drag(on(&t, 5.0), on(&t, 2.0));
    assert_eq!(t.clip(2, 0).start, p.bar());
    assert_eq!(found(t.p(), id), [(2.0, 4.0)]);
    hears(t.p(), id, &[(1.0, -20.0), (3.0, -10.0), (6.0, -20.0)]);
    assert_eq!(t.p().track(id).unwrap().automation[1].points.iter().map(|q| q.tick).min(), Some(2 * p.bar()));
    t.undoes_to(&p);
    // Copied, with a key and with the clipboard.
    t.go();
    t.click(on(&t, 5.0));
    t.key("cmd+d");
    assert_eq!(found(t.p(), id), [(5.0, 7.0), (9.0, 11.0)]);
    t.undoes_to(&p);
    t.page.desk.sel.clips = [clip].into();
    t.go();
    t.key("cmd+c");
    t.page.desk.locate(10 * p.bar());
    t.key("cmd+v");
    assert_eq!(found(t.p(), id), [(5.0, 7.0), (11.0, 13.0)]);
    t.undoes_to(&p);
    // Step by step it ends up in the same place.
    t.page.desk.sel.clips = [clip].into();
    t.go();
    for _ in 0..3 {
        t.key("shift+left");
    }
    assert_eq!(found(t.p(), id), [(2.0, 4.0)]);
    hears(t.p(), id, &[(1.0, -20.0), (3.0, -10.0), (6.0, -20.0)]);
    let ticks = |p: &Project| p.track(id).unwrap().automation[0].points.iter().map(|q| q.tick).collect::<Vec<_>>();
    assert!(ticks(t.p()).len() <= ticks(&p).len(), "{:?}", ticks(t.p()));
    t.undoes_to(&p);
    // On another track, the volume comes along but not the knobs of the synth.
    t.go();
    let to = t.at(1, 5.0);
    t.drag(on(&t, 5.0), to);
    let chords = t.p().tracks[1].id;
    // Its own volume is another, and holds again after the clip.
    assert!(found(t.p(), chords).contains(&(5.0, 7.0)));
    hears(t.p(), chords, &[(3.0, 0.0), (4.5, -20.0), (6.0, -10.0), (8.2, 0.0)]);
    assert_eq!(t.p().tracks[1].automation.len(), 1);
    assert_eq!(t.p().track(id).unwrap().automation[1], p.track(id).unwrap().automation[1]);
    t.undoes_to(&p);
    // Switched off, automation stays where it is.
    t.go();
    t.click(t.rect("along").center());
    t.drag(on(&t, 5.0), on(&t, 2.0));
    assert_eq!(t.clip(2, 0).start, p.bar());
    assert_eq!(found(t.p(), id), [(5.0, 7.0)]);
}

#[test]
fn a_fader_in_a_track_head_is_automated_from_its_menu() {
    let mut p = fixture::song();
    let id = p.tracks[2].id;
    p.track_mut(id).unwrap().height = 90.0;
    let name = p.tracks[2].name.clone();
    let mut t = Test::new(p);
    let at = t.rect(&format!("volume {name}")).center();
    t.h.right_click(at);
    t.go();
    t.h.click_on("Automate");
    t.go();
    let track = t.p().track(id).unwrap();
    assert!(track.show_automation);
    assert_eq!(track.lane(&Target::Gain).unwrap().points.len(), 1);
}

#[test]
fn automation_by_hand() {
    let mut p = fixture::song();
    let id = p.tracks[2].id;
    p.track_mut(id).unwrap().show_automation = true;
    p.track_mut(id).unwrap().lane_mut(Target::Gain);
    let mut t = Test::new(p);
    let lane = |t: &Test| t.p().tracks[2].automation[0].clone();
    let r = t.page.view.layout.row(id).unwrap().lanes[0];
    let x = |t: &Test, b: f64| t.at(0, b).x;
    let before = t.p().clone();
    // Double-click on nothing, then a click on the line.
    let p1 = vec2(x(&t, 1.0), r.bottom() - 14.0);
    t.h.double_click(p1).wait(700);
    t.go();
    assert_eq!(lane(&t).points.len(), 1);
    assert_eq!(lane(&t).points[0].tick, t.p().bar());
    t.undoes_to(&before);
    t.go();
    t.h.double_click(p1).wait(700);
    t.go();
    let p2 = vec2(x(&t, 3.0), p1.y);
    t.click(p2);
    assert_eq!(lane(&t).points.len(), 2);
    // Move the second up, bend the line between.
    let up = vec2(p2.x, r.y + 14.0);
    t.drag(p2, up);
    assert!(lane(&t).points[1].value > lane(&t).points[0].value + 10.0);
    let mid = vec2((p1.x + p2.x) * 0.5, (p1.y + up.y) * 0.5);
    t.drag(mid, mid + vec2(0.0, 12.0));
    assert!(lane(&t).points[0].bend > 0.1, "{:?}", lane(&t).points);
    // Both at once with a box, then as a group.
    t.drag(vec2(x(&t, 0.5), r.y + 3.0), vec2(x(&t, 3.5), r.bottom() - 4.0));
    assert!(t.page.view.blocks.is_empty());
    assert_eq!(t.page.view.chosen.ticks.len(), 2);
    let old = lane(&t);
    t.drag(up, up + vec2(t.bars(1.0), 0.0));
    assert_eq!(lane(&t).points[0].tick, old.points[0].tick + t.p().bar());
    t.key("backspace");
    assert!(lane(&t).points.is_empty());
    assert_eq!(t.p().tracks[2].clips.len(), 1);
    // By hand.
    t.with(ALT, |t| t.drag(vec2(x(t, 1.0), r.y + 16.0), vec2(x(t, 3.0), r.bottom() - 10.0)));
    let n = lane(&t).points.len();
    assert!((2..8).contains(&n), "{n}");
    // Double-click on a point deletes it.
    let q = lane(&t).points[0];
    let spec = innards_song::score::gain_spec();
    let y = super::lanes::y_of(super::lanes::area(r), spec.to_unit(q.value));
    let at = vec2(x(&t, 1.0), y);
    t.h.wait(1000).double_click(at);
    t.go();
    assert_eq!(lane(&t).points.len(), n - 1);
}

#[test]
fn points_dragged_past_the_start_of_the_song_keep_their_shape() {
    let mut p = fixture::song();
    let (bar, id) = (p.bar(), p.tracks[2].id);
    p.track_mut(id).unwrap().show_automation = true;
    let points: Vec<Point> = [(4.0, -20.0), (8.0, -3.0), (12.0, -10.0)].map(|q| Point::new(q.0, q.1)).into();
    p.track_mut(id).unwrap().lane_mut(Target::Gain).points = points;
    let mut t = Test::new(p);
    let r = t.page.view.layout.row(id).unwrap().lanes[0];
    let x = |t: &Test, b: f64| t.at(0, b).x;
    t.drag(vec2(x(&t, 0.5), r.y + 3.0), vec2(x(&t, 3.5), r.bottom() - 4.0));
    assert_eq!(t.page.view.chosen.ticks.len(), 3);
    let y = super::lanes::y_of(super::lanes::area(r), innards_song::score::gain_spec().to_unit(-10.0));
    t.drag(vec2(x(&t, 3.0), y), vec2(x(&t, 0.5), y));
    let ticks: Vec<Tick> = t.p().tracks[2].automation[0].points.iter().map(|q| q.tick / bar).collect();
    assert_eq!(ticks, [0, 1, 2]);
}

#[test]
fn an_empty_lane_offers_the_usual_controls() {
    let mut p = fixture::song();
    let id = p.tracks.iter().find(|t| t.instrument.is_some()).expect("instrument").id;
    p.track_mut(id).unwrap().show_automation = true;
    p.track_mut(id).unwrap().automation.clear();
    let mut t = Test::new(p);
    t.h.click_on("automate Pitch bend");
    t.go();
    assert_eq!(t.p().track(id).unwrap().automation[0].target, Target::Bend);
    // A plain drag draws, as long as there is nothing to choose.
    let r = t.page.view.layout.row(id).unwrap().lanes[0];
    t.drag(vec2(t.at(0, 1.0).x, r.bottom() - 8.0), vec2(t.at(0, 3.0).x, r.y + 8.0));
    assert!(t.p().track(id).unwrap().automation[0].points.len() >= 2);
}

#[test]
fn a_flat_line_can_be_pulled() {
    let mut p = fixture::song();
    let id = p.tracks[0].id;
    p.track_mut(id).unwrap().show_automation = true;
    p.track_mut(id).unwrap().lane_mut(Target::Pan);
    let mut t = Test::new(p);
    let before = t.p().clone();
    let r = t.page.view.layout.row(id).unwrap().lanes[0];
    let from = vec2(t.at(0, 2.0).x, r.center().y);
    t.drag(from, from + vec2(0.0, -15.0));
    let l = &t.p().tracks[0].automation[0];
    assert!(l.points.len() == 1 && l.points[0].value > 0.2);
    t.undoes_to(&before);
}

#[test]
fn bends_go_to_whole_semitones() {
    let mut p = fixture::song();
    let id = p.tracks[0].id;
    p.track_mut(id).unwrap().show_automation = true;
    p.track_mut(id).unwrap().lane_mut(Target::Bend);
    let mut t = Test::new(p);
    let bent = |t: &Test| t.p().tracks[0].automation[0].points.last().map(|q| q.value);
    let r = t.page.view.layout.row(id).unwrap().lanes[0];
    let from = vec2(t.at(0, 2.0).x, r.center().y);
    t.drag(from, from + vec2(0.0, -13.0));
    // Only around that place: the rest of the song isn't out of tune.
    let l = t.p().tracks[0].automation[0].points.clone();
    assert_eq!((l.len(), l[0].value, l[2].value), (3, 0.0, 0.0));
    let v = l[1].value;
    assert!(v >= 1.0 && v == v.round(), "{v}");
    // Between the notes with cmd.
    let from = from + vec2(t.bars(2.0), 0.0);
    t.with(CMD, |t| t.drag(from, from + vec2(0.0, 5.3)));
    let v = bent(&t).unwrap();
    assert!((v - v.round()).abs() > 0.01, "{v}");
}

#[test]
fn drawing_leaves_the_rest_of_the_song_alone() {
    use super::gesture::PointEdit;
    let mut p = fixture::song();
    let (id, bar) = (p.tracks[0].id, p.bar());
    p.track_mut(id).unwrap().lane_mut(Target::Bend);
    let spec = super::lanes::spec(p.track(id).unwrap(), &Target::Bend).unwrap();
    let draw = |p: &mut Project, a: Tick, b: Tick, u: f32| {
        let drawn = [(a, u), (b, u + 0.1)].into();
        super::lanes::apply(p, id, 0, &PointEdit::Free { drawn, last: (0.0, 0.0) });
    };
    let at = |p: &Project, t: Tick| {
        let points = &p.track(id).unwrap().automation[0].points;
        super::lanes::position(points, &spec, t as f64).unwrap()
    };
    draw(&mut p, 2 * bar, 3 * bar, 0.8);
    for t in [0, bar, 2 * bar - 2, 3 * bar + 2, 9 * bar] {
        assert!((at(&p, t) - 0.5).abs() < 0.01, "{t}: {}", at(&p, t));
    }
    assert!((at(&p, 2 * bar) - 0.8).abs() < 0.01);
    // Inside a line that is there already.
    let l = &mut p.track_mut(id).unwrap().automation[0];
    l.points = [(0, 0.0), (8 * bar, 1.0)].map(|(tick, u)| Point { tick, value: spec.from_unit(u), bend: 0.0, hold: false }).into();
    draw(&mut p, 2 * bar, 3 * bar, 0.8);
    for (t, u) in [(bar, 0.125), (2 * bar - 2, 0.25), (3 * bar + 2, 0.375), (6 * bar, 0.75)] {
        assert!((at(&p, t) - u).abs() < 0.01, "{t}: {}", at(&p, t));
    }
    // Going on where the last drawing ended leaves no notch.
    let n = p.track(id).unwrap().automation[0].points.len();
    draw(&mut p, 3 * bar + 20, 4 * bar, 0.9);
    assert!((at(&p, 3 * bar + 10) - 0.9).abs() < 0.02, "{}", at(&p, 3 * bar + 10));
    assert_eq!(p.track(id).unwrap().automation[0].points.len(), n + 2);
}

#[test]
fn getting_around() {
    let mut t = Test::new(dense());
    let v = |t: &Test| (t.page.view.axis, t.page.view.scroll, t.page.view.zoom);
    let at = t.at(3, 2.0);
    let (a, ..) = v(&t);
    t.h.move_to(at).scroll(-120.0, 0.0);
    t.go();
    assert!(v(&t).0.start > a.start);
    let under = t.page.view.time.tick(at.x);
    t.h.mods(CMD).scroll(0.0, 60.0).wait(16).mods(Mods::NONE);
    t.go();
    assert!(v(&t).0.scale > a.scale * 1.2);
    assert!((t.page.view.time.tick(at.x) - under).abs() < 30.0);
    t.h.pinch(1.2);
    t.go();
    let (.., zoom) = v(&t);
    t.h.mods(ALT).scroll(0.0, 60.0).wait(16).mods(Mods::NONE);
    t.go();
    assert!(v(&t).2 > zoom);
    t.h.scroll(0.0, -200.0);
    t.go();
    assert!(v(&t).1 > 0.0);
    t.key("z");
    let (axis, scroll, _) = v(&t);
    assert!(axis.start == 0.0 && scroll == 0.0);
    // Again goes back.
    t.key("z");
    assert!(v(&t).0.start > 0.0);
    // The frame in the overview.
    let o = t.rect("overview");
    t.h.click(vec2(o.right() - 60.0, o.center().y));
    t.go();
    assert!(v(&t).0.start > axis.start);
}

#[test]
fn the_view_follows_the_playhead() {
    let mut t = Test::new(dense());
    t.h.pinch(1.0);
    t.page.view.axis.scale = 60.0;
    t.page.desk.locate(PPQ * 14);
    t.page.desk.toggle_play();
    let mut seen = 0;
    for _ in 0..400 {
        t.page.desk.run(1.0 / 60.0);
        t.h.frame(&mut t.page);
        let x = t.page.view.time.pxf(t.page.desk.now());
        seen += (x >= t.page.view.time.x && x <= t.page.view.time.right()) as u32;
    }
    assert!(seen >= 398, "{seen}");
    assert!(t.page.view.axis.start > 1.0);
}

#[test]
fn dropping_things() {
    let mut p = fixture::song();
    p.samples.insert("kit/tick", Arc::new(Sample::mono("tick", 48_000.0, vec![0.3; 48_000])));
    let mut t = Test::new(p);
    let bar = t.p().bar();
    let before = t.p().clone();
    t.page.sample = Some("kit/tick".into());
    // Over an audio track: there.
    let to = t.at(3, 2.0);
    t.drag(vec2(20.0, 10.0), to);
    let c = t.p().tracks[3].clips.iter().find(|c| c.name == "tick").expect("dropped").clone();
    assert_eq!(c.start, bar * 2);
    assert_eq!(t.p().tracks.len(), 4);
    t.undoes_to(&before);
    // Over an instrument: a new track.
    let to = t.at(0, 1.0);
    t.drag(vec2(20.0, 10.0), to);
    assert_eq!((t.p().tracks.len(), t.p().tracks[4].clips[0].start), (5, bar));
    t.undoes_to(&before);
    let (track, tick) = t.page.view.at(&t.page.desk, to).expect("on the stage");
    assert_eq!((track, tick), (Some(before.tracks[0].id), bar));
    // An instrument from the browser, if there are any yet.
    let Some(d) = innards_devices::devices().find(|d| !d.is_effect()) else { return };
    t.page.sample = None;
    t.page.device = Some(d.id.into());
    let below = vec2(t.at(0, 2.0).x, t.page.view.layout.add.center().y);
    t.drag(vec2(20.0, 10.0), below);
    assert_eq!(t.p().tracks.len(), 5);
}

#[test]
fn files_become_clips() {
    let dir = std::env::temp_dir().join(format!("innards-arrange-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let files = ["one.wav", "two.wav"].map(|n| dir.join(n));
    for f in &files {
        Sample::mono("x", 48_000.0, vec![0.3; 48_000]).save_wav(f).unwrap();
    }
    let mut t = Test::new(fixture::song());
    let before = t.p().clone();
    let hats = before.tracks[3].id;
    let one = t.page.desk.import(&files[0], Some(hats), 0).expect("read");
    let end = t.p().clip(one).unwrap().1.end();
    let two = t.page.desk.import(&files[1], Some(hats), end).expect("read");
    assert_eq!(t.p().clip(one).unwrap().1.end(), t.p().clip(two).unwrap().1.start);
    t.page.desk.undo();
    t.undoes_to(&before);
    // Onto an instrument: a track of its own, still one step to undo.
    t.page.desk.import(&files[0], Some(before.tracks[0].id), 0);
    assert_eq!((t.p().tracks.len(), t.p().tracks[4].name.as_str()), (5, "one"));
    t.undoes_to(&before);
    assert!(t.page.desk.import(&dir.join("none.wav"), None, 0).is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_empty_song_invites() {
    let mut t = Test::new(Project::new("Untitled", 120.0));
    // One click: a kit, and a pattern to fill.
    t.h.click_on("Drums");
    t.go();
    let p = t.p();
    assert_eq!((p.tracks.len(), p.tracks[0].clips.len(), p.tracks[0].clips[0].len), (1, 1, p.bar()));
    assert!(p.tracks[0].instrument.is_some() && t.page.desk.dock == Dock::Clip);
    t.page.desk.undo();
    t.page.desk.undo();
    t.go();
    let r = t.page.view.layout.lanes;
    t.h.double_click(vec2(r.x + 40.0, r.y + 30.0)).wait(600);
    t.go();
    assert_eq!(t.p().tracks.len(), 1);
    assert_eq!(t.p().tracks[0].clips.len(), 1);
}

#[test]
fn the_grid() {
    let mut t = Test::new(fixture::song());
    t.key("g");
    assert!(!t.page.desk.grid.on);
    t.h.click_on("grid");
    t.go();
    t.h.click_on("1/8 triplet");
    t.go();
    assert_eq!((t.page.desk.grid.step, t.page.desk.grid.on), (PPQ / 3, true));
    t.h.click_on("grid");
    t.go();
    t.h.click_on("Adaptive");
    t.go();
    assert!(t.page.view.adaptive);
}

// ---- a full-grown song ---------------------------------------------------------

/// 24 tracks and three buses over 72 bars, with drums, long recordings,
/// automation, markers and tempo changes.
fn dense() -> Project {
    let mut p = Project::new("Night bus", 124.0);
    let bar = p.bar();
    let synth = fixture::synth();
    let mut drums = (*synth).clone();
    drums.meta.category = "drums".into();
    let drums = Arc::new(drums);
    let mut seed = 7u64;
    let mut dice = move |n: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    let hue = |i: usize| innards_ui::theme::TRACK_HUES[i % 12];
    let parts = [(0, "Intro"), (8, "Verse"), (24, "Chorus"), (32, "Verse 2"), (48, "Bridge"), (56, "Chorus 2"), (68, "Outro")];
    p.markers = parts.iter().map(|(b, n)| Marker { tick: bar * b, name: n.to_string() }).collect();
    p.tempo.push(TempoPoint::new(bar * 48, 118.0));
    p.tempo.push(TempoPoint::new(bar * 56, 126.0));

    let names = [
        "Kick", "Snare", "Kit", "Percussion", "Sub", "Bass", "Bass growl", "Rhodes", "Piano", "Pad low", "Pad high", "Strings", "Arp", "Arp 2",
        "Pluck", "Lead", "Counter", "Bells", "Vocal", "Vocal double", "Choir", "Guitar", "Field recording", "Risers",
    ];
    let scale = [0, 2, 3, 5, 7, 8, 10];
    let voice = |i: usize, s: &str| Arc::new(voice(i as u32, s));
    for (i, name) in names.iter().enumerate() {
        let audio = i >= 18;
        let id = p.add_track(name, if audio { TrackKind::Audio } else { TrackKind::Instrument }, hue(i));
        if audio {
            let sample = format!("takes/{name}");
            p.samples.insert(&sample, voice(i, name));
            let mut at = bar * (8 + dice(4) as Tick * 2);
            while at < bar * 68 {
                let len = bar * [2, 4, 4, 8][dice(4) as usize];
                let clip = p.fresh_id();
                let content = Content::Audio(AudioClip {
                    sample: sample.clone(),
                    start: dice(20) as f64,
                    fade_in: [0.003, 0.4, 1.5][dice(3) as usize],
                    fade_out: [0.01, 0.8][dice(2) as usize],
                    gain_db: -(dice(6) as f32),
                    ..Default::default()
                });
                let c = Clip { id: clip, start: at, len, name: format!("{name} {}", 1 + dice(5)), content, muted: dice(9) == 0, ..Default::default() };
                p.track_mut(id).unwrap().clips.push(Arc::new(c));
                at += len + bar * [0, 0, 2, 4][dice(4) as usize];
            }
            continue;
        }
        p.set_instrument(id, if i < 4 { &drums } else { &synth });
        let base = [36, 38, 36, 42, 28, 33, 33, 52, 57, 45, 64, 55, 60, 67, 62, 69, 64, 76][i];
        let mut at = bar * [0, 8, 0, 4, 8, 8, 24, 0, 16, 0, 24, 24, 8, 32, 16, 24, 32, 48][i];
        while at < bar * 70 {
            let len = [4, 8, 8][dice(3) as usize];
            let own = [1, 2, 4][dice(3) as usize];
            let mut notes = Vec::new();
            for step in 0..own * 16 {
                let s = step as f64 * 0.25;
                let vel = 0.45 + dice(50) as f32 * 0.01;
                match i {
                    0 if step % 4 == 0 => notes.push(Note::new(s, 0.2, 36, 0.95)),
                    1 if step % 8 == 4 => notes.push(Note::new(s, 0.2, 38, 0.9)),
                    2 => {
                        if step % 2 == 0 {
                            notes.push(Note::new(s, 0.1, 42, vel));
                        }
                        if step % 8 == 4 || dice(9) == 0 {
                            notes.push(Note::new(s, 0.1, 39, vel));
                        }
                        if dice(11) == 0 {
                            notes.push(Note::new(s, 0.4, 46, vel));
                        }
                    }
                    3 if dice(3) == 0 => notes.push(Note::new(s, 0.1, 60 + dice(5) as u8, vel)),
                    4..=6 if step % 2 == 0 && dice(4) > 0 => {
                        notes.push(Note::new(s, 0.45, base + scale[(step / 16 * 3 % 5) as usize] + if dice(5) == 0 { 12 } else { 0 }, vel));
                    }
                    7..=11 if step % 16 == 0 => {
                        let root = (step / 16 * 3) % 7;
                        for k in [0, 2, 4, 6] {
                            let d = root + k;
                            notes.push(Note::new(s, if i < 9 { 1.5 } else { 3.9 }, base + scale[(d % 7) as usize] + 12 * (d / 7) as u8, 0.6));
                        }
                    }
                    12..=14 => notes.push(Note::new(s, 0.2, base + scale[(step * 2 % 7) as usize] + 12 * (step / 3 % 2) as u8, vel)),
                    15.. if step % 3 == 0 && dice(3) > 0 => {
                        notes.push(Note::new(s, 0.25 * (1 + dice(4)) as f64, base + scale[dice(7) as usize], vel));
                    }
                    _ => {}
                }
            }
            let c = p.add_notes(id, at, bar * len, &format!("{name} {}", (b'a' + dice(4) as u8) as char), notes);
            let c = p.clip_mut(c).unwrap();
            c.loop_len = (own < len).then_some(bar * own);
            c.muted = dice(14) == 0;
            at += bar * (len + [0, 0, 0, 8][dice(4) as usize]);
        }
    }
    for (i, name) in ["Drums", "Room", "Echo"].iter().enumerate() {
        let b = p.add_track(name, TrackKind::Bus, hue(i * 4 + 1));
        if i == 0 {
            for t in 0..4 {
                let id = p.tracks[t].id;
                p.track_mut(id).unwrap().output = Some(b);
            }
        }
    }
    for (t, db) in [(4, -3.0), (7, -6.5), (12, -9.0), (18, -2.0)] {
        let id = p.tracks[t].id;
        p.track_mut(id).unwrap().strip.gain_db = db;
        p.track_mut(id).unwrap().strip.pan = if t % 2 == 0 { -0.3 } else { 0.4 };
    }
    let bass = p.tracks[5].id;
    let d = p.tracks[5].instrument.as_ref().unwrap().id;
    let t = p.track_mut(bass).unwrap();
    t.show_automation = true;
    let l = t.lane_mut(Target::Param { device: d, name: "cutoff".into() });
    for (b, v, bend) in [(8.0, 300.0, 0.4), (24.0, 6000.0, 0.0), (32.0, 5000.0, -0.6), (36.0, 700.0, 0.0), (48.0, 500.0, 0.7), (56.0, 9000.0, 0.0)] {
        l.points.push(Point { bend, ..Point::new(b * 4.0, v) });
    }
    p.loop_range = (bar * 24, bar * 32);
    p
}

/// Something like a voice: phrases of humming with pauses.
fn voice(seed: u32, name: &str) -> Sample {
    let rate = 8000.0;
    let mut noise = seed.wrapping_mul(2_654_435_761) | 1;
    let mut level = 0.0f32;
    let mut goal = 0.0;
    let x = (0..(rate as usize * 50)).map(|i| {
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let r = noise as f32 / u32::MAX as f32;
        if i % 1700 == 0 {
            goal = if r < 0.3 { 0.0 } else { r * 0.85 };
        }
        level += (goal - level) * 0.0025;
        let t = i as f32 / rate;
        level * ((t * 210.0 * std::f32::consts::TAU).sin() * 0.6 + (r - 0.5) * 0.7) * (0.8 + 0.2 * (t * 5.0).sin())
    });
    Sample::mono(name, rate, x.collect())
}

/// Pictures for looking at: `INNARDS_SHOTS=folder cargo test -p innards
/// pictures -- --ignored`.
#[test]
#[ignore]
fn pictures() {
    let Ok(dir) = std::env::var("INNARDS_SHOTS") else { return };
    let dir = std::path::PathBuf::from(dir);
    let look = |name: &str, p: Project, (w, h): (u32, u32), f: &mut dyn FnMut(&mut Test)| {
        let mut t = Test::new(p);
        t.h = Headless::new(w, h, 2.0).expect("headless");
        t.page.view = Arrange::default();
        t.go();
        f(&mut t);
        t.h.frame(&mut t.page);
        t.h.screenshot(&dir.join(format!("{name}.png"))).expect("picture");
    };
    let play = |t: &mut Test, bar: f64, seconds: f32| {
        t.page.desk.locate((bar * t.p().bar() as f64) as Tick);
        t.page.desk.toggle_play();
        for _ in 0..(seconds * 60.0) as usize {
            t.page.desk.run(1.0 / 60.0);
            t.h.frame(&mut t.page);
        }
    };
    look("dense", dense(), (1440, 900), &mut |t| play(t, 25.0, 2.5));
    look("dense-large", dense(), (1920, 1080), &mut |t| play(t, 57.0, 2.5));
    look("dense-small", dense(), (1100, 700), &mut |t| t.key("z"));
    look("close", dense(), (1440, 900), &mut |t| {
        t.page.view.axis.scale = 46.0;
        t.page.view.zoom = 1.3;
        play(t, 24.5, 2.5);
    });
    look("audio", dense(), (1440, 900), &mut |t| {
        t.page.view.axis.scale = 30.0;
        t.page.view.zoom = 1.2;
        t.page.view.scroll = 9000.0;
        play(t, 34.0, 2.0);
    });
    look("move", fixture::song(), (1100, 700), &mut |t| {
        let from = t.clip_rect(t.clip(2, 0).id).center();
        t.h.drag_hold(from, from + vec2(-t.bars(2.0), -t.page.view.layout.rows[0].main.h));
    });
    look("band", dense(), (1440, 900), &mut |t| {
        let (a, b) = (t.at(4, 3.0), t.at(8, 20.0));
        t.h.drag_hold(a, b);
    });
    look("draw", fixture::song(), (1100, 700), &mut |t| {
        let at = t.at(2, 1.2);
        let to = at + vec2(t.bars(1.6), 0.0);
        t.h.click(at).press(MouseButton::Primary).move_to(to);
    });
    look("scissors", fixture::song(), (1100, 700), &mut |t| {
        let at = t.at(0, 2.02);
        t.h.move_to(at).mods(CMD).wait(300);
    });
    look("empty", Project::new("Untitled", 120.0), (1100, 700), &mut |_| {});
    look("reorder", fixture::song(), (1100, 700), &mut |t| {
        let (a, b) = (t.rect("head Bass"), t.rect("head Lead"));
        t.h.drag_hold(vec2(a.x + 60.0, a.y + 16.0), vec2(a.x + 60.0, b.bottom() - 10.0)).wait(80);
    });
    look("points", fixture::song(), (1100, 700), &mut |t| {
        let a = t.p().tracks[2].id;
        t.page.desk.edit("x", |p| {
            let t = p.track_mut(a).unwrap();
            t.show_automation = true;
            t.lane_mut(Target::Gain).points = vec![Point::new(4.0, -30.0), Point::new(16.0, 0.0)];
        });
        t.go();
        let r = t.page.view.layout.row(a).unwrap().lanes[0];
        let from = vec2(t.at(0, 4.0).x, super::lanes::y_of(super::lanes::area(r), innards_song::score::gain_spec().to_unit(0.0)));
        t.h.drag_hold(from, from + vec2(t.bars(1.0), 14.0));
    });
    look("sample", fixture::song(), (1100, 700), &mut |t| {
        t.page.desk.p.samples.insert("kit/loop", Arc::new(voice(3, "loop").clone()));
        t.page.sample = Some("kit/loop".into());
        let to = vec2(t.at(3, 1.0).x, t.page.view.layout.add.center().y);
        t.h.drag_hold(vec2(20.0, 10.0), to);
    });
    look("colour", fixture::song(), (1100, 700), &mut |t| {
        let head = t.rect("head Chords");
        t.h.right_click(vec2(head.x + 70.0, head.y + 14.0));
        t.go();
        t.h.click_on("Colour…");
        t.go();
    });
    look("menu", dense(), (1440, 900), &mut |t| {
        let at = t.at(7, 10.3);
        t.h.right_click(at).wait(400);
    });
    look("automation", fixture::song(), (1100, 700), &mut |t| {
        let (a, b) = (t.p().tracks[0].id, t.p().tracks[2].id);
        let d = t.p().tracks[0].instrument.as_ref().unwrap().id;
        t.page.desk.edit("x", |p| {
            let t = p.track_mut(a).unwrap();
            t.show_automation = true;
            t.lane_mut(Target::Param { device: d, name: "cutoff".into() }).points =
                vec![Point::new(0.0, 200.0), Point { bend: 0.5, ..Point::new(8.0, 900.0) }, Point::new(16.0, 9000.0), Point { hold: true, ..Point::new(24.0, 2000.0) }, Point::new(28.0, 400.0)];
            t.lane_mut(Target::Pan).points = vec![Point::new(4.0, -0.7), Point::new(12.0, 0.6), Point::new(20.0, 0.0)];
            p.track_mut(b).unwrap().show_automation = true;
        });
        t.go();
        let r = t.page.view.layout.row(a).unwrap().lanes[0];
        let x = t.at(0, 4.0).x;
        t.h.drag_hold(vec2(t.at(0, 1.5).x, r.y + 3.0), vec2(t.at(0, 5.0).x, r.bottom() - 3.0)).release(MouseButton::Primary).wait(600);
        t.go();
        play(t, 2.0, 1.0);
        t.h.move_to(vec2(x, r.center().y));
    });
    look("blocks", ridden(2.0, 4.0).0, (1100, 700), &mut |t| {
        let id = t.p().tracks[2].id;
        let r = t.page.view.layout.row(id).unwrap().lanes[0];
        let (a, b) = (vec2(t.at(2, 2.5).x, r.y + 7.0), vec2(t.at(2, 5.5).x, r.y + 7.0));
        t.h.mods(ALT).drag_hold(a, b);
    });
    look("along", ridden(5.0, 7.0).0, (1100, 700), &mut |t| {
        let (a, b) = (t.at(2, 5.0) + vec2(0.0, 12.0), t.at(2, 3.0) + vec2(0.0, 12.0));
        t.h.drag_hold(a, b);
    });
}

/// CPU time of a frame of the arrangement alone, playing the big song.
#[test]
#[ignore]
fn how_long_a_frame_takes() {
    for (what, scale) in [("whole song", 0.0), ("close", 40.0)] {
        let mut t = Test::new(dense());
        t.h = Headless::new(1920, 1080, 2.0).expect("headless");
        t.go();
        if scale > 0.0 {
            t.page.view.axis.scale = scale;
        }
        t.page.desk.locate(PPQ * 4 * 25);
        t.page.desk.toggle_play();
        let mut times = Vec::new();
        for i in 0..240 {
            t.page.desk.run(1.0 / 60.0);
            let since = std::time::Instant::now();
            t.h.frame(&mut t.page);
            if i > 60 {
                times.push(since.elapsed().as_secs_f64() * 1000.0);
            }
        }
        times.sort_by(f64::total_cmp);
        println!("{what}: median {:.2} ms, best {:.2}, 95% {:.2}", times[times.len() / 2], times[0], times[times.len() * 95 / 100]);
    }
}

// ---- recordings ----------------------------------------------------------------

impl Test {
    fn audio(&self, track: usize) -> AudioClip {
        match self.clip(track, 0).content {
            Content::Audio(a) => a,
            Content::Notes(_) => panic!("not a recording"),
        }
    }
    /// The handles of the first clip of a track.
    fn handles(&self, track: usize) -> super::sound::Handles {
        let c = self.clip(track, 0);
        let v = &self.page.view;
        super::clips::handles(&c, &self.p().tempo_map(), &v.time, self.clip_rect(c.id)).expect("handles")
    }
}

#[test]
fn fades_and_level_have_handles_on_the_clip() {
    let mut t = Test::new(fixture::song());
    let before = t.p().clone();
    let was = t.audio(3);
    let h = t.handles(3);
    t.drag(h.fade_in, h.fade_in + vec2(60.0, 4.0));
    assert!(t.audio(3).fade_in > 0.05, "{}", t.audio(3).fade_in);
    assert_eq!(t.page.desk.can_undo(), Some("Fade in"));
    assert_eq!(t.audio(3).fade_out, was.fade_out);
    // The handle is where it was let go, and goes no further than the other.
    let there = t.handles(3).fade_in;
    assert!((there.x - h.fade_in.x - 60.0).abs() < 16.0);
    t.drag(there, there + vec2(4000.0, 0.0));
    let c = t.clip(3, 0);
    let map = t.p().tempo_map();
    let long = (map.seconds(c.end() as f64) - map.seconds(c.start as f64)) as f32;
    assert!(t.audio(3).fade_in + t.audio(3).fade_out <= long + 1e-3);
    // Where nothing was moved the clips stay where they are.
    assert_eq!(t.clip(3, 0).start, before.tracks[3].clips[0].start);
    t.page.desk.undo();
    t.undoes_to(&before);
    assert_eq!(t.audio(3), was);
    t.go();

    let level = t.handles(3).level.expect("level");
    t.drag(level, level + vec2(0.0, 30.0));
    assert_eq!(t.audio(3).gain_db, -6.0);
    assert_eq!(t.page.desk.can_undo(), Some("Change clip level"));
    let at = t.handles(3).level.expect("level");
    t.h.double_click(at);
    t.go();
    assert_eq!(t.audio(3).gain_db, 0.0);

    // Esc forgets it.
    t.h.wait(600);
    let h = t.handles(3);
    t.h.drag_hold(h.fade_out, h.fade_out + vec2(-50.0, 0.0)).key("escape").release(MouseButton::Primary);
    t.go();
    assert_eq!(t.audio(3).fade_out, was.fade_out);
}

#[test]
fn recordings_stretch_by_their_corner() {
    let mut t = Test::new(fixture::song());
    let before = t.p().clone();
    let c = t.clip(3, 0);
    let (r, bar, was) = (t.clip_rect(c.id), t.p().bar(), t.audio(3));
    let frames = t.p().samples.get(&was.sample).expect("sample").len() as f64;
    let corner = vec2(r.right() - 2.0, r.bottom() - 4.0);
    t.drag(corner, corner + vec2(-t.bars(2.0), 0.0));
    let new = t.clip(3, 0);
    assert_eq!(new.len, c.len - 2 * bar);
    assert_eq!(t.page.desk.can_undo(), Some("Stretch clip"));
    let a = t.audio(3);
    let k = new.len as f64 / c.len as f64;
    let len = |t: &Test, a: &AudioClip| t.p().samples.get(&a.sample).expect("stretched").len() as f64;
    assert!((len(&t, &a) - frames * k).abs() < 2.0, "same pitch, other length");
    assert_eq!((a.rate, a.sample != was.sample), (was.rate, true));
    // Back to where it was: made from the first one again, not from this one.
    let r = t.clip_rect(c.id);
    let corner = vec2(r.right() - 2.0, r.bottom() - 4.0);
    t.drag(corner, corner + vec2(t.bars(2.0), 0.0));
    let (first, back) = (t.p().samples.get(&was.sample).cloned(), t.p().samples.get(&t.audio(3).sample).cloned());
    assert_eq!(t.clip(3, 0).len, c.len);
    let (first, back) = (first.expect("first"), back.expect("back"));
    let far = first.left().iter().zip(back.left()).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(far < 1e-3, "{far}");
    t.page.desk.undo();
    t.undoes_to(&before);
    assert_eq!(t.audio(3), was);
}

#[test]
fn stretching_a_word_leaves_the_rest_of_the_recording_alone() {
    let mut p = fixture::song();
    let (bar, hats) = (p.bar(), p.tracks[3].id);
    // Louder and louder, over forty seconds.
    let long = Arc::new(Sample::mono("take 1", 8000.0, (0..320_000).map(|i| i as f32 / 320_000.0).collect()));
    p.track_mut(hats).unwrap().clips.clear();
    let id = super::ops::add_sample(&mut p, Some(hats), 0, "take 1", &long, 0.2).1;
    super::ops::carve(&mut p, hats, 0, 4 * bar, &Default::default());
    let len = p.clip(id).unwrap().1.len;
    super::ops::resize(&mut p, &[id].into(), false, bar - len);
    for back in [false, true] {
        let mut t = Test::new(p.clone());
        if back {
            t.page.desk.edit("Reverse", |p| crate::views::sample::subject::reverse(p, id));
            t.go();
        }
        // What is heard at the beginning of the clip, and after some of it.
        let level = |t: &Test, part: f64| {
            let (a, c) = (t.audio(3), t.clip(3, 0));
            let s = t.p().samples.get(&a.sample).expect("sample");
            let map = t.p().tempo_map();
            let long = map.seconds(c.end() as f64) - map.seconds(c.start as f64);
            let at = ((a.start + long * part) * 8000.0) as usize;
            s.left()[if a.reverse { s.len() - 1 - at } else { at }]
        };
        let was = [0.02, 0.5, 0.9].map(|x| level(&t, x));
        for _ in 0..2 {
            let r = t.clip_rect(id);
            let corner = vec2(r.right() - 2.0, r.bottom() - 4.0);
            t.drag(corner, corner + vec2(t.bars(1.0), 0.0));
            assert_eq!(t.page.desk.can_undo(), Some("Stretch clip"));
        }
        assert_eq!(t.clip(3, 0).len, 3 * bar);
        let s = t.p().samples.get(&t.audio(3).sample).expect("sample").len() as f64 / 8000.0;
        assert!(s < 3.0 * (2.2 + 6.0), "{s} seconds were kept");
        for (x, was) in [0.02, 0.5, 0.9].into_iter().zip(was) {
            assert!((level(&t, x) - was).abs() < 0.01, "{back} {x}: {} and not {was}", level(&t, x));
        }
    }
}

// ---- fingers ----------------------------------------------------------------------

/// How a finger goes from one place to another.
impl Test {
    fn swipe(&mut self, a: Vec2, b: Vec2, rest: bool) {
        self.h.swipe(a, b, rest);
        self.go();
        self.h.wait(600);
        self.go();
    }
    fn tap(&mut self, a: Vec2) {
        self.h.tap(a).wait(600);
        self.go();
    }
}

#[test]
fn a_finger_on_a_clip_scrolls_unless_it_rests_first() {
    let mut t = Test::new(fixture::song());
    let c = t.clip(2, 0);
    let before = shape(t.p());
    t.page.view.axis.scale *= 1.5;
    t.page.view.axis.start = (c.start - t.p().bar()) as f64 / PPQ as f64;
    t.go();
    let from = t.clip_rect(c.id).center();
    let start = t.page.view.axis.start;
    let by = t.bars(1.0);
    t.swipe(from, from - vec2(by, 0.0), false);
    assert_eq!(shape(t.p()), before);
    let bars = (t.page.view.axis.start - start) * PPQ as f64 / t.p().bar() as f64;
    assert!((bars - 1.0).abs() < 0.05, "scrolled by {bars}");
    assert!(t.page.desk.sel.clips.is_empty() || !t.page.desk.sel.clips.contains(&c.id));

    let from = t.clip_rect(c.id).center();
    t.swipe(from, from + vec2(by + 3.0, 0.0), true);
    assert_eq!(t.clip(2, 0).start, c.start + t.p().bar());
    assert!((t.page.view.axis.start * 1000.0).round() == ((start + bars * 4.0) * 1000.0).round(), "a held clip doesn't scroll");
}

#[test]
fn the_ends_of_a_chosen_clip_follow_a_finger_at_once() {
    let mut t = Test::new(fixture::song());
    let c = t.clip(2, 0);
    let bar = t.p().bar();
    let r = t.clip_rect(c.id);
    // Beside it, as fingers are. Not chosen yet: that scrolls.
    let end = vec2(r.right() + 6.0, r.bottom() - 10.0);
    let before = shape(t.p());
    t.swipe(end, end - vec2(t.bars(1.0), 0.0), false);
    assert_eq!(shape(t.p()), before);
    t.page.view.axis.start = 0.0;
    t.go();
    t.tap(t.clip_rect(c.id).center());
    assert!(t.page.desk.sel.clips.contains(&c.id));
    let r = t.clip_rect(c.id);
    let end = vec2(r.right() + 6.0, r.bottom() - 10.0);
    t.swipe(end, end - vec2(t.bars(1.0), 0.0), false);
    assert_eq!((t.clip(2, 0).start, t.clip(2, 0).len), (c.start, c.len - bar));
}

#[test]
fn two_fingers_zoom_time_or_height() {
    let mut t = Test::new(fixture::song());
    let before = shape(t.p());
    let (scale, zoom) = (t.page.view.axis.scale, t.page.view.zoom);
    let m = t.at(1, 4.0);
    t.h.two_fingers((m - vec2(60.0, 0.0), m - vec2(120.0, 0.0)), (m + vec2(60.0, 0.0), m + vec2(120.0, 0.0)));
    t.go();
    let k = t.page.view.axis.scale / scale;
    assert!((1.5..2.6).contains(&k) && t.page.view.zoom == zoom, "{k}");
    let (scale, m) = (t.page.view.axis.scale, t.at(2, 4.0));
    t.h.two_fingers((m - vec2(0.0, 60.0), m - vec2(0.0, 90.0)), (m + vec2(0.0, 60.0), m + vec2(0.0, 90.0)));
    t.go();
    let k = t.page.view.zoom / zoom;
    assert!((1.2..1.8).contains(&k) && t.page.view.axis.scale == scale, "{k}");
    assert_eq!(shape(t.p()), before);
}

#[test]
fn a_long_press_opens_the_menu_of_a_clip() {
    let mut t = Test::new(fixture::song());
    let c = t.clip(2, 0);
    t.h.long_press(t.clip_rect(c.id).center());
    t.go();
    let row = t.rect("Duplicate");
    assert!(row.h >= 40.0, "rows for fingers: {row:?}");
    let n = t.p().tracks[2].clips.len();
    t.tap(row.center());
    assert_eq!(t.p().tracks[2].clips.len(), n + 1);
}
