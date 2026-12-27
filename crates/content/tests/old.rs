//! What older versions wrote has to open for good, and to sound as it did:
//! see `docs/FORMAT.md`. The files in `tests/old/VERSION` were made by that
//! version (`examples/keep.rs`) and never change.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use innards_content::{factory, promise, songs};
use innards_engine::{CompileOptions, compile::{ParamRegistry, compile}, file as device};
use innards_song::{Project, file, pack::Opened, zip};

/// The folders of all versions that kept a file of this name.
fn versions(with: &str) -> Vec<PathBuf> {
    let all = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/old")).expect("old files");
    let all: Vec<_> = all.flatten().map(|d| d.path()).filter(|d| d.join(with).is_file()).collect();
    assert!(!all.is_empty(), "{with}");
    all
}

/// Do several things at once.
fn at_once<T: Sync>(all: &[T], f: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while let Some(x) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    f(x);
                }
            });
        }
    });
}

/// Names may be added, and sockets after the last one. What is there stays.
#[test]
fn everything_keeps_its_name_and_place() {
    let now = promise::names();
    let words = |l: &str| -> Vec<String> { l.split('\t').map(str::to_string).collect() };
    let now: Vec<Vec<String>> = now.lines().map(words).collect();
    for v in versions("names.txt") {
        let old = std::fs::read_to_string(v.join("names.txt")).expect("names");
        let scales = |of: &[Vec<String>]| of.iter().filter(|w| w[0] == "scale").cloned().collect::<Vec<_>>();
        let old: Vec<Vec<String>> = old.lines().map(words).collect();
        // Songs know scales by their number.
        assert!(scales(&now).starts_with(&scales(&old)));
        for o in &old {
            let n = now.iter().find(|n| n[..2] == o[..2]).unwrap_or_else(|| panic!("{} {} is gone", o[0], o[1]));
            match o[0].as_str() {
                "kernel" => {
                    let ports = |w: &[String]| {
                        let i = w.iter().position(|w| w == "->").expect("an arrow");
                        (w[2..i].to_vec(), w[i + 1..].to_vec())
                    };
                    let ((ins, outs), (new_ins, new_outs)) = (ports(o), ports(n));
                    assert!(new_ins.starts_with(&ins) && new_outs.starts_with(&outs), "{o:?}\n{n:?}");
                }
                "sound" => {
                    let number = |w: &[String], i: usize| w[i].parse::<f32>().expect("a number");
                    let (long, loud) = (number(o, 2) / number(n, 2), number(o, 3) - number(n, 3));
                    assert!((long - 1.0).abs() < 0.02 && loud.abs() < 1.0 && o[4] == n[4], "{o:?}\n{n:?}");
                }
                _ => {}
            }
        }
    }
}

