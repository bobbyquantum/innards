//! kit: a sample drum machine. Zones map samples to keys; everything else is
//! a small mixing desk with one strip per group of drums.
//!
//! The map follows the usual keyboard layout: 36 kick, 38 snare, 42 hats …

use std::sync::Arc;

use innards_dsp::{Config, Zone};
use innards_engine::{Patch, View, VoiceMode};

use crate::Preset;
use crate::samplers::parts::{self, FACTORY, P, bipolar, db, pct, rest, semis};

/// The strips of the desk, and which keys they answer to (see [`groups`]).
const GROUPS: [&str; 6] = ["kick", "snare", "hats", "toms", "cymbals", "percussion"];

// ---- the patch ---------------------------------------------------------------------------

/// A drum machine from any zones. Give one-shots `one_shot: true`, and zones
/// that silence each other (hi-hats) the same `choke` group.
pub fn kit(name: &str, zones: Vec<Zone>) -> Arc<Patch> {
    let mut b = P::new(name);
    b.meta("drums", "A drum kit from samples, with a small desk: level, tune and decay per group, then punch, dirt, glue and a room.", 0.05);
    b.voice_mode(VoiceMode::poly(16));

    let which = b.instance("which drum", &groups(), &[]);
    let strip = b.instance("strip", &strip(), &which);
    let (level, tune, decay) = (strip[0], strip[1], strip[2]);
    let (note, vel, trig) = (b.voice_note(), b.voice_velocity(), b.voice_trigger());
    let pads = Config { zones, ..Default::default() };
    let pads = b.kernel("pads", "sampler", pads, &[("trig", trig), ("note", note), ("velocity", vel), ("pitch", tune)]);
    let hit = b.instance("touch", &touch(), &[pads.out("left"), pads.out("right")]);
    let env = b.instance1("decay", &decay_env(), &[decay]);
    let amp = b.mul(env, level);
    let (l, r) = (b.mul(hit[0], amp), b.mul(hit[1], amp));
    let all = parts::collect(&mut b, l, r);
    let bus = b.instance("bus", &bus(), &all);
    let bus = b.instance("room", &room(), &bus);
    parts::finish(&mut b, [bus[0], bus[1]]);

    b.section("Pads", View::Pads, &["touch"], Some("pads"));
    for (g, title) in GROUPS.iter().zip(["Kick", "Snare", "Hats", "Toms", "Cymbals", "Percussion"]) {
        b.section(title, View::Knobs, &[g, &format!("{g} tune"), &format!("{g} decay")], None);
    }
    b.section("Bus", View::Reduction, &["punch", "drive", "crush", "glue"], Some("bus/glue"));
    b.section("Room", View::Space, &["room", "room size"], Some("room/room"));
    b.section("Output", View::Knobs, &["level"], None);
    b.build()
}

/// One wire per group, 1 while the key belongs to it.
fn groups() -> Arc<Patch> {
    let mut b = P::new("which drum");
    let note = b.voice_note();
    // Bends move the note a little; the drum stays the same.
    let near = b.offset(note, 0.5);
    let key = b.floor(near);
    let key = b.label(key, "key");
    let between = |b: &mut P, lo: f32, hi: f32| {
        let (lo, hi) = (b.konst(lo - 0.5), b.konst(hi + 0.5));
        let (over, under) = (b.gt(key, lo), b.gt(hi, key));
        b.mul(over, under)
    };
    let kick = between(&mut b, 0.0, 36.0);
    let snare = between(&mut b, 37.0, 40.0);
    // 42, 44, 46: the even keys among the toms.
    let half = b.scale(key, 0.5);
    let odd = b.wrap(half);
    let odd = b.scale(odd, 2.0);
    let even = rest(&mut b, odd);
    let low = between(&mut b, 41.0, 46.0);
    let hats = b.mul(low, even);
    let toms = between(&mut b, 41.0, 50.0);
    let crash = parts::is(&mut b, key, 49.0);
    let toms = b.sub(toms, hats);
    let toms = b.sub(toms, crash);
    // 49 to 59, without tambourine, cowbell and vibraslap on the even keys.
    let high = between(&mut b, 51.0, 59.0);
    let china = parts::is(&mut b, key, 52.0);
    let high = b.mul(high, odd);
    let cymbals = b.sum(&[crash, high, china]);
    let known = b.sum(&[kick, snare, hats, toms, cymbals]);
    let other = rest(&mut b, known);
    for (name, on) in GROUPS.iter().zip([kick, snare, hats, toms, cymbals, other]) {
        b.output(name, on);
    }
    b.build()
}

