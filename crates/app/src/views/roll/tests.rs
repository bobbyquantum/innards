//! Scripted hands on the editor. With `INNARDS_SHOTS=dir` the tests also
//! save what they see on the way.

use innards_song::{Event, Note, Project, Tick};
use innards_ui::{Headless, Mods, MouseButton, Vec2, vec2};

use super::Roll;
use crate::desk::{Desk, Dock, Place};
use crate::fixture;
use crate::shell::Shell;

const CMD: Mods = Mods { cmd: true, ..Mods::NONE };
const SHIFT: Mods = Mods { shift: true, ..Mods::NONE };
const ALT: Mods = Mods { alt: true, ..Mods::NONE };
const STEP: Tick = 240;

struct Bed {
    shell: Shell,
    view: Headless,
    clip: u64,
}

fn bed(p: Project, clip: &str) -> Bed {
    sized(p, clip, (1440, 900), false)
}

fn sized(p: Project, clip: &str, size: (u32, u32), dock: bool) -> Bed {
    let mut desk = Desk::offline();
    desk.open(p, None);
    let (track, id) = desk
        .p
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(|c| (t.id, c)))
        .find(|(_, c)| c.name == clip)
        .map(|(t, c)| (t, c.id))
        .expect("clip");
    desk.select_track(track);
    if dock {
        desk.dock = Dock::Clip;
        desk.sel.clips = [id].into();
    } else {
        desk.dive(Place::Clip(id));
    }
    let mut b = Bed { shell: Shell::new(desk), view: Headless::new(size.0, size.1, 2.0).expect("headless"), clip: id };
    b.run(40);
    b
}

/// A clip with nothing in it.
fn blank() -> Project {
    let mut p = fixture::song();
    let t = p.tracks[2].id;
    p.add_notes(t, 0, 4 * 3840, "Blank", vec![]);
    p
}

impl Bed {
    fn run(&mut self, frames: usize) -> &mut Self {
        for _ in 0..frames {
            self.shell.desk.run(1.0 / 60.0);
            self.view.frame(&mut self.shell);
        }
        self
    }
    fn roll(&mut self) -> &mut Roll {
        &mut self.shell.views.roll
    }
    fn notes(&self) -> Vec<Note> {
        self.shell.desk.p.clip(self.clip).and_then(|c| c.1.notes()).map(|n| n.to_vec()).unwrap_or_default()
    }
    fn picked(&mut self) -> Vec<Note> {
        let notes = self.notes();
        self.roll().pick().iter().map(|i| notes[*i].clone()).collect()
    }
    fn has(&self, start: Tick, key: u8) -> Option<Note> {
        self.notes().into_iter().find(|n| n.start == start && n.key == key)
    }
    /// Middle of a row at a time.
    fn at(&mut self, t: Tick, key: u8) -> Vec2 {
        let g = self.roll().geo.clone().expect("drawn");
        let row = g.rows.row(key).expect("row");
        vec2(g.px(t), g.row_y(row) + g.row_h() * 0.5)
    }
    /// A little into a step.
    fn cell(&mut self, t: Tick, key: u8) -> Vec2 {
        self.at(t + 100, key)
    }
    fn click(&mut self, p: Vec2) -> &mut Self {
        self.view.click(p).wait(500);
        self.run(2)
    }
    fn drag(&mut self, a: Vec2, b: Vec2) -> &mut Self {
        self.view.drag(a, b);
        self.run(2)
    }
    fn hold(&mut self, a: Vec2, b: Vec2) -> &mut Self {
        self.view.drag_hold(a, b);
        self.run(2)
    }
    fn release(&mut self) -> &mut Self {
        self.view.release(MouseButton::Primary);
        self.run(2)
    }
    fn mods(&mut self, m: Mods) -> &mut Self {
        self.view.mods(m);
        self.run(1)
    }
    fn key(&mut self, k: &str) -> &mut Self {
        self.view.key(k);
        self.run(2)
    }
    fn click_on(&mut self, name: &str) -> &mut Self {
        assert!(self.view.find(name).is_some(), "no `{name}` on screen");
        self.view.click_on(name).wait(500);
        self.run(2)
    }
    fn undo(&mut self) -> &mut Self {
        self.key("cmd+z")
    }
    /// Forget the past, so that `can_undo` tells about what follows.
    fn undoable(&self) -> Option<String> {
        self.shell.desk.can_undo().map(str::to_string)
    }
    fn shoot(&mut self, name: &str) -> &mut Self {
        if let Ok(dir) = std::env::var("INNARDS_SHOTS") {
            self.run(20);
            self.view.screenshot(&std::path::Path::new(&dir).join(format!("{name}.png"))).expect("picture");
        }
        self
    }
}

#[test]
fn click_drag_and_undo() {
    let mut b = bed(fixture::song(), "Line");
    let before = b.notes();
    let p = b.cell(0, 33);
    b.click(p);
    assert_eq!(b.picked().len(), 1);
    assert_eq!(b.undoable(), None);
    let to = b.cell(STEP * 2, 40);
    b.hold(p, to);
    b.shoot("moving");
    assert_eq!(b.shell.desk.auditions(b.shell.desk.p.tracks[0].id).count(), 1);
    b.release();
    let n = b.has(STEP * 2, 40).expect("moved");
    assert_eq!(n.len, before[0].len);
    assert_eq!(b.picked(), vec![n]);
    b.run(30);
    assert_eq!(b.shell.desk.auditions(b.shell.desk.p.tracks[0].id).count(), 0);
    b.undo();
    assert_eq!(b.notes(), before);
    assert_eq!(b.picked(), vec![before[0].clone()]);
    assert_eq!(b.undoable(), None);
    // Out and back again is nothing to undo.
    b.view.drag_hold(p, to).move_to(p).release(MouseButton::Primary);
    b.run(2);
    assert_eq!(b.notes(), before);
    assert_eq!(b.undoable(), None);
}

