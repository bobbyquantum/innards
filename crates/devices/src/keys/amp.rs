//! What electric keyboards are plugged into: preamp, speaker, tremolo and
//! chorus. Shared by `tines`, `reeds` and `clavi`.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, Unit};

use super::parts::{B, Craft, pct};

/// Drive and tone controls. The drive keeps its loudness, so the knob adds
/// dirt and not level.
pub fn preamp(drive: f32, bass: f32, treble: f32) -> Arc<Patch> {
    let mut b = B::new("preamp");
    let x = b.input("in");
    let drive = b.knob(pct("drive", drive, "From a clean input that only rounds off the hardest hits to a tube amplifier on ten."));
    let bass = b.knob(tone("bass", bass, "Warmth and weight below 200 Hz."));
    let treble = b.knob(tone("treble", treble, "Bell and bite above 2.5 kHz."));
    let gain = b.line(drive, 0.0, 30.0);
    let tube = b.part(
        "tube",
        "sat",
        0,
        &[("left", x), ("right", x), ("drive", gain)],
        &[("curve", 1.0), ("bias", 0.22), ("tone", -0.1)],
    );
    let low = b.part("bass", "eqband", 1, &[("in", tube.out("left")), ("gain", bass)], &[("freq", 190.0)]);
    let high = b.part("treble", "eqband", 2, &[("in", low.first()), ("gain", treble)], &[("freq", 2600.0)]);
    b.output("out", high.first());
    b.build()
}

fn tone(name: &str, at: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, at, -12.0, 12.0).unit(Unit::Db).doc(doc)
}

/// A pair of twelves in an open box: a hump, some bark, no fizz.
pub fn speaker(amount: f32) -> Arc<Patch> {
    let mut b = B::new("speaker");
    let x = b.input("in");
    let amount = b.knob(pct("speaker", amount, "Straight into the desk at 0, through a guitar speaker at 100 %."));
    let hump = b.scale(amount, 3.5);
    let bark = b.scale(amount, 4.0);
    let top = b.ratio(amount, 19_000.0, 4600.0);
    let floor = b.ratio(amount, 25.0, 85.0);
    let y = b.part("no rumble", "eqband", 3, &[("in", x), ("freq", floor)], &[]);
    let y = b.part("hump", "eqband", 0, &[("in", y.first()), ("gain", hump)], &[("freq", 130.0), ("q", 1.1)]);
    let y = b.part("bark", "eqband", 0, &[("in", y.first()), ("gain", bark)], &[("freq", 2300.0), ("q", 0.9)]);
    let y = b.part("cone", "eqband", 4, &[("in", y.first()), ("freq", top)], &[("q", 0.8)]);
    b.output("out", y.first());
    b.build()
}

/// Volume wobble that turns into panning. The mod wheel and aftertouch
/// deepen it.
pub fn tremolo(depth: f32, rate: f32, pan: f32) -> Arc<Patch> {
    let mut b = B::new("tremolo");
    let x = b.input("in");
    let depth = b.knob(pct("tremolo", depth, "Depth of the wobble; the mod wheel adds to it."));
    let rate = b.knob(ParamSpec::new("tremolo rate", rate, 0.3, 12.0).log().unit(Unit::Hz).doc("Speed of the wobble."));
    let pan = b.knob(pct("tremolo pan", pan, "Both speakers together at 0, swinging from side to side at 100 %."));
    let wheel = b.mod_wheel();
    let more = b.scale(wheel, 0.7);
    let depth = b.add(depth, more);
    let depth = b.limit(depth, 0.0, 1.0);
    let t = b.part("wobble", "tremolo", 0, &[("left", x), ("right", x), ("rate", rate), ("depth", depth), ("phase", pan)], &[("shape", 0.15)]);
    b.stereo_out(t.out("left"), t.out("right"));
    b.build()
}

/// A stereo chorus with one knob.
pub fn chorus(amount: f32) -> Arc<Patch> {
    let mut b = B::new("chorus");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct("chorus", amount, "Thickens and widens the sound with slowly drifting copies."));
    let mix = b.scale(amount, 0.5);
    let depth = b.line(amount, 0.25, 0.55);
    let c = b.part(
        "copies",
        "chorus",
        0,
        &[("left", l), ("right", r), ("depth", depth), ("mix", mix)],
        &[("rate", 0.6), ("voices", 3.0), ("low cut", 150.0)],
    );
    b.stereo_out(c.out("left"), c.out("right"));
    b.build()
}
