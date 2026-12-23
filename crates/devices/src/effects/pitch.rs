//! Shifting pitch and bending spectra.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{Patch, PatchBuilder, Unit, View};

use super::parts::*;
use crate::Preset;

pub fn shift() -> Arc<Patch> {
    let mut b = device("Shift", "pitch", "Transposes anything, chords and drums included.", 0.68);
    let x = b.stereo_in();
    let coarse = b.knob(semitones("semitones", 7.0, -24.0, 24.0, "Whole steps of transposition.").steps());
    let fine = b.knob(plain("cents", 0.0, -100.0, 100.0, "Fine tuning.").unit(Unit::Cents));
    let fine = b.scale(fine, 0.01);
    let total = b.add(coarse, fine);
    let total = b.label(total, "total shift");
    let y = b.effect("shifter", "pitch.shift", x, wires! {
        "shift": total,
        "keep formants": percent("keep body", 0.5, "Chipmunk, or the same singer on another note."),
        "formant": semitones("body", 0.0, -12.0, 12.0, "Moves the body of the sound by itself."),
        "mix": 1.0,
    });
    let dry = b.instep("dry in step", x, "pitch.shift");
    let t = b.knob(mix(0.4));
    let y = b.blend_apart("mix with dry", dry, y, t);
    b.stereo_out(y);
    b.section("pitch", View::Scope, &["semitones", "cents"], Some("shifter"));
    b.section("body", View::Knobs, &["keep body", "body", "mix"], None);
    finish(b)
}

pub fn shift_presets() -> Vec<Preset> {
    vec![
        Preset::new("Fifth above", &["harmony"], &[]),
        Preset::new("Octave below", &["deep"], &[("semitones", -12.0), ("mix", 0.5)]),
        Preset::new("Octave shine", &["bright"], &[("semitones", 12.0), ("keep body", 0.3), ("mix", 0.25)]),
        Preset::new("Micro detune", &["wide", "thick"], &[("semitones", 0.0), ("cents", 11.0), ("keep body", 0.0), ("mix", 0.5)]),
        Preset::new("Chipmunk", &["special", "voice"], &[("semitones", 7.0), ("keep body", 0.0), ("mix", 1.0)]),
        Preset::new("Interview in the dark", &["special", "voice"], &[("semitones", -5.0), ("keep body", 0.0), ("body", -2.0), ("mix", 1.0)]),
    ]
}

pub fn octaver() -> Arc<Patch> {
    let mut b = device("Octaver", "pitch", "Adds octaves below for weight and above for shine, without delay.", 0.36);
    let x = b.stereo_in();
    // One octave generator for both sides keeps the added bass in the middle.
    let m = b.mono(x);
    let k = b.place("octaves", "octaver", Config::default(), wires! {
        "in": m, "dry": 0.0,
        "sub 1": percent("one down", 0.55, "Level one octave below."),
        "sub 2": percent("two down", 0.0, "Level two octaves below."),
        "up": percent("one up", 0.0, "Level one octave above; best on single notes."),
        "tone": hz("tone", 1200.0, 200.0, 8000.0, "Brightness of the low octaves."),
    });
    let g = b.knob(db("dry", -1.5, -60.0, 6.0, "Level of the original."));
    let dry = b.level("dry level", x, g);
    let y = b.plus(dry, Stereo::both(k.out("mix")));
    b.stereo_out(y);
    b.section("octaves", View::Scope, &["two down", "one down", "one up", "tone"], Some("octaves"));
    b.section("mix", View::Knobs, &["dry"], None);
    finish(b)
}

pub fn octaver_presets() -> Vec<Preset> {
    vec![
        Preset::new("Bass under the guitar", &["guitar"], &[("one down", 0.75), ("tone", 800.0)]),
        Preset::new("Basement", &["deep"], &[("one down", 0.6), ("two down", 0.5), ("tone", 500.0), ("dry", -4.0)]),
        Preset::new("Organ pipes", &["organ"], &[("one down", 0.55), ("one up", 0.5), ("tone", 5000.0), ("dry", -3.0)]),
        Preset::new("Only the sub", &["bass", "special"], &[("dry", -60.0), ("one down", 1.0), ("tone", 600.0)]),
        Preset::new("Twelve strings", &["bright"], &[("one down", 0.0), ("one up", 0.4)]),
    ]
}

/// One side: shifter with its output going round through a delay.
fn spiral() -> Arc<Patch> {
    let mut b = PatchBuilder::new("spiral");
    let x = b.input("in");
    let (shift, back, time) = (b.input("Hz"), b.input("feedback"), b.input("seconds"));
    let (last, fb) = b.feedback("z⁻¹");
    let again = b.mul(last, back);
    let y = b.add(x, again);
    let y = b.place("shifter", "freqshift", Config::default(), wires! { "in": y, "shift": shift }).out("up");
    let late = b.place("wait", "delay", Config::default(), wires! { "in": y, "time": time }).first();
    b.close(fb, late);
    b.output("out", y);
    finish(b)
}

