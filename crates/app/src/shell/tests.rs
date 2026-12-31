//! The frame, start screen and browser, used the way a person would.

use innards_song::Project;
use innards_ui::{App, Headless, Rect, Vec2, vec2};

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
    match shell.desk.dive_from {
        Some(from) => assert!(from.center().distance(film.center()) < 1.0),
        // Built so fast that the dive has begun.
        None => assert_eq!(shell.desk.place(), &Place::Song, "dives from the film"),
    }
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
fn the_record_button_is_beside_play_on_every_screen() {
    let (mut shell, mut h) = home("record", 0);
    shell.desk.open(fixture::song(), None);
    let t = shell.desk.p.tracks[0].id;
    shell.desk.select_track(t);
    for (w, tall) in [(1440, 900), (820, 1100), (390, 800), (320, 600), (800, 360)] {
        h.resize(w, tall);
        settle(&mut shell, &mut h);
        let (play, record) = (at(&h, "Play / stop"), at(&h, "Record"));
        assert!(record.x >= play.right() && record.x < play.right() + 12.0, "{w}: {play:?} {record:?}");
        assert!(at(&h, "song name").w >= 40.0, "{w}");
        // A click starts it, another one ends it.
        h.click(record.center()).frame(&mut shell);
        assert!(shell.desk.is_recording(), "{w}");
        shell.desk.run(0.2);
        h.wait(200).frame(&mut shell);
        h.click(record.center()).frame(&mut shell);
        assert!(!shell.desk.is_recording(), "{w}");
        shell.desk.stop();
    }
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
    // Something is in the way of the new project file.
    let way = dir.join(format!("song/project.ron.{}.tmp", std::process::id()));
    std::fs::create_dir_all(&way).expect("temp");
    shell.desk.path = Some(dir.join("song"));
    shell.desk.rename("Mine");
    assert!(!shell.close_requested());
    h.frame(&mut shell).wait(300).frame(&mut shell);
    h.click_on("Save").frame(&mut shell);
    saved(&mut shell, &mut h);
    assert!(shell.desk.is_dirty() && !h.quit_requested());
    std::fs::remove_dir(&way).expect("temp");
    h.key("cmd+s").frame(&mut shell);
    saved(&mut shell, &mut h);
    assert!(!shell.desk.is_dirty() && !h.quit_requested());
    let _ = std::fs::remove_dir_all(dir);
}

