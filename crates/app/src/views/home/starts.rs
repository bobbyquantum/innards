//! Places to begin: small songs made of whatever stock devices there are.

use innards_content::compose::{self, Composer, grid, mel, voicing};
use innards_song::Project;
use innards_ui::Icon;

use crate::parts::catalogue::{self, Product};

pub struct Start {
    pub name: &'static str,
    pub what: &'static str,
    pub icon: Icon,
    pub build: fn() -> Project,
    /// The devices it needs exist.
    pub possible: fn(&[Product]) -> bool,
}

pub const STARTS: &[Start] = &[
    Start { name: "New song", what: "Empty: begin with any sound.", icon: Icon::File, build: empty, possible: |_| true },
    Start {
        name: "Beat",
        what: "Drums and a bass, looping. Change the pattern.",
        icon: Icon::Drum,
        build: beat,
        possible: |s| find(s, DRUMS).is_some(),
    },
    Start {
        name: "Synth and keys",
        what: "Four chords, a synthesizer to open and keys to play.",
        icon: Icon::Piano,
        build: keys,
        possible: |s| find(s, KEYS).is_some(),
    },
    Start {
        name: "Sing",
        what: "Type words, draw a melody: the computer sings it.",
        icon: Icon::Voice,
        build: sing,
        possible: |s| find(s, VOICE).is_some(),
    },
];

/// Wanted devices, best first, or else any of a category.
type Wanted = (&'static [&'static str], &'static [&'static str]);
const DRUMS: Wanted = (&["kit", "drumkit", "drums"], &["drums"]);
const BASS: Wanted = (&["subline", "squelch"], &["bass"]);
const KEYS: Wanted = (&["tines", "grand", "glass", "drawbar"], &["keys"]);
const PAD: Wanted = (&["haze", "silk", "prism"], &["synth"]);
const VOICE: Wanted = (&["singer"], &["voice", "singer"]);

fn find(shelf: &[Product], (ids, categories): Wanted) -> Option<&Product> {
    let tools = || shelf.iter().filter(|p| !p.effect);
    let named = ids.iter().find_map(|id| tools().find(|p| p.id == *id));
    named.or_else(|| tools().find(|p| categories.contains(&p.category.as_str())))
}

/// Put a device on a new track; `None` if there is nothing like it.
fn add(s: &mut Composer, name: &str, wanted: Wanted, preset: &[&str], hue: f32) -> Option<u64> {
    let p = find(catalogue::stock(), wanted)?;
    let fits = preset.iter().find(|n| p.presets.iter().any(|q| q.0 == **n));
    Some(s.synth(name, p.id, fits.copied().unwrap_or(""), hue))
}

fn looped(mut s: Composer, bars: f64) -> Project {
    s.p.loop_on = true;
    s.p.loop_range = (0, (bars * s.p.bar() as f64) as i64);
    s.finish()
}

fn empty() -> Project {
    Composer::new("Untitled", 120.0, "A", "minor").finish()
}

fn beat() -> Project {
    let mut s = Composer::new("New beat", 96.0, "E", "minor");
    if let Some(t) = add(&mut s, "Drums", DRUMS, &[], 0.555) {
        let mut n = grid("X..x..o...x..-..", 36, 0.25);
        n.extend(grid("....X.......X..-", 38, 0.25));
        n.extend(grid("x-o-x-o-x-o-x-oo", 42, 0.25));
        s.clip(t, 0.0, 4.0, "Pattern", 1.0, n);
    }
    if let Some(t) = add(&mut s, "Bass", BASS, &["Round", "Warm"], 0.235) {
        let n = mel("e1:.75 .:.5 e1:.5 .:.25 g1:.5 .:.5 a1:.5 b1:.5 | e1:.75 .:.5 e1:.5 .:.25 d2:.5 .:.5 b1:.5 g1:.5");
        s.clip(t, 0.0, 4.0, "Line", 2.0, n);
        s.mix(t, -3.0, 0.0);
    }
    looped(s, 4.0)
}

const CHORDS: [&str; 4] = ["Am9", "Fmaj7", "C", "G6"];

fn keys() -> Project {
    let mut s = Composer::new("New song", 88.0, "A", "minor");
    if let Some(t) = add(&mut s, "Keys", KEYS, &[], 0.235) {
        s.clip(t, 0.0, 4.0, "Chords", 4.0, voicing(&CHORDS, 62, 4.0));
    }
    if let Some(t) = add(&mut s, "Synth", PAD, &[], 0.755) {
        let n = compose::roots(&CHORDS, 45, 4.0);
        s.clip(t, 0.0, 4.0, "Low notes", 4.0, n);
        s.mix(t, -6.0, 0.0);
    }
    looped(s, 4.0)
}

fn sing() -> Project {
    let mut s = Composer::new("New song", 84.0, "C", "major");
    if let Some(t) = add(&mut s, "Voice", VOICE, &[], 0.855) {
        let n = mel(
            "e4:1\"o\" g4:1\"pen\" a4:2\"me\" | g4:1\"and\" e4:1\"look\" d4:2\"in\" | \
             c4:1\"all\" e4:1\"the\" g4:2\"way\" | e4:4\"down\"",
        );
        s.clip(t, 0.0, 4.0, "Words", 4.0, n);
    }
    if let Some(t) = add(&mut s, "Keys", KEYS, &[], 0.235) {
        s.clip(t, 0.0, 4.0, "Chords", 4.0, voicing(&["C", "Am7", "Fmaj7", "G"], 57, 4.0));
        s.mix(t, -9.0, 0.0);
    }
    looped(s, 4.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_start_that_is_offered_can_be_built() {
        for s in STARTS.iter().filter(|s| (s.possible)(catalogue::stock())) {
            let p = (s.build)();
            assert_eq!(p.tracks.is_empty(), s.name == "New song", "{}", s.name);
            assert!(p.tracks.iter().all(|t| !t.clips.is_empty()));
        }
    }
}
