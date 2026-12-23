//! Two devices that watch a mouth through the microphone.
//!
//! * `puppet` — somebody else sings what you sing. The `mimic` kernel reads
//!   cords, jaw, tongue and lips off your voice; everything on the way to the
//!   other singer's cords and throat is a wire that can be bent.
//! * `mouthwah` — the same jaw and tongue move two ordinary filters, so a
//!   guitar on the track says what you say on the side chain.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Patch, PatchBuilder, Sig, View};

use super::parts::{self, *};
use crate::{DeviceDef, Preset};

pub const PUPPET: DeviceDef = DeviceDef { id: "puppet", build: puppet, presets: puppet_presets };
pub const WAH: DeviceDef = DeviceDef { id: "mouthwah", build: wah, presets: wah_presets };

/// Jaw, tongue and lips of a mouth that rests: the vowel of "uh".
const REST: [f32; 3] = [0.5, 0.66, 0.64];

// ---- puppet ----------------------------------------------------------------

fn puppet() -> Arc<Patch> {
    let mut b = device("Puppet", "voice", "Somebody else sings what you sing: your melody, your words, another body.", 0.97);
    let x = b.stereo_in();
    let you = b.mono(x);
    let ear = b.place("you", "mimic", Config::default(), wires! { "in": you, "learn": 1.0, "smooth": 0.1 });

    let note = b.instance1("melody", &melody(), &[ear.out("note")]);
    let drive = b.instance("lungs", &lungs(), &[ear.out("voice"), ear.out("press"), ear.out("breath")]);
    let mouth = b.instance("mouth", &mouth(), &[ear.out("jaw"), ear.out("tongue"), ear.out("lips")]);

    let cords = b.place("cords", "cords", Config::default(), wires! {
        "note": note, "voice": drive[0], "press": drive[1], "breath": drive[2], "airy": drive[3],
        "growl": percent("growl", 0.0, "Every other swing of the cords stumbles: from sleepy to monster."),
        "unrest": 0.08,
    });
    let throat = b.place("throat", "throat", Config::default(), wires! {
        "in": cords.out("out"), "open": cords.out("open"), "note": note,
        "jaw": mouth[0], "tongue": mouth[1], "lips": mouth[2],
        "nose": ear.out("nose"), "shut": ear.out("shut"), "consonants": ear.out("consonants"),
        "size": swing("singer", 0.5, "Whose body sings: a giant at the left, then a man, a woman, and a child at the right."),
        "ring": 0.35, "bright": 0.1,
    });
    // Whispers, shouts and small children in one line: hold them together.
    let y = b.effect("evenness", "comp", Stereo::both(throat.first()), wires! {
        "threshold": -26.0, "ratio": 3.0, "knee": 10.0, "attack": 0.002, "release": 0.12, "makeup": 5.0, "side hp": 100.0,
    });
    let y = b.stage("output", &parts::output(7.0), y, &[]);
    let dry = b.instep("you, in step", x, "mimic");
    let t = b.knob(mix(1.0));
    let y = b.blend("you and the puppet", dry, y, t);
    b.stereo_out(y);

    b.section("Singer", View::Voice, &["singer", "mouth", "effort", "breath", "growl"], Some("you"));
    b.section("Melody", View::Pitch, &["octave", "key", "scale", "tuning"], Some("you"));
    b.section("Output", View::Knobs, &["mix", "level"], None);
    finish(b)
}

/// Your notes, pulled into the key as far as you like, and moved by octaves.
fn melody() -> Arc<Patch> {
    let mut b = PatchBuilder::new("melody");
    let note = b.input("your note");
    let pull = b.knob(percent("tuning", 0.0, "Pulls your notes into the key: a little help, or at the right the hard steps of a robot."));
    // In the middle it slides like a singer, at the end it jumps.
    let glide = b.span(pull, 0.09, 0.0);
    let glide = b.label(glide, "slide");
    let snapped = scale_steps(&mut b, note, glide);
    let sung = b.mix(note, snapped, pull);
    let sung = b.label(sung, "tuned note");
    let octave = b.knob(plain("octave", 0.0, -2.0, 2.0, "Moves the puppet's voice by whole octaves.").steps());
    let up = b.scale(octave, 12.0);
    let y = b.add(sung, up);
    let (low, high) = (b.konst(24.0), b.konst(96.0));
    let y = b.clamp(y, low, high);
    b.output("note", y);
    finish(b)
}

