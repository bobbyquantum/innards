//! What a browser would need long to find out about the songs that are built:
//! which sounds they need, and their pictures on the start screen.

use innards::parts::miniature::Miniature;
use innards::views::home::STARTS;
use innards_content::songs::SONGS;
use innards_song::Project;
use innards_song::file::FACTORY;

/// One thing on each line; read by `know` in crates/web/src/lib.rs.
pub fn describe() -> String {
    let mut out = String::new();
    for s in SONGS {
        let p = (s.build)();
        out += &sounds(s.title, &p);
        out += &format!("picture\t{}\t{}\n", s.id, Miniature::of(&p).to_text());
    }
    for s in STARTS {
        out += &sounds(s.name, &(s.build)());
    }
    out
}

fn sounds(title: &str, p: &Project) -> String {
    let mut names = p.samples.names();
    names.retain(|n| n.starts_with(FACTORY));
    names.sort();
    format!("sounds\t{title}\t{}\n", names.join(","))
}
