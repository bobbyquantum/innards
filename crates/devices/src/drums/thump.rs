//! thump: a drum machine without samples. Every drum is a small patch of its
//! own that can be opened and rewired; the keys only send it pulses.
//!
//! Voices do nothing but turn notes into pulses as tall as the hit was hard.
//! After `voice_sum` each drum exists once, so it costs the same whatever is
//! played, and a new hit cuts the old one as on the real machines.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, Sig, View, VoiceMode};

use crate::Preset;
use crate::samplers::parts::{self, P, bipolar, db, hz, pct, secs, semis};

/// Name of the pulse wire, and the keys that send it.
const PADS: [(&str, &[f32]); 10] = [
    ("kick", &[35.0, 36.0]),
    ("rim", &[37.0]),
    ("snare", &[38.0, 40.0]),
    ("clap", &[39.0]),
    ("closed hat", &[42.0, 44.0]),
    ("open hat", &[46.0]),
    ("tom", &[41.0, 43.0, 45.0, 47.0, 48.0, 50.0]),
    ("crash", &[49.0, 52.0, 55.0, 57.0]),
    ("ride", &[51.0, 53.0, 59.0]),
    ("cowbell", &[54.0, 56.0]),
];

pub fn thump() -> Arc<Patch> {
    let mut b = P::new("thump");
    b.meta("drums", "A drum machine built from oscillators and noise: soft electronic to hard techno, every drum a patch to open.", 0.98);
    b.voice_mode(VoiceMode::poly(8));

    let pads = b.instance("pads", &pads(), &[]);
    let hit: Vec<Sig> = pads[..PADS.len()].iter().map(|p| b.voice_sum(*p)).collect();
    let pitch = b.voice_sum(pads[PADS.len()]);
    let kick = b.instance1("kick", &kick(), &[hit[0]]);
    let snare = b.instance1("snare", &snare(), &[hit[2]]);
    let clap = b.instance1("clap", &clap(), &[hit[3]]);
    let hats = b.instance("hats", &hats(), &[hit[4], hit[5], hit[7], hit[8]]);
    let tom = b.instance("tom", &tom(), &[hit[6], pitch]);
    let rim = b.instance1("rim", &rim(), &[hit[1]]);
    let bell = b.instance1("cowbell", &cowbell(), &[hit[9]]);
    let mix = b.instance("mixer", &mixer(), &[kick, snare, clap, hats[0], hats[1], tom[0], tom[1], rim, bell]);
    let bus = b.instance("bus", &bus(), &mix);
    parts::finish(&mut b, [bus[0], bus[1]]);

    b.section("Kick", View::Scope, &["kick", "kick tune", "kick sweep", "kick decay", "kick click", "kick dirt"], Some("kick/dirt"));
    b.section("Snare", View::Scope, &["snare", "snare tune", "snare decay", "wires", "crack"], Some("snare/wires and skin"));
    b.section("Clap", View::Scope, &["clap", "clap tone", "clap tail"], Some("clap/hands"));
    b.section("Hats & cymbals", View::Spectrum, &["hats", "metal", "hat tone", "closed decay", "open decay", "cymbal decay"], Some("hats/bright left"));
    b.section("Toms", View::Scope, &["toms", "tom tune", "tom decay"], Some("tom/skin"));
    b.section("Rim & bell", View::Knobs, &["small", "rim tune", "bell tune"], None);
    b.section("Bus", View::Reduction, &["velocity", "drive", "glue", "room", "level"], Some("bus/glue"));
    b.build()
}