/// The nearest note of the chosen scale. One `quantize` for each scale would
/// be a wall of boxes; the scales people sing in are four.
fn scale_steps(b: &mut PatchBuilder, note: Sig, glide: Sig) -> Sig {
    let root = b.knob(key());
    let which = b.knob(choice("scale", 0, &SCALES, "Notes the puppet may land on while `tuning` is up."));
    let mut out = None;
    for (k, name) in SCALES.into_iter().enumerate() {
        let config = Config { text: Some(name.into()), ..Config::default() };
        let q = b.place(name, "quantize", config, wires! { "note": note, "root": root, "hold": 0.25, "glide": glide }).out("note");
        out = Some(match out {
            None => q,
            Some(before) => {
                let border = b.konst(k as f32 - 0.5);
                let past = b.gt(which, border);
                b.select(past, q, before)
            }
        });
    }
    out.unwrap_or(note)
}

const SCALES: [&str; 5] = ["chromatic", "major", "minor", "major pentatonic", "minor pentatonic"];

/// What drives the cords. Breath takes over from the voice: half way it is a
/// breathy voice, at the end a whisper.
fn lungs() -> Arc<Patch> {
    let mut b = PatchBuilder::new("lungs");
    let (voice, press, breath) = (b.input("voice"), b.input("press"), b.input("breath"));
    let air = b.knob(percent("breath", 0.25, "Air in the voice; all the way up only a whisper is left."));
    let effort = b.knob(swing("effort", 0.0, "How hard the puppet pushes: a lullaby at the left, a shout at the right."));
    let one = b.konst(1.0);
    let much = b.mul(air, air);
    let left = b.mul(much, air);
    let left = b.sub(one, left);
    let sung = b.mul(voice, left);
    let sung = b.label(sung, "swing");
    let lean = b.scale(effort, 0.5);
    let pressed = b.add(press, lean);
    let zero = b.konst(0.0);
    let pressed = b.clamp(pressed, zero, one);
    let pressed = b.label(pressed, "effort");
    let hiss = b.mul(voice, much);
    let hiss = b.scale(hiss, 0.7);
    let hiss = b.add(breath, hiss);
    let hiss = b.label(hiss, "air");
    b.output("voice", sung);
    b.output("press", pressed);
    b.output("breath", hiss);
    b.output("airy", air);
    finish(b)
}

/// Every movement measured from the resting mouth, made larger or smaller.
fn mouth() -> Arc<Patch> {
    let mut b = PatchBuilder::new("mouth");
    let amount = b.knob(
        plain("mouth", 1.1, 0.0, 2.0, "How far the mouth moves: a ventriloquist, as you do, or an opera singer.").unit(innards_engine::Unit::Percent),
    );
    let (low, high) = (b.konst(-0.1), b.konst(1.15));
    for (name, rest) in ["jaw", "tongue", "lips"].into_iter().zip(REST) {
        let x = b.input(name);
        let away = b.offset(x, -rest);
        let away = b.mul(away, amount);
        let y = b.offset(away, rest);
        let y = b.clamp(y, low, high);
        b.output(name, y);
    }
    finish(b)
}

