//! Boxes for the floor in front of an amplifier. Mono, like the real ones.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, PatchBuilder, Sig, Unit, View};

use super::parts::*;
use crate::Preset;

const OUT: &str = "Level into whatever comes next; an amplifier takes it as more drive.";

fn level() -> ParamSpec {
    db("level", 0.0, -24.0, 12.0, OUT)
}

/// Mono in, one circuit, mono out: the skeleton of every drive pedal.
/// `inner` turns the guitar into the pedal's sound.
fn pedal(mut b: PatchBuilder, inner: &Arc<Patch>, board: &[&str], rest: &[&str]) -> Arc<Patch> {
    let x = b.stereo_in();
    let guitar = b.mono(x);
    let wet = b.instance1("pedal", inner, &[guitar]);
    let mix = b.knob(percent("blend", 1.0, "Down from 100 % the clean signal comes back underneath: keeps a bass solid."));
    let dry = b.instep("clean", Stereo::both(guitar), "circuit:2");
    let y = b.mix(dry.l, wet, mix);
    let level = b.knob(level());
    let y = b.gain_db(y, level);
    b.stereo_out(Stereo::both(y));
    b.section("circuit", View::Circuit, board, Some("pedal/circuit"));
    let mut all = rest.to_vec();
    all.extend(["blend", "level"]);
    b.section("sound", View::Scope, &all, Some("pedal/circuit"));
    finish(b)
}

fn drive_knob(name: &str, default: f32, doc: &str) -> ParamSpec {
    dial(name, default, doc)
}

/// Takes back what a drive knob adds in level.
fn even(b: &mut PatchBuilder, x: Sig, knob: ParamSpec, points: &[(f32, f32)]) -> Sig {
    let k = b.knob(knob);
    let back = b.curve(k, points);
    let back = b.label(back, "even level");
    b.gain_db(x, back)
}

fn tight(default: f32) -> ParamSpec {
    hz("tight", default, 20.0, 500.0, "Cuts bass before the distortion: loose and big, or tight and dry.")
}

// ---- overdrive and distortion --------------------------------------------

fn soft_clipper() -> Arc<Patch> {
    let mut b = PatchBuilder::new("soft clipper");
    let x = b.input("in");
    let cut = b.knob(tight(40.0));
    let x = b.band("tightness", 3, x, wires! { "freq": cut });
    let x = b.scale(x, 1.5);
    let x = b.label(x, "volts at the input");
    let drive = drive_knob("drive", 5.0, "From a warm push to thick and singing.");
    let pot = b.turn(drive.clone(), 0.15, 1.0);
    let tone = dial("tone", 5.0, "Dark and smooth to cutting.");
    let at = b.turn(tone.clone(), 0.0, 1.0);
    let y = b.solder("circuit", &schematic("overdrive"), FINE, wires! { "In": x, "Drive": pot, "Tone": at, "Level": 0.8 });
    let y = even(&mut b, y.first(), drive, &[(0.0, 0.6), (2.5, -2.7), (5.0, -5.0), (10.0, -6.5)]);
    let y = even(&mut b, y, tone, &[(0.0, 6.0), (5.0, 0.0), (7.5, -2.3), (10.0, -7.0)]);
    b.output("out", y);
    finish(b)
}

pub fn overdrive() -> Arc<Patch> {
    let b = device("Overdrive", "distortion", "Rounds off the peaks and pushes the middle: warm on its own, magic in front of an amplifier.", 0.22);
    pedal(b, &soft_clipper(), &["drive", "tone"], &["tight"])
}