/// Notes in, pulses out: one wire per drum. The height of the pulse says how
/// hard the hit was.
fn pads() -> Arc<Patch> {
    let mut b = P::new("pads");
    let (note, trig, vel) = (b.voice_note(), b.voice_trigger(), b.voice_velocity());
    let near = b.offset(note, 0.5);
    let key = b.floor(near);
    let key = b.label(key, "key");
    let least = b.konst(0.02);
    let vel = b.max(vel, least);
    let pulse = b.mul(trig, vel);
    let mut is_tom = pulse;
    for (name, keys) in PADS {
        let on: Vec<Sig> = keys.iter().map(|k| parts::is(&mut b, key, *k)).collect();
        let on = b.sum(&on);
        if name == "tom" {
            is_tom = b.mul(on, trig);
        }
        let out = b.mul(pulse, on);
        b.output(name, out);
    }
    let from_low = b.offset(key, -40.0);
    let pitch = b.mul(from_low, is_tom);
    b.output("tom pitch", pitch);
    b.build()
}

/// A pulse taken apart again: when, and how hard. The `velocity` knob decides
/// how much "how hard" matters.
struct Hit {
    trig: Sig,
    vel: Sig,
}

fn hit(b: &mut P, name: &str) -> Hit {
    let pulse = b.input(name);
    let p = b.instance("hit", &strike(), &[pulse]);
    Hit { trig: p[0], vel: p[1] }
}

fn strike() -> Arc<Patch> {
    let mut b = P::new("hit");
    let pulse = b.input("pulse");
    let floor = b.konst(0.001);
    let trig = b.gt(pulse, floor);
    let held = b.kernel("how hard", "s&h", Config::default(), &[("in", pulse), ("trig", trig)]);
    let one = b.konst(1.0);
    let vel = b.min(held.first(), one);
    let amount = b.knob(pct("velocity", 1.0, "How much soft hits differ from hard ones, in loudness, tone and bend."));
    let even = b.konst(0.85);
    let vel = b.mix(even, vel, amount);
    b.output("when", trig);
    b.output("how hard", vel);
    b.build()
}

/// A one-shot envelope. `curve` 0 straight … 1 sharp.
fn env(b: &mut P, key: &str, h: &Hit, level: Sig, decay: Sig, curve: f32) -> Sig {
    let (attack, curve) = (b.konst(0.0004), b.konst(curve));
    let ins = [("trig", h.trig), ("attack", attack), ("decay", decay), ("curve", curve), ("level", level)];
    b.kernel(key, "ahd", Config::default(), &ins).first()
}

fn tune(name: &str, doc: &str) -> ParamSpec {
    semis(name, 0.0, 12.0, doc)
}

fn ratio(b: &mut P, semitones: Sig) -> Sig {
    let octaves = b.scale(semitones, 1.0 / 12.0);
    b.exp2(octaves)
}

/// A sine that falls into its note, plus the knock of the beater.
fn kick() -> Arc<Patch> {
    let mut b = P::new("kick");
    let h = hit(&mut b, "pulse");
    let note = b.knob(hz("kick tune", 49.0, 32.0, 90.0, "Where the kick comes to rest."));
    let sweep = b.knob(pct("kick sweep", 0.45, "From a heartbeat to a punch: how far the pitch falls at the start."));
    let decay = b.knob(secs("kick decay", 0.55, 0.08, 3.0, "Short thud or long boom."));
    let click = b.knob(pct("kick click", 0.35, "The beater hitting the skin; helps on small speakers."));
    let dirt = b.knob(pct("kick dirt", 0.25, "Round, then fat, then a distorted slab."));

    let (slow, fast) = (b.konst(0.17), b.konst(0.035));
    let fall = env(&mut b, "fall", &h, h.vel, slow, 1.0);
    let snap = env(&mut b, "snap", &h, h.vel, fast, 1.0);
    let far = b.mul(sweep, fall);
    let far = b.scale(far, 2.6);
    let near = b.mul(sweep, snap);
    let near = b.scale(near, 2.6);
    let octaves = b.add(far, near);
    let bend = b.exp2(octaves);
    let hz = b.mul(note, bend);
    let one = b.konst(1.0);
    let body = b.kernel("body", "op", Config::default(), &[("hz", hz), ("trig", h.trig), ("level", one)]);
    let shape = env(&mut b, "decay", &h, one, decay, 0.55);
    let body = b.mul(body.first(), shape);

    let loud = b.mul(h.vel, click);
    let (tone, length, noise) = (b.konst(2600.0), b.konst(0.012), b.konst(0.55));
    let click = b.kernel("beater", "click", Config::default(), &[("trig", h.trig), ("level", loud), ("tone", tone), ("length", length), ("noise", noise)]);
    let click = b.scale(click.first(), 0.7);
    let sum = b.add(body, click);
    // Hard hits push further into the saturation.
    let octaves = b.scale(dirt, 4.2);
    let push = b.exp2(octaves);
    let hard = b.mul(h.vel, push);
    let hot = b.mul(sum, hard);
    let hot = b.tanh(hot);
    let hot = b.label(hot, "dirt");
    let out = b.mul(hot, h.vel);
    b.output("out", out);
    b.build()
}

