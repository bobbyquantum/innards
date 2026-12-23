//! For singers, and for things that should sound like one.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, PatchBuilder, Sig, Unit, View};

use super::parts::*;
use crate::Preset;

// ---- tune ----------------------------------------------------------------

/// Autotune with its knobs. `full` adds the ones that change the voice
/// itself; the amount is called `tuning amount` where it has to share a
/// faceplate.
pub fn tuner(speed: f32, humanise: f32, full: bool) -> Arc<Patch> {
    let mut b = PatchBuilder::new("tuning");
    let x = b.stereo_in();
    let speed = b.knob(from_zero(seconds("speed", speed, 0.001, 0.4, "Time to reach the note: zero is the hard robotic step, long is a natural singer.")));
    let ms = b.scale(speed, 1000.0);
    let ms = b.label(ms, "milliseconds");
    let amount = if full { "amount" } else { "tuning amount" };
    let mut wires = wires! {
        "key": key(),
        "scale": scale(0),
        "speed": ms,
        "humanize": percent("humanise", humanise, "Lets vibrato and small drifts of held notes live."),
        "amount": percent(amount, 1.0, "How much of the error is corrected."),
    };
    if full {
        wires.extend(wires! {
            "transpose": semitones("transpose", 0.0, -24.0, 24.0, "Moves the tuned voice.").steps(),
            "formant": semitones("throat", 0.0, -12.0, 12.0, "Size of the singer: down is a giant, up a child."),
            "sensitivity": percent("sensitivity", 0.5, "How readily breathy sound counts as sung."),
        });
    }
    let y = b.effect("autotune", "autotune", x, wires);
    b.stereo_out(y);
    finish(b)
}

/// Removes what would confuse the pitch tracker.
fn rumble_filter() -> Arc<Patch> {
    let mut b = PatchBuilder::new("clean input");
    let x = b.stereo_in();
    let f = b.knob(hz("low cut", 70.0, 20.0, 400.0, "Removes rumble before the voice is tuned."));
    let y = b.effect_with("eq", "eq8", mode(1), x, wires! { "low cut": f });
    b.stereo_out(y);
    finish(b)
}

pub fn tune() -> Arc<Patch> {
    let mut b = device("Tune", "voice", "Pulls singing into key, from invisible help to the full robot.", 0.90);
    let x = b.stereo_in();
    let clean = b.stage("clean input", &rumble_filter(), x, &[]);
    let y = b.stage("tuning", &tuner(0.018, 0.15, true), clean, &[]);
    let double = b.knob(percent("double", 0.0, "Adds two loose copies left and right."));
    let y = b.stage("doubler", &doubler(), y, &[double]);
    let dry = b.instep("untuned in step", x, "autotune");
    let t = b.knob(mix(1.0));
    let y = b.blend("mix with dry", dry, y, t);
    b.stereo_out(y);
    b.section("pitch", View::Pitch, &["key", "scale", "speed", "humanise", "amount"], Some("tuning/autotune"));
    b.section("voice", View::Voice, &["transpose", "throat", "sensitivity", "low cut"], Some("tuning/autotune"));
    b.section("out", View::Knobs, &["double", "mix"], None);
    finish(b)
}

pub fn tune_presets() -> Vec<Preset> {
    vec![
        Preset::new("Nobody will notice", &["natural"], &[("speed", 0.12), ("humanise", 0.7), ("amount", 0.75)]),
        Preset::new("Radio pop", &["pop"], &[("speed", 0.02), ("humanise", 0.2)]),
        Preset::new("Robot heart", &["hard", "trap"], &[("speed", 0.0), ("humanise", 0.0)]),
        Preset::new("Sad robot in minor", &["hard", "minor"], &[("speed", 0.0), ("humanise", 0.0), ("scale", 2.0), ("throat", -1.5), ("double", 0.3)]),
        Preset::new("Pentatonic leaps", &["special"], &[("speed", 0.0), ("humanise", 0.0), ("scale", 10.0)]),
        Preset::new("Helium twin", &["special"], &[("transpose", 12.0), ("throat", 3.0), ("speed", 0.01), ("mix", 0.5)]),
        Preset::new("Giant downstairs", &["dark", "special"], &[("transpose", -12.0), ("throat", -5.0), ("speed", 0.01)]),
        Preset::new("Loose double", &["wide"], &[("speed", 0.05), ("humanise", 0.4), ("double", 0.7)]),
    ]
}

