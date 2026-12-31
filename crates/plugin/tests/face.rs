//! The front panel, without a window.

use std::sync::Arc;

use innards::Place;
use innards_plugin::face::{Face, Nobody};
use innards_plugin::player::{Inside, Kind};
use innards_ui::{Headless, Vec2, vec2};

fn open(preset: Option<usize>) -> (Headless, Face<Nobody>) {
    let kind = Arc::new(Kind::new("prism", 48_000.0).unwrap());
    let nobody = Nobody::new(&kind, preset);
    let mut face = Face::new(kind, nobody);
    let mut h = Headless::new(1200, 800, 2.0).unwrap();
    h.frame(&mut face);
    let s = face.size(h.ui());
    h.resize(s.x as u32, s.y as u32);
    h.frame(&mut face);
    (h, face)
}

fn number(face: &Face<Nobody>, kind: &Kind, name: &str) -> (usize, f64) {
    let i = kind.knobs.iter().position(|k| k.spec.name == name).unwrap();
    (i, face.owner.look.knobs[i])
}

#[test]
fn a_turn_by_hand_is_told_from_beginning_to_end() {
    let kind = Kind::new("prism", 48_000.0).unwrap();
    let (mut h, mut face) = open(None);
    assert!(face.owner.told.is_empty(), "{:?}", face.owner.told);
    let (i, before) = number(&face, &kind, "cutoff");
    let at = h.find("cutoff").unwrap().center();
    h.drag(at, at + vec2(0.0, -60.0));
    h.frame(&mut face);
    h.wait(50);
    h.frame(&mut face);
    let told = std::mem::take(&mut face.owner.told);
    assert_eq!(told.first(), Some(&format!("grab {i}")));
    assert_eq!(told.last(), Some(&format!("let go {i}")));
    assert!(told[1..told.len() - 1].iter().all(|t| *t == format!("turn {i}")) && told.len() > 3, "{told:?}");
    assert!(number(&face, &kind, "cutoff").1 > before + 0.05);
    // And nothing more after that.
    h.wait(1500);
    h.frame(&mut face);
    assert!(face.owner.told.is_empty(), "{:?}", face.owner.told);
}

#[test]
fn it_follows_knobs_that_are_turned_elsewhere() {
    let (mut h, mut face) = open(None);
    for (i, x) in [(0, 1.0), (3, 0.333), (5, 0.71), (8, 0.123456)] {
        face.owner.look.knobs[i] = x;
        let all = face.owner.look.clone();
        h.wait(100);
        h.frame(&mut face);
        // It shows it, and doesn't answer.
        assert_eq!(face.owner.look, all);
        assert!(face.owner.told.is_empty(), "{:?}", face.owner.told);
        let (spec, shown) = face.knob(i);
        assert!((spec.to_unit(shown) as f64 - x).abs() < 1e-4 || spec.is_stepped(), "{} shows {shown}", spec.name);
    }
}

#[test]
fn presets_are_picked_once() {
    let (mut h, mut face) = open(None);
    for i in 0..3 {
        h.click_on("Next preset");
        h.frame(&mut face);
        h.wait(300);
        h.frame(&mut face);
        assert_eq!(std::mem::take(&mut face.owner.told), [format!("pick {i}")]);
    }
}

#[test]
fn keys_move_the_pictures() {
    let (mut h, mut face) = open(None);
    h.wait(200);
    h.frame(&mut face);
    assert!(!face.is_playing());
    face.owner.notes.push(([0x90, 60, 100], 3));
    // Longer than anything rings: it is held.
    h.wait(300);
    h.frame(&mut face);
    assert!(face.is_playing());
    face.owner.notes.push(([0x80, 60, 0], 3));
    for _ in 0..14 {
        h.wait(1000);
        h.frame(&mut face);
    }
    assert!(!face.is_playing());
}