#[test]
fn old_devices_open_and_run() {
    for v in versions("devices.zip") {
        let all = zip::read(&std::fs::read(v.join("devices.zip")).expect("devices")).expect("a zip file");
        assert!(all.len() > 100);
        at_once(&all, |(name, text)| {
            let text = std::str::from_utf8(text).expect("text");
            let p = device::load(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            // Written again it is the same, but for what is new.
            assert_eq!(device::save(&device::load(&device::save(&p)).expect("opens")), device::save(&p), "{name}");
            if !name.starts_with("everything") {
                compile(&p, &CompileOptions::new(48_000.0, 4), &mut ParamRegistry::default()).unwrap_or_else(|e| panic!("{name}: {}", e.0));
            }
        });
    }
}

#[test]
fn old_songs_open_and_sound_as_they_did() {
    let dir = std::env::temp_dir().join(format!("innards-old-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    for v in versions("sounds.txt") {
        let sounds = std::fs::read_to_string(v.join("sounds.txt")).expect("sounds");
        let ids: Vec<&str> = sounds.lines().step_by(3).filter_map(|l| l.split('\t').next()).collect();
        assert!(ids.len() >= 18);
        at_once(&ids, |id| {
            let at = v.join(format!("{id}.innards"));
            let mut p = file::load(&at, factory::get).unwrap_or_else(|e| panic!("{id}: {e}"));
            recordings(id, &mut p);
            assert!(p.missing.is_empty(), "{id}: {:?}", p.missing);
            // Through the present way of writing, too.
            let again = dir.join(format!("{id}.innards"));
            file::save(&p, &again).expect("saved");
            let p = file::load(&again, factory::get).expect("opens again");
            let was = sounds.lines().filter(|l| l.split('\t').next() == Some(id));
            for (was, is) in was.zip(promise::sound(&p)) {
                let was: Vec<f32> = was.split('\t').skip(2).map(|x| x.parse().expect("a number")).collect();
                let loudest = was[1..].iter().copied().fold(-200.0, f32::max);
                for (i, (a, b)) in was.iter().zip(is).enumerate() {
                    // What nobody hears beside the rest may differ.
                    let heard = i == 0 || *a > loudest - 40.0;
                    assert!(!heard || (a - b).abs() < 1.5, "{id} sounds different: {was:?} {is:?}");
                }
            }
        });
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// What is in a zip file, with its text as text.
fn parts(z: &[u8]) -> (String, Vec<(String, Vec<u8>)>) {
    let (text, sounds): (Vec<_>, Vec<_>) = zip::read(z).expect("a zip file").into_iter().partition(|f| f.0.ends_with(".ron"));
    (String::from_utf8(text[0].1.clone()).expect("text"), sounds)
}

/// Everything that can be saved is still read as what it was. A field that has
/// another name now would be read as its default, without a word.
#[test]
fn nothing_in_old_songs_and_packs_is_passed_over() {
    let same = |what: &str, is: &[u8], was: &[u8]| {
        let ((is, sounds), (was, old_sounds)) = (parts(is), parts(was));
        for (i, (a, b)) in is.lines().zip(was.lines()).enumerate() {
            assert_eq!(a, b, "{what}, line {i}");
        }
        assert!(is == was && sounds == old_sounds, "{what}");
    };
    for v in versions("song.innards") {
        let p = file::load(&v.join("song.innards"), factory::get).unwrap_or_else(|e| panic!("{e}"));
        assert!(p.missing.is_empty(), "{:?}", p.missing);
        assert_eq!(Some(p.made_with.as_ref()), v.file_name());
        same("the song", &file::pack(&p).expect("packed"), &file::pack(&promise::song()).expect("packed"));
        for (name, pack) in promise::packs() {
            let old = Opened::at(&v.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(Some(old.made_with.as_ref()), v.file_name());
            same(name, &old.whole().bytes().expect("packed"), &pack.bytes().expect("packed"));
        }
    }
}

/// The same for what came later: once a version that has it is kept, from its
/// folder, and now already from the file it would write.
#[test]
fn nothing_newer_is_passed_over() {
    let all = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/old")).expect("old files");
    let kept = all.flatten().map(|d| d.path().join("newer.innards")).filter(|f| f.is_file());
    let kept = kept.map(|f| file::load(&f, factory::get));
    let now = file::from_text(&file::to_text(&promise::newer()).expect("text"), |_, _| None);
    for p in kept.chain([now]) {
        let p = p.unwrap_or_else(|e| panic!("{e}"));
        let q = promise::newer();
        assert_eq!((p.ends_at, &p.groups), (q.ends_at, &q.groups));
        assert_eq!(p.tracks.iter().map(|t| t.group).collect::<Vec<_>>(), q.tracks.iter().map(|t| t.group).collect::<Vec<_>>());
    }
}

/// They were left out of the files, being large.
fn recordings(id: &str, p: &mut Project) {
    let missing = std::mem::take(&mut p.missing);
    if missing.is_empty() {
        return;
    }
    let now = songs::find(id).map(|s| (s.build)()).expect("a demo");
    for d in missing {
        match now.samples.get(&d.name) {
            Some(s) => p.samples.insert(d.name, s.clone()),
            None => p.missing.push(d),
        }
    }
}