pub fn overdrive_presets() -> Vec<Preset> {
    vec![
        Preset::new("warm push", &["overdrive", "warm", "rhythm"], &[("drive", 3.0), ("tone", 4.5)]),
        Preset::new("singing middle", &["overdrive", "lead", "sustain"], &[("drive", 7.5), ("tone", 5.5)]),
        Preset::new("in front of an amp", &["boost", "tight", "amp"], &[("drive", 1.0), ("tone", 6.0), ("tight", 120.0), ("level", 3.5)]),
        Preset::new("tight for riffs", &["boost", "metal", "amp"], &[("drive", 2.0), ("tone", 6.5), ("tight", 220.0), ("level", 5.0)]),
        Preset::new("bass with bones", &["bass", "overdrive", "blend"], &[("drive", 6.0), ("tone", 6.0), ("tight", 120.0), ("blend", 0.5)]),
        Preset::new("dull roar", &["overdrive", "dark", "fuzzy"], &[("drive", 10.0), ("tone", 2.0)]),
        Preset::new("keys on fire", &["keys", "overdrive", "organ"], &[("drive", 5.0), ("tone", 5.5), ("blend", 0.7)]),
    ]
}

fn hard_clipper() -> Arc<Patch> {
    let mut b = PatchBuilder::new("hard clipper");
    let x = b.input("in");
    let cut = b.knob(tight(40.0));
    let x = b.band("tightness", 3, x, wires! { "freq": cut });
    let drive = drive_knob("drive", 5.0, "How deep the tops are cut off.");
    let pot = b.turn(drive.clone(), 0.0, 0.9);
    let filter = dial("filter", 6.0, "Takes the fizz off: 0 is a blanket, 10 a saw.");
    let at = b.turn(filter.clone(), 0.0, 1.0);
    let y = b.solder("circuit", &schematic("distortion"), FINE, wires! { "In": x, "Drive": pot, "Filter": at, "Level": 0.8 });
    let y = even(&mut b, y.first(), drive, &[(0.0, -8.8), (5.0, -13.5), (10.0, -15.4)]);
    let y = even(&mut b, y, filter, &[(0.0, 7.5), (2.5, 2.9), (6.0, 0.0), (10.0, -0.4)]);
    b.output("out", y);
    finish(b)
}

pub fn distortion() -> Arc<Patch> {
    let b = device("Distortion", "distortion", "Hard, buzzing and even: chops the tops flat whatever you play.", 0.06);
    pedal(b, &hard_clipper(), &["drive", "filter"], &["tight"])
}

pub fn distortion_presets() -> Vec<Preset> {
    vec![
        Preset::new("flat top", &["distortion", "rock", "hard"], &[("drive", 5.0), ("filter", 6.0)]),
        Preset::new("chewed cable", &["distortion", "garage", "raw"], &[("drive", 8.0), ("filter", 4.5)]),
        Preset::new("splinter", &["distortion", "bright", "noisy"], &[("drive", 7.0), ("filter", 10.0), ("tight", 150.0), ("level", -2.0)]),
        Preset::new("under a blanket", &["distortion", "dark", "lead"], &[("drive", 9.0), ("filter", 2.5)]),
        Preset::new("bass grinder", &["bass", "distortion", "blend"], &[("drive", 7.0), ("filter", 5.0), ("tight", 180.0), ("blend", 0.5)]),
        Preset::new("drum bite", &["drums", "parallel", "dirt"], &[("drive", 3.0), ("filter", 5.0), ("tight", 80.0), ("blend", 0.3)]),
        Preset::new("barely there", &["distortion", "edge", "light"], &[("drive", 1.0), ("filter", 7.0)]),
    ]
}

// ---- fuzz ----------------------------------------------------------------

