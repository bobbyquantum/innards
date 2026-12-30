//! The front panel, without a window.

use std::sync::Arc;

use innards_plugin::face::{Face, Nobody};
use innards_plugin::player::Kind;
use innards_ui::{Headless, vec2};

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
