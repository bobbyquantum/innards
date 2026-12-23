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

/// Loudness in dB below 150 Hz, from there to 600, to 2400 and to 9600 Hz.
/// The borders are soft, so that a tone near one of them counts the same at every rate.
fn bands(x: &[f32], sample_rate: f32) -> [f32; 4] {
    let mut rest = x.to_vec();
    [150.0, 600.0, 2400.0, 9600.0].map(|hz: f32| {
        let k = 1.0 - (-std::f32::consts::TAU * hz / sample_rate).exp();
        let (mut a, mut b, mut sum) = (0.0, 0.0, 0.0);
        for x in &mut rest {
            a += k * (*x - a);
            b += k * (a - b);
            *x -= b;
            sum += b * b;
        }
        10.0 * (sum / x.len() as f32 + 1e-12).log10()
    })
}

/// Weak devices play in a browser at 32 kHz. Every song has to sound the same
/// there, but for the highest treble.
#[test]
fn songs_keep_their_sound_at_a_lower_rate() {
    for song in SONGS {
        let p = (song.build)();
        let map = p.tempo_map();
        // From the middle, where most of them are full.
        let middle = map.seconds(p.end() as f64) / 2.0;
        let range = Some((map.tick(middle) as i64, map.tick(middle + 3.0) as i64));
        let measure = |sample_rate: f32| {
            let r = render(&p, &RenderOptions { sample_rate, range, tail: 0.0, ..Default::default() }, |_| true);
            assert!(r.errors.is_empty(), "{}: {:?}", song.id, r.errors);
            bands(&r.left, sample_rate)
        };
        let (full, light) = (measure(48_000.0), measure(32_000.0));
        for (a, b) in full.iter().zip(&light) {
            assert!(*a < -60.0 || (a - b).abs() < 2.0, "{}: {full:.1?} dB, at 32 kHz {light:.1?} dB", song.id);
        }
    }
}
