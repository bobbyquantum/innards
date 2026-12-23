//! sampler: a multisample instrument. Recorded notes go through a filter, two
//! envelopes and an LFO, then a little chorus and a hall.

use std::sync::Arc;

use innards_dsp::{Config, Zone};
use innards_engine::{ParamSpec, Patch, Unit, View, VoiceMode};

use super::parts::{self, FACTORY, P, bipolar, hz, pct, secs};
use crate::Preset;

/// What an instrument starts out like. Everything here is a knob.
#[derive(Clone, Copy)]
pub struct Character {
    pub blurb: &'static str,
    pub hue: f32,
    pub voices: u8,
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    pub cutoff: f32,
    /// How far the filter envelope opens the filter, −1 … 1.
    pub bite: f32,
    pub vibrato: f32,
    pub chorus: f32,
    pub hall: f32,
    /// dB, to bring all instruments to the same loudness.
    pub trim: f32,
}

pub const PLAIN: Character = Character {
    blurb: "Samples spread over the keys, with a filter, envelopes and an LFO.",
    hue: 0.55,
    voices: 12,
    attack: 0.003,
    decay: 1.0,
    sustain: 1.0,
    release: 0.25,
    cutoff: 12_000.0,
    bite: 0.0,
    vibrato: 0.0,
    chorus: 0.0,
    hall: 0.12,
    trim: 0.0,
};

/// An instrument from any zones: loops, one-shots, whole multisamples.
pub fn sampler(name: &str, zones: Vec<Zone>) -> Arc<Patch> {
    with_character(name, zones, &PLAIN)
}

pub fn with_character(name: &str, zones: Vec<Zone>, c: &Character) -> Arc<Patch> {
    let mut b = P::new(name);
    b.meta("sampler", c.blurb, c.hue);
    b.voice_mode(VoiceMode::poly(c.voices));

    let lfo = b.instance("lfo", &lfo(c), &[]);
    let pitch = b.instance1("pitch", &pitch(), &[lfo[0]]);
    let (note, trig, vel) = (b.voice_note(), b.voice_trigger(), b.voice_velocity());
    let start = b.instance1("start", &start(), &[]);
    // The amp envelope ends the note, so the player itself just runs on.
    let (long, flat) = (b.konst(5.0), b.konst(0.0));
    let gate = b.voice_gate();
    let ins = [("trig", trig), ("gate", gate), ("note", note), ("velocity", vel), ("pitch", pitch), ("start", start), ("release", long), ("dynamics", flat)];
    let tape = b.kernel("samples", "sampler", Config { zones, ..Default::default() }, &ins);
    let tone = b.instance("filter", &filter(c), &[tape.out("left"), tape.out("right"), lfo[1]]);
    let env = b.instance1("amp envelope", &parts::envelope("amp envelope", "the sound", ["attack", "decay", "sustain", "release"], [c.attack, c.decay, c.sustain, c.release]), &[]);
    let amp = b.instance("amp", &amp(c.trim), &[tone[0], tone[1], env]);
    let all = parts::collect(&mut b, amp[0], amp[1]);
    // Dirt on a lopsided wave pushes it off centre.
    let all = [("centre left", all[0]), ("centre right", all[1])].map(|(key, x)| b.kernel(key, "dcblock", Config::default(), &[("in", x)]).first());
    let wide = b.instance("chorus", &chorus(c.chorus), &all);
    let wet = b.instance("hall", &hall(c.hall), &wide);
    parts::finish(&mut b, [wet[0], wet[1]]);

    b.section("Samples", View::Sample, &["tune", "fine", "start"], Some("samples"));
    b.section("Filter", View::Filter, &["cutoff", "resonance", "bite", "bite decay", "key follow", "touch"], Some("filter/filter left"));
    b.section("Envelope", View::Envelope, &["attack", "decay", "sustain", "release"], Some("amp envelope/shape"));
    b.section("LFO", View::Scope, &["lfo rate", "vibrato", "wah"], Some("lfo/wave"));
    b.section("Space", View::Knobs, &["dirt", "width", "chorus", "hall", "level"], None);
    b.build()
}

