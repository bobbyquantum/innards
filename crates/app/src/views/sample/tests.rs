//! Scripted hands on the sample editor.

use std::path::Path;
use std::sync::Arc;

use innards_content::factory;
use innards_dsp::Sample;
use innards_song::{AudioClip, Clip, Content};
use innards_ui::{Headless, Mods, Rect, Vec2, vec2};

use super::SampleView;
use crate::desk::Desk;
use crate::{Place, Shell, fixture};

struct Table {
    shell: Shell,
    h: Headless,
    clip: u64,
}

impl Table {
    fn new(place: impl FnOnce(u64) -> Place, (w, h): (u32, u32), scale: f32) -> Self {
        let mut desk = Desk::offline();
        desk.open(fixture::song(), None);
        let clip = desk.p.tracks[3].clips[0].id;
        desk.dive(place(clip));
        let mut t = Self { shell: Shell::new(desk), h: Headless::new(w, h, scale).expect("headless"), clip };
        t.run(40);
        t
    }
    fn pool() -> Self {
        Self::new(|_| Place::Sample("hats".into()), (1200, 760), 1.0)
    }
    fn clip() -> Self {
        Self::new(Place::Clip, (1200, 760), 1.0)
    }

    fn run(&mut self, frames: usize) -> &mut Self {
        for _ in 0..frames {
            self.shell.desk.run(1.0 / 60.0);
            self.h.frame(&mut self.shell);
        }
        self
    }
    fn view(&self) -> &SampleView {
        &self.shell.views.sample
    }
    fn desk(&self) -> &Desk {
        &self.shell.desk
    }
    fn area(&self, name: &str) -> Rect {
        self.h.find(name).unwrap_or_else(|| panic!("no {name}"))
    }
    /// The sample on screen.
    fn sample(&self) -> Arc<Sample> {
        let name = match self.desk().place() {
            Place::Sample(n) => n.clone(),
            _ => self.audio().sample,
        };
        self.desk().p.samples.get(&name).cloned().unwrap_or_else(|| panic!("no sample {name}"))
    }
    fn the_clip(&self) -> &Clip {
        self.desk().p.clip(self.clip).expect("clip").1
    }
    fn audio(&self) -> AudioClip {
        match &self.the_clip().content {
            Content::Audio(a) => a.clone(),
            Content::Notes(_) => panic!("audio"),
        }
    }
    /// The pixel of a frame, at a height of the waveform from 0 to 1.
    fn at(&self, frame: f64, v: f32) -> Vec2 {
        let g = self.view().geo.expect("shown");
        vec2(g.px(frame), g.wave.y + g.wave.h * v)
    }
    fn flag(&self, i: usize) -> Vec2 {
        let g = self.view().geo.expect("shown");
        vec2(g.px(self.sample().slices[i] as f64) + 3.0, g.slices().center().y)
    }
    fn bar(&self, frame: f64) -> Vec2 {
        let g = self.view().geo.expect("shown");
        vec2(g.px(frame), g.bar().center().y)
    }
    fn select(&mut self, a: f64, b: f64) -> &mut Self {
        let (from, to) = (self.at(a, 0.6), self.at(b, 0.6));
        self.h.drag(from, to);
        self.run(2)
    }
    fn key(&mut self, k: &str) -> &mut Self {
        self.h.key(k);
        // Edits run on a thread; offline the next frame waits for it.
        self.run(4)
    }
    fn press(&mut self, name: &str) -> &mut Self {
        // The controls may be wider than the window.
        let over = self.area(name).right() + 20.0 - self.h.ui().p.size().x;
        if over > 0.0 {
            let p = self.area("Fade in").center();
            self.h.move_to(p).scroll(-over, 0.0);
            self.run(30);
        }
        let p = self.area(name).center();
        self.h.click(p);
        self.run(4)
    }
    fn picture(&mut self, name: &str) {
        if let Ok(dir) = std::env::var("SHEETS") {
            self.h.screenshot(Path::new(&format!("{dir}/{name}.png"))).expect("written");
        }
    }
}

