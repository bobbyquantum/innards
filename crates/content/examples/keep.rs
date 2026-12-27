//! Keeps what this version of innards makes, for all later ones to open:
//! `keep crates/content/tests/old/VERSION`. Done once for every version that
//! writes files another way; what is there already is never made anew.
//!
//! With `small` behind it, only a song and two packs that have everything in
//! them that can be saved, without the demo songs and stock devices: enough
//! for a version that writes something new, but nothing in another way.

use std::fmt::Write;
use std::path::PathBuf;

use innards_content::{promise, songs::SONGS};
use innards_engine::file as device;
use innards_song::{file, zip};

fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).expect("a folder to write to"));
    std::fs::create_dir_all(&dir).expect("a folder");
    let write = |name: &str, data: &[u8]| {
        let at = dir.join(name);
        assert!(!at.exists(), "{} is there already", at.display());
        std::fs::write(&at, data).expect("written");
        println!("{:>9}  {}", data.len(), at.display());
    };
    write("song.innards", &file::pack(&promise::song()).expect("packed"));
    write("newer.innards", &file::pack(&promise::newer()).expect("packed"));
    for (name, p) in promise::packs() {
        write(name, &p.bytes().expect("packed"));
    }
    if std::env::args().nth(2).is_some_and(|a| a == "small") {
        return;
    }
    let mut sounds = String::new();
    for s in SONGS {
        let p = (s.build)();
        // Recordings are large and look the same in every version.
        let mut light = p.clone();
        for name in p.samples.names().iter().filter(|n| !n.starts_with(file::FACTORY)) {
            light.samples.remove(name);
        }
        write(&format!("{}.innards", s.id), &file::pack(&light).expect("packed"));
        for (i, x) in promise::sound(&p).iter().enumerate() {
            let _ = writeln!(sounds, "{}\t{i}\t{}", s.id, x.map(|v| format!("{v:.1}")).join("\t"));
        }
    }
    let stock = innards_devices::devices().map(|d| (format!("{}.device.ron", d.id), (d.build)()));
    let all = stock.chain([("everything.device.ron".to_string(), promise::everything())]);
    let all: Vec<_> = all.map(|(name, p)| (name, device::save(&p).into_bytes())).collect();
    write("devices.zip", &zip::write(&all).expect("packed"));
    write("sounds.txt", sounds.as_bytes());
    write("names.txt", promise::names().as_bytes());
}
