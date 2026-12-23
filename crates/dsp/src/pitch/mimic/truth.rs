//! A singer whose every movement is known, for tests and benchmarks: the
//! project's own `words`, `cords` and `throat` in a row, with a look at the
//! wires in between.

use crate::kernel::{BLOCK, Config, Kernel, SamplePool};
use crate::singer::{Preset, assign, intern};
use crate::testkit::make;

/// Signals of `words`, in its order.
pub const SIGNALS: usize = 10;

pub struct Take {
    pub audio: Vec<f32>,
    /// note, voice, press, breath, jaw, tongue, lips, nose, shut, consonants.
    pub wires: Vec<Vec<f32>>,
    /// First three resonances of the throat in Hz, once per block.
    pub formants: Vec<[f32; 3]>,
    /// The sound being made (see `singer::phone_of`), once per block.
    pub phone: Vec<f32>,
}

struct Part {
    kernel: Box<dyn Kernel>,
    names: Vec<&'static str>,
    value: Vec<Vec<f32>>,
}

impl Part {
    fn new(kind: &str, mode: u32, sr: f32, ports: &[(&str, f32)]) -> Self {
        let config = Config { mode, ..Config::default() };
        let kernel = make(kind, &config, sr, &SamplePool::default());
        let def = crate::find(kind).expect("a kernel");
        let value = |p: &crate::PortDef| ports.iter().find(|x| x.0 == p.name).map_or(p.default, |x| x.1);
        Self {
            kernel,
            names: def.inputs.iter().map(|p| p.name).collect(),
            value: def.inputs.iter().map(|p| vec![value(p); BLOCK]).collect(),
        }
    }
    fn set(&mut self, name: &str, x: &[f32]) {
        if let Some(i) = self.names.iter().position(|n| *n == name) {
            self.value[i][..x.len()].copy_from_slice(x);
        }
    }
    fn run(&mut self, outs: usize) -> Vec<Vec<f32>> {
        let mut o = vec![vec![0.0; BLOCK]; outs];
        let ins: Vec<&[f32]> = self.value.iter().map(Vec::as_slice).collect();
        self.kernel.process(&ins, &mut o.iter_mut().map(Vec::as_mut_slice).collect::<Vec<_>>());
        o
    }
}

/// Sing notes given as (start seconds, length seconds, MIDI note, lyric).
/// `ports` override the preset, by the names of any of the three kernels.
pub fn sing(notes: &[(f64, f64, f32, &str)], who: &Preset, ports: &[(&str, f32)], sr: f32) -> Take {
    let mut all: Vec<(&str, f32)> = ports.to_vec();
    for (name, v) in who.ports {
        // The whole singer calls some of them differently.
        let name = match *name {
            "breath" => "airy",
            "brightness" => "bright",
            n => n,
        };
        all.push((name, *v));
        match name {
            "gender" => all.push(("size", *v)),
            "drift" => all.push(("unrest", *v)),
            _ => {}
        }
    }
    let mut words = Part::new("words", 1, sr, &all);
    let mut cords = Part::new("cords", 0, sr, &all);
    let mut throat = Part::new("throat", 0, sr, &all);
    let late = words.kernel.latency();
    let syllables = assign(&notes.iter().map(|n| n.3).collect::<Vec<_>>());
    let at = |t: f64| (t * sr as f64).round() as usize;
    let end = notes.iter().map(|n| n.0 + n.1).fold(0.0, f64::max) + 0.4;
    let mut take = Take { audio: Vec::new(), wires: vec![Vec::new(); SIGNALS], formants: Vec::new(), phone: Vec::new() };
    let mut current: Option<usize> = None;
    for block in 0..(at(end) + late) / BLOCK {
        let (mut trig, mut gate) = ([0.0; BLOCK], [0.0; BLOCK]);
        for i in 0..BLOCK {
            let now = block * BLOCK + i;
            let next = current.map_or(0, |c| c + 1);
            if notes.get(next).is_some_and(|n| now >= at(n.0)) {
                current = Some(next);
                trig[i] = 1.0;
            }
            gate[i] = current.is_some_and(|c| {
                let off = at(notes[c].0 + notes[c].1);
                let tied = notes.get(c + 1).is_some_and(|m| at(m.0) < off + at(0.03));
                now < off || tied
            }) as u8 as f32;
        }
        if let Some(c) = current {
            words.set("note", &[notes[c].2; BLOCK]);
            words.set("syllable", &[intern(&syllables[c]) as f32; BLOCK]);
        }
        words.set("trig", &trig);
        words.set("gate", &gate);
        let w = words.run(SIGNALS);
        for (k, name) in ["note", "voice", "press", "breath"].into_iter().enumerate() {
            cords.set(name, &w[k]);
        }
        let c = cords.run(2);
        for (name, x) in [("in", &c[0]), ("open", &c[1]), ("note", &w[0]), ("jaw", &w[4]), ("tongue", &w[5]), ("lips", &w[6])] {
            throat.set(name, x);
        }
        for (name, x) in [("nose", &w[7]), ("shut", &w[8]), ("consonants", &w[9])] {
            throat.set(name, x);
        }
        take.audio.extend(&throat.run(1)[0]);
        for (all, new) in take.wires.iter_mut().zip(&w) {
            all.extend(new);
        }
        let mut t = [0.0; 16];
        throat.kernel.telemetry(&mut t);
        take.formants.push([t[0], t[1], t[2]]);
        words.kernel.telemetry(&mut t);
        take.phone.push(t[0]);
    }
    take
}