/// Two modes of the skin, and the wires rattling under it.
fn snare() -> Arc<Patch> {
    let mut b = P::new("snare");
    let h = hit(&mut b, "pulse");
    let tune = b.knob(tune("snare tune", "Low and fat, or high and tight."));
    let decay = b.knob(secs("snare decay", 0.22, 0.04, 1.5, "How long the wires rattle."));
    let wires = b.knob(pct("wires", 0.55, "From a bare drum to all noise."));
    let crack = b.knob(pct("crack", 0.4, "The snap of the stick at the very start."));
    let ratio = ratio(&mut b, tune);

    let one = b.konst(1.0);
    let short = b.scale(decay, 0.5);
    let short = b.offset(short, 0.05);
    let skin_env = env(&mut b, "skin decay", &h, one, short, 0.8);
    let snap = b.konst(0.03);
    let snap = env(&mut b, "bend", &h, h.vel, snap, 1.0);
    let bend = b.scale(snap, 0.7);
    let bend = b.exp2(bend);
    let bend = b.mul(bend, ratio);
    let mut modes = Vec::new();
    for (key, hz, level) in [("low mode", 186.0, 0.8), ("high mode", 332.0, 0.45)] {
        let hz = b.scale(bend, hz);
        let o = b.kernel(key, "op", Config::default(), &[("hz", hz), ("trig", h.trig)]);
        modes.push(b.scale(o.first(), level));
    }
    let skin = b.sum(&modes);
    let skin = b.mul(skin, skin_env);
    let less = b.scale(wires, -0.75);
    let less = b.offset(less, 1.0);
    let skin = b.mul(skin, less);

    let noise = b.kernel("noise", "noise", Config::default(), &[]);
    let rattle = env(&mut b, "wire decay", &h, one, decay, 0.75);
    // Hard hits open the top.
    let open = b.scale(h.vel, 2.2);
    let open = b.exp2(open);
    let top = b.scale(open, 2600.0);
    let (low, flat) = (b.konst(1100.0), b.konst(0.15));
    let bright = b.kernel("wires high", "svf", Config::default(), &[("in", noise.first()), ("cutoff", top), ("resonance", flat)]);
    let thin = b.kernel("wires low", "svf", Config::default(), &[("in", bright.out("low")), ("cutoff", low), ("resonance", flat)]);
    let noise = b.mul(thin.out("high"), rattle);
    let noise = b.mul(noise, wires);
    let noise = b.scale(noise, 1.5);

    let loud = b.mul(crack, h.vel);
    let (tone, length, much) = (b.konst(4200.0), b.konst(0.018), b.konst(0.8));
    let stick = b.kernel("stick", "click", Config::default(), &[("trig", h.trig), ("level", loud), ("tone", tone), ("length", length), ("noise", much)]);
    let sum = b.sum(&[skin, noise, stick.first()]);
    let hard = b.scale(h.vel, 1.5);
    let hot = b.mul(sum, hard);
    let out = b.tanh(hot);
    let out = b.label(out, "wires and skin");
    let out = b.mul(out, h.vel);
    b.output("out", out);
    b.build()
}

