//! lamplight: the lead of the song, and the device to open.
//!
//! A wide saw lead that owns no filter envelope. Hidden in the same patch
//! hangs a small bell, struck by every note and then again in time with the
//! song, like street lamps passing over a car. An envelope follower (the
//! "eye") watches the bell and opens the lead's filter. Unplug the bell from
//! the eye and the lead goes dark; plug something else in and it dances to that.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, PatchBuilder, Sig, Unit, View, VoiceMode};

type B = PatchBuilder;

fn pct(name: &str, default: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, 0.0, 1.0).unit(Unit::Percent).doc(doc)
}
fn secs(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max).log().unit(Unit::Seconds).doc(doc)
}

pub fn patch() -> Arc<Patch> {
    let mut b = B::new("Lamplight");
    b.meta(
        "synth",
        "A singing lead whose filter watches a hidden bell: every strike lights it up, like street lamps passing overhead.",
        0.93,
    );
    b.voice_mode(VoiceMode::mono(0.05, true));

    let hand = b.instance1("hand vibrato", &vibrato(), &[]);
    let note = b.voice_note();
    let pitch = b.add(note, hand);
    let pitch = b.label(pitch, "pitch");
    let saws = b.instance("lead saws", &saws(), &[pitch]);
    let lamps = b.instance1("street lamps", &lamps(), &[]);
    let bell = b.instance1("hidden bell", &bell(), &[pitch, lamps]);
    let eye = b.instance1("eye on the bell", &eye(), &[bell]);
    let lit = b.instance("filter the eye opens", &filter(), &[saws[0], saws[1], note, eye]);
    let amp = b.instance("amp", &amp(), &[lit[0], lit[1], bell]);
    let (l, r) = (b.voice_sum(amp[0]), b.voice_sum(amp[1]));
    let (l, r) = (b.label(l, "voice left"), b.label(r, "voice right"));
    let out = b.instance("chorus and level", &output(), &[l, r]);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section("Lead saws", View::Scope, &["detune", "hollow", "octave below"], Some("lead saws/left saw"));
    b.section("Street lamps", View::Scope, &["lamps every", "lamp fade", "bell colour", "bell level"], Some("hidden bell/bell"));
    b.section("Eye", View::Knobs, &["eye", "eye fall"], None);
    b.section("Filter", View::Filter, &["darkness", "resonance", "drive", "key follow"], Some("filter the eye opens/left"));
    b.section("Envelope", View::Envelope, &["attack", "decay", "sustain", "release"], Some("amp/envelope"));
    b.section("Play", View::Knobs, &["hand", "touch", "chorus", "level"], None);
    b.build()
}

/// The `hand` knob is a mod wheel that a song can automate; the real wheel
/// and pressure do the same.
fn vibrato() -> Arc<Patch> {
    let mut b = B::new("hand vibrato");
    let knob = b.knob(pct("hand", 0.15, "Vibrato, as the mod wheel would add it: a trace, then a sob."));
    let (wheel, press, trig) = (b.mod_wheel(), b.voice_pressure(), b.voice_trigger());
    let played = b.max(wheel, press);
    let hand = b.max(knob, played);
    // Faster as it gets wider, the way a hand does it.
    let faster = b.scale(hand, 0.9);
    let rate = b.offset(faster, 4.9);
    let fade = b.konst(0.18);
    let swing = b.kernel("swing", "lfo", Config::default(), &[("hz", rate), ("trig", trig), ("fade", fade)]);
    let depth = b.scale(hand, 0.55);
    let out = b.mul(swing.first(), depth);
    b.output("semitones", out);
    b.build()
}

fn to_hz(b: &mut B, note: Sig, name: &str) -> Sig {
    let from_a = b.offset(note, -69.0);
    let octaves = b.scale(from_a, 1.0 / 12.0);
    let ratio = b.exp2(octaves);
    let hz = b.scale(ratio, 440.0);
    b.label(hz, name)
}