// ---- choir ---------------------------------------------------------------

const INTERVALS: [&str; 15] = [
    "octave below",
    "seventh below",
    "sixth below",
    "fifth below",
    "fourth below",
    "third below",
    "second below",
    "unison",
    "second above",
    "third above",
    "fourth above",
    "fifth above",
    "sixth above",
    "seventh above",
    "octave above",
];

/// A voice's interval, counted in steps of the scale.
fn interval(name: &str, steps: f32) -> ParamSpec {
    let mut p = choice(name, 0, &INTERVALS, "Interval to the lead, always inside the scale.");
    (p.min, p.max, p.default) = (-7.0, 7.0, steps);
    p
}

/// Three singers. Two rows of them with different habits make six.
fn row() -> Arc<Patch> {
    let mut b = PatchBuilder::new("three singers");
    let lead = b.input("lead");
    let (loose, spread, throat) = (b.input("loose"), b.input("spread"), b.input("throat"));
    let levels = [b.input("level 1"), b.input("level 2"), b.input("level 3")];
    let k = b.place("harmony", "harmony", Config::default(), wires! {
        "in": lead, "key": key(), "scale": scale(1),
        "steps 1": interval("voice 1", 2.0),
        "steps 2": interval("voice 2", 4.0),
        "steps 3": interval("voice 3", -3.0),
        "level 1": levels[0], "level 2": levels[1], "level 3": levels[2],
        "tight": percent("tight", 0.6, "Copies the lead's tuning, or sings exactly in key."),
        "humanize": loose, "spread": spread, "formant": throat, "dry": 0.0,
    });
    b.stereo_out(Stereo { l: k.out("left"), r: k.out("right") });
    finish(b)
}

pub fn choir() -> Arc<Patch> {
    let mut b = device("Choir", "voice", "Backing singers that follow the lead through key and scale.", 0.84);
    let x = b.stereo_in();
    let lead = b.mono(x);
    let levels: Vec<Sig> = [("level 1", 0.55), ("level 2", 0.45), ("level 3", 0.4)]
        .into_iter()
        .map(|(n, v)| b.knob(percent(n, v, "Level of this voice.")))
        .collect();
    let loose = b.knob(percent("humanise", 0.45, "Wandering pitch and late entries, so it sounds like people."));
    let spread = b.knob(percent("spread", 0.8, "How wide the singers stand."));
    let throat = b.knob(semitones("throat", 0.0, -12.0, 12.0, "Size of the singers: down is men, up is children."));

    let singers = row();
    let front = b.stage_mono("front row", &singers, lead, &[loose, spread, throat, levels[0], levels[1], levels[2]]);
    // The second row is a bit bigger, looser and on the other side.
    let size = b.offset(throat, -0.8);
    let size = b.label(size, "slightly bigger");
    let more = b.span(loose, 0.4, 1.0);
    let more = b.label(more, "looser");
    let other = b.scale(spread, 0.6);
    let other = b.label(other, "further in");
    let back = b.stage_mono("back row", &singers, lead, &[more, other, size, levels[0], levels[1], levels[2]]);
    let crowd = b.knob(percent("crowd", 0.5, "Brings in a second row: six singers instead of three."));
    let back = b.times(Stereo { l: back.r, r: back.l }, crowd);
    let all = b.plus(front, back);
    let all = b.stage("group", &group(), all, &[]);

    let dry = b.instep("lead in step", x, "harmony");
    let g = b.knob(db("lead", 0.0, -60.0, 6.0, "Level of the original voice."));
    let dry = b.level("lead level", dry, g);
    let g = b.knob(db("choir", -3.0, -40.0, 12.0, "Level of all the singers."));
    let all = b.level("choir level", all, g);
    let y = b.plus(dry, all);
    b.stereo_out(y);
    b.section("scale", View::Pitch, &["key", "scale", "tight"], Some("front row/harmony"));
    b.section("voices", View::Knobs, &["voice 1", "level 1", "voice 2", "level 2", "voice 3", "level 3"], None);
    b.section("singers", View::Voice, &["throat", "humanise", "spread", "crowd"], Some("front row/harmony"));
    b.section("group", View::Knobs, &["low cut", "air", "shimmer"], None);
    b.section("mix", View::Knobs, &["lead", "choir"], None);
    finish(b)
}

