//! Files from strangers, damaged or made to do harm: whatever is in one, it
//! is refused or it plays, and neither takes long. See `docs/FORMAT.md`.
//!
//! `ROUNDS=200 SEED=7 cargo test --release -p innards-content --test strangers -- --nocapture`
//! looks harder than the usual run.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use innards_content::factory;
use innards_dsp::kernel::Rng;
use innards_engine::{CompileOptions, compile::{ParamRegistry, compile}, file as device};
use innards_song::pack::{Opened, Pack};
use innards_song::{Project, RenderOptions, file, render, zip};

const NASTY: &[&str] = &[
    "0", "-1", "1", "0.5", "1e30", "-1e30", "1e-30", "inf", "-inf", "NaN", "255", "256", "65536", "4294967295", "4294967296",
    "9223372036854775807", "-9223372036854775808", "18446744073709551615", "1000000", "-1000000", "\"\"", "()", "[]", "None", "Some(1)", "true",
];

fn pick(r: &mut Rng, n: usize) -> usize {
    r.next_u32() as usize % n.max(1)
}

/// Where the numbers of a text are.
fn numbers(text: &str) -> Vec<(usize, usize)> {
    let b = text.as_bytes();
    let part = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_' | b'"');
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let from = i;
        while i < b.len() && part(b[i]) {
            i += 1;
        }
        if i > from && (b[from].is_ascii_digit() || b[from] == b'-') {
            out.push((from, i));
        }
        i += (i == from) as usize;
    }
    out
}

/// Something about the text is different now.
fn harm(text: &str, r: &mut Rng) -> String {
    let mut text = text.to_string();
    for _ in 0..1 + pick(r, 3) {
        let numbers = numbers(&text);
        match pick(r, 12) {
            0 => {
                let lines: Vec<&str> = text.lines().collect();
                let gone = pick(r, lines.len());
                text = lines.iter().enumerate().filter(|l| l.0 != gone).map(|l| *l.1).collect::<Vec<_>>().join("\n");
            }
            1 => {
                let mut lines: Vec<&str> = text.lines().collect();
                let twice = pick(r, lines.len());
                lines.insert(twice, lines[twice]);
                text = lines.join("\n");
            }
            2 => {
                let mut at = pick(r, text.len());
                while !text.is_char_boundary(at) {
                    at -= 1;
                }
                text.truncate(at);
            }
            // One number becomes another one of the file.
            3 | 4 if !numbers.is_empty() => {
                let (a, b) = (numbers[pick(r, numbers.len())], numbers[pick(r, numbers.len())]);
                let new = text[b.0..b.1].to_string();
                text.replace_range(a.0..a.1, &new);
            }
            _ if !numbers.is_empty() => {
                let a = numbers[pick(r, numbers.len())];
                text.replace_range(a.0..a.1, NASTY[pick(r, NASTY.len())]);
            }
            _ => {}
        }
    }
    text
}

fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(default)
}

/// Do it with every seed, and say which ones went wrong.
fn all(what: &str, rounds: u64, f: impl Fn(&mut Rng) -> bool + Sync) {
    let (from, n) = (setting("SEED", 1) * 100_000, setting("ROUNDS", 1) * rounds);
    let (next, opened, wrong) = (AtomicU64::new(from), AtomicU64::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed >= from + n {
                        return;
                    }
                    let begun = Instant::now();
                    let done = catch_unwind(AssertUnwindSafe(|| f(&mut Rng::new(seed))));
                    let took = begun.elapsed();
                    if done.is_err() {
                        wrong.lock().expect("lock").push(format!("{seed}: a panic"));
                    } else if took > Duration::from_secs(20) {
                        wrong.lock().expect("lock").push(format!("{seed}: took {took:.1?}"));
                    }
                    opened.fetch_add(matches!(done, Ok(true)) as u64, Ordering::Relaxed);
                }
            });
        }
    });
    let wrong = wrong.into_inner().expect("lock");
    println!("{what}: {} of {n} opened all the same", opened.into_inner());
    assert!(wrong.is_empty(), "{what}: {}\n{}", wrong.len(), wrong.join("\n"));
}

fn old(name: &str) -> Vec<(String, Vec<u8>)> {
    let at = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/old/0.2/");
    zip::read(&std::fs::read(format!("{at}{name}")).expect("an old file")).expect("a zip file")
}