#[test]
fn escape_takes_a_gesture_back() {
    let mut b = bed(fixture::song(), "Line");
    let before = b.notes();
    let (p, to) = (b.cell(0, 33), b.cell(960, 45));
    b.hold(p, to);
    assert_ne!(b.notes(), before);
    b.key("escape");
    assert_eq!(b.notes(), before);
    b.release();
    assert_eq!((b.notes(), b.undoable()), (before, None));
    assert!(matches!(b.shell.desk.place(), Place::Clip(_)), "stays in the clip");
    b.key("escape");
    assert!(b.picked().is_empty());
    b.key("escape");
    assert!(matches!(b.shell.desk.place(), Place::Song), "then goes up");
}

#[test]
fn both_ends_and_copies() {
    let mut b = bed(fixture::song(), "Line");
    // The first note: 0..384 on A1.
    let r = b.at(384, 33) - vec2(3.0, 0.0);
    let to = b.at(720, 33);
    b.drag(r, to);
    let n = b.has(0, 33).expect("there");
    assert_eq!(n.end(), 480, "ended by the next note on its key");
    b.undo();
    let r = b.at(480, 33) + vec2(2.0, 0.0);
    let to = b.at(720, 33);
    b.drag(r, to);
    let n = b.has(720, 33).expect("start moved");
    assert_eq!(n.end(), 864);
    b.undo();
    let count = b.notes().len();
    let (p, to) = (b.cell(0, 33), b.cell(240, 38));
    b.mods(ALT).drag(p, to).mods(Mods::NONE);
    assert_eq!(b.notes().len(), count + 1);
    assert!(b.has(0, 33).is_some() && b.has(240, 38).is_some());
    b.undo();
    assert_eq!(b.notes().len(), count);
    // Off the grid with ⌘ held on the way.
    let p = b.cell(0, 33);
    b.view.drag_hold(p, p + vec2(3.0, 0.0)).mods(CMD).move_to(p + vec2(10.0, 0.0)).release(MouseButton::Primary);
    b.view.mods(Mods::NONE);
    b.run(2);
    let n = b.notes().into_iter().find(|n| n.key == 33 && n.start > 0 && n.start < 240).expect("free");
    assert_ne!(n.start % STEP, 0);
}

#[test]
fn adding_and_drawing() {
    let mut b = bed(blank(), "Blank");
    b.shoot("empty");
    // The pencil is out as long as there is nothing to select.
    let (p, to) = (b.cell(STEP * 8, 65), b.cell(STEP * 9, 65));
    b.hold(p, to);
    b.release();
    assert_eq!(b.has(STEP * 8, 65).map(|n| n.len), Some(STEP * 2));
    b.undo();
    let p = b.cell(STEP * 3, 69);
    b.view.double_click(p);
    b.run(2);
    assert_eq!(b.notes().len(), 1);
    assert_eq!(b.has(STEP * 3, 69).map(|n| n.len), Some(480));
    assert_eq!(b.undoable().as_deref(), Some("Draw note"));
    b.view.wait(600);
    b.run(1);
    b.view.double_click(p);
    b.run(2);
    assert!(b.notes().is_empty(), "a double-click takes it away again");
    let (p, to) = (b.cell(0, 60), b.cell(STEP * 5, 60));
    b.hold(p, to).shoot("drawing");
    b.release();
    assert_eq!(b.has(0, 60).map(|n| n.len), Some(STEP * 6));
    let p = b.cell(3840, 64);
    b.click(p);
    assert_eq!(b.has(3840, 64).map(|n| n.len), Some(STEP * 6), "as long as the last");
    b.undo().undo();
    assert!(b.notes().is_empty());
}

#[test]
fn rubber_band_and_keys() {
    let mut b = bed(fixture::song(), "Line");
    let before = b.notes();
    let (p, to) = (b.at(100, 30), b.at(3500, 38));
    b.hold(p, to).shoot("band");
    b.release();
    assert_eq!(b.picked().len(), 5);
    b.shoot("picked");
    b.key("up");
    assert!(b.picked().iter().all(|n| n.key == 34 || n.key == 37));
    b.key("shift+up").key("right");
    assert_eq!(b.picked()[0].start, before[0].start + STEP);
    assert_eq!(b.picked()[0].key, 46);
    b.undo();
    assert_eq!(b.notes(), before, "nudges in a row are one step");
    b.key("alt+up");
    assert!((b.picked()[0].vel - 0.65).abs() < 1e-4);
    b.key("shift+right");
    assert_eq!(b.picked()[0].len, before[0].len + STEP);
    b.undo().undo();
    b.key("m");
    assert!(b.picked().iter().all(|n| n.muted));
    b.key("m").key("g");
    assert!(b.picked().iter().all(|n| n.slide));
    b.key("backspace");
    assert_eq!(b.notes().len(), before.len() - 5);
    b.undo().key("cmd+a");
    assert_eq!(b.picked().len(), before.len());
    b.key("escape").key("tab");
    assert_eq!(b.picked()[0].start, 0);
    b.key("tab").key("p");
    assert!(b.picked().iter().all(|n| n.key == 33));
}

#[test]
fn clipboard_split_join() {
    let mut b = bed(blank(), "Blank");
    let p = b.cell(0, 60);
    b.view.double_click(p);
    b.run(2);
    b.key("s");
    assert_eq!(b.notes().len(), 2, "in halves");
    b.key("j");
    assert_eq!(b.notes().len(), 1);
    b.key("cmd+d");
    assert!(b.has(480, 60).is_some());
    b.key("cmd+a").key("cmd+c").key("b");
    let p = b.cell(3840, 50);
    b.view.wait(600);
    b.click(p);
    b.key("cmd+v");
    assert!(b.has(3840, 60).is_some() && b.has(4320, 60).is_some());
    b.key("cmd+v");
    assert!(b.has(4800, 60).is_some(), "goes on where it ended");
    b.key("cmd+x");
    assert_eq!(b.notes().len(), 4);
}