/// Several hands that never meet, then the room they stand in.
fn clap() -> Arc<Patch> {
    let mut b = P::new("clap");
    let h = hit(&mut b, "pulse");
    let tone = b.knob(hz("clap tone", 1250.0, 500.0, 4000.0, "Cupped palms or flat fingers."));
    let tail = b.knob(secs("clap tail", 0.22, 0.03, 2.0, "How long the room answers."));
    let one = b.konst(1.0);
    let quick = b.konst(0.013);
    let mut hands = vec![env(&mut b, "hand 1", &h, one, quick, 0.6)];
    for (k, ms) in [(2, 11.0), (3, 22.5), (4, 32.0)] {
        let late = b.konst(ms * 0.001);
        let t = b.kernel(&format!("wait {k}"), "delay", Config::default(), &[("in", h.trig), ("time", late)]);
        // Between two samples the pulse arrives in halves.
        let least = b.konst(0.2);
        let again = Hit { trig: b.gt(t.first(), least), vel: h.vel };
        let decay = b.konst(if k == 4 { 0.04 } else { 0.013 });
        hands.push(env(&mut b, &format!("hand {k}"), &again, one, decay, 0.6));
    }
    let room = env(&mut b, "room", &h, one, tail, 0.9);
    hands.push(b.scale(room, 0.35));
    let level = b.sum(&hands);
    let noise = b.kernel("noise", "noise", Config::default(), &[]);
    let open = b.scale(h.vel, 0.5);
    let open = b.exp2(open);
    let cutoff = b.mul(tone, open);
    let cutoff = b.scale(cutoff, 0.75);
    let ring = b.konst(0.5);
    let palms = b.kernel("palms", "svf", Config::default(), &[("in", noise.first()), ("cutoff", cutoff), ("resonance", ring)]);
    // A little of everything above gives the fingers.
    let fingers = b.mul(palms.out("high"), h.vel);
    let fingers = b.scale(fingers, 0.22);
    let sound = b.add(palms.out("band"), fingers);
    let sound = b.mul(sound, level);
    let sound = b.scale(sound, 1.7);
    let sound = b.tanh(sound);
    let sound = b.label(sound, "hands");
    let out = b.mul(sound, h.vel);
    b.output("out", out);
    b.build()
}