/// Each group's level, tune and decay; the wires choose which ones count.
fn strip() -> Arc<Patch> {
    let mut b = P::new("strip");
    let on = GROUPS.map(|g| b.input(g));
    let (mut level, mut tune, mut decay) = (Vec::new(), Vec::new(), Vec::new());
    for (g, on) in GROUPS.iter().zip(on) {
        let l = b.knob(db(g, 0.0, -36.0, 9.0, &format!("How loud: {g}.")));
        let t = b.knob(semis(&format!("{g} tune"), 0.0, 12.0, "Higher and shorter, or lower and longer, like a record at another speed."));
        let d = b.knob(pct(&format!("{g} decay"), 1.0, "All the way up the samples ring out; lower cuts them ever shorter."));
        level.push(b.mul(l, on));
        tune.push(b.mul(t, on));
        decay.push(b.mul(d, on));
    }
    let level = b.sum(&level);
    let level = parts::gain(&mut b, level);
    let (tune, decay) = (b.sum(&tune), b.sum(&decay));
    b.output("gain", level);
    b.output("semitones", tune);
    b.output("decay", decay);
    b.build()
}

/// Softer hits are darker, not only quieter.
fn touch() -> Arc<Patch> {
    let mut b = P::new("touch");
    let x = [b.input("left"), b.input("right")];
    let amount = b.knob(pct("touch", 0.5, "How much duller soft hits are than hard ones."));
    let vel = b.voice_velocity();
    let soft = rest(&mut b, vel);
    let down = b.mul(soft, amount);
    let octaves = b.scale(down, -5.5);
    let ratio = b.exp2(octaves);
    let cutoff = b.scale(ratio, 20_000.0);
    let (flat, clean) = (b.konst(0.15), b.konst(0.0));
    let x = parts::low_pass(&mut b, x, cutoff, flat, clean);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

/// 40 ms to 5 s; at the very top it gets out of the way.
fn decay_env() -> Arc<Patch> {
    let mut b = P::new("decay");
    let knob = b.input("decay");
    let trig = b.voice_trigger();
    let octaves = b.scale(knob, 7.0);
    let ratio = b.exp2(octaves);
    let time = b.scale(ratio, 0.04);
    let hold = b.scale(time, 0.12);
    let none = b.konst(0.0);
    let env = b.kernel("shape", "ahd", Config::default(), &[("trig", trig), ("attack", none), ("hold", hold), ("decay", time)]);
    let top = b.konst(0.995);
    let open = b.gt(knob, top);
    let level = b.max(env.first(), open);
    b.output("level", level);
    b.build()
}

fn bus() -> Arc<Patch> {
    let mut b = P::new("bus");
    let x = [b.input("left"), b.input("right")];
    let punch = b.knob(bipolar("punch", 0.0, "Right: sharper hits, tighter tails. Left: rounder and longer."));
    let sustain = b.scale(punch, -0.45);
    let attack = b.scale(punch, 0.6);
    let x = parts::stereo(&mut b, "punch", "transient", x, &[("attack", attack), ("sustain", sustain)]);
    let drive = b.knob(pct("drive", 0.1, "From a warm desk to a broken speaker."));
    let x = parts::drive(&mut b, x, drive, 30.0);
    let crush = b.knob(pct("crush", 0.0, "Fewer bits and samples: the grain of early samplers, then plain wreckage."));
    let x = parts::crush(&mut b, x, crush);
    let glue = b.knob(pct("glue", 0.25, "Presses the drums together until they breathe as one."));
    let x = parts::press(&mut b, "glue", x, glue);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

fn room() -> Arc<Patch> {
    let mut b = P::new("room");
    let x = [b.input("left"), b.input("right")];
    let amount = b.knob(pct("room", 0.08, "How much of the room the microphones hear."));
    let size = b.knob(pct("room size", 0.35, "From a tiled bathroom to a factory hall."));
    let octaves = b.scale(size, 3.2);
    let ratio = b.exp2(octaves);
    let metres = b.scale(ratio, 2.0);
    let decay = b.scale(ratio, 0.24);
    let mix = b.scale(amount, 0.7);
    let low = b.konst(140.0);
    let x = parts::stereo(&mut b, "room", "room", x, &[("size", metres), ("decay", decay), ("low cut", low), ("mix", mix)]);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

// ---- factory kits ------------------------------------------------------------------------

/// A one-shot on a single key.
pub fn pad(key: u8, sample: &str) -> Zone {
    Zone { sample: format!("{FACTORY}drums/{sample}"), lo: key, hi: key, root: key as f32, one_shot: true, ..Default::default() }
}

/// Where the velocity layers meet.
const LAYER: f32 = 0.55;

struct Pads(Vec<Zone>);

impl Pads {
    fn add(&mut self, key: u8, sample: &str, pan: f32, tune: f32) {
        self.0.push(Zone { pan, tune, ..pad(key, sample) });
    }
    /// A soft sample for soft hits, and the others in turn for the rest.
    fn layers(&mut self, key: u8, soft: &str, hard: &[&str], pan: f32, tune: f32) {
        self.0.push(Zone { pan, tune, vel_hi: LAYER, ..pad(key, soft) });
        for h in hard {
            let round_robin = if hard.len() > 1 { key } else { 0 };
            self.0.push(Zone { pan, tune, vel_lo: LAYER + 1e-4, round_robin, ..pad(key, h) });
        }
    }
    /// Keys that silence each other.
    fn choke(&mut self, group: u8, keys: &[u8]) {
        for z in self.0.iter_mut().filter(|z| keys.contains(&z.lo)) {
            z.choke = group;
        }
    }
}

/// Latin percussion from 58 up, the same in every kit.
fn percussion(p: &mut Pads) {
    p.add(58, "perc/vibraslap", -0.4, 0.0);
    p.layers(60, "perc/bongo high soft", &["perc/bongo high"], 0.3, 0.0);
    p.add(61, "perc/bongo low", 0.2, 0.0);
    p.add(62, "perc/conga mute", -0.25, 0.0);
    p.layers(63, "perc/conga high soft", &["perc/conga high"], -0.2, 0.0);
    p.layers(64, "perc/conga low soft", &["perc/conga low"], -0.35, 0.0);
    p.add(65, "perc/timbale high", 0.35, 0.0);
    p.add(66, "perc/timbale low", 0.25, 0.0);
    p.add(67, "perc/agogo high", -0.45, 0.0);
    p.add(68, "perc/agogo low", -0.45, 0.0);
    p.add(69, "perc/cabasa", 0.4, 0.0);
    p.add(71, "perc/whistle short", 0.1, 0.0);
    p.add(72, "perc/whistle long", 0.1, 0.0);
    p.add(73, "perc/guiro short", 0.45, 0.0);
    p.add(74, "perc/guiro long", 0.45, 0.0);
    p.add(75, "perc/clave", -0.3, 0.0);
    p.add(76, "perc/block high", 0.3, 0.0);
    p.add(77, "perc/block low", 0.3, 0.0);
    p.add(80, "perc/triangle mute", -0.5, 0.0);
    p.add(81, "perc/triangle", -0.5, 0.0);
    p.add(82, "perc/maracas", 0.35, 0.0);
    p.choke(2, &[71, 72]);
    p.choke(3, &[73, 74]);
    p.choke(4, &[80, 81]);
}

/// The full map from eight sources: one kit eight times, or a blend.
struct Sources {
    kick: &'static str,
    snare: &'static str,
    clap: &'static str,
    hats: &'static str,
    toms: &'static str,
    cymbals: &'static str,
    small: &'static str,
}

fn drum_kit(s: &Sources) -> Vec<Zone> {
    let mut p = Pads(Vec::new());
    let of = |kit: &str, what: &str| format!("{kit}/{what}");
    let (kick, snare, hats) = (|w| of(s.kick, w), |w| of(s.snare, w), |w| of(s.hats, w));
    let (toms, cymbals, small) = (|w| of(s.toms, w), |w| of(s.cymbals, w), |w| of(s.small, w));
    p.layers(35, &kick("kick soft"), &[&kick("kick")], 0.0, -2.0);
    p.layers(36, &kick("kick soft"), &[&kick("kick")], 0.0, 0.0);
    p.add(37, &snare("rim"), 0.08, 0.0);
    p.layers(38, &snare("snare soft"), &[&snare("snare"), &snare("snare 2")], 0.0, 0.0);
    p.add(39, &of(s.clap, "clap"), -0.05, 0.0);
    p.layers(40, &snare("snare soft"), &[&snare("snare 2")], 0.0, 1.5);
    p.layers(42, &hats("hat soft"), &[&hats("hat closed"), &hats("hat closed 2")], 0.2, 0.0);
    p.add(44, &hats("hat pedal"), 0.2, 0.0);
    p.add(46, &hats("hat open"), 0.2, 0.0);
    p.choke(1, &[42, 44, 46]);
    for (key, tom, pan, tune) in [
        (41, "tom low", 0.4, 0.0),
        (43, "tom low", 0.3, 2.0),
        (45, "tom mid", 0.1, 0.0),
        (47, "tom mid", -0.05, 2.0),
        (48, "tom high", -0.25, 0.0),
        (50, "tom high", -0.35, 2.5),
    ] {
        p.add(key, &toms(tom), pan, tune);
    }
    for (key, what, pan, tune) in [
        (49, "crash", -0.3, 0.0),
        (51, "ride", 0.35, 0.0),
        (52, "crash", 0.35, -4.0),
        (53, "ride bell", 0.35, 0.0),
        (55, "crash", -0.1, 6.0),
        (57, "crash", 0.3, 1.5),
        (59, "ride", 0.4, -1.5),
    ] {
        p.add(key, &cymbals(what), pan, tune);
    }
    p.add(54, &small("tambourine"), -0.25, 0.0);
    p.add(56, &small("cowbell"), 0.2, 0.0);
    p.add(70, &small("shaker"), -0.35, 0.0);
    percussion(&mut p);
    p.0
}

/// Hand drums on the keys of a drum kit, so that any beat can be played by a
/// street band.
fn hand_kit() -> Vec<Zone> {
    let mut p = Pads(Vec::new());
    p.add(35, "perc/surdo", 0.0, 0.0);
    p.layers(36, "perc/cajon low soft", &["perc/cajon low"], 0.0, 0.0);
    p.add(37, "perc/block low", 0.15, 0.0);
    p.layers(38, "perc/cajon tap", &["perc/cajon slap", "perc/cajon slap 2"], 0.0, 0.0);
    p.add(39, "perc/clap", -0.1, 0.0);
    p.add(40, "perc/conga slap", -0.15, 0.0);
    p.layers(42, "perc/shaker back", &["perc/shaker"], 0.3, 0.0);
    p.add(44, "perc/cabasa", 0.3, 0.0);
    p.add(46, "perc/shaker long", 0.3, 0.0);
    p.choke(1, &[42, 44, 46]);
    p.add(41, "perc/surdo", 0.1, 2.0);
    p.add(43, "perc/surdo mute", 0.1, 0.0);
    p.layers(45, "perc/conga low soft", &["perc/conga low"], -0.3, 0.0);
    p.layers(47, "perc/conga high soft", &["perc/conga high"], -0.2, 0.0);
    p.add(48, "perc/bongo low", 0.2, 0.0);
    p.layers(50, "perc/bongo high soft", &["perc/bongo high"], 0.3, 0.0);
    p.add(49, "perc/triangle", -0.4, 0.0);
    p.add(51, "perc/agogo high", -0.35, 0.0);
    p.add(52, "perc/vibraslap", 0.4, 0.0);
    p.add(53, "perc/agogo low", -0.35, 0.0);
    p.add(55, "perc/timbale high", 0.35, 0.0);
    p.add(57, "perc/timbale low", 0.3, 0.0);
    p.add(59, "perc/triangle mute", -0.4, 0.0);
    p.layers(54, "perc/tambourine soft", &["perc/tambourine"], -0.25, 0.0);
    p.add(56, "perc/cowbell", 0.2, 0.0);
    p.add(70, "perc/snap", -0.2, 0.0);
    percussion(&mut p);
    p.0
}

pub fn factory(id: &'static str) -> Arc<Patch> {
    let short = id.trim_start_matches("kit.");
    let zones = match short {
        // The house blend: one favourite from everywhere.
        "kit" => drum_kit(&Sources { kick: "break", snare: "dusty", clap: "nine", hats: "tight", toms: "room", cymbals: "room", small: "tight" }),
        "perc" => hand_kit(),
        k => drum_kit(&match KITS.iter().find(|n| **n == k) {
            Some(k) => Sources { kick: k, snare: k, clap: k, hats: k, toms: k, cymbals: k, small: k },
            None => panic!("no factory kit `{k}`"),
        }),
    };
    let mut patch = kit(id, zones);
    Arc::make_mut(&mut patch).meta.blurb = character(short).into();
    patch
}

/// What sets a factory kit apart, for the browser.
fn character(short: &str) -> &'static str {
    match short {
        "tight" => "Small, dry and close: funk, pop and anything busy.",
        "room" => "A big kit in a live room, with air around every hit.",
        "dusty" => "Worn, warm drums as if taken from an old record: hip hop and lo-fi.",
        "eight" => "The early eighties drum machine: a long booming kick, thin snare, ticking hats. Hip hop, trap, electro.",
        "nine" => "The drum machine of house and techno: a hard round kick, crisp hats, a snappy clap.",
        "break" => "Bright, ringing funk drums made for chopping up and speeding up: breakbeat and jungle.",
        "metal" => "Clicking kick, cracking snare, long cymbals: loud and precise.",
        "glitch" => "Zaps, data noise and crushed clicks instead of drums.",
        "perc" => "Cajon, congas, bongos, shakers and bells on the keys of a drum kit, so any beat can be played by hand.",
        _ => "The all-rounder: the best single drums of all the other kits. Start here.",
    }
}

const KITS: [&str; 8] = ["tight", "room", "dusty", "eight", "nine", "break", "metal", "glitch"];

pub fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("dry and close", &["dry", "tight"], &[("room", 0.0), ("glue", 0.1), ("drive", 0.05), ("toms decay", 0.6), ("cymbals decay", 0.75), ("cymbals", -3.0)]),
        p("pressed", &["punchy", "pop"], &[("glue", 0.65), ("punch", 0.45), ("drive", 0.2), ("room", 0.12), ("level", -1.0)]),
        p("warehouse", &["big", "techno"], &[("room", 0.4), ("room size", 0.85), ("drive", 0.35), ("glue", 0.5), ("kick decay", 0.8), ("hats decay", 0.7)]),
        p("old sampler", &["lo-fi", "hip hop"], &[("crush", 0.38), ("kick tune", -1.5), ("snare tune", -2.0), ("hats tune", -1.0), ("hats", -3.0), ("drive", 0.25), ("glue", 0.4)]),
        p("pocket radio", &["lo-fi", "small"], &[("crush", 0.72), ("drive", 0.5), ("kick", -5.0), ("kick tune", 4.0), ("snare tune", 2.0), ("glue", 0.55), ("room", 0.0)]),
        p("clipped", &["hard", "techno"], &[("drive", 0.85), ("glue", 0.35), ("punch", 0.3), ("hats", -4.0), ("cymbals", -5.0), ("room", 0.05), ("level", -1.0)]),
        p("ticks", &["minimal", "short"], &[("kick decay", 0.42), ("snare decay", 0.3), ("hats decay", 0.18), ("toms decay", 0.35), ("cymbals decay", 0.35), ("percussion decay", 0.3), ("punch", 0.5), ("room", 0.14), ("room size", 0.1), ("snare tune", 3.0)]),
        p("slow motion", &["dark", "deep"], &[("kick tune", -5.0), ("snare tune", -6.0), ("hats tune", -7.0), ("toms tune", -5.0), ("cymbals tune", -7.0), ("percussion tune", -5.0), ("room", 0.35), ("room size", 0.7), ("punch", -0.2)]),
        p("next door", &["ambient", "soft"], &[("room", 1.0), ("room size", 0.6), ("touch", 1.0), ("punch", -0.7), ("glue", 0.6), ("hats", -5.0), ("level", 1.0)]),
        p("toy box", &["bright", "playful"], &[("kick tune", 7.0), ("snare tune", 6.0), ("hats tune", 4.0), ("toms tune", 8.0), ("cymbals tune", 5.0), ("percussion tune", 6.0), ("kick decay", 0.6), ("snare decay", 0.6), ("room size", 0.15), ("room", 0.2)]),
    ]
}