/// Backing vocals share a treatment: thin below, airy above, slightly blurred.
fn group() -> Arc<Patch> {
    let mut b = PatchBuilder::new("group");
    let x = b.stereo_in();
    let y = b.effect("eq", "eq8", x, wires! {
        "low cut": hz("low cut", 160.0, 20.0, 800.0, "Keeps the backing out of the lead's way."),
        "high freq": 7000.0,
        "high gain": db("air", 2.0, -12.0, 12.0, "Breath of the group."),
    });
    let y = b.effect("shimmer", "chorus", y, wires! {
        "rate": 0.5, "depth": 0.3, "voices": 2.0, "warmth": 0.0, "tone": 14_000.0, "delay": 12.0,
        "mix": percent("shimmer", 0.25, "Blurs the singers into one group."),
    });
    b.stereo_out(y);
    finish(b)
}

trait MonoStage {
    fn stage_mono(&mut self, key: &str, p: &Arc<Patch>, x: Sig, more: &[Sig]) -> Stereo;
}
impl MonoStage for PatchBuilder {
    fn stage_mono(&mut self, key: &str, p: &Arc<Patch>, x: Sig, more: &[Sig]) -> Stereo {
        let mut ins = vec![x];
        ins.extend(more);
        let o = self.instance(key, p, &ins);
        Stereo { l: o[0], r: o[1] }
    }
}

pub fn choir_presets() -> Vec<Preset> {
    vec![
        Preset::new("Third and fifth", &["major"], &[]),
        Preset::new("Minor trio", &["minor"], &[("scale", 2.0), ("voice 3", -2.0)]),
        Preset::new("One close harmony", &["duet"], &[("level 2", 0.0), ("level 3", 0.0), ("level 1", 0.8), ("crowd", 0.0), ("spread", 0.3)]),
        Preset::new("Octave stack", &["thick"], &[("voice 1", 7.0), ("voice 2", 0.0), ("voice 3", -7.0), ("level 1", 0.3), ("level 2", 0.7), ("tight", 0.4)]),
        Preset::new("Everybody sings along", &["unison", "wide"], &[("voice 1", 0.0), ("voice 2", 0.0), ("voice 3", 0.0), ("level 1", 0.6), ("level 2", 0.6), ("level 3", 0.6), ("humanise", 1.0), ("tight", 0.0), ("crowd", 1.0), ("spread", 1.0)]),
        Preset::new("Children upstairs", &["high"], &[("voice 1", 4.0), ("voice 2", 7.0), ("voice 3", 2.0), ("throat", 4.0), ("low cut", 350.0), ("air", 4.0)]),
        Preset::new("Monks", &["low", "dark"], &[("voice 1", -3.0), ("voice 2", -7.0), ("voice 3", 0.0), ("throat", -3.5), ("low cut", 60.0), ("air", -6.0), ("scale", 5.0), ("choir", -1.0)]),
        Preset::new("Choir without a leader", &["pad"], &[("lead", -60.0), ("crowd", 1.0), ("choir", 1.0), ("shimmer", 0.6)]),
    ]
}

// ---- vocoder -------------------------------------------------------------

