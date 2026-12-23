//! The demo songs, saved, opened and exported.

use innards_content::{factory, songs::SONGS};
use innards_song::{Project, RenderOptions, Studio, file, render};

#[test]
fn songs_are_the_same_after_saving() {
    let dir = std::env::temp_dir().join(format!("innards-files-{}", std::process::id()));
    for s in SONGS {
        let p = (s.build)();
        let text = file::to_text(&p).expect("text");
        let (one, two) = (dir.join(s.id), dir.join("again"));
        file::save(&p, &one).expect("saved");
        let q = file::load(&one, factory::get).expect("opened");
        assert!(q.missing.is_empty(), "{}: {:?}", s.id, q.missing);
        assert_eq!(text, file::to_text(&q).expect("text"), "{}", s.id);
        file::save(&q, &two).expect("saved");
        let bytes = |d: &std::path::Path| std::fs::read(d.join("project.ron")).expect("there");
        assert!(bytes(&one) == bytes(&two), "{}", s.id);
        // And it sounds the same.
        let bar = p.bar();
        let o = RenderOptions { range: Some((8 * bar, 9 * bar)), tail: 0.0, ..Default::default() };
        let (a, b) = (render(&p, &o, |_| true), render(&q, &o, |_| true));
        assert!(a.left == b.left && a.right == b.right, "{}", s.id);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// From the speakers, in buffers like those of a sound card.
fn live(p: &Project, seconds: f32, rate: f32) -> Vec<f32> {
    let (mut s, mut a) = Studio::new(rate, 2);
    let mut p = p.clone();
    p.loop_on = false;
    s.sync(&p);
    s.play();
    let skip = s.latency();
    let mut out = Vec::new();
    while out.len() < (seconds * rate) as usize + skip {
        let (mut l, mut r) = ([0.0; 512], [0.0; 512]);
        a.process(&mut l, &mut r);
        out.extend(l);
    }
    out.split_off(skip)
}

#[test]
fn what_is_exported_is_what_plays() {
    for s in SONGS {
        let p = (s.build)();
        for rate in [44_100.0, 48_000.0] {
            let to = p.tempo_map().tick(4.0) as i64;
            let r = render(&p, &RenderOptions { range: Some((0, to)), tail: 0.0, sample_rate: rate, ..Default::default() }, |_| true);
            assert!((r.seconds() - 4.0).abs() < 0.01, "{}: {}", s.id, r.seconds());
            let heard = live(&p, 3.9, rate);
            let worst = heard.iter().zip(&r.left).take((3.9 * rate) as usize).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
            assert!(worst < 1e-3, "{} at {rate}: {worst}", s.id);
        }
    }
}