/// Clashing square waves and noise share one metal plate; four envelopes
/// open it for closed hat, open hat, crash and ride.
fn hats() -> Arc<Patch> {
    let mut b = P::new("hats");
    let mut hits = Vec::new();
    for name in ["closed", "open", "crash", "ride"] {
        let pulse = b.input(name);
        let p = b.instance(&format!("{name} hit"), &strike(), &[pulse]);
        hits.push(Hit { trig: p[0], vel: p[1] });
    }
    let metal = b.knob(pct("metal", 0.5, "From hissing noise to clanging metal."));
    let tone = b.knob(bipolar("hat tone", 0.0, "Dark and heavy, or thin and bright."));
    let closed = b.knob(secs("closed decay", 0.07, 0.015, 0.4, "Length of the closed hat."));
    let open = b.knob(secs("open decay", 0.5, 0.08, 2.5, "Length of the open hat, unless the closed one cuts it."));
    let long = b.knob(secs("cymbal decay", 1.6, 0.2, 6.0, "Length of crash and ride."));

    // Four square waves at ratios that share nothing.
    let square = b.konst(3.0);
    let mut waves = Vec::new();
    for (k, f) in [317.0, 451.0, 583.0, 829.0].into_iter().enumerate() {
        let octaves = b.scale(tone, 0.35);
        let r = b.exp2(octaves);
        let f = b.scale(r, f * 1.7);
        waves.push(b.kernel(&format!("square {}", k + 1), "osc", Config::default(), &[("hz", f), ("shape", square)]).first());
    }
    // Multiplying pairs makes far more partials than adding them.
    let (one, two) = (b.mul(waves[0], waves[3]), b.mul(waves[1], waves[2]));
    let clang = b.sub(one, two);
    let clang = b.scale(clang, 1.1);
    let hiss = b.kernel("hiss", "noise", Config::default(), &[]);
    let hiss = b.scale(hiss.first(), 0.6);
    let plate = b.mix(hiss, clang, metal);
    let plate = b.label(plate, "plate");

    let mut parts_of = Vec::new();
    let one = b.konst(1.0);
    let e = env(&mut b, "closed decay shape", &hits[0], one, closed, 0.8);
    parts_of.push((e, hits[0].vel, 0.9));
    let e = env(&mut b, "open decay shape", &hits[1], one, open, 0.75);
    // The pedal closes the pair: shut from any closed hit until the next open one.
    let shut = b.instance1("pedal", &pedal(), &[hits[0].trig, hits[1].trig]);
    let e = b.mul(e, shut);
    parts_of.push((e, hits[1].vel, 0.8));
    let e = env(&mut b, "crash decay shape", &hits[2], one, long, 0.85);
    parts_of.push((e, hits[2].vel, 0.8));
    let ping = b.konst(0.06);
    let tip = env(&mut b, "ride tip", &hits[3], one, ping, 0.8);
    let e = env(&mut b, "ride decay shape", &hits[3], one, long, 0.95);
    let e = b.scale(e, 0.4);
    let tip = b.scale(tip, 0.6);
    let e = b.add(e, tip);
    parts_of.push((e, hits[3].vel, 0.55));

    let (mut level, mut open) = (Vec::new(), Vec::new());
    for (e, vel, g) in parts_of {
        let x = b.mul(e, vel);
        open.push(x);
        level.push(b.scale(x, g));
    }
    let level = b.sum(&level);
    let open = b.sum(&open);
    let one = b.konst(1.0);
    let open = b.min(open, one);
    // Louder is brighter, moment by moment.
    let up = b.scale(tone, 0.8);
    let brighter = b.scale(open, 1.3);
    let up = b.add(up, brighter);
    let up = b.exp2(up);
    let top = b.scale(up, 7000.0);
    let low = b.scale(tone, 0.8);
    let low = b.exp2(low);
    let low = b.scale(low, 6200.0);
    let flat = b.konst(0.25);
    let thin = b.kernel("thin", "svf", Config::default(), &[("in", plate), ("cutoff", low), ("resonance", flat)]);
    let bright = b.kernel("bright", "svf", Config::default(), &[("in", thin.out("high")), ("cutoff", top), ("resonance", flat)]);
    let left = b.mul(bright.out("low"), level);
    let left = b.label(left, "bright left");
    // The other side hears the plate a moment later.
    let late = b.konst(0.0006);
    let right = b.kernel("other side", "delay", Config::default(), &[("in", left), ("time", late)]);
    b.output("left", left);
    b.output("right", right.first());
    b.build()
}

/// 1 while the hats stand open. Falls fast when they are closed.
fn pedal() -> Arc<Patch> {
    let mut b = P::new("pedal");
    let (close, open) = (b.input("close"), b.input("open"));
    let either = b.max(close, open);
    let state = b.kernel("last", "s&h", Config::default(), &[("in", open), ("trig", either)]);
    let (up, down) = (b.konst(0.0), b.konst(0.006));
    let smooth = b.kernel("foot", "slew", Config::default(), &[("in", state.first()), ("up", up), ("down", down)]);
    b.output("open", smooth.first());
    b.build()
}