#[test]
fn trim_is_one_step_and_undo_leads_back() {
    let mut t = Table::pool();
    let n = t.sample().len();
    t.select(10_000.0, 40_000.0).picture("sample-selected");
    let (a, b) = t.view().pick.expect("selected");
    assert!(a.abs_diff(10_000) < 400 && b.abs_diff(40_000) < 400, "{a} {b}");
    t.key("t");
    assert_eq!(t.sample().len(), b - a);
    assert_eq!(t.desk().p.samples.get("hats").expect("the original stays").len(), n);
    assert_eq!(t.audio().sample, "hats edit 1");
    t.shell.desk.undo();
    t.run(3);
    assert_eq!((t.sample().len(), t.desk().place()), (n, &Place::Sample("hats".into())));
    assert_eq!(t.audio().sample, "hats");
    t.shell.desk.redo();
    t.run(3);
    assert_eq!((t.sample().len(), t.desk().place()), (b - a, &Place::Sample("hats edit 1".into())));
}

#[test]
fn every_edit_makes_a_new_sample() {
    let names = ["Cut out", "Silence", "Fade in", "Fade out", "Reverse", "Normalise", "Remove DC"];
    for name in names {
        let mut t = Table::pool();
        let before = t.sample();
        t.select(20_000.0, 50_000.0);
        t.press(name);
        assert!(t.sample().left() != before.left(), "{name}");
        t.shell.desk.undo();
        t.run(3);
        assert!(Arc::ptr_eq(&t.sample(), &before), "{name}");
        assert!(t.shell.desk.can_undo().is_none_or(|u| u != name), "{name}");
    }
}

#[test]
fn copy_and_paste() {
    let mut t = Table::pool();
    let n = t.sample().len();
    t.select(10_000.0, 20_000.0);
    let (a, b) = t.view().pick.expect("selected");
    t.key("cmd+x");
    assert_eq!(t.sample().len(), n - (b - a));
    let p = t.at(50_000.0, 0.6);
    t.h.click(p);
    t.run(2).key("cmd+v");
    assert_eq!(t.sample().len(), n);
}

#[test]
fn slices_move_come_and_go() {
    let mut t = Table::pool();
    let was = t.sample().slices.clone();
    let from = t.flag(4);
    t.h.drag_hold(from, from + vec2(20.0, 4.0));
    t.run(2).picture("sample-slice-moving");
    assert_eq!(t.sample().slices, was, "not yet");
    t.h.release(innards_ui::MouseButton::Primary);
    t.run(3);
    let now = t.sample().slices.clone();
    assert!(now[4] > was[4] && now[4] < was[5] && now.len() == was.len());

    // Esc lets go without a change.
    let from = t.flag(6);
    t.h.drag_hold(from, from + vec2(20.0, 4.0));
    t.run(1).key("escape");
    t.h.release(innards_ui::MouseButton::Primary);
    t.run(2);
    assert_eq!(t.sample().slices, now);
    assert!(matches!(t.desk().place(), Place::Sample(_)), "Esc stayed here");

    let p = t.flag(5);
    t.h.double_click(p);
    t.run(3);
    assert_eq!(t.sample().slices.len(), was.len() - 1);
    let between = t.flag(1).lerp(t.flag(2), 0.5);
    t.h.double_click(between);
    t.run(3);
    assert_eq!(t.sample().slices.len(), was.len());
}

#[test]
fn arrows_play_the_slices() {
    let mut t = Table::pool();
    t.key("right").key("right");
    assert_eq!(t.view().slice, Some(1));
    assert!(t.view().player.is_on());
    t.picture("sample-slice-heard");
    let s = t.sample();
    assert_eq!(t.view().pick, Some((s.slices[1], s.slices[2])));
    t.key("left").key("left");
    assert_eq!(t.view().slice, Some(15));
}

#[test]
fn a_loop_is_drawn_smoothed_and_moved() {
    let mut t = Table::pool();
    let (a, b) = (t.bar(20_000.0), t.bar(60_000.0));
    t.h.drag_hold(a, b);
    t.run(2).picture("sample-loop-drawn");
    t.h.release(innards_ui::MouseButton::Primary);
    t.run(3);
    let l = t.sample().loop_points.expect("loop");
    assert!(l.0.abs_diff(20_000) < 500 && l.1.abs_diff(60_000) < 500, "{l:?}");
    let before = t.sample();
    t.press("Smooth the seam");
    assert_eq!(t.sample().loop_points, Some(l));
    assert!(t.sample().left() != before.left());
    let grip = t.bar(40_000.0);
    t.h.drag(grip, grip + vec2(60.0, 0.0));
    t.run(3);
    let m = t.sample().loop_points.expect("loop");
    assert!(m.0 > l.0 && m.1 - m.0 == l.1 - l.0);
}

