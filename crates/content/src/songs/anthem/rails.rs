//! The bass of the song: a reese that rides on rails.
//!
//! `wheels` is the thing to open. Rails have joints, and a carriage has two
//! axles at each end, so every joint is passed twice: da-dum. A sequencer
//! plays the joints, a delay line makes the second axle out of the first, and
//! the sum of the two opens the filter, bends the saws and leans the whole
//! carriage to one side.

use std::sync::Arc;

use innards_devices::synths::parts::{self, P, hz, pct, pick};
use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, Sig, View, VoiceMode};

pub fn rails() -> Arc<Patch> {
    let mut b = P::new("Rails");
    b.meta("bass", "A reese on a railway: every joint in the rails is passed twice, da-dum, and shakes the filter.", 0.98);
    b.voice_mode(VoiceMode::mono(0.05, true));

    let note = b.voice_note();
    let wheels = b.instance("wheels", &wheels(), &[]);
    let saws = b.instance("carriage", &carriage(), &[note, wheels[1]]);
    let vel = parts::eased_velocity(&mut b);
    let env = b.instance1("amp envelope", &parts::envelope("amp envelope", "the sound", ["attack", "decay", "sustain", "release"], [0.005, 1.0, 1.0, 0.08]), &[]);
    let half = b.konst(0.5);
    let touch = parts::touch_of(&mut b, vel, half);
    let gain = b.mul(env, touch);
    let sides = ["left", "right"].map(|side| {
        let i = usize::from(side == "right");
        let x = b.mul(saws[i], gain);
        b.voice_sum(x)
    });
    let open = b.voice_sum(wheels[0]);
    let note = b.voice_sum(note);
    let toned = b.instance("filter", &filter(), &[sides[0], sides[1], open, note]);
    let lean = b.voice_sum(wheels[2]);
    let track = b.instance("track bed", &track_bed(), &[toned[0], toned[1], lean]);
    let out = b.instance("output", &parts::output(), &track);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section("Wheels", View::Scope, &["speed", "joints", "axles", "sway"], Some("wheels/both axles"));
    b.section("Carriage", View::Knobs, &["rattle", "hollow"], None);
    b.section("Filter", View::Filter, &["cutoff", "resonance", "steam"], Some("filter/ladder left"));
    b.section("Track bed", View::Knobs, &["grit", "floor", "width"], None);
    b.section("Amp envelope", View::Envelope, &["attack", "decay", "sustain", "release"], Some("amp envelope/shape"));
    b.section("Output", View::Knobs, &["level"], None);
    b.build()
}

/// Where the joints are, and what they do to the train.
fn wheels() -> Arc<Patch> {
    let mut b = P::new("wheels");
    let speed = b.knob(ParamSpec::choice("speed", 1, &["slow", "cruising", "express"]).doc("How fast the joints go by, locked to the song."));
    let joints = b.knob(pct("joints", 0.6, "How hard the wheels hit them: how far the filter jumps open."));
    let axles = b.knob(ParamSpec::new("axles", 0.5, 0.25, 1.0).doc("Distance between the two axles of a bogie, in beats: the gap between da and dum."));
    let sway = b.knob(pct("sway", 0.4, "The carriage rocks slowly from side to side and pulls the saws apart."));

    let song = b.beat();
    let rate = pick(&mut b, speed, &[1.0, 2.0, 4.0]);
    // Eight steps to a rail; value is the weight of the joint.
    let joint = Config { points: vec![[1.0, 0.4], [0.0, 0.0], [0.0, 0.0], [0.7, 0.4], [0.0, 0.0], [0.0, 0.0], [0.85, 0.4], [0.0, 0.0]], ..Default::default() };
    let rail = b.kernel("rail", "steps", joint, &[("beats", song), ("rate", rate)]);
    let (quick, slack) = (b.konst(0.004), b.konst(0.11));
    let bump = b.mul(rail.out("gate"), rail.out("value"));
    let first = b.kernel("first axle", "slew", Config::default(), &[("in", bump), ("up", quick), ("down", slack)]).first();
    // The second axle meets the same joint a moment later.
    let tempo = b.tempo();
    let sixty = b.konst(60.0);
    let beat = b.div(sixty, tempo);
    let gap = b.mul(beat, axles);
    let second = b.kernel("second axle", "delay", Config::default(), &[("in", first), ("time", gap)]).first();
    let second = b.scale(second, 0.7);
    let both = b.add(first, second);
    let both = b.label(both, "both axles");
    let cycle = b.konst(16.0);
    let rock = b.kernel("rock", "lfo", Config::default(), &[("beats", song), ("cycle", cycle)]).first();
    let rock = b.mul(rock, sway);

    let up = b.mul(both, joints);
    let up = b.scale(up, 2.6);
    let lift = b.scale(rock, 0.7);
    let open = b.add(up, lift);
    let apart = b.scale(rock, 0.35);
    let knock = b.scale(both, 0.25);
    let apart = b.add(apart, knock);
    let apart = b.offset(apart, 1.0);
    b.output("open", open);
    b.output("apart", apart);
    b.output("lean", rock);
    b.build()
}

