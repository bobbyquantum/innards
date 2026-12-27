//! Scripted use of the toolkit, without a window or a GPU.

use innards_ui::widgets::*;
use innards_ui::*;

fn headless() -> Headless {
    Headless::new(800, 600, 2.0).unwrap()
}

#[test]
fn a_click_reaches_the_button_once() {
    let mut clicks = 0;
    let mut h = headless();
    let mut app = View(|ui: &mut Ui| {
        if Button::new("Add")
            .show(ui, rect(10.0, 10.0, 80.0, 28.0))
            .clicked
        {
            clicks += 1;
        }
        Button::new("Other").show(ui, rect(100.0, 10.0, 80.0, 28.0));
    });
    h.frame(&mut app);
    h.click_on("Add").click_on("Other").click((400.0, 400.0));
    h.frame(&mut app);
    // Pressing, leaving and releasing is not a click.
    h.move_to((50.0, 20.0)).press(MouseButton::Primary);
    h.move_to((50.0, 200.0)).release(MouseButton::Primary);
    h.frame(&mut app);
    assert_eq!(clicks, 1);
}

#[test]
fn hits_respect_order_clips_transforms_and_layers() {
    let mut hits: Vec<&str> = Vec::new();
    let mut h = headless();
    let mut app = View(|ui: &mut Ui| {
        let mut area = |ui: &mut Ui, name: &'static str, r: Rect| {
            let id = ui.id(name);
            if ui.interact(id, r, Sense::CLICK).clicked {
                hits.push(name);
            }
        };
        area(ui, "below", rect(0.0, 0.0, 100.0, 100.0));
        area(ui, "above", rect(50.0, 0.0, 100.0, 100.0));
        ui.overlay(layer::FLOATING, |ui| {
            area(ui, "floating", rect(0.0, 80.0, 150.0, 20.0))
        });
        ui.clip(rect(200.0, 0.0, 50.0, 50.0), 0.0, |ui| {
            area(ui, "clipped", rect(200.0, 0.0, 200.0, 200.0));
        });
        let zoom = Transform {
            offset: vec2(400.0, 100.0),
            scale: 4.0,
        };
        ui.transform(zoom, |ui| area(ui, "zoomed", rect(10.0, 10.0, 5.0, 5.0)));
        area(ui, "last", rect(150.0, 0.0, 10.0, 10.0));
    });
    h.frame(&mut app);
    h.click((20.0, 20.0))
        .click((70.0, 20.0))
        .click((70.0, 90.0));
    h.click((210.0, 10.0)).click((300.0, 10.0));
    h.click((450.0, 150.0)).click((412.0, 112.0));
    h.frame(&mut app);
    assert_eq!(hits, ["below", "above", "floating", "clipped", "zoomed"]);
}

#[test]
fn knob_drag_is_one_undo_step() {
    let (mut value, mut log) = (0.5, Vec::new());
    let mut h = headless();
    let mut app = View(|ui: &mut Ui| {
        let k = Knob::new("Mix")
            .default(0.25)
            .show(ui, rect(100.0, 100.0, 44.0, 60.0), &mut value);
        log.push((k.edit, value));
    });
    h.frame(&mut app);
    h.drag((122.0, 120.0), (122.0, 70.0));
    h.frame(&mut app);
    h.double_click((122.0, 120.0));
    h.frame(&mut app);
    let count = |f: fn(&Edit) -> bool| log.iter().filter(|l| f(&l.0)).count();
    assert_eq!((count(|e| e.began), count(|e| e.ended)), (2, 2));
    let top = log.iter().map(|l| l.1).fold(0.0, f32::max);
    assert!(top > 0.7, "{top}");
    assert_eq!(value, 0.25, "double-click resets");
}

#[test]
fn shift_drags_finely_and_numbers_can_be_typed() {
    let run = |mods| {
        let mut v = 0.2;
        let mut h = headless();
        let mut app = View(|ui: &mut Ui| {
            Knob::new("Mix").show(ui, rect(100.0, 100.0, 44.0, 60.0), &mut v);
        });
        h.frame(&mut app);
        h.mods(mods).drag((122.0, 120.0), (122.0, 80.0));
        h.frame(&mut app);
        v - 0.2
    };
    let (coarse, fine) = (
        run(Mods::NONE),
        run(Mods {
            shift: true,
            ..Mods::NONE
        }),
    );
    assert!(fine > 0.0 && fine < coarse * 0.3, "{fine} {coarse}");

    let mut hz = 440.0;
    let mut h = headless();
    let mut app = View(|ui: &mut Ui| {
        Knob::new("Cutoff")
            .range(ValueRange::log(20.0, 20_000.0))
            .unit(Unit::Hz)
            .show(ui, rect(100.0, 100.0, 44.0, 60.0), &mut hz);
    });
    h.frame(&mut app);
    h.move_to((122.0, 120.0))
        .type_text("1.5k")
        .key("enter")
        .wait(50);
    h.frame(&mut app);
    assert_eq!(hz, 1500.0);
}

