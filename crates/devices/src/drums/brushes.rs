//! brushes: a small jazz kit and two bundles of steel wire.
//!
//! A brush is not a stick. Thirty wires land one after the other within a few
//! hundredths of a second, so a tap is a soft burst and not a click; and
//! between the taps the wires stay on the skin and draw circles. The circles
//! are notes too (key 39): as long as the key is down the hand is moving.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Patch, Sig, View, VoiceMode};

use crate::Preset;
use crate::samplers::parts::{self, P, db, hz, pct, secs, semis};

/// Name of the pulse wire, and the keys that send it.
const PADS: [(&str, &[f32]); 9] = [
    ("kick", &[35.0, 36.0]),
    ("rim", &[37.0]),
    ("tap", &[38.0]),
    ("slap", &[40.0]),
    ("tom", &[41.0, 43.0, 45.0, 47.0, 48.0, 50.0]),
    ("hat", &[42.0, 46.0]),
    ("foot", &[44.0]),
    ("ride", &[51.0, 53.0, 59.0]),
    ("swell", &[49.0, 52.0, 55.0, 57.0]),
];

pub fn brushes() -> Arc<Patch> {
    let mut b = P::new("brushes");
    b.meta("drums", "A small kit played with wire brushes: taps, slaps, and long circles on the snare for as long as key 39 is held.", 0.11);
    b.voice_mode(VoiceMode::poly(8));

    let hands = b.instance("hands and feet", &hands(), &[]);
    let hit: Vec<Sig> = hands.iter().map(|p| b.voice_sum(*p)).collect();
    let [kick, rim, tap, slap, tom, hat, foot, ride, swell, pitch, sweep] = hit[..] else { unreachable!("eleven outputs") };
    let kick = b.instance1("bass drum", &kick_drum(), &[kick]);
    let snare = b.instance("snare", &snare(), &[tap, slap, sweep, rim]);
    let tom = b.instance("toms", &toms(), &[tom, pitch]);
    let metal = b.instance("cymbals", &cymbals(), &[hat, foot, ride, swell]);
    let left = b.sum(&[kick, snare[0], tom[0], metal[0]]);
    let right = b.sum(&[kick, snare[1], tom[1], metal[1]]);
    let room = b.instance("room", &room(), &[left, right]);
    parts::finish(&mut b, [room[0], room[1]]);

    b.section("Snare", View::Scope, &["snare", "snare tune", "wires", "brush"], Some("snare/skin"));
    b.section("Circles", View::Spectrum, &["circles", "circle tone", "grain"], Some("snare/circles/on the skin"));
    b.section("Bass drum", View::Scope, &["kick", "kick tune", "kick decay"], Some("bass drum/skin"));
    b.section("Toms", View::Knobs, &["toms", "tom tune"], None);
    b.section("Cymbals", View::Spectrum, &["cymbals", "hats", "cymbal tone", "cymbal decay"], Some("cymbals/bronze"));
    b.section("Room", View::Space, &["touch", "room", "room size", "level"], Some("room/room"));
    b.build()
}

/// A native node with some ports wired and others fixed.
fn part(b: &mut P, key: &str, kind: &str, wires: &[(&str, Sig)], set: &[(&str, f32)]) -> innards_engine::Chip {
    let mut all = wires.to_vec();
    for (port, v) in set {
        all.push((port, b.konst(*v)));
    }
    b.kernel(key, kind, Config::default(), &all)
}

/// Notes in; one pulse per hit out, as tall as the hit was hard. The circles
/// are an envelope that lasts as long as the note.
fn hands() -> Arc<Patch> {
    let mut b = P::new("hands and feet");
    let (note, trig, vel, gate) = (b.voice_note(), b.voice_trigger(), b.voice_velocity(), b.voice_gate());
    let touch = b.knob(pct("touch", 1.0, "How much soft and hard differ."));
    let even = b.konst(0.7);
    let vel = b.mix(even, vel, touch);
    let least = b.konst(0.02);
    let vel = b.max(vel, least);
    let near = b.offset(note, 0.5);
    let key = b.floor(near);
    let key = b.label(key, "key");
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
    // The arm sets off, is fastest halfway round and slows down again.
    let circling = parts::is(&mut b, key, 39.0);
    let gate = b.mul(gate, circling);
    let trig = b.mul(trig, circling);
    let arm = part(&mut b, "arm", "adsr", &[("gate", gate), ("trig", trig)], &[("attack", 0.11), ("decay", 0.35), ("sustain", 0.45), ("release", 0.12), ("curve", 0.1)]);
    let sweep = b.mul(arm.first(), vel);
    b.output("sweep", sweep);
    b.build()
}

