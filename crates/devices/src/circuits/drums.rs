//! A drum machine soldered together: op-amps on the brink of oscillation,
//! gated noise and square waves, played with ordinary drum notes.

use std::sync::Arc;

use innards_circuit::{Circuit, PartKind};
use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, PatchBuilder, Sig, View, VoiceMode};

use super::parts::*;
use crate::Preset;

/// The keys that strike each drum.
const KICK: &[u8] = &[35, 36];
const SNARE: &[u8] = &[38, 40];
const CLAP: &[u8] = &[39];
const LOW_TOM: &[u8] = &[41, 43];
const MID_TOM: &[u8] = &[45, 47];
const HIGH_TOM: &[u8] = &[48, 50];
const CLOSED: &[u8] = &[42, 44];
const OPEN: &[u8] = &[46];
const COWBELL: &[u8] = &[56];
const PADS: [(&str, &[u8]); 9] = [
    ("kick", KICK),
    ("snare", SNARE),
    ("clap", CLAP),
    ("low tom", LOW_TOM),
    ("mid tom", MID_TOM),
    ("high tom", HIGH_TOM),
    ("closed hat", CLOSED),
    ("open hat", OPEN),
    ("cowbell", COWBELL),
];

/// One output per drum: a pulse as tall as the note was hard.
fn pads() -> Arc<Patch> {
    let mut b = PatchBuilder::new("pads");
    let (note, vel, trig) = (b.voice_note(), b.voice_velocity(), b.voice_trigger());
    // Bends move the note a little; it stays the same drum.
    let near = b.offset(note, 0.5);
    let key = b.floor(near);
    let touch = b.knob(percent("touch", 0.7, "How much softer notes are quieter. At 0 every hit is a machine's."));
    let one = b.konst(1.0);
    let height = b.mix(one, vel, touch);
    let hit = b.mul(trig, height);
    for (name, keys) in PADS {
        let hits: Vec<Sig> = keys
            .iter()
            .map(|k| {
                let one = b.near(key, *k as usize);
                b.label(one, &format!("is it {k}?"))
            })
            .collect();
        let mine = b.sum(&hits);
        let pulse = b.mul(hit, mine);
        b.output(name, pulse);
    }
    finish(b)
}

/// A full trigger from one as tall as the note was hard: chips only look
/// up when it passes one half.
fn struck(b: &mut PatchBuilder, trig: Sig) -> Sig {
    let zero = b.konst(0.0);
    b.gt(trig, zero)
}

/// How hard the latest hit was, until the next one.
fn how_hard(b: &mut PatchBuilder, trig: Sig) -> Sig {
    let now = struck(b, trig);
    b.place("how hard", "s&h", Config::default(), wires! { "in": trig, "trig": now }).first()
}

/// The trigger is one sample long; a circuit wants to see a real pulse.
/// Below some height its transistors don't notice at all, so a soft note is
/// a lower pulse but never a missing one; [`softness`] does the rest.
fn pulse(b: &mut PatchBuilder, trig: Sig) -> Sig {
    let height = b.scale(trig, 0.65);
    let height = b.offset(height, 0.35);
    let trig = struck(b, trig);
    b.place("trigger pulse", "ahd", Config::default(), wires! {
        "trig": trig, "level": height, "attack": 0.0, "hold": 0.001, "decay": 0.001, "curve": 0.0,
    })
    .first()
}

/// Circuits even out how hard they are struck. This is the player's hand
/// behind them: the height of the latest hit, as a gain.
fn softness(b: &mut PatchBuilder, trig: Sig, y: Sig) -> Sig {
    let height = how_hard(b, trig);
    let height = b.soften("no click", height, 0.001);
    b.mul(y, height)
}

/// 1 for some seconds after a hit, then 0. Shut transistors still leak a
/// little; so that nothing whines or hisses through the pauses, what they
/// switch is silent between the notes. The circuit can rest, too.
fn awake(b: &mut PatchBuilder, trig: Sig, seconds: Sig) -> Sig {
    let trig = struck(b, trig);
    let fall = b.place("awake", "ahd", Config::default(), wires! { "trig": trig, "level": 1.0, "attack": 0.0, "decay": seconds, "curve": 0.0 }).first();
    let steep = b.scale(fall, 20.0);
    let one = b.konst(1.0);
    b.min(steep, one)
}

fn vol(drum: &str, default: f32) -> ParamSpec {
    db(&format!("{drum} level"), default, -40.0, 6.0, "Level in the kit.")
}