#[test]
fn velocity_by_hand() {
    let mut b = bed(fixture::song(), "Line");
    let before = b.notes();
    let p = b.cell(0, 33);
    b.mods(CMD).hold(p, p + vec2(0.0, 28.0)).shoot("level");
    b.release().mods(Mods::NONE);
    assert!((b.notes()[0].vel - 0.4).abs() < 0.01, "{}", b.notes()[0].vel);
    b.undo();
    let lane = b.view.find("lane").expect("lane");
    b.key("escape");
    // Paint a rise over the first bar.
    let (x0, x1) = (b.at(0, 33).x, b.at(3600, 33).x);
    b.mods(SHIFT).hold(vec2(x0, lane.bottom() - 6.0), vec2(x1, lane.y + 12.0)).shoot("ramp");
    b.release().mods(Mods::NONE);
    let v: Vec<f32> = b.notes().iter().take(8).map(|n| n.vel).collect();
    assert!(v.windows(2).all(|w| w[0] < w[1]), "{v:?}");
    assert_eq!(b.notes()[8..], before[8..]);
    b.undo();
    assert_eq!(b.notes(), before);
    // Several heads move together.
    b.key("cmd+a");
    let head = vec2(x0 + 1.0, lane.bottom() - 2.0 - 0.6 * (lane.h - 11.0));
    b.drag(head, head - vec2(0.0, 9.3));
    assert!(b.notes().iter().zip(&before).all(|(a, b)| a.vel > b.vel));
    b.undo();
    assert_eq!(b.notes(), before);
}

#[test]
fn any_knob_moves_under_the_notes() {
    use innards_song::Target;
    let mut b = bed(fixture::song(), "Line");
    let id = b.clip;
    let track = b.shell.desk.p.clip(id).unwrap().0.id;
    let lanes = |b: &Bed| b.shell.desk.p.track(track).unwrap().automation.clone();
    assert!(lanes(&b).is_empty());
    // Found by its name.
    b.click_on("Automate a knob").shoot("picker");
    b.view.type_text("bend");
    b.run(2).key("enter");
    assert_eq!(b.view.find("Automate a knob").is_some() as usize + lanes(&b).len(), 1, "looking changes nothing");
    let r = b.view.find("lane").unwrap();
    let base = b.shell.desk.p.clip(id).unwrap().1.start;
    let (x0, x1) = (b.at(0, 33).x, b.at(3840, 33).x);
    // Draw by hand: one step back, in the time of the song.
    b.mods(ALT).hold(vec2(x0 + 1.0, r.center().y), vec2(x1, r.y + 10.0)).shoot("bend");
    assert!(lanes(&b).is_empty());
    b.release().mods(Mods::NONE);
    let l = lanes(&b)[0].clone();
    assert_eq!(l.target, Target::Bend);
    let last = l.points.iter().max_by(|a, b| a.value.total_cmp(&b.value)).unwrap().tick;
    assert!((last - base - 3840).abs() <= STEP, "{last} {base}");
    b.undo();
    assert!(lanes(&b).is_empty());
    // A point by click, moved, deleted.
    let on = vec2(x1, r.center().y);
    b.click(on);
    let q = lanes(&b)[0].points.iter().find(|q| q.tick == base + 3840).cloned().expect("point");
    b.drag(on, on - vec2(0.0, 20.0));
    let moved = lanes(&b)[0].points.iter().find(|q| q.tick == base + 3840).cloned().expect("point");
    assert!(moved.value > q.value + 0.5 && moved.value.fract() == 0.0, "{moved:?}");
    let n = lanes(&b)[0].points.len();
    b.shoot("point");
    b.key("backspace");
    assert_eq!(lanes(&b)[0].points.len(), n - 1);
    assert!(!b.notes().is_empty());
    // Esc drops a drag and changes nothing.
    let was = lanes(&b);
    b.mods(ALT).hold(vec2(x0, r.y + 12.0), vec2(x1, r.y + 12.0));
    b.key("escape").release().mods(Mods::NONE);
    assert_eq!(lanes(&b), was);
    // Back to loudness; the lane stays a click away.
    b.click_on("Velocity");
    let head = b.view.find("lane").unwrap();
    assert_eq!(head, r);
    b.click_on("Pitch bend").click_on("Remove this automation");
    assert!(lanes(&b).is_empty());
}

#[test]
fn drums() {
    let mut b = bed(fixture::groove(), "Beat");
    b.shoot("drums");
    let before = b.notes();
    // Paint three claps in one go.
    let (p, to) = (b.cell(STEP, 39), b.cell(STEP * 3, 39));
    b.hold(p, to).shoot("painting");
    b.release();
    assert_eq!(b.notes().len(), before.len() + 3);
    assert_eq!(b.undoable().as_deref(), Some("Paint steps"));
    b.undo();
    assert_eq!(b.notes(), before);
    // A click takes a hit away, another brings one back.
    let kick = b.cell(0, 36);
    b.click(kick);
    assert!(b.has(0, 36).is_none());
    b.click(kick);
    assert!(b.has(0, 36).is_some());
    // Up and down changes its loudness.
    b.drag(kick, kick + vec2(0.0, 42.0));
    assert!((b.has(0, 36).map_or(0.0, |n| n.vel) - 0.5).abs() < 0.02);
    // Sideways wipes.
    let (p, to) = (b.cell(0, 42), b.cell(STEP * 3, 42));
    b.drag(p, to);
    assert!((0..4).all(|i| b.has(i * STEP, 42).is_none()));
    assert!(b.has(STEP * 4, 42).is_some());
    // An accent with ⇧, a ghost with ⌥.
    let p = b.cell(STEP * 9, 38);
    let q = b.cell(STEP * 11, 38);
    b.mods(SHIFT).click(p).mods(ALT);
    b.click(q).mods(Mods::NONE);
    assert_eq!(b.has(STEP * 11, 38).map(|n| n.vel), Some(0.3));
    // Solo from the row's head.
    let head = b.view.find("Kick").expect("head");
    b.view.move_to(head.center());
    b.run(2);
    let at = vec2(head.right() - 12.0, head.center().y);
    b.click(at);
    assert!(b.notes().iter().all(|n| n.muted == (n.key != 36)));
    b.shoot("solo");
    b.click(at);
    assert!(b.notes().iter().all(|n| !n.muted));
}