/// `cargo test -p innards-plugin --test face -- --ignored` leaves pictures.
#[test]
#[ignore]
fn pictures() {
    let to = std::env::temp_dir().join("innards-face");
    std::fs::create_dir_all(&to).unwrap();
    let (mut h, mut face) = open(None);
    eprintln!("{:?} in {}", face.size(h.ui()), to.display());
    h.screenshot(&to.join("rest.png")).unwrap();
    face.owner.notes.extend([48u8, 60, 63, 67].map(|k| ([0x90, k, 100], 3)));
    h.wait(400);
    h.frame(&mut face);
    h.screenshot(&to.join("playing.png")).unwrap();
}

fn go(h: &mut Headless, face: &mut Face<Nobody>, ms: u32) {
    for _ in 0..ms / 16 {
        h.wait(16);
        h.frame(face);
    }
}

/// As [`open`], and then into the wiring.
fn open_inside() -> (Headless, Face<Nobody>) {
    let (mut h, mut face) = open(None);
    h.click_on("Open the wiring");
    go(&mut h, &mut face, 600);
    assert!(face.is_inside());
    assert!(face.owner.told.is_empty(), "{:?}", face.owner.told);
    (h, face)
}

fn has(face: &Face<Nobody>, label: &str) -> bool {
    face.owner.look.inside.patch.nodes.iter().any(|n| n.label == label)
}

/// Where a part can be picked: its head.
fn head(h: &Headless, name: &str) -> Vec2 {
    let r = h.find(name).unwrap_or_else(|| panic!("no {name}"));
    vec2(r.center().x, r.y + 5.0)
}

#[test]
fn in_and_out_again() {
    let (mut h, mut face) = open(None);
    // Beside the knobs: twice on the panel itself.
    let at = h.find("Open the wiring").unwrap().center() - vec2(300.0, 0.0);
    h.double_click(at);
    go(&mut h, &mut face, 600);
    assert!(face.is_inside());
    let at = head(&h, "filter");
    h.double_click(at);
    go(&mut h, &mut face, 600);
    assert!(matches!(face.place(), Place::Patch { path, .. } if path.len() == 1), "{:?}", face.place());
    h.key("escape");
    go(&mut h, &mut face, 600);
    assert!(matches!(face.place(), Place::Patch { path, .. } if path.is_empty()), "{:?}", face.place());
    h.click_on("Front panel");
    go(&mut h, &mut face, 600);
    assert!(!face.is_inside());
    // Nothing was changed on the way.
    assert!(face.owner.told.is_empty(), "{:?}", face.owner.told);
    let at = h.find("cutoff").unwrap().center();
    h.drag(at, at + vec2(0.0, -60.0));
    go(&mut h, &mut face, 100);
    assert!(face.owner.told.len() > 3);
}

#[test]
fn a_change_of_the_wiring_is_told_and_can_be_undone() {
    let (mut h, mut face) = open_inside();
    let stock = face.owner.look.inside.patch.clone();
    let at = head(&h, "chorus");
    h.click(at);
    go(&mut h, &mut face, 50);
    h.key("delete");
    go(&mut h, &mut face, 100);
    assert_eq!(std::mem::take(&mut face.owner.told), ["rewire", "changed"]);
    assert!(!has(&face, "chorus"));
    h.key("cmd+z");
    go(&mut h, &mut face, 100);
    assert!(Arc::ptr_eq(&stock, &face.owner.look.inside.patch));
    h.key("cmd+shift+z");
    go(&mut h, &mut face, 100);
    assert!(!has(&face, "chorus"));
    // Knobs that turn elsewhere meanwhile are no steps.
    face.owner.look.knobs[3] = 0.4;
    go(&mut h, &mut face, 100);
    h.click_on("As it came");
    go(&mut h, &mut face, 100);
    assert!(Arc::ptr_eq(&stock, &face.owner.look.inside.patch));
    h.click_on("Undo");
    go(&mut h, &mut face, 100);
    assert!(!has(&face, "chorus"));
    h.click_on("Undo");
    go(&mut h, &mut face, 100);
    assert!(has(&face, "chorus") && face.owner.look.knobs[3] == 0.4);
}

