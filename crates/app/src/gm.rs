//! General MIDI: what the 128 numbers of instruments in MIDI files are
//! played with here, and which number says best what a track is.

use innards_devices as devices;
use innards_song::smf::Voice;
use innards_song::{Device, Project, Track};

/// A sound: what General MIDI calls it, and the device, setting and
/// amplifier that play it here.
struct Sound {
    name: &'static str,
    device: &'static str,
    preset: &'static str,
    amp: Option<(&'static str, &'static str)>,
}

const fn s(name: &'static str, device: &'static str, preset: &'static str) -> Sound {
    Sound { name, device, preset, amp: None }
}
const fn a(name: &'static str, device: &'static str, preset: &'static str, amp: (&'static str, &'static str)) -> Sound {
    Sound { name, device, preset, amp: Some(amp) }
}

#[rustfmt::skip]
const SOUNDS: [Sound; 128] = [
    s("Grand piano", "grand", "open lid"),
    s("Bright piano", "grand", "cuts through"),
    s("Electric grand", "grand", "practice upright"),
    s("Honky-tonk piano", "grand", "corner saloon"),
    s("Electric piano", "tines", "suitcase sunday"),
    s("FM piano", "glass", "stage piano"),
    s("Harpsichord", "harpsi", "both choirs"),
    s("Clavinet", "clavi", "sidewalk strut"),
    s("Celesta", "celesta", "sugar and felt"),
    s("Glockenspiel", "mallets", "bright steel"),
    s("Music box", "celesta", "wind-up box"),
    s("Vibraphone", "mallets", "blue lounge"),
    s("Marimba", "mallets", "rosewood"),
    s("Xylophone", "glass", "marimba"),
    s("Tubular bells", "bells", "tubular morning"),
    s("Dulcimer", "harp", "wire and nail"),
    s("Organ", "drawbar", "sunday"),
    s("Percussive organ", "drawbar", "jazz corner"),
    s("Rock organ", "drawbar", "full pull"),
    s("Church organ", "drawbar", "little chapel"),
    s("Reed organ", "silk", "reed cabinet"),
    s("Accordion", "glass", "reed box"),
    s("Harmonica", "glass", "reed box"),
    s("Bandoneon", "glass", "reed box"),
    s("Nylon guitar", "strum", "fingers on nylon"),
    s("Steel guitar", "strum", "bare fingertips"),
    s("Jazz guitar", "strum", "smoky archtop"),
    s("Clean guitar", "strum", "clean single coil"),
    s("Muted guitar", "strum", "muted arpeggio"),
    a("Overdriven guitar", "strum", "ready for the amp", ("crunchamp", "rolling chords")),
    a("Distorted guitar", "strum", "ready for the amp", ("highgain", "old school heavy")),
    s("Guitar harmonics", "strum", "clean single coil"),
    s("Double bass", "contrabass", "corner of the stage"),
    s("Electric bass", "upright", "round-wound pop"),
    s("Picked bass", "upright", "picked and driven"),
    s("Fretless bass", "upright", "fretless ballad"),
    s("Slap bass", "glass", "slap line"),
    s("Slap bass", "glass", "slap line"),
    s("Synth bass", "subline", "warm coil"),
    s("Synth bass", "subline", "thumb"),
    s("Violin", "bowed", "violin in the window"),
    s("Viola", "bowed", "violin in the window"),
    s("Cello", "bowed", "lonely cello"),
    s("Bowed bass", "bowed", "bass player leaning in"),
    s("Tremolo strings", "ensemble.strings", "held breath"),
    s("Pizzicato", "ensemble.strings", "tiptoe"),
    s("Harp", "harp", "orchestra pit"),
    s("Timpani", "mallets", "hollow logs"),
    s("Strings", "ensemble.strings", "velvet curtain"),
    s("Slow strings", "ensemble.strings", "aurora"),
    s("Synth strings", "silk", "winter strings"),
    s("Synth strings", "silk", "velour"),
    s("Choir", "choral", "evensong"),
    s("Choir, ooh", "choral", "ooh behind the band"),
    s("Synth voice", "choral", "breath of glass"),
    s("Orchestra hit", "sampler.hits", "curtain"),
    s("Trumpet", "horns", "polished chrome"),
    s("Trombone", "horns", "city stabs"),
    s("Tuba", "horns", "sunday bandstand"),
    s("Muted trumpet", "horns", "smoke-filled cup"),
    s("French horn", "horns", "hunting call"),
    s("Brass section", "horns", "city stabs"),
    s("Synth brass", "haze", "dusk brass"),
    s("Synth brass", "glass", "glass horns"),
    s("Soprano sax", "wind", "back alley sax"),
    s("Alto sax", "wind", "back alley sax"),
    s("Tenor sax", "wind", "late night tenor"),
    s("Baritone sax", "wind", "late night tenor"),
    s("Oboe", "wind", "snake charm"),
    s("English horn", "wind", "snake charm"),
    s("Bassoon", "wind", "black clarinet"),
    s("Clarinet", "wind", "black clarinet"),
    s("Piccolo", "wind", "silver morning"),
    s("Flute", "wind", "silver morning"),
    s("Recorder", "wind", "silver morning"),
    s("Pan flute", "wind", "pan pipes"),
    s("Blown bottle", "wind", "bamboo and fog"),
    s("Shakuhachi", "wind", "bamboo and fog"),
    s("Whistle", "subline", "whistler"),
    s("Ocarina", "wind", "silver morning"),
    s("Square lead", "subline", "square dance"),
    s("Saw lead", "haze", "one saw"),
    s("Calliope", "wind", "steam organ"),
    s("Chiff lead", "wind", "pan pipes"),
    s("Charang", "prism", "torn silk"),
    s("Voice lead", "choral", "ooh behind the band"),
    s("Fifths lead", "haze", "fifth avenue"),
    s("Bass and lead", "subline", "stadium"),
    s("Glass pad", "glass", "frost pad"),
    s("Warm pad", "haze", "soft horizon"),
    s("Polysynth", "haze", "paper planes"),
    s("Choir pad", "choral", "breath of glass"),
    s("Bowed glass", "bells", "rim of a glass"),
    s("Metal pad", "mallets", "bowed metal"),
    s("Halo pad", "silk", "slow comet"),
    s("Sweep pad", "haze", "long shadow"),
    s("Rain", "glass", "crystal bell"),
    s("Soundtrack", "haze", "long shadow"),
    s("Crystal", "bells", "tiny crystals"),
    s("Atmosphere", "harp", "underwater palace"),
    s("Brightness", "haze", "silver cloud"),
    s("Goblins", "tangle", "tide pool"),
    s("Echoes", "kindred", "slow tide"),
    s("Science fiction", "silk", "orbit"),
    s("Sitar", "sitar", "evening melody"),
    s("Banjo", "strum", "five strings and a skin"),
    s("Shamisen", "harp", "damped koto"),
    s("Koto", "harp", "damped koto"),
    s("Kalimba", "mallets", "thumbs and tines"),
    s("Bagpipe", "wind", "snake charm"),
    s("Fiddle", "bowed", "village fiddle"),
    s("Shanai", "wind", "snake charm"),
    s("Tinkle bell", "bells", "hand bell"),
    s("Agogo", "bells", "hand bell"),
    s("Steel drums", "mallets", "brushed alloy"),
    s("Woodblock", "mallets", "hollow logs"),
    s("Taiko", "mallets", "hollow logs"),
    s("Melodic toms", "mallets", "hollow logs"),
    s("Synth drum", "glass", "marimba"),
    s("Reverse cymbal", "tangle", "tide pool"),
    s("Fret noise", "strum", "muted arpeggio"),
    s("Breath", "wind", "bamboo and fog"),
    s("Seashore", "tangle", "night insects"),
    s("Birds", "tangle", "night insects"),
    s("Telephone", "chip", "coin shower"),
    s("Helicopter", "tangle", "ant city"),
    s("Applause", "tangle", "broken radio"),
    s("Gunshot", "tangle", "struck pipe"),
];