/// A pulse taken apart again: when, and how hard.
fn hit() -> Arc<Patch> {
    let mut b = P::new("hit");
    let pulse = b.input("pulse");
    let floor = b.konst(0.001);
    let trig = b.gt(pulse, floor);
    let held = b.kernel("how hard", "s&h", Config::default(), &[("in", pulse), ("trig", trig)]);
    let one = b.konst(1.0);
    let vel = b.min(held.first(), one);
    b.output("when", trig);
    b.output("how hard", vel);
    b.build()
}

/// Many wires landing: a burst that is over in no time.
fn wires(attack: f32, hold: f32, decay: f32, low: f32, high: f32) -> Arc<Patch> {
    let mut b = P::new("bundle of wires");
    let (trig, vel, spread) = (b.input("when"), b.input("how hard"), b.input("spread"));
    let noise = part(&mut b, "wires", "noise", &[], &[]);
    // Soft strokes land more slowly.
    let slow = b.scale(vel, -1.1);
    let slow = b.add(slow, spread);
    let slow = b.exp2(slow);
    let (attack, decay) = (b.scale(slow, attack * 1.6), b.scale(slow, decay * 1.6));
    let shape = part(&mut b, "landing", "ahd", &[("trig", trig), ("attack", attack), ("decay", decay)], &[("hold", hold), ("curve", 0.6)]);
    let open = b.scale(vel, 1.4);
    let open = b.exp2(open);
    let top = b.scale(open, high * 0.42);
    let dull = part(&mut b, "soft tips", "svf", &[("in", noise.out("white")), ("cutoff", top)], &[("resonance", 0.05)]);
    let thin = part(&mut b, "no body", "svf", &[("in", dull.out("low"))], &[("cutoff", low), ("resonance", 0.05)]);
    let y = b.mul(thin.out("high"), shape.first());
    let loud = b.mul(vel, vel);
    let loud = b.add(loud, vel);
    let y = b.mul(y, loud);
    let y = b.scale(y, 0.5);
    b.output("out", y);
    b.build()
}

/// The skin under the wires, the snares under the skin, the circles on it and
/// the rim around it.
fn snare() -> Arc<Patch> {
    let mut b = P::new("snare");
    let (tap, slap, sweep, rim) = (b.input("tap"), b.input("slap"), b.input("sweep"), b.input("rim"));
    let level = b.knob(db("snare", 0.0, -24.0, 9.0, "How loud: taps, slaps and rim."));
    let tune = b.knob(semis("snare tune", 0.0, 12.0, "Low and loose, or high and dry."));
    let snares = b.knob(pct("wires", 0.45, "The snares under the drum: off, loose, buzzing."));
    let brush = b.knob(pct("brush", 0.4, "How far the brush is fanned out: a tight bundle taps, a wide one brushes."));
    let spread = b.scale(brush, 1.6);
    let spread = b.offset(spread, -0.6);

    let t = b.instance("tap hit", &hit(), &[tap]);
    let s = b.instance("slap hit", &hit(), &[slap]);
    let tapped = b.instance1("tap", &wires(0.0015, 0.004, 0.05, 700.0, 9000.0), &[t[0], t[1], spread]);
    let slapped = b.instance1("slap", &wires(0.0005, 0.007, 0.075, 380.0, 12000.0), &[s[0], s[1], spread]);
    let slapped = b.scale(slapped, 1.3);

    let either = b.max(tap, slap);
    let any = b.instance("either hit", &hit(), &[either]);
    let octaves = b.scale(tune, 1.0 / 12.0);
    let r = b.exp2(octaves);
    let hz = b.scale(r, 188.0);
    // Wires push the skin, they don't knock on it.
    let push = b.scale(any[1], 0.62);
    let snares = b.scale(snares, 0.7);
    let skin = part(&mut b, "skin", "membrane", &[("hz", hz), ("trig", any[0]), ("velocity", push), ("wires", snares)], &[("position", 0.45), ("hardness", 0.32), ("decay", 0.2), ("damping", 0.6), ("bend", 0.6), ("bend time", 0.03), ("width", 0.3)]);
    let click = b.instance1("rim", &cross_stick(), &[rim, r]);
    let circles = b.instance("circles", &circles(), &[sweep]);
    let gain = parts::gain(&mut b, level);
    let mut out = Vec::new();
    for (name, x, c) in [("left", skin.out("left"), circles[0]), ("right", skin.out("right"), circles[1])] {
        let x = b.scale(x, 0.48);
        let x = b.sum(&[x, tapped, slapped, click]);
        let x = b.mul(x, gain);
        let x = b.add(x, c);
        out.push((name, x));
    }
    for (name, x) in out {
        b.output(name, x);
    }
    b.build()
}

