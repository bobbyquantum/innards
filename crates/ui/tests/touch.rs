//! Fingers: what they do on scrolling ground, on things, on controls.

use innards_ui::widgets::{Button, Canvas, KeyPlay, Knob, Piano, ScrollArea, ValueRange};
use innards_ui::*;

/// A page that scrolls, with a thing to drag, a knob, a button and a line of
/// small buttons that goes sideways.
#[derive(Default)]
struct Page {
    top: f32,
    thing: Vec2,
    knob: f32,
    clicks: u32,
    doubles: u32,
    menus: u32,
    small: u32,
    undone: u32,
    redone: u32,
    pinch: f32,
    framed: Vec2,
    line: f32,
    copies: bool,
}

const VIEW: Rect = rect(0.0, 0.0, 400.0, 600.0);

impl App for Page {
    fn frame(&mut self, ui: &mut Ui) {
        self.undone += ui.command(Command::new("Undo").shortcut("cmd+z")) as u32;
        self.redone += ui.command(Command::new("Redo").shortcut("cmd+shift+z")) as u32;
        let out = ScrollArea::new("page").show(ui, VIEW, |ui, c| {
            self.top = c.y;
            let ground = ui.interact(ui.id("ground"), Rect { h: 2000.0, ..c }, Sense::CLICK | Sense::DRAG);
            if ground.dragging {
                self.framed = ground.drag_total;
            }
            let at = rect(c.x + 50.0, c.y + 100.0, 200.0, 80.0);
            let r = ui.interact(ui.id("thing"), at, Sense::CLICK | Sense::DRAG);
            self.thing += r.drag;
            self.copies |= r.dragging && ui.mods().alt;
            self.clicks += r.clicked as u32;
            self.doubles += r.double_clicked as u32;
            self.menus += r.secondary_clicked as u32;
            let at = rect(c.x + 300.0, c.y + 100.0, 60.0, 60.0);
            Knob::new("Amount").range(ValueRange::linear(0.0, 1.0)).show(ui, at, &mut self.knob);
            let at = rect(c.x + 300.0, c.y + 200.0, 16.0, 16.0);
            self.small += Button::new("x").show(ui, at).clicked as u32;
            let line = rect(c.x, c.y + 260.0, 400.0, 60.0);
            ScrollArea::new("line").horizontal().show(ui, line, |_, c| {
                self.line = c.x;
                vec2(1500.0, 60.0)
            });
            vec2(400.0, 2000.0)
        });
        self.pinch *= ui.pinch_on(out.id);
    }
}

fn start() -> (Headless, Page) {
    let mut h = Headless::new(400, 600, 1.0).unwrap();
    let mut p = Page { knob: 0.5, pinch: 1.0, ..Default::default() };
    h.frame(&mut p);
    (h, p)
}

#[test]
fn taps_click_and_long_presses_open_menus() {
    let (mut h, mut p) = start();
    h.tap((100.0, 140.0)).wait(600).frame(&mut p);
    assert_eq!((p.clicks, p.doubles, p.menus), (1, 0, 0));
    assert!(h.ui().is_touch() && h.ui().pointer().is_none(), "nothing stays lit up");
    // The second tap of a finger is never at the very same place.
    h.tap((100.0, 140.0)).wait(60).tap((109.0, 133.0)).wait(600).frame(&mut p);
    assert_eq!((p.clicks, p.doubles, p.menus), (3, 1, 0));
    h.long_press((100.0, 140.0)).frame(&mut p);
    assert_eq!((p.clicks, p.menus), (3, 1));
    assert_eq!(p.thing, Vec2::ZERO);
    h.move_to((100.0, 140.0)).frame(&mut p);
    assert!(!h.ui().is_touch());
}

#[test]
fn one_finger_scrolls_even_from_a_thing() {
    let (mut h, mut p) = start();
    h.swipe((100.0, 160.0), (104.0, 60.0), false).wait(700).frame(&mut p);
    assert_eq!((p.top, p.thing), (-100.0, Vec2::ZERO));
    // From the ground too, and it doesn't choose anything.
    h.swipe((20.0, 500.0), (20.0, 420.0), false).frame(&mut p);
    assert_eq!((p.top, p.framed), (-180.0, Vec2::ZERO));
    // The line goes sideways by itself, and leaves up and down to the page.
    h.swipe((200.0, 110.0), (120.0, 112.0), false).frame(&mut p);
    assert_eq!((p.top, p.line), (-180.0, -80.0));
    h.swipe((200.0, 100.0), (201.0, 40.0), false).frame(&mut p);
    assert_eq!((p.top, p.line), (-240.0, -80.0));
}