/// Drum kits by the numbers that Roland gave them, which others follow.
const KITS: [(u8, &str); 7] =
    [(8, "kit.room"), (16, "kit.metal"), (24, "kit.nine"), (25, "kit.eight"), (32, "kit.dusty"), (40, "brushes"), (48, "kit.perc")];

/// Kits for which a number isn't the one above, as orchestras have no kit
/// here, and some of ours have no number.
const ALIKE: [(&str, u8); 5] = [("kit.perc", 0), ("kit.tight", 0), ("kit.break", 0), ("kit.glitch", 24), ("thump", 24)];

/// What a part is called if the file doesn't say.
pub fn name(v: Voice) -> &'static str {
    if v.drums { "Drums" } else { SOUNDS[v.program as usize & 127].name }
}

/// Give a track the instrument for a part that plays `chord` notes at once,
/// ready to play it.
pub fn equip(p: &mut Project, track: u64, v: Voice, chord: usize) {
    let sound = &SOUNDS[v.program as usize & 127];
    let (id, preset, amp) = if v.drums {
        // Orchestras want the plain kit rather than congas.
        let kit = KITS.iter().rfind(|k| k.0 == v.program && k.1 != "kit.perc").map_or("kit", |k| k.1);
        (kit, "", None)
    } else {
        (sound.device, sound.preset, sound.amp)
    };
    let Some(mut d) = make(p, id, preset) else { return };
    if !v.drums && (d.voice.voices as usize) < chord {
        // A solo instrument that is to play chords gets more players.
        d.voice.voices = chord.min(16) as u8;
    }
    let amp = amp.and_then(|(id, preset)| make(p, id, preset));
    if let Some(t) = p.track_mut(track) {
        t.instrument = Some(d);
        t.inserts.extend(amp);
    }
}