#[test]
fn row_menu() {
    let mut b = bed(fixture::groove(), "Beat");
    let head = b.view.find("Clap").expect("head");
    b.view.right_click(head.center() - vec2(30.0, 0.0)).wait(200);
    b.run(3).shoot("row menu");
    b.click_on("Clear row");
    assert!(b.notes().iter().all(|n| n.key != 39));
}

#[test]
fn quantise_is_live_and_one_step() {
    let mut b = bed(fixture::song(), "Line");
    b.key("cmd+a").key("alt+right").key("alt+right");
    let late = b.notes();
    b.key("q");
    assert!(b.notes().iter().all(|n| n.start % STEP == 0));
    b.shoot("quantise");
    let s = b.view.find("Strength").expect("slider");
    b.drag(s.center(), s.center() - vec2(110.0, 0.0));
    assert!(b.notes().iter().any(|n| n.start % STEP != 0));
    b.click_on("Keep");
    b.undo();
    assert_eq!(b.notes(), late, "tool and knob are one step");
    b.key("q").key("escape");
    assert_eq!(b.notes(), late);
}

#[test]
fn every_tool_opens_and_reverts() {
    use super::tools::Tool::*;
    for (song, clip) in [(fixture::song(), "Pads"), (fixture::groove(), "Beat"), (blank(), "Blank")] {
        let mut b = bed(song, clip);
        let before = b.notes();
        for t in [Quantise, Humanise, Legato, Staccato, Ramp, Drummer, Transpose, Strum, Arpeggio, Chords, Rhythm, Melody] {
            let Bed { shell, .. } = &mut b;
            shell.views.roll.open_tool(&mut shell.desk, t);
            b.run(3).shoot(&format!("tool-{clip}-{t:?}"));
            b.key("escape");
            assert_eq!(b.notes(), before, "{t:?}");
            assert_eq!(b.undoable(), None, "{t:?}");
        }
    }
}

#[test]
fn chords() {
    let mut b = bed(blank(), "Blank");
    b.key("c");
    let p = b.cell(0, 57);
    b.view.move_to(p);
    b.run(3).shoot("stamp");
    b.click(p);
    assert_eq!(b.notes().iter().map(|n| n.key).collect::<Vec<_>>(), [57, 60, 64]);
    assert_eq!(b.notes()[0].len, 3840);
    b.click_on("next 0").click_on("next 0");
    b.shoot("progression");
    let bars = |b: &Bed| b.notes().iter().map(|n| n.start / 3840).collect::<std::collections::BTreeSet<_>>().len();
    assert_eq!(bars(&b), 3);
    b.undo();
    assert_eq!(bars(&b), 2);
    // Past the end the clip grows.
    for _ in 0..5 {
        b.click_on("next 0");
    }
    let len = b.shell.desk.p.clip(b.clip).map(|c| c.1.len);
    assert!(len > Some(4 * 3840), "{len:?}");
}

#[test]
fn ends_of_the_clip() {
    let mut b = bed(fixture::song(), "Line");
    let r = b.view.find("ruler").expect("ruler");
    let loop_end = vec2(b.at(4 * 3840, 40).x, r.y + 4.0);
    let to = vec2(b.at(2 * 3840, 40).x, r.y + 4.0);
    b.hold(loop_end, to).shoot("loop end");
    b.release();
    let clip = |b: &Bed| b.shell.desk.p.clip(b.clip).map(|c| c.1.clone()).expect("clip");
    assert_eq!(clip(&b).loop_len, Some(2 * 3840));
    b.undo();
    assert_eq!(clip(&b).loop_len, Some(4 * 3840));
    b.key("w").run(60);
    b.shoot("fit");
    let end = vec2(b.at(8 * 3840, 40).x, r.y + 16.0);
    let to = vec2(b.at(6 * 3840, 40).x, r.y + 16.0);
    b.hold(end, to).key("escape").release();
    assert_eq!(clip(&b).len, 8 * 3840);
    b.drag(end, to);
    assert_eq!(clip(&b).len, 6 * 3840);
    // A click between them moves the playhead.
    let at = vec2(b.at(3840, 40).x, r.y + 16.0);
    b.click(at);
    assert_eq!(b.shell.desk.cursor, 3840);
}

#[test]
fn words() {
    let mut b = bed(fixture::song(), "Tune");
    b.shoot("words");
    b.click_on("words").key("cmd+a");
    b.view.type_text("hello there my friend - again");
    b.run(2).shoot("typing words");
    let sung = |b: &Bed| b.notes().iter().map(|n| n.lyric.clone()).collect::<Vec<_>>();
    assert_eq!(sung(&b), ["hel-", "lo", "there", "my", "friend", "-", "a-", "gain"]);
    b.key("enter");
    b.undo();
    assert_eq!(sung(&b)[0], "o-", "the whole line is one step");
    assert!(b.picked().is_empty());
    b.click_on("words").key("cmd+a");
    b.view.type_text("no");
    b.run(2).key("escape");
    assert_eq!((sung(&b)[0].as_str(), sung(&b)[1].as_str()), ("o-", "pen"));
    assert!(matches!(b.shell.desk.place(), Place::Clip(_)));
    // On the notes, a space goes on to the next one.
    let p = b.cell(0, 69);
    b.view.double_click(p);
    b.run(2);
    b.view.type_text("sun-ny ");
    b.run(2).shoot("typing syllable");
    b.view.type_text("day");
    b.key("enter");
    assert_eq!(sung(&b)[..3], ["sun-", "ny", "day"]);
}