pub fn freqshift() -> Arc<Patch> {
    let mut b = device("Freq Shift", "pitch", "Slides every partial by the same hertz: endless phasing, bells, metal.", 0.76);
    let x = b.stereo_in();
    let coarse = b.knob(plain("shift", 0.0, -1000.0, 1000.0, "Hertz added to every partial; harmony turns to metal.").unit(Unit::Hz));
    let fine = b.knob(plain("fine", 0.6, -10.0, 10.0, "A few hertz make a phaser that never stops rising.").unit(Unit::Hz));
    let total = b.add(coarse, fine);
    let total = b.label(total, "total Hz");
    let apart = b.knob(swing("opposite", 0.5, "Right side: same direction, standing still, or the other way."));
    let turn = b.scale(apart, -1.0);
    let right = b.mul(total, turn);
    let right = b.label(right, "right Hz");
    let back = b.knob(plain("feedback", 0.35, 0.0, 0.92, "Shifts what was already shifted: spirals.").unit(Unit::Percent));
    let time = b.knob(seconds("time", 0.004, 0.001, 0.5, "Length of the spiral: comb to echo."));
    let time_s = b.soften("glide", time, 0.08);
    let side = spiral();
    let y = Stereo {
        l: b.instance1("left spiral", &side, &[x.l, total, back, time_s]),
        r: b.instance1("right spiral", &side, &[x.r, right, back, time_s]),
    };
    let t = b.knob(mix(0.5));
    let y = b.blend_apart("mix with dry", x, y, t);
    b.stereo_out(y);
    b.section("shift", View::Scope, &["shift", "fine", "opposite"], Some("left spiral/shifter"));
    b.section("spiral", View::Knobs, &["feedback", "time", "mix"], None);
    finish(b)
}

pub fn freqshift_presets() -> Vec<Preset> {
    vec![
        Preset::new("Barber pole", &["phaser"], &[("fine", 0.4), ("feedback", 0.6)]),
        Preset::new("Slow stereo turn", &["wide", "gentle"], &[("fine", 0.15), ("opposite", 1.0), ("feedback", 0.0)]),
        Preset::new("Bell metal", &["metallic"], &[("shift", 180.0), ("feedback", 0.2), ("mix", 0.6)]),
        Preset::new("Falling echoes", &["echo", "special"], &[("shift", -40.0), ("time", 0.25), ("feedback", 0.7), ("opposite", -1.0), ("mix", 0.4)]),
        Preset::new("Drum into the cellar", &["drums"], &[("shift", -60.0), ("fine", 0.0), ("feedback", 0.0), ("opposite", -1.0), ("mix", 1.0)]),
        Preset::new("Alarm", &["special"], &[("shift", 420.0), ("feedback", 0.75), ("time", 0.09), ("mix", 0.3)]),
    ]
}

// ---- spectra -------------------------------------------------------------

/// Presses the pedal again at the start of every round.
fn pedal() -> Arc<Patch> {
    let mut b = PatchBuilder::new("pedal");
    let hold = b.knob(switch("freeze", false, "Holds this moment until you let go."));
    let every = b.knob(choice("catch every", 3, &["only by hand", "1/4", "1/2", "1 bar", "2 bars", "4 bars"], "Catches a new moment by itself."));
    let half = b.konst(0.5);
    let auto = b.gt(every, half);
    let beats = b.exp2(every);
    let beats = b.scale(beats, 0.5);
    let beats = b.label(beats, "beats per catch");
    // Listen for a short while after the downbeat, so that the new chord is
    // sounding, then catch it.
    let song = b.beat();
    let round = b.div(song, beats);
    let place = b.wrap(round);
    let place = b.mul(place, beats);
    let place = b.label(place, "beats into the round");
    let listen = b.konst(0.2);
    let listen = b.label(listen, "beats of listening");
    let caught = b.gt(place, listen);
    let caught = b.mul(caught, auto);
    let down = b.max(hold, caught);
    b.output("down", down);
    finish(b)
}

pub fn freeze() -> Arc<Patch> {
    let mut b = device("Freeze", "spectral", "A sustain pedal for any sound; catches a new chord every bar by itself.", 0.56);
    let x = b.stereo_in();
    let down = b.instance1("pedal", &pedal(), &[]);
    let held = b.effect("frozen moment", "spectral.freeze", x, wires! {
        "freeze": down, "dry": 0.0, "level": 1.0,
        "drift": percent("drift", 0.35, "Standing still, or slowly moving."),
    });
    let held = b.effect("tone", "eq8", held, wires! {
        "low cut": hz("low cut", 150.0, 20.0, 1000.0, "Keeps kick and bass out of the held sound."),
        "high cut": hz("high cut", 7000.0, 500.0, 20_000.0, "Darkens the held sound."),
    });
    let g = b.knob(db("held", -5.0, -40.0, 12.0, "Level of the held sound."));
    let held = b.level("held level", held, g);
    let g = b.knob(db("live", 0.0, -60.0, 6.0, "Level of the live sound."));
    let live = b.level("live level", x, g);
    let y = b.plus(live, held);
    b.stereo_out(y);
    b.section("pedal", View::Knobs, &["freeze", "catch every"], None);
    b.section("held sound", View::Spectrum, &["drift", "low cut", "high cut"], Some("tone"));
    b.section("mix", View::Knobs, &["held", "live"], None);
    finish(b)
}

