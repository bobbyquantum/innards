//! Cost of the mixer itself, and what helper threads buy:
//! 32 tracks of FM into 4 buses.
use innards_engine::library::{Library, Variant, demo_instrument};
use innards_song::*;

fn main() {
    let lib = Library::new();
    let patch = demo_instrument(&lib, Variant::Classic);
    let mut p = Project::new("load", 120.0);
    let buses: Vec<u64> = (0..4).map(|i| p.add_track(&format!("bus {i}"), TrackKind::Bus, 0.0)).collect();
    for i in 0..32 {
        let t = p.add_track("t", TrackKind::Instrument, 0.0);
        p.set_instrument(t, &patch);
        let notes = (0..32).map(|k| Note::new(k as f64 * 0.5, 0.45, 48 + ((k * 5 + i) % 24) as u8, 0.5)).collect();
        p.add_notes(t, 0, beats(16.0), "n", notes);
        let tr = p.track_mut(t).unwrap();
        tr.output = Some(buses[i as usize % 4]);
        tr.strip.gain_db = -20.0;
    }
    for helpers in [0, 1, 3, 5] {
        let r = render(&p, &RenderOptions { helpers, ..Default::default() }, |_| true);
        println!("{helpers} helpers: {:.0}× real time ({:.1}% load)", r.seconds() / r.took, r.took / r.seconds() * 100.0);
    }
}
