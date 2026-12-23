//! What the circuit devices share: panels, schematics on the board, and the
//! loudspeaker at the end.

use std::sync::Arc;

use innards_circuit::{Circuit, stock};
use innards_engine::{Chip, ParamSpec, Patch, PatchBuilder, Sig};

pub use crate::effects::parts::*;

/// Circuit steps per sample. Twice keeps the fizz of a clipping stage from
/// folding back into the notes.
pub const FINE: u32 = 2;
/// Enough in front of a loudspeaker, where most of what folds back lands
/// above 5 kHz and is never heard, and for circuits that hardly distort.
pub const COARSE: u32 = 1;

/// An amplifier knob: 0 to 10.
pub fn dial(name: &str, default: f32, doc: &str) -> ParamSpec {
    plain(name, default, 0.0, 10.0, doc)
}

/// A factory schematic.
pub fn schematic(key: &str) -> Arc<Circuit> {
    match stock::by_key(key) {
        Some(s) => Arc::new(s.circuit),
        None => panic!("no circuit `{key}`"),
    }
}

pub trait Soldering {
    /// Put a schematic on the board and wire it up by the names of its
    /// inputs and pots.
    fn solder(&mut self, key: &str, circuit: &Arc<Circuit>, steps: u32, wires: Wires) -> Chip;
    /// Turn a pot with a 0..10 knob, over the part of its travel that is
    /// worth having.
    fn turn(&mut self, knob: ParamSpec, low: f32, high: f32) -> Sig;
    /// Straight lines through (x, y) points, in rising order of x; the ends
    /// stay level.
    fn curve(&mut self, x: Sig, points: &[(f32, f32)]) -> Sig;
    /// Both channels of a stereo signal added up, as a mono input does.
    fn sum_in(&mut self) -> Sig;
    /// One EQ band; `mode` as in `eqband`.
    fn band(&mut self, key: &str, mode: u32, x: Sig, wires: Wires) -> Sig;
    /// x · 10^(dB / 20)
    fn gain_db(&mut self, x: Sig, db: Sig) -> Sig;
    /// The same, set by a knob.
    fn gain_knob(&mut self, x: Sig, knob: ParamSpec) -> Sig;
    fn gain_both(&mut self, x: Stereo, knob: ParamSpec) -> Stereo;
    /// `low` at 0, `high` at 10, equal ratios in between.
    fn sweep_dial(&mut self, dial: Sig, low: f32, high: f32) -> Sig;
}

impl Soldering for PatchBuilder {
    fn solder(&mut self, key: &str, circuit: &Arc<Circuit>, steps: u32, wires: Wires) -> Chip {
        let cables: Vec<(String, Sig)> = wires.into_iter().map(|(p, w)| (p.clone(), self.wire(&p, w))).collect();
        let cables: Vec<(&str, Sig)> = cables.iter().map(|(p, s)| (p.as_str(), *s)).collect();
        self.circuit(key, circuit, steps, &cables)
    }
    fn turn(&mut self, knob: ParamSpec, low: f32, high: f32) -> Sig {
        let name = format!("{} pot", knob.name);
        let k = self.knob(knob);
        let share = self.scale(k, (high - low) / 10.0);
        let at = self.offset(share, low);
        self.label(at, &name)
    }
    fn curve(&mut self, x: Sig, points: &[(f32, f32)]) -> Sig {
        let mut y = self.konst(points[0].1);
        for p in points.windows(2) {
            let ((x0, y0), (x1, y1)) = (p[0], p[1]);
            let (lo, hi) = (self.konst(x0), self.konst(x1));
            let inside = self.clamp(x, lo, hi);
            let along = self.offset(inside, -x0);
            let rise = self.scale(along, (y1 - y0) / (x1 - x0));
            y = self.add(y, rise);
        }
        y
    }
    fn sum_in(&mut self) -> Sig {
        let x = self.stereo_in();
        self.mono(x)
    }
    fn band(&mut self, key: &str, m: u32, x: Sig, wires: Wires) -> Sig {
        let mut all = wires! { "in": x };
        all.extend(wires);
        self.place(key, "eqband", mode(m), all).first()
    }
    fn gain_db(&mut self, x: Sig, db: Sig) -> Sig {
        let f = factor(self, db);
        self.mul(x, f)
    }
    fn gain_knob(&mut self, x: Sig, knob: ParamSpec) -> Sig {
        let k = self.knob(knob);
        self.gain_db(x, k)
    }
    fn gain_both(&mut self, x: Stereo, knob: ParamSpec) -> Stereo {
        let k = self.knob(knob);
        self.level("volume", x, k)
    }
    fn sweep_dial(&mut self, dial: Sig, low: f32, high: f32) -> Sig {
        let t = self.scale(dial, 0.1);
        self.sweep(t, low, high)
    }
}

