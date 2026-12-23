//! Guitar and bass amplifiers: valve circuits into a loudspeaker.
//!
//! A full-scale signal is one volt at the first grid, which is what a
//! hard-struck chord on a hot pickup gives. All of them are mono, like the
//! real thing; only the room microphones are stereo.

use std::sync::Arc;

use innards_engine::{ParamSpec, Patch, PatchBuilder, Sig, View};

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

fn gain_knob(default: f32) -> ParamSpec {
    dial("gain", default, "From warm to singing. The valves behind it do the rest, and your touch.")
}
fn master_knob(default: f32) -> ParamSpec {
    dial("master", default, "How hard the output valves work: more squash and thickness at nearly the same level.")
}

/// The last pair of valves, and the treble that the speaker doesn't damp.
fn power_amp(master: f32) -> Arc<Patch> {
    let mut b = PatchBuilder::new("power amp");
    let x = b.input("in");
    let drive = b.turn(master_knob(master), 0.4, 1.0);
    let x = b.scale(x, 2.5);
    let x = b.label(x, "into the splitter");
    let y = b.solder("output valves", &schematic("power-pair"), COARSE, wires! { "In": x, "Drive": drive }).first();
    let presence = b.knob(dial("presence", 5.0, "The very top: cutting edge or smooth."));
    let top = b.curve(presence, &[(0.0, -6.0), (5.0, 0.0), (10.0, 6.0)]);
    let y = b.band("presence shelf", 2, y, wires! { "freq": 2700.0, "gain": top, "q": 0.7 });
    b.output("out", y);
    finish(b)
}

/// Loudness against `gain` and `master`, measured with a guitar.
struct Loudness {
    gain: &'static [(f32, f32)],
    master: &'static [(f32, f32)],
}

/// Takes back what `gain` and `master` add in level, so that turning them
/// changes the tone and not the mix.
fn made_up(b: &mut PatchBuilder, gain: ParamSpec, master: ParamSpec, evens: &Loudness) -> Sig {
    let (gain, master) = (b.knob(gain), b.knob(master));
    let more = b.curve(gain, evens.gain);
    let more = b.label(more, "made up for gain");
    let less = b.curve(master, evens.master);
    let less = b.label(less, "made up for master");
    b.add(more, less)
}

fn output_knob() -> ParamSpec {
    db("output", 0.0, -24.0, 12.0, "Level into the mix; doesn't change the tone.")
}

fn volume(gain: ParamSpec, master: ParamSpec, evens: &Loudness) -> Arc<Patch> {
    let mut b = PatchBuilder::new("volume");
    let x = b.stereo_in();
    let made_up = made_up(&mut b, gain, master, evens);
    let out = b.knob(output_knob());
    let level = b.add(made_up, out);
    let y = b.level("level", x, level);
    b.stereo_out(y);
    finish(b)
}

/// The bass amplifier alone: `output` comes later, for both paths.
fn even_level(gain: ParamSpec, master: ParamSpec, evens: &Loudness) -> Arc<Patch> {
    let mut b = PatchBuilder::new("even level");
    let x = b.stereo_in();
    let made_up = made_up(&mut b, gain, master, evens);
    let y = b.level("level", x, made_up);
    b.stereo_out(y);
    finish(b)
}

fn amp_sections(b: &mut PatchBuilder, front: &[&str], tone: &[&str], circuit: &str) {
    b.section("front", View::Knobs, front, None);
    b.section("preamp", View::Circuit, tone, Some(circuit));
    b.section("power amp", View::Circuit, &["master", "presence"], Some("power amp/output valves"));
    b.section("cabinet", View::Eq, &["speaker", "mic", "room"], Some("cabinet/speaker/cone"));
    b.section("out", View::Knobs, &["output"], None);
}

// ---- clean ---------------------------------------------------------------