#[test]
fn resting_picks_things_up() {
    let (mut h, mut p) = start();
    h.swipe((100.0, 140.0), (160.0, 200.0), true).frame(&mut p);
    assert_eq!((p.thing, p.top, p.menus, p.clicks), (vec2(60.0, 60.0), 0.0, 0, 0));
    h.swipe((20.0, 400.0), (90.0, 450.0), true).frame(&mut p);
    assert_eq!((p.framed, p.top), (vec2(70.0, 50.0), 0.0));
    // The switch in place of a key.
    h.ui().hold_mods(Mods { alt: true, ..Mods::NONE });
    h.swipe((100.0, 140.0), (120.0, 140.0), true).frame(&mut p);
    assert!(p.copies);
}

#[test]
fn a_knob_follows_at_once_and_does_not_jump() {
    let (mut h, mut p) = start();
    h.swipe((330.0, 130.0), (330.0, 96.0), false).frame(&mut p);
    // 34 pixels less what it took to be sure, of 170 for all of it.
    assert!((0.62..0.70).contains(&p.knob), "{}", p.knob);
    assert_eq!(p.top, 0.0);
    // Two fingers scroll over it and leave it alone.
    let before = p.knob;
    h.two_fingers((vec2(310.0, 130.0), vec2(310.0, 90.0)), (vec2(360.0, 130.0), vec2(360.0, 90.0))).frame(&mut p);
    assert_eq!((p.knob, p.top), (before, -40.0));
    // Its value can be typed.
    assert!(h.ui().can_type_value());
    h.ui().type_value();
    h.frame(&mut p);
    h.type_text("0.25").key("enter").frame(&mut p);
    assert_eq!(p.knob, 0.25);
}

#[test]
fn small_things_are_easy_to_hit() {
    let (mut h, mut p) = start();
    for at in [(308.0, 208.0), (296.0, 212.0), (322.0, 222.0)] {
        h.tap(at).wait(600).frame(&mut p);
    }
    assert_eq!(p.small, 3);
    h.tap((270.0, 208.0)).frame(&mut p);
    assert_eq!(p.small, 3);
}

#[test]
fn two_fingers_zoom_and_taps_undo() {
    let (mut h, mut p) = start();
    let y = 400.0;
    h.two_fingers((vec2(150.0, y), vec2(100.0, y)), (vec2(250.0, y), vec2(300.0, y))).frame(&mut p);
    assert!((1.9..2.1).contains(&p.pinch), "{}", p.pinch);
    assert_eq!((p.top, p.framed), (0.0, Vec2::ZERO));
    h.tap_with(2, (200.0, 400.0)).frame(&mut p);
    assert_eq!((p.undone, p.redone), (1, 0));
    h.tap_with(3, (200.0, 400.0)).frame(&mut p);
    assert_eq!((p.undone, p.redone), (1, 1));
    assert_eq!(p.clicks, 0);
}

#[test]
fn scrolling_runs_on_until_a_finger_stops_it() {
    let (mut h, mut p) = start();
    let throw = |h: &mut Headless| {
        h.finger(0, Touch::Down, (100.0, 500.0));
        for i in 1..=6 {
            h.wait(16).finger(0, Touch::Moved, (100.0, 500.0 - 20.0 * i as f32));
        }
        h.finger(0, Touch::Up, (100.0, 380.0));
    };
    throw(&mut h);
    h.frame(&mut p);
    let lifted = p.top;
    h.wait(300).frame(&mut p);
    assert!(p.top < lifted - 60.0, "{lifted} {}", p.top);
    assert!(h.settle(&mut p, 4000));
    throw(&mut h);
    h.wait(100).tap((100.0, p.top + 140.0)).frame(&mut p);
    let stopped = p.top;
    h.wait(300).frame(&mut p);
    assert_eq!((p.top, p.clicks), (stopped, 0), "the finger that stops it does nothing else");
}

