//! Guitar and bass amplifiers: valve circuits into a loudspeaker.
//!
//! A full-scale signal is one volt at the first grid, which is what a
//! hard-struck chord on a hot pickup gives. All of them are mono, like the
//! real thing; only the room microphones are stereo.

use std::sync::Arc;

use innards_engine::{Patch, PatchBuilder, Sig, View};

use super::parts::*;
use crate::Preset;

const CLIFF: usize = 2;

fn input_level() -> Arc<Patch> {
    let mut b = PatchBuilder::new("guitar input");
    let x = b.sum_in();
    let trim = b.knob(db("input", 0.0, -12.0, 18.0, "How hot the guitar comes in. Raise it for quiet recordings, lower it to clean up."));
    let y = b.gain_db(x, trim);
    let y = b.scale(y, 2.0);
    let y = b.label(y, "full scale = 1 volt");
    b.output("guitar", y);
    finish(b)
}

/// The last pair of valves, with the treble the speaker doesn't damp.
/// `evens` is how much louder it gets with `master`, to be taken back.
fn power_amp(default: f32, evens: &[(f32, f32)]) -> Arc<Patch> {
    let mut b = PatchBuilder::new("power amp");
    let x = b.input("in");
    let master = dial("master", default, "How hard the output valves work: more squash and thickness, hardly more level.");
    let drive = b.turn(master.clone(), 0.25, 1.0);
    let y = b.solder("output valves", &schematic("power-stage"), COARSE, wires! { "In": x, "Drive": drive }).first();
    let presence = b.knob(dial("presence", 5.0, "The very top: cutting edge or smooth."));
    let top = b.curve(presence, &[(0.0, -6.0), (5.0, 0.0), (10.0, 7.0)]);
    let y = b.band("presence shelf", 2, y, wires! { "freq": 2700.0, "gain": top, "q": 0.7 });
    let master = b.knob(master);
    let back = b.curve(master, evens);
    let back = b.label(back, "even level");
    let y = b.gain_db(y, back);
    b.output("out", y);
    finish(b)
}

fn out_level(b: &mut PatchBuilder, x: Stereo) {
    let g = b.knob(db("output", 0.0, -24.0, 12.0, "Level into the mix; doesn't change the tone."));
    let y = b.level("volume", x, g);
    b.stereo_out(y);
}

fn amp_sections(b: &mut PatchBuilder, front: &[&str], tone: &[&str], circuit: &str) {
    b.section("front", View::Knobs, front, None);
    b.section("preamp", View::Circuit, tone, Some(circuit));
    b.section("power amp", View::Circuit, &["master", "presence"], Some("power amp/output valves"));
    b.section("cabinet", View::Eq, &["speaker", "mic", "room"], Some("cabinet/speaker/cone"));
    b.section("out", View::Knobs, &["output"], None);
}

// ---- crunch --------------------------------------------------------------

fn two_stage(gain: [f32; 3], tone: [f32; 3], evens: &[(f32, f32)]) -> Arc<Patch> {
    let mut b = PatchBuilder::new("preamp");
    let x = b.input("in");
    let knob = dial("gain", gain[0], "From warm to singing. The two valves behind it do the rest, and your touch.");
    let g = b.turn(knob.clone(), gain[1], gain[2]);
    let pots = tone_pots(&mut b, tone);
    let y = b.solder("valves", &schematic("valve-preamp"), FINE, wires! {
        "In": x, "Gain": g, "Bass": pots[0], "Middle": pots[1], "Treble": pots[2], "Master": 0.8,
    });
    let knob = b.knob(knob);
    let back = b.curve(knob, evens);
    let back = b.label(back, "even level");
    let y = b.gain_db(y.first(), back);
    b.output("out", y);
    finish(b)
}

fn tone_pots(b: &mut PatchBuilder, [bass, middle, treble]: [f32; 3]) -> [Sig; 3] {
    [
        b.turn(dial("bass", bass, "Weight. The three tone knobs share one network, so each one shifts the others a little."), 0.0, 1.0),
        b.turn(dial("middle", middle, "Scooped at 0, forward at 10. The middle is where a guitar lives in a mix."), 0.0, 1.0),
        b.turn(dial("treble", treble, "Bite and pick."), 0.0, 1.0),
    ]
}

pub fn crunch() -> Arc<Patch> {
    let mut b = device("Crunch Amp", "guitar", "Two gain stages and a hard-working power amp: breaks up when you dig in, rocks when you turn it up.", 0.07);
    let x = b.stereo_in();
    let guitar = b.instance1("guitar input", &input_level(), &[x.l, x.r]);
    let y = b.instance1("preamp", &two_stage([5.5, 0.15, 1.0], [5.0, 6.0, 5.5], &[(0.0, 0.0), (10.0, 0.0)]), &[guitar]);
    let y = b.instance1("power amp", &power_amp(5.0, &[(0.0, 0.0), (10.0, 0.0)]), &[y]);
    let y = Stereo::of(&b.instance("cabinet", &guitar_cabinet(1), &[y]));
    out_level(&mut b, y);
    amp_sections(&mut b, &["input"], &["gain", "bass", "middle", "treble"], "preamp/valves");
    finish(b)
}

pub fn crunch_presets() -> Vec<Preset> {
    vec![]
}

// ---- high gain -----------------------------------------------------------

/// What goes in front of a big amplifier for tight riffs: the lows that
/// would flub are cut, the middle is pushed until diodes round it off.
fn tight_boost() -> Arc<Patch> {
    let mut b = PatchBuilder::new("tight boost");
    let x = b.input("in");
    let tight = b.knob(hz("tight", 110.0, 40.0, 400.0, "Cuts the bass before the distortion: palm mutes stay a punch and don't turn into a flap."));
    let y = b.band("low cut", 3, x, wires! { "freq": tight, "q": 0.6 });
    let boost = b.turn(dial("boost", 4.0, "A soft-clipping stage in front: more sustain, tighter attack."), 0.35, 1.0);
    let y = b.solder("diodes", &schematic("overdrive"), FINE, wires! { "In": y, "Drive": boost, "Tone": 0.6, "Level": 0.8 });
    b.output("out", y.first());
    finish(b)
}

pub fn highgain() -> Arc<Patch> {
    let mut b = device("High-Gain Amp", "guitar", "Tight, saturated and gated: riffs, palm mutes and leads that never end.", 0.98);
    let x = b.stereo_in();
    let guitar = b.instance1("guitar input", &input_level(), &[x.l, x.r]);
    let y = b.instance1("tight boost", &tight_boost(), &[guitar]);
    let y = b.instance1("preamp", &two_stage([6.0, 0.35, 1.0], [5.0, 4.5, 6.0], &[(0.0, 0.0), (10.0, 0.0)]), &[y]);
    let y = b.instance1("noise gate", &noise_gate(-52.0), &[y, guitar]);
    let y = b.instance1("power amp", &power_amp(4.0, &[(0.0, 0.0), (10.0, 0.0)]), &[y]);
    let y = Stereo::of(&b.instance("cabinet", &guitar_cabinet(CLIFF), &[y]));
    out_level(&mut b, y);
    amp_sections(&mut b, &["input", "gate", "tight", "boost"], &["gain", "bass", "middle", "treble"], "preamp/valves");
    finish(b)
}

pub fn highgain_presets() -> Vec<Preset> {
    vec![]
}