/// Wait until nothing is being saved any more, and what comes after that.
fn saved(shell: &mut Shell, h: &mut Headless) {
    for _ in 0..1000 {
        if shell.desk.saving().is_none() {
            h.wait(300).frame(shell).wait(300).frame(shell);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.frame(shell);
    }
    panic!("it takes too long");
}

/// A shell with a song that is saved in a folder of its own.
fn kept(name: &str) -> (Shell, Headless, std::path::PathBuf) {
    let (mut shell, mut h) = song(name);
    let dir = std::env::temp_dir().join(format!("innards-kept-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    shell.desk.rename("Mine");
    shell.desk.save(&dir.join("Mine.innards"));
    saved(&mut shell, &mut h);
    assert!(!shell.desk.is_dirty());
    (shell, h, dir)
}

fn title_in(song: &std::path::Path) -> String {
    innards_song::file::load(song, |_| None).expect("a song").name
}

#[test]
fn quitting_waits_for_a_running_save() {
    let (mut shell, mut h, dir) = kept("quit-save");
    let song = dir.join("Mine.innards");
    let gate = shell.desk.gate();
    let slow = gate.lock().expect("gate");
    shell.desk.rename("Second");
    h.key("cmd+s").frame(&mut shell).frame(&mut shell);
    assert!(shell.desk.saving().is_some());
    // Nothing to ask: all there is is on its way.
    assert!(!shell.close_requested());
    h.frame(&mut shell).wait(300).frame(&mut shell);
    assert!(!h.ui().any_popup_open() && !h.quit_requested());
    std::thread::sleep(std::time::Duration::from_millis(600));
    h.frame(&mut shell).wait(300).frame(&mut shell);
    picture(&mut h, "saving");
    // Changed meanwhile: that is worth a question, and "Don't save" is only
    // about that.
    shell.desk.rename("Third");
    h.key("cmd+q").frame(&mut shell).wait(300).frame(&mut shell);
    assert!(h.ui().any_popup_open());
    h.click_on("Don't save").frame(&mut shell).wait(300).frame(&mut shell).frame(&mut shell);
    assert!(!h.quit_requested());
    drop(slow);
    saved(&mut shell, &mut h);
    assert!(h.quit_requested());
    assert_eq!(title_in(&song), "Second");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_is_changed_while_waiting_to_quit_is_asked_about() {
    let (mut shell, mut h, dir) = kept("quit-edit");
    let gate = shell.desk.gate();
    let slow = gate.lock().expect("gate");
    shell.desk.rename("Second");
    assert!(!shell.close_requested());
    h.frame(&mut shell).wait(300).frame(&mut shell);
    h.click_on("Save").frame(&mut shell).wait(300).frame(&mut shell);
    shell.desk.rename("Third");
    drop(slow);
    saved(&mut shell, &mut h);
    assert!(!h.quit_requested() && h.ui().any_popup_open());
    h.click_on("Save").frame(&mut shell);
    saved(&mut shell, &mut h);
    assert!(h.quit_requested());
    assert_eq!(title_in(&dir.join("Mine.innards")), "Third");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_song_whose_folder_is_gone_asks_for_a_place() {
    let (mut shell, mut h, dir) = kept("place");
    let (old, new) = (dir.join("Mine.innards"), dir.join("Better.innards"));
    std::fs::rename(&old, &new).expect("renamed");
    shell.desk.rename("Second");
    h.key("cmd+s").frame(&mut shell);
    saved(&mut shell, &mut h);
    assert!(h.ui().any_popup_open() && !old.exists() && shell.desk.is_dirty());
    picture(&mut h, "gone");
    h.click_on("Cancel").frame(&mut shell).wait(300).frame(&mut shell).wait(300).frame(&mut shell);
    assert!(!h.ui().any_popup_open() && !old.exists());
    // Also on the way out, which goes on once there is a place.
    assert!(!shell.close_requested());
    h.frame(&mut shell).wait(300).frame(&mut shell);
    h.click_on("Save").frame(&mut shell);
    saved(&mut shell, &mut h);
    assert!(!h.quit_requested());
    shell.dialogs.answers.push_back(new.clone());
    h.click_on("Choose a place…").frame(&mut shell).frame(&mut shell);
    saved(&mut shell, &mut h);
    assert!(h.quit_requested() && !old.exists());
    assert_eq!((title_in(&new).as_str(), &shell.desk.path), ("Better", &Some(new)));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_song_that_another_program_changed_is_only_replaced_if_wanted() {
    let (mut shell, mut h, dir) = kept("other");
    let song = dir.join("Mine.innards");
    let theirs = |name: &str| innards_song::file::save(&Project::new(name, 90.0), &song).expect("saved");
    theirs("Theirs");
    shell.desk.rename("Second");
    let ask = |shell: &mut Shell, h: &mut Headless| {
        h.key("cmd+s").frame(shell);
        saved(shell, h);
        assert!(h.ui().any_popup_open() && shell.desk.is_dirty());
        picture(h, "changed");
    };
    ask(&mut shell, &mut h);
    assert_eq!(title_in(&song), "Theirs");
    h.click_on("Cancel").frame(&mut shell).wait(300).frame(&mut shell).wait(300).frame(&mut shell);
    // The question comes again; this time it goes beside the other one.
    ask(&mut shell, &mut h);
    shell.dialogs.answers.push_back(dir.join("Copy"));
    h.click_on("Save as a new song…").frame(&mut shell).frame(&mut shell);
    saved(&mut shell, &mut h);
    assert_eq!((title_in(&song).as_str(), title_in(&dir.join("Copy.innards")).as_str()), ("Theirs", "Copy"));
    assert!(!shell.desk.is_dirty());
    shell.desk.open_file(&song);
    arrive(&mut shell, &mut h);
    theirs("Theirs again");
    shell.desk.rename("Third");
    ask(&mut shell, &mut h);
    h.click_on("Replace it").frame(&mut shell);
    saved(&mut shell, &mut h);
    assert_eq!((title_in(&song).as_str(), shell.desk.is_dirty()), ("Third", false));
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
fn a_song_from_the_finder_opens_over_another_but_asks_first() {
    let (mut shell, mut h) = song("finder");
    let dir = std::env::temp_dir().join(format!("innards-finder-{}", std::process::id()));
    let other = dir.join("Other.innards");
    innards_song::file::save(&Project::new("Other", 90.0), &other).expect("temp");
    shell.desk.rename("Mine");
    // In the middle of a song, where a dropped one would do nothing.
    assert_eq!(shell.desk.place(), &Place::Song);
    shell.files_opened(std::slice::from_ref(&other));
    h.frame(&mut shell).wait(300).frame(&mut shell);
    assert!(h.ui().any_popup_open() && shell.desk.p.name == "Mine", "it asks");
    h.click_on("Don't save").frame(&mut shell);
    arrive(&mut shell, &mut h);
    assert_eq!((shell.desk.p.name.as_str(), shell.desk.path.as_deref()), ("Other", Some(&*other)));
    // Once more: it is there already, with all that was done to it since.
    shell.desk.rename("Changed");
    shell.desk.go([Place::Mixer]);
    shell.files_opened(&[dir.join("../").join(dir.file_name().expect("name")).join("Other.innards")]);
    h.wait(300).frame(&mut shell).wait(300).frame(&mut shell);
    assert!(!h.ui().any_popup_open() && shell.desk.can_undo().is_some());
    assert_eq!((shell.desk.p.name.as_str(), shell.desk.place()), ("Changed", &Place::Mixer));
    // Another program has changed the file: that is news.
    innards_song::file::save(&Project::new("Other, longer than before", 90.0), &other).expect("temp");
    shell.files_opened(&[other.clone(), dir.join("a.wav"), dir.join("b.wav")]);
    let left_out = |n: &crate::desk::Notice| n.text == "One song at a time: this is about Other, the other 2 files were left out";
    assert!(shell.desk.notices.iter().any(left_out), "{:?}", shell.desk.notices);
    h.wait(300).frame(&mut shell).wait(300).frame(&mut shell);
    assert!(h.ui().any_popup_open(), "it asks");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn news_are_a_line_on_the_start_page_until_put_away() {
    let (mut shell, mut h) = home("news", 0);
    assert!(h.find("news").is_none(), "nobody who is new gets news");
    shell.desk.news.again();
    h.wait(300).frame(&mut shell);
    h.click_on("Put it away").frame(&mut shell).wait(300).frame(&mut shell).wait(300).frame(&mut shell);
    assert!(h.find("news").is_none() && !shell.desk.news.open, "gone, and nothing opened");
    assert_eq!(shell.desk.library.read("version.txt"), crate::news::VERSION);
    // It can always be had again.
    h.key("cmd+,").frame(&mut shell).wait(400).frame(&mut shell);
    h.click_on("What's new").frame(&mut shell).wait(400).frame(&mut shell).wait(400).frame(&mut shell);
    assert!(shell.desk.news.open && !shell.dialogs.settings_open);
    h.key("escape").frame(&mut shell).wait(400).frame(&mut shell);
    assert!(!shell.desk.news.open && !h.ui().any_popup_open());
    // Reading it is as good as putting it away.
    shell.desk.news.again();
    h.wait(300).frame(&mut shell);
    h.click_on("New in").frame(&mut shell).wait(300).frame(&mut shell);
    assert!(shell.desk.news.open && !shell.desk.news.is_fresh());
}

#[test]
fn issues_can_be_reported_from_the_settings_and_by_searching() {
    let (mut shell, mut h) = home("issues", 0);
    h.key("cmd+,").frame(&mut shell).wait(400).frame(&mut shell);
    h.click_on("Report an issue").frame(&mut shell).wait(300).frame(&mut shell);
    assert!(shell.dialogs.settings_open, "it is still there when they come back");
    assert!(h.find("GitHub").is_some());
    h.key("escape").frame(&mut shell).wait(400).frame(&mut shell);
    let names: Vec<_> = h.ui().all_commands().iter().map(|c| c.0.name.clone()).collect();
    assert!(names.iter().any(|n| n == "Report an issue") && names.iter().any(|n| n == "innards on GitHub"), "{names:?}");
}

#[test]
fn a_newer_version_is_looked_for_when_somebody_asks() {
    let (mut shell, mut h) = home("updates", 0);
    h.key("cmd+,").frame(&mut shell).wait(400).frame(&mut shell);
    assert_eq!(shell.desk.updates.text(), "", "nobody has asked yet");
    let until = |shell: &mut Shell, h: &mut Headless, text: &str| {
        for _ in 0..200 {
            h.wait(20).frame(shell);
            if shell.desk.updates.text() == text {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("{}, not {text}", shell.desk.updates.text());
    };
    // Tests have no network.
    h.click_on("Check for updates").frame(&mut shell);
    until(&mut shell, &mut h, "GitHub didn't answer");
    assert!(h.find("Check for updates").is_some(), "one can try again");
    let page = |v: &str| Some(format!("{}/releases/tag/v{v}", crate::links::HOME));
    let same = page(crate::news::VERSION);
    shell.desk.updates.ask(h.ui().waker(), || same);
    until(&mut shell, &mut h, "You have the newest version");
    let newer = page("99.0.0");
    shell.desk.updates.ask(h.ui().waker(), || newer);
    until(&mut shell, &mut h, "99.0.0 is ready");
    h.wait(200).frame(&mut shell);
    assert!(h.find("Download").is_some() && h.find("Check for updates").is_none());
    // Everything has its place, and nothing is on top of something else.
    let (a, b) = (at(&h, "Download"), at(&h, "Report an issue"));
    assert!(b.y >= a.bottom() && at(&h, "Keyboard shortcuts").y >= b.bottom(), "{a:?} {b:?}");
}

#[test]
fn the_plugin_for_other_programs_is_in_the_settings() {
    use crate::plugin::{Plugin, There};
    let (mut shell, mut h) = home("plugin", 0);
    let mut look = |there: Option<There>| {
        shell.desk.plugin = there.map_or_else(Plugin::default, |t| Plugin::pretend("0.9.6 abc", t));
        h.key("cmd+,").frame(&mut shell).wait(400).frame(&mut shell).wait(100).frame(&mut shell);
        let on = ["Install", "Update", "Remove"].map(|n| h.find(n).is_some());
        let (a, b, c) = (at(&h, "Check for updates"), at(&h, "Report an issue"), at(&h, "Keyboard shortcuts"));
        assert!(b.y >= a.bottom() && c.y >= b.bottom(), "{a:?} {b:?} {c:?}");
        h.key("escape").frame(&mut shell).wait(400).frame(&mut shell);
        on
    };
    // Built without it, as for a test.
    assert_eq!(look(None), [false; 3]);
    assert_eq!(look(Some(There::Nothing)), [true, false, false]);
    assert_eq!(look(Some(There::Ours)), [false, false, true]);
    assert_eq!(look(Some(There::Other("0.9.5 fff".into()))), [false, true, true]);
}

#[test]
fn windows_is_told_about_songs_in_the_settings() {
    let (mut shell, mut h) = home("double-click", 0);
    let mut look = |on: Option<bool>| {
        shell.desk.opens_files = on;
        h.key("cmd+,").frame(&mut shell).wait(400).frame(&mut shell).wait(100).frame(&mut shell);
        let (there, below) = (["Open here", "Stop"].map(|n| h.find(n)), at(&h, "Keyboard shortcuts"));
        assert!(there.iter().flatten().all(|r| r.bottom() <= below.y), "{there:?} {below:?}");
        h.key("escape").frame(&mut shell).wait(400).frame(&mut shell);
        there.map(|r| r.is_some())
    };
    assert_eq!(look(None), [false, false]);
    assert_eq!(look(Some(false)), [true, false]);
    assert_eq!(look(Some(true)), [false, true]);
}

#[test]
fn following_is_switched_beside_the_transport() {
    for (w, h) in [(1440, 900), (1000, 640)] {
        let mut desk = Desk::offline();
        desk.open(fixture::song(), None);
        let clip = desk.p.tracks[0].clips[0].id;
        let mut shell = Shell::new(desk);
        let mut h = Headless::new(w, h, 1.0).expect("headless");
        h.frame(&mut shell).wait(400).frame(&mut shell);
        for place in [Place::Song, Place::Clip(clip)] {
            shell.desk.go_straight(&place);
            h.wait(400).frame(&mut shell).wait(400).frame(&mut shell);
            h.click_on("Follow the playhead").frame(&mut shell).wait(100).frame(&mut shell);
            assert!(!shell.desk.follow, "{w} {place:?}");
            h.key("f").frame(&mut shell).wait(100).frame(&mut shell);
            assert!(shell.desk.follow, "{w} {place:?}");
        }
    }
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
    // A pack that comes at the same moment waits.
    shell.desk.arrived.push_back(crate::packs::tests::someone_elses(shell.desk.library.root(), true));
    h.wait(300).frame(&mut shell).wait(300).frame(&mut shell).wait(300).frame(&mut shell);
    assert!(h.find("donor card").is_none());
    h.click_on("Get it back").frame(&mut shell);
    arrive(&mut shell, &mut h);
    assert_eq!(shell.desk.p.name, "Almost lost");
    assert!(shell.desk.is_dirty() && h.find("donor card").is_some());
}

#[test]
fn enter_is_for_the_button_with_the_focus() {
    let (mut shell, mut h, dir) = kept("focus");
    let (mine, other) = (dir.join("Mine.innards"), dir.join("Other.innards"));
    innards_song::file::save(&Project::new("Other", 90.0), &other).expect("saved");
    let title = title_in(&mine);
    shell.desk.rename("Not like this");
    // Save, Cancel, Don't save and the cross follow each other.
    for (tabs, goes) in [(2, false), (4, false), (3, true)] {
        shell.files_opened(std::slice::from_ref(&other));
        h.frame(&mut shell).wait(300).frame(&mut shell);
        assert!(h.find("Don't save").is_some(), "it asks");
        for _ in 0..tabs {
            h.key("tab").frame(&mut shell);
        }
        h.key("enter").frame(&mut shell).wait(300).frame(&mut shell);
        assert!(h.find("Don't save").is_none());
        if goes {
            arrive(&mut shell, &mut h);
        }
        assert_eq!((title_in(&mine), shell.desk.p.name == "Other"), (title.clone(), goes), "{tabs}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_answer_of_a_file_panel_belongs_to_the_song_it_was_opened_for() {
    let (mut shell, mut h) = song("panel");
    let dir = shell.desk.library.root().join("elsewhere");
    let other = dir.join("Other.innards");
    innards_song::file::save(&Project::new("Other", 90.0), &other).expect("saved");
    let waker = innards_ui::Waker::new(|| ());
    shell.dialogs.save_as(&shell.desk, waker.clone());
    let answer = shell.dialogs.answer_later();
    // One from the Finder waits until it is clear where this one goes.
    shell.files_opened(std::slice::from_ref(&other));
    for _ in 0..5 {
        h.wait(100).frame(&mut shell);
    }
    let name = shell.desk.p.name.clone();
    assert_ne!(name, "Other");
    answer.send(Some(dir.join("First"))).expect("asked");
    h.frame(&mut shell);
    saved(&mut shell, &mut h);
    arrive(&mut shell, &mut h);
    assert_eq!(title_in(&dir.join("First.innards")), "First");
    assert_eq!(shell.desk.p.name, "Other");
    // One that was already on its way comes in between.
    shell.dialogs.save_as(&shell.desk, waker);
    let answer = shell.dialogs.answer_later();
    shell.desk.open(fixture::song(), None);
    answer.send(Some(dir.join("Second"))).expect("asked");
    h.wait(30).frame(&mut shell);
    saved(&mut shell, &mut h);
    assert!(!dir.join("Second.innards").exists() && shell.desk.p.name == name);
    assert!(shell.desk.path.is_none());
}

/// For whoever wants to see it: write it to the folder `PICTURES`, if set.
fn picture(h: &mut Headless, name: &str) {
    if let Some(to) = std::env::var_os("PICTURES") {
        h.screenshot(&std::path::Path::new(&to).join(format!("{name}.png"))).expect("written");
    }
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

/// Nobody should have to know about esc.
#[test]
fn dialogs_can_be_closed_with_the_mouse() {
    let (mut shell, mut h) = song("cross");
    for key in ["?", "cmd+,", "cmd+e"] {
        // The export dialog has choices: its key doesn't close it.
        let ways = if key == "cmd+e" { &["cross", "beside"][..] } else { &["cross", "beside", "again"] };
        for way in ways {
            h.key(key).frame(&mut shell).wait(400).frame(&mut shell);
            assert!(h.ui().any_popup_open(), "{key}");
            match *way {
                "cross" => h.click_on("Close"),
                "beside" => h.click(vec2(6.0, 450.0)),
                _ => h.key(key),
            };
            h.frame(&mut shell).wait(300).frame(&mut shell).wait(300).frame(&mut shell);
            assert!(!h.ui().any_popup_open(), "{key} {way}");
            assert_eq!(shell.desk.place(), &Place::Song);
        }
    }
}

#[test]
fn the_browser_has_a_way_out() {
    let (mut shell, mut h) = song("way-out");
    h.key("cmd+b").frame(&mut shell).wait(400).frame(&mut shell);
    assert!(shell.browser_open);
    h.click_on("Close the browser").frame(&mut shell).wait(300).frame(&mut shell);
    assert!(!shell.browser_open);
}

#[test]
fn a_closed_dock_can_be_opened_again_with_the_mouse() {
    let (mut shell, mut h) = song("dock");
    let high = at(&h, "Mixer").y;
    h.click(at(&h, "Close dock").center()).wait(300).frame(&mut shell);
    assert!(!shell.dock_open);
    // Its tabs lie at the bottom of the window now.
    assert!(at(&h, "Mixer").y > high + 100.0);
    h.click(at(&h, "Mixer").center()).wait(300).frame(&mut shell);
    assert!(shell.dock_open && shell.desk.dock == Dock::Mixer);
    h.click(at(&h, "Close dock").center()).wait(300).frame(&mut shell);
    h.click(at(&h, "Open dock").center()).wait(300).frame(&mut shell);
    assert!(shell.dock_open);
}

#[test]
fn every_room_has_a_way_back() {
    let (mut shell, mut h) = song("way-back");
    assert!(h.find("Back").is_none(), "there is nothing above but home");
    h.key("cmd+shift+m").frame(&mut shell).wait(900).frame(&mut shell);
    assert_eq!(shell.desk.place(), &Place::Mixer);
    h.click_on("Back").frame(&mut shell).wait(900).frame(&mut shell);
    assert_eq!(shell.desk.place(), &Place::Song);
    // The settings are here, too, not only at home.
    h.click_on("Settings").frame(&mut shell).wait(400).frame(&mut shell);
    assert!(h.ui().any_popup_open());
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

#[test]
fn a_take_can_be_watched_as_it_grows() {
    for looped in [false, true] {
        let look = |level: f32| {
            let (mut desk, track, dir) = crate::desk::tests::singing(&format!("watched-{looped}-{level}"), looped, level);
            let blocks = desk.p.tracks.iter().map(|t| t.id).filter(|t| *t != track).take(4).collect::<Vec<_>>();
            desk.edit("Tidy", |p| p.tracks.retain(|t| !blocks.contains(&t.id)));
            let mut shell = Shell::new(desk);
            let mut h = Headless::new(1440, 900, 1.0).expect("headless");
            for _ in 0..4 {
                h.wait(300).frame(&mut shell);
            }
            if level > 0.0 {
                picture(&mut h, if looped { "take-loop" } else { "take" });
            }
            let pixels = h.pixels().expect("pixels");
            shell.desk.farewell();
            let _ = std::fs::remove_dir_all(dir);
            pixels
        };
        let (silent, loud) = (look(0.0), look(1.0));
        // Only on the track: the meters at the top have a life of their own.
        let on_track = |i: &usize| (118..213).contains(&(i / 1440)) && i % 1440 > 300;
        let differs = |i: &usize| silent[i * 4..i * 4 + 4] != loud[i * 4..i * 4 + 4];
        let other = (0..silent.len() / 4).filter(on_track).filter(differs).count();
        assert!(other > 500, "{other} pixels");
    }
}

/// A demo that has something to say.
static TALKER: innards_content::songs::Song = innards_content::songs::Song {
    id: "talker",
    title: "Talker",
    style: "",
    blurb: "",
    hue: 0.0,
    build: || Project { name: "Talker".into(), notes: "Open the lid.\n\nThen look inside.".into(), ..fixture::song() },
};

#[test]
fn a_demo_shows_its_notes_once() {
    let (mut shell, mut h) = home("story", 0);
    shell.desk.open_demo(&TALKER, false);
    arrive(&mut shell, &mut h);
    h.wait(900).frame(&mut shell).wait(300).frame(&mut shell);
    assert!(h.find("song story").is_some());
    // Playing goes on under it.
    assert!(!h.ui().any_popup_open());
    h.click_on("Close").frame(&mut shell).frame(&mut shell);
    assert!(h.find("song story").is_none());
    // Not again, and not for songs of one's own.
    shell.desk.open_demo(&TALKER, false);
    arrive(&mut shell, &mut h);
    h.wait(1500).frame(&mut shell);
    assert!(h.find("song story").is_none());
    shell.desk.open((TALKER.build)(), None);
    h.wait(1500).frame(&mut shell).wait(1500).frame(&mut shell);
    assert!(h.find("song story").is_none());
}

#[test]
fn the_songs_name_opens_what_there_is_to_say_about_it() {
    let (mut shell, mut h) = home("about", 0);
    shell.desk.open((TALKER.build)(), None);
    h.wait(600).frame(&mut shell);
    h.click_on("song name").wait(300).frame(&mut shell).wait(300).frame(&mut shell);
    h.click_on("song name").wait(100).frame(&mut shell);
    h.click_on("song artist").frame(&mut shell).type_text("Me and").type_text(" you").frame(&mut shell);
    h.click_on("song notes").frame(&mut shell);
    h.key("cmd+down").key("enter").type_text("Bring a torch.").frame(&mut shell);
    assert_eq!((shell.desk.p.name.as_str(), shell.desk.p.artist.as_str()), ("Talker", "Me and you"));
    assert_eq!(shell.desk.p.notes, "Open the lid.\n\nThen look inside.\nBring a torch.");
    h.click_on("Close").wait(300).frame(&mut shell).frame(&mut shell);
    assert!(h.find("song artist").is_none());
    shell.desk.undo();
    assert_eq!((shell.desk.p.artist.as_str(), shell.desk.p.notes.len()), ("Me and you", 32));
    shell.desk.undo();
    assert_eq!(shell.desk.p.artist, "");
}

#[test]
fn the_tempo_changes_where_the_playhead_is() {
    let mut desk = Desk::offline();
    desk.open(crate::fixture::song(), None);
    let (mut shell, mut h) = (Shell::new(desk), Headless::new(1300, 800, 1.0).expect("headless"));
    h.settle(&mut shell, 800);
    let bar = shell.desk.p.bar();
    shell.desk.locate(bar * 2);
    h.settle(&mut shell, 300);
    let at = h.find("Tempo").expect("the field").center();
    h.right_click(at);
    h.settle(&mut shell, 300);
    h.click_on("Change tempo here");
    h.settle(&mut shell, 300);
    assert_eq!(shell.desk.p.tempo.len(), 2);
    assert_eq!(shell.desk.p.tempo[1].tick, bar * 2);
    // What is typed now is the new tempo.
    h.type_text("77");
    h.settle(&mut shell, 300);
    h.key("enter");
    h.settle(&mut shell, 300);
    assert_eq!(shell.desk.p.tempo[1].bpm, 77.0);
    assert_ne!(shell.desk.p.tempo[0].bpm, 77.0);
}

#[test]
fn a_track_and_a_clip_become_audio() {
    let mut desk = Desk::offline();
    desk.open(crate::fixture::groove(), None);
    let (mut shell, mut h) = (Shell::new(desk), Headless::new(1300, 800, 1.0).expect("headless"));
    h.settle(&mut shell, 800);
    let was = shell.desk.p.clone();
    let drums = was.tracks.iter().find(|t| t.name == "Drums").expect("drums").clone();
    shell.desk.select_track(drums.id);
    let id = |h: &mut Headless, shell: &mut Shell, name: &str| {
        h.key("cmd+k");
        h.settle(shell, 300);
        h.type_text(name);
        h.settle(shell, 300);
        h.key("enter");
        h.settle(shell, 600);
    };
    id(&mut h, &mut shell, "Turn track into audio");
    let p = shell.desk.p.clone();
    assert_eq!(p.tracks.len(), was.tracks.len() + 1);
    let new = p.track(shell.desk.sel.track.expect("chosen")).expect("new").clone();
    assert_eq!((new.name.as_str(), new.kind, new.clips.len()), ("Drums audio", innards_song::TrackKind::Audio, 1));
    assert!(p.track(drums.id).expect("old").strip.mute);
    shell.desk.undo();
    assert_eq!(shell.desk.p.tracks.len(), was.tracks.len(), "one step");
    assert!(!shell.desk.p.track(drums.id).expect("old").strip.mute);
    // One clip: only that falls silent.
    let clip = drums.clips[0].id;
    shell.desk.sel.clips = [clip].into();
    id(&mut h, &mut shell, "Turn clips into audio");
    assert_eq!(shell.desk.p.tracks.len(), was.tracks.len() + 1);
    assert!(shell.desk.p.clip(clip).expect("clip").1.muted);
    assert!(!shell.desk.p.track(drums.id).expect("old").strip.mute);
}

/// One broken picture must not take the song and the music with it.
#[test]
fn a_view_that_breaks_leads_back_to_the_song() {
    let (mut shell, mut h) = home("stumble", 0);
    let film = at(&h, "Night Bus");
    h.click(film.center()).frame(&mut shell);
    arrive(&mut shell, &mut h);
    (shell.trip, shell.forgiving) = (true, true);
    let id = shell.desk.p.tracks[0].id;
    let name = shell.desk.p.name.clone();
    shell.desk.dive(Place::Track(id));
    h.wait(400).frame(&mut shell);
    assert_eq!((shell.desk.place(), &shell.desk.p.name), (&Place::Song, &name));
    shell.desk.run(0.1);
    assert!(shell.desk.playing(), "the music goes on");
    // And everything still works.
    let back = at(&h, "Settings");
    h.click(back.center()).wait(300).frame(&mut shell);
    assert!(h.find("Close").is_some());
}

/// On stage with a song that sings.
fn on_stage(name: &str, w: u32, h: u32, touch: bool) -> (Shell, Headless) {
    let mut desk = Desk::offline();
    desk.library = library(name, 0);
    let song = innards_content::songs::find("pop").expect("a song that sings");
    desk.open((song.build)(), None);
    let mut shell = Shell::new(desk);
    let mut view = Headless::new(w, h, 1.0).expect("headless");
    if touch {
        view.event(innards_ui::Event::Fingers(true));
    }
    view.wait(300).frame(&mut shell);
    (shell, view)
}

fn play(shell: &mut Shell, h: &mut Headless, seconds: f32) {
    for _ in 0..(seconds * 60.0) as usize {
        shell.desk.run(1.0 / 60.0);
        h.wait(17).frame(shell);
    }
}

#[test]
fn the_visualiser_opens_plays_and_lets_go() {
    let (mut shell, mut h) = on_stage("stage", 1440, 900, false);
    h.click_on("visualiser button").frame(&mut shell);
    play(&mut shell, &mut h, 1.0);
    assert!(shell.show.is_on(&shell.desk) && shell.desk.playing());
    // Nothing of the studio is there to be hit by mistake.
    assert!(h.find("visualiser button").is_none() && h.find("Leave visualiser").is_some());
    // The controls go away, and come back when the pointer moves.
    h.move_to(vec2(700.0, 400.0));
    play(&mut shell, &mut h, 4.0);
    assert!(h.find("Leave visualiser").is_none());
    h.move_to(vec2(760.0, 420.0));
    play(&mut shell, &mut h, 0.3);
    let way = at(&h, "song position");
    h.click(way.at(0.5, 0.5));
    play(&mut shell, &mut h, 0.3);
    let half = shell.desk.p.end() as f64 * 0.5;
    assert!((shell.desk.now() / half - 1.0).abs() < 0.03, "{} is not the middle, {half}", shell.desk.now());
    h.key("space").frame(&mut shell);
    play(&mut shell, &mut h, 0.3);
    assert!(!shell.desk.playing() && shell.show.is_on(&shell.desk));
    h.key("escape").frame(&mut shell);
    play(&mut shell, &mut h, 0.3);
    assert!(!shell.show.is_on(&shell.desk) && h.find("visualiser button").is_some());
    // And by the button, and by going elsewhere.
    h.key("cmd+shift+f").frame(&mut shell);
    play(&mut shell, &mut h, 0.3);
    h.click_on("Leave visualiser").frame(&mut shell);
    assert!(!shell.show.is_on(&shell.desk));
    h.key("cmd+shift+f").frame(&mut shell);
    play(&mut shell, &mut h, 0.3);
    h.key("cmd+shift+m").frame(&mut shell);
    play(&mut shell, &mut h, 0.3);
    assert_eq!((shell.show.is_on(&shell.desk), shell.desk.place()), (false, &Place::Mixer));
}

/// No controls in a video, not even at its beginning.
#[test]
fn a_filmed_song_plays_without_controls() {
    let (mut shell, mut h) = on_stage("film", 1280, 720, false);
    shell.show.film();
    for _ in 0..5 {
        play(&mut shell, &mut h, 0.2);
        assert!(shell.show.is_on(&shell.desk) && shell.desk.playing());
        assert!(h.find("Leave visualiser").is_none() && h.find("song position").is_none());
    }
}

#[test]
fn a_tap_brings_the_controls_of_the_visualiser() {
    let (mut shell, mut h) = on_stage("stage-touch", 412, 880, true);
    shell.show.open();
    play(&mut shell, &mut h, 4.0);
    assert!(h.find("Leave visualiser").is_none());
    h.tap(vec2(200.0, 300.0));
    play(&mut shell, &mut h, 0.4);
    let leave = at(&h, "Leave visualiser");
    // Another tap puts them away.
    h.tap(vec2(200.0, 300.0));
    play(&mut shell, &mut h, 0.8);
    assert!(h.find("Leave visualiser").is_none());
    h.tap(vec2(200.0, 300.0));
    play(&mut shell, &mut h, 0.4);
    h.tap(leave.center());
    play(&mut shell, &mut h, 0.3);
    assert!(!shell.show.is_on(&shell.desk));
}

#[test]
fn the_start_page_offers_to_install_where_a_browser_does() {
    let (mut shell, mut h) = home("install", 0);
    for (w, tall) in [(1440, 900), (390, 800)] {
        h.resize(w, tall);
        h.can_install(false);
        play(&mut shell, &mut h, 0.3);
        assert!(h.find("Install").is_none() && h.find("Open…").is_some());
        h.can_install(true);
        play(&mut shell, &mut h, 0.3);
        let card = at(&h, "Install");
        assert!(card.x >= 0.0 && card.right() <= w as f32, "{card:?}");
        assert!(!h.wants_install());
        h.click(card.center()).frame(&mut shell);
        assert!(h.wants_install());
        h.frame(&mut shell);
        assert!(!h.wants_install());
    }
}

#[test]
fn a_wish_for_the_full_screen_survives_a_quick_key() {
    struct Asks;
    impl App for Asks {
        fn frame(&mut self, ui: &mut innards_ui::Ui) {
            if ui.key_pressed(innards_ui::Key::Char('f')) {
                ui.request_full_screen(true);
            }
        }
    }
    let mut h = Headless::new(400, 300, 1.0).expect("headless");
    // Pressed and let go before the next picture.
    h.key("f").frame(&mut Asks);
    assert_eq!(h.wants_full_screen(), Some(true));
    // Once: who says no isn't asked again and again.
    h.frame(&mut Asks);
    assert_eq!(h.wants_full_screen(), None);
}

fn settle(shell: &mut Shell, h: &mut Headless) {
    for _ in 0..4 {
        h.wait(200).frame(shell);
    }
}

#[test]
fn a_pack_is_made_given_away_and_kept_by_somebody_else() {
    let (mut shell, mut h) = home("donor", 0);
    shell.desk.open(fixture::song(), None);
    settle(&mut shell, &mut h);
    // One instrument, with a name on it, as a gift.
    let id = shell.desk.p.tracks.iter().find_map(|t| t.instrument.as_ref()).expect("instrument").id;
    shell.desk.giving = Some(crate::desk::Giving::One(id));
    settle(&mut shell, &mut h);
    h.click_on("pack name").key("cmd+a").type_text("Night: organ");
    h.key("tab").key("cmd+a").type_text("Robin");
    settle(&mut shell, &mut h);
    h.click_on("I'm an organ donor.");
    settle(&mut shell, &mut h);
    picture(&mut h, "pack-make");
    let dir = shell.desk.library.root().to_path_buf();
    shell.answer(dir.join("Gift"));
    h.click_on("Save it…");
    settle(&mut shell, &mut h);
    let file = dir.join("Gift.organ");
    assert!(file.exists(), "{:?}", shell.desk.notices);
    assert_eq!(crate::packs::maker(&shell.desk.library), "Robin");

    // Somebody else drops it on their song, and keeps it.
    let (mut shell, mut h) = home("friend", 0);
    shell.desk.open(fixture::song(), None);
    settle(&mut shell, &mut h);
    let before = shell.desk.p.tracks.len();
    h.event(innards_ui::Event::FilesDropped(vec![file.clone()]));
    settle(&mut shell, &mut h);
    assert!(h.find("donor card").is_some());
    picture(&mut h, "pack-card");
    h.click_on("Keep it");
    settle(&mut shell, &mut h);
    assert_eq!(shell.desk.p.tracks.len(), before, "nobody asked to add it");
    let kept = shell.desk.packs.all().to_vec();
    assert_eq!((kept.len(), kept[0].card.maker.as_str(), kept[0].card.donor), (1, "Robin", true));
    assert_eq!(kept[0].organs[0].name, "Night: organ");
    assert!(shell.browser_open);
    settle(&mut shell, &mut h);
    // Two of that name: the pack and what is in it.
    picture(&mut h, "pack-browser");
    let all: Vec<Rect> = h.names().filter(|n| n.0 == "Night: organ").map(|n| n.1).collect();
    let row = all.iter().max_by(|a, b| a.y.total_cmp(&b.y)).expect("listed");
    shell.desk.sel.track = None;
    h.double_click(row.center());
    settle(&mut shell, &mut h);
    assert_eq!(shell.desk.p.tracks.len(), before + 1);
    assert_eq!(shell.desk.can_undo(), Some("Add Night: organ"));
    // A gift carries no strings.
    let mut from = Vec::new();
    shell.desk.p.devices().for_each(|d| crate::packs::origins(&d.patch, &mut from));
    assert!(from.is_empty());

    // Away with it again, after a second thought.
    shell.desk.arrived.push_back(kept[0].path.clone());
    settle(&mut shell, &mut h);
    h.click_on("Remove it");
    settle(&mut shell, &mut h);
    assert_eq!(shell.desk.packs.all().len(), 1);
    h.click_on("Yes, remove it");
    settle(&mut shell, &mut h);
    assert!(shell.desk.packs.all().is_empty() && file.exists());
}

#[test]
fn a_pack_in_the_making_is_not_forgotten() {
    let (mut shell, mut h) = home("making", 0);
    shell.desk.open(fixture::song(), None);
    settle(&mut shell, &mut h);
    let ids: Vec<u64> = shell.desk.p.tracks.iter().filter_map(|t| Some(t.instrument.as_ref()?.id)).collect();
    let give = |shell: &mut Shell, h: &mut Headless, id: u64| {
        shell.desk.giving = Some(crate::desk::Giving::One(id));
        settle(shell, h);
    };
    let named = |shell: &Shell| shell.donor.name().map(str::to_string);
    give(&mut shell, &mut h, ids[0]);
    h.click_on("pack name").key("cmd+a").type_text("Night organ");
    settle(&mut shell, &mut h);
    // The file panel is cancelled, or the file can't be written.
    h.click_on("Save it…");
    settle(&mut shell, &mut h);
    assert!(h.find("Save it…").is_some() && named(&shell).as_deref() == Some("Night organ"));
    let file = shell.desk.library.root().join("no folder");
    std::fs::create_dir_all(shell.desk.library.root()).expect("temp");
    std::fs::write(&file, "x").expect("temp");
    shell.answer(file.join("nowhere"));
    h.click_on("Save it…");
    settle(&mut shell, &mut h);
    assert!(h.find("Save it…").is_some() && named(&shell).as_deref() == Some("Night organ"));
    // Another question comes over it.
    shell.desk.rename("Changed");
    assert!(!shell.close_requested());
    settle(&mut shell, &mut h);
    assert!(h.find("Don't save").is_some() && h.find("Save it…").is_none());
    h.click_on("Cancel");
    settle(&mut shell, &mut h);
    assert!(h.find("Save it…").is_some() && named(&shell).as_deref() == Some("Night organ"));
    // Put away by mistake, it goes on where it was, but not for another.
    h.key("escape");
    settle(&mut shell, &mut h);
    assert_eq!(named(&shell), None);
    give(&mut shell, &mut h, ids[0]);
    assert_eq!(named(&shell).as_deref(), Some("Night organ"));
    h.key("escape");
    settle(&mut shell, &mut h);
    give(&mut shell, &mut h, ids[1]);
    assert_ne!(named(&shell).as_deref(), Some("Night organ"));
    // Another song opens behind it: what was ticked goes into the pack.
    let made_of = shell.desk.p.device(ids[1]).expect("there").1.patch.clone();
    shell.desk.open(Project::new("Empty", 90.0), None);
    settle(&mut shell, &mut h);
    let to = shell.desk.library.root().join("Second");
    shell.answer(to.clone());
    h.click_on("Save it…");
    settle(&mut shell, &mut h);
    let o = innards_song::pack::Opened::at(&to.with_extension("organ")).expect("opens");
    assert_eq!(o.organs[0].chain[0].patch.name, made_of.name);
    assert!(h.find("Save it…").is_none());
}

#[test]
fn what_is_added_from_the_start_page_is_shown() {
    let (mut shell, mut h) = song("added");
    shell.desk.surface_to(0);
    settle(&mut shell, &mut h);
    let dir = shell.desk.library.root().to_path_buf();
    shell.desk.arrived.push_back(crate::packs::tests::someone_elses(&dir, true));
    settle(&mut shell, &mut h);
    let song = |shell: &Shell| shell.desk.place() == &Place::Song;
    assert!(!song(&shell));
    if h.find("Only add it here").is_some() {
        h.click_on("Only add it here");
        settle(&mut shell, &mut h);
        assert!(song(&shell) && shell.desk.can_undo().is_some());
    }
}

#[test]
fn nobody_donates_the_organs_of_others() {
    let (mut shell, mut h) = home("strings", 0);
    shell.desk.open(fixture::song(), None);
    let dir = shell.desk.library.root().to_path_buf();
    let file = crate::packs::tests::someone_elses(&dir, false);
    let at = shell.desk.packs.keep(&shell.desk.library, &file).expect("kept");
    shell.desk.sel.track = None;
    shell.desk.put_organ(&at, 0, crate::desk::Room::Free);
    let t = shell.desk.p.tracks.last().expect("track").clone();
    assert_eq!((t.name.as_str(), t.inserts.len()), ("Door", 1));
    assert!(shell.desk.p.samples.get("knock").is_some());
    shell.desk.giving = Some(crate::desk::Giving::One(t.instrument.as_ref().expect("instrument").id));
    settle(&mut shell, &mut h);
    h.click_on("I'm an organ donor.");
    settle(&mut shell, &mut h);
    picture(&mut h, "pack-strings");
    shell.answer(dir.join("Mine"));
    h.click_on("Save it…");
    settle(&mut shell, &mut h);
    let o = innards_song::pack::Opened::at(&dir.join("Mine.organ")).expect("opens");
    assert!(!o.card.donor);
    assert_eq!(o.organs[0].chain.len(), 2);
    assert_eq!(o.organs[0].chain[0].patch.meta.from[0].work, "“House” by Kim");
}

/// Some licences ask to be named and kept wherever their work goes.
#[test]
fn what_is_shared_alike_stays_so_and_names_everybody() {
    use innards_song::pack::{Opened, Pack};
    let (mut shell, mut h) = home("alike", 0);
    shell.desk.open(fixture::song(), None);
    let dir = shell.desk.library.root().to_path_buf();
    let file = crate::packs::tests::someone_elses(&dir, false);
    let mut theirs: Pack = Opened::at(&file).expect("opens").whole();
    (theirs.card.alike, theirs.card.terms) = (true, "A design by Lee, CC BY-SA 3.0".into());
    theirs.save(&file).expect("saved");
    shell.desk.arrived.push_back(file.clone());
    settle(&mut shell, &mut h);
    picture(&mut h, "pack-alike-card");
    h.click_on("Not now");
    settle(&mut shell, &mut h);
    let at = shell.desk.packs.keep(&shell.desk.library, &file).expect("kept");
    shell.desk.sel.track = None;
    shell.desk.put_organ(&at, 0, crate::desk::Room::Free);
    let id = shell.desk.p.tracks.last().and_then(|t| t.instrument.as_ref()).expect("instrument").id;
    crate::packs::sign_as(&shell.desk.library, "Robin");
    shell.desk.giving = Some(crate::desk::Giving::One(id));
    settle(&mut shell, &mut h);
    // There is nothing to choose.
    h.click_on("I'm an organ donor.");
    settle(&mut shell, &mut h);
    picture(&mut h, "pack-alike");
    shell.answer(dir.join("Mine"));
    h.click_on("Save it…");
    settle(&mut shell, &mut h);
    let o = Opened::at(&dir.join("Mine.organ")).expect("opens");
    assert!(o.card.alike && !o.card.donor);
    let lee = |o: &innards_engine::graph::Origin| o.work == "“House” by Kim" && o.alike && o.words.contains("Lee");
    assert!(o.card.credits.iter().all(lee) && o.card.credits.len() == 1);
    assert!(o.organs[0].chain[0].patch.meta.from.iter().all(lee));
}

#[test]
fn sharing_alike_can_be_chosen() {
    let (mut shell, mut h) = home("choose-alike", 0);
    shell.desk.open(fixture::song(), None);
    let id = shell.desk.p.tracks.iter().find_map(|t| t.instrument.as_ref()).expect("instrument").id;
    let dir = shell.desk.library.root().to_path_buf();
    crate::packs::sign_as(&shell.desk.library, "Robin");
    shell.desk.giving = Some(crate::desk::Giving::One(id));
    settle(&mut shell, &mut h);
    h.click_on("I'm an organ donor.");
    settle(&mut shell, &mut h);
    // One takes the other's place.
    h.click_on("Free, if they name me and share alike.");
    settle(&mut shell, &mut h);
    picture(&mut h, "pack-choose-alike");
    shell.answer(dir.join("Free"));
    h.click_on("Save it…");
    settle(&mut shell, &mut h);
    let card = innards_song::pack::Opened::at(&dir.join("Free.organ")).expect("opens").card;
    assert!(card.alike && !card.donor && card.terms.is_empty() && card.credits.is_empty(), "{card:?}");
}

#[test]
fn packs_fit_on_a_phone() {
    let (mut shell, _) = home("donor-phone", 0);
    let mut h = Headless::new(412, 860, 1.0).expect("headless");
    shell.desk.open(fixture::song(), None);
    let id = shell.desk.p.tracks.iter().find_map(|t| t.instrument.as_ref()).expect("instrument").id;
    shell.desk.giving = Some(crate::desk::Giving::One(id));
    settle(&mut shell, &mut h);
    picture(&mut h, "pack-make-phone");
    let dir = shell.desk.library.root().to_path_buf();
    shell.answer(dir.join("Pocket"));
    let window = h.ui().window();
    h.move_to(window.center()).event(innards_ui::Event::Scroll { delta: vec2(0.0, -2000.0), precise: true });
    settle(&mut shell, &mut h);
    picture(&mut h, "pack-make-phone-end");
    h.click_on("Save it…");
    settle(&mut shell, &mut h);
    // As from the Finder.
    shell.files_opened(&[dir.join("Pocket.organ")]);
    settle(&mut shell, &mut h);
    picture(&mut h, "pack-card-phone");
    let keep = at(&h, "Keep it");
    assert!(keep.right() <= window.right() && keep.bottom() <= window.bottom());
    h.click(keep.center());
    settle(&mut shell, &mut h);
    assert_eq!(shell.desk.packs.all().len(), 1);
}

#[test]
fn a_controller_is_linked_from_a_knobs_menu() {
    let mut desk = Desk::offline();
    desk.open(crate::fixture::song(), None);
    let (mut shell, mut h) = (Shell::new(desk), Headless::new(1440, 900, 1.0).expect("headless"));
    h.settle(&mut shell, 800);
    let go = |shell: &mut Shell, h: &mut Headless| {
        shell.desk.run(1.0 / 60.0);
        h.wait(16).frame(shell);
    };
    let turn = |shell: &mut Shell, h: &mut Headless, values: &[u8]| {
        for v in values {
            shell.desk.pretend_turn(21, *v);
            go(shell, h);
        }
    };
    let ask = |shell: &mut Shell, h: &mut Headless| {
        let knob = at(h, "cutoff").center();
        h.right_click(knob);
        h.settle(shell, 300);
        h.click_on("Move it with a controller…");
        h.settle(shell, 300);
        assert!(shell.desk.learning().is_some());
    };
    let place = shell.desk.place().clone();
    let links = |shell: &Shell| shell.desk.p.all_tracks().map(|t| t.all_links().count()).sum::<usize>();
    // Esc is for the question, and for nothing else.
    ask(&mut shell, &mut h);
    h.key("escape");
    h.settle(&mut shell, 300);
    assert!(shell.desk.learning().is_none() && *shell.desk.place() == place && links(&shell) == 0);
    ask(&mut shell, &mut h);
    h.click_on("Cancel");
    h.settle(&mut shell, 300);
    assert!(shell.desk.learning().is_none());
    ask(&mut shell, &mut h);
    turn(&mut shell, &mut h, &[10, 11, 12, 13]);
    (0..40).for_each(|_| go(&mut shell, &mut h));
    assert_eq!((shell.desk.learning().is_none(), links(&shell)), (true, 1));
    let mark = at(&h, "controller of cutoff");
    assert!(mark.center().distance(at(&h, "cutoff").center()) < 60.0);
    turn(&mut shell, &mut h, &[60, 1, 127]);
    let track = shell.desk.sel.track.expect("the one in the dock");
    let cutoff = |shell: &Shell| shell.desk.p.track(track).unwrap().devices().find_map(|d| d.params.get("cutoff").copied());
    assert_eq!(cutoff(&shell), Some(16_000.0));
    let knob = at(&h, "cutoff").center();
    h.right_click(knob);
    h.settle(&mut shell, 300);
    h.click_on("Forget the controller (CC 21)");
    h.settle(&mut shell, 300);
    assert_eq!(links(&shell), 0);
    assert!(h.find("controller of cutoff").is_none());
    turn(&mut shell, &mut h, &[50, 40]);
    assert_eq!(cutoff(&shell), Some(16_000.0));
    // Faders have it, too.
    shell.desk.dock = Dock::Mixer;
    h.settle(&mut shell, 400);
    let name = shell.desk.p.tracks[0].name.clone();
    let fader = at(&h, &format!("{name} volume")).center();
    h.right_click(fader);
    h.settle(&mut shell, 300);
    h.click_on("Move it with a controller…");
    h.settle(&mut shell, 300);
    turn(&mut shell, &mut h, &[10, 11, 12, 13]);
    (0..40).for_each(|_| go(&mut shell, &mut h));
    assert!(shell.desk.p.tracks[0].link(&innards_song::Target::Gain).is_some());
}

#[test]
fn midi_files_go_out_and_come_back_by_command() {
    let mut desk = Desk::offline();
    desk.library = library("midi", 0);
    desk.open(crate::fixture::song(), None);
    let (mut shell, mut h) = (Shell::new(desk), Headless::new(1300, 800, 1.0).expect("headless"));
    h.settle(&mut shell, 800);
    let file = std::env::temp_dir().join(format!("innards-by-command-{}.mid", std::process::id()));
    let command = |shell: &mut Shell, h: &mut Headless, name: &str| {
        shell.answer(file.clone());
        h.key("cmd+k");
        h.settle(shell, 300);
        h.type_text(name);
        h.settle(shell, 300);
        h.key("enter");
        h.settle(shell, 600);
    };
    command(&mut shell, &mut h, "Export MIDI file");
    assert!(std::fs::read(&file).unwrap().starts_with(b"MThd"));
    let was = shell.desk.p.clone();
    let top = shell.desk.can_undo().map(str::to_string);
    let bar = was.bar();
    shell.desk.locate(bar * 4);
    command(&mut shell, &mut h, "Import MIDI file");
    let p = &shell.desk.p;
    assert!(p.tracks.len() > was.tracks.len());
    assert_eq!(p.tempo, was.tempo);
    let new = p.tracks.iter().filter(|t| was.track(t.id).is_none());
    assert!(new.flat_map(|t| &t.clips).all(|c| c.start >= bar * 4));
    shell.desk.undo();
    assert_eq!(shell.desk.p.tracks.len(), was.tracks.len());
    assert_eq!(shell.desk.can_undo().map(str::to_string), top);
    // From the start screen it is a song of its own.
    let (mut shell, mut h) = home("midi2", 0);
    command(&mut shell, &mut h, "Import MIDI file");
    arrive(&mut shell, &mut h);
    assert_eq!(shell.desk.place(), &Place::Song);
    assert!(!shell.desk.p.tracks.is_empty());
    std::fs::write(&file, b"MThd nonsense").unwrap();
    let was = shell.desk.p.tracks.len();
    let top = shell.desk.can_undo().map(str::to_string);
    command(&mut shell, &mut h, "Import MIDI file");
    assert_eq!((shell.desk.p.tracks.len(), shell.desk.can_undo().map(str::to_string)), (was, top));
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn letter_keys_let_go_when_something_else_gets_the_keys() {
    use innards_ui::{Event, Key, Mods};
    let mut desk = Desk::offline();
    desk.open(fixture::song(), None);
    let mut shell = Shell::new(desk);
    let mut h = Headless::new(1440, 900, 1.0).expect("headless");
    h.wait(300).frame(&mut shell);
    h.key("cmd+shift+k").frame(&mut shell);
    let held = |shell: &mut Shell, h: &mut Headless| {
        for _ in 0..3 {
            h.wait(16).frame(shell);
            shell.desk.run(0.02);
        }
        shell.desk.held.iter().filter(|v| **v > 0.0).count()
    };
    // Another window comes to the front, and gets the key's release.
    h.key_event(Key::Char('a'), true, Mods::NONE);
    assert_eq!(held(&mut shell, &mut h), 1);
    h.event(Event::FocusLost);
    assert_eq!(held(&mut shell, &mut h), 0);
    // Or somebody begins to type a command meanwhile.
    h.key_event(Key::Char('d'), true, Mods::NONE);
    assert_eq!(held(&mut shell, &mut h), 1);
    h.key("cmd+k");
    held(&mut shell, &mut h);
    h.key_event(Key::Char('d'), false, Mods::NONE);
    assert_eq!(held(&mut shell, &mut h), 0);
}

#[test]
fn a_sampler_takes_sounds_and_leaves_packs_and_tunes_to_others() {
    use innards_ui::Event;
    let dir = std::env::temp_dir().join(format!("innards-dropped-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp");
    let pack = crate::packs::tests::someone_elses(&dir, true);
    let mut desk = Desk::offline();
    desk.library = library("dropped", 0);
    desk.open(fixture::groove(), None);
    let (midi, wav) = (dir.join("Tune.mid"), dir.join("Knock.wav"));
    desk.export_midi(&midi);
    let knock = innards_dsp::Sample::mono("Knock", 48_000.0, vec![0.5; 4800]);
    knock.save_wav(&wav).expect("temp");
    // The first sampler with zones of its own.
    let zones = desk.p.tracks.iter().flat_map(|t| &t.instrument).find_map(|d| {
        let node = d.patch.nodes.iter().find(|n| matches!(&n.kind, innards_engine::NodeKind::Prim(innards_engine::Prim::Kernel(k)) if k.kind == "sampler"))?;
        Some(Place::Zones { device: d.id, path: vec![], node: node.id })
    });
    desk.go([Place::Song, zones.expect("a sampler")]);
    let mut shell = Shell::new(desk);
    let mut h = Headless::new(1440, 900, 1.0).expect("headless");
    h.wait(600).frame(&mut shell);
    let map = at(&h, "zone map").center();
    let tracks = shell.desk.p.tracks.len();
    let mut drop = |shell: &mut Shell, f: &std::path::Path| {
        h.move_to(map).frame(shell);
        h.event(Event::FilesDropped(vec![f.into()])).frame(shell);
        h.wait(50).frame(shell);
    };
    drop(&mut shell, &wav);
    assert!(shell.desk.p.samples.get("Knock").is_some() && shell.desk.p.tracks.len() == tracks, "a sound is taken");
    drop(&mut shell, &midi);
    assert!(shell.desk.p.tracks.len() > tracks, "a tune becomes tracks");
    drop(&mut shell, &pack);
    assert!(h.ui().any_popup_open(), "a pack is looked into");
    let _ = std::fs::remove_dir_all(dir);
}

/// A card tells how late a microphone is in a browser: by itself once, and
/// again when something is wrong.
#[test]
fn a_card_tells_how_late_the_microphone_is() {
    use crate::audio;
    use crate::delay::Delay;
    let (mut shell, mut h) = home("check", 0);
    shell.desk.new_song();
    arrive(&mut shell, &mut h);
    let t = shell.desk.edit("track", |p| p.add_track("Voice", innards_song::TrackKind::Audio, 0.0));
    let quiet = |shell: &mut Shell, h: &mut Headless| {
        for _ in 0..3 {
            h.wait(300).frame(shell);
        }
        h.find("microphone check").is_none()
    };
    let wire = Delay { out: 0.01, late: 0.02, ahead: 0.1, ..Default::default() };
    audio::DELAY.set(Some(wire));
    assert!(quiet(&mut shell, &mut h), "nobody uses it");
    shell.desk.hear_live(t);
    assert!(!quiet(&mut shell, &mut h), "nobody has measured");
    let card = at(&h, "microphone check");
    assert!(card.h > 150.0 && card.right() < 1440.0 && card.bottom() < 900.0);
    h.click_on("Measure").frame(&mut shell);
    assert!(audio::is_measuring());
    h.click_on("Close").frame(&mut shell);
    audio::DELAY.set(Some(Delay { sure: true, ..wire }));
    assert!(quiet(&mut shell, &mut h), "once is enough");
    audio::DELAY.set(Some(Delay { sure: true, gaps: 4, ..wire }));
    assert!(!quiet(&mut shell, &mut h), "it can't keep up");
    h.click_on("Close").frame(&mut shell);
    assert!(quiet(&mut shell, &mut h), "it was told");
}

#[test]
fn a_song_is_saved_beside_its_name_and_the_start_screen_calls_it_that() {
    let (mut shell, mut h, dir) = kept("save-button");
    let song = dir.join("Mine.innards");
    shell.desk.rename("Another | name");
    h.frame(&mut shell).click_on("Save song").frame(&mut shell).frame(&mut shell);
    saved(&mut shell, &mut h);
    assert!(!shell.desk.is_dirty());
    assert_eq!(title_in(&song), "Another | name");
    assert_eq!(shell.desk.library.names()[&song], "Another | name");
    h.click_on("depth Home").frame(&mut shell);
    // Its file is still the one it was.
    for _ in 0..1000 {
        h.wait(300).frame(&mut shell);
        if h.find("Another | name").is_some() {
            assert!(h.find("Mine").is_none());
            let _ = std::fs::remove_dir_all(dir);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("still called by its file");
}

#[test]
fn the_song_menu_offers_what_can_be_done_with_the_whole_song() {
    let (mut shell, mut h, dir) = kept("song-menu");
    h.frame(&mut shell).click_on("Song menu").frame(&mut shell).wait(300).frame(&mut shell);
    h.click_on("Export audio…").frame(&mut shell).wait(300).frame(&mut shell);
    assert!(shell.dialogs.export_open);
    let _ = std::fs::remove_dir_all(dir);
}