#[rustfmt::skip]
fn puppet_presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("The other you", &["natural"], &[("singer", 0.0)]),
        p("Barroom bass", &["low", "man"], &[("singer", -0.8), ("octave", -1.0), ("effort", 0.2), ("growl", 0.12)]),
        p("Porcelain doll", &["high", "child"], &[("singer", 1.0), ("octave", 1.0), ("mouth", 0.75), ("breath", 0.2)]),
        p("Lady of the lake", &["breathy", "woman"], &[("singer", 0.5), ("breath", 0.5), ("effort", -0.6), ("tuning", 0.4)]),
        p("Ventriloquist", &["mumble", "special"], &[("singer", -0.3), ("mouth", 0.3), ("effort", 0.3)]),
        p("Opera on the balcony", &["big", "loud"], &[("singer", -0.6), ("mouth", 1.35), ("effort", 0.45), ("tuning", 0.5), ("breath", 0.0)]),
        p("Tin soldier", &["robot", "tuned"], &[("singer", 0.1), ("tuning", 1.0), ("scale", 2.0), ("breath", 0.0), ("effort", 0.4), ("mouth", 1.2)]),
        p("Thing under the bed", &["monster", "dark"], &[("singer", -1.0), ("octave", -1.0), ("growl", 0.8), ("breath", 0.35), ("effort", 0.3)]),
        p("Ghost in the attic", &["whisper", "special"], &[("singer", 0.4), ("breath", 1.0), ("mouth", 1.3)]),
        p("Gravel and honey", &["rough", "man"], &[("singer", -0.45), ("growl", 0.35), ("breath", 0.3), ("effort", 0.15)]),
        p("Big sister joins in", &["double", "blend"], &[("singer", 0.55), ("tuning", 0.7), ("mix", 0.5)]),
    ]
}

// ---- mouth wah -------------------------------------------------------------

fn wah() -> Arc<Patch> {
    let mut b = device("Mouth Wah", "voice", "Your mouth is the pedal: a voice on the side chain opens and closes filters on this track.", 0.05);
    let x = b.stereo_in();
    let side = b.side_in();
    let (own, other) = (b.mono(x), b.mono(side));
    let which = b.knob(sidechain());
    let voice = b.mix(own, other, which);
    let voice = b.label(voice, "voice");
    let ear = b.place("your mouth", "mimic", Config::default(), wires! {
        "in": voice, "learn": 1.0,
        "smooth": percent("smooth", 0.3, "Follows every syllable, or only drifts along."),
    });
    // The filters move when the sound that moves them arrives.
    let x = b.instep("sound in step", x, "mimic");
    let y = b.stage("filters", &filters(), x, &[ear.out("jaw"), ear.out("tongue"), ear.out("gate")]);
    let t = b.knob(mix(1.0));
    let y = b.blend("mix with dry", x, y, t);
    let y = b.stage("output", &parts::output(-2.0), y, &[]);
    b.stereo_out(y);
    b.section("Mouth", View::Voice, &["sidechain", "smooth", "range", "resonance"], Some("your mouth"));
    b.section("Output", View::Knobs, &["mix", "level"], None);
    finish(b)
}

/// Two band filters where the mouth has its first two resonances. While
/// nobody sings they stay where they were.
fn filters() -> Arc<Patch> {
    let mut b = PatchBuilder::new("filters");
    let x = b.stereo_in();
    let (jaw, tongue, gate) = (b.input("jaw"), b.input("tongue"), b.input("singing"));
    let range = b.knob(plain("range", 1.0, 0.0, 2.0, "How far the filters travel for a movement of the mouth.").unit(innards_engine::Unit::Percent));
    let q = b.knob(percent("resonance", 0.72, "From a gentle tilt to a whistle."));
    let q = b.span(q, 0.2, 0.95);
    let q = b.label(q, "ring");
    let mut y: Option<Stereo> = None;
    for (name, at, rest, low, octaves, gain) in [("jaw", jaw, REST[0], 250.0, 2.0, 1.6), ("tongue", tongue, REST[1], 600.0, 2.0, 1.3)] {
        let held = b.place(&format!("{name} stays"), "s&h", Config::default(), wires! { "in": at, "trig": gate }).out("track");
        let away = b.offset(held, -rest);
        let away = b.mul(away, range);
        let up = b.scale(away, octaves);
        let up = b.exp2(up);
        // Strings and saws get weaker upwards; an "ee" needs its highs.
        let gain = if name == "tongue" { b.scale(up, gain) } else { b.konst(gain) };
        let gain = b.label(gain, &format!("{name} loudness"));
        let hz = b.scale(up, low * f32::exp2(octaves * rest));
        let hz = b.label(hz, &format!("{name} in Hz"));
        let mut pass = |side: &str, x: Sig| {
            let f = b.place(&format!("{name} {side}"), "svf", Config::default(), wires! { "in": x, "cutoff": hz, "resonance": q });
            b.mul(f.out("band"), gain)
        };
        let part = Stereo { l: pass("left", x.l), r: pass("right", x.r) };
        y = Some(match y {
            Some(y) => b.plus(y, part),
            None => part,
        });
    }
    b.stereo_out(y.unwrap_or(x));
    finish(b)
}