#[test]
fn words_are_sung_in_ways() {
    let mut b = bed(fixture::song(), "Tune");
    b.click_on("words").key("cmd+a");
    b.view.type_text("hello there my friend");
    b.run(2).key("enter");
    let sung = |b: &Bed| b.notes().iter().map(|n| n.lyric.clone()).collect::<Vec<_>>();
    // Nothing is picked, so there is nothing to choose for.
    b.click_on("Sing it").run(2);
    assert!(!b.view.ui().any_popup_open());
    let p = b.cell(0, 69);
    b.click(p).click_on("Sing it").run(2).shoot("ways to sing");
    b.click_on("Belt it   la!").run(2);
    assert_eq!(sung(&b)[..3], ["hel-", "lo!", "there"]);
    b.view.key("escape");
    b.key("cmd+a").click_on("Sing it").run(2);
    b.click_on("Whisper   (la)").run(2).shoot("whispered");
    assert_eq!(sung(&b)[..5], ["(hel-", "lo!", "there", "my", "friend)"]);
    b.undo();
    assert_eq!(sung(&b)[0], "hel-");
}

#[test]
fn words_on_a_phone() {
    let song = innards_content::songs::SONGS.iter().find(|s| s.id == "mouths").expect("a song");
    let mut b = sized((song.build)(), "I sold the old piano", (412, 868), false);
    b.shoot("words on a phone");
    b.click_on("words").key("cmd+a");
    b.view.type_text("I sold the old piano");
    b.run(2).shoot("typing on a phone");
}

#[test]
fn one_says_what_a_line_is_about() {
    let song = innards_content::songs::SONGS.iter().find(|s| s.id == "mouths").expect("a song");
    let mut b = sized((song.build)(), "I sold the old piano", (1440, 900), false);
    let about = |b: &mut Bed| {
        let (notes, p) = (b.notes(), &b.shell.desk.p);
        let i = innards_song::score::ideas(p, b.clip).iter().position(|i| i.is_some_and(|i| i.is_point())).expect("a plan");
        notes[i].lyric.clone()
    };
    assert_eq!(about(&mut b), "sold");
    let old = b.notes().into_iter().find(|n| n.lyric == "old").expect("old");
    let at = b.cell(old.start - 60, old.key);
    b.click(at).click_on("Sing it").run(2);
    b.click_on("The line is about this   >la").run(2).shoot("what the line is about");
    assert_eq!(about(&mut b), ">old");
    b.undo();
    assert_eq!(about(&mut b), "sold");
}

#[test]
fn notes_stay_in_view_when_a_tablet_is_turned() {
    let song = innards_content::songs::SONGS.iter().find(|s| s.id == "mouths").expect("a song");
    let mut b = sized((song.build)(), "I sold the old piano", (820, 1180), true);
    let seen = |b: &mut Bed| {
        let geo = b.roll().geo.clone().expect("drawn");
        b.notes().iter().filter(|n| geo.note(n, 0).is_some_and(|r| geo.grid.y <= r.center().y && r.center().y <= geo.grid.bottom())).count()
    };
    let all = b.notes().len();
    assert_eq!(seen(&mut b), all);
    b.view.resize(1180, 820);
    b.run(3).shoot("turned");
    let n = seen(&mut b);
    assert!(n * 3 > all * 2, "{n} of {all}");
}

#[test]
fn words_come_before_the_tune() {
    let mut p = fixture::song();
    let (track, _) = p.tracks.iter().find_map(|t| Some((t.id, t.clips.iter().find(|c| c.name == "Tune")?))).expect("a singer");
    p.add_notes(track, 40 * 3840, 3840, "Silent", vec![Note::new(0.0, 1.0, 64, 0.8).lyric("oh")]);
    let mut b = bed(p, "Silent");
    b.click_on("words").key("cmd+a");
    b.view.type_text("hello there my old friend");
    b.run(2).key("enter");
    let n = b.notes();
    assert_eq!(n.iter().map(|n| n.start / 960).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5]);
    assert_eq!((n[0].lyric.as_str(), n[5].lyric.as_str()), ("hel-", "friend"));
    assert!(n.iter().all(|n| n.key == 64));
    b.undo().undo();
    assert_eq!(b.notes().len(), 1);
}

#[test]
fn step_input() {
    let mut b = bed(blank(), "Blank");
    b.key("i").shoot("step input");
    let live = b.shell.desk.studio.live_sender();
    for chord in [[60, 64], [62, 65]] {
        assert!(chord.iter().all(|k| live.send(Event::on(*k, 0.7))));
        b.run(2);
        assert!(chord.iter().all(|k| live.send(Event::off(*k))));
        b.run(2);
    }
    let at: Vec<_> = b.notes().iter().map(|n| (n.start, n.key)).collect();
    assert_eq!(at, [(0, 60), (0, 64), (STEP, 62), (STEP, 65)]);
    b.key("backspace");
    assert_eq!(b.notes().len(), 2);
}

#[test]
fn typed_values() {
    let mut b = bed(fixture::song(), "Line");
    let p = b.cell(0, 33);
    b.click(p);
    for (field, text) in [("Pitch", "c3"), ("Start", "1.1.2"), ("Length", "1/8")] {
        b.click_on(field).key("cmd+a");
        b.view.type_text(text);
        b.key("enter");
    }
    assert_eq!(b.has(STEP, 48).map(|n| n.len), Some(480));
}

#[test]
fn nothing_breaks_when_the_clip_goes() {
    let mut b = bed(fixture::song(), "Line");
    let (p, to) = (b.cell(0, 33), b.cell(960, 45));
    b.hold(p, to);
    let id = b.clip;
    b.shell.desk.edit("Delete clip", |p| p.tracks.iter_mut().for_each(|t| std::sync::Arc::make_mut(t).clips.retain(|c| c.id != id)));
    b.run(3);
    b.release();
    b.undo();
    b.run(3);
    // And when others change the notes in the middle of it.
    let (p, to) = (b.cell(0, 33), b.cell(960, 45));
    b.hold(p, to);
    b.shell.desk.edit("Clear", |p| {
        if let Some(c) = p.clip_mut(id) {
            c.content = innards_song::Content::Notes(vec![].into());
        }
    });
    b.run(3);
    b.view.move_to(p);
    b.run(3);
    b.release();
}