#[test]
fn text_field_edits_and_submits() {
    let mut text = String::from("Dark choir");
    let mut submitted = false;
    let mut h = headless();
    let mut app = View(|ui: &mut Ui| {
        let f = TextField::new("name").show(ui, rect(10.0, 10.0, 200.0, 28.0), &mut text);
        submitted |= f.submitted();
    });
    h.frame(&mut app);
    h.click((180.0, 24.0))
        .key("alt+backspace")
        .type_text("bells");
    h.frame(&mut app);
    h.key("cmd+a")
        .key("cmd+c")
        .key("end")
        .key("cmd+v")
        .key("enter");
    h.frame(&mut app);
    assert!(submitted);
    assert_eq!(text, "Dark bellsDark bells");
    assert_eq!(h.ui().clipboard_text(), "Dark bells");
}

#[test]
fn space_types_in_a_field_and_plays_elsewhere() {
    let mut text = String::new();
    let mut plays = 0;
    let mut h = headless();
    let mut app = View(|ui: &mut Ui| {
        if ui.command(Command::new("Play").shortcut("space")) {
            plays += 1;
        }
        TextField::new("name").show(ui, rect(10.0, 10.0, 200.0, 28.0), &mut text);
    });
    h.frame(&mut app);
    h.key("space");
    h.frame(&mut app);
    h.click((50.0, 24.0))
        .type_text("a b")
        .key("enter")
        .key("space");
    h.frame(&mut app);
    assert_eq!((text.trim_end(), plays), ("a b", 2));
}

#[test]
fn palette_runs_a_command_by_name() {
    let mut saved = 0;
    let mut h = headless();
    let mut app = View(|ui: &mut Ui| {
        ui.command(Command::new("Split clip").category("Clip"));
        if ui.command(
            Command::new("Save project")
                .category("File")
                .shortcut("cmd+s"),
        ) {
            saved += 1;
        }
        if ui.command(Command::new("Palette").shortcut("cmd+k").hidden()) {
            Palette::open(ui);
        }
        Palette::show(ui, &[]);
    });
    h.frame(&mut app);
    h.key("cmd+s")
        .key("cmd+k")
        .wait(100)
        .type_text("save")
        .wait(50)
        .key("enter")
        .wait(50);
    h.frame(&mut app);
    assert!(!Palette::is_open(h.ui()));
    assert_eq!(saved, 2);
}

#[test]
fn context_menu_with_submenu() {
    let mut picked = Vec::new();
    let mut h = headless();
    let mut app = View(|ui: &mut Ui| {
        let r = ui.window();
        let id = ui.id("stage");
        let bg = ui.interact(id, r, Sense::CLICK);
        if bg.clicked {
            picked.push("background");
        }
        ui.context_menu(&bg, |m| {
            if m.item("Rename") {
                picked.push("rename");
            }
            m.submenu("Send to", |m| {
                if m.item("Long hall") {
                    picked.push("hall");
                }
            });
        });
    });
    h.frame(&mut app);
    h.right_click((100.0, 100.0)).wait(100);
    h.frame(&mut app);
    let send = h.find("Send to").unwrap();
    h.move_to(send.center()).wait(100);
    h.frame(&mut app);
    h.click_on("Long hall").wait(100);
    h.frame(&mut app);
    assert!(h.find("Rename").is_none(), "everything closed");
    // A press outside only closes the menu.
    h.right_click((100.0, 100.0))
        .wait(100)
        .click((700.0, 500.0))
        .wait(100);
    h.frame(&mut app);
    assert!(h.find("Rename").is_none());
    // Keyboard: down twice, right opens, enter picks.
    h.right_click((100.0, 100.0)).wait(100);
    h.key("down")
        .key("down")
        .key("right")
        .wait(100)
        .key("down")
        .key("enter")
        .wait(50);
    h.frame(&mut app);
    assert_eq!(picked, ["hall", "hall"]);
}