/// One valve and the passive network behind it.
fn one_stage() -> Arc<Patch> {
    let mut b = PatchBuilder::new("preamp");
    let x = b.input("in");
    let gain = b.turn(gain_knob(3.5), 0.3, 1.0);
    let bright = b.knob(dial("bright", 1.5, "A capacitor across the gain knob: chime and sparkle, most of all at low gain."));
    let chime = b.scale(bright, 1.1);
    let x = b.band("bright cap", 2, x, wires! { "freq": 2200.0, "gain": chime, "q": 0.5 });
    let x = b.scale(x, 0.5);
    let x = b.label(x, "at the first grid");
    let y = b.solder("valve", &schematic("triode-preamp"), COARSE, wires! { "In": x, "Drive": gain, "Level": 0.8 });
    let [bass, middle, treble] = tone_pots(&mut b, [5.5, 6.5, 3.5]);
    let y = b.solder("tone stack", &schematic("tone-stack"), COARSE, wires! { "In": y.first(), "Bass": bass, "Mid": middle, "Treble": treble });
    let y = b.scale(y.first(), 1.6);
    b.output("out", y);
    finish(b)
}

const CLEAN_LEVEL: Loudness = Loudness {
    gain: &[(0.0, 11.5), (3.5, 0.0), (5.0, -4.2), (7.5, -9.4), (10.0, -12.6)],
    master: &[(0.0, 5.7), (2.5, -1.0), (5.0, -7.0), (7.5, -12.5), (10.0, -18.0)],
};

pub fn clean() -> Arc<Patch> {
    let mut b = device("Clean Amp", "guitar", "Chime, headroom, springs and a slow tremolo: the clean amplifier that starts to sing when pushed.", 0.5);
    let x = b.stereo_in();
    let guitar = b.instance1("guitar input", &input_level(), &[x.l, x.r]);
    let y = b.instance1("preamp", &one_stage(), &[guitar]);
    let y = b.instance1("power amp", &power_amp(4.0), &[y]);
    let y = Stereo::of(&b.instance("cabinet", &guitar_cabinet(1), &[y]));
    let y = b.effect("springs", "spring", y, wires! {
        "decay": 2.4, "drive": 0.15, "low cut": 180.0, "width": 0.8,
        "mix": percent("reverb", 0.14, "A tank of springs, as built into old combos."),
    });
    let y = b.effect("tremolo", "tremolo", y, wires! {
        "rate": hz("speed", 4.6, 0.5, 12.0, "Speed of the tremolo."),
        "depth": percent("tremolo", 0.0, "The level swings up and down."),
    });
    let y = b.stage("volume", &volume(gain_knob(3.5), master_knob(4.0), &CLEAN_LEVEL), y, &[]);
    b.stereo_out(y);
    b.section("front", View::Knobs, &["input"], None);
    b.section("preamp", View::Circuit, &["gain", "bright"], Some("preamp/valve"));
    b.section("tone", View::Circuit, &["bass", "middle", "treble"], Some("preamp/tone stack"));
    b.section("power amp", View::Circuit, &["master", "presence"], Some("power amp/output valves"));
    b.section("cabinet", View::Eq, &["speaker", "mic", "room"], Some("cabinet/speaker/cone"));
    b.section("springs", View::Space, &["reverb", "tremolo", "speed"], None);
    b.section("out", View::Knobs, &["output"], None);
    finish(b)
}

