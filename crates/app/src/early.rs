//! Factory sounds made ahead. Making them is most of the work of opening a
//! song. On a computer that happens on threads; in a browser, helpers of the
//! page can do it, if they are told in time what will be needed, and they
//! send what they have made as numbers.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

use innards_content::factory;
#[cfg(any(test, target_family = "wasm"))]
use innards_dsp::Sample;
use innards_song::Project;
use innards_song::file::FACTORY;

thread_local! {
    /// The sounds of demos and other songs that are built, by title.
    static KNOWN: RefCell<HashMap<String, Vec<String>>> = RefCell::default();
}

/// What building this song will need; found out when the page was made.
pub fn know(title: &str, sounds: Vec<String>) {
    KNOWN.with_borrow_mut(|k| k.insert(title.into(), sounds));
}

fn missing(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names.dedup();
    names.retain(|n| factory::exists(n) && factory::at_hand(n).is_none());
    names
}

pub fn for_song(title: &str) -> Vec<String> {
    missing(KNOWN.with_borrow(|k| k.get(title).cloned()).unwrap_or_default())
}

pub fn for_file(dir: &Path) -> Vec<String> {
    let text = innards_song::file::text_of(dir).unwrap_or_default();
    let quoted = text.split('"').filter(|s| s.starts_with(FACTORY));
    missing(quoted.map(str::to_string).collect())
}

pub fn for_devices(p: &Project) -> Vec<String> {
    let mut names = Vec::new();
    p.devices().for_each(|d| factory::mentioned(&d.patch, &mut names));
    names.retain(|n| n.starts_with(FACTORY));
    missing(names)
}

pub fn for_sound(name: &str) -> Vec<String> {
    missing(vec![name.into()])
}

/// A sound as numbers: what it is like, its slices, and its channels.
#[cfg(any(test, target_family = "wasm"))]
pub fn to_numbers(s: &Sample) -> Vec<f32> {
    let (from, to) = s.loop_points.map_or((-1.0, -1.0), |(a, b)| (a as f32, b as f32));
    let head = [s.sample_rate, s.root, from, to, s.bpm.unwrap_or(-1.0), s.slices.len() as f32, s.channels.len() as f32];
    let mut out = head.to_vec();
    out.extend(s.slices.iter().map(|x| *x as f32));
    s.channels.iter().for_each(|c| out.extend(c));
    out
}

#[cfg(any(test, target_family = "wasm"))]
pub fn from_numbers(name: &str, x: &[f32]) -> Option<Sample> {
    let (head, rest) = x.split_first_chunk::<7>()?;
    let [sample_rate, root, from, to, bpm, slices, channels] = *head;
    let (slices, sound) = rest.split_at_checked(slices as usize)?;
    let length = (sound.len() / (channels as usize).max(1)).max(1);
    Some(Sample {
        name: name.into(),
        sample_rate,
        root,
        loop_points: (from >= 0.0).then_some((from as usize, to as usize)),
        bpm: (bpm >= 0.0).then_some(bpm),
        slices: slices.iter().map(|x| *x as usize).collect(),
        channels: sound.chunks(length).map(<[f32]>::to_vec).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_survive_as_numbers() {
        for name in ["factory/drums/tight/kick", "factory/loops/break"] {
            let Some(s) = factory::recipes().find(|r| name.ends_with(r.name)).map(|r| (r.make)()) else { continue };
            let s = Sample { slices: vec![0, 700], loop_points: Some((3, 900)), bpm: Some(93.5), ..s };
            assert_eq!(from_numbers(&s.name, &to_numbers(&s)), Some(s));
        }
        let mute = Sample::mono("x", 48_000.0, vec![]);
        assert_eq!(from_numbers("x", &to_numbers(&mute)).map(|s| s.len()), Some(0));
        assert_eq!(from_numbers("x", &[1.0]), None);
    }

    #[test]
    fn a_file_tells_what_it_needs() {
        let dir = std::env::temp_dir().join(format!("innards-early-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = r#"(sample: "factory/drums/dusty/kick", b: "factory/drums/dusty/kick", c: "factory/nothing", d: "mine")"#;
        std::fs::write(dir.join("project.ron"), text).unwrap();
        let _ = factory::get("factory/drums/dusty/snare");
        let needs = for_file(&dir);
        // Another test may have made it meanwhile.
        assert!(needs == ["factory/drums/dusty/kick"] || needs.is_empty() && factory::at_hand("factory/drums/dusty/kick").is_some(), "{needs:?}");
        assert!(for_file(Path::new("/nowhere")).is_empty() && for_sound("factory/drums/dusty/snare").is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