/// The mod wheel and pressure deepen the vibrato.
fn lfo(c: &Character) -> Arc<Patch> {
    let mut b = P::new("lfo");
    let rate = b.knob(hz("lfo rate", 5.2, 0.05, 20.0, "Speed of vibrato and wah."));
    let vibrato = b.knob(pct("vibrato", c.vibrato, "Swings the pitch once a note has settled. The mod wheel and pressure add more."));
    let wah = b.knob(pct("wah", 0.0, "Opens and closes the filter with the LFO."));
    let (trig, fade) = (b.voice_trigger(), b.konst(0.35));
    let wave = b.kernel("wave", "lfo", Config::default(), &[("hz", rate), ("trig", trig), ("fade", fade)]);
    let (wheel, press) = (b.mod_wheel(), b.voice_pressure());
    let hand = b.max(wheel, press);
    let hand = b.scale(hand, 0.6);
    let depth = b.add(vibrato, hand);
    let depth = b.mul(depth, depth);
    let pitch = b.mul(wave.first(), depth);
    let tone = b.mul(wave.first(), wah);
    let tone = b.scale(tone, 2.5);
    b.output("semitones", pitch);
    b.output("octaves", tone);
    b.build()
}

fn pitch() -> Arc<Patch> {
    let mut b = P::new("pitch");
    let swing = b.input("vibrato");
    let tune = b.knob(ParamSpec::new("tune", 0.0, -24.0, 24.0).steps().unit(Unit::Semitones).doc("Plays the recordings faster or slower than the keys ask for: new sizes of the same instrument."));
    let fine = b.knob(ParamSpec::new("fine", 0.0, -100.0, 100.0).unit(Unit::Cents).doc("Fine tuning."));
    let fine = b.scale(fine, 0.01);
    let out = b.sum(&[tune, fine, swing]);
    b.output("semitones", out);
    b.build()
}

fn start() -> Arc<Patch> {
    let mut b = P::new("start");
    let start = b.knob(pct("start", 0.0, "Skips into the recording: later starts lose the attack."));
    let start = b.scale(start, 0.9);
    b.output("place", start);
    b.build()
}