pub fn clean_presets() -> Vec<Preset> {
    vec![
        Preset::new("two in the morning", &["clean", "warm", "jazz"], &[("gain", 2.5), ("bright", 0.0), ("bass", 6.0), ("middle", 7.0), ("treble", 2.0), ("presence", 3.0), ("mic", 3.0), ("reverb", 0.12), ("room", 0.15)]),
        Preset::new("glass picking", &["clean", "bright", "arpeggio"], &[("gain", 3.0), ("bright", 4.0), ("bass", 4.5), ("middle", 5.0), ("treble", 5.0), ("presence", 6.0), ("speaker", 3.0), ("mic", 6.0), ("reverb", 0.16)]),
        Preset::new("sunday strum", &["clean", "rhythm", "open"], &[("gain", 3.5), ("bright", 2.0), ("bass", 4.5), ("middle", 6.0), ("treble", 4.0), ("reverb", 0.1), ("room", 0.2)]),
        Preset::new("edge of breakup", &["clean", "touch", "blues"], &[("gain", 6.5), ("bright", 2.0), ("middle", 7.0), ("treble", 4.0), ("master", 6.0), ("speaker", 0.0), ("reverb", 0.1)]),
        Preset::new("wet street", &["clean", "surf", "springs"], &[("gain", 3.5), ("bright", 3.0), ("bass", 4.0), ("treble", 5.5), ("reverb", 0.42), ("tremolo", 0.35), ("speed", 5.2)]),
        Preset::new("slow pulse", &["clean", "tremolo", "ballad"], &[("gain", 3.0), ("bright", 1.0), ("middle", 6.0), ("treble", 3.5), ("tremolo", 0.6), ("speed", 3.1), ("reverb", 0.2)]),
        Preset::new("short and funky", &["clean", "funk", "tight"], &[("gain", 2.5), ("bright", 5.0), ("bass", 3.0), ("middle", 5.0), ("treble", 5.5), ("presence", 6.0), ("speaker", 3.0), ("mic", 6.5), ("reverb", 0.03), ("room", 0.05)]),
        Preset::new("loud and proud", &["clean", "pushed", "rock"], &[("input", 4.0), ("gain", 7.0), ("bright", 1.0), ("middle", 7.0), ("treble", 4.0), ("master", 7.5), ("speaker", 2.0), ("reverb", 0.06)]),
        Preset::new("small box", &["clean", "lofi", "narrow"], &[("gain", 5.0), ("bright", 0.0), ("bass", 3.0), ("middle", 9.0), ("treble", 3.0), ("master", 6.0), ("speaker", 0.0), ("mic", 3.5), ("reverb", 0.08)]),
        Preset::new("long corridor", &["clean", "ambient", "wide"], &[("gain", 2.5), ("bright", 3.0), ("bass", 5.0), ("middle", 5.0), ("treble", 4.0), ("reverb", 0.6), ("room", 0.4)]),
        Preset::new("keys through a combo", &["keys", "warm", "organ"], &[("input", -3.0), ("gain", 5.0), ("bright", 1.0), ("bass", 5.0), ("middle", 6.0), ("treble", 3.5), ("master", 5.5), ("reverb", 0.12), ("tremolo", 0.25), ("speed", 5.8)]),
    ]
}

// ---- crunch --------------------------------------------------------------

fn two_stage(gain: f32, tone: [f32; 3]) -> Arc<Patch> {
    let mut b = PatchBuilder::new("preamp");
    let x = b.input("in");
    let gain = b.turn(gain_knob(gain), 0.3, 1.0);
    let pots = tone_pots(&mut b, tone);
    let y = b.solder("valves", &schematic("valve-preamp"), COARSE, wires! {
        "In": x, "Gain": gain, "Bass": pots[0], "Middle": pots[1], "Treble": pots[2], "Master": 0.8,
    });
    b.output("out", y.first());
    finish(b)
}

fn tone_pots(b: &mut PatchBuilder, [bass, middle, treble]: [f32; 3]) -> [Sig; 3] {
    [
        b.turn(dial("bass", bass, "Weight. The three tone knobs share one network, so each one shifts the others a little."), 0.0, 1.0),
        b.turn(dial("middle", middle, "Scooped at 0, forward at 10. The middle is where a guitar lives in a mix."), 0.0, 1.0),
        b.turn(dial("treble", treble, "Bite and pick."), 0.0, 1.0),
    ]
}

const CRUNCH_LEVEL: Loudness = Loudness {
    gain: &[(0.0, 6.5), (2.5, 2.6), (5.0, 0.3), (7.5, -0.6), (10.0, 0.0)],
    master: &[(0.0, -9.3), (2.5, -15.6), (5.0, -20.4), (7.5, -22.9), (10.0, -23.1)],
};