/// Four slightly drifting saws playing a chord.
fn chord() -> Arc<Patch> {
    let mut b = PatchBuilder::new("chord");
    let root = b.knob(plain("note", 48.0, 24.0, 72.0, "Lowest note of the built-in synth, as a key number: 48 is C.").steps());
    let names = ["octaves", "fifth", "major", "minor", "sus four", "major seventh", "minor seventh"];
    let kind = b.knob(choice("chord", 3, &names, "Chord of the built-in synth."));
    let voices: [(&str, [f32; 7]); 4] = [
        ("first", [0.0; 7]),
        ("second", [12.0, 7.0, 4.0, 3.0, 5.0, 4.0, 3.0]),
        ("third", [24.0, 12.0, 7.0, 7.0, 7.0, 7.0, 7.0]),
        ("fourth", [12.05, 19.0, 12.0, 12.0, 12.0, 11.0, 10.0]),
    ];
    let mut outs = Vec::new();
    for (name, steps) in voices {
        let up = b.pick(kind, &steps);
        let up = b.label(up, "semitones up");
        let n = b.add(root, up);
        let octaves = b.offset(n, -69.0);
        let octaves = b.scale(octaves, 1.0 / 12.0);
        let ratio = b.exp2(octaves);
        let hz = b.scale(ratio, 440.0);
        let hz = b.label(hz, "note to Hz");
        outs.push(b.place(&format!("{name} saw"), "supersaw", Config::default(), wires! { "hz": hz }));
    }
    let side = |b: &mut PatchBuilder, port: &str| {
        let parts: Vec<Sig> = outs.iter().map(|o| o.out(port)).collect();
        let sum = b.sum(&parts);
        b.scale(sum, 0.4)
    };
    let y = Stereo { l: side(&mut b, "left"), r: side(&mut b, "right") };
    b.stereo_out(y);
    finish(b)
}

/// What the vocoder lets speak.
fn carrier() -> Arc<Patch> {
    let mut b = PatchBuilder::new("carrier");
    let side = b.side_in();
    let which = b.knob(choice("carrier", 0, &["chord", "whisper", "side chain"], "What is made to speak: the built-in chord, noise, or another track."));
    let which = b.soften("fade", which, 0.02);
    let c = b.instance("chord", &chord(), &[]);
    let n = b.place("breath", "noise", Config::default(), vec![]);
    let air = b.scale(n.out("white"), 0.35);
    let options = [Stereo { l: c[0], r: c[1] }, Stereo::both(air), side];
    let mut y: Option<Stereo> = None;
    for (k, o) in options.into_iter().enumerate() {
        let on = b.near(which, k);
        let part = b.times(o, on);
        y = Some(match y {
            Some(y) => b.plus(y, part),
            None => part,
        });
    }
    b.stereo_out(y.unwrap_or(side));
    finish(b)
}

pub fn vocoder() -> Arc<Patch> {
    let mut b = device("Vocoder", "voice", "Makes a chord, a breath or another track speak your words.", 0.95);
    let x = b.stereo_in();
    let side = b.side_in();
    let voice = b.mono(x);
    let c = b.instance("carrier", &carrier(), &[side.l, side.r]);
    let k = b.place("vocoder", "vocoder", Config::default(), wires! {
        "voice": voice, "carrier l": c[0], "carrier r": c[1],
        "formant": semitones("throat", 0.0, -12.0, 12.0, "Down is a giant, up a child."),
        "attack": plain("attack", 2.0, 0.5, 100.0, "Milliseconds until a band opens: crisp to soft.").log().unit(Unit::Millis),
        "release": plain("release", 30.0, 5.0, 1000.0, "Milliseconds until it closes; long smears words into the chord.").log().unit(Unit::Millis),
        "tilt": plain("tilt", 1.5, -6.0, 6.0, "Dark to bright.").unit(Unit::Db),
        "flatten": percent("even out", 0.5, "Lets every band of the carrier speak equally loud."),
        "noise": percent("consonants", 0.6, "Noise for s, t and f."),
        "sibilance": percent("own hiss", 0.3, "The voice's own hiss, for clearer words."),
        "hold": switch("hold", false, "Keeps the current vowel ringing."),
    });
    let wet = Stereo { l: k.out("left"), r: k.out("right") };
    let g = b.knob(db("output", 0.0, -24.0, 18.0, "Level of the speaking carrier."));
    let wet = b.level("volume", wet, g);
    let wet = b.guard(wet);
    let t = b.knob(mix(1.0));
    let y = b.blend("mix with dry", x, wet, t);
    b.stereo_out(y);
    b.section("carrier", View::Selector, &["carrier", "note", "chord"], None);
    b.section("bands", View::Bands, &["throat", "tilt", "even out", "hold"], Some("vocoder"));
    b.section("speech", View::Knobs, &["attack", "release", "consonants", "own hiss"], None);
    b.section("out", View::Knobs, &["mix", "output"], None);
    finish(b)
}

