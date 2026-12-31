//! Songs in other programs rely on this. What is in `tests/old` was written by
//! versions that are out there: later ones have to understand it. So these
//! files never change, there are only more of them.

use std::path::PathBuf;
use std::sync::Arc;

use innards_engine::file;
use innards_plugin::player::{Desk, Inside, Kind};
use innards_plugin::vst3::ID;

fn old(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/old").join(name)
}

fn open() -> Desk {
    Desk::new(Arc::new(Kind::new("prism", 48_000.0).unwrap()))
}

/// Everything that automation needs to mean the same: the number of a knob,
/// and what the way from 0 to 1 is on it.
fn knobs(d: &Desk) -> Vec<String> {
    let on_the_way = |s: &innards_engine::ParamSpec| [0.0, 0.25, 0.5, 0.75, 1.0].map(|x| format!("{:.4}", s.from_unit(x))).join(" ");
    d.kind.knobs.iter().map(|k| format!("{:08x} | {} | {} | {}", k.id, k.spec.name, on_the_way(&k.spec), k.spec.choices.join(", "))).collect()
}

/// As somebody would leave it: a part less, a preset, a knob turned.
fn used() -> Desk {
    let mut d = open();
    assert!(d.load_preset(3));
    let mut p = (*d.kind.patch).clone();
    let gone = p.nodes.iter().find(|n| n.label == "chorus").expect("a chorus").id;
    p.remove_node(gone);
    let mut spares = d.inside().spares.clone();
    spares[2] = Some("cutoff".into());
    let new = Inside { patch: Arc::new(p), spares, ..(**d.inside()).clone() };
    assert!(d.rewire(Arc::new(new), None));
    let cutoff = d.knob("cutoff").unwrap();
    d.panel.turn(cutoff, 440.0, 0);
    d
}

#[test]
fn it_is_found_again() {
    assert_eq!(ID, vst3::uid(0x0ADB_8723, 0xFB04_454F, 0x870E_2E19, 0xDD99_CE2D));
}

#[test]
fn automation_turns_the_same_knobs() {
    let now = knobs(&open());
    let then = std::fs::read_to_string(old("0.9.5 knobs.txt")).unwrap();
    for line in then.lines() {
        assert!(now.iter().any(|n| n == line), "this knob is gone or turns differently: {line}");
    }
}

#[test]
fn a_song_from_then_opens() {
    let mut d = open();
    d.restore(&std::fs::read(old("0.9.5 song.bin")).unwrap()).unwrap();
    assert!(d.trouble.is_none(), "{:?}", d.trouble);
    assert!(d.inside().patch.nodes.iter().all(|n| n.label != "chorus") && d.inside().patch.nodes.len() > 5);
    assert_eq!(d.inside().spares[2].as_deref(), Some("cutoff"));
    assert!((d.panel.value(d.knob("cutoff").unwrap()) - 440.0).abs() < 0.01);
    assert_eq!(d.preset_number(), Some(3));
    assert!(d.start(48_000.0).is_ok());
}

/// If this fails on purpose: songs only say which innards they are from. For
/// those from before the change, `Desk::restore` has to bring back the wiring
/// of that time, or they sound different from one day to the next.
#[test]
fn the_wiring_that_songs_leave_out_is_still_that_one() {
    let then = file::load(&std::fs::read_to_string(old("0.9.5 wiring.ron")).unwrap()).unwrap();
    // Both written by the same program: how it writes may change.
    assert!(file::save(&then) == file::save(&open().kind.patch));
}

/// For a new version that saves something new, under its own name.
#[test]
#[ignore = "writes files"]
fn keep() {
    let v = env!("CARGO_PKG_VERSION");
    std::fs::create_dir_all(old("")).unwrap();
    for (name, data) in [("knobs.txt", (knobs(&open()).join("\n") + "\n").into_bytes()), ("song.bin", used().save()), ("wiring.ron", file::save(&open().kind.patch).into_bytes())] {
        let to = old(&format!("{v} {name}"));
        assert!(!to.exists(), "{} is there already, and stays as it is", to.display());
        std::fs::write(to, data).unwrap();
    }
}