pub fn crunch() -> Arc<Patch> {
    let mut b = device("Crunch Amp", "guitar", "Two gain stages and a hard-working power amp: breaks up when you dig in, rocks when you turn it up.", 0.07);
    let x = b.stereo_in();
    let guitar = b.instance1("guitar input", &input_level(), &[x.l, x.r]);
    let y = b.instance1("preamp", &two_stage(5.5, [5.0, 6.5, 4.5]), &[guitar]);
    let y = b.instance1("power amp", &power_amp(5.0), &[y]);
    let y = Stereo::of(&b.instance("cabinet", &guitar_cabinet(1), &[y]));
    let y = b.stage("volume", &volume(gain_knob(5.5), master_knob(5.0), &CRUNCH_LEVEL), y, &[]);
    b.stereo_out(y);
    amp_sections(&mut b, &["input"], &["gain", "bass", "middle", "treble"], "preamp/valves");
    finish(b)
}

pub fn crunch_presets() -> Vec<Preset> {
    vec![
        Preset::new("rolling chords", &["crunch", "rhythm", "rock"], &[("gain", 5.0), ("bass", 5.0), ("middle", 6.5), ("treble", 4.5)]),
        Preset::new("garage door", &["crunch", "raw", "indie"], &[("gain", 6.5), ("bass", 4.0), ("middle", 7.5), ("treble", 5.0), ("master", 6.5), ("speaker", 0.0), ("room", 0.25)]),
        Preset::new("stadium steps", &["crunch", "wide", "anthem"], &[("gain", 6.0), ("bass", 5.5), ("middle", 6.0), ("treble", 5.0), ("presence", 6.0), ("speaker", 2.0), ("room", 0.22)]),
        Preset::new("dig in", &["crunch", "touch", "blues"], &[("gain", 4.0), ("bass", 5.5), ("middle", 7.0), ("treble", 4.0), ("master", 6.0), ("speaker", 0.0), ("mic", 4.0)]),
        Preset::new("barroom", &["crunch", "blues", "warm"], &[("gain", 5.5), ("bass", 5.0), ("middle", 8.0), ("treble", 3.5), ("master", 7.0), ("presence", 4.0), ("speaker", 3.0), ("room", 0.2)]),
        Preset::new("worn leather", &["crunch", "seventies", "fat"], &[("gain", 7.5), ("bass", 5.0), ("middle", 7.0), ("treble", 4.5), ("master", 7.0), ("speaker", 2.0), ("mic", 4.5)]),
        Preset::new("wiry", &["crunch", "bright", "punk"], &[("gain", 6.0), ("bass", 3.0), ("middle", 6.0), ("treble", 6.0), ("presence", 6.5), ("speaker", 3.0), ("mic", 6.0), ("room", 0.08)]),
        Preset::new("violin tone", &["lead", "smooth", "sustain"], &[("input", 6.0), ("gain", 8.5), ("bass", 5.0), ("middle", 8.0), ("treble", 3.0), ("presence", 3.5), ("speaker", 2.0), ("mic", 3.5), ("room", 0.18)]),
        Preset::new("almost clean", &["clean", "edge", "rhythm"], &[("input", -6.0), ("gain", 3.5), ("bass", 5.0), ("middle", 6.0), ("treble", 5.0), ("master", 4.0), ("output", 5.0)]),
        Preset::new("wall of downstrokes", &["crunch", "punk", "thick"], &[("input", 3.0), ("gain", 8.0), ("bass", 4.5), ("middle", 6.5), ("treble", 5.0), ("master", 5.0), ("speaker", 2.0), ("room", 0.12)]),
        Preset::new("broken radio", &["lofi", "special", "narrow"], &[("gain", 8.0), ("bass", 0.0), ("middle", 10.0), ("treble", 6.0), ("presence", 2.0), ("speaker", 0.0), ("mic", 8.0), ("room", 0.0)]),
    ]
}

// ---- high gain -----------------------------------------------------------

const HIGH_GAIN_LEVEL: Loudness = Loudness {
    gain: &[(0.0, 7.5), (2.5, 2.3), (5.0, 0.3), (7.5, -0.2), (10.0, -0.2)],
    master: &[(0.0, -9.7), (2.5, -16.1), (5.0, -21.2), (7.5, -23.7), (10.0, -24.0)],
};

