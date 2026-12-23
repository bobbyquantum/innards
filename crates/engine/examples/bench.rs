//! How much of a core does a patch cost?
use innards_engine::library::{Library, Variant, demo_instrument};
use innards_engine::*;
use std::time::Instant;

fn main() {
    let lib = Library::new();
    for (name, v) in [("fm classic", Variant::Classic), ("fm feedback", Variant::Feedback)] {
        let p = demo_instrument(&lib, v);
        let (h, mut e) = Host::new(&p, CompileOptions::new(48_000.0, 1), VoiceMode::poly(8)).unwrap();
        for k in 0..8 {
            h.send(Event::on(48 + k * 3, 0.8));
        }
        let (mut l, mut r) = (vec![0.0; 512], vec![0.0; 512]);
        let t = Instant::now();
        let blocks = 2000;
        for _ in 0..blocks {
            e.process(&Clock::default(), &[], &[], &mut [&mut l, &mut r]);
        }
        let audio = blocks as f64 * 512.0 / 48_000.0;
        println!(
            "{name}: {} instructions, {} loops, 8 voices: {:.2}% of a core",
            h.info().instructions,
            h.info().loops,
            t.elapsed().as_secs_f64() / audio * 100.0
        );
    }
}