/// One saw per ear, drifting apart, a pulse in the middle and an octave below.
fn saws() -> Arc<Patch> {
    let mut b = B::new("lead saws");
    let note = b.input("note");
    let detune = b.knob(ParamSpec::new("detune", 11.0, 0.0, 40.0).unit(Unit::Cents).doc("How far the left and the right saw stand apart in pitch: one voice, then a wide pair."));
    let hollow = b.knob(pct("hollow", 0.35, "A pulse wave in the middle, for a nasal, singing core."));
    let below = b.knob(pct("octave below", 0.25, "A rounder wave one octave down, for weight."));
    let half = b.scale(detune, 0.005);
    let (up, down) = (b.add(note, half), b.sub(note, half));
    let drift = b.konst(0.35);
    let shape = b.konst(2.0);
    let (hz_l, hz_r) = (to_hz(&mut b, down, "left hz"), to_hz(&mut b, up, "right hz"));
    let hz = to_hz(&mut b, note, "middle hz");
    let left = b.kernel("left saw", "osc", Config::default(), &[("hz", hz_l), ("shape", shape), ("drift", drift)]);
    let right = b.kernel("right saw", "osc", Config::default(), &[("hz", hz_r), ("shape", shape), ("drift", drift)]);
    let (pulse, width) = (b.konst(3.0), b.konst(0.31));
    let core = b.kernel("pulse", "osc", Config::default(), &[("hz", hz), ("shape", pulse), ("width", width), ("drift", drift)]);
    let hz_low = b.scale(hz, 0.5);
    let round = b.konst(1.4);
    let low = b.kernel("octave below", "osc", Config::default(), &[("hz", hz_low), ("shape", round)]);
    let core = b.mul(core.first(), hollow);
    let low = b.mul(low.first(), below);
    let middle = b.add(core, low);
    let middle = b.scale(middle, 0.7);
    for (name, side) in [("left", &left), ("right", &right)] {
        let x = b.scale(side.first(), 0.75);
        let x = b.add(x, middle);
        b.output(name, x);
    }
    b.build()
}

/// Rises once per lamp: with every note, and in time with the song.
fn lamps() -> Arc<Patch> {
    let mut b = B::new("street lamps");
    let every = b.knob(ParamSpec::choice("lamps every", 2, &["1/16", "1/8", "1/8 dotted", "1/4", "1/2", "note only"]).doc("How often a lamp passes while a note is held."));
    let fade = b.knob(secs("lamp fade", 0.34, 0.03, 2.0, "How long each lamp takes to fall behind the car."));
    let mut beats = b.konst(0.25);
    for (k, v) in [0.5, 0.75, 1.0, 2.0, 16.0].into_iter().enumerate() {
        let from = b.konst(k as f32 + 0.5);
        let on = b.gt(every, from);
        let v = b.konst(v);
        beats = b.select(on, v, beats);
    }
    let (song, square) = (b.beat(), b.konst(3.0));
    let road = b.kernel("road", "lfo", Config::default(), &[("beats", song), ("cycle", beats), ("shape", square)]);
    let last = b.konst(4.5);
    let rolling = b.gt(last, every);
    let clock = b.mul(road.out("unipolar"), rolling);
    let struck = b.voice_trigger();
    let velocity = b.voice_velocity();
    // Lamps between the notes are a little dimmer than the one that starts it.
    let dim = b.konst(0.7);
    let first = b.kernel("lamp of the note", "ahd", Config::default(), &[("trig", struck), ("decay", fade), ("level", velocity)]);
    let next = b.kernel("lamps on the road", "ahd", Config::default(), &[("trig", clock), ("decay", fade), ("level", dim)]);
    let light = b.max(first.first(), next.first());
    b.output("light", light);
    b.build()
}

