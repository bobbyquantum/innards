//! Render a demo song and report on it.
//!
//! `cargo run --release -p innards-content --example song -- ID OUT_DIR [from_bar to_bar]`
//! writes `ID.wav` and `ID.png` (spectrogram) and prints loudness, balance
//! and per-track levels for every section. Without arguments: lists songs.

use innards_content::{report, songs};
use innards_song::{RenderOptions, render};

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [id, dir, range @ ..] = &args[..] else {
        for s in songs::SONGS {
            println!("{:<14} {} — {}", s.id, s.title, s.style);
        }
        return Ok(());
    };
    let s = songs::find(id).ok_or("no such song")?;
    let p = (s.build)();
    let bar = p.bar();
    let range = match range {
        [a, b] => {
            let n = |s: &String| s.parse::<f64>().map(|x| (x * bar as f64) as i64).map_err(|e| e.to_string());
            Some((n(a)?, n(b)?))
        }
        _ => None,
    };
    let r = render(&p, &RenderOptions { stems: true, range, ..Default::default() }, |_| true);
    let dir = std::path::Path::new(dir);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    r.save_wav(&dir.join(format!("{id}.wav")))?;
    report::spectrogram(&p, &r, &dir.join(format!("{id}.png")))?;
    print!("{}", report::describe(&p, &r));
    Ok(())
}
