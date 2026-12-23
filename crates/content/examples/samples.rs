//! Table of factory samples: `cargo run -p innards-content --example samples
//! [part of the name] [folder for WAV files]`.

use std::time::Instant;

use innards_content::factory::{self, measure};

fn main() {
    let mut args = std::env::args().skip(1);
    let want = args.next().unwrap_or_default();
    let folder = args.next().map(std::path::PathBuf::from);
    println!("{:>126}", "sub bass  low  mid pres high  air");
    for r in factory::recipes().filter(|r| r.name.contains(&want)) {
        let t = Instant::now();
        let s = (r.make)();
        let ms = t.elapsed().as_secs_f32() * 1000.0;
        println!("{} | {ms:>4.0} ms", measure::line(r.name, &measure::facts(&s)));
        if let Some(f) = &folder {
            let path = f.join(format!("{}.wav", r.name.replace('/', "_")));
            if let Err(e) = s.save_wav(&path) {
                eprintln!("{}: {e}", path.display());
            }
        }
    }
}