pub fn freeze_presets() -> Vec<Preset> {
    vec![
        Preset::new("Chord under the chords", &["pad"], &[]),
        Preset::new("Pedal", &["live"], &[("catch every", 0.0), ("held", 0.0)]),
        Preset::new("Every four bars", &["slow", "ambient"], &[("catch every", 5.0), ("drift", 0.7), ("held", -3.0)]),
        Preset::new("Quarter snapshots", &["rhythmic"], &[("catch every", 1.0), ("drift", 0.0), ("held", -4.0), ("live", -6.0)]),
        Preset::new("Dark undertow", &["dark"], &[("high cut", 1200.0), ("low cut", 60.0), ("drift", 0.6), ("catch every", 4.0), ("held", 0.0)]),
    ]
}

pub fn blur() -> Arc<Patch> {
    let mut b = device("Blur", "spectral", "Smears every partial through time: a halo, a fog, a cloud.", 0.62);
    let x = b.stereo_in();
    let y = b.effect("blur", "spectral.blur", x, wires! {
        "time": from_zero(seconds("time", 0.6, 0.001, 8.0, "Seconds a partial takes to come and go.")),
        "spread": from_zero(hz("melt", 0.0, 1.0, 2000.0, "Tones bleed into their neighbours until only noise is left.")),
        "mix": 1.0,
    });
    let g = b.knob(db("smear level", 0.0, -12.0, 18.0, "Long and melted smears are quieter; lift them here."));
    let y = b.level("lift", y, g);
    let dry = b.instep("dry in step", x, "spectral.blur");
    let t = b.knob(mix(0.45));
    let y = b.blend_apart("mix with dry", dry, y, t);
    b.stereo_out(y);
    b.section("blur", View::Spectrum, &["time", "melt", "smear level", "mix"], Some("blur"));
    finish(b)
}

pub fn blur_presets() -> Vec<Preset> {
    vec![
        Preset::new("Soft edges", &["subtle"], &[("time", 0.25), ("mix", 0.35)]),
        Preset::new("Fog bank", &["ambient", "pad"], &[("time", 2.5), ("mix", 0.65)]),
        Preset::new("Endless", &["drone"], &[("time", 8.0), ("mix", 0.8), ("smear level", 11.0)]),
        Preset::new("Melted", &["texture"], &[("time", 0.8), ("melt", 180.0), ("mix", 0.7), ("smear level", 6.0)]),
        Preset::new("Wind from a song", &["noise", "special"], &[("time", 1.5), ("melt", 1500.0), ("mix", 1.0), ("smear level", 12.0)]),
    ]
}

pub fn denoise() -> Arc<Patch> {
    let mut b = device("Denoise", "spectral", "Takes hiss and hum out from under the music.", 0.46);
    let x = b.stereo_in();
    let y = b.effect("denoiser", "spectral.gate", x, wires! {
        "learn": switch("learn", false, "Hold while only the noise is playing."),
        "threshold": db("threshold", 9.0, -20.0, 40.0, "How far a partial must stand out from the noise to pass."),
        "reduction": db("reduction", 18.0, 0.0, 60.0, "How much the noise is turned down; less sounds more natural."),
        "release": plain("release", 90.0, 5.0, 1000.0, "Milliseconds until a partial fades; too short burbles.").log().unit(Unit::Millis),
    });
    let dry = b.instep("dry in step", x, "spectral.gate");
    let t = b.knob(mix(1.0));
    let y = b.blend("mix with dry", dry, y, t);
    b.stereo_out(y);
    b.section("noise", View::Bands, &["learn", "threshold", "reduction", "release", "mix"], Some("denoiser"));
    finish(b)
}

pub fn denoise_presets() -> Vec<Preset> {
    vec![
        Preset::new("Light touch", &["gentle"], &[("reduction", 9.0), ("release", 150.0)]),
        Preset::new("Clean speech", &["voice"], &[("reduction", 24.0), ("threshold", 12.0), ("release", 60.0)]),
        Preset::new("Dead silent", &["strong"], &[("reduction", 50.0), ("threshold", 14.0)]),
        Preset::new("Skeleton", &["special"], &[("threshold", 38.0), ("reduction", 60.0), ("release", 25.0)]),
    ]
}