/// Two sines, one shaking the other: a small FM bell two octaves up.
fn bell() -> Arc<Patch> {
    let mut b = B::new("hidden bell");
    let (note, light) = (b.input("note"), b.input("light"));
    let colour = b.knob(pct("bell colour", 0.4, "From a pure chime to struck metal."));
    let hz = to_hz(&mut b, note, "hz");
    let (carrier, clapper) = (b.scale(hz, 2.0), b.scale(hz, 7.0));
    let hit = b.mul(light, light);
    let depth = b.mul(hit, colour);
    let depth = b.scale(depth, 0.5);
    let shake = b.kernel("clapper", "op", Config::default(), &[("hz", clapper), ("level", depth)]);
    let ring = b.kernel("bell", "op", Config::default(), &[("hz", carrier), ("pm", shake.first()), ("level", light)]);
    b.output("out", ring.first());
    b.build()
}

/// Loudness of the bell, as octaves for the filter.
fn eye() -> Arc<Patch> {
    let mut b = B::new("eye on the bell");
    let bell = b.input("bell");
    let amount = b.knob(pct("eye", 0.5, "How far the filter opens when the bell is struck."));
    let fall = b.knob(secs("eye fall", 0.07, 0.01, 1.0, "How slowly the eye closes again after a lamp."));
    let quick = b.konst(0.003);
    let seen = b.kernel("watch", "follow", Config::default(), &[("in", bell), ("attack", quick), ("release", fall)]);
    let reach = b.scale(amount, 4.5);
    let octaves = b.mul(seen.out("env"), reach);
    b.output("octaves", octaves);
    b.build()
}

fn filter() -> Arc<Patch> {
    let mut b = B::new("filter the eye opens");
    let x = [b.input("left"), b.input("right")];
    let (note, eye) = (b.input("note"), b.input("eye"));
    let base = b.knob(ParamSpec::new("darkness", 1100.0, 80.0, 12_000.0).log().unit(Unit::Hz).doc("Where the filter rests between two lamps."));
    let res = b.knob(pct("resonance", 0.22, "Emphasis at the cutoff: the wetness of the road."));
    let drive = b.knob(pct("drive", 0.3, "Pushes the ladder until it glows."));
    let follow = b.knob(pct("key follow", 0.5, "Higher notes are brighter."));
    let key = b.offset(note, -72.0);
    let key = b.scale(key, 1.0 / 12.0);
    let key = b.mul(key, follow);
    let octaves = b.add(eye, key);
    let ratio = b.exp2(octaves);
    let hz = b.mul(base, ratio);
    let (lo, hi) = (b.konst(40.0), b.konst(17_000.0));
    let hz = b.clamp(hz, lo, hi);
    let hz = b.label(hz, "cutoff");
    for (side, x) in ["left", "right"].into_iter().zip(x) {
        let y = b.kernel(side, "ladder", Config::default(), &[("in", x), ("cutoff", hz), ("resonance", res), ("drive", drive)]);
        // Half steep, half gentle: keeps some air above the cutoff.
        let half = b.konst(0.35);
        let y = b.mix(y.out("lp4"), y.out("lp2"), half);
        b.output(side, y);
    }
    b.build()
}

fn amp() -> Arc<Patch> {
    let mut b = B::new("amp");
    let (l, r, bell) = (b.input("left"), b.input("right"), b.input("bell"));
    let a = b.knob(secs("attack", 0.008, 0.001, 4.0, "How long the lead takes to speak."));
    let d = b.knob(secs("decay", 1.2, 0.01, 10.0, "How long it takes to settle."));
    let s = b.knob(pct("sustain", 0.85, "Where it stays while the key is held."));
    let rel = b.knob(secs("release", 0.28, 0.01, 8.0, "How long it lingers after the key."));
    let touch = b.knob(pct("touch", 0.5, "How much a harder touch is louder."));
    let level = b.knob(pct("bell level", 0.12, "How much of the hidden bell you hear. The eye sees it either way."));
    let (gate, trig, vel, ease) = (b.voice_gate(), b.voice_trigger(), b.voice_velocity(), b.konst(0.004));
    let env = b.kernel("envelope", "adsr", Config::default(), &[("gate", gate), ("trig", trig), ("attack", a), ("decay", d), ("sustain", s), ("release", rel)]);
    let vel = b.kernel("ease", "slew", Config::default(), &[("in", vel), ("up", ease), ("down", ease)]);
    let vel = b.scale(vel.first(), 1.25);
    let vel = b.mul(vel, vel);
    let one = b.konst(1.0);
    let hit = b.mix(one, vel, touch);
    let gain = b.mul(env.first(), hit);
    let gain = b.scale(gain, 0.65);
    let glint = b.mul(bell, level);
    for (name, x) in [("left", l), ("right", r)] {
        let x = b.add(x, glint);
        let y = b.mul(x, gain);
        b.output(name, y);
    }
    b.build()
}