#[rustfmt::skip]
fn wah_presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("Say it with strings", &["wah", "talking"], &[("sidechain", 1.0), ("smooth", 0.15)]),
        p("Slow chewing", &["wah", "slow"], &[("sidechain", 1.0), ("smooth", 0.8), ("resonance", 0.6)]),
        p("Overacting", &["wah", "extreme"], &[("sidechain", 1.0), ("smooth", 0.1), ("range", 1.7), ("resonance", 0.88), ("level", -2.0)]),
        p("Behind the hand", &["subtle"], &[("range", 0.6), ("resonance", 0.4), ("mix", 0.6)]),
    ]
}

#[cfg(test)]
mod tests {
    use innards_dsp::pitch::mimic::truth;
    use innards_dsp::singer::PRESETS;
    use innards_dsp::testkit::{peak, pitch, rms, spectrum};
    use innards_engine::{Clock, CompileOptions, Host};

    use super::*;

    const SR: f32 = 48_000.0;

    /// Run a track and its side chain through a device, delay taken out.
    fn through(d: &DeviceDef, preset: &str, knobs: &[(&str, f32)], track: &[f32], side: &[f32]) -> Vec<f32> {
        let p = (d.build)();
        let (host, mut engine) = Host::new(&p, CompileOptions::new(SR, 1), p.meta.voice.unwrap_or_default()).expect(d.id);
        let set = (d.presets)().into_iter().find(|p| p.name == preset).map(|p| p.params).unwrap_or_default();
        for (k, v) in set.iter().map(|(k, v)| (&**k, *v)).chain(knobs.iter().copied()) {
            assert!(host.set_param(k, v), "no knob `{k}`");
        }
        let late = host.latency();
        let at = |x: &[f32], i: usize| x.get(i).copied().unwrap_or(0.0);
        let mut out = Vec::new();
        for from in (0..track.len() + late).step_by(480) {
            let part = |x: &[f32]| (from..from + 480).map(|i| at(x, i)).collect::<Vec<_>>();
            let (x, s) = (part(track), part(side));
            let ins: Vec<&[f32]> = [&x, &x, &s, &s].into_iter().take(p.inputs.len()).map(Vec::as_slice).collect();
            let (mut l, mut r) = ([0.0; 480], [0.0; 480]);
            let clock = Clock { bpm: 120.0, beat: from as f64 / SR as f64 * 2.0, playing: true };
            engine.process(&clock, &ins, &[], &mut [&mut l, &mut r]);
            out.extend(l.iter().zip(&r).map(|(l, r)| 0.5 * (l + r)));
        }
        out.drain(..late);
        out.truncate(track.len());
        out
    }

    fn sung(who: &str, notes: &[(f64, f64, f32, &str)]) -> Vec<f32> {
        let who = PRESETS.iter().find(|p| p.name == who).expect("a singer");
        truth::sing(notes, who, &[("vibrato", 0.0), ("drift", 0.0), ("scoop", 0.0)], SR).audio
    }

    fn part(x: &[f32], from: f32, to: f32) -> &[f32] {
        &x[(from * SR) as usize..((to * SR) as usize).min(x.len())]
    }

    fn db(x: f32) -> f32 {
        20.0 * x.max(1e-9).log10()
    }

    fn cents(x: &[f32], note: f32) -> f32 {
        let hz = 440.0 * ((note - 69.0) / 12.0).exp2();
        1200.0 * (pitch(x, SR, 0.6 * hz, 1.7 * hz) / hz).log2()
    }

    const LINE: [(f64, f64, f32, &str); 5] =
        [(0.3, 0.6, 52.0, "moon"), (0.9, 0.6, 55.0, "light"), (1.5, 0.6, 57.0, "on"), (2.1, 0.6, 55.0, "the"), (2.7, 0.9, 52.0, "sea")];

