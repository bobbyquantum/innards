//! Long sessions and odd circumstances: nothing may grow without end, and no
//! window is too small.

use innards_song::{MASTER, PPQ};
use innards_ui::Headless;

use crate::library::Library;
use crate::{Desk, Dock, Place, Shell, fixture};

/// One way to every kind of place in the fixture.
fn ways(desk: &Desk) -> Vec<Vec<Place>> {
    let (synth, audio) = (&desk.p.tracks[0], &desk.p.tracks[3]);
    let (device, fx) = (synth.instrument.as_ref().unwrap(), &synth.inserts[0]);
    let board = fx.patch.nodes.iter().find(|n| n.label == "board left").unwrap().id;
    vec![
        vec![],
        vec![Place::Mixer],
        vec![Place::Clip(synth.clips[0].id)],
        vec![Place::Clip(audio.clips[0].id), Place::Sample("hats".into())],
        vec![Place::Track(synth.id), Place::Patch { device: device.id, path: vec![] }],
        vec![Place::Circuit { device: fx.id, path: vec![], node: board }],
    ]
}

#[test]
fn no_window_is_too_small_or_too_big() {
    let mut desk = Desk::offline();
    let mut p = fixture::song();
    p.loop_on = true;
    desk.open(p, None);
    let ways = ways(&desk);
    let mut shell = Shell::new(desk);
    shell.desk.toggle_play();
    let sizes = [(0, 0), (1, 1), (3000, 30), (30, 2000), (200, 150), (400, 300), (960, 600), (5120, 2880)];
    for scale in [1.0, 1.25, 3.0] {
        let mut h = Headless::new(1200, 760, scale).unwrap();
        for (way, dock) in ways.iter().zip([Dock::Devices, Dock::Clip, Dock::Mixer].into_iter().cycle()) {
            shell.desk.dock = dock;
            shell.desk.go(way.clone());
            for (w, height) in sizes {
                h.resize(w, height);
                for i in 0..4 {
                    shell.desk.run(1.0 / 60.0);
                    h.move_to([w as f32 * 0.3 * i as f32, height as f32 * 0.3 * i as f32]).frame(&mut shell);
                }
            }
        }
        shell.desk.go([]);
        shell.desk.surface_to(0);
        for (w, height) in sizes {
            h.resize(w, height);
            h.wait(50).frame(&mut shell);
        }
    }
}

#[test]
fn odd_settings_are_ignored() {
    let dir = std::env::temp_dir().join(format!("innards-odd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let names = ["count-in.txt", "recent.txt", "first-steps.txt", "favourites.txt", "pictures.txt", "patch-hints"];
    for rubbish in [&b""[..], b"-1", b"99999999999999999999", b"\xff\xfe\x00\x80", b"NaN", "ß\n\n/\u{0}".as_bytes()] {
        for n in names {
            std::fs::write(dir.join(n), rubbish).unwrap();
        }
        let mut shell = Shell::new(Desk::offline_at(Library::at(&dir)));
        let mut h = Headless::new(1200, 760, 1.0).unwrap();
        h.wait(200).frame(&mut shell);
        shell.desk.open(fixture::song(), None);
        h.wait(200).frame(&mut shell);
        assert!(shell.desk.count_in() <= 2);
    }
    // And a library that is a file.
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::write(&dir, "").unwrap();
    let mut shell = Shell::new(Desk::offline_at(Library::at(&dir.join("library"))));
    let mut h = Headless::new(1200, 760, 1.0).unwrap();
    shell.desk.open(fixture::song(), None);
    shell.desk.rename("x");
    shell.desk.autosave_now();
    shell.desk.finish_copy();
    shell.desk.tick(0.01);
    assert!(shell.desk.notices.iter().any(|n| n.bad), "nobody was told");
    h.wait(200).frame(&mut shell);
    std::fs::remove_file(&dir).unwrap();
}

/// Memory of this process in megabytes, and its threads.
fn load() -> (f64, usize) {
    let out = |args: &[&str]| {
        let o = std::process::Command::new("ps").args(args).arg(std::process::id().to_string()).output().unwrap();
        String::from_utf8_lossy(&o.stdout).to_string()
    };
    let kb: f64 = out(&["-o", "rss=", "-p"]).trim().parse().unwrap_or(0.0);
    (kb / 1024.0, out(&["-M", "-p"]).lines().count().saturating_sub(1))
}

/// An hour of a loop, with the interface at a few frames a second.
#[test]
#[ignore = "takes minutes; run it alone to see what grows"]
fn an_hour_in_a_loop() {
    let mut desk = Desk::offline();
    let mut p = fixture::song();
    (p.loop_on, p.loop_range) = (true, (0, 8 * PPQ));
    desk.open(p, None);
    let ways = ways(&desk);
    let mut shell = Shell::new(desk);
    let mut h = Headless::new(1200, 760, 1.0).unwrap();
    shell.desk.toggle_play();
    for minute in 0..60 {
        shell.desk.go(ways[minute % ways.len()].clone());
        let began = std::time::Instant::now();
        for _ in 0..120 {
            shell.desk.run(0.5);
            h.frame(&mut shell);
        }
        assert!(shell.desk.playing());
        println!("minute {minute}: {:?} MB and threads, {:.2} s", load(), began.elapsed().as_secs_f32());
    }
}

#[test]
#[ignore = "takes minutes; run it alone to see what grows"]
fn two_hundred_songs() {
    let mut shell = Shell::new(Desk::offline());
    let mut h = Headless::new(1200, 760, 1.0).unwrap();
    let songs = innards_content::songs::SONGS;
    for i in 0..200 {
        let began = std::time::Instant::now();
        if i % 10 == 9 {
            shell.desk.open_demo(&songs[i / 10 % songs.len()], true);
        } else {
            shell.desk.open(fixture::song(), None);
            shell.desk.toggle_play();
        }
        shell.desk.finish_jobs();
        let bad: Vec<_> = shell.desk.p.devices().filter_map(|d| shell.desk.studio.error(d.id)).collect();
        assert!(bad.is_empty(), "song {i}: {bad:?}");
        shell.desk.go([Place::Track(shell.desk.p.tracks[0].id)]);
        for _ in 0..10 {
            shell.desk.run(0.05);
            h.frame(&mut shell);
        }
        assert!(shell.desk.p.track(MASTER).is_some());
        if i % 10 == 9 {
            println!("song {i}: {:?} MB and threads, {:.2} s", load(), began.elapsed().as_secs_f32());
        }
    }
}
