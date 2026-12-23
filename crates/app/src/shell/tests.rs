//! The frame, start screen and browser, used the way a person would.

use innards_ui::{App, Headless, Rect, Vec2};

use super::Shell;
use crate::desk::{Desk, Dock, Place};
use crate::fixture;

/// A library nobody else uses.
fn library(name: &str, recent: usize) -> crate::library::Library {
    let dir = std::env::temp_dir().join(format!("innards-shell-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    fixture::library(&dir, recent)
}

fn home(name: &str, recent: usize) -> (Shell, Headless) {
    let mut desk = Desk::offline();
    desk.library = library(name, recent);
    let mut shell = Shell::new(desk);
    shell.show_demos(fixture::demos(5));
    let mut h = Headless::new(1440, 900, 1.0).expect("headless");
    h.wait(300).frame(&mut shell);
    (shell, h)
}

fn at(h: &Headless, name: &str) -> Rect {
    h.find(name).unwrap_or_else(|| panic!("no `{name}`"))
}

/// Frames until a song has been built and shown.
fn arrive(shell: &mut Shell, h: &mut Headless) {
    for _ in 0..500 {
        h.wait(30).frame(shell);
        if shell.desk.opening().is_none() && shell.desk.wishes.is_empty() {
            h.wait(600).frame(shell);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("it never opened");
}

#[test]
fn a_click_on_a_film_opens_and_plays_it() {
    let (mut shell, mut h) = home("film", 0);
    let film = at(&h, "Night Bus");
    h.move_to(film.center()).wait(200).frame(&mut shell);
    h.click(film.center()).frame(&mut shell);
    let from = shell.desk.dive_from.expect("dives from the film");
    assert!(from.center().distance(film.center()) < 1.0);
    arrive(&mut shell, &mut h);
    assert_eq!((shell.desk.place(), shell.desk.p.name.as_str()), (&Place::Song, "Night Bus"));
    shell.desk.run(0.1);
    assert!(shell.desk.playing() && !shell.desk.p.tracks.is_empty());
}

#[test]
fn counting_in_is_chosen_and_seen_in_the_top_bar() {
    let (mut shell, mut h) = home("count", 0);
    shell.desk.open(fixture::song(), None);
    h.wait(600).frame(&mut shell);
    h.click_on("Count-in").wait(200).frame(&mut shell);
    h.click_on("1 bar").wait(200).frame(&mut shell);
    assert_eq!((shell.desk.count_in(), shell.desk.library.read("count-in.txt").as_str()), (1, "1"));
    let t = shell.desk.p.tracks[0].id;
    shell.desk.select_track(t);
    h.click_on("Record").frame(&mut shell);
    shell.desk.run(0.5);
    h.wait(17).frame(&mut shell);
    assert!(h.find("counting in").is_some());
    assert_eq!(shell.desk.now(), 0.0);
    // One bar at 112 beats a minute.
    shell.desk.run(2.0);
    h.wait(17).frame(&mut shell);
    assert!(h.find("counting in").is_none() && shell.desk.is_recording() && shell.desk.now() > 0.0);
}

#[test]
fn the_keyboard_reaches_everything_at_home() {
    let (mut shell, mut h) = home("keys", 3);
    // The first arrow goes to the first film, then one to the right.
    h.key("down").frame(&mut shell).key("right").frame(&mut shell).key("enter").frame(&mut shell);
    arrive(&mut shell, &mut h);
    assert_eq!(shell.desk.p.name, "Paper Boats");
    shell.desk.stop();
    shell.desk.surface_to(0);
    h.wait(600).frame(&mut shell);
    // What was open can be returned to.
    h.key("escape").frame(&mut shell);
    assert_eq!(shell.desk.place(), &Place::Song);
    shell.desk.surface_to(0);
    h.wait(600).frame(&mut shell);
    // Up from the films: the recent songs.
    h.key("down").frame(&mut shell).key("up").frame(&mut shell).key("enter").frame(&mut shell);
    arrive(&mut shell, &mut h);
    assert_eq!(shell.desk.p.name, "Kitchen at 2 am");
    assert!(!shell.desk.playing());
}

#[test]
fn unsaved_work_is_asked_about_before_another_song_opens() {
    let (mut shell, mut h) = home("unsaved", 0);
    shell.desk.open(fixture::song(), None);
    shell.desk.rename("Mine");
    shell.desk.surface_to(0);
    h.wait(600).frame(&mut shell);
    let film: Vec2 = at(&h, "Night Bus").center();
    h.click(film).frame(&mut shell).wait(300).frame(&mut shell);
    assert_eq!(shell.desk.opening(), None);
    h.key("escape").wait(300).frame(&mut shell);
    assert_eq!((shell.desk.opening(), shell.desk.p.name.as_str()), (None, "Mine"));
    h.click(film).frame(&mut shell).wait(300).frame(&mut shell);
    h.click_on("Don't save").frame(&mut shell);
    arrive(&mut shell, &mut h);
    assert_ne!(shell.desk.p.name, "Mine");
}

#[test]
fn closing_asks_about_unsaved_work() {
    let (mut nothing, _) = home("close", 0);
    assert!(nothing.close_requested());
    let (mut shell, mut h) = song("close-song");
    shell.desk.rename("Mine");
    assert!(!shell.close_requested());
    h.frame(&mut shell).wait(300).frame(&mut shell);
    h.key("escape").wait(300).frame(&mut shell).frame(&mut shell);
    assert!(!h.quit_requested());
    // The same by key.
    h.key("cmd+q").frame(&mut shell).wait(300).frame(&mut shell);
    assert!(!h.quit_requested());
    h.click_on("Don't save").frame(&mut shell).frame(&mut shell);
    assert!(h.quit_requested());
}

#[test]
fn a_failed_save_does_not_quit_later() {
    let (mut shell, mut h) = song("failed");
    let dir = std::env::temp_dir().join(format!("innards-failed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp");
    // A file is in the way of the song's folder.
    std::fs::write(dir.join("song"), "").expect("temp");
    shell.desk.path = Some(dir.join("song"));
    shell.desk.rename("Mine");
    assert!(!shell.close_requested());
    h.frame(&mut shell).wait(300).frame(&mut shell);
    h.click_on("Save").frame(&mut shell).wait(300).frame(&mut shell).frame(&mut shell);
    assert!(shell.desk.is_dirty() && !h.quit_requested());
    std::fs::remove_file(dir.join("song")).expect("temp");
    h.key("cmd+s").frame(&mut shell).wait(300).frame(&mut shell).frame(&mut shell);
    assert!(!shell.desk.is_dirty() && !h.quit_requested());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dropping_files_at_home_loses_nothing() {
    let (mut shell, mut h) = song("drop");
    shell.desk.rename("Mine");
    let dir = std::env::temp_dir().join(format!("innards-drop-{}", std::process::id()));
    innards_song::file::save(&fixture::groove(), &dir.join("other")).expect("temp");
    shell.desk.surface_to(0);
    h.wait(600).frame(&mut shell);
    shell.files_dropped(&[dir.join("other")], innards_ui::vec2(700.0, 400.0));
    h.frame(&mut shell).wait(300).frame(&mut shell);
    assert!(h.ui().any_popup_open());
    h.key("escape").wait(300).frame(&mut shell).wait(300).frame(&mut shell);
    assert_eq!((shell.desk.opening(), shell.desk.p.name.as_str()), (None, "Mine"));
    let wav = std::fs::read_dir(dir.join("other/samples")).expect("samples").flatten().next().expect("one").path();
    let clips = |s: &Shell| s.desk.p.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    let n = clips(&shell);
    shell.files_dropped(&[wav], innards_ui::vec2(700.0, 400.0));
    assert_eq!(shell.desk.p.name, "Mine");
    assert!(clips(&shell) > n);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unsaved_work_of_a_crashed_run_is_offered() {
    let lib = library("crashed", 0);
    let mut before = Desk::offline_at(lib.clone());
    before.open(fixture::song(), None);
    before.rename("Almost lost");
    before.autosave_now();
    before.finish_copy();
    drop(before);
    std::thread::sleep(std::time::Duration::from_millis(300));
    let mut shell = Shell::new(Desk::offline_at(lib));
    let mut h = Headless::new(1440, 900, 1.0).expect("headless");
    h.wait(300).frame(&mut shell).wait(300).frame(&mut shell);
    h.click_on("Get it back").frame(&mut shell);
    arrive(&mut shell, &mut h);
    assert_eq!(shell.desk.p.name, "Almost lost");
    assert!(shell.desk.is_dirty());
}

/// A shell with the fixture song open.
fn song(name: &str) -> (Shell, Headless) {
    let (mut shell, mut h) = home(name, 0);
    shell.desk.open(fixture::song(), None);
    h.wait(600).frame(&mut shell).wait(300).frame(&mut shell);
    (shell, h)
}

#[test]
fn tapping_sets_the_tempo_in_one_step() {
    let (mut shell, mut h) = song("tap");
    let before = shell.desk.p.tempo_map().bpm_at(0.0);
    for _ in 0..6 {
        h.key("shift+t").frame(&mut shell).wait(400).frame(&mut shell);
    }
    let bpm = shell.desk.p.tempo_map().bpm_at(0.0);
    // Two frames of a 60th and 400 ms.
    assert!((138.0..=139.0).contains(&bpm), "{bpm}");
    shell.desk.undo();
    assert_eq!(shell.desk.p.tempo_map().bpm_at(0.0), before);
}

#[test]
fn the_time_signature_is_picked_from_a_menu() {
    let (mut shell, mut h) = song("signature");
    h.click_on("Time signature").frame(&mut shell).wait(300).frame(&mut shell);
    h.click_on("7/8").frame(&mut shell).wait(300).frame(&mut shell);
    assert_eq!(shell.desk.p.signature, (7, 8));
    assert!(!h.ui().any_popup_open());
    shell.desk.undo();
    assert_eq!(shell.desk.p.signature, (4, 4));
    h.click_on("Time signature").frame(&mut shell).wait(300).frame(&mut shell);
    h.key("escape").frame(&mut shell).wait(300).frame(&mut shell);
    assert!(!h.ui().any_popup_open() && shell.desk.p.signature == (4, 4));
}

#[test]
fn sheets_open_and_close_with_keys() {
    let (mut shell, mut h) = song("sheets");
    for key in ["?", "cmd+,", "cmd+e", "cmd+k"] {
        h.key(key).frame(&mut shell).wait(300).frame(&mut shell);
        assert!(h.ui().any_popup_open(), "{key}");
        h.key("escape").frame(&mut shell).wait(300).frame(&mut shell);
        assert!(!h.ui().any_popup_open(), "{key}");
        assert_eq!(shell.desk.place(), &Place::Song);
    }
}

#[test]
fn no_two_commands_share_a_shortcut() {
    let (mut shell, mut h) = song("shortcuts");
    h.frame(&mut shell);
    let all: Vec<_> = h.ui().commands().iter().filter_map(|c| Some((c.shortcut?.to_string(), c.name.clone()))).collect();
    for (i, a) in all.iter().enumerate() {
        let twin = all[..i].iter().find(|b| b.0 == a.0);
        assert!(twin.is_none(), "{a:?} and {twin:?}");
    }
}

#[test]
fn first_steps_go_away_once_done_and_never_return() {
    let (mut shell, mut h) = song("steps");
    let library = shell.desk.library.clone();
    shell.steps.again(&library);
    let later = |shell: &mut Shell, h: &mut Headless| {
        for _ in 0..20 {
            h.wait(100).frame(shell);
        }
    };
    later(&mut shell, &mut h);
    assert!(h.find("Got it").is_some());
    h.key("space").frame(&mut shell);
    shell.desk.run(0.1);
    h.frame(&mut shell).frame(&mut shell);
    assert_eq!(library.read("first-steps.txt"), "1");
    // One that isn't wanted can be sent away.
    later(&mut shell, &mut h);
    h.click_on("Got it").frame(&mut shell).frame(&mut shell);
    assert_eq!(library.read("first-steps.txt"), "2");
    later(&mut shell, &mut h);
    h.key("cmd+shift+k").frame(&mut shell).frame(&mut shell);
    assert_eq!(library.read("first-steps.txt"), "3");
    later(&mut shell, &mut h);
    h.key("cmd+k").frame(&mut shell).frame(&mut shell).key("escape").frame(&mut shell);
    assert_eq!(library.read("first-steps.txt"), "4");
    later(&mut shell, &mut h);
    assert!(h.find("Got it").is_none());
}

/// `cargo test -p innards -- --ignored --nocapture cost`
#[test]
#[ignore = "prints how long frames take"]
fn cost_of_frames() {
    let (mut shell, mut h) = home("cost", 6);
    while !shell.settled() {
        h.wait(30).frame(&mut shell);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let time = |shell: &mut Shell, h: &mut Headless, what: &str| {
        h.wait(500).frame(shell);
        let one = |_| {
            let t = std::time::Instant::now();
            h.frame(shell);
            t.elapsed().as_secs_f64() * 1000.0
        };
        let mut each: Vec<f64> = (0..200).map(one).collect();
        each.sort_by(f64::total_cmp);
        let mean = each.iter().sum::<f64>() / 200.0;
        // Other programs only ever make it slower.
        println!("{what:<32} {mean:.2} ms, typically {:.2}, the best tenth {:.2}", each[100], each[20]);
    };
    time(&mut shell, &mut h, "home");
    h.move_to(at(&h, "Night Bus").center());
    time(&mut shell, &mut h, "home, on a film");
    shell.desk.open(fixture::song(), None);
    shell.desk.toggle_play();
    time(&mut shell, &mut h, "song, playing");
    shell.browser_open = true;
    time(&mut shell, &mut h, "song and browser");
    h.click_on("Samples");
    time(&mut shell, &mut h, "song and browser, samples");
    h.click_on("browser search").frame(&mut shell).type_text("a");
    time(&mut shell, &mut h, "song and browser, searching");
    h.key("escape").frame(&mut shell).key("escape").frame(&mut shell).key("cmd+k");
    time(&mut shell, &mut h, "song and palette");
    h.key("escape").frame(&mut shell);
    shell.browser_open = false;
    for id in ["pop", "cinema"] {
        let Some(song) = innards_content::songs::SONGS.iter().find(|s| s.id == id) else { continue };
        shell.desk.open((song.build)(), None);
        let bar = shell.desk.p.bar();
        shell.desk.locate(40 * bar);
        shell.desk.toggle_play();
        for dock in [Dock::Devices, Dock::Clip, Dock::Mixer] {
            shell.desk.dock = dock;
            time(&mut shell, &mut h, &format!("{id}, {dock:?}"));
        }
        shell.desk.go([Place::Mixer]);
        time(&mut shell, &mut h, &format!("{id}, mixer"));
    }
}

const KEYS: [&str; 58] = [
    "space", "enter", "escape", "tab", "backspace", "delete", "left", "right", "up", "down", "shift+left", "shift+right",
    "alt+left", "alt+right", "alt+up", "shift+up", "shift+down", "cmd+left", "cmd+right", "home", "end", "cmd+z", "cmd+z", "shift+cmd+z", "cmd+a",
    "cmd+c", "cmd+x", "cmd+v", "cmd+v", "cmd+d", "cmd+e", "cmd+k", "cmd+j", "cmd+l", "cmd+t", "cmd+g", "cmd+u", "cmd+i",
    "cmd+b", "cmd+up", "cmd+down", "r", "l", "m", "s", "q", "a", "b", "c", "d", "e", "x", "1", "2", "3", "shift+t", "?", "/",
];

/// Somebody's cat on the trackpad and the keyboard.
fn monkey(seed: u64, steps: usize) {
    use crate::desk::torture::{Dice, check};
    let mut r = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let mut desk = Desk::offline_at(library(&format!("monkey-{seed}"), 3));
    desk.open(fixture::groove(), None);
    let mut shell = Shell::new(desk);
    shell.show_demos(fixture::demos(5));
    let mut h = Headless::new(1280, 800, 1.0).expect("headless");
    h.wait(300).frame(&mut shell);
    let mut log: Vec<String> = Vec::new();
    for i in 0..steps {
        let mut at = || innards_ui::vec2(r.below(1280) as f32, r.below(800) as f32);
        let (a, b) = (at(), at());
        let near = a + (b - a) * 0.1;
        let key = r.pick(&KEYS).unwrap_or("space");
        let what = r.below(20);
        log.push(format!("{what} {a:?} {b:?} {key}"));
        println!("{i}: {}", log[i]);
        match what {
            0..=5 => h.click(a),
            6 | 7 => h.double_click(a),
            8 => h.right_click(a),
            9 => h.drag(a, b),
            10 | 11 => h.drag(a, near),
            12 => h.drag_hold(a, b).key("escape").release(innards_ui::MouseButton::Primary),
            13 => h.move_to(a).scroll(b.x - 640.0, b.y - 400.0),
            14 => h.move_to(a).pinch(0.5 + b.x / 1280.0),
            15 => h.type_text(["12", "-9999999", "1e30", "名", ""][r.below(5)]).key("enter"),
            _ => h.key(key),
        };
        h.frame(&mut shell);
        if r.chance(4) {
            h.wait(200).frame(&mut shell);
        }
        shell.desk.run(0.01);
        shell.desk.finish_jobs();
        check(&shell.desk.p, &format!("seed {seed}, step {i}: {:?}", &log[i.saturating_sub(5)..]));
        if h.quit_requested() {
            break;
        }
    }
}

#[test]
fn a_cat_on_the_keyboard_breaks_nothing() {
    for seed in 1..=3 {
        monkey(seed, 700);
    }
}

#[test]
#[ignore = "takes minutes; look for new trouble with this"]
fn many_cats() {
    for seed in 100..=130 {
        monkey(seed, 1500);
    }
}
