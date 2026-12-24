//! Render lyrics without an engine, for tests, demos and content.

use crate::kernel::{BLOCK, Config, Kernel, KernelSpec, MakeCtx, SamplePool};

use super::lines::{self, Sung};
use super::{presets::Preset, table, text};

/// Sing notes given as (start seconds, length seconds, MIDI note, lyric),
/// sorted by start, and return mono audio from time 0 with a short tail.
/// Vowels land on the starts. Lyrics follow [`text::assign`]; notes that
/// touch are sung legato. One singer sings one note at a time, so chords need
/// a call per voice.
pub fn sing(notes: &[(f64, f64, f32, &str)], preset: &Preset, sr: f32) -> Vec<f32> {
    sing_with(notes, preset, sr, &[], 1)
}

/// [`sing`] with port overrides and a seed (the same notes with another seed
/// are another take).
pub fn sing_with(
    notes: &[(f64, f64, f32, &str)],
    preset: &Preset,
    sr: f32,
    ports: &[(&str, f32)],
    seed: u64,
) -> Vec<f32> {
    let Some(def) = KernelSpec::new("singer").def() else {
        return Vec::new();
    };
    let samples = SamplePool::default();
    let config = Config {
        mode: 1,
        ..Config::default()
    };
    let k = (def.make)(
        &MakeCtx {
            sample_rate: sr,
            lane: 0,
            seed,
            samples: &samples,
        },
        &config,
    );
    perform(k, notes, preset, sr, ports)
}

/// Let anything with the ports of `singer` sing.
pub(super) fn perform(
    mut k: Box<dyn Kernel>,
    notes: &[(f64, f64, f32, &str)],
    preset: &Preset,
    sr: f32,
    ports: &[(&str, f32)],
) -> Vec<f32> {
    let def = &super::kernel::DEF;
    let lyrics: Vec<&str> = notes.iter().map(|n| n.3).collect();
    let syllables = text::assign(&lyrics);
    let known: Vec<Sung> = notes.iter().map(|n| Sung { start: n.0, end: n.0 + n.1, note: n.2, vel: 0.8 }).collect();
    let ideas = lines::plan(&known, &syllables);
    let end = notes.iter().map(|n| n.0 + n.1).fold(0.0, f64::max) + 0.5;
    let late = k.latency();
    let frames = (end * sr as f64) as usize + late;

    let mut value: Vec<f32> = def.inputs.iter().map(|p| p.default).collect();
    let index = |name: &str| def.inputs.iter().position(|p| p.name == name);
    for (name, v) in preset.ports.iter().chain(ports) {
        if let Some(i) = index(name) {
            value[i] = *v;
        }
    }
    let find = |name| index(name).unwrap_or(0);
    let (note, gate, trig, vel, syl) =
        (find("note"), find("gate"), find("trig"), find("velocity"), find("syllable"));
    let scale = value[vel];

    let mut ins: Vec<Vec<f32>> = value.iter().map(|v| vec![*v; BLOCK]).collect();
    let mut out = Vec::with_capacity(frames + BLOCK);
    let mut pitch = vec![0.0; BLOCK];
    let at = |t: f64| (t * sr as f64).round() as usize;
    let mut next = 0;
    let mut off = 0;
    for start in (0..frames).step_by(BLOCK) {
        for i in 0..BLOCK {
            let now = start + i;
            ins[trig][i] = 0.0;
            if let Some(n) = notes.get(next).filter(|n| now >= at(n.0)) {
                let s = &syllables[next];
                value[note] = n.2;
                value[syl] = ideas[next].onto(table::intern(s)) as f32;
                value[vel] = scale;
                ins[trig][i] = 1.0;
                off = at(n.0 + n.1);
                // Notes that nearly touch are tied together.
                if let Some(m) = notes.get(next + 1)
                    && at(m.0) < off + at(0.03)
                {
                    off = at(m.0) + 1;
                }
                next += 1;
            }
            value[gate] = (now < off) as u8 as f32;
            for k in [note, gate, vel, syl] {
                ins[k][i] = value[k];
            }
        }
        let ir: Vec<&[f32]> = ins.iter().map(Vec::as_slice).collect();
        let at = out.len();
        out.resize(at + BLOCK, 0.0);
        k.process(&ir, &mut [&mut out[at..], &mut pitch]);
    }
    out.drain(..late.min(out.len()));
    out.truncate((end * sr as f64) as usize);
    out
}
