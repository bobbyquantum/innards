//! The frame, start screen and browser, used the way a person would.

use innards_ui::{Headless, Rect, Vec2};

use super::Shell;
use crate::desk::{Desk, Place};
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
    assert_eq!(shell.desk.opening(), Some("Night Bus"));
    let from = shell.desk.dive_from.expect("dives from the film");
    assert!(from.center().distance(film.center()) < 1.0);
    arrive(&mut shell, &mut h);
    assert_eq!(shell.desk.place(), &Place::Song);
    shell.desk.run(0.1);
    assert!(shell.desk.playing() && !shell.desk.p.tracks.is_empty());
}

#[test]
fn the_keyboard_reaches_everything_at_home() {
    let (mut shell, mut h) = home("keys", 3);
    // The first arrow goes to the first film, then one to the right.
    h.key("down").frame(&mut shell).key("right").frame(&mut shell).key("enter").frame(&mut shell);
    assert_eq!(shell.desk.opening(), Some("Paper Boats"));
    arrive(&mut shell, &mut h);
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
    assert_eq!(shell.desk.opening(), Some("Kitchen at 2 am"));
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

/// `cargo test -p innards -- --ignored --nocapture cost`
#[test]
#[ignore = "prints how long frames take"]
fn cost_of_frames() {
    let (mut shell, mut h) = home("cost", 6);
    while !shell.settled() {
        h.wait(30).frame(&mut shell);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut time = |shell: &mut Shell, h: &mut Headless, what: &str| {
        h.wait(500).frame(shell);
        let t = std::time::Instant::now();
        for _ in 0..200 {
            h.frame(shell);
        }
        println!("{what:<32} {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 200.0);
    };
    time(&mut shell, &mut h, "home");
    h.move_to(at(&h, "Night Bus").center());
    time(&mut shell, &mut h, "home, on a film");
    shell.desk.open(fixture::song(), None);
    shell.desk.toggle_play();
    time(&mut shell, &mut h, "song, playing");
    shell.browser_open = true;
    time(&mut shell, &mut h, "song and browser");
}