// ---- the loudspeaker ------------------------------------------------------

/// How a loudspeaker in its box answers.
struct Speaker {
    name: &'static str,
    /// Below this the cone doesn't follow.
    low: f32,
    /// Resonance of cone and box: Hz, dB.
    thump: (f32, f32),
    /// The hollow above it.
    hollow: (f32, f32),
    /// Two humps where the paper breaks up.
    bark: (f32, f32),
    bite: (f32, f32),
    /// Beyond this there is nothing left, 48 dB per octave.
    top: f32,
}

const GUITAR: [Speaker; 4] = [
    Speaker { name: "open 1×12", low: 92.0, thump: (150.0, 2.5), hollow: (600.0, -1.0), bark: (1700.0, 2.0), bite: (3000.0, 2.0), top: 4600.0 },
    Speaker { name: "open 2×12", low: 80.0, thump: (125.0, 3.0), hollow: (480.0, -2.0), bark: (2200.0, 1.5), bite: (3500.0, 2.5), top: 5000.0 },
    Speaker { name: "closed 4×12", low: 72.0, thump: (112.0, 4.5), hollow: (420.0, -2.5), bark: (1700.0, 1.5), bite: (2800.0, 2.0), top: 4400.0 },
    Speaker { name: "open 4×10", low: 78.0, thump: (105.0, 2.0), hollow: (700.0, -1.5), bark: (2600.0, 1.5), bite: (4200.0, 3.0), top: 5700.0 },
];

const BASS: [Speaker; 3] = [
    Speaker { name: "8×10", low: 48.0, thump: (92.0, 3.0), hollow: (380.0, -3.0), bark: (1300.0, 3.0), bite: (2700.0, 3.5), top: 4500.0 },
    Speaker { name: "1×15", low: 38.0, thump: (72.0, 4.0), hollow: (320.0, -2.0), bark: (900.0, 2.0), bite: (1900.0, 1.5), top: 3000.0 },
    Speaker { name: "4×10 with horn", low: 42.0, thump: (80.0, 2.5), hollow: (500.0, -4.0), bark: (1800.0, 1.5), bite: (3800.0, 3.0), top: 8500.0 },
];

/// Speaker, box, microphone and a little of the room around them.
pub fn guitar_cabinet(speaker: usize) -> Arc<Patch> {
    cabinet(&GUITAR, speaker, 0.12)
}
pub fn bass_cabinet() -> Arc<Patch> {
    cabinet(&BASS, 0, 0.0)
}

fn cabinet(speakers: &[Speaker], default: usize, room: f32) -> Arc<Patch> {
    let mut b = PatchBuilder::new("cabinet");
    let x = b.input("in");
    let heard = b.instance1("speaker", &cone(speakers, default), &[x]);
    let close = b.instance1("microphone", &microphone(), &[heard]);
    let amount = b.knob(percent("room", room, "A second pair of microphones further back: air and width."));
    let far = Stereo::of(&b.instance("back of the room", &reflections(), &[heard]));
    let far = b.times(far, amount);
    let out = b.plus(Stereo::both(close), far);
    b.stereo_out(out);
    finish(b)
}

/// Walls, floor and ceiling as two microphones a few metres away hear them:
/// three bounces each, no two alike.
fn reflections() -> Arc<Patch> {
    let mut b = PatchBuilder::new("back of the room");
    let x = b.input("in");
    let x = b.band("carpet", 4, x, wires! { "freq": 4200.0, "q": 0.6 });
    let x = b.band("no rumble", 3, x, wires! { "freq": 170.0, "q": 0.6 });
    let mut side = |name: &str, bounces: [(&str, f32, f32); 3]| {
        let mut all = Vec::new();
        for (wall, time, gain) in bounces {
            let y = b.place(&format!("{name} {wall}"), "delay", Default::default(), wires! { "in": x, "time": time }).first();
            all.push(b.scale(y, gain));
        }
        b.sum(&all)
    };
    let l = side("left", [("floor", 0.0093, 0.8), ("wall", 0.0171, -0.6), ("ceiling", 0.0297, 0.45)]);
    let r = side("right", [("floor", 0.0107, 0.8), ("wall", 0.0203, 0.6), ("ceiling", 0.0259, -0.45)]);
    b.stereo_out(Stereo { l, r });
    finish(b)
}