fn tom() -> Arc<Patch> {
    let mut b = P::new("tom");
    let h = hit(&mut b, "pulse");
    let pitch = b.input("pitch");
    let tune = b.knob(tune("tom tune", "All toms together; the keys keep their intervals."));
    let decay = b.knob(secs("tom decay", 0.4, 0.06, 2.5, "Damped or singing."));
    let key = b.kernel("which tom", "s&h", Config::default(), &[("in", pitch), ("trig", h.trig)]);
    let note = b.scale(key.first(), 1.25);
    let note = b.add(note, tune);
    let r = ratio(&mut b, note);
    let (one, bend_time) = (b.konst(1.0), b.konst(0.12));
    let bend = env(&mut b, "bend", &h, h.vel, bend_time, 1.0);
    let bend = b.scale(bend, 0.75);
    let bend = b.exp2(bend);
    let r = b.mul(r, bend);
    let hz = b.scale(r, 82.0);
    let up = b.scale(hz, 1.59);
    let low = b.kernel("low mode", "op", Config::default(), &[("hz", hz), ("trig", h.trig)]);
    let high = b.kernel("high mode", "op", Config::default(), &[("hz", up), ("trig", h.trig)]);
    let long = env(&mut b, "decay", &h, one, decay, 0.7);
    let short = b.scale(decay, 0.35);
    let short = env(&mut b, "overtone decay", &h, h.vel, short, 0.8);
    let short = b.scale(short, 0.4);
    let low = b.mul(low.first(), long);
    let high = b.mul(high.first(), short);
    let loud = b.scale(h.vel, 0.3);
    let (tone, length, much) = (b.konst(1700.0), b.konst(0.02), b.konst(0.7));
    let stick = b.kernel("stick", "click", Config::default(), &[("trig", h.trig), ("level", loud), ("tone", tone), ("length", length), ("noise", much)]);
    let sum = b.sum(&[low, high, stick.first()]);
    let hot = b.scale(sum, 1.4);
    let out = b.tanh(hot);
    let out = b.label(out, "skin");
    let out = b.mul(out, h.vel);
    // Low toms right, high toms left, as the drummer's audience sees them.
    let place = b.scale(key.first(), -0.06);
    let place = b.offset(place, 0.35);
    b.output("out", out);
    b.output("place", place);
    b.build()
}

/// Two clicks of wood that ring for an instant.
fn rim() -> Arc<Patch> {
    let mut b = P::new("rim");
    let h = hit(&mut b, "pulse");
    let tune = b.knob(tune("rim tune", "Pitch of the rim shot."));
    let r = ratio(&mut b, tune);
    let mut out = Vec::new();
    for (key, f, time, level) in [("wood", 480.0, 0.05, 0.6), ("edge", 1720.0, 0.028, 0.8)] {
        let f = b.scale(r, f);
        let o = b.kernel(key, "op", Config::default(), &[("hz", f), ("trig", h.trig)]);
        let time = b.konst(time);
        let e = env(&mut b, &format!("{key} decay"), &h, h.vel, time, 0.7);
        let x = b.mul(o.first(), e);
        out.push(b.scale(x, level));
    }
    let sum = b.sum(&out);
    let hard = b.scale(h.vel, 3.0);
    let hot = b.mul(sum, hard);
    let out = b.tanh(hot);
    let out = b.mul(out, h.vel);
    b.output("out", out);
    b.build()
}