#[test]
fn zoom_reaches_single_samples_and_back() {
    let mut t = Table::pool();
    let p = t.at(30_000.0, 0.5);
    t.h.move_to(p);
    let before = t.view().geo.expect("geo").at(p.x);
    for _ in 0..90 {
        t.h.scroll(0.0, 40.0);
        t.run(1);
    }
    let g = t.view().geo.expect("geo");
    assert!(g.x.scale > 20.0, "{}", g.x.scale);
    assert!((g.at(p.x) - before).abs() < 3.0, "zooms around the pointer");
    t.picture("sample-single-samples");
    t.key("w").run(60);
    let g = t.view().geo.expect("geo");
    assert!(g.px(0.0) >= g.wave.x - 1.0 && g.px(t.sample().len() as f64) <= g.wave.right() + 1.0);
}

#[test]
fn clips_change_their_window_and_fades() {
    let mut t = Table::clip();
    let whole = t.sample().len() as f64;
    let from = t.bar(whole);
    let to = t.bar(whole * 0.5);
    t.h.drag_hold(from, to);
    t.run(2).picture("sample-clip-shorter");
    t.h.release(innards_ui::MouseButton::Primary);
    t.run(2);
    assert!((t.the_clip().loop_len.expect("repeats") - 1920).abs() < 40, "{:?}", t.the_clip().loop_len);
    t.shell.desk.undo();
    t.run(3);
    assert_eq!(t.the_clip().loop_len, Some(3840));

    let g = t.view().geo.expect("geo");
    let handle = vec2(g.px(0.0) + 4.0, g.wave.y + 9.0);
    t.h.drag_hold(handle, handle + vec2(150.0, 0.0));
    t.run(2).picture("sample-clip-fade");
    assert!(t.audio().fade_in > 0.1);
    t.key("escape");
    t.h.release(innards_ui::MouseButton::Primary);
    t.run(2);
    assert_eq!(t.audio().fade_in, AudioClip::default().fade_in, "Esc puts it back");
    assert_eq!(t.desk().place(), &Place::Clip(t.clip));
}

#[test]
fn an_edit_in_a_clip_keeps_what_it_plays() {
    let mut t = Table::clip();
    t.shell.desk.edit("Shorter", |p| super::set_window(p, p.tracks[3].clips[0].id, 20_000.0, 60_000.0));
    t.run(30);
    t.select(2000.0, 8000.0);
    let (a, b) = t.view().pick.expect("selected");
    t.key("backspace");
    let s = super::Subject::find(t.desk(), &super::Which::Clip(t.clip)).expect("there");
    let w = s.clip.expect("clip");
    let gone = (b - a) as f64;
    assert!((w.from - (20_000.0 - gone)).abs() < 40.0 && (w.to - (60_000.0 - gone)).abs() < 80.0, "{} {}", w.from, w.to);
    assert!(t.desk().p.samples.get("hats").is_some_and(|h| h.len() > s.sample.len()));
}

#[test]
fn slices_become_a_track_in_one_step() {
    let mut t = Table::pool();
    let tracks = t.desk().p.tracks.len();
    t.press("Slices to a new track");
    let p = &t.desk().p;
    assert_eq!(p.tracks.len(), tracks + 1);
    let track = p.tracks.last().expect("track");
    let Content::Notes(n) = &track.clips[0].content else { panic!("notes") };
    let starts: Vec<_> = n.iter().map(|n| n.start).collect();
    assert_eq!(starts, (0..16).map(|i| i * 240).collect::<Vec<_>>());
    assert_eq!((n[0].key, n[15].key), (36, 51));
    t.shell.desk.undo();
    t.run(2);
    assert_eq!(t.desk().p.tracks.len(), tracks);
    t.press("Make an instrument");
    assert_eq!(t.desk().p.tracks.len(), tracks + 1);
}