/// What goes in front of a big amplifier for tight riffs: the lows that
/// would flub are cut, the middle is pushed until diodes round it off.
fn tight_boost() -> Arc<Patch> {
    let mut b = PatchBuilder::new("tight boost");
    let x = b.input("in");
    let tight = b.knob(hz("tight", 110.0, 40.0, 400.0, "Cuts the bass before the distortion: palm mutes stay a punch and don't turn into a flap."));
    let y = b.band("low cut", 3, x, wires! { "freq": tight, "q": 0.6 });
    let boost = b.turn(dial("boost", 4.0, "A soft-clipping stage in front: more sustain, tighter attack."), 0.35, 1.0);
    let y = b.solder("diodes", &schematic("overdrive"), COARSE, wires! { "In": y, "Drive": boost, "Tone": 0.6, "Level": 0.8 });
    let y = b.scale(y.first(), 2.0);
    let y = b.label(y, "hot into the preamp");
    b.output("out", y);
    finish(b)
}

pub fn highgain() -> Arc<Patch> {
    let mut b = device("High-Gain Amp", "guitar", "Tight, saturated and gated: riffs, palm mutes and leads that never end.", 0.98);
    let x = b.stereo_in();
    let guitar = b.instance1("guitar input", &input_level(), &[x.l, x.r]);
    let y = b.instance1("tight boost", &tight_boost(), &[guitar]);
    let y = b.instance1("preamp", &two_stage(6.0, [5.0, 6.0, 4.0]), &[y]);
    let y = b.instance1("noise gate", &noise_gate(-52.0), &[y, guitar]);
    let y = b.instance1("power amp", &power_amp(3.0), &[y]);
    let y = Stereo::of(&b.instance("cabinet", &guitar_cabinet(CLIFF), &[y]));
    let y = b.stage("volume", &volume(gain_knob(6.0), master_knob(3.0), &HIGH_GAIN_LEVEL), y, &[]);
    b.stereo_out(y);
    amp_sections(&mut b, &["input", "gate", "tight", "boost"], &["gain", "bass", "middle", "treble"], "preamp/valves");
    finish(b)
}

pub fn highgain_presets() -> Vec<Preset> {
    vec![
        Preset::new("chug", &["metal", "rhythm", "tight"], &[("gain", 6.0), ("tight", 140.0), ("boost", 4.5), ("bass", 5.0), ("middle", 5.5), ("treble", 4.0), ("presence", 5.0), ("gate", -50.0)]),
        Preset::new("left and right", &["metal", "rhythm", "double-track"], &[("gain", 5.0), ("tight", 130.0), ("boost", 4.0), ("bass", 5.0), ("middle", 6.5), ("treble", 4.0), ("presence", 5.5), ("gate", -50.0), ("room", 0.08)]),
        Preset::new("scooped night", &["metal", "thrash", "scooped"], &[("gain", 6.5), ("tight", 150.0), ("boost", 5.0), ("bass", 6.5), ("middle", 2.0), ("treble", 5.0), ("presence", 6.0), ("gate", -48.0)]),
        Preset::new("drop tuning", &["metal", "low", "modern"], &[("gain", 5.5), ("tight", 180.0), ("boost", 5.0), ("bass", 5.0), ("middle", 6.0), ("treble", 4.5), ("presence", 5.5), ("gate", -48.0), ("mic", 5.5)]),
        Preset::new("endless lead", &["lead", "sustain", "solo"], &[("input", 3.0), ("gain", 8.0), ("tight", 110.0), ("boost", 6.5), ("bass", 4.5), ("middle", 8.0), ("treble", 3.5), ("presence", 4.0), ("room", 0.25), ("gate", -62.0)]),
        Preset::new("sharp stops", &["metal", "djent", "gated"], &[("gain", 6.0), ("tight", 220.0), ("boost", 6.0), ("bass", 5.0), ("middle", 6.5), ("treble", 4.5), ("presence", 6.0), ("gate", -38.0), ("room", 0.02)]),
        Preset::new("old school heavy", &["hardrock", "eighties", "rhythm"], &[("gain", 5.0), ("tight", 90.0), ("boost", 2.5), ("bass", 5.5), ("middle", 6.0), ("treble", 4.5), ("presence", 6.0), ("room", 0.2), ("gate", -56.0)]),
        Preset::new("buzzsaw", &["metal", "raw", "swedish"], &[("gain", 9.0), ("tight", 70.0), ("boost", 8.0), ("bass", 6.0), ("middle", 8.0), ("treble", 6.0), ("presence", 7.0), ("mic", 6.5), ("gate", -46.0)]),
        Preset::new("tar pit", &["doom", "slow", "thick"], &[("gain", 7.0), ("tight", 50.0), ("boost", 3.0), ("bass", 6.5), ("middle", 7.0), ("treble", 2.5), ("presence", 3.5), ("master", 5.5), ("mic", 4.0), ("gate", -66.0), ("room", 0.2)]),
        Preset::new("warm wool", &["lead", "smooth", "fusion"], &[("input", 2.0), ("gain", 7.0), ("tight", 120.0), ("boost", 5.0), ("bass", 5.0), ("middle", 8.5), ("treble", 2.0), ("presence", 2.5), ("mic", 3.0), ("gate", -64.0)]),
        Preset::new("punk machine", &["punk", "fast", "rhythm"], &[("gain", 4.5), ("tight", 100.0), ("boost", 3.0), ("bass", 4.5), ("middle", 6.5), ("treble", 5.0), ("presence", 5.5), ("speaker", 1.0), ("gate", -54.0)]),
    ]
}