#[test]
fn drag_and_drop_carries_a_value() {
    struct Sample(u32);
    let mut got = None;
    let mut h = headless();
    let mut app = View(|ui: &mut Ui| {
        let row = ListRow::new("Kick").show(ui, rect(0.0, 0.0, 200.0, 24.0));
        if row.response.drag_started {
            ui.start_drag(Sample(7), "Kick", theme::track_hue(0));
        }
        let d = ui.drop_target::<Sample>("pad", rect(300.0, 300.0, 100.0, 100.0));
        if let Some(s) = d.dropped {
            got = Some(s.0);
        }
    });
    h.frame(&mut app);
    h.drag((20.0, 10.0), (500.0, 500.0));
    h.frame(&mut app);
    h.drag((20.0, 10.0), (350.0, 350.0));
    h.frame(&mut app);
    assert_eq!(got, Some(7));
}

#[test]
fn canvas_pans_zooms_and_drags_in_world_units() {
    let mut canvas = Canvas::default();
    let mut node = rect(0.0, 0.0, 100.0, 50.0);
    let mut h = headless();
    let mut app = View(|ui: &mut Ui| {
        let r = ui.window();
        canvas.show(ui, "patch", r, |ui, _| {
            let id = ui.id("node");
            let n = ui.interact(id, node, Sense::CLICK | Sense::DRAG);
            node = node.translate(n.drag);
        });
    });
    h.frame(&mut app);
    // World (0, 0) is in the middle: 400, 300. Zoom in there by 2.
    h.move_to((400.0, 300.0)).pinch(2.0);
    h.drag((450.0, 320.0), (490.0, 360.0));
    h.frame(&mut app);
    h.move_to((100.0, 100.0)).scroll(30.0, 0.0);
    h.frame(&mut app);
    assert_eq!(canvas.zoom, 2.0);
    assert!(node.min().distance(vec2(20.0, 20.0)) < 0.01, "{node:?}");
    assert!((canvas.center.x + 15.0).abs() < 0.01, "{:?}", canvas.center);
}

#[test]
fn scrolling_stays_inside_the_content() {
    let mut tops = Vec::new();
    let mut h = headless();
    let mut app = View(|ui: &mut Ui| {
        let r = rect(0.0, 0.0, 200.0, 100.0);
        ScrollArea::new("list").show(ui, r, |_, c| {
            tops.push(c.y);
            vec2(c.w, 250.0)
        });
    });
    h.frame(&mut app);
    h.move_to((50.0, 50.0)).scroll(0.0, -60.0);
    h.frame(&mut app);
    h.scroll(0.0, -1000.0).wait(500);
    h.frame(&mut app);
    assert!(tops.contains(&-60.0));
    assert_eq!(tops.last(), Some(&-150.0));
}

#[test]
fn a_dive_goes_in_and_out_and_comes_to_rest() {
    let mut diver = Diver::default();
    let mut inside = false;
    let mut seen = Vec::new();
    let item = rect(100.0, 100.0, 200.0, 150.0);
    let mut h = headless();
    let mut app = View(|ui: &mut Ui| {
        let stage = ui.window();
        if ui.key_pressed(Key::Char('d')) {
            diver.dive(item);
            inside = true;
        }
        if ui.key_pressed(Key::Escape) {
            diver.surface();
        }
        if let Some(d) = diver.update(ui, stage) {
            seen.push(d.t);
        }
        if diver.surfaced() {
            inside = false;
        }
        ui.name(if inside { "inside" } else { "outside" }, stage);
    });
    h.frame(&mut app);
    h.key("d").wait(500);
    assert!(h.settle(&mut app, 500));
    assert!(h.find("inside").is_some());
    h.key("escape").wait(500);
    assert!(h.settle(&mut app, 500));
    assert!(h.find("outside").is_some());
    // Up to 1 and down again.
    let peak = seen.windows(2).position(|w| w[1] < w[0]).unwrap();
    assert!(seen[peak] > 0.98);
    assert!(seen[..=peak].is_sorted() && seen[peak..].iter().rev().is_sorted());
}

#[test]
fn the_same_script_gives_the_same_animation() {
    let run = || {
        let (mut v, mut path) = (0.0, Vec::new());
        let mut h = headless();
        let mut app = View(|ui: &mut Ui| {
            Slider::new("Width").show(ui, rect(10.0, 10.0, 200.0, 34.0), &mut v);
            let id = ui.id("follow");
            path.push(ui.animate(id, v).to_bits());
        });
        h.frame(&mut app);
        h.drag((20.0, 38.0), (180.0, 38.0)).wait(400);
        h.frame(&mut app);
        path
    };
    let a = run();
    assert_eq!(a, run());
    assert!(f32::from_bits(*a.last().unwrap()) > 0.5);
}

