//! Songs in other programs rely on this. What is in `tests/old` was written by
//! versions that are out there: later ones have to understand it. So these
//! files never change, there are only more of them.

use std::path::PathBuf;
use std::sync::Arc;

use innards_engine::file;
use innards_plugin::player::{Desk, Inside, Kind};
use innards_plugin::vst3::{ID, offers};

fn old(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/old").join(name)
}

fn open() -> Desk {
    Desk::new(Arc::new(Kind::new("prism", 48_000.0).unwrap()))
}

/// How the instruments are found again. On Windows the first half of an ID has
/// its bytes in another order, as in all of its own.
fn ids() -> String {
    let order = if cfg!(windows) { [3, 2, 1, 0, 5, 4, 7, 6] } else { [0, 1, 2, 3, 4, 5, 6, 7] };
    let id = |o: &innards_plugin::vst3::Offer| order.into_iter().chain(8..16).map(|i| format!("{:02x}", o.id[i] as u8)).collect::<String>();
    offers().iter().map(|o| format!("{} {}\n", id(o), o.device)).collect()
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
fn so_are_all_others() {
    let now = ids();
    for line in std::fs::read_to_string(old("0.9.5 ids.txt")).unwrap().lines() {
        assert!(now.lines().any(|n| n == line), "this instrument is gone or has another id: {line}");
    }
}

/// Of every instrument, as [`knobs`] has it.
fn all_knobs() -> String {
    let of = |o: &innards_plugin::vst3::Offer| {
        let d = Desk::new(Arc::new(Kind::new(o.device, 48_000.0).unwrap()));
        knobs(&d).iter().map(|k| format!("{} | {k}\n", o.device)).collect::<String>()
    };
    offers().iter().map(of).collect()
}

#[test]
fn automation_turns_the_same_knobs_of_all_others() {
    let now = all_knobs();
    let now: std::collections::HashSet<&str> = now.lines().collect();
    for line in std::fs::read_to_string(old("0.9.5 all knobs.txt")).unwrap().lines() {
        assert!(now.contains(line), "this knob is gone or turns differently: {line}");
    }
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

/// The wiring of every instrument, in one number each.
fn wirings() -> String {
    let number = |text: &str| text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    offers().iter().map(|o| format!("{:016x} {}\n", number(&file::save(&innards_devices::patch(o.device).unwrap())), o.device)).collect()
}

/// The same for all others. If every one of them is different, only the way in
/// which wirings are written has changed; then keep new numbers. On a Mac only,
/// where these come from: the last digit of a sine is another one elsewhere.
#[cfg(target_os = "macos")]
#[test]
fn nor_has_the_wiring_of_others_changed() {
    let now = wirings();
    for line in std::fs::read_to_string(old("0.9.5 wirings.txt")).unwrap().lines() {
        assert!(now.lines().any(|n| n == line), "songs that didn't change this instrument will sound different: {line}");
    }
}

/// For a new version that saves something new, under its own name.
#[test]
#[ignore = "writes files"]
fn keep() {
    let v = env!("CARGO_PKG_VERSION");
    std::fs::create_dir_all(old("")).unwrap();
    for (name, data) in [("ids.txt", ids().into_bytes()), ("wirings.txt", wirings().into_bytes()), ("all knobs.txt", all_knobs().into_bytes()), ("knobs.txt", (knobs(&open()).join("\n") + "\n").into_bytes()), ("song.bin", used().save()), ("wiring.ron", file::save(&open().kind.patch).into_bytes())] {
        let to = old(&format!("{v} {name}"));
        if to.exists() {
            eprintln!("{} is there already, and stays as it is", to.display());
            continue;
        }
        std::fs::write(to, data).unwrap();
    }
}
