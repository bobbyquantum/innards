//! What the sounds of a drum kit are called, on its pads and in the grid.

use innards_dsp::Zone;
use innards_song::note_name;

/// A key of a kit and what it plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub key: u8,
    pub name: String,
}

/// The usual drum map, for kits that don't name their sounds.
pub const USUAL: [(u8, &str); 25] = [
    (35, "Kick 2"),
    (36, "Kick"),
    (37, "Rim"),
    (38, "Snare"),
    (39, "Clap"),
    (40, "Snare 2"),
    (41, "Tom floor"),
    (42, "Hat closed"),
    (43, "Tom low"),
    (44, "Hat pedal"),
    (45, "Tom mid"),
    (46, "Hat open"),
    (47, "Tom mid 2"),
    (48, "Tom high"),
    (49, "Crash"),
    (50, "Tom high 2"),
    (51, "Ride"),
    (52, "China"),
    (53, "Ride bell"),
    (54, "Tambourine"),
    (55, "Splash"),
    (56, "Cowbell"),
    (57, "Crash 2"),
    (59, "Ride 2"),
    (70, "Shaker"),
];

pub fn usual(key: u8) -> String {
    USUAL.iter().find(|u| u.0 == key).map_or_else(|| note_name(key), |u| u.1.into())
}

/// The layer a drum is named after: the first of the loudest.
pub fn loudest<'a>(layers: &[&'a Zone]) -> Option<&'a Zone> {
    layers.iter().rev().max_by(|a, b| a.vel_hi.total_cmp(&b.vel_hi)).copied()
}

/// A name for what a key plays: the usual one if the sample is of that kind
/// (a kick on the second kick's key is "Kick 2"), else the sample's own.
pub fn called(key: u8, sample: &str) -> String {
    let own = super::sample_name(sample).trim_end_matches(".wav").replace('_', " ");
    let own = own.strip_suffix(" soft").unwrap_or(&own);
    let kind = |s: &str| s.split(' ').next().map(str::to_lowercase);
    let name = USUAL.iter().find(|u| u.0 == key && kind(u.1) == kind(own)).map_or(own, |u| u.1);
    let mut c = name.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// Number the sounds that would be called the same.
pub fn tell_apart(sounds: &mut [Sound]) {
    for i in 1..sounds.len() {
        let (before, rest) = sounds.split_at_mut(i);
        // "Crash 2" on the wrong key becomes another "Crash 3", not "Crash 2 2".
        let own = &rest[0].name;
        let name = own.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
        let name = if name.is_empty() { own.clone() } else { name.to_string() };
        let mut n = 1;
        while before.iter().any(|b| b.name == rest[0].name) {
            n += 1;
            rest[0].name = format!("{name} {n}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drums_have_names_of_their_own() {
        assert_eq!(called(36, "factory/drums/eight/kick soft"), "Kick");
        assert_eq!(called(35, "factory/drums/eight/kick"), "Kick 2");
        assert_eq!(called(36, "factory/drums/perc/cajon low"), "Cajon low");
        assert_eq!(called(60, "éclat.wav"), "Éclat");
        let mut s = [36, 38, 40].map(|key| Sound { key, name: "Clap".into() });
        tell_apart(&mut s);
        assert_eq!(s.map(|s| s.name), ["Clap", "Clap 2", "Clap 3"]);
    }
}