#[test]
fn in_the_dock() {
    for (song, clip) in [(fixture::song(), "Line"), (fixture::groove(), "Beat"), (fixture::song(), "Tune"), (blank(), "Blank")] {
        let mut b = sized(song, clip, (1440, 900), true);
        b.shoot(&format!("dock-{clip}"));
        b.key("t").run(5);
        assert!(b.view.find("Double speed").is_none(), "keys belong to the last clicked view");
        b.click_on("tools").shoot(&format!("dock-{clip}-tools"));
        assert!(b.view.find("Double speed").is_some());
    }
    let mut b = sized(fixture::song(), "Line", (1100, 700), true);
    let p = b.cell(0, 33);
    b.click(p).key("up");
    assert!(b.has(0, 34).is_some());
    b.shoot("dock-small");
}

#[test]
fn all_sizes() {
    for (w, h) in [(1100, 700), (1920, 1080)] {
        for (song, clip) in [(fixture::song(), "Pads"), (fixture::groove(), "Beat"), (fixture::song(), "Tune")] {
            let mut b = sized(song, clip, (w, h), false);
            b.key("cmd+a").key("t");
            b.shoot(&format!("{clip}-{w}"));
        }
    }
}

#[test]
fn zoom_stays_at_the_pointer() {
    let mut b = bed(fixture::song(), "Line");
    let p = b.at(3840, 40);
    b.view.move_to(p).pinch(1.7);
    b.run(2);
    assert!((b.at(3840, 40).x - p.x).abs() < 0.5);
    b.mods(ALT);
    b.view.scroll(0.0, 60.0);
    b.run(1).mods(Mods::NONE);
    assert!((b.at(3840, 40) - p).len() < 12.0);
}

#[test]
fn keyboard_plays_and_lets_go() {
    let mut b = bed(fixture::song(), "Line");
    let keys = b.view.find("keys").expect("keys");
    let track = b.shell.desk.p.tracks[0].id;
    let (y0, y1) = (b.at(0, 40).y, b.at(0, 45).y);
    b.hold(vec2(keys.x + 30.0, y0), vec2(keys.x + 30.0, y1)).shoot("keys");
    assert_eq!(b.shell.desk.auditions(track).collect::<Vec<_>>(), [45]);
    b.release().run(20);
    assert_eq!(b.shell.desk.auditions(track).count(), 0);
}

#[test]
fn slides_and_light() {
    let mut p = fixture::song();
    let id = p.tracks[0].clips[0].id;
    if let Some(n) = p.clip_mut(id).and_then(|c| match &mut c.content {
        innards_song::Content::Notes(n) => Some(std::sync::Arc::make_mut(n)),
        _ => None,
    }) {
        [2, 4, 7, 17, 19, 22].iter().for_each(|i| n[*i].slide = true);
        n[9].muted = true;
        n.iter_mut().skip(12).for_each(|n| n.len = 470);
    }
    let mut b = bed(p, "Line");
    b.shell.desk.toggle_play();
    b.run(150).shoot("playing");
    let track = b.shell.desk.p.tracks[0].id;
    b.key("space").run(5);
    assert!(!b.shell.desk.playing());
    assert_eq!(b.shell.desk.auditions(track).count(), 0);
}

/// Time for one frame of the view alone, playing a big song:
/// `cargo test -p innards --lib cost -- --ignored --nocapture`
#[test]
#[ignore = "a measurement"]
fn cost() {
    let mut p = fixture::song();
    let (bar, lead) = (p.bar(), p.tracks[2].id);
    let many = |n: usize, seed: usize| -> Vec<Note> {
        (0..n).map(|i| Note::new(i as f64 * 0.125, 0.2, 36 + ((i * 7 + seed) % 48) as u8, 0.3 + (i % 7) as f32 * 0.1)).collect()
    };
    for t in 0..40 {
        let id = p.add_track("More", innards_song::TrackKind::Instrument, t as f32 * 0.07);
        p.add_notes(id, bar * 100, bar * 64, "Other", many(2000, t));
    }
    p.add_notes(lead, bar * 100, bar * 128, "Dense", many(4096, 0));
    for (name, fit, tools) in [("four bars", false, false), ("with tools", false, true), ("all 128 bars", true, false)] {
        let mut b = bed(p.clone(), "Dense");
        if tools {
            b.key("cmd+a").key("t");
        }
        if fit {
            b.key("w").run(90);
        }
        let at = b.at(bar, 60);
        b.view.move_to(at);
        b.shell.desk.locate(100 * bar);
        b.shell.desk.toggle_play();
        b.run(5).shoot(&format!("cost {name}"));
        let id = b.clip;
        let Shell { desk, views, .. } = &mut b.shell;
        let mut times = Vec::new();
        views.roll.want_fit = fit;
        for _ in 0..240 {
            desk.run(1.0 / 60.0);
            let mut app = innards_ui::View(|ui: &mut innards_ui::Ui| {
                let r = ui.window();
                let since = std::time::Instant::now();
                views.roll.show(ui, desk, r, id);
                times.push(since.elapsed().as_secs_f64() * 1000.0);
            });
            b.view.frame(&mut app);
        }
        println!("{name}: first {:.2} ms", times[0]);
        let mut times = times.split_off(120);
        times.sort_by(f64::total_cmp);
        println!("{name}: {:.2} ms, worst {:.2} ms", times[60], times[119]);
    }
}