/// The stick end of the brush laid across the rim.
fn cross_stick() -> Arc<Patch> {
    let mut b = P::new("cross stick");
    let (pulse, r) = (b.input("pulse"), b.input("tune"));
    let h = b.instance("hit", &hit(), &[pulse]);
    let mut out = Vec::new();
    for (key, f, time, level) in [("wood", 410.0, 0.07, 0.5), ("edge", 1480.0, 0.03, 0.42), ("hoop", 2630.0, 0.018, 0.16)] {
        let f = b.scale(r, f);
        let o = b.kernel(key, "op", Config::default(), &[("hz", f), ("trig", h[0])]);
        let e = part(&mut b, &format!("{key} decay"), "ahd", &[("trig", h[0]), ("level", h[1])], &[("attack", 0.0006), ("decay", time), ("curve", 0.7)]);
        let x = b.mul(o.first(), e.first());
        out.push(b.scale(x, level));
    }
    let y = b.sum(&out);
    let y = b.mul(y, h[1]);
    b.output("out", y);
    b.build()
}

/// Wires drawn over a rough skin. The faster the hand, the louder and the
/// brighter; the coating makes them stick and slip.
fn circles() -> Arc<Patch> {
    let mut b = P::new("circles");
    let speed = b.input("speed");
    let level = b.knob(db("circles", 0.0, -24.0, 9.0, "How loud the brush is while it is drawn over the skin."));
    let tone = b.knob(hz("circle tone", 2600.0, 900.0, 7000.0, "Worn calfskin to fresh coated plastic."));
    let grain = b.knob(pct("grain", 0.4, "How rough the skin is."));
    let noise = part(&mut b, "wires", "noise", &[], &[]);
    let gravel = part(&mut b, "stick and slip", "lfo", &[], &[("hz", 34.0), ("shape", 6.0)]);
    let rough = b.scale(gravel.first(), 0.75);
    let rough = b.mul(rough, grain);
    let rough = b.offset(rough, 1.0);
    let up = b.scale(speed, 1.5);
    let up = b.exp2(up);
    let at = b.mul(tone, up);
    let at = b.scale(at, 0.62);
    // The drum below answers with a breath of its own.
    let hollow = part(&mut b, "hollow", "svf", &[("in", noise.out("pink"))], &[("cutoff", 330.0), ("resonance", 0.25)]);
    let hollow = b.scale(hollow.out("band"), 0.35);
    let gain = parts::gain(&mut b, level);
    let loud = b.mul(speed, rough);
    let loud = b.mul(loud, gain);
    let loud = b.scale(loud, 0.62);
    // Two microphones hear different wires; the middle hears both.
    let far = part(&mut b, "wires further off", "noise", &[], &[]);
    let near = noise.out("white");
    for (name, key, own) in [("left", "on the skin", near), ("right", "across the skin", far.out("white"))] {
        let x = b.scale(own, 0.75);
        let shared = b.scale(near, if name == "left" { 0.25 } else { 0.55 });
        let x = b.add(x, shared);
        let band = part(&mut b, key, "svf", &[("in", x), ("cutoff", at)], &[("resonance", 0.12)]);
        let y = b.add(band.out("band"), hollow);
        let y = b.mul(y, loud);
        b.output(name, y);
    }
    b.build()
}

