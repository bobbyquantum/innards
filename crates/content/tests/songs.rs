//! Every demo song, in short excerpts so that it stays quick.
//! The full measurements are made by `--example song`.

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