// ---- bass ----------------------------------------------------------------

/// The string itself, evened out: what keeps the low end in place while the
/// amplifier growls.
fn clean_path() -> Arc<Patch> {
    let mut b = PatchBuilder::new("clean path");
    let x = b.input("bass");
    let hold = b.knob(percent("hold", 0.45, "Evens out the clean path: every note equally heavy."));
    let threshold = b.span(hold, -8.0, -32.0);
    let ratio = b.sweep(hold, 1.2, 6.0);
    let up = b.span(hold, 0.0, 9.0);
    let y = b.effect("compressor", "comp", Stereo::both(x), wires! {
        "threshold": threshold, "ratio": ratio, "makeup": up, "attack": 0.0015, "release": 0.12, "knee": 8.0,
    });
    // Strings and frets come from the amplifier; here only weight is wanted.
    let y = b.band("weight", 4, y.l, wires! {
        "freq": hz("clean top", 900.0, 120.0, 12_000.0, "How far up the clean path reaches: only the fundamental, or fingers and frets too."), "q": 0.6,
    });
    let y = b.instep("in step", Stereo::both(y), "circuit:1, circuit:1");
    b.output("out", y.l);
    finish(b)
}

const BASS_LEVEL: Loudness = Loudness {
    gain: &[(0.0, 10.2), (2.5, 3.0), (4.0, 0.0), (7.5, -3.5), (10.0, -3.7)],
    master: &[(0.0, -3.2), (2.5, -9.9), (5.0, -15.7), (7.5, -19.5), (10.0, -20.2)],
};

pub fn bass() -> Arc<Patch> {
    let mut b = device("Bass Amp", "bass", "Growl on top, foundation underneath: a valve amplifier with a clean path beside it.", 0.03);
    let x = b.stereo_in();
    let bass = b.instance1("bass input", &input_level(), &[x.l, x.r]);
    let split = b.knob(hz("split", 110.0, 30.0, 500.0, "Only what lies above goes through the amplifier. Higher settings keep the lows clean and tight."));
    let y = b.band("lows stay out", 3, bass, wires! { "freq": split, "q": 0.6 });
    let y = b.instance1("preamp", &two_stage(4.0, [6.0, 6.0, 3.5]), &[y]);
    let y = b.instance1("power amp", &power_amp(4.0), &[y]);
    let y = Stereo::of(&b.instance("cabinet", &bass_cabinet(), &[y]));
    let y = b.stage("even level", &even_level(gain_knob(4.0), master_knob(4.0), &BASS_LEVEL), y, &[]);
    let clean = b.instance1("clean path", &clean_path(), &[bass]);
    let blend = b.knob(percent("blend", 0.5, "Clean path against amplifier."));
    let y = b.blend("blend both", Stereo::both(clean), y, blend);
    let out = b.knob(output_knob());
    let out = b.offset(out, 2.5);
    let y = b.level("volume", y, out);
    let y = b.guard(y);
    b.stereo_out(y);
    b.section("front", View::Knobs, &["input", "split"], None);
    b.section("preamp", View::Circuit, &["gain", "bass", "middle", "treble"], Some("preamp/valves"));
    b.section("power amp", View::Circuit, &["master", "presence"], Some("power amp/output valves"));
    b.section("cabinet", View::Eq, &["speaker", "mic", "room"], Some("cabinet/speaker/cone"));
    b.section("clean path", View::Reduction, &["blend", "hold", "clean top"], Some("clean path/compressor"));
    b.section("out", View::Knobs, &["output"], None);
    finish(b)
}