fn make(p: &mut Project, id: &str, preset: &str) -> Option<Device> {
    let (def, patch) = (devices::find(id)?, devices::patch(id)?);
    let key = p.key;
    let mut d = p.make_device(&patch);
    crate::parts::dress(&mut d, def.preset(preset).as_ref(), key);
    Some(d)
}

/// Whether the wheel does to this instrument what files mean by it, which is
/// vibrato. On a guitar it is the hand that mutes the strings.
pub fn wheel_sways(v: Voice) -> bool {
    !v.drums && !matches!(SOUNDS[v.program as usize & 127].device, "strum" | "grand")
}

/// The nearest drum that our kits have, for keys that they don't: cuicas,
/// and what the second General MIDI added around the first.
pub fn drum(key: u8) -> u8 {
    match key {
        27 | 85 => 75,
        28 => 39,
        29 | 30 => 73,
        31 => 37,
        32 | 33 => 76,
        34 => 56,
        78 => 62,
        79 => 63,
        83 => 54,
        84 => 81,
        86 => 43,
        87 => 41,
        k => k,
    }
}

/// Which stock device this is; empty for one that someone made.
fn stock(d: &Device) -> &'static str {
    let named = |id: &&str| devices::patch(id).is_some_and(|p| p.name == d.patch.name);
    devices::devices().map(|d| d.id).find(named).unwrap_or("")
}

