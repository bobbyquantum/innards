//! What one singer costs: `cargo run --release -p innards-dsp --example bench_singer`
use innards_dsp::singer::{preset, sing};
use std::time::Instant;

fn main() {
    let notes: Vec<(f64, f64, f32, &str)> =
        (0..12).map(|i| (0.2 + i as f64 * 0.5, 0.5, 57.0 + (i % 5) as f32, ["stay", "with", "me", "to-", "night"][i % 5])).collect();
    for name in ["Milo", "Ada", "Rook"] {
        let mut best = f64::MAX;
        for _ in 0..10 {
            let t = Instant::now();
            let x = sing(&notes, preset(name).expect("exists"), 48_000.0);
            best = best.min(t.elapsed().as_secs_f64() / (x.len() as f64 / 48_000.0));
        }
        println!("{name}: {:.2}% of a core", best * 100.0);
    }
}