pub fn bass_presets() -> Vec<Preset> {
    vec![
        Preset::new("round and sure", &["bass", "clean", "allround"], &[("gain", 3.0), ("blend", 0.4), ("hold", 0.5)]),
        Preset::new("finger growl", &["bass", "rock", "growl"], &[("gain", 5.5), ("middle", 7.0), ("blend", 0.55), ("split", 100.0)]),
        Preset::new("pick attack", &["bass", "rock", "bright"], &[("gain", 5.0), ("bass", 5.0), ("middle", 6.0), ("treble", 5.0), ("presence", 6.0), ("blend", 0.55), ("split", 140.0), ("mic", 6.0)]),
        Preset::new("under the wall", &["bass", "metal", "tight"], &[("input", 3.0), ("gain", 8.0), ("middle", 6.5), ("treble", 5.0), ("presence", 6.0), ("split", 220.0), ("blend", 0.5), ("hold", 0.75), ("speaker", 0.0), ("output", -2.0)]),
        Preset::new("fuzzed cable", &["bass", "dirty", "stoner"], &[("input", 6.0), ("gain", 9.5), ("bass", 6.0), ("middle", 7.0), ("treble", 4.0), ("master", 6.0), ("blend", 0.7), ("split", 80.0), ("hold", 0.6)]),
        Preset::new("old flatwounds", &["bass", "vintage", "soul"], &[("gain", 3.0), ("bass", 6.0), ("middle", 6.0), ("treble", 1.5), ("presence", 2.0), ("speaker", 1.0), ("mic", 3.0), ("blend", 0.7), ("split", 40.0), ("clean top", 500.0)]),
        Preset::new("slap and pop", &["bass", "funk", "bright"], &[("gain", 2.0), ("middle", 4.0), ("treble", 5.0), ("presence", 6.0), ("speaker", 2.0), ("blend", 0.4), ("clean top", 8000.0), ("hold", 0.6), ("output", -2.0)]),
        Preset::new("arena", &["bass", "rock", "big"], &[("gain", 6.0), ("bass", 6.0), ("middle", 6.0), ("treble", 4.5), ("master", 6.0), ("room", 0.25), ("blend", 0.6), ("split", 120.0)]),
        Preset::new("dub pillow", &["bass", "dub", "deep"], &[("gain", 2.0), ("bass", 8.0), ("middle", 4.0), ("treble", 0.0), ("presence", 0.0), ("speaker", 1.0), ("mic", 1.0), ("blend", 0.35), ("split", 40.0), ("clean top", 250.0), ("hold", 0.6)]),
        Preset::new("synth through valves", &["bass", "synth", "warm"], &[("input", -4.0), ("gain", 5.0), ("bass", 5.0), ("middle", 6.0), ("treble", 4.0), ("speaker", 1.0), ("blend", 0.5), ("split", 90.0), ("clean top", 2500.0), ("hold", 0.2)]),
        Preset::new("only the amp", &["bass", "raw", "simple"], &[("gain", 4.5), ("split", 30.0), ("blend", 1.0), ("speaker", 0.0)]),
    ]
}