fn tune(drum: &str, default: f32) -> ParamSpec {
    dial(&format!("{drum} tune"), default, "Low to high.")
}

fn length(drum: &str, default: f32) -> ParamSpec {
    dial(&format!("{drum} decay"), default, "Short knock to long ring.")
}

fn kick() -> Arc<Patch> {
    let mut b = PatchBuilder::new("kick");
    let t = b.input("trigger");
    let p = pulse(&mut b, t);
    let pitch = b.turn(tune("kick", 4.0), 0.0, 1.0);
    let decay = b.turn(length("kick", 5.0), 0.15, 0.95);
    let punch = b.turn(dial("kick punch", 6.0, "How far above its note the kick starts."), 0.0, 1.0);
    let tone = b.turn(dial("kick click", 5.0, "The knock of the beater, dull to sharp."), 0.0, 1.0);
    let y = b.solder("circuit", &schematic("kick"), COARSE, wires! {
        "Trigger": p, "Pitch": pitch, "Decay": decay, "Punch": punch, "Tone": tone, "Level": 0.8,
    });
    let y = softness(&mut b, t, y.first());
    let y = b.gain_knob(y, vol("kick", 0.0));
    b.output("out", y);
    finish(b)
}

fn snare() -> Arc<Patch> {
    let mut b = PatchBuilder::new("snare");
    let t = b.input("trigger");
    let p = pulse(&mut b, t);
    let hiss = b.place("noise", "noise", Config::default(), vec![]).out("white");
    let enough = b.konst(2.0);
    let on = awake(&mut b, t, enough);
    let hiss = b.mul(hiss, on);
    let pitch = b.turn(tune("snare", 5.0), 0.0, 1.0);
    let snap = b.turn(length("snare", 4.0), 0.0, 1.0);
    let wires_ = b.turn(dial("snare wires", 7.0, "The rattle under the drum against its shell."), 0.0, 1.0);
    let y = b.solder("circuit", &schematic("snare"), COARSE, wires! {
        "Trigger": p, "Noise": hiss, "Tune": pitch, "Snap": snap, "Wires": wires_, "Level": 0.8,
    });
    let y = softness(&mut b, t, y.first());
    let y = b.gain_knob(y, vol("snare", 0.0));
    b.output("out", y);
    finish(b)
}

/// The stock tom with another feedback resistor. The less of it, the longer
/// the drum rings, until it never stops; the lower the drum, the sooner.
fn tom_circuit(feedback: f64) -> Arc<Circuit> {
    let mut c = Circuit::clone(&schematic("tom"));
    for p in c.parts.iter_mut().filter(|p| p.label == "R6") {
        p.kind = PartKind::Resistor(feedback);
    }
    Arc::new(c)
}

/// One tom. `offset` moves its pitch pot against the common knob.
fn tom(name: &str, offset: f32, feedback: f64) -> Arc<Patch> {
    let mut b = PatchBuilder::new(name);
    let t = b.input("trigger");
    let p = pulse(&mut b, t);
    let (lo, hi) = (b.konst(0.0), b.konst(1.0));
    let pitch = b.knob(tune("tom", 4.0));
    let at = b.scale(pitch, 0.06);
    let at = b.offset(at, 0.2 + offset);
    let at = b.clamp(at, lo, hi);
    let at = b.label(at, "pitch pot");
    let decay = b.turn(length("tom", 6.0), 0.1, 0.95);
    let bend = b.turn(dial("tom bend", 6.0, "How far the pitch sinks after a hard hit."), 0.0, 1.0);
    let y = b.solder("circuit", &tom_circuit(feedback), COARSE, wires! { "Trigger": p, "Pitch": at, "Decay": decay, "Bend": bend, "Level": 0.8 });
    let y = softness(&mut b, t, y.first());
    b.output("out", y);
    finish(b)
}

/// Three toms from one drawing, from the drummer's left to the right.
fn toms() -> Arc<Patch> {
    let mut b = PatchBuilder::new("toms");
    let (mut l, mut r) = (Vec::new(), Vec::new());
    for (name, offset, feedback, left) in [("low", -0.32, 650e3, 0.6), ("mid", 0.08, 600e3, 0.8), ("high", 0.3, 575e3, 1.0)] {
        let trig = b.input(name);
        let y = b.instance1(name, &tom(name, offset, feedback), &[trig]);
        l.push(b.scale(y, left));
        r.push(b.scale(y, 1.6 - left));
    }
    let out = Stereo { l: b.sum(&l), r: b.sum(&r) };
    let out = b.gain_both(out, vol("tom", 0.0));
    b.stereo_out(out);
    finish(b)
}