    /// The check of all devices plays chords; this is what the presets do
    /// with a voice, close to the microphone or far away.
    #[test]
    fn every_puppet_is_as_loud_as_a_track_should_be() {
        let near = sung("Milo", &LINE);
        let far: Vec<f32> = near.iter().map(|x| 0.25 * x).collect();
        for p in puppet_presets() {
            let [a, b] = [&near, &far].map(|x| through(&PUPPET, p.name, &[], x, &[]));
            let level = |y: &[f32]| db(rms(part(y, 1.0, 3.6)));
            println!("{:22} {:5.1} dB, peak {:5.1}, from afar {:5.1}", p.name, level(&a), db(peak(&a)), level(&b));
            assert!((-25.0..-13.0).contains(&level(&a)), "{}: {:.1} dB", p.name, level(&a));
            assert!((level(&a) - level(&b)).abs() < 3.0 || p.name == "Big sister joins in", "{}: {:.1} dB from afar", p.name, level(&b));
            assert!(peak(&a) < 1.0, "{}: peak {}", p.name, peak(&a));
        }
    }

    #[test]
    fn the_puppet_hits_your_notes_or_better_ones() {
        // A quarter tone flat of G.
        let x = sung("Milo", &[(0.2, 1.4, 54.6, "ah")]);
        let sings = |knobs: &[(&str, f32)]| through(&PUPPET, "", knobs, &x, &[]);
        let held = |y: &[f32], note| cents(part(y, 0.8, 1.4), note);
        for (knobs, note) in [
            (&[][..], 54.6),
            (&[("octave", -1.0)], 42.6),
            (&[("octave", 1.0)], 66.6),
            (&[("tuning", 1.0)], 55.0),
            // The nearest note of C minor is below G flat.
            (&[("tuning", 1.0), ("scale", 4.0), ("key", 6.0)], 54.0),
        ] {
            let off = held(&sings(knobs), note);
            println!("{knobs:?}: {off:+.0} cents from {note}");
            assert!(off.abs() < 12.0, "{knobs:?}: {off} cents");
        }
    }

    #[test]
    fn the_puppet_is_silent_with_you() {
        let mut x = sung("Ada", &[(0.2, 0.8, 62.0, "ah")]);
        x.resize((3.0 * SR) as usize, 0.0);
        let y = through(&PUPPET, "", &[], &x, &[]);
        assert!(rms(part(&y, 0.5, 0.9)) > 0.02);
        assert!(peak(part(&y, 1.8, 3.0)) < 1e-3, "{}", peak(part(&y, 1.8, 3.0)));
    }

    /// Middle of a spectrum in Hz, the fall of a saw taken out.
    fn middle(x: &[f32]) -> f32 {
        let (bin, s) = spectrum(&x[..8192], SR);
        let (sum, all) = s.iter().enumerate().skip(4).fold((0.0, 0.0), |(m, n), (i, a)| {
            let (hz, power) = (i as f32 * bin, (a * i as f32).powi(2));
            (m + power * hz.log2(), n + power)
        });
        (sum / all).exp2()
    }

    #[test]
    fn a_mouth_opens_a_filter() {
        let voice = sung("Milo", &[(0.2, 0.8, 50.0, "ooh"), (1.2, 0.8, 50.0, "ee")]);
        let mut phase = 0.0;
        let saw: Vec<f32> = voice.iter().map(|_| { phase = (phase + 110.0 / SR) % 1.0; 0.4 * (phase - 0.5) }).collect();
        let y = through(&WAH, "", &[("sidechain", 1.0), ("smooth", 0.0)], &saw, &voice);
        let (ooh, ee) = (middle(part(&y, 0.6, 0.9)), middle(part(&y, 1.6, 1.9)));
        println!("ooh {ooh:.0} Hz, ee {ee:.0} Hz");
        assert!(ee > 1.3 * ooh, "{ooh} {ee}");
        for p in wah_presets() {
            let y = through(&WAH, p.name, &[], &saw, &voice);
            let louder = db(rms(part(&y, 0.3, 1.9))) - db(rms(part(&saw, 0.3, 1.9)));
            println!("{:22} {louder:+5.1} dB", p.name);
            assert!(louder.abs() < 8.0, "{}: {louder:+.1} dB", p.name);
        }
    }
}