/// Cutoff in octaves: knob, envelope, keys, velocity and LFO simply add up.
fn filter(c: &Character) -> Arc<Patch> {
    let mut b = P::new("filter");
    let x = [b.input("left"), b.input("right")];
    let wah = b.input("wah");
    let cutoff = b.knob(hz("cutoff", c.cutoff, 60.0, 20_000.0, "How much of the treble gets through."));
    let resonance = b.knob(pct("resonance", 0.12, "Emphasises the edge, up to a whistle."));
    let bite = b.knob(bipolar("bite", c.bite, "Right: every note opens the filter and lets it fall back. Left: it opens slowly."));
    let time = b.knob(secs("bite decay", 0.35, 0.01, 8.0, "How long the bite takes."));
    let follow = b.knob(pct("key follow", 0.4, "Higher notes open the filter further."));
    let touch = b.knob(pct("touch", 0.5, "Soft notes are quieter and darker."));
    let dirt = b.knob(pct("dirt", 0.0, "Pushes each voice into the filter until it growls."));
    let (trig, note, vel) = (b.voice_trigger(), b.voice_note(), b.voice_velocity());
    let quick = b.konst(0.004);
    let env = b.kernel("bite shape", "ahd", Config::default(), &[("trig", trig), ("attack", quick), ("decay", time)]);
    let by_env = b.mul(env.first(), bite);
    let by_env = b.scale(by_env, 5.0);
    let from_c = b.offset(note, -60.0);
    let from_c = b.scale(from_c, 1.0 / 12.0);
    let by_key = b.mul(from_c, follow);
    let soft = b.offset(vel, -0.8);
    let by_touch = b.mul(soft, touch);
    let by_touch = b.scale(by_touch, 7.0);
    let octaves = b.sum(&[by_env, by_key, by_touch, wah]);
    let ratio = b.exp2(octaves);
    let hz = b.mul(cutoff, ratio);
    let (lo, hi) = (b.konst(30.0), b.konst(20_000.0));
    let hz = b.clamp(hz, lo, hi);
    let hz = b.label(hz, "cutoff now");
    let x = parts::low_pass(&mut b, x, hz, resonance, dirt);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

fn amp(trim: f32) -> Arc<Patch> {
    let mut b = P::new("amp");
    let (l, r, env) = (b.input("left"), b.input("right"), b.input("level"));
    // Full range at the top of `touch`, less below: 1 at velocity 0.8.
    let (vel, touch) = (b.voice_velocity(), b.knob(pct("touch", 0.5, "Soft notes are quieter and darker.")));
    let hard = b.scale(vel, 1.25);
    let hard = b.mul(hard, hard);
    let one = b.konst(1.0);
    let much = b.scale(touch, 0.6);
    let much = b.offset(much, 0.4);
    let loud = b.mix(one, hard, much);
    let g = b.mul(loud, env);
    let g = b.scale(g, 0.42 * 10f32.powf(trim / 20.0));
    // Middle and side: the width of the recording.
    let width = b.knob(ParamSpec::new("width", 1.0, 0.0, 2.0).unit(Unit::Percent).doc("From one point between the speakers to wider than recorded."));
    let (mid, side) = (b.add(l, r), b.sub(l, r));
    let (mid, side) = (b.scale(mid, 0.5), b.scale(side, 0.5));
    let side = b.mul(side, width);
    let (l, r) = (b.add(mid, side), b.sub(mid, side));
    let (l, r) = (b.mul(l, g), b.mul(r, g));
    b.output("left", l);
    b.output("right", r);
    b.build()
}

fn chorus(default: f32) -> Arc<Patch> {
    let mut b = P::new("chorus");
    let x = [b.input("left"), b.input("right")];
    let amount = b.knob(pct("chorus", default, "Slowly drifting copies: thicker and wider."));
    let mix = b.scale(amount, 0.55);
    let depth = b.scale(amount, 0.4);
    let depth = b.offset(depth, 0.15);
    let rate = b.konst(0.5);
    let x = parts::stereo(&mut b, "copies", "chorus", x, &[("rate", rate), ("depth", depth), ("mix", mix)]);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

fn hall(default: f32) -> Arc<Patch> {
    let mut b = P::new("hall");
    let x = [b.input("left"), b.input("right")];
    let amount = b.knob(pct("hall", default, "A little air at first, then a cathedral: more also rings longer."));
    let octaves = b.scale(amount, 2.4);
    let decay = b.exp2(octaves);
    let decay = b.scale(decay, 1.3);
    let mix = b.scale(amount, 0.75);
    let x = parts::stereo(&mut b, "hall", "hall", x, &[("decay", decay), ("mix", mix)]);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

// ---- factory instruments ---------------------------------------------------------------

/// Spread recorded notes over the keys: each one takes the keys nearest to
/// it. `notes` are (sample name in the pool, its key), lowest first.
pub fn spread(notes: &[(String, u8)], looped: bool) -> Vec<Zone> {
    let mut out = Vec::new();
    for (i, (sample, root)) in notes.iter().enumerate() {
        let lo = if i == 0 { 0 } else { (notes[i - 1].1 + root) / 2 + 1 };
        let hi = if i + 1 == notes.len() { 127 } else { (root + notes[i + 1].1) / 2 };
        out.push(Zone { sample: sample.clone(), lo, hi, root: *root as f32, looped, ..Default::default() });
    }
    out
}

fn tones(folder: &str, notes: &[(&str, u8)], looped: bool) -> Vec<Zone> {
    let named: Vec<_> = notes.iter().map(|(n, k)| (format!("{FACTORY}{folder}{n}"), *k)).collect();
    spread(&named, looped)
}

/// One sample per white key from `from` up, at its own pitch.
fn board(folder: &str, names: &[&str], from: u8) -> Vec<Zone> {
    let whites = (from..).filter(|k| [0, 2, 4, 5, 7, 9, 11].contains(&(k % 12)));
    whites
        .zip(names)
        .map(|(k, n)| {
            // Black keys play the neighbour below, a semitone up.
            let hi = if [4, 11].contains(&(k % 12)) { k } else { k + 1 };
            Zone { sample: format!("{FACTORY}{folder}{n}"), lo: k, hi, root: k as f32, ..Default::default() }
        })
        .collect()
}

pub fn keys() -> Arc<Patch> {
    let notes = [("e2", 40), ("b2", 47), ("f#3", 54), ("c#4", 61), ("g#4", 68), ("d#5", 75), ("a#5", 82)];
    with_character("sampler", tones("tones/mellow keys/", &notes, false), &Character { blurb: "Mellow electric keys, sampled: soft bells when played softly, bark when not.", hue: 0.1, release: 0.18, chorus: 0.25, bite: 0.1, cutoff: 7000.0, ..PLAIN })
}

pub fn choir() -> Arc<Patch> {
    let notes = [("c3", 48), ("g3", 55), ("d4", 62), ("a4", 69), ("e5", 76)];
    // Soft notes sing "oo", loud ones "ah".
    let mut zones = tones("tones/choir/oo ", &notes, true);
    zones.iter_mut().for_each(|z| z.vel_hi = 0.6);
    let mut ah = tones("tones/choir/ah ", &notes, true);
    ah.iter_mut().for_each(|z| z.vel_lo = 0.6001);
    zones.append(&mut ah);
    with_character("sampler.choir", zones, &Character { blurb: "A choir: “oo” when played softly, “ah” when played hard.", hue: 0.62, attack: 0.25, release: 0.9, hall: 0.35, cutoff: 14_000.0, ..PLAIN })
}

pub fn strings() -> Arc<Patch> {
    let notes = [("g1", 31), ("d2", 38), ("a2", 45), ("e3", 52), ("b3", 59), ("f#4", 66), ("c#5", 73), ("g#5", 80)];
    with_character("sampler.strings", tones("tones/strings/", &notes, true), &Character { blurb: "A string section, basses to violins.", hue: 0.04, attack: 0.18, release: 0.5, hall: 0.3, cutoff: 9000.0, trim: -0.5, ..PLAIN })
}

pub fn brass() -> Arc<Patch> {
    let held = [("c2", 36), ("g2", 43), ("d3", 50), ("a3", 57), ("e4", 64), ("b4", 71)];
    with_character("sampler.brass", tones("tones/brass/sustain ", &held, true), &Character { blurb: "Brass section: swells and stabs; hit harder and it blares.", hue: 0.12, attack: 0.045, release: 0.2, bite: 0.35, cutoff: 2600.0, hall: 0.2, ..PLAIN })
}

pub fn stabs() -> Arc<Patch> {
    let notes = [("c3", 48), ("g3", 55), ("d4", 62), ("a4", 69)];
    with_character("sampler.stabs", tones("tones/brass/stab ", &notes, false), &Character { blurb: "Short brass stabs for off-beats and exclamation marks.", hue: 0.13, release: 0.12, hall: 0.15, trim: 2.0, ..PLAIN })
}

pub fn upright() -> Arc<Patch> {
    let notes = [("e1", 28), ("a1", 33), ("d2", 38), ("g2", 43), ("c3", 48), ("f3", 53)];
    with_character("sampler.upright", tones("tones/upright/", &notes, false), &Character { blurb: "An upright bass, plucked: wood, finger and a long growl.", hue: 0.07, voices: 6, release: 0.09, hall: 0.03, cutoff: 6000.0, ..PLAIN })
}

pub fn flute() -> Arc<Patch> {
    let notes = [("e4", 64), ("a4", 69), ("d5", 74), ("g5", 79), ("c6", 84)];
    with_character("sampler.flute", tones("tones/flute/", &notes, true), &Character { blurb: "A flute from a worn tape: breathy, a little unsteady.", hue: 0.38, voices: 8, attack: 0.05, release: 0.18, vibrato: 0.15, hall: 0.25, cutoff: 9000.0, ..PLAIN })
}

pub fn guitar() -> Arc<Patch> {
    let notes = [("e2", 40), ("a2", 45), ("d3", 50), ("g3", 55), ("c4", 60), ("f4", 65), ("b4", 71)];
    with_character("sampler.guitar", tones("tones/muted guitar/", &notes, false), &Character { blurb: "Palm-muted guitar for ticking patterns.", hue: 0.3, release: 0.3, hall: 0.1, cutoff: 8000.0, trim: 4.0, ..PLAIN })
}

pub fn hits() -> Arc<Patch> {
    let names = ["orchestra", "brass chord", "strings short", "choir shout", "organ stab", "piano octave", "rave chord", "bell choir"];
    // An octave each: play them as chords and tunes.
    let zones = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let lo = if i == 0 { 0 } else { 24 + 12 * i as u8 };
            let hi = if i + 1 == names.len() { 127 } else { 35 + 12 * i as u8 };
            Zone { sample: format!("{FACTORY}hits/{n}"), lo, hi, root: (30 + 12 * i) as f32, ..Default::default() }
        })
        .collect();
    with_character("sampler.hits", zones, &Character { blurb: "Eight big hits, one per octave: orchestra, brass, strings, choir, organ, piano, rave, bells.", hue: 0.95, voices: 8, release: 0.35, hall: 0.2, trim: -1.5, ..PLAIN })
}

pub fn chops() -> Arc<Patch> {
    let names = ["ah", "oh", "hey", "yeah", "wo", "wow", "da", "hoo", "ooh together", "ah together", "run down", "breath"];
    with_character("sampler.chops", board("chops/", &names, 48), &Character { blurb: "Vocal chops on the white keys from 48; the black key above each plays it a semitone higher.", hue: 0.88, voices: 8, release: 0.12, hall: 0.18, chorus: 0.1, ..PLAIN })
}

/// Work for every instrument. Held notes were recorded with a slow attack, so
/// anything short starts well into the recording.
fn common(held: bool) -> Vec<Preset> {
    let p = Preset::new;
    let (short, late) = if held { (0.22, 0.35) } else { (0.0, 0.03) };
    vec![
        p("under water", &["dark", "soft"], &[("cutoff", 520.0), ("resonance", 0.3), ("key follow", 0.7), ("chorus", 0.6), ("hall", 0.4), ("level", 1.0)]),
        p("slow swell", &["pad", "ambient"], &[("attack", 1.2), ("release", 2.5), ("bite", -0.35), ("bite decay", 2.5), ("chorus", 0.4), ("hall", 0.6), ("level", 1.0)]),
        p("short and dry", &["pluck", "tight"], &[("start", short), ("attack", 0.002), ("decay", 0.4), ("sustain", 0.0), ("release", 0.12), ("bite", 0.4), ("bite decay", 0.12), ("cutoff", 2500.0), ("hall", 0.0), ("chorus", 0.0), ("level", if held { 2.0 } else { -0.5 })]),
        p("slow wah", &["moving", "funky"], &[("lfo rate", 0.9), ("wah", 0.8), ("cutoff", 1400.0), ("resonance", 0.55), ("vibrato", 0.0), ("level", -2.5)]),
        p("giant", &["low", "cinematic"], &[("tune", -12.0), ("cutoff", 5000.0), ("release", 1.2), ("hall", 0.55), ("width", 1.6), ("level", -4.0)]),
        p("miniature", &["high", "bright"], &[("tune", 12.0), ("cutoff", 14_000.0), ("release", 0.4), ("hall", 0.3), ("chorus", 0.2), ("level", -1.0)]),
        p("torn speaker", &["distorted", "lo-fi"], &[("dirt", 0.9), ("cutoff", 2200.0), ("resonance", 0.45), ("width", 0.2), ("touch", 0.8), ("hall", 0.05), ("level", -2.0)]),
        p("ghost", &["ambient", "eerie"], &[("start", late), ("attack", 0.15), ("release", 3.0), ("vibrato", 0.35), ("lfo rate", 3.4), ("chorus", 0.8), ("hall", 0.8), ("width", 1.8), ("level", if held { -3.0 } else { -1.5 })]),
    ]
}

macro_rules! presets {
    ($($name:ident($held:literal): $($p:expr),+;)*) => {
        $(pub fn $name() -> Vec<Preset> {
            let mut all = vec![$($p),+];
            all.extend(common($held));
            all
        })*
    };
}

fn p(name: &'static str, tags: &'static [&'static str], params: &[(&'static str, f32)]) -> Preset {
    Preset::new(name, tags, params)
}