/// Two square waves almost a fifth apart, through a narrow window.
fn cowbell() -> Arc<Patch> {
    let mut b = P::new("cowbell");
    let h = hit(&mut b, "pulse");
    let tune = b.knob(tune("bell tune", "Pitch of the cowbell."));
    let r = ratio(&mut b, tune);
    let square = b.konst(3.0);
    let mut waves = Vec::new();
    for (key, f) in [("low square", 545.0), ("high square", 815.0)] {
        let f = b.scale(r, f);
        waves.push(b.kernel(key, "osc", Config::default(), &[("hz", f), ("shape", square)]).first());
    }
    let sum = b.sum(&waves);
    let open = b.scale(h.vel, 1.2);
    let open = b.exp2(open);
    let cutoff = b.mul(r, open);
    let cutoff = b.scale(cutoff, 1150.0);
    let ring = b.konst(0.35);
    let window = b.kernel("window", "svf", Config::default(), &[("in", sum), ("cutoff", cutoff), ("resonance", ring)]);
    let one = b.konst(1.0);
    let (short, long) = (b.konst(0.025), b.konst(0.32));
    let tip = env(&mut b, "tip", &h, one, short, 0.7);
    let tail = env(&mut b, "tail", &h, one, long, 0.7);
    let tail = b.scale(tail, 0.5);
    let e = b.add(tip, tail);
    let e = b.mul(e, h.vel);
    let out = b.mul(window.out("band"), e);
    let out = b.scale(out, 0.7);
    b.output("out", out);
    b.build()
}

fn mixer() -> Arc<Patch> {
    let mut b = P::new("mixer");
    let ins: Vec<Sig> = ["kick", "snare", "clap", "hats left", "hats right", "tom", "tom place", "rim", "cowbell"].iter().map(|n| b.input(n)).collect();
    let fader = |b: &mut P, name: &str, at: f32, what: &str| {
        let k = b.knob(db(name, 0.0, -36.0, 9.0, &format!("How loud: {what}.")));
        let k = b.offset(k, at);
        parts::gain(b, k)
    };
    let kick = fader(&mut b, "kick", -3.0, "the kick");
    let snare = fader(&mut b, "snare", -6.0, "the snare");
    let clap = fader(&mut b, "clap", -6.0, "the clap");
    let hats = fader(&mut b, "hats", 0.0, "hats, crash and ride");
    let toms = fader(&mut b, "toms", -6.0, "the toms");
    let small = fader(&mut b, "small", -9.0, "rim shot and cowbell");
    let (kick, snare, clap) = (b.mul(ins[0], kick), b.mul(ins[1], snare), b.mul(ins[2], clap));
    let (hl, hr) = (b.mul(ins[3], hats), b.mul(ins[4], hats));
    let tom = b.mul(ins[5], toms);
    let to_right = b.mul(tom, ins[6]);
    let (tl, tr) = (b.sub(tom, to_right), b.add(tom, to_right));
    let (rim, bell) = (b.mul(ins[7], small), b.mul(ins[8], small));
    let middle = b.sum(&[kick, snare, clap]);
    let (rl, rr) = (b.scale(rim, 1.15), b.scale(rim, 0.8));
    let (bl, br) = (b.scale(bell, 0.75), b.scale(bell, 1.2));
    let left = b.sum(&[middle, hl, tl, rl, bl]);
    let right = b.sum(&[middle, hr, tr, rr, br]);
    b.output("left", left);
    b.output("right", right);
    b.build()
}