#[test]
fn an_idle_interface_is_not_redrawn() {
    let mut state = (0.5, true, 1);
    let mut h = headless();
    let mut app = View(|ui: &mut Ui| {
        let r = ui.window();
        ui.p.film(r);
        Knob::new("Mix").show(ui, rect(10.0, 10.0, 44.0, 60.0), &mut state.0);
        Switch::new("On").show(ui, rect(100.0, 10.0, 80.0, 24.0), &mut state.1);
        Segmented::new("mode").show(
            ui,
            rect(200.0, 10.0, 180.0, 28.0),
            &mut state.2,
            &["A", "B"],
        );
        Meter::new("m").show(ui, rect(400.0, 10.0, 8.0, 100.0), &[Level::default()]);
    });
    h.move_to((30.0, 30.0))
        .wait(100)
        .click((30.0, 30.0))
        .move_to((600.0, 500.0));
    assert!(h.settle(&mut app, 5000));
}

/// A message must not lie on the buttons of a dialog.
#[test]
fn messages_stay_off_dialogs() {
    let mut yes = false;
    let mut h = headless();
    let mut app = View(|ui: &mut Ui| {
        ui.toast_floor(ui.window().center().y + 88.0);
        ui.toast(Toast::new("Something went wrong with something"));
        ui.modal("Really?", vec2(400.0, 160.0), &mut true, |ui, mut r| {
            yes |= Button::new("Yes").show(ui, r.take_bottom(30.0)).clicked;
        });
    });
    h.frame(&mut app).wait(900).frame(&mut app).wait(900).frame(&mut app);
    h.click_on("Yes").frame(&mut app).wait(300).frame(&mut app);
    assert!(yes);
}

#[test]
fn text_of_several_lines() {
    let mut text = String::new();
    let mut h = Headless::new(400, 300, 1.0).unwrap();
    let show = |h: &mut Headless, text: &mut String| {
        let mut app = View(|ui: &mut Ui| {
            let r = rect(10.0, 10.0, 200.0, 100.0);
            ui.name("area", r);
            TextArea::new("area").show(ui, r, text);
        });
        h.frame(&mut app);
    };
    show(&mut h, &mut text);
    h.click_on("area");
    show(&mut h, &mut text);
    h.type_text("One line that is long enough to need more than one line.").key("enter").type_text("Two");
    show(&mut h, &mut text);
    assert!(text.ends_with("line.\nTwo"), "{text}");
    // Up goes to the line above as shown, not to the paragraph's beginning.
    h.key("up").key("home").type_text("<");
    show(&mut h, &mut text);
    let at = text.find('<').unwrap();
    assert!(at > 20 && at < 56 && text[..at].ends_with(' '), "{text}");
    h.key("backspace").key("down").key("end").key("shift+home").type_text("Three");
    show(&mut h, &mut text);
    assert!(text.ends_with("one line.\nThree") && !text.contains('<'), "{text}");
    // Esc keeps what was typed.
    h.key("escape");
    show(&mut h, &mut text);
    h.type_text("x");
    show(&mut h, &mut text);
    assert!(text.ends_with("Three"));
}

/// Whatever is dragged in the title bar, the window doesn't come along.
#[test]
fn only_the_empty_part_of_the_bar_moves_the_window() {
    let mut bpm = 120.0;
    let mut h = headless();
    let mut app = View(|ui: &mut Ui| {
        ui.window_drag_area(rect(0.0, 0.0, 800.0, 44.0));
        NumberField::new("Tempo").show(ui, rect(100.0, 8.0, 80.0, 28.0), &mut bpm);
    });
    let mut at = |x: f32, y: f32| {
        h.move_to((x, y)).frame(&mut app);
        while h.wants_redraw() {
            h.wait(20).frame(&mut app);
        }
        h.holds_window()
    };
    assert!(!at(400.0, 20.0), "the empty bar");
    assert!(at(140.0, 20.0), "the tempo");
    assert!(!at(400.0, 20.0), "back on the bar");
    assert!(!at(140.0, 300.0), "below");
    // Still held while it is dragged.
    at(140.0, 20.0);
    h.press(MouseButton::Primary);
    h.move_to((170.0, 10.0)).frame(&mut app);
    assert!(h.holds_window());
}