presets! {
    keys_presets(false): p("late lounge", &["keys", "warm"], &[("cutoff", 2600.0), ("chorus", 0.55), ("hall", 0.25), ("vibrato", 0.1), ("level", -1.0)]),
        p("bark", &["keys", "funky"], &[("dirt", 0.45), ("bite", 0.45), ("bite decay", 0.2), ("cutoff", 2400.0), ("touch", 0.9), ("hall", 0.05), ("chorus", 0.0)]);
    choir_presets(true): p("cathedral", &["choir", "pad"], &[("hall", 0.9), ("attack", 0.5), ("release", 1.8), ("width", 1.4)]),
        p("breath machine", &["choir", "rhythmic"], &[("attack", 0.01), ("decay", 0.35), ("sustain", 0.15), ("release", 0.25), ("start", 0.22), ("bite", 0.3), ("cutoff", 3000.0), ("level", 4.0)]);
    strings_presets(true): p("chamber", &["strings", "intimate"], &[("hall", 0.15), ("attack", 0.08), ("vibrato", 0.12), ("width", 0.7), ("cutoff", 12_000.0)]),
        p("disco section", &["strings", "bright"], &[("attack", 0.03), ("release", 0.25), ("cutoff", 14_000.0), ("chorus", 0.5), ("hall", 0.3), ("tune", 0.0)]);
    brass_presets(true): p("fanfare", &["brass", "bright"], &[("attack", 0.02), ("cutoff", 6500.0), ("bite", 0.5), ("hall", 0.4), ("level", -1.0)]),
        p("velvet horns", &["brass", "soft"], &[("attack", 0.14), ("cutoff", 1100.0), ("bite", 0.12), ("chorus", 0.35), ("release", 0.5), ("level", 2.5)]);
    stab_presets(false): p("answer", &["brass", "funky"], &[("hall", 0.05), ("touch", 0.8), ("dirt", 0.2), ("width", 1.3), ("level", -1.0)]),
        p("wet corner", &["brass", "dub"], &[("cutoff", 2500.0), ("bite", 0.4), ("hall", 0.7), ("tune", -5.0), ("level", -2.5)]);
    upright_presets(false): p("smoky", &["bass", "jazz"], &[("cutoff", 1500.0), ("touch", 0.8), ("hall", 0.08), ("level", 1.5)]),
        p("slap and wood", &["bass", "bright"], &[("cutoff", 14_000.0), ("dirt", 0.3), ("bite", 0.3), ("release", 0.05)]);
    flute_presets(true): p("canyon", &["flute", "ambient"], &[("hall", 0.8), ("vibrato", 0.4), ("lfo rate", 4.6), ("release", 0.8), ("level", -3.5)]),
        p("choppy tape", &["flute", "lo-fi"], &[("dirt", 0.4), ("cutoff", 3000.0), ("fine", -2.0), ("chorus", 0.5), ("attack", 0.01), ("release", 0.06), ("hall", 0.05), ("level", 1.0)]);
    guitar_presets(false): p("ticking", &["guitar", "rhythmic"], &[("cutoff", 5000.0), ("release", 0.05), ("touch", 0.9), ("hall", 0.06), ("chorus", 0.3)]),
        p("burnt", &["guitar", "distorted"], &[("dirt", 1.0), ("cutoff", 4500.0), ("bite", 0.3), ("hall", 0.15), ("width", 1.5), ("level", -2.0)]);
    hits_presets(false): p("curtain", &["hit", "cinematic"], &[("hall", 0.7), ("release", 1.5), ("width", 1.5), ("level", -1.0)]),
        p("early sampler", &["hit", "lo-fi"], &[("dirt", 0.5), ("cutoff", 4500.0), ("release", 0.1), ("hall", 0.0), ("width", 0.3), ("tune", -3.0)]);
    chops_presets(false): p("shouted", &["vocal", "loud"], &[("dirt", 0.4), ("bite", 0.3), ("cutoff", 7000.0), ("hall", 0.08), ("touch", 0.8)]),
        p("morning haze", &["vocal", "dreamy"], &[("tune", -5.0), ("cutoff", 3500.0), ("chorus", 0.7), ("hall", 0.7), ("release", 0.8), ("level", -2.5)]);
}