/// Six square waves that share no common note: struck metal, as cheaply as
/// it was once done.
fn metal() -> Arc<Patch> {
    let mut b = PatchBuilder::new("metal");
    let tune_ = b.knob(tune("hat", 5.0));
    let octaves = b.scale(tune_, 0.12);
    let octaves = b.offset(octaves, -0.6);
    let ratio = b.exp2(octaves);
    let mut all = Vec::new();
    for (k, f) in [317.0, 465.0, 563.0, 823.0, 1114.0, 1385.0].into_iter().enumerate() {
        let hertz = b.scale(ratio, f);
        all.push(b.place(&format!("square {}", k + 1), "osc", Config::default(), wires! { "hz": hertz, "shape": 3.0, "drift": 0.0 }).first());
    }
    let ring = b.sum(&all);
    let ring = b.scale(ring, 0.25);
    let hiss = b.place("noise", "noise", Config::default(), vec![]).out("white");
    let grit = b.knob(dial("hat hiss", 4.0, "Metal rods to spray can."));
    let grit = b.scale(grit, 0.1);
    let y = b.mix(ring, hiss, grit);
    b.output("out", y);
    finish(b)
}

/// One pair of hats: the closed one cuts the open one off.
fn hats() -> Arc<Patch> {
    let mut b = PatchBuilder::new("hats");
    let (closed, open) = (b.input("closed"), b.input("open"));
    let x = b.instance1("metal", &metal(), &[]);
    let level = b.add(closed, open);
    let level = how_hard(&mut b, level);
    let (closed, open) = (struck(&mut b, closed), struck(&mut b, open));
    let trig = b.max(closed, open);
    let short = b.knob(seconds("closed decay", 0.07, 0.015, 0.3, "Tick to chick."));
    let long = b.knob(seconds("open decay", 0.55, 0.1, 2.5, "How long the open hat rings, unless the closed one shuts it."));
    // The latest stroke decides how long it rings.
    let was_open = b.place("which one", "s&h", Config::default(), wires! { "in": open, "trig": trig }).first();
    let zero = b.konst(0.0);
    let is_open = b.gt(was_open, zero);
    let time = b.select(is_open, long, short);
    let env = b.place("envelope", "ahd", Config::default(), wires! { "trig": trig, "level": level, "attack": 0.0004, "decay": time, "curve": 0.8 }).first();
    let y = b.mul(x, env);
    let y = b.band("thin", 3, y, wires! { "freq": 6500.0, "q": 0.9 });
    let y = b.band("thinner", 3, y, wires! { "freq": 5000.0, "q": 0.7 });
    let y = b.gain_knob(y, vol("hat", 0.0));
    b.output("out", y);
    finish(b)
}

/// Noise through a band-pass, opened four times in quick succession: a few
/// people who don't quite clap together, and the room they stand in.
fn clap() -> Arc<Patch> {
    let mut b = PatchBuilder::new("clap");
    let trig = b.input("trigger");
    let hiss = b.place("noise", "noise", Config::default(), vec![]).out("white");
    let spread = b.knob(dial("clap spread", 5.0, "How far apart the hands come together."));
    let ms = b.scale(spread, 0.0022);
    let height = how_hard(&mut b, trig);
    let trig = struck(&mut b, trig);
    let mut hands = Vec::new();
    for (k, share) in [0.0f32, 0.45, 1.0].into_iter().enumerate() {
        let late = b.scale(ms, share);
        let t = b.place(&format!("hand {} is late", k + 1), "delay", Config::default(), wires! { "in": trig, "time": late }).first();
        // Between two samples a one-sample pulse loses height.
        let hot = b.scale(t, 4.0);
        hands.push(b.place(&format!("hand {}", k + 1), "ahd", Config::default(), wires! {
            "trig": hot, "level": height, "attack": 0.0002, "decay": 0.014, "curve": 0.9,
        }).first());
    }
    let tail = b.knob(seconds("clap decay", 0.22, 0.05, 1.0, "The room behind the hands."));
    let last = b.scale(ms, 1.35);
    let t = b.place("room is late", "delay", Config::default(), wires! { "in": trig, "time": last }).first();
    let hot = b.scale(t, 4.0);
    let room = b.place("room", "ahd", Config::default(), wires! { "trig": hot, "level": height, "attack": 0.0005, "decay": tail, "curve": 1.0 }).first();
    hands.push(b.scale(room, 0.75));
    let env = b.sum(&hands);
    let y = b.mul(hiss, env);
    let y = b.place("palms", "svf", Config::default(), wires! { "in": y, "cutoff": 1250.0, "resonance": 0.45 }).out("band");
    let y = b.band("no boom", 3, y, wires! { "freq": 550.0 });
    let y = b.scale(y, 1.5);
    let y = b.gain_knob(y, vol("clap", 0.0));
    b.output("out", y);
    finish(b)
}

