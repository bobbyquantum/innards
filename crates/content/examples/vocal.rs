//! Sing lines of lyrics through a stock device, one WAV per line.
//!
//! `cargo run --release -p innards-content --example vocal -- OUT_DIR LINES.txt DEVICE PRESET CENTRE [beat=0.42] [knob=value …]`
//!
//! LINES has one line of lyrics per line. Each syllable gets a note of a
//! simple stepwise tune around the key CENTRE. An empty PRESET (`""`) is the
//! default. The device `dry` with a voice as PRESET (`dry Milo`) is the bare
//! singer kernel, for comparison. More arguments build an arrangement:
//! `fx=DEVICE:PRESET` puts an effect on the voice, `with=DEVICE:PRESET:DB:STEPS,STEPS…`
//! adds a second track singing the same words that many semitones away, or
//! no words with `:wordless` at the end.

use innards_content::Composer;
use innards_dsp::singer;
use innards_song::{Note, RenderOptions, Rendered, render};

/// Steps around the centre, in semitones of a major scale.
const TUNE: [i32; 12] = [-2, 0, 2, 2, 5, 3, 2, 0, 2, 0, -2, -3];

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, lines, device, preset, centre, rest @ ..] = &args[..] else {
        return Err("usage: vocal OUT_DIR LINES.txt DEVICE PRESET CENTRE [beat=seconds] [knob=value …]".into());
    };
    let centre: i32 = centre.parse().map_err(|_| "CENTRE is a key number")?;
    let mut knobs: Vec<(&str, f32)> =
        rest.iter().filter_map(|a| a.split_once('=')).filter_map(|(k, v)| Some((k, v.parse().ok()?))).collect();
    let beat = knobs.iter().position(|k| k.0 == "beat").map_or(0.42, |i| knobs.remove(i).1 as f64);
    let text = std::fs::read_to_string(lines).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    for (i, line) in text.lines().filter(|l| !l.trim().is_empty()).enumerate() {
        let words = singer::split_line(line);
        let last = words.len().saturating_sub(1);
        // (beat, length, key, lyric); a beat before and a long last note.
        let notes: Vec<(f64, f64, u8, &str)> = words
            .iter()
            .enumerate()
            .map(|(k, w)| {
                let step = if k == last { 0 } else { TUNE[k % TUNE.len()] };
                (1.0 + k as f64, if k == last { 2.0 } else { 1.0 }, (centre + step).clamp(0, 127) as u8, w.as_str())
            })
            .collect();
        let out = if device == "dry" {
            let who = singer::preset(preset).ok_or("no such voice")?;
            let timed: Vec<_> = notes.iter().map(|n| (n.0 * beat, n.1 * beat, n.2 as f32, n.3)).collect();
            let x = singer::sing_with(&timed, who, 48_000.0, &knobs, 1);
            Rendered { sample_rate: 48_000.0, left: x.clone(), right: x, stems: Vec::new(), errors: Vec::new(), took: 0.0 }
        } else {
            let mut s = Composer::new("vocal", 60.0 / beat, "C", "major");
            let t = s.synth("Voice", device, preset, 0.9);
            s.tweak(t, &knobs);
            for fx in rest.iter().filter_map(|a| a.strip_prefix("fx=")) {
                let (device, preset) = fx.split_once(':').unwrap_or((fx, ""));
                s.fx(t, device, preset);
            }
            let bars = ((last + 4) as f64 / 4.0).ceil();
            for (k, extra) in rest.iter().filter_map(|a| a.strip_prefix("with=")).enumerate() {
                let mut part = extra.split(':');
                let mut next = || part.next().unwrap_or("");
                let (device, preset, gain, steps, wordless) = (next(), next(), next(), next(), next() == "wordless");
                let track = s.synth(&format!("With {k}"), device, preset, 0.6);
                s.mix(track, gain.parse().unwrap_or(0.0), 0.0);
                let steps: Vec<i32> = steps.split(',').filter_map(|x| x.parse().ok()).collect();
                let chords = notes
                    .iter()
                    .flat_map(|n| steps.iter().map(move |d| (n, d)))
                    .map(|(n, d)| Note::new(n.0, n.1, (n.2 as i32 + d).clamp(0, 127) as u8, 0.8).lyric(if wordless { "" } else { n.3 }))
                    .collect();
                s.clip(track, 0.0, bars, line, bars, chords);
            }
            let notes = notes.iter().map(|n| Note::new(n.0, n.1, n.2, 0.8).lyric(n.3)).collect();
            s.clip(t, 0.0, bars, line, bars, notes);
            let song = s.finish();
            // `save=FOLDER` keeps the first line as a project to open.
            if let Some(to) = rest.iter().find_map(|a| a.strip_prefix("save=")).filter(|_| i == 0) {
                innards_song::file::save(&song, std::path::Path::new(to))?;
            }
            render(&song, &RenderOptions { tail: 1.5, helpers: 0, ..Default::default() }, |_| true)
        };
        if let Some((_, why)) = out.errors.first() {
            return Err(why.clone());
        }
        out.save_wav(&std::path::Path::new(dir).join(format!("{i:02}.wav")))?;
    }
    Ok(())
}