/// A small bass drum, undamped, with a felt beater that is not in a hurry.
fn kick_drum() -> Arc<Patch> {
    let mut b = P::new("bass drum");
    let pulse = b.input("pulse");
    let level = b.knob(db("kick", 0.0, -24.0, 9.0, "How loud: bass drum."));
    let tune = b.knob(hz("kick tune", 58.0, 40.0, 95.0, "Pitch of the open drum."));
    let decay = b.knob(secs("kick decay", 0.42, 0.08, 1.8, "A pillow inside, or both skins open."));
    let h = b.instance("hit", &hit(), &[pulse]);
    let skin = part(&mut b, "skin", "membrane", &[("hz", tune), ("trig", h[0]), ("velocity", h[1]), ("decay", decay)], &[("position", 0.12), ("hardness", 0.1), ("damping", 0.7), ("bend", 1.6), ("bend time", 0.05), ("width", 0.0)]);
    let gain = parts::gain(&mut b, level);
    let y = b.mul(skin.out("left"), gain);
    let y = b.scale(y, 0.8);
    b.output("out", y);
    b.build()
}

fn toms() -> Arc<Patch> {
    let mut b = P::new("toms");
    let (pulse, pitch) = (b.input("pulse"), b.input("pitch"));
    let level = b.knob(db("toms", 0.0, -24.0, 9.0, "How loud: toms."));
    let tune = b.knob(semis("tom tune", 0.0, 12.0, "All toms together; the keys keep their intervals."));
    let h = b.instance("hit", &hit(), &[pulse]);
    let key = b.kernel("which tom", "s&h", Config::default(), &[("in", pitch), ("trig", h[0])]);
    let note = b.add(key.first(), tune);
    let octaves = b.scale(note, 1.0 / 12.0);
    let r = b.exp2(octaves);
    let hz = b.scale(r, 88.0);
    let push = b.scale(h[1], 0.8);
    let skin = part(&mut b, "skin", "membrane", &[("hz", hz), ("trig", h[0]), ("velocity", push)], &[("position", 0.4), ("hardness", 0.3), ("decay", 0.7), ("damping", 0.55), ("bend", 1.0), ("bend time", 0.06), ("width", 0.7)]);
    let none = b.konst(0.0);
    let brush = b.instance1("brush", &wires(0.0015, 0.004, 0.04, 600.0, 7000.0), &[h[0], h[1], none]);
    let brush = b.scale(brush, 0.4);
    let gain = parts::gain(&mut b, level);
    for (name, x) in [("left", skin.out("left")), ("right", skin.out("right"))] {
        let x = b.scale(x, 0.7);
        let x = b.add(x, brush);
        let x = b.mul(x, gain);
        b.output(name, x);
    }
    b.build()
}