/// The metal of the bell comes from two square waves; the circuit switches
/// them through two transistors for as long as its capacitor holds.
fn cowbell() -> Arc<Patch> {
    let mut b = PatchBuilder::new("cowbell");
    let t = b.input("trigger");
    let p = pulse(&mut b, t);
    let at = b.knob(tune("cowbell", 5.0));
    let octaves = b.scale(at, 0.1);
    let octaves = b.offset(octaves, -0.5);
    let ratio = b.exp2(octaves);
    let decay = b.knob(length("cowbell", 4.0));
    let ring = b.sweep_dial(decay, 0.7, 6.0);
    let running = awake(&mut b, t, ring);
    let mut square = |key: &str, f: f32| {
        let hertz = b.scale(ratio, f);
        let wave = b.place(key, "osc", Config::default(), wires! { "hz": hertz, "drift": 0.0 }).out("pulse");
        b.mul(wave, running)
    };
    let (low, high) = (square("low square", 545.0), square("high square", 815.0));
    let decay = b.turn(length("cowbell", 4.0), 0.0, 0.9);
    let y = b.solder("circuit", &schematic("cowbell-gate"), COARSE, wires! { "Trigger": p, "Low": low, "High": high, "Decay": decay, "Level": 0.8 });
    let y = softness(&mut b, t, y.first());
    let y = b.gain_knob(y, vol("cowbell", 0.0));
    b.output("out", y);
    finish(b)
}

pub fn breadboard() -> Arc<Patch> {
    let mut b = device("Breadboard", "drums", "Kick, snare, toms and cowbell as real circuits, with hats and a clap of noise and squares: a drum machine you can solder on.", 0.04);
    b.voice_mode(VoiceMode::poly(8));
    let hits: Vec<Sig> = b.instance("pads", &pads(), &[]);
    let hits: Vec<Sig> = hits
        .into_iter()
        .zip(PADS)
        .map(|(h, (name, _))| {
            let one = b.voice_sum(h);
            b.label(one, &format!("{name} trigger"))
        })
        .collect();
    let [kick_, snare_, clap_, low, mid, high, closed, open, bell] = hits[..] else { unreachable!("one pulse per pad") };
    let toms_ = Stereo::of(&b.instance("toms", &toms(), &[low, mid, high]));
    let k = b.instance1("kick", &kick(), &[kick_]);
    let s = b.instance1("snare", &snare(), &[snare_]);
    let c = b.instance1("clap", &clap(), &[clap_]);
    let h = b.instance1("hats", &hats(), &[closed, open]);
    let w = b.instance1("cowbell", &cowbell(), &[bell]);
    let y = b.stage("mixer", &mixer(), toms_, &[k, s, c, h, w]);
    b.stereo_out(y);
    b.section("kick", View::Circuit, &["kick tune", "kick decay", "kick punch", "kick click", "kick level"], Some("kick/circuit"));
    b.section("snare", View::Circuit, &["snare tune", "snare wires", "snare decay", "snare level"], Some("snare/circuit"));
    b.section("toms", View::Circuit, &["tom tune", "tom decay", "tom bend", "tom level"], Some("toms/mid/circuit"));
    b.section("cowbell", View::Circuit, &["cowbell tune", "cowbell decay", "cowbell level"], Some("cowbell/circuit"));
    b.section("hats", View::Scope, &["hat tune", "hat hiss", "closed decay", "open decay", "hat level"], Some("hats/envelope"));
    b.section("clap", View::Scope, &["clap spread", "clap decay", "clap level"], Some("clap/room"));
    b.section("mix", View::Knobs, &["touch", "drive", "width", "output"], None);
    finish(b)
}

