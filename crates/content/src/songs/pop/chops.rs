//! The hook: one syllable of the singer from upstairs, cut out and played on
//! a keyboard. The recordings are sung when the song is built.

use std::sync::Arc;

use innards_devices::samplers::{Character, PLAIN, with_character};
use innards_dsp::singer::{preset, sing_with};
use innards_dsp::{Sample, Zone};
use innards_engine::Patch;
use innards_song::Project;

const SR: f32 = 48_000.0;
/// The keys that were really sung.
const SUNG: [u8; 4] = [62, 67, 72, 77];

struct Chop {
    name: &'static str,
    sounds: &'static str,
    /// Which velocities play it.
    from: f32,
    to: f32,
}

/// Soft keys say `oh`, normal ones `home`, accents `hey`.
const CHOPS: [Chop; 3] = [
    Chop { name: "oh", sounds: "[OW]", from: 0.0, to: 0.5 },
    Chop { name: "home", sounds: "[HH OW M]", from: 0.5001, to: 0.9 },
    Chop { name: "hey", sounds: "[HH EY]", from: 0.9001, to: 1.0 },
];

fn file(chop: &Chop, key: u8) -> String {
    format!("upstairs/{} {key}", chop.name)
}

/// Sing the syllables into the project and return a sampler that plays them.
pub fn keyboard(p: &mut Project) -> Arc<Patch> {
    let wren = preset("Wren").expect("a singer");
    let mut zones = Vec::new();
    for chop in &CHOPS {
        for (i, key) in SUNG.into_iter().enumerate() {
            // A cut-out syllable is no line: nothing swells, nobody breathes.
            let ports = [("phrasing", 0.0), ("breaths", 0.0), ("vibrato", 0.0), ("drift", 0.0), ("scoop", 0.0), ("tension", 0.6)];
            let mut x = sing_with(&[(0.4, 0.75, key as f32, chop.sounds)], wren, SR, &ports, 1);
            // The vowel lies at 0.4 s: keep a breath of the H before it.
            x.drain(..((0.4 - 0.03) * SR) as usize);
            fade_in(&mut x);
            let peak = x.iter().fold(1e-6f32, |m, v| m.max(v.abs()));
            x.iter_mut().for_each(|v| *v *= 0.7 / peak);
            let name = file(chop, key);
            p.samples.insert(name.clone(), Arc::new(Sample::mono(&name, SR, x)));
            let lo = if i == 0 { 0 } else { SUNG[i - 1] + 3 };
            let hi = if i + 1 == SUNG.len() { 127 } else { key + 2 };
            zones.push(Zone { sample: name, lo, hi, root: key as f32, vel_lo: chop.from, vel_hi: chop.to, ..Default::default() });
        }
    }
    let c = Character { blurb: "One syllable from upstairs, on every key: oh when played softly, home, and hey when struck hard.", hue: 0.84, voices: 6, release: 0.06, chorus: 0.2, hall: 0.05, cutoff: 9000.0, ..PLAIN };
    with_character("chopped home", zones, &c)
}

fn fade_in(x: &mut [f32]) {
    let n = 96;
    for (i, v) in x.iter_mut().take(n).enumerate() {
        *v *= i as f32 / n as f32;
    }
}