#[test]
fn fingers_scroll_over_notes_and_move_them_after_a_rest() {
    let mut b = bed(fixture::song(), "Pads");
    let n = b.notes()[0].clone();
    let before = b.notes();
    let p = b.at(n.start + n.len / 2, n.key);
    let first = b.roll().geo.clone().expect("drawn").x.start;
    b.view.swipe(p, p - vec2(90.0, 0.0), false);
    b.run(40);
    assert_eq!(b.notes(), before);
    assert!(b.roll().geo.clone().expect("drawn").x.start > first, "it has scrolled");

    let p = b.at(n.start + n.len / 2, n.key);
    let up = b.at(n.start + n.len / 2, n.key + 2);
    b.view.swipe(p, up, true);
    b.run(40);
    assert!(b.has(n.start, n.key + 2).is_some() && b.has(n.start, n.key).is_none(), "{:?}", b.notes()[0]);

    // It is chosen now: its end follows at once.
    let end = b.at(n.start + n.len, n.key + 2) + vec2(4.0, 0.0);
    let g = b.roll().geo.clone().expect("drawn");
    let by = g.px(4 * STEP) - g.px(0);
    b.view.swipe(end, end + vec2(by, 0.0), false);
    b.run(40);
    let now = b.has(n.start, n.key + 2).expect("still there");
    assert!((now.len - n.len - 4 * STEP).abs() <= STEP, "{} from {}", now.len, n.len);
}

#[test]
fn commands_leave_the_clip_and_what_it_hides_alone() {
    use super::tools::Once::*;
    // Four of eight bars are shown, and another clip follows at once.
    let mut p = fixture::song();
    let bass = p.tracks.iter().position(|t| t.clips.iter().any(|c| c.name == "Line")).expect("a bass");
    let id = p.tracks[bass].clips[0].id;
    let track = p.tracks[bass].id;
    let c = p.clip_mut(id).expect("a clip");
    (c.loop_len, c.len) = (None, 2 * 3840 - 960);
    let from = 2 * 3840 - 960;
    p.add_notes(track, from, 4 * 3840, "Next", vec![Note::new(0.0, 1.0, 40, 0.8)]);
    let mut b = bed(p, "Line");
    let clips = |b: &Bed| b.shell.desk.p.tracks[bass].clips.iter().map(|c| (c.start, c.len, c.offset, c.loop_len)).collect::<Vec<_>>();
    let (was, before) = (clips(&b), b.notes());
    let hidden = |n: &[Note]| n.iter().filter(|n| n.start >= from).cloned().collect::<Vec<_>>();
    assert!(!hidden(&before).is_empty());
    for what in [Reverse, Snap, Invert, Faster] {
        let Bed { shell, .. } = &mut b;
        shell.views.roll.once(&mut shell.desk, what);
        b.run(2);
        assert_eq!(clips(&b), was);
        let n = b.notes();
        assert!(hidden(&before).iter().all(|h| n.contains(h)));
        if b.undoable().is_some() {
            b.undo();
        }
        assert_eq!(b.notes(), before);
    }
    // Twice as long needs the room, by whole bars.
    let Bed { shell, .. } = &mut b;
    shell.views.roll.once(&mut shell.desk, Slower);
    b.run(2);
    assert_eq!(clips(&b)[0].1 % 3840, 0);
    assert!(clips(&b)[0].1 > was[0].1);
    b.undo();
    assert_eq!((clips(&b), b.notes()), (was, before));
}

#[test]
fn short_loops_stay_short_when_turned_around() {
    let mut p = fixture::song();
    let id = p.tracks.iter().flat_map(|t| &t.clips).find(|c| c.name == "Line").expect("a clip").id;
    let c = p.clip_mut(id).expect("a clip");
    c.loop_len = Some(1920);
    let mut b = bed(p, "Line");
    let Bed { shell, .. } = &mut b;
    shell.views.roll.once(&mut shell.desk, super::tools::Once::Reverse);
    assert_eq!(b.shell.desk.p.clip(id).map(|c| c.1.loop_len), Some(Some(1920)));
}

#[test]
fn an_open_tool_goes_on_from_what_was_done_meanwhile() {
    let mut b = bed(fixture::song(), "Line");
    b.key("cmd+a").key("alt+right").key("q");
    let (p, to) = (b.cell(0, 33), b.cell(STEP * 2, 45));
    b.drag(p, to);
    let moved = b.notes();
    assert!(b.has(STEP * 2, 45).is_some());
    let s = b.view.find("Strength").expect("slider");
    b.drag(s.center(), s.center() - vec2(60.0, 0.0));
    assert!(b.notes().iter().any(|n| n.key == 45), "the note that was moved stays");
    assert_eq!(b.notes().len(), moved.len());
}

#[test]
fn a_clip_shorter_than_a_step_can_be_pulled_at_its_start() {
    let mut p = fixture::song();
    let track = p.tracks[2].id;
    p.add_notes(track, 40 * 3840, 100, "Tiny", vec![Note::new(0.0, 0.1, 60, 0.8)]);
    let mut b = bed(p, "Tiny");
    let r = b.view.find("ruler").expect("ruler");
    let (a, to) = (vec2(b.at(0, 60).x + 1.0, r.y + 16.0), vec2(b.at(80, 60).x, r.y + 16.0));
    b.drag(a, to);
    assert!(b.shell.desk.p.clip(b.clip).is_some_and(|c| c.1.len > 0 && c.1.start + c.1.len == 40 * 3840 + 100));
}

#[test]
fn values_are_taken_when_a_field_is_left() {
    let mut b = bed(fixture::song(), "Line");
    let p = b.cell(0, 33);
    b.click(p).click_on("Length").key("cmd+a");
    b.view.type_text("1/8");
    b.key("tab");
    assert_eq!(b.has(0, 33).map(|n| n.len), Some(480));
    b.click_on("Pitch").key("cmd+a");
    b.view.type_text("c3");
    let away = b.cell(STEP * 3, 60);
    b.view.click(away);
    b.run(3);
    assert!(b.has(0, 48).is_some());
    // Thinking better of it changes nothing.
    let p = b.cell(0, 48);
    b.click(p).click_on("Pitch").key("cmd+a");
    b.view.type_text("d3");
    b.key("escape");
    assert!(b.has(0, 48).is_some());
}