/// The sound at the paper: a drum skin with a motor. It booms at the
/// resonance of the box, barks where the cone stops moving as one piece, and
/// above that falls off a cliff, which is what makes distortion sound like a
/// guitar and not like a wasp.
fn cone(speakers: &[Speaker], default: usize) -> Arc<Patch> {
    let mut b = PatchBuilder::new("speaker");
    let x = b.input("in");
    let names: Vec<&str> = speakers.iter().map(|s| s.name).collect();
    let which = b.knob(choice("speaker", default, &names, "Size and number of the loudspeakers, and whether the box is open at the back."));
    // Reflections inside the box and around its edge roughen the response.
    let mut y = x;
    for (key, time, gain) in [("edge", 0.000_31, 0.22), ("back wall", 0.000_83, -0.16), ("side wall", 0.001_37, 0.10)] {
        let late = b.place(key, "delay", Default::default(), wires! { "in": x, "time": time }).first();
        let late = b.scale(late, gain);
        y = b.add(y, late);
    }
    let mut of = |name: &str, f: fn(&Speaker) -> f32| {
        let values: Vec<f32> = speakers.iter().map(f).collect();
        let v = b.pick(which, &values);
        b.label(v, name)
    };
    let w = wires! {
        "low cut": of("lowest note", |s| s.low),
        "freq 1": of("thump Hz", |s| s.thump.0), "gain 1": of("thump dB", |s| s.thump.1), "q 1": 1.3,
        "freq 2": of("hollow Hz", |s| s.hollow.0), "gain 2": of("hollow dB", |s| s.hollow.1), "q 2": 0.8,
        "freq 3": of("bark Hz", |s| s.bark.0), "gain 3": of("bark dB", |s| s.bark.1), "q 3": 1.6,
        "freq 4": of("bite Hz", |s| s.bite.0), "gain 4": of("bite dB", |s| s.bite.1), "q 4": 2.2,
        "high cut": of("cliff", |s| s.top),
    };
    let cone = b.effect_with("cone", "eq8", mode(1), Stereo::both(y), w);
    // The voice coil's own inductance makes the cliff steeper.
    let top = b.pick(which, &speakers.iter().map(|s| s.top * 1.25).collect::<Vec<_>>());
    let y = b.band("voice coil", 4, cone.l, wires! { "freq": top });
    b.output("out", y);
    finish(b)
}

/// A close microphone. In front of the middle of the cone it hears the
/// buzz, towards the edge the body.
fn microphone() -> Arc<Patch> {
    let mut b = PatchBuilder::new("microphone");
    let x = b.input("in");
    let at = b.knob(dial("mic", 5.0, "Moves the microphone from the dark edge of the cone (0) to its bright centre (10)."));
    let bright = b.curve(at, &[(0.0, -11.0), (5.0, -2.5), (10.0, 4.0)]);
    let warm = b.curve(at, &[(0.0, 3.0), (5.0, 1.0), (10.0, -1.5)]);
    let y = b.band("brightness", 2, x, wires! { "freq": 2300.0, "gain": bright, "q": 0.6 });
    let y = b.band("closeness", 1, y, wires! { "freq": 220.0, "gain": warm, "q": 0.6 });
    b.output("out", y);
    finish(b)
}

/// A noise gate that listens to the guitar itself, where notes and hum are
/// still far apart, and shuts the amplifier behind it.
pub fn noise_gate(threshold: f32) -> Arc<Patch> {
    let mut b = PatchBuilder::new("noise gate");
    let (x, guitar) = (b.input("in"), b.input("guitar"));
    let at = b.knob(db("gate", threshold, -80.0, -20.0, "Shuts the amplifier when the guitar is quieter than this. All the way down it never does."));
    // Fully down means off.
    let off = b.konst(-79.0);
    let on = b.gt(at, off);
    let range = b.scale(on, 80.0);
    // The guitar arrives doubled, in volts; the knob speaks of the recording.
    let at = b.offset(at, 6.0);
    let y = b.effect("gate", "gate", Stereo::both(x), wires! {
        "side l": guitar, "side r": guitar, "use side": 1.0, "threshold": at, "range": range, "hysteresis": 6.0,
        "attack": 0.0003, "hold": 0.025, "release": 0.045, "side hp": 70.0,
    });
    b.output("out", y.l);
    finish(b)
}