/// Two transistors in a loop.
struct Fuzz {
    circuit: &'static str,
    title: &'static str,
    /// Where `starve` begins, and the bias pot at 10.
    starve: (f32, f32),
    /// Levels to take back, against `fuzz` and `starve`.
    evens: [&'static [(f32, f32)]; 2],
}

fn fuzz(f: &Fuzz) -> Arc<Patch> {
    let mut b = PatchBuilder::new(f.title);
    let x = b.input("in");
    let knob = drive_knob("fuzz", 7.0, "From a splutter that follows your fingers to a wall.");
    let amount = b.turn(knob.clone(), 0.0, 1.0);
    let starve = dial("starve", f.starve.0, "Takes current away from the second transistor until notes tear off and gate themselves.");
    let bias = b.turn(starve.clone(), 0.0, f.starve.1);
    let y = b.solder("circuit", &schematic(f.circuit), FINE, wires! { "In": x, "Fuzz": amount, "Bias": bias, "Level": 0.8 });
    let tone = b.knob(dial("tone", 5.0, "Woolly to cutting."));
    let cut = b.sweep_dial(tone, 900.0, 12_000.0);
    let y = b.band("tone filter", 4, y.first(), wires! { "freq": cut, "q": 0.6 });
    let y = even(&mut b, y, knob, f.evens[0]);
    let y = even(&mut b, y, starve, f.evens[1]);
    b.output("out", y);
    finish(b)
}

const GERMANIUM: Fuzz = Fuzz {
    circuit: "fuzz-germanium",
    title: "germanium fuzz",
    starve: (3.0, 1.0),
    evens: [&[(0.0, -1.9), (2.5, -6.5), (5.0, -7.9), (10.0, -8.4)], &[(0.0, -6.2), (3.0, 0.0), (5.0, 3.4), (10.0, 9.0)]],
};

const SILICON: Fuzz = Fuzz {
    circuit: "fuzz-silicon",
    title: "silicon fuzz",
    starve: (2.5, 0.6),
    evens: [&[(0.0, -2.8), (2.5, -8.5), (5.0, -10.4), (10.0, -11.1)], &[(0.0, -4.3), (2.5, 0.0), (4.2, 2.8), (10.0, 13.0)]],
};

pub fn germanium() -> Arc<Patch> {
    let b = device("Germanium Fuzz", "distortion", "Woolly, lopsided and alive: cleans up when you play softly.", 0.09);
    pedal(b, &fuzz(&GERMANIUM), &["fuzz", "starve"], &["tone"])
}

pub fn germanium_presets() -> Vec<Preset> {
    vec![
        Preset::new("velvet hammer", &["fuzz", "warm", "sixties"], &[("fuzz", 7.0), ("starve", 3.0), ("tone", 4.5)]),
        Preset::new("rolls back clean", &["fuzz", "touch", "edge"], &[("fuzz", 1.5), ("starve", 3.0), ("tone", 6.0)]),
        Preset::new("heavy coat", &["fuzz", "thick", "bass"], &[("fuzz", 9.0), ("starve", 2.0), ("tone", 2.5), ("blend", 0.75)]),
        Preset::new("torn paper", &["fuzz", "sputter", "gated"], &[("fuzz", 6.0), ("starve", 8.0), ("tone", 6.0)]),
        Preset::new("one long note", &["fuzz", "sustain", "lead"], &[("fuzz", 10.0), ("starve", 3.0), ("tone", 5.0)]),
        Preset::new("half asleep", &["fuzz", "lofi", "soft"], &[("fuzz", 4.0), ("starve", 5.5), ("tone", 2.0)]),
    ]
}

pub fn silicon() -> Arc<Patch> {
    let b = device("Silicon Fuzz", "distortion", "The brighter, meaner fuzz: a saw-toothed wall, or a dying battery.", 0.6);
    pedal(b, &fuzz(&SILICON), &["fuzz", "starve"], &["tone"])
}

pub fn silicon_presets() -> Vec<Preset> {
    vec![
        Preset::new("sharp teeth", &["fuzz", "bright", "rock"], &[("fuzz", 7.0), ("starve", 2.5), ("tone", 6.0)]),
        Preset::new("saw wall", &["fuzz", "thick", "saturated"], &[("fuzz", 10.0), ("starve", 2.0), ("tone", 5.5)]),
        Preset::new("dying battery", &["fuzz", "sputter", "gated"], &[("fuzz", 7.0), ("starve", 7.5), ("tone", 6.0)]),
        Preset::new("insect", &["fuzz", "nasal", "thin"], &[("fuzz", 8.0), ("starve", 5.5), ("tone", 9.0), ("level", -2.0)]),
        Preset::new("bass monster", &["bass", "fuzz", "blend"], &[("fuzz", 9.0), ("starve", 2.5), ("tone", 4.0), ("blend", 0.6)]),
        Preset::new("smoothed over", &["fuzz", "lead", "dark"], &[("fuzz", 8.0), ("starve", 2.5), ("tone", 2.5)]),
        Preset::new("light scratch", &["fuzz", "edge", "rhythm"], &[("fuzz", 1.5), ("starve", 2.5), ("tone", 6.0)]),
    ]
}

fn folded() -> Arc<Patch> {
    let mut b = PatchBuilder::new("octave fuzz");
    let x = b.input("in");
    // Overtones would fold into a mess; the octave is clearest from a dull tone.
    let warm = b.knob(hz("focus", 2500.0, 400.0, 8000.0, "Dulls the guitar before the octave is made: low settings give a clear octave, high ones a snarl."));
    let x = b.band("focus filter", 4, x, wires! { "freq": warm });
    let x = b.scale(x, 3.0);
    let knob = drive_knob("fuzz", 6.0, "How hard the folded wave is driven.");
    let amount = b.turn(knob.clone(), 0.5, 1.0);
    let octave = b.turn(dial("octave", 10.0, "Fades in the mirrored half wave that lifts the note an octave."), 0.0, 1.0);
    let y = b.solder("circuit", &schematic("octave-fuzz"), FINE, wires! { "In": x, "Fuzz": amount, "Octave": octave, "Level": 0.8 });
    // Folding leaves the outline of every note behind, as a thud.
    let y = b.band("no thud", 3, y.first(), wires! { "freq": 95.0, "q": 0.7 });
    let y = even(&mut b, y, knob, &[(0.0, -9.0), (5.0, -12.0), (10.0, -13.0)]);
    b.output("out", y);
    finish(b)
}

pub fn octavefuzz() -> Arc<Patch> {
    let b = device("Octave Fuzz", "distortion", "Folds the wave over so that every note jumps up an octave, best high on the neck.", 0.8);
    pedal(b, &folded(), &["fuzz", "octave"], &["focus"])
}

pub fn octavefuzz_presets() -> Vec<Preset> {
    vec![
        Preset::new("high on the neck", &["octave", "fuzz", "lead"], &[("fuzz", 6.0), ("octave", 10.0), ("focus", 2500.0)]),
        Preset::new("bell in a storm", &["octave", "ringing", "clear"], &[("fuzz", 2.0), ("octave", 10.0), ("focus", 900.0)]),
        Preset::new("tearing metal", &["octave", "noisy", "wild"], &[("fuzz", 10.0), ("octave", 10.0), ("focus", 8000.0), ("level", -1.0)]),
        Preset::new("just the fuzz", &["fuzz", "plain", "thick"], &[("fuzz", 7.0), ("octave", 0.0), ("focus", 4000.0), ("level", 2.0)]),
        Preset::new("ghost above", &["octave", "subtle", "blend"], &[("fuzz", 4.0), ("octave", 10.0), ("focus", 1200.0), ("blend", 0.5)]),
        Preset::new("half folded", &["octave", "broken", "strange"], &[("fuzz", 8.0), ("octave", 5.0), ("focus", 3000.0), ("level", 2.0)]),
    ]
}

// ---- wah -----------------------------------------------------------------

/// Foot, touch and LFO added up to one pedal position.
fn foot() -> Arc<Patch> {
    let mut b = PatchBuilder::new("foot");
    let x = b.input("guitar");
    let pedal = b.knob(percent("pedal", 0.35, "Where the pedal stands: heel down is dark, toe down bright. Automate it."));
    let touch = b.knob(swing("touch", 0.0, "Your playing moves the pedal: up with every note, or down if negative."));
    let level = b.place("loudness", "follow", Default::default(), wires! {
        "in": x, "attack": 0.004,
        "release": seconds("fall", 0.18, 0.03, 1.0, "How quickly the pedal falls back after a note."),
    });
    // Quiet and loud playing both reach something: a square root.
    let loud = b.scale(level.out("env"), 2.0);
    let loud = b.sqrt(loud);
    let touched = b.mul(loud, touch);
    let sweep = b.knob(percent("sweep", 0.0, "Rocks the pedal by itself."));
    let rate = b.instance1("speed", &speed(hz("rate", 1.6, 0.1, 10.0, "Speed of the rocking when sync is off."), true, 4), &[]);
    let lfo = b.place("rocking", "lfo", Default::default(), wires! { "hz": rate, "smooth": 0.004 }).out("out");
    let half = b.scale(sweep, 0.5);
    let rocked = b.mul(lfo, half);
    let at = b.sum(&[pedal, touched, rocked]);
    let (lo, hi) = (b.konst(0.0), b.konst(1.0));
    let at = b.clamp(at, lo, hi);
    let at = b.label(at, "pedal position");
    b.output("position", at);
    finish(b)
}

pub fn wah() -> Arc<Patch> {
    let mut b = device("Wah", "filter", "The talking pedal: by foot, by touch, or rocking to the beat.", 0.17);
    let x = b.stereo_in();
    let guitar = b.mono(x);
    let at = b.instance1("foot", &foot(), &[guitar]);
    let y = b.solder("circuit", &schematic("wah"), FINE, wires! { "In": guitar, "Wah": at }).first();
    // The coil rings louder the higher it is tuned.
    let even = b.curve(at, &[(0.4, 10.5), (0.75, 5.0), (1.0, -0.5)]);
    let even = b.label(even, "even level");
    let y = b.gain_db(y, even);
    let dry = b.instep("clean", Stereo::both(guitar), "circuit:2");
    let mix = b.knob(mix(1.0));
    let y = b.mix(dry.l, y, mix);
    let level = b.knob(level());
    let y = b.gain_db(y, level);
    b.stereo_out(Stereo::both(y));
    b.section("pedal", View::Circuit, &["pedal"], Some("circuit"));
    b.section("touch", View::Knobs, &["touch", "fall"], None);
    b.section("rocking", View::Scope, &["sweep", "sync", "cycle", "rate"], Some("foot/rocking"));
    b.section("out", View::Knobs, &["mix", "level"], None);
    finish(b)
}

pub fn wah_presets() -> Vec<Preset> {
    vec![
        Preset::new("by foot", &["wah", "pedal", "classic"], &[("pedal", 0.35)]),
        Preset::new("it answers", &["wah", "touch", "funk"], &[("pedal", 0.15), ("touch", 0.7), ("fall", 0.15)]),
        Preset::new("backwards", &["wah", "touch", "reverse"], &[("pedal", 0.85), ("touch", -0.7), ("fall", 0.25)]),
        Preset::new("rocking eighths", &["wah", "rhythm", "sync"], &[("pedal", 0.45), ("sweep", 0.7), ("cycle", 5.0)]),
        Preset::new("slow tide", &["wah", "slow", "sync"], &[("pedal", 0.45), ("sweep", 0.75), ("cycle", 2.0)]),
        Preset::new("parked", &["wah", "fixed", "nasal"], &[("pedal", 0.62), ("mix", 0.85)]),
        Preset::new("quick chatter", &["wah", "rhythm", "fast"], &[("pedal", 0.4), ("sweep", 0.5), ("cycle", 6.0), ("touch", 0.25)]),
    ]
}

// ---- phaser --------------------------------------------------------------

pub fn fetphaser() -> Arc<Patch> {
    let mut b = device("Transistor Phaser", "modulation", "Four field-effect transistors turned slowly like dimmers: the soft, chewy swirl of old pedals.", 0.75);
    let x = b.stereo_in();
    let mono = b.mono(x);
    let rate = b.instance1("speed", &speed(hz("rate", 0.35, 0.03, 8.0, "Speed of the swirl when sync is off."), false, 1), &[]);
    let lfo = b.place("swirl", "lfo", Default::default(), wires! { "hz": rate, "shape": 0.6, "smooth": 0.004 }).out("out");
    let centre = b.knob(percent("centre", 0.5, "Where the notches hover."));
    let sweep = b.knob(percent("sweep", 0.6, "How far the notches travel."));
    let way = b.scale(sweep, 0.45);
    let moved = b.mul(lfo, way);
    let at = b.add(centre, moved);
    let at = b.label(at, "gate voltage");
    let feedback = b.turn(dial("chew", 4.0, "Feedback round the four stages: from a gentle sway to a hollow, vocal ring."), 0.0, 0.9);
    let y = b.solder("circuit", &schematic("jfet-phaser"), COARSE, wires! { "In": mono, "Sweep": at, "Feedback": feedback, "Depth": 1.0 }).first();
    // The circuit adds the shifted signal to the dry one. Subtracting it
    // instead puts peaks where the notches are: that goes to the right.
    let dry = b.instep("clean", Stereo::both(mono), "circuit:1").l;
    let twice = b.scale(dry, 2.0);
    let mirror = b.sub(twice, y);
    let wide = b.knob(percent("width", 0.5, "The notches of one side become peaks on the other. Mono at 0."));
    let right = b.mix(y, mirror, wide);
    let level = b.knob(level());
    let level = b.offset(level, -1.5);
    let out = b.level("volume", Stereo { l: y, r: right }, level);
    b.stereo_out(out);
    b.section("stages", View::Circuit, &["centre", "chew"], Some("circuit"));
    b.section("swirl", View::Scope, &["sweep", "sync", "cycle", "rate"], Some("swirl"));
    b.section("out", View::Knobs, &["width", "level"], None);
    finish(b)
}

pub fn fetphaser_presets() -> Vec<Preset> {
    vec![
        Preset::new("slow swirl", &["phaser", "slow", "classic"], &[("centre", 0.5), ("sweep", 0.6), ("cycle", 1.0), ("chew", 4.0)]),
        Preset::new("chewy chords", &["phaser", "vocal", "rhythm"], &[("centre", 0.45), ("sweep", 0.7), ("cycle", 2.0), ("chew", 8.0)]),
        Preset::new("barely moving", &["phaser", "subtle", "wide"], &[("centre", 0.55), ("sweep", 0.25), ("cycle", 0.0), ("chew", 1.0), ("width", 0.8)]),
        Preset::new("fast wobble", &["phaser", "fast", "rotary"], &[("sync", 0.0), ("rate", 5.5), ("sweep", 0.35), ("centre", 0.5), ("chew", 3.0)]),
        Preset::new("hollow", &["phaser", "static", "filter"], &[("sweep", 0.0), ("centre", 0.4), ("chew", 9.0), ("width", 0.2)]),
        Preset::new("wide keys", &["phaser", "stereo", "keys"], &[("centre", 0.5), ("sweep", 0.5), ("cycle", 2.0), ("chew", 3.0), ("width", 1.0)]),
        Preset::new("mono pedal", &["phaser", "mono", "simple"], &[("centre", 0.5), ("sweep", 0.6), ("sync", 0.0), ("rate", 0.4), ("chew", 5.0), ("width", 0.0)]),
    ]
}

// ---- ring modulator ------------------------------------------------------

pub fn ringmod() -> Arc<Patch> {
    let mut b = device("Ring Modulator", "modulation", "Multiplies the sound with a tone in a ring of diodes: bells, robots, broken radios, tremolo.", 0.52);
    let x = b.stereo_in();
    let hertz = b.knob(hz("frequency", 220.0, 0.5, 5000.0, "The tone it is multiplied with. Below 15 Hz you hear it as a tremolo, above as clangorous sidebands."));
    let wobble = b.knob(semitones("wobble", 0.0, 0.0, 24.0, "How far an LFO bends the tone."));
    let lfo = b.place("wobble LFO", "lfo", Default::default(), wires! {
        "hz": hz("wobble rate", 0.5, 0.05, 12.0, "Speed of the bending."),
    }).out("out");
    let bend = b.mul(lfo, wobble);
    let bend = b.scale(bend, 1.0 / 12.0);
    let ratio = b.exp2(bend);
    let tone = b.mul(hertz, ratio);
    let spread = b.knob(cents_knob("spread", 0.0, 100.0, "Tunes the right side a little higher, so that both sides beat against each other."));
    let up = b.scale(spread, 1.0 / 1200.0);
    let up = b.exp2(up);
    let tone_r = b.mul(tone, up);
    let shape = b.knob(plain("shape", 0.0, 0.0, 3.0, "Wave of the tone: sine, triangle, saw, pulse. The rougher, the denser the sidebands."));
    let depth = b.turn(dial("depth", 8.0, "Level of the tone in the ring; low settings sputter."), 0.2, 1.0);
    let mut side = |name: &str, x: Sig, hz: Sig| {
        let carrier = b.place(&format!("{name} tone"), "osc", Default::default(), wires! { "hz": hz, "shape": shape, "drift": 0.0 });
        b.solder(&format!("{name} ring"), &schematic("ring-modulator"), FINE, wires! { "Signal": x, "Carrier": carrier.first(), "Depth": depth }).first()
    };
    let wet = Stereo { l: side("left", x.l, tone), r: side("right", x.r, tone_r) };
    let dry = b.instep("clean", x, "circuit:2");
    let mix = b.knob(mix(1.0));
    let y = b.blend("dry / wet", dry, wet, mix);
    let level = b.knob(level());
    let y = b.level("volume", y, level);
    b.stereo_out(y);
    b.section("ring", View::Circuit, &["frequency", "depth", "shape"], Some("left ring"));
    b.section("movement", View::Scope, &["wobble", "wobble rate", "spread"], Some("wobble LFO"));
    b.section("out", View::Knobs, &["mix", "level"], None);
    finish(b)
}

pub fn ringmod_presets() -> Vec<Preset> {
    vec![
        Preset::new("broken bells", &["ring", "metallic", "bells"], &[("frequency", 440.0), ("depth", 8.0)]),
        Preset::new("machine voice", &["ring", "robot", "voice"], &[("frequency", 55.0), ("shape", 2.0), ("depth", 8.0), ("mix", 0.8)]),
        Preset::new("square tremor", &["ring", "tremolo", "slow"], &[("frequency", 6.0), ("depth", 10.0)]),
        Preset::new("underwater station", &["ring", "wobble", "scifi"], &[("frequency", 300.0), ("wobble", 5.0), ("wobble rate", 0.3), ("spread", 20.0)]),
        Preset::new("two clocks", &["ring", "beating", "wide"], &[("frequency", 110.0), ("spread", 60.0), ("mix", 0.6)]),
        Preset::new("glass dust", &["ring", "high", "shimmer"], &[("frequency", 1500.0), ("mix", 0.35), ("depth", 7.0)]),
        Preset::new("falling satellites", &["ring", "wild", "sweep"], &[("frequency", 700.0), ("wobble", 20.0), ("wobble rate", 0.12), ("shape", 1.0), ("spread", 35.0)]),
    ]
}

fn cents_knob(name: &str, default: f32, max: f32, doc: &str) -> ParamSpec {
    plain(name, default, 0.0, max, doc).unit(Unit::Cents)
}
