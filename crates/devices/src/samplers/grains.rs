//! grains: a sample scattered into dozens of overlapping crumbs. Hold a note
//! and wander through a moment of sound.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, Unit, View, VoiceMode};

use super::parts::{self, P, bipolar, hz, pct, secs};
use crate::Preset;

/// A cloud from any sample in the pool. Pitch follows the sample's root.
pub fn grains(name: &str, sample: &str) -> Arc<Patch> {
    let mut b = P::new(name);
    b.meta("sampler", "Turns one sample into a cloud of grains: frozen vowels, slow time, glittering dust.", 0.48);
    b.voice_mode(VoiceMode::poly(6));

    let place = b.instance1("place", &place(), &[]);
    let cloud = b.instance("cloud", &cloud(sample), &[place]);
    let tone = b.instance("filter", &filter(), &cloud);
    let env = b.instance1("amp envelope", &parts::envelope("amp envelope", "the cloud", ["attack", "decay", "sustain", "release"], [0.3, 1.0, 1.0, 1.2]), &[]);
    let vel = b.voice_velocity();
    let loud = b.mul(vel, env);
    let loud = b.scale(loud, 0.85);
    let (l, r) = (b.mul(tone[0], loud), b.mul(tone[1], loud));
    let all = parts::collect(&mut b, l, r);
    let wet = b.instance("space", &space(), &all);
    parts::finish(&mut b, [wet[0], wet[1]]);

    b.section("Cloud", View::Grains, &["position", "travel", "drift", "drift rate", "spray"], Some("cloud/grains"));
    b.section("Grains", View::Knobs, &["size", "density", "scatter", "shape", "backwards"], None);
    b.section("Pitch", View::Knobs, &["tune", "shimmer", "octaves"], None);
    b.section("Filter", View::Filter, &["cutoff", "resonance", "touch"], Some("filter/filter left"));
    b.section("Envelope", View::Envelope, &["attack", "decay", "sustain", "release"], Some("amp envelope/shape"));
    b.section("Space", View::Space, &["spread", "echo", "hall", "level"], Some("space/hall"));
    b.build()
}

/// Where in the sample the grains come from. The mod wheel moves it on.
fn place() -> Arc<Patch> {
    let mut b = P::new("place");
    let at = b.knob(pct("position", 0.35, "The place in the sample. Automate it, or use the mod wheel."));
    let drift = b.knob(pct("drift", 0.15, "Wanders around that place, differently for every voice."));
    let rate = b.knob(hz("drift rate", 0.13, 0.02, 8.0, "Speed of the wandering."));
    let curve = b.konst(6.0);
    let walk = b.kernel("walk", "lfo", Config::default(), &[("hz", rate), ("shape", curve)]);
    let walk = b.mul(walk.first(), drift);
    let walk = b.scale(walk, 0.4);
    let wheel = b.mod_wheel();
    let wheel = b.scale(wheel, 0.5);
    let sum = b.sum(&[at, walk, wheel]);
    let (lo, hi) = (b.konst(0.0), b.konst(0.98));
    let place = b.clamp(sum, lo, hi);
    b.output("place", place);
    b.build()
}

fn cloud(sample: &str) -> Arc<Patch> {
    let mut b = P::new("cloud");
    let place = b.input("place");
    let (trig, note) = (b.voice_trigger(), b.voice_note());
    let travel = b.knob(ParamSpec::new("travel", 0.0, -1.0, 1.0).doc("0 stands still, 1 plays at the original pace whatever the pitch, below 0 goes back in time."));
    let spray = b.knob(secs("spray", 0.05, 0.001, 1.0, "How far around the place grains are picked: from a buzz to a blur."));
    let size = b.knob(secs("size", 0.16, 0.008, 0.8, "Short grains crackle, long ones sing."));
    let density = b.knob(ParamSpec::new("density", 22.0, 1.0, 90.0).log().doc("Grains per second: single drops to a solid stream."));
    let scatter = b.knob(pct("scatter", 0.7, "Off, the grains fall in lockstep; on, like rain."));
    let shape = b.knob(pct("shape", 0.5, "Plucked grains, smooth ones, or grains that swell backwards."));
    let back = b.knob(pct("backwards", 0.0, "Share of grains that play in reverse."));
    let spread = b.knob(pct("spread", 0.7, "How far grains fly across the stereo field."));
    let tune = b.knob(ParamSpec::new("tune", 0.0, -24.0, 24.0).steps().unit(Unit::Semitones).doc("Moves the whole cloud up or down."));
    let shimmer = b.knob(pct("shimmer", 0.05, "Detunes every grain a little: from still to a swarm."));
    let shimmer = b.mul(shimmer, shimmer);
    let shimmer = b.scale(shimmer, 4.0);
    // A slow coin toss lifts the cloud by an octave now and then.
    let octaves = b.knob(pct("octaves", 0.0, "How often the grains jump up an octave."));
    let quick = b.konst(23.0);
    let steps = b.konst(5.0);
    let coin = b.kernel("coin", "lfo", Config::default(), &[("hz", quick), ("shape", steps)]);
    let up = b.gt(octaves, coin.out("unipolar"));
    let up = b.scale(up, 12.0);
    let pitch = b.add(tune, up);
    let ins = [
        ("trig", trig),
        ("note", note),
        ("position", place),
        ("speed", travel),
        ("spray", spray),
        ("size", size),
        ("density", density),
        ("jitter", scatter),
        ("shape", shape),
        ("reverse", back),
        ("spread", spread),
        ("pitch", pitch),
        ("pitch spray", shimmer),
    ];
    let c = b.kernel("grains", "granular", Config { sample: Some(sample.into()), ..Default::default() }, &ins);
    b.output("left", c.out("left"));
    b.output("right", c.out("right"));
    b.build()
}