#[test]
fn every_finger_plays_a_key() {
    let mut played = Vec::new();
    let mut app = View(|ui: &mut Ui| {
        let r = rect(0.0, 0.0, 400.0, 200.0);
        played.extend(Piano::new("keys").range(60, 71).show(ui, r).played);
    });
    let mut h = Headless::new(400, 600, 1.0).unwrap();
    h.frame(&mut app);
    let key = |i: f32| vec2(400.0 / 7.0 * (i + 0.5), 180.0);
    h.finger(0, Touch::Down, key(0.0)).finger(1, Touch::Down, key(2.0)).finger(2, Touch::Down, key(4.0)).wait(50);
    // One slides on, one is lifted; and a tap shorter than a frame.
    h.finger(1, Touch::Moved, key(3.0)).wait(16).finger(0, Touch::Up, key(0.0)).wait(16);
    h.finger(3, Touch::Down, key(6.0)).finger(3, Touch::Up, key(6.0)).wait(50);
    h.finger(1, Touch::Up, key(3.0)).finger(2, Touch::Up, key(4.0)).frame(&mut app);
    h.frame(&mut app);
    let keys: Vec<i32> = played.iter().map(|k| match k { KeyPlay::On(n, _) => *n as i32, KeyPlay::Off(n) => -(*n as i32) }).collect();
    assert_eq!(keys, [60, 64, 67, -64, 65, -60, 71, -71, -65, -67]);
}

#[test]
fn high_menus_scroll() {
    let mut picked = 0;
    let mut app = View(|ui: &mut Ui| {
        let r = rect(10.0, 10.0, 100.0, 40.0);
        let b = Button::new("Open").show(ui, r);
        if b.clicked {
            ui.toggle_popup(b.id, r);
        }
        ui.menu(b.id, |m| {
            for i in 0..40 {
                if m.item(&format!("Row {i}")) {
                    picked = i;
                }
            }
        });
    });
    let mut h = Headless::new(360, 400, 1.0).unwrap();
    h.event(Event::Fingers(true)).frame(&mut app);
    h.tap((40.0, 30.0)).wait(300).frame(&mut app);
    let row = h.find("Row 3").unwrap();
    assert!(row.h >= 38.0);
    h.swipe((60.0, 350.0), (60.0, 50.0), false).wait(300).frame(&mut app);
    let at = h.find("Row 12").unwrap().center();
    assert!((0.0..400.0).contains(&at.y), "{at:?}");
    h.tap(at).frame(&mut app);
    h.frame(&mut app);
    assert_eq!(picked, 12);
}

/// An endless canvas with one thing on it.
#[derive(Default)]
struct Endless {
    canvas: Canvas,
    thing: Rect,
}

impl App for Endless {
    fn frame(&mut self, ui: &mut Ui) {
        self.canvas.show(ui, "endless", VIEW, |ui, _| {
            self.thing = ui.p.to_window().apply_rect(rect(-20.0, -20.0, 40.0, 40.0));
        });
    }
}

#[test]
fn what_two_fingers_zoom_stays_when_they_are_lifted() {
    let mut h = Headless::new(400, 600, 1.0).unwrap();
    let mut p = Endless::default();
    h.frame(&mut p);
    let c = VIEW.center();
    let at = |d: f32| [c - vec2(d, 0.0), c + vec2(d, 0.0)];
    for (i, a) in at(40.0).into_iter().enumerate() {
        h.finger(i as u64, Touch::Down, a);
    }
    h.wait(16).frame(&mut p);
    for k in 1..=8 {
        for (i, a) in at(40.0 + 5.0 * k as f32).into_iter().enumerate() {
            h.finger(i as u64, Touch::Moved, a);
        }
        h.wait(16).frame(&mut p);
    }
    // Real fingers still move while they are lifted, all in one picture.
    for (i, a) in at(84.0).into_iter().enumerate() {
        h.finger(i as u64, Touch::Moved, a);
    }
    for (i, a) in at(84.0).into_iter().enumerate() {
        h.finger(i as u64, Touch::Up, a);
    }
    h.wait(600).frame(&mut p);
    assert!((1.9..2.2).contains(&p.canvas.zoom), "{}", p.canvas.zoom);
    assert!(p.thing.center().distance(c) < 12.0, "{:?}", p.thing);

    // The switch for several things is ⌘, which zooms: also with one finger.
    h.ui().hold_mods(Mods { cmd: true, ..Mods::NONE });
    h.swipe((200.0, 300.0), (200.0, 340.0), false).wait(900).frame(&mut p);
    assert!(p.thing.center().distance(c) < 200.0, "{:?}", p.thing);
}