/// The number for what a track plays.
pub fn voice(t: &Track) -> Voice {
    let Some(d) = &t.instrument else { return Voice::default() };
    let id = stock(d);
    let melodic = |program: usize| Voice { program: program as u8, drums: false };
    if d.patch.meta.category == "drums" {
        let known = ALIKE.iter().map(|(id, n)| (*n, *id)).chain(KITS).find(|k| k.1 == id);
        return Voice { program: known.map_or(0, |k| k.0), drums: true };
    }
    // Of several on the same device the one with this setting; and an
    // amplifier makes another guitar of it.
    let amped = |s: &Sound| s.amp.is_none_or(|(amp, _)| t.inserts.iter().any(|i| stock(i) == amp));
    let ours: Vec<usize> = (0..128).filter(|i| SOUNDS[*i].device == id && amped(&SOUNDS[*i])).collect();
    let set = ours.iter().copied().filter(|i| d.preset.as_deref() == Some(SOUNDS[*i].preset));
    let loud = set.clone().find(|i| SOUNDS[*i].amp.is_some());
    if let Some(i) = loud.or(set.min()) {
        return melodic(i);
    }
    // Else by what its setting is said to be, and at last by its kind.
    let def = devices::find(id);
    let tags: Vec<&str> = def.and_then(|f| f.preset(d.preset.as_deref()?)).map_or(Vec::new(), |p| p.tags.to_vec());
    let by_tag = [
        ("bass", 38), ("organ", 16), ("choir", 52), ("strings", 50), ("brass", 62), ("bell", 14), ("pad", 89), ("pluck", 90), ("keys", 4),
        ("lead", 81), ("chords", 90), ("violin", 40), ("cello", 42), ("tuba", 58), ("banjo", 105), ("electric", 27),
    ];
    let own = match id {
        "laddermono" | "squelch" => Some(38),
        "sampler" => Some(4),
        "sampler.choir" => Some(52),
        "sampler.strings" => Some(48),
        "sampler.brass" | "sampler.stabs" => Some(61),
        "sampler.upright" => Some(32),
        "sampler.flute" => Some(73),
        "sampler.guitar" => Some(28),
        "reeds" => Some(4),
        "steel" => Some(25),
        _ => None,
    };
    let kind = || match d.patch.meta.category.as_str() {
        "bass" => 38,
        "keys" => 4,
        "voice" => 53,
        "guitar" => 25,
        "strings" => 48,
        "winds" => 73,
        "brass" => 61,
        "mallets" => 12,
        "bells" => 14,
        _ => 81,
    };
    let first = ours.first().copied();
    // Synthesizers are everything, so what the setting is called says more
    // than the first that they stand for.
    let tagged = by_tag.iter().find(|(t, _)| tags.contains(t)).map(|t| t.1);
    let broad = matches!(d.patch.meta.category.as_str(), "synth" | "bass") || id == "glass";
    melodic(own.or(tagged.filter(|_| broad)).or(first).or(tagged).unwrap_or_else(kind))
}

#[cfg(test)]
mod tests {
    use innards_song::{Note, RenderOptions, TrackKind, render};

    use super::*;

    #[test]
    fn every_number_has_a_device_with_that_setting() {
        for (i, s) in SOUNDS.iter().enumerate() {
            for (id, preset) in [Some((s.device, s.preset)), s.amp].into_iter().flatten() {
                let def = devices::find(id).unwrap_or_else(|| panic!("{i}: no device {id}"));
                assert!(def.preset(preset).is_some(), "{i}: {id} has no {preset}");
            }
        }
        for (_, kit) in KITS {
            assert_eq!(devices::patch(kit).unwrap().meta.category, "drums");
        }
    }

    /// A song with one part, and how loud it is in dB: mean of what is there.
    fn loudness(v: Voice, notes: Vec<Note>) -> f32 {
        let mut p = Project::new("", 120.0);
        let t = p.add_track("", TrackKind::Instrument, 0.0);
        equip(&mut p, t, v, 1);
        let mut names = Vec::new();
        p.devices().for_each(|d| innards_content::factory::mentioned(&d.patch, &mut names));
        for n in names {
            if let Some(s) = innards_content::factory::get(&n) {
                p.samples.insert(n, s);
            }
        }
        let end = notes.iter().map(Note::end).max().unwrap();
        p.add_notes(t, 0, end, "", notes);
        let r = render(&p, &RenderOptions { helpers: 0, tail: 0.0, ..Default::default() }, |_| true);
        let power = r.left.iter().chain(&r.right).map(|x| x * x).sum::<f32>() / (r.left.len() * 2) as f32;
        10.0 * power.max(1e-12).log10()
    }

    #[test]
    fn every_number_can_be_heard() {
        let mut all = Vec::new();
        for program in 0..128u8 {
            // Basses, cellos and drums are low, piccolos high.
            let key = match program {
                32..=39 | 43 | 47 | 58 | 70 => 38,
                42 | 57 | 67 => 48,
                9 | 72 | 112 => 84,
                _ => 60,
            };
            let l = loudness(Voice { program, drums: false }, vec![Note::new(0.0, 2.0, key, 0.8)]);
            all.push((l, SOUNDS[program as usize].name));
        }
        let quiet: Vec<_> = all.iter().filter(|l| l.0 < -45.0).collect();
        let loud: Vec<_> = all.iter().filter(|l| l.0 > -9.0).collect();
        assert!(quiet.is_empty() && loud.is_empty(), "quiet {quiet:?}\nloud {loud:?}\n{all:?}");
    }

