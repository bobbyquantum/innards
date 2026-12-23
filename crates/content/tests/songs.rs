//! Every demo song, in short excerpts so that it stays quick.
//! The full measurements are made by `--example song`.

use innards_content::report;
use innards_content::songs::SONGS;
use innards_song::{RenderOptions, render};

#[test]
fn songs_are_listed_properly() {
    let mut seen = std::collections::HashSet::new();
    for s in SONGS {
        assert!(seen.insert(s.id), "{} is listed twice", s.id);
        assert!(!s.title.is_empty() && !s.style.is_empty() && s.blurb.len() > 20, "{}", s.id);
        assert!((0.0..=1.0).contains(&s.hue), "{}", s.id);
        assert!(!(s.build)().markers.is_empty(), "{} has no section markers", s.id);
    }
}

#[test]
fn songs_play() {
    for s in SONGS {
        let p = (s.build)();
        let (bar, end) = (p.bar(), p.end());
        // Two bars after the start, in the middle and before the end.
        for from in [0, end / 2 / bar * bar, (end - 2 * bar) / bar * bar] {
            let options = RenderOptions { range: Some((from, from + 2 * bar)), tail: 0.2, ..Default::default() };
            let r = render(&p, &options, |_| true);
            let peak = r.left.iter().chain(&r.right).fold(0.0f32, |a, x| a.max(x.abs()));
            assert!(peak.is_finite() && peak > 1e-3, "{} is silent at {from}", s.id);
            assert!(peak <= 1.0, "{} clips at {from}: {peak}", s.id);
        }
    }
}

/// Weak devices play in a browser at 32 kHz. Below 10 kHz every song has to
/// sound the same there.
#[test]
fn songs_keep_their_sound_at_a_lower_rate() {
    for song in SONGS {
        let p = (song.build)();
        let map = p.tempo_map();
        // From the middle, where most of them are full.
        let middle = map.seconds(p.end() as f64) / 2.0;
        let range = Some((map.tick(middle) as i64, map.tick(middle + 3.0) as i64));
        let bands = |sample_rate: f32| {
            let r = render(&p, &RenderOptions { sample_rate, range, tail: 0.0, ..Default::default() }, |_| true);
            assert!(r.errors.is_empty(), "{}: {:?}", song.id, r.errors);
            let [sub, bass, rest @ ..] = report::bands(&r.left, sample_rate);
            // The border between these is too fine for the shorter window.
            let low = 10.0 * (10f32.powf(sub / 10.0) + 10f32.powf(bass / 10.0)).log10();
            [low, rest[0], rest[1], rest[2], rest[3]]
        };
        let (full, light) = (bands(48_000.0), bands(32_000.0));
        for ((a, b), name) in full.iter().zip(&light).zip(["low", "lowmid", "mid", "presence", "high"]) {
            // Hiss fills what room there is.
            let near = if name == "high" { 3.0 } else { 2.0 };
            assert!(*a < -60.0 || (a - b).abs() < near, "{} {name}: {a:.1} dB, at 32 kHz {b:.1} dB", song.id);
        }
    }
}