pub fn vocoder_presets() -> Vec<Preset> {
    vec![
        Preset::new("Minor machine", &["classic"], &[]),
        Preset::new("Bright announcement", &["major", "clear"], &[("chord", 2.0), ("note", 53.0), ("consonants", 0.8), ("own hiss", 0.5), ("tilt", 2.5)]),
        Preset::new("One low voice", &["robot"], &[("chord", 0.0), ("note", 36.0), ("throat", -2.0), ("release", 18.0)]),
        Preset::new("Whisper", &["breath"], &[("carrier", 1.0), ("consonants", 0.2), ("tilt", 0.0), ("output", 5.0)]),
        Preset::new("Talk to the track", &["sidechain"], &[("carrier", 2.0), ("even out", 0.7)]),
        Preset::new("Smeared choir", &["pad", "soft"], &[("chord", 5.0), ("attack", 45.0), ("release", 600.0), ("consonants", 0.2), ("own hiss", 0.0)]),
        Preset::new("Giant and chord", &["dark"], &[("throat", -6.0), ("note", 41.0), ("chord", 6.0), ("tilt", 0.5)]),
    ]
}

// ---- robot ---------------------------------------------------------------

pub fn robot() -> Arc<Patch> {
    let mut b = device("Robot", "voice", "Speech on one steady note, or on breath alone.", 0.02);
    let x = b.stereo_in();
    let voice = b.mono(x);
    let note = b.knob(plain("note", 45.0, 24.0, 84.0, "Note of the buzz, as a key number: 45 is A.").steps());
    let k = b.place("robot", "robot", Config::default(), wires! {
        "in": voice, "note": note,
        "whisper": percent("whisper", 0.0, "Buzz to breath."),
        "formant": semitones("throat", 0.0, -12.0, 12.0, "Size of the robot: down is bigger."),
    });
    // Its pulses are peaky; round them off gently.
    let y = b.scale(k.first(), 1.3);
    let y = b.tanh(y);
    let y = b.label(y, "round the peaks");
    let y = b.place("centre", "dcblock", Config::default(), wires! { "in": y, "freq": 15.0 }).first();
    let width = b.knob(percent("width", 0.3, "Spreads the robot over the stereo field."));
    let y = b.effect("spread", "chorus", Stereo::both(y), wires! {
        "mix": width, "rate": 0.3, "depth": 0.2, "voices": 3.0, "delay": 14.0, "low cut": 200.0,
    });
    let dry = b.instep("voice in step", x, "robot");
    let t = b.knob(mix(1.0));
    let y = b.blend("mix with dry", dry, y, t);
    let g = b.knob(db("output", 0.0, -24.0, 12.0, "Level afterwards."));
    let y = b.level("volume", y, g);
    b.stereo_out(y);
    b.section("robot", View::Voice, &["note", "whisper", "throat"], Some("robot"));
    b.section("out", View::Knobs, &["width", "mix", "output"], None);
    finish(b)
}

pub fn robot_presets() -> Vec<Preset> {
    vec![
        Preset::new("Ship computer", &["clear"], &[("note", 48.0), ("width", 0.4)]),
        Preset::new("Heavy machinery", &["dark"], &[("note", 31.0), ("throat", -5.0), ("width", 0.2)]),
        Preset::new("Toy", &["high"], &[("note", 69.0), ("throat", 5.0)]),
        Preset::new("Ghost", &["whisper"], &[("whisper", 1.0), ("width", 0.8)]),
        Preset::new("Behind the voice", &["layer"], &[("note", 45.0), ("mix", 0.45), ("whisper", 0.3)]),
    ]
}