fn place(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("innards-strangers-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    dir.join(name)
}

fn plays(p: &Project) {
    let (_, _) = (p.end(), p.bar());
    let map = p.tempo_map();
    let _ = map.seconds(p.end() as f64);
    let o = RenderOptions { range: Some((0, 240)), tail: 0.0, helpers: 0, ..Default::default() };
    render(p, &o, |done| done < 1.0);
}

#[test]
fn damaged_devices_do_no_harm() {
    let devices = old("devices.zip");
    all("devices", 1500, |r| {
        let text = String::from_utf8(devices[pick(r, devices.len())].1.clone()).expect("text");
        let Ok(p) = device::load(&harm(&text, r)) else { return false };
        // Again as it would be saved.
        device::load(&device::save(&p)).expect("what was opened can be saved and opened");
        let _ = compile(&p, &CompileOptions::new(48_000.0, 8), &mut ParamRegistry::default());
        true
    });
}

#[test]
fn damaged_songs_do_no_harm() {
    let songs: Vec<String> = ["americana", "chip", "ambient"]
        .iter()
        .map(|n| String::from_utf8(old(&format!("{n}.innards")).into_iter().find(|f| f.0 == "project.ron").expect("a song").1).expect("text"))
        .collect();
    all("songs", 160, |r| {
        let text = harm(&songs[pick(r, songs.len())], r);
        let at = place(&format!("{}.innards", r.next_u32()));
        std::fs::write(&at, zip::write(&[("project.ron".into(), text.into_bytes())]).expect("packed")).expect("written");
        let p = file::load(&at, factory::get);
        std::fs::remove_file(&at).expect("gone");
        let Ok(p) = p else { return false };
        plays(&p);
        true
    });
}

#[test]
fn damaged_packs_do_no_harm() {
    let song = place("whole.innards");
    std::fs::write(&song, zip::write(&old("chip.innards")).expect("packed")).expect("written");
    let p = file::load(&song, factory::get).expect("a song");
    let organs = p.tracks.iter().filter_map(|t| t.instrument.clone()).map(|d| innards_song::pack::Organ { name: d.name.clone(), chain: vec![d], ..Default::default() });
    let mut pack = Pack { organs: organs.collect(), sounds: vec!["tone".into()], ..Default::default() };
    let tone = innards_dsp::Sample::mono("tone", 48_000.0, (0..4000).map(|i| (i as f32 * 0.1).sin()).collect());
    pack.samples.insert("tone", std::sync::Arc::new(tone));
    let files = zip::read(&pack.bytes().expect("packed")).expect("a zip file");
    all("packs", 600, |r| {
        let mut files = files.clone();
        let i = files.iter().position(|f| f.0 == "pack.ron").expect("a text");
        files[i].1 = harm(std::str::from_utf8(&files[i].1).expect("text"), r).into_bytes();
        let mut bytes = zip::write(&files).expect("packed");
        // Now and then the file around it is damaged, too.
        for _ in 0..pick(r, 8).saturating_sub(5) {
            let at = pick(r, bytes.len());
            bytes[at] = r.next_u32() as u8;
        }
        let at = place(&format!("{}.transplant", r.next_u32()));
        std::fs::write(&at, bytes).expect("written");
        let o = Opened::at(&at);
        std::fs::remove_file(&at).expect("gone");
        let Ok(o) = o else { return false };
        let _ = o.size();
        let mut p = Project::default();
        let t = p.add_track("t", innards_song::TrackKind::Instrument, 0.0);
        let all = o.whole();
        for organ in &all.organs {
            let mut chain = innards_song::pack::take_in(&mut p, organ, |n| all.samples.get(n).cloned()).into_iter();
            p.track_mut(t).expect("track").instrument = chain.next();
        }
        plays(&p);
        true
    });
}

/// The text of a pack with these sounds, all of them in the file `zeros.ron`,
/// which is packed because of its name.
fn pack_of(sounds: usize, listed: usize) -> String {
    let empty = zip::read(&Pack::default().bytes().expect("packed")).expect("a zip file");
    let text = String::from_utf8(empty[0].1.clone()).expect("text");
    let defs: String = (0..sounds).map(|i| format!("(name: \"s{i}\", file: Some(\"zeros.ron\"), root: 60.0),")).collect();
    let names: String = (0..listed).map(|i| format!("\"n{i}\",")).collect();
    let text = text.replace("samples: []", &format!("samples: [{defs}]")).replace("sounds: []", &format!("sounds: [{names}]"));
    assert!(text.contains("samples: [") && text.contains("sounds: ["));
    text
}

#[test]
fn small_packs_do_not_become_huge_ones() {
    let mut wav = std::io::Cursor::new(Vec::new());
    innards_dsp::Sample::mono("", 48_000.0, vec![0.0; 4 << 20]).write_wav(&mut wav).expect("a sound");
    let zeros = ("samples/zeros.ron".to_string(), wav.into_inner());
    let at = place("zeros.transplant");
    let open = |text: String| {
        let bytes = zip::write(&[("pack.ron".into(), text.into_bytes()), zeros.clone()]).expect("packed");
        assert!(bytes.len() < 4 << 20, "{}", bytes.len());
        std::fs::write(&at, bytes).expect("written");
        let begun = Instant::now();
        let o = Opened::at(&at);
        assert!(begun.elapsed() < Duration::from_secs(10), "{:?}", begun.elapsed());
        o
    };
    // 16 MB of silence are fine, but not a hundred times.
    let mut o = open(pack_of(2, 2)).unwrap_or_else(|e| panic!("{e}"));
    assert!(o.size() > 32 << 20 && o.sound("s1").is_some_and(|s| s.len() == 4 << 20));
    assert!(open(pack_of(100, 0)).is_err_and(|e| e.contains("far more sound")));
    // Lists without end.
    assert!(open(pack_of(100_000, 100_000)).is_err_and(|e| e.contains("too many sounds")));
    assert!(open(pack_of(2, 400_000)).is_ok());
    std::fs::remove_file(&at).expect("gone");
}
