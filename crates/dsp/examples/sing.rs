//! Render lyrics to a WAV file: a quick way to try the singer.
//!
//! `cargo run -p innards-dsp --example sing -- out.wav Milo 0.45 "60 hel- 62 lo 64 world 64 -" port=value…`
//!
//! The third argument is the length of a note in seconds; `/2` after a note
//! number halves it, `*2` doubles it, and `.` is a rest.

use innards_dsp::singer::{assign, preset, sing_with};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [out, voice, beat, score, rest @ ..] = args.as_slice() else {
        eprintln!("usage: sing out.wav voice beat \"note lyric note lyric …\" [port=value …]");
        std::process::exit(2);
    };
    let Some(p) = preset(voice) else {
        eprintln!("no voice called {voice}");
        std::process::exit(2);
    };
    let beat: f64 = beat.parse().expect("beat in seconds");
    let mut words = score.split_whitespace();
    let mut notes = Vec::new();
    let mut at = 0.3;
    while let Some(w) = words.next() {
        let (num, len) = match (w.split_once('/'), w.split_once('*')) {
            (Some((a, b)), _) => (a, beat / b.parse::<f64>().expect("length")),
            (_, Some((a, b))) => (a, beat * b.parse::<f64>().expect("length")),
            _ => (w, beat),
        };
        if num != "." {
            let mut lyric = words.next().unwrap_or("-").to_string();
            while lyric.starts_with('[') && !lyric.ends_with(']') {
                let Some(more) = words.next() else { break };
                lyric = format!("{lyric} {more}");
            }
            notes.push((at, len, num.parse::<f32>().expect("note"), lyric));
        }
        at += len;
    }
    let notes: Vec<(f64, f64, f32, &str)> = notes.iter().map(|n| (n.0, n.1, n.2, n.3.as_str())).collect();
    for (n, s) in notes.iter().zip(assign(&notes.iter().map(|n| n.3).collect::<Vec<_>>())) {
        eprint!("{:.0} {s} | ", n.2);
    }
    eprintln!();
    let ports: Vec<(&str, f32)> = rest
        .iter()
        .filter_map(|a| a.split_once('='))
        .filter_map(|(k, v)| Some((k, v.parse().ok()?)))
        .collect();
    let audio = sing_with(&notes, p, 48_000.0, &ports, 1);
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(out, spec).expect("output file");
    for x in audio {
        w.write_sample((x.clamp(-1.0, 1.0) * 32767.0) as i16).expect("write");
    }
    w.finalize().expect("write");
}