fn bus() -> Arc<Patch> {
    let mut b = P::new("bus");
    let x = [b.input("left"), b.input("right")];
    let drive = b.knob(pct("drive", 0.12, "Everything into one overloaded channel: warm, crunchy, brutal."));
    let x = parts::drive(&mut b, x, drive, 36.0);
    let glue = b.knob(pct("glue", 0.25, "Presses the drums together until they pump."));
    let x = parts::press(&mut b, "glue", x, glue);
    let room = b.knob(pct("room", 0.08, "A concrete room around the machine."));
    let mix = b.scale(room, 0.7);
    let (size, decay, low) = (b.konst(7.0), b.konst(0.7), b.konst(160.0));
    let x = parts::stereo(&mut b, "room", "room", x, &[("size", size), ("decay", decay), ("low cut", low), ("mix", mix)]);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

pub fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("soft machine", &["soft", "electronic"], &[("kick click", 0.1), ("kick dirt", 0.08), ("kick sweep", 0.25), ("kick decay", 0.4), ("wires", 0.4), ("crack", 0.15), ("snare decay", 0.14), ("hats", -4.0), ("hat tone", -0.35), ("metal", 0.2), ("clap tone", 900.0), ("drive", 0.0), ("room", 0.2), ("glue", 0.35), ("level", -5.0)]),
        p("four walls", &["house", "warm"], &[("kick tune", 52.0), ("kick sweep", 0.5), ("kick decay", 0.42), ("kick dirt", 0.35), ("clap", 2.0), ("clap tail", 0.35), ("open decay", 0.38), ("glue", 0.45), ("hats", 1.0)]),
        p("sub bass hours", &["boom", "deep"], &[("kick tune", 41.0), ("kick decay", 2.2), ("kick sweep", 0.3), ("kick click", 0.45), ("kick dirt", 0.32), ("snare tune", 2.0), ("snare decay", 0.16), ("crack", 0.7), ("closed decay", 0.04), ("metal", 0.75), ("hat tone", 0.25), ("clap tail", 0.5), ("glue", 0.1)]),
        p("concrete", &["hard", "techno"], &[("kick tune", 47.0), ("kick sweep", 0.7), ("kick decay", 0.5), ("kick dirt", 0.85), ("drive", 0.45), ("glue", 0.5), ("room", 0.35), ("metal", 0.85), ("hats", -2.0), ("wires", 0.8), ("level", -4.0)]),
        p("overload", &["hard", "distorted"], &[("kick tune", 55.0), ("kick sweep", 0.85), ("kick decay", 0.75), ("kick dirt", 1.0), ("drive", 0.9), ("glue", 0.3), ("snare tune", 3.0), ("wires", 0.9), ("hats", -6.0), ("clap tail", 0.6), ("level", -6.0)]),
        p("pinpricks", &["minimal", "short"], &[("kick decay", 0.16), ("kick sweep", 0.35), ("kick click", 0.7), ("snare decay", 0.06), ("snare tune", 7.0), ("wires", 0.35), ("clap tail", 0.05), ("clap tone", 2400.0), ("closed decay", 0.02), ("open decay", 0.12), ("cymbal decay", 0.4), ("tom decay", 0.12), ("tom tune", 7.0), ("rim tune", 5.0), ("metal", 0.9), ("level", 0.5)]),
        p("rubber toms", &["tribal", "melodic"], &[("toms", 4.0), ("tom tune", -2.0), ("tom decay", 0.9), ("kick tune", 58.0), ("kick sweep", 0.2), ("kick click", 0.1), ("wires", 0.15), ("snare tune", -5.0), ("snare decay", 0.35), ("room", 0.35), ("metal", 0.3)]),
        p("steam", &["noisy", "industrial"], &[("metal", 0.0), ("hat tone", -0.8), ("closed decay", 0.14), ("open decay", 1.2), ("cymbal decay", 3.5), ("wires", 1.0), ("snare decay", 0.7), ("crack", 0.1), ("kick dirt", 0.6), ("kick decay", 0.35), ("drive", 0.3), ("glue", 0.8), ("room", 0.5), ("level", -4.0)]),
        p("arcade", &["bright", "playful"], &[("kick tune", 74.0), ("kick sweep", 0.95), ("kick decay", 0.22), ("snare tune", 9.0), ("snare decay", 0.12), ("hat tone", 0.8), ("metal", 1.0), ("tom tune", 9.0), ("tom decay", 0.25), ("bell tune", 7.0), ("rim tune", 9.0), ("small", 3.0), ("clap tone", 3000.0), ("room", 0.0)]),
        p("rust belt", &["dark", "slow"], &[("kick tune", 38.0), ("kick decay", 0.9), ("kick dirt", 0.55), ("snare tune", -9.0), ("snare decay", 0.5), ("hat tone", -1.0), ("metal", 1.0), ("open decay", 0.9), ("bell tune", -8.0), ("rim tune", -7.0), ("tom tune", -7.0), ("glue", 0.6), ("room", 0.45), ("level", -3.0)]),
    ]
}