fn filter() -> Arc<Patch> {
    let mut b = P::new("filter");
    let x = [b.input("left"), b.input("right")];
    let cutoff = b.knob(hz("cutoff", 9000.0, 60.0, 20_000.0, "How much of the treble gets through."));
    let resonance = b.knob(pct("resonance", 0.1, "Emphasises the edge, up to a whistle."));
    let touch = b.knob(bipolar("touch", 0.5, "Right: soft notes are darker. Left: soft notes are brighter."));
    let vel = b.voice_velocity();
    let soft = b.offset(vel, -0.8);
    let octaves = b.mul(soft, touch);
    let octaves = b.scale(octaves, 5.0);
    let ratio = b.exp2(octaves);
    let hz = b.mul(cutoff, ratio);
    let (lo, hi) = (b.konst(30.0), b.konst(20_000.0));
    let hz = b.clamp(hz, lo, hi);
    let clean = b.konst(0.0);
    let x = parts::low_pass(&mut b, x, hz, resonance, clean);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

fn space() -> Arc<Patch> {
    let mut b = P::new("space");
    let x = [b.input("left"), b.input("right")];
    let echo = b.knob(pct("echo", 0.15, "Dotted echoes in the tempo of the song."));
    let tempo = b.tempo();
    let sixty = b.konst(60.0);
    let beat = b.div(sixty, tempo);
    let (l, r) = (b.scale(beat, 0.75), b.scale(beat, 0.5));
    let mix = b.scale(echo, 0.6);
    let back = b.scale(echo, 0.6);
    let back = b.offset(back, 0.15);
    let x = parts::stereo(&mut b, "echo", "echo", x, &[("time l", l), ("time r", r), ("feedback", back), ("mix", mix)]);
    let hall = b.knob(pct("hall", 0.35, "From a dry room to a place without walls."));
    let octaves = b.scale(hall, 3.0);
    let decay = b.exp2(octaves);
    let decay = b.scale(decay, 1.5);
    let mix = b.scale(hall, 0.8);
    let x = parts::stereo(&mut b, "hall", "hall", x, &[("decay", decay), ("mix", mix)]);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

pub fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("frozen breath", &["pad", "still"], &[("position", 0.55), ("drift", 0.05), ("size", 0.35), ("density", 30.0), ("shimmer", 0.02), ("hall", 0.5)]),
        p("glitter", &["bright", "sparse"], &[("tune", 12.0), ("size", 0.05), ("density", 11.0), ("spray", 0.6), ("shape", 0.05), ("octaves", 0.35), ("attack", 0.01), ("echo", 0.5), ("hall", 0.6), ("spread", 1.0), ("level", 3.0)]),
        p("slow time", &["evolving", "pad"], &[("position", 0.02), ("travel", 0.15), ("drift", 0.0), ("size", 0.25), ("density", 28.0), ("attack", 0.8), ("release", 2.5)]),
        p("swarm", &["dense", "eerie"], &[("shimmer", 0.75), ("density", 60.0), ("size", 0.11), ("spray", 0.4), ("cutoff", 5000.0), ("drift", 0.5), ("hall", 0.45), ("level", -1.0)]),
        p("geiger", &["clicks", "rhythmic"], &[("size", 0.012), ("density", 9.0), ("scatter", 1.0), ("shape", 0.0), ("spray", 0.3), ("spread", 1.0), ("attack", 0.002), ("release", 0.2), ("echo", 0.35), ("hall", 0.2), ("level", 6.0)]),
        p("robot throat", &["buzzing", "tonal"], &[("scatter", 0.0), ("density", 82.0), ("size", 0.014), ("spray", 0.001), ("drift", 0.4), ("drift rate", 0.5), ("spread", 0.1), ("shimmer", 0.0), ("attack", 0.01), ("release", 0.2), ("hall", 0.1), ("echo", 0.0), ("cutoff", 6000.0), ("level", 0.0)]),
        p("backwards rain", &["reverse", "ambient"], &[("backwards", 1.0), ("shape", 0.95), ("size", 0.45), ("density", 9.0), ("spray", 0.5), ("hall", 0.7), ("octaves", 0.15), ("level", 0.0)]),
        p("deep field", &["dark", "drone"], &[("tune", -12.0), ("cutoff", 1200.0), ("resonance", 0.25), ("size", 0.6), ("density", 16.0), ("attack", 1.5), ("release", 5.0), ("hall", 0.9), ("drift", 0.6), ("drift rate", 0.05), ("level", 3.0)]),
        p("tape rewind", &["moving", "strange"], &[("travel", -1.0), ("position", 0.95), ("drift", 0.0), ("size", 0.09), ("density", 40.0), ("scatter", 0.3), ("attack", 0.02), ("shimmer", 0.15)]),
    ]
}