/// Two hats, a ride and a crash. The big ones are one bronze plate that the
/// wires stroke; how long it sings afterwards is up to it.
fn cymbals() -> Arc<Patch> {
    let mut b = P::new("cymbals");
    let pulses = ["hat", "foot", "ride", "swell"].map(|n| b.input(n));
    let level = b.knob(db("cymbals", 0.0, -24.0, 9.0, "How loud: ride and crash."));
    let hats = b.knob(db("hats", 0.0, -24.0, 9.0, "How loud: the two small cymbals, by hand and by foot."));
    let tone = b.knob(pct("cymbal tone", 0.45, "Dark and thin to bright and heavy."));
    let decay = b.knob(secs("cymbal decay", 3.2, 0.4, 9.0, "How long the ride sings."));
    let [hat, foot, ride, swell] = [("hat hit", 0), ("foot hit", 1), ("ride hit", 2), ("swell hit", 3)].map(|(name, i)| b.instance(name, &hit(), &[pulses[i]]));
    let tight = b.konst(-0.5);
    let wide = b.konst(0.4);

    let tick = b.instance1("on the hats", &wires(0.0008, 0.002, 0.05, 5200.0, 14_000.0), &[hat[0], hat[1], tight]);
    let chick = b.instance1("by foot", &wires(0.0006, 0.006, 0.07, 2600.0, 9000.0), &[foot[0], foot[1], tight]);
    let small = b.add(tick, chick);
    let gain = parts::gain(&mut b, hats);
    let small = b.mul(small, gain);
    let small = b.scale(small, 0.9);

    let stroke = b.instance1("on the ride", &wires(0.0008, 0.003, 0.03, 1500.0, 12_000.0), &[ride[0], ride[1], tight]);
    let roll = b.instance1("slow swell", &wires(0.55, 0.2, 0.9, 1800.0, 9000.0), &[swell[0], swell[1], wide]);
    let roll = b.scale(roll, 0.3);
    let push = b.add(stroke, roll);
    let push = b.scale(push, 0.9);
    let octaves = b.scale(tone, 1.4);
    let r = b.exp2(octaves);
    let hz = b.scale(r, 255.0);
    let bronze = part(&mut b, "bronze", "modal", &[("in", push), ("hz", hz), ("decay", decay)], &[("model", 7.0), ("damping", 0.12), ("position", 0.0), ("width", 0.9)]);
    let gain = parts::gain(&mut b, level);
    for (name, x) in [("left", bronze.out("left")), ("right", bronze.out("right"))] {
        let clear = part(&mut b, &format!("no gong {name}"), "svf", &[("in", x)], &[("cutoff", 900.0), ("resonance", 0.05)]);
        let air = b.scale(push, 0.5);
        let x = b.add(clear.out("high"), air);
        let x = b.mul(x, gain);
        // The hats stand on the left, the ride on the right.
        let (h, c) = if name == "left" { (1.0, 0.75) } else { (0.6, 1.1) };
        let (h, c) = (b.scale(small, h), b.scale(x, c));
        let y = b.add(h, c);
        b.output(name, y);
    }
    b.build()
}

fn room() -> Arc<Patch> {
    let mut b = P::new("room");
    let x = [b.input("left"), b.input("right")];
    let amount = b.knob(pct("room", 0.2, "How much of the room the microphones hear."));
    let size = b.knob(pct("room size", 0.35, "A wooden kitchen, a studio, a dance hall."));
    let mix = b.scale(amount, 0.55);
    let octaves = b.scale(size, 2.6);
    let r = b.exp2(octaves);
    let (metres, decay) = (b.scale(r, 3.0), b.scale(r, 0.3));
    let low = b.konst(130.0);
    let x = parts::stereo(&mut b, "room", "room", x, &[("size", metres), ("decay", decay), ("low cut", low), ("mix", mix)]);
    b.output("left", x[0]);
    b.output("right", x[1]);
    b.build()
}

pub fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("kitchen dance", &["brushes", "dry", "folk"], &[("room", 0.12), ("room size", 0.15), ("kick decay", 0.25), ("wires", 0.3), ("cymbal decay", 2.0)]),
        p("after closing time", &["brushes", "jazz", "slow"], &[("circles", 3.0), ("circle tone", 2000.0), ("brush", 0.7), ("room", 0.35), ("room size", 0.5), ("cymbal tone", 0.25), ("cymbal decay", 5.0), ("kick", -3.0)]),
        p("old calfskin", &["brushes", "warm", "dark"], &[("snare tune", -4.0), ("circle tone", 1500.0), ("grain", 0.7), ("wires", 0.6), ("kick tune", 50.0), ("tom tune", -3.0), ("cymbal tone", 0.1), ("hats", -3.0)]),
        p("train coming", &["brushes", "country", "fast"], &[("brush", 0.12), ("wires", 0.55), ("snare tune", 2.0), ("circles", -6.0), ("room", 0.18), ("kick decay", 0.2), ("snare", 2.0)]),
        p("wide valley", &["brushes", "ambient", "roomy"], &[("room", 0.6), ("room size", 0.95), ("kick decay", 0.8), ("cymbal decay", 7.0), ("brush", 0.6), ("snare tune", -2.0)]),
        p("paper and pencil", &["brushes", "small", "close"], &[("wires", 0.0), ("snare tune", 7.0), ("brush", 0.0), ("circle tone", 4200.0), ("kick tune", 74.0), ("kick decay", 0.14), ("room", 0.05), ("cymbal tone", 0.8), ("cymbal decay", 0.9)]),
    ]
}
