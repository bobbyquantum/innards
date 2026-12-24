//! The last bus: a diesel engine, a door and a lot of road, as an instrument.
//! Any key starts the engine; the hand on “throttle” and “distance” drives it.

use std::sync::Arc;

use innards_devices::synths::parts::{self, P, hz, pct};
use innards_dsp::Config;
use innards_engine::{Patch, View, VoiceMode};

pub fn patch() -> Arc<Patch> {
    let mut b = P::new("Last bus");
    b.meta("synth", "A diesel bus: hold any key to start it, open “throttle” to pull away, and turn “distance” until it is gone.", 0.03);
    b.voice_mode(VoiceMode::mono(0.0, false));
    let throttle = b.knob(pct("throttle", 0.1, "From ticking over to flat out: the engine turns faster and opens its throat."));
    let engine = b.instance1("engine", &engine(), &[throttle]);
    let bonnet = b.instance1("bonnet", &bonnet(), &[engine]);
    let key = b.instance1("ignition", &parts::envelope("ignition", "the engine", ["cranking", "settle", "idle", "run out"], [0.15, 1.0, 1.0, 0.5]), &[]);
    let running = b.mul(bonnet, key);
    let running = b.voice_sum(running);
    let hiss = b.instance1("door", &door(), &[]);
    let all = b.add(running, hiss);
    let away = b.instance1("road", &road(), &[all]);
    let out = b.instance("output", &parts::output(), &[away, away]);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section("Pedals", View::Scope, &["throttle", "clatter"], Some("engine/pistons"));
    b.section("Bonnet", View::Knobs, &["rattle", "tin"], None);
    b.section("Door", View::Knobs, &["air brake"], None);
    b.section("Road", View::Filter, &["distance"], Some("road/houses in between"));
    b.section("Ignition", View::Envelope, &["cranking", "settle", "idle", "run out"], Some("ignition/shape"));
    b.section("Output", View::Knobs, &["level"], None);
    b.build()
}

/// Four pistons: a lump of low tone and a knock of noise every time one fires.
fn engine() -> Arc<Patch> {
    let mut b = P::new("engine");
    let throttle = b.input("throttle");
    let clatter = b.knob(pct("clatter", 0.5, "The knock of cold diesel in every stroke."));
    let up = b.scale(throttle, 1.7);
    let up = b.exp2(up);
    let fire = b.scale(up, 27.0);
    let (saw, hollow, loose) = (b.konst(2.0), b.konst(2.8), b.konst(0.8));
    let pistons = b.kernel("firing", "osc", Config::default(), &[("hz", fire), ("shape", saw), ("drift", loose)]).first();
    // One cylinder is a little weaker than the others: it limps.
    let slow = b.scale(fire, 0.25);
    let limp = b.kernel("lame cylinder", "osc", Config::default(), &[("hz", slow), ("shape", hollow), ("drift", loose)]).first();
    let octave = b.scale(fire, 2.0);
    let crank = b.kernel("crankshaft", "osc", Config::default(), &[("hz", octave), ("shape", saw), ("drift", loose)]).first();
    let limp = b.scale(limp, 0.35);
    let crank = b.scale(crank, 0.4);
    let turning = b.sum(&[pistons, limp, crank]);
    // The knock comes with the edge of every stroke.
    let white = b.kernel("knock", "noise", Config::default(), &[]).first();
    let edge = b.mul(pistons, pistons);
    let edge = b.mul(edge, edge);
    let knock = b.mul(white, edge);
    let knock = b.mul(knock, clatter);
    let all = b.add(turning, knock);
    let all = b.label(all, "pistons");
    let open = b.scale(throttle, 2.6);
    let open = b.exp2(open);
    let throat = b.scale(open, 260.0);
    let (res, drive) = (b.konst(0.15), b.konst(0.5));
    let y = b.kernel("exhaust", "ladder", Config::default(), &[("in", all), ("cutoff", throat), ("resonance", res), ("drive", drive)]).first();
    b.output("out", y);
    b.build()
}

/// Sheet metal that hums along.
fn bonnet() -> Arc<Patch> {
    let mut b = P::new("bonnet");
    let x = b.input("in");
    let rattle = b.knob(pct("rattle", 0.4, "How loosely the panels are screwed on."));
    let tin = b.knob(hz("tin", 190.0, 80.0, 900.0, "Size of the panels."));
    let (long, dull) = (b.konst(0.8), b.konst(0.45));
    let panel = b.kernel("panel", "comb", Config::default(), &[("in", x), ("freq", tin), ("feedback", long), ("damp", dull)]).first();
    let y = b.mix(x, panel, rattle);
    b.output("out", y);
    b.build()
}

/// Compressed air.
fn door() -> Arc<Patch> {
    let mut b = P::new("door");
    let air = b.knob(pct("air brake", 0.0, "Pssht. Made for automation."));
    let (up, down) = (b.konst(0.02), b.konst(0.12));
    let air = b.kernel("valve", "slew", Config::default(), &[("in", air), ("up", up), ("down", down)]).first();
    let white = b.kernel("air", "noise", Config::default(), &[]).first();
    let (at, q) = (b.konst(3400.0), b.konst(0.25));
    let hiss = b.kernel("rubber lips", "svf", Config::default(), &[("in", white), ("cutoff", at), ("resonance", q)]).out("band");
    let y = b.mul(hiss, air);
    b.output("out", y);
    b.build()
}

/// The further away, the quieter and duller.
fn road() -> Arc<Patch> {
    let mut b = P::new("road");
    let x = b.input("in");
    let far = b.knob(pct("distance", 0.0, "From the bus stop to the end of the road."));
    let closed = b.scale(far, -5.5);
    let ratio = b.exp2(closed);
    let fc = b.scale(ratio, 9000.0);
    let q = b.konst(0.0);
    let y = b.kernel("houses in between", "svf", Config::default(), &[("in", x), ("cutoff", fc), ("resonance", q)]).out("low");
    let quiet = b.scale(far, -4.5);
    let gain = b.exp2(quiet);
    let y = b.mul(y, gain);
    b.output("out", y);
    b.build()
}