#[test]
fn velocities_keep_their_distances_on_the_way_back() {
    let mut p = fixture::song();
    let track = p.tracks[2].id;
    let notes = [0.3, 0.9, 0.7].into_iter().enumerate().map(|(i, v)| Note::new(i as f64, 1.0, 64, v)).collect();
    p.add_notes(track, 40 * 3840, 3840, "Loud and soft", notes);
    let mut b = bed(p, "Loud and soft");
    let before = b.notes();
    b.key("cmd+a");
    // The strip below has the same name.
    let l = b.view.find("Length").expect("field");
    let v = vec2(l.right() + 28.0, l.center().y);
    b.view.drag_hold(v, v - vec2(0.0, 150.0));
    b.run(2);
    assert!(b.notes()[1..].iter().all(|n| n.vel > 0.99));
    b.view.move_to(v);
    b.run(2);
    b.release();
    for (n, was) in b.notes().iter().zip(&before) {
        assert!((n.vel - was.vel).abs() < 0.02, "{} {}", n.vel, was.vel);
    }
}

#[test]
fn rows_that_were_muted_are_again_after_a_solo() {
    let mut b = bed(fixture::groove(), "Beat");
    let call = |b: &mut Bed, f: fn(&mut Roll, &mut Desk, &super::Scene, u8, bool), key: u8, on: bool| {
        let s = super::Scene::of(&b.shell.desk.p, b.clip).expect("a clip");
        let Bed { shell, .. } = b;
        f(&mut shell.views.roll, &mut shell.desk, &s, key, on);
        b.run(2);
    };
    call(&mut b, Roll::mute_row, 38, true);
    let before = b.notes();
    call(&mut b, Roll::solo_row, 36, true);
    call(&mut b, Roll::solo_row, 42, true);
    assert!(b.notes().iter().all(|n| n.muted == (n.key != 42)));
    call(&mut b, Roll::solo_row, 42, false);
    assert_eq!(b.notes(), before);
}

#[test]
fn words_in_the_strip_stay_on_their_notes() {
    let mut p = fixture::song();
    let track = p.tracks.iter().find(|t| t.clips.iter().any(|c| c.name == "Tune")).expect("a singer").id;
    let words = ["hold", "", "me", "river", "so"];
    let notes = words.iter().enumerate().map(|(i, w)| Note::new(i as f64, 1.0, 64, 0.8).lyric(w)).collect();
    p.add_notes(track, 40 * 3840, 2 * 3840, "Verse", notes);
    let mut b = bed(p, "Verse");
    let sung = |b: &Bed| b.notes().iter().map(|n| n.lyric.clone()).collect::<Vec<_>>();
    // Nothing typed, nothing done.
    b.click_on("words").key("enter");
    assert_eq!((sung(&b), b.undoable()), (words.map(String::from).to_vec(), None));
    b.click_on("words").key("end");
    b.view.type_text("n");
    b.run(2).shoot("one letter more");
    assert_eq!(sung(&b), ["hold", "", "me", "river", "son"]);
    b.view.type_text(" now");
    b.run(2).key("enter");
    assert_eq!(sung(&b), ["hold", "", "me", "river", "son", "now"]);
    b.undo().undo();
    assert_eq!((sung(&b), b.undoable()), (words.map(String::from).to_vec(), None));
    // A key that changes nothing leaves Esc nothing to take back.
    b.click_on("words").key("end");
    b.view.type_text(" ");
    b.run(2).key("escape");
    assert_eq!((sung(&b), b.undoable()), (words.map(String::from).to_vec(), None));
}

#[test]
fn words_that_cannot_be_read_are_marked_once_they_are_typed() {
    let mut p = fixture::song();
    let track = p.tracks.iter().find(|t| t.clips.iter().any(|c| c.name == "Tune")).expect("a singer").id;
    let notes = ["hold", "me", "-", "жду"].iter().enumerate().map(|(i, w)| Note::new(i as f64, 1.0, 64, 0.8).lyric(w)).collect();
    p.add_notes(track, 40 * 3840, 3840, "Verse", notes);
    let mut b = bed(p, "Verse");
    let said = |b: &mut Bed| {
        let notes = std::sync::Arc::new(b.notes());
        b.roll().words.phones(&notes).to_vec()
    };
    let s = said(&mut b);
    assert!(s[..3].iter().all(|s| s != "?") && s[3] == "?", "{s:?}");
    b.run(2).shoot("not to be read");
    b.click_on("words").key("end");
    b.view.type_text(" да");
    b.run(2).shoot("still typing");
    assert!(b.roll().words.is_new("да") && !b.roll().words.is_new("жду"));
    b.key("escape");
    assert!(!b.roll().words.is_new("жду"));
}

#[test]
fn correcting_a_syllable_stays_on_its_note() {
    let mut p = fixture::song();
    let track = p.tracks.iter().find(|t| t.clips.iter().any(|c| c.name == "Tune")).expect("a singer").id;
    let words = ["wait[W EH Y T]", "for", "tru-", "ly"];
    let notes = words.iter().enumerate().map(|(i, w)| Note::new(i as f64, 1.0, 64, 0.8).lyric(w)).collect();
    p.add_notes(track, 40 * 3840, 3840, "Verse", notes);
    let mut b = bed(p, "Verse");
    let sung = |b: &Bed| b.notes().iter().map(|n| n.lyric.clone()).collect::<Vec<_>>();
    let edit = |b: &mut Bed, beat: Tick, keys: &[&str], text: &str| {
        let p = b.cell(beat * 960, 64);
        b.view.double_click(p);
        b.run(2);
        for k in keys {
            b.key(k);
        }
        for c in text.chars() {
            b.view.type_text(&c.to_string());
            b.run(1);
        }
        b.key("enter");
    };
    edit(&mut b, 0, &["end"], "!");
    assert_eq!(sung(&b), ["wait[W EH Y T]!", "for", "tru-", "ly"]);
    edit(&mut b, 2, &["end", "left"], "th");
    assert_eq!(sung(&b), ["wait[W EH Y T]!", "for", "truth-", "ly"]);
    edit(&mut b, 1, &["cmd+a"], "[HH AH L OW]");
    assert_eq!(sung(&b)[1], "[HH AH L OW]");
    edit(&mut b, 0, &["cmd+a"], "go now");
    assert_eq!(sung(&b), ["go", "now", "truth-", "ly"]);
}