/// Everything into two channels, and a transistor-like push over the sum.
fn mixer() -> Arc<Patch> {
    let mut b = PatchBuilder::new("mixer");
    let toms = b.stereo_in();
    let inputs = ["kick", "snare", "clap", "hats", "cowbell"].map(|n| b.input(n));
    let width = b.knob(percent("width", 0.6, "Spreads hats, clap, cowbell and toms; kick and snare stay in the middle."));
    let mid = b.mono(toms);
    let mut sum = Stereo { l: b.mix(mid, toms.l, width), r: b.mix(mid, toms.r, width) };
    for (x, pan) in inputs.into_iter().zip([0.0f32, 0.0, -0.35, 0.4, -0.5]) {
        let side = b.scale(width, pan);
        let one = b.konst(1.0);
        let (l, r) = (b.sub(one, side), b.add(one, side));
        let here = Stereo { l: b.mul(x, l), r: b.mul(x, r) };
        sum = b.plus(sum, here);
    }
    let y = b.effect("push", "sat", sum, wires! {
        "drive": db("drive", 0.0, 0.0, 24.0, "Pushes the whole kit into soft clipping."), "curve": 0.5, "bias": 0.1,
    });
    let y = b.gain_both(y, db("output", 0.0, -24.0, 12.0, "Level of the kit."));
    let y = b.guard(y);
    b.stereo_out(y);
    finish(b)
}

pub fn breadboard_presets() -> Vec<Preset> {
    vec![
        Preset::new("first power-up", &["electronic", "allround", "classic"], &[("kick tune", 4.0)]),
        Preset::new("long boom", &["hiphop", "trap", "deep"], &[("kick decay", 9.0), ("kick punch", 4.0), ("kick tune", 3.0), ("snare tune", 6.0), ("snare wires", 6.0), ("closed decay", 0.04), ("open decay", 0.35)]),
        Preset::new("four to the floor", &["house", "techno", "tight"], &[("kick decay", 3.0), ("kick tune", 5.0), ("kick punch", 7.0), ("kick click", 9.0), ("clap decay", 0.3), ("open decay", 0.3), ("hat level", -1.0)]),
        Preset::new("electro block", &["electro", "robot", "dry"], &[("kick decay", 5.0), ("snare tune", 7.0), ("snare decay", 3.0), ("cowbell decay", 5.0), ("cowbell level", 0.0), ("clap spread", 3.0), ("closed decay", 0.045)]),
        Preset::new("rusty box", &["lofi", "dirty", "saturated"], &[("drive", 12.0), ("hat hiss", 2.0), ("hat tune", 3.0), ("kick tune", 5.0), ("snare wires", 8.0), ("width", 0.3), ("output", -2.0)]),
        Preset::new("paper drums", &["soft", "quiet", "pop"], &[("kick decay", 2.0), ("kick punch", 3.0), ("kick click", 2.0), ("snare tune", 6.0), ("snare decay", 2.0), ("snare wires", 5.0), ("hat level", -5.0), ("touch", 0.9)]),
        Preset::new("big toms", &["toms", "fills", "eighties"], &[("tom tune", 3.0), ("tom decay", 9.0), ("tom bend", 8.0), ("tom level", 3.0), ("snare decay", 7.0), ("clap level", -3.0)]),
        Preset::new("tin roof", &["bright", "metal", "noisy"], &[("hat hiss", 8.0), ("hat tune", 8.0), ("closed decay", 0.09), ("open decay", 0.9), ("snare wires", 10.0), ("snare tune", 8.0), ("snare level", -3.0), ("cowbell tune", 8.0)]),
        Preset::new("slow motion", &["downtempo", "dark", "long"], &[("kick tune", 2.0), ("kick decay", 7.0), ("snare tune", 2.0), ("snare decay", 7.0), ("hat tune", 2.0), ("closed decay", 0.1), ("open decay", 1.2), ("clap decay", 0.5)]),
        Preset::new("machine gun", &["techno", "hard", "fast"], &[("touch", 0.3), ("kick decay", 3.0), ("kick punch", 9.0), ("kick click", 10.0), ("drive", 9.0), ("snare decay", 3.0), ("closed decay", 0.03), ("output", -1.0)]),
        Preset::new("more cowbell", &["latin", "disco", "funny"], &[("cowbell level", 2.0), ("cowbell decay", 6.0), ("cowbell tune", 5.0), ("kick decay", 4.0), ("open decay", 0.4)]),
        Preset::new("bedroom beat", &["indie", "small", "warm"], &[("kick tune", 6.0), ("kick decay", 3.0), ("kick click", 3.0), ("snare tune", 4.0), ("snare wires", 6.0), ("hat level", -4.0), ("hat hiss", 6.0), ("width", 0.8), ("drive", 4.0)]),
        Preset::new("clap track", &["pop", "clap", "dance"], &[("clap level", 2.0), ("clap spread", 7.0), ("clap decay", 0.4), ("snare level", -4.0), ("kick tune", 5.0), ("kick decay", 4.0)]),
    ]
}