#[test]
fn a_clip_is_fitted_to_the_tempo() {
    for tape in [false, true] {
        let mut t = Table::clip();
        t.shell.desk.edit("Tempo", |p| p.tempo[0].bpm = 100.0);
        t.shell.views.sample.prefs.tape = tape;
        t.run(3);
        let n = t.sample().len() as f64;
        t.press("Fit to song");
        if tape {
            assert!((t.audio().rate - 100.0 / 112.0).abs() < 1e-3);
            assert_eq!(t.sample().len() as f64, n);
        } else {
            assert!((t.sample().len() as f64 / n - 1.12).abs() < 0.01);
            assert_eq!(t.audio().rate, 1.0);
        }
        // Still one bar, now at the song's pace.
        assert!((t.the_clip().loop_len.expect("repeats") - 3840).abs() < 12, "{tape}: {:?}", t.the_clip().loop_len);
        t.shell.desk.undo();
        t.run(3);
        assert_eq!((t.sample().len() as f64, t.audio().rate), (n, 1.0));
    }
}

#[test]
fn backwards_clips_are_edited_where_they_look() {
    let mut t = Table::clip();
    t.press("Play backwards");
    assert!(t.audio().reverse);
    let n = t.sample().len();
    t.select(5000.0, 15_000.0);
    let (a, b) = t.view().pick.expect("selected");
    assert!(a.abs_diff(n - 15_000) < 300 && b.abs_diff(n - 5000) < 300, "{a} {b}");
    t.picture("sample-clip-backwards");
    t.press("Silence");
    let s = t.sample();
    assert_eq!(s.left()[n - 10_000], 0.0);
}

#[test]
fn in_the_dock_keys_wait_for_a_click() {
    let mut t = Table::clip();
    t.shell.desk.surface();
    let track = t.desk().p.tracks[3].id;
    t.shell.desk.select_track(track);
    t.shell.desk.sel.clips = [t.clip].into();
    t.shell.desk.dock = crate::desk::Dock::Clip;
    t.shell.dock_open = true;
    t.run(30);
    let (a, b) = (t.at(20_000.0, 0.5), t.at(60_000.0, 0.5));
    t.h.key("m");
    t.run(3);
    assert_eq!(t.sample().slices.len(), 16, "not meant for the sample");
    t.h.drag(a, b);
    t.run(3).key("t");
    assert_eq!(t.audio().sample, "hats edit 1");
}

#[test]
fn what_is_shown_may_vanish() {
    let mut t = Table::clip();
    let g = t.view().geo.expect("geo");
    let id = t.clip;
    t.h.drag_hold(g.wave.center(), g.wave.center() + vec2(50.0, 0.0));
    t.run(1);
    t.shell.desk.edit("Delete", |p| {
        let track = p.tracks[3].id;
        p.track_mut(track).expect("track").clips.clear();
    });
    t.run(5);
    t.h.release(innards_ui::MouseButton::Primary);
    t.run(3);
    assert!(t.desk().p.clip(id).is_none());

    let mut t = Table::pool();
    t.shell.desk.edit("Remove", |p| {
        p.samples.remove("hats");
    });
    t.run(3).key("t").key("p").picture("sample-gone");
}

#[test]
fn shift_click_extends_and_double_click_takes_a_slice() {
    let mut t = Table::pool();
    let (a, b) = (t.at(30_000.0, 0.5), t.at(52_000.0, 0.5));
    t.h.click(a);
    t.run(30);
    t.h.mods(Mods { shift: true, ..Default::default() }).click(b);
    t.h.mods(Mods::default());
    t.run(2);
    let (x, y) = t.view().pick.expect("selected");
    assert!(x.abs_diff(30_000) < 200 && y.abs_diff(52_000) < 200);
    t.run(40);
    t.h.double_click(a);
    t.run(2);
    let s = t.sample();
    let i = s.slices.partition_point(|m| *m <= 30_000) - 1;
    assert_eq!(t.view().pick, Some((s.slices[i], s.slices[i + 1])));
}