    /// The names that General MIDI has for its drums, and that our sounds
    /// have to be the same thing.
    #[test]
    fn every_kit_has_the_drums_where_files_expect_them() {
        let want: [(u8, &str); 46] = [
            (35, "kick"), (36, "kick"), (37, "rim"), (38, "snare"), (39, "clap"), (40, "snare"), (41, "tom low"), (42, "hat closed"),
            (43, "tom low"), (44, "hat pedal"), (45, "tom mid"), (46, "hat open"), (47, "tom mid"), (48, "tom high"), (49, "crash"),
            (50, "tom high"), (51, "ride"), (52, "crash"), (53, "ride bell"), (54, "tambourine"), (55, "crash"), (56, "cowbell"),
            (57, "crash"), (58, "vibraslap"), (59, "ride"), (60, "bongo high"), (61, "bongo low"), (62, "conga mute"),
            (63, "conga high"), (64, "conga low"), (65, "timbale high"), (66, "timbale low"), (67, "agogo high"), (68, "agogo low"),
            (69, "cabasa"), (70, "shaker"), (71, "whistle short"), (72, "whistle long"), (73, "guiro short"), (74, "guiro long"),
            (75, "clave"), (76, "block high"), (77, "block low"), (80, "triangle mute"), (81, "triangle"), (82, "maracas"),
        ];
        for program in [0, 8, 16, 24, 25, 32] {
            let mut p = Project::new("", 120.0);
            let t = p.add_track("", TrackKind::Instrument, 0.0);
            equip(&mut p, t, Voice { program, drums: true }, 1);
            let d = p.track(t).unwrap().instrument.clone().unwrap();
            let zones = zones(&d.patch);
            for (key, name) in want {
                let here = zones.iter().filter(|z| z.0 == key).map(|z| z.1.clone()).collect::<Vec<_>>();
                assert!(here.iter().any(|s| s.contains(name)), "{}: {key} should be {name}, is {here:?}", d.name);
            }
            for key in 27..=87 {
                assert!(zones.iter().any(|z| z.0 == drum(key)), "{}: nothing for {key}", d.name);
            }
        }
        // And they do sound, brushes too, which have no samples.
        for program in [0, 8, 16, 24, 25, 32, 40] {
            for key in [35, 38, 42, 46, 48, 49, 51] {
                let l = loudness(Voice { program, drums: true }, vec![Note::new(0.0, 0.5, key, 0.8)]);
                assert!(l > -50.0, "kit {program}, key {key}: {l}");
            }
        }
    }

    fn zones(p: &innards_engine::Patch) -> Vec<(u8, String)> {
        use innards_engine::{NodeKind, Prim};
        let of = |n: &innards_engine::Node| match &n.kind {
            NodeKind::Prim(Prim::Kernel(k)) => k.config.zones.iter().map(|z| (z.lo, z.sample.clone())).collect(),
            NodeKind::Sub(s) => zones(s),
            _ => Vec::new(),
        };
        p.nodes.iter().flat_map(of).collect()
    }

    #[test]
    fn numbers_come_back() {
        let mut other = Vec::new();
        for program in 0..128u8 {
            let mut p = Project::new("", 120.0);
            let t = p.add_track("", TrackKind::Instrument, 0.0);
            let v = Voice { program, drums: false };
            equip(&mut p, t, v, 1);
            let (a, b) = (&SOUNDS[program as usize], voice(p.track(t).unwrap()));
            let b = &SOUNDS[b.program as usize];
            // Several numbers may be the same sound here.
            if (a.device, a.preset, a.amp) != (b.device, b.preset, b.amp) {
                other.push((program, a.name, b.name));
            }
        }
        assert!(other.is_empty(), "{other:?}");
        for (program, _) in KITS.into_iter().filter(|k| k.0 != 48).chain([(0, "")]) {
            let mut p = Project::new("", 120.0);
            let t = p.add_track("", TrackKind::Instrument, 0.0);
            equip(&mut p, t, Voice { program, drums: true }, 1);
            assert_eq!(voice(p.track(t).unwrap()), Voice { program, drums: true });
        }
    }
}