fn output() -> Arc<Patch> {
    let mut b = B::new("chorus and level");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct("chorus", 0.35, "Slowly moving copies to the left and right."));
    let mix = b.scale(amount, 0.55);
    let (rate, low) = (b.konst(0.6), b.konst(220.0));
    let c = b.kernel("copies", "chorus", Config::default(), &[("left", l), ("right", r), ("rate", rate), ("low cut", low), ("mix", mix)]);
    let db = b.knob(ParamSpec::new("level", 0.0, -24.0, 12.0).unit(Unit::Db).doc("Overall loudness."));
    let db = b.scale(db, 1.0 / 6.0206);
    let gain = b.exp2(db);
    for side in ["left", "right"] {
        let x = b.mul(c.out(side), gain);
        b.output(side, x);
    }
    b.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use innards_dsp::SamplePool;
    use innards_engine::{Clock, CompileOptions, Event, Host, Timed};

    #[test]
    fn faceplate_is_complete() {
        let faults = innards_devices::check::structure(&patch(), &[]);
        assert!(faults.is_empty(), "{faults:?}");
        let r = innards_devices::check::measure("lamplight", &patch(), &Default::default(), &SamplePool::default());
        println!("rms {:.1} peak {:.1} cpu {:.1}%", r.rms_db, r.peak_db, r.cpu);
        assert!(r.problems.is_empty(), "{:?}", r.problems);
    }

    /// Energy above 3 kHz per 20 ms while one long note is held.
    fn shine(eye: f32) -> Vec<f32> {
        let voice = VoiceMode::mono(0.05, true);
        let (host, mut e) = Host::new(&patch(), CompileOptions::new(48_000.0, 1), voice).expect("compiles");
        host.set_param("eye", eye);
        host.set_param("bell level", 0.0);
        let mut last = 0.0;
        (0..150)
            .map(|step| {
                let on = [Timed { frame: 0, event: Event::on(73, 0.8) }];
                let evs: &[Timed] = if step == 0 { &on } else { &[] };
                let (mut l, mut r) = (vec![0.0f32; 960], vec![0.0f32; 960]);
                // 120 bpm: a lamp every 0.375 s.
                let clock = Clock { bpm: 120.0, beat: step as f64 * 0.04, playing: true };
                e.process(&clock, &[], evs, &mut [&mut l, &mut r]);
                let mut sum = 0.0;
                for x in l {
                    sum += (x - last) * (x - last);
                    last = x;
                }
                sum.sqrt()
            })
            .collect()
    }

    #[test]
    fn the_bell_plays_the_filter() {
        // Loudest against darkest moment of a held note, after its start.
        let swing = |v: Vec<f32>| {
            let v = &v[50..];
            v.iter().copied().fold(0.0, f32::max) / v.iter().copied().fold(f32::MAX, f32::min)
        };
        let (open, shut) = (swing(shine(0.7)), swing(shine(0.0)));
        println!("eye open {open:.2}, shut {shut:.2}");
        assert!(open > 1.6 && open > shut * 1.3, "{open} {shut}");
    }
}