#[test]
fn the_menu_acts_on_the_selection() {
    let mut t = Table::pool();
    let n = t.sample().len();
    t.select(20_000.0, 50_000.0);
    let (a, b) = t.view().pick.expect("selected");
    let p = t.at(30_000.0, 0.4);
    t.h.right_click(p);
    t.run(20).picture("sample-menu");
    t.press("Cut it out");
    assert_eq!(t.sample().len(), n - (b - a));
}

fn wanted(name: &str) -> bool {
    std::env::var("ONLY").is_ok_and(|o| o.split(',').any(|o| name.contains(o)))
}

/// `SHEETS=dir ONLY=names SIZE=WxH cargo test -p innards sample_pictures -- --ignored`
#[test]
#[ignore]
fn sample_pictures() {
    let size = std::env::var("SIZE").unwrap_or("1440x900".into());
    let (w, h) = size.split_once('x').map(|(w, h)| (w.parse().unwrap_or(1440), h.parse().unwrap_or(900))).unwrap_or((1440, 900));
    let keys = std::env::var("KEYS").unwrap_or_default();
    let show = |title: &str, name: &str, clip: bool| {
        if !wanted(title) {
            return;
        }
        let mut t = Table::new(Place::Clip, (w, h), 2.0);
        if let Some(s) = factory::get(name) {
            t.shell.desk.p.samples.insert(name, s);
        }
        let id = t.clip;
        t.shell.desk.edit("Use", |p| {
            if let Some(Content::Audio(a)) = p.clip_mut(id).map(|c| &mut c.content) {
                a.sample = name.into();
            }
        });
        if clip {
            t.shell.desk.toggle_play();
        } else {
            t.shell.desk.dive(Place::Sample(name.into()));
        }
        t.run(90);
        for k in keys.split_whitespace() {
            t.key(k);
        }
        t.run(20).picture(&format!("sample-{title}{}", keys.replace([' ', '+'], "-")));
    };
    if wanted("dock") {
        let mut t = Table::new(Place::Clip, (w, h), 2.0);
        let (id, track) = (t.clip, t.desk().p.tracks[3].id);
        t.shell.desk.surface();
        t.shell.desk.select_track(track);
        t.shell.desk.sel.clips = [id].into();
        t.shell.desk.dock = crate::desk::Dock::Clip;
        t.shell.dock_open = true;
        t.shell.desk.toggle_play();
        t.run(100).picture("sample-dock");
    }
    show("hats", "hats", false);
    show("clip", "hats", true);
    for (title, name) in [
        ("brickwork", "factory/loops/break/brickwork 96"),
        ("vowels", "factory/textures/vowels"),
        ("choir", "factory/tones/choir/oo d4"),
        ("kick", "factory/drums/tight/kick"),
    ] {
        show(title, name, false);
        show(&format!("clip-{title}"), name, true);
    }
}

/// `cargo test -p innards sample_cost -- --ignored --nocapture`
#[test]
#[ignore]
fn sample_cost() {
    let mut t = Table::new(Place::Clip, (1440, 900), 2.0);
    // Ten minutes in stereo.
    let sr = 48_000.0;
    let long = |k: f32| (0..600 * 48_000).map(|i| ((i as f32 * k).sin() * (i as f32 * 1e-5).sin()).powi(3)).collect::<Vec<f32>>();
    t.shell.desk.p.samples.insert("long", Arc::new(Sample::stereo("long", sr, long(0.013), long(0.017))));
    let id = t.clip;
    t.shell.desk.edit("Use", |p| {
        if let Some(Content::Audio(a)) = p.clip_mut(id).map(|c| &mut c.content) {
            a.sample = "long".into();
        }
    });
    t.run(200);
    t.shell.desk.toggle_play();
    for (what, key) in [("waveform", ""), ("spectrogram", "s"), ("sung notes", "n")] {
        if !key.is_empty() {
            t.key(key);
        }
        let mut spent = Vec::new();
        for i in 0..200 {
            t.h.scroll(if i % 2 == 0 { 3.0 } else { -2.0 }, 0.0);
            t.shell.desk.run(1.0 / 60.0);
            let start = std::time::Instant::now();
            t.h.frame(&mut t.shell);
            spent.push(start.elapsed().as_secs_f64() * 1e3);
        }
        spent.sort_by(f64::total_cmp);
        println!("{what}: median {:.2} ms, 95 % {:.2} ms", spent[100], spent[190]);
    }
}