#[test]
fn a_new_knob_gets_a_spare_one() {
    let (mut h, mut face) = open_inside();
    let kind = Kind::new("prism", 48_000.0).unwrap();
    let at = head(&h, "lfo 2");
    h.click(at);
    go(&mut h, &mut face, 50);
    h.key("delete");
    go(&mut h, &mut face, 100);
    // Nothing is in there now.
    let at = h.find("amp.lfo").unwrap().center();
    h.move_to(at);
    go(&mut h, &mut face, 50);
    h.key("p");
    go(&mut h, &mut face, 700);
    let inside = face.owner.look.inside.clone();
    let name = inside.spares[0].clone().expect("a spare knob");
    assert!(inside.spares[1..].iter().all(Option::is_none));
    face.owner.told.clear();
    // Turned elsewhere, it moves on the panel, and nobody is told again.
    face.owner.look.knobs[kind.knobs.len()] = 1.0;
    go(&mut h, &mut face, 100);
    let spec = innards_song::param_specs(&inside.patch).into_iter().find(|s| s.name == name).unwrap();
    assert_eq!(face.device().unwrap().params[&name], spec.max);
    assert!(face.owner.told.is_empty(), "{:?}", face.owner.told);
    // Back to nobody.
    h.click_on("Spare knobs 1/16");
    go(&mut h, &mut face, 300);
    h.click_on(&format!("1  {name}"));
    go(&mut h, &mut face, 300);
    assert!(face.owner.look.inside.spares.iter().all(Option::is_none));
    h.key("escape");
    go(&mut h, &mut face, 300);
}

#[test]
fn another_wiring_from_elsewhere_is_shown() {
    let (mut h, mut face) = open_inside();
    let at = head(&h, "chorus");
    h.double_click(at);
    go(&mut h, &mut face, 600);
    let old = face.owner.look.inside.clone();
    let mut p = (*old.patch).clone();
    let id = p.nodes.iter().find(|n| n.label == "chorus").unwrap().id;
    p.remove_healing(&[id]);
    face.owner.look.inside = Arc::new(Inside { patch: Arc::new(p), ..(*old).clone() });
    go(&mut h, &mut face, 600);
    // There is no such place any more.
    assert!(matches!(face.place(), Place::Patch { path, .. } if path.is_empty()), "{:?}", face.place());
    assert!(h.find("chorus").is_none());
    assert!(face.owner.told.is_empty(), "{:?}", face.owner.told);
}

/// `cargo test -p innards-plugin --test face -- --ignored` leaves pictures.
#[test]
#[ignore]
fn pictures_inside() {
    let to = std::env::temp_dir().join("innards-face");
    std::fs::create_dir_all(&to).unwrap();
    let (mut h, mut face) = open_inside();
    let at = head(&h, "lfo 2");
    h.click(at);
    go(&mut h, &mut face, 50);
    h.key("delete");
    go(&mut h, &mut face, 100);
    let at = h.find("amp.lfo").unwrap().center();
    h.move_to(at);
    go(&mut h, &mut face, 50);
    h.key("p");
    face.owner.notes.extend([48u8, 60, 63, 67].map(|k| ([0x90, k, 100], 3)));
    go(&mut h, &mut face, 900);
    h.screenshot(&to.join("inside.png")).unwrap();
    h.click_on("Spare knobs 1/16");
    go(&mut h, &mut face, 300);
    h.screenshot(&to.join("spares.png")).unwrap();
    h.key("escape");
    go(&mut h, &mut face, 100);
    h.resize(700, 480);
    go(&mut h, &mut face, 200);
    h.screenshot(&to.join("small.png")).unwrap();
}
