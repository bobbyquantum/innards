//! What stock devices are called on their faceplates. Ids stay as they are,
//! because saved songs and code use them; people never see one.

/// Names that aren't simply the id with a capital.
const NAMES: &[(&str, &str)] = &[
    ("harpsi", "Harpsichord"),
    ("ensemble.strings", "String section"),
    ("singer.live", "Live singer"),
    ("kit", "Studio kit"),
    ("kit.tight", "Tight kit"),
    ("kit.room", "Room kit"),
    ("kit.dusty", "Dusty kit"),
    ("kit.eight", "Eight kit"),
    ("kit.nine", "Nine kit"),
    ("kit.break", "Break kit"),
    ("kit.metal", "Metal kit"),
    ("kit.glitch", "Glitch kit"),
    ("kit.perc", "Percussion kit"),
    ("sampler", "Mellow keys"),
    ("sampler.choir", "Sampled choir"),
    ("sampler.strings", "Sampled strings"),
    ("sampler.brass", "Sampled brass"),
    ("sampler.stabs", "Brass stabs"),
    ("sampler.upright", "Sampled upright"),
    ("sampler.flute", "Tape flute"),
    ("sampler.guitar", "Muted guitar"),
    ("sampler.hits", "Big hits"),
    ("sampler.chops", "Vocal chops"),
    ("popvox", "Pop vocal"),
    ("choir", "Backing choir"),
    ("freqshift", "Frequency shift"),
];

/// The name for `id`; `built` is what the patch calls itself.
pub fn name(id: &str, built: &str) -> String {
    let known = NAMES.iter().find(|n| n.0 == id).map(|n| n.1);
    let mut c = known.unwrap_or(built).chars();
    let first = c.next().map_or(String::new(), |f| f.to_uppercase().collect());
    // Sentence case, but "EQ" stays.
    let rest = c.as_str();
    first + &if rest.contains(char::is_lowercase) { rest.to_lowercase() } else { rest.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_device_has_a_proper_name_of_its_own() {
        let mut seen = std::collections::HashSet::new();
        for d in crate::devices() {
            let name = crate::patch(d.id).expect(d.id).name.clone();
            let first = name.chars().next().expect("a name");
            assert!(first.is_uppercase() && !name.contains(['.', '_']), "{}: {name}", d.id);
            assert!(seen.insert(name.clone()), "two devices are called {name}");
        }
        for (id, _) in NAMES {
            assert!(crate::find(id).is_some(), "{id} is gone");
        }
    }
}