/// Four saws in two pairs, one pair to a side.
fn carriage() -> Arc<Patch> {
    let mut b = P::new("carriage");
    let (note, apart) = (b.input("note"), b.input("apart"));
    let rattle = b.knob(parts::cents("rattle", 13.0, 0.0, 60.0, "How far apart the saws are: rolling to rattling."));
    let hollow = b.knob(pct("hollow", 0.2, "From saw towards pulse."));
    let shape = b.offset(hollow, 2.0);
    let apart = b.mul(rattle, apart);
    let apart = b.scale(apart, 0.01);
    let to_hz = parts::to_hz();
    let calm = b.konst(0.08);
    let saw = |b: &mut P, key: &str, off: f32| {
        let off = b.scale(apart, off);
        let n = b.add(note, off);
        let f = b.instance1(&format!("{key} hz"), &to_hz, &[n]);
        b.kernel(key, "osc", Config::default(), &[("hz", f), ("shape", shape), ("drift", calm)]).first()
    };
    let (a, z) = (saw(&mut b, "front left", 1.0), saw(&mut b, "back left", -0.72));
    let (c, d) = (saw(&mut b, "front right", 0.64), saw(&mut b, "back right", -1.1));
    let (left, right) = (b.add(a, z), b.add(c, d));
    let (left, right) = (b.scale(left, 0.5), b.scale(right, 0.5));
    b.output("left", left);
    b.output("right", right);
    b.build()
}

fn filter() -> Arc<Patch> {
    let mut b = P::new("filter");
    let x = [b.input("left"), b.input("right")];
    let (open, note) = (b.input("open"), b.input("note"));
    let cutoff = b.knob(hz("cutoff", 420.0, 60.0, 8000.0, "Where the filter rests between two joints."));
    let res = b.knob(pct("resonance", 0.2, "Emphasis at the edge."));
    let steam = b.knob(pct("steam", 0.4, "Pushes the ladder until it hisses."));
    let key = b.offset(note, -33.0);
    let key = b.scale(key, 0.4 / 12.0);
    let octaves = b.add(open, key);
    let ratio = b.exp2(octaves);
    let fc = b.mul(cutoff, ratio);
    let (lo, hi) = (b.konst(40.0), b.konst(12_000.0));
    let fc = b.clamp(fc, lo, hi);
    for (side, x) in ["left", "right"].into_iter().zip(x) {
        let y = b.kernel(&format!("ladder {side}"), "ladder", Config::default(), &[("in", x), ("cutoff", fc), ("resonance", res), ("drive", steam)]);
        b.output(side, y.first());
    }
    b.build()
}

/// Gravel, and nothing at the bottom, where another instrument lives.
fn track_bed() -> Arc<Patch> {
    let mut b = P::new("track bed");
    let (l, r, lean) = (b.input("left"), b.input("right"), b.input("lean"));
    let grit = b.knob(pct("grit", 0.4, "Distortion under the wheels."));
    let floor = b.knob(hz("floor", 90.0, 20.0, 400.0, "Everything below is left to another instrument."));
    let width = b.knob(pct("width", 0.7, "How far the two sides are apart; below 200 Hz it stays in the middle."));
    let drive = b.scale(grit, 22.0);
    let kind = b.konst(1.2);
    let d = b.kernel("gravel", "sat", Config::default(), &[("left", l), ("right", r), ("drive", drive), ("curve", kind)]);
    let cut = |b: &mut P, key: &str, x: Sig, f: Sig| b.kernel(key, "eqband", parts::mode(3), &[("in", x), ("freq", f)]).first();
    let mid = b.add(d.out("left"), d.out("right"));
    let mid = b.scale(mid, 0.5);
    let mid = cut(&mut b, "cut middle", mid, floor);
    let side = b.sub(d.out("left"), d.out("right"));
    let side = b.scale(side, 0.5);
    let side = b.mul(side, width);
    let low = b.konst(200.0);
    let side = cut(&mut b, "cut sides", side, low);
    // The carriage leans: a little of the middle goes over to one side.
    let tilt = b.mul(side, lean);
    let mid = b.add(mid, tilt);
    let (left, right) = (b.add(mid, side), b.sub(mid, side));
    b.output("left", left);
    b.output("right", right);
    b.build()
}
