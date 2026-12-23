//! anatomy: a singer taken apart. Words move a mouth, cords buzz, a throat
//! shapes it, and every wire in between can be bent, or cut and given to
//! something else.

use std::sync::Arc;

use innards_dsp::Config;
use innards_dsp::singer::{PRESETS, Preset as Person};
use innards_engine::{Patch, PatchBuilder, Sig, Unit, View, VoiceMode};

use super::parts::{self, *};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "anatomy", build, presets };

fn build() -> Arc<Patch> {
    let mut b = device("Anatomy", "voice", "A singer taken apart: jaw, tongue, lips and vocal cords, each on its own wire.", 0.98);
    b.voice_mode(VoiceMode::mono(0.0, false));

    let names: Vec<&str> = PRESETS.iter().map(|p| p.name).collect();
    let who = b.knob(choice("voice", 1, &names, "Whose habits: vibrato, breath, effort and size of this singer."));
    let people: Vec<&'static Person> = PRESETS.iter().collect();
    let person = b.instance("who is singing", &parts::cast("who is singing", &people), &[who]);
    let t = |name: &str| person[TRAITS.iter().position(|t| *t == name).unwrap_or(0)];

    let size = b.knob(swing("size", 0.0, "Build of the singer: up is a giant, down a mouse."));
    let size = b.scale(size, -0.8);
    let size = b.add(t("gender"), size);
    let size = b.label(size, "size of the throat");

    let words = b.instance("words", &words(), &[
        t("tension"), size, t("vibrato"), t("vibrato rate"), t("vibrato delay"), t("drift"), t("scoop"),
        t("phrasing"), t("attack"), t("register"), t("breaths"),
    ]);
    let [note, voice, press, breath, jaw, tongue, lips, nose, shut, consonants, creak] = words[..] else {
        unreachable!("words has eleven outputs")
    };
    let mouth = b.instance("tongue, jaw and lips", &mouth(), &[jaw, tongue, lips, nose, shut, note, size]);
    let cords = b.instance("voice box", &voice_box(), &[note, voice, press, breath, creak, t("breath"), t("growl"), t("drift")]);
    let bright = b.knob(swing("brightness", 0.0, "Dark to bright, at the lips."));
    let bright = b.scale(bright, 0.7);
    let bright = b.add(t("brightness"), bright);
    let ring = t("ring");
    let throat = b.place("throat", "throat", Config::default(), wires! {
        "in": cords[0], "open": cords[1], "note": note,
        "jaw": mouth[0], "tongue": mouth[1], "lips": mouth[2], "nose": mouth[3], "shut": mouth[4], "focus": mouth[5],
        "consonants": consonants, "size": size, "ring": ring, "bright": bright,
    });
    let y = b.voice_sum(throat.first());
    let y = b.label(y, "voice");
    let sides = b.instance("double", &double(), &[y]);
    let y = Stereo::of(&sides);

    let y = b.stage("body and presence", &parts::tone(Tone { low_cut: 60.0, body: -1.0, presence: 2.5, air: 2.0, gain: 9.0 }), y, &[]);
    let y = b.stage("evenness", &parts::evenness(0.4), y, &[]);
    let y = b.stage("de-esser", &parts::de_esser(0.5), y, &[]);
    let y = b.stage("room", &parts::space(0.1, 0.35), y, &[]);
    let y = b.stage("output", &parts::output(3.5), y, &[]);
    b.stereo_out(y);

    b.section("Head", View::Voice, &["voice", "size", "vowel", "movement", "jaw", "tongue", "lips", "nose"], Some("throat"));
    b.section("Vocal cords", View::Scope, &["effort", "breath", "growl", "undertone", "reed", "reed wave"], Some("voice box/cords"));
    b.section("Chewing", View::Scope, &["chew", "sync", "rate", "cycle", "chew shape", "overtones"], Some("tongue, jaw and lips/chewing"));
    b.section("Singing", View::Knobs, &["phrasing", "breaths", "vibrato", "slide", "looseness", "diction", "touch"], None);
    b.section("Tone", View::Eq, &["brightness", "body", "presence", "air", "de-ess"], Some("body and presence/eq"));
    b.section("Space", View::Space, &["double", "room", "room size"], None);
    b.section("Output", View::Reduction, &["compress", "level"], Some("evenness/ride phrases"));
    finish(b)
}

/// Lyrics to movements.
fn words() -> Arc<Patch> {
    let mut b = PatchBuilder::new("words");
    let [tension, size, depth, rate, delay, drift, scoop] =
        ["tension", "size", "vibrato", "vibrato rate", "vibrato delay", "drift", "scoop"].map(|n| b.input(n));
    let [phrasing, attack, register, breaths] = ["phrasing", "attack", "register", "breaths"].map(|n| b.input(n));
    let effort = b.knob(swing("effort", 0.0, "Down is soft and round, up is pushed to a shout."));
    let effort = b.scale(effort, 0.5);
    let press = b.voice_pressure();
    let press = b.scale(press, 0.4);
    let tension = b.sum(&[tension, effort, press]);
    let k = b.knob(plain("vibrato", 1.0, 0.0, 3.0, "Depth of the vibrato; 100% is what this singer does.").unit(Unit::Percent));
    let depth = b.mul(depth, k);
    let k = b.knob(swing("slide", 0.0, "Down hits every note dead on, up slides into notes from below."));
    let k = b.scale(k, 0.65);
    let scoop = b.add(scoop, k);
    let k = b.knob(swing("looseness", 0.0, "Down is a machine, up wanders in pitch and timing."));
    let k = b.scale(k, 0.6);
    let drift = b.add(drift, k);
    let hundred = |name: &str, most: f32, doc: &str| plain(name, 1.0, 0.0, most, doc).unit(Unit::Percent);
    let k = b.knob(hundred("phrasing", 1.4, "What this singer does unasked: lines that swell and sink, small words in passing, held notes that open up and let go."));
    let phrasing = b.mul(phrasing, k);
    let k = b.knob(hundred("breaths", 2.0, "Breath drawn before a line, where the notes leave time for it."));
    let breaths = b.mul(breaths, k);
    let quick = parts::diction(&mut b, 0.0);
    let hard = parts::touch(&mut b, 0.7);
    let (note, gate, trig, syllable) = (b.voice_note(), b.voice_gate(), b.voice_trigger(), b.voice_syllable());
    let k = b.place("words", "words", Timing::Ahead.config(), wires! {
        "note": note, "gate": gate, "trig": trig, "syllable": syllable, "velocity": hard,
        "vibrato": depth, "vibrato rate": rate, "vibrato delay": delay, "tension": tension, "gender": size,
        "consonants": quick, "drift": drift, "scoop": scoop,
        "phrasing": phrasing, "attack": attack, "register": register, "breaths": breaths,
        "mouth": plain("vowel", 3.0, 0.0, 5.0, "What notes without words sing: 0 mm, 1 ooh, 2 oh, 3 ah, 4 eh, 5 ee."),
    });
    for name in ["note", "voice", "press", "breath", "jaw", "tongue", "lips", "nose", "shut", "consonants", "creak"] {
        b.output(name, k.out(name));
    }
    finish(b)
}

/// Where the words want the mouth, and what becomes of that.
fn mouth() -> Arc<Patch> {
    let mut b = PatchBuilder::new("tongue, jaw and lips");
    let [jaw, tongue, lips, nose, shut, note, size] = ["jaw", "tongue", "lips", "nose", "shut", "note", "size"].map(|n| b.input(n));
    let movement = b.knob(plain("movement", 1.0, 0.0, 2.0, "How far the mouth moves for each sound: 0 mumbles, 100% is clear, 200% chews the scenery.").unit(Unit::Percent));
    let chewing = b.instance("chewing", &chewing(), &[]);
    let wheel = b.mod_wheel();
    // Each part moves around where it rests.
    let k_jaw = b.knob(swing("jaw", 0.0, "Closes or opens the mouth beyond what the words ask for."));
    let k_tongue = b.knob(swing("tongue", 0.0, "Pulls the tongue back or pushes it forward; the mod wheel does it, too."));
    let k_lips = b.knob(swing("lips", 0.0, "Purses the lips or spreads them to a grin."));
    let k_tongue = b.add(k_tongue, wheel);
    let jaw = bend(&mut b, jaw, 0.45, movement, k_jaw, chewing[0], 0.22, "bent jaw");
    let tongue = bend(&mut b, tongue, 0.62, movement, k_tongue, chewing[1], 0.38, "bent tongue");
    let lips = bend(&mut b, lips, 0.62, movement, k_lips, chewing[0], 0.1, "bent lips");

    let locked = b.instance("find an overtone", &overtone(), &[tongue, note, size]);
    let amount = b.knob(percent("overtones", 0.0, "Overtone singing: the tongue snaps to the overtones of the note and one of them starts to whistle. Move it with `tongue` or the wheel."));
    // A tongue half way to an overtone whistles on none: it is there when
    // the knob is half up, and the rest makes it louder.
    let one = b.konst(1.0);
    let near = b.scale(amount, 2.0);
    let near = b.min(near, one);
    let tongue = b.mix(tongue, locked[0], near);
    let through = b.knob(percent("nose", 0.0, "Sings through the nose, as with a cold."));
    let nose = b.max(nose, through);
    for (name, x) in [("jaw", jaw), ("tongue", tongue), ("lips", lips), ("nose", nose), ("shut", shut), ("focus", amount)] {
        b.output(name, x);
    }
    finish(b)
}

/// rest + (x − rest)·movement + 0.6·knob + by·chewing
#[expect(clippy::too_many_arguments, reason = "one wire each")]
fn bend(b: &mut PatchBuilder, x: Sig, rest: f32, movement: Sig, knob: Sig, chewing: Sig, by: f32, name: &str) -> Sig {
    let far = b.offset(x, -rest);
    let far = b.mul(far, movement);
    let set = b.scale(knob, 0.6);
    let chewed = b.scale(chewing, by);
    let y = b.sum(&[far, set, chewed]);
    let y = b.offset(y, rest);
    b.label(y, name)
}

/// A jaw and a tongue that move by themselves, in time with the song.
fn chewing() -> Arc<Patch> {
    let mut b = PatchBuilder::new("chewing");
    let shape = b.knob(plain("chew shape", 0.0, 0.0, 6.0, "0 smooth, 1 even, 2 opening, 3 on and off, 4 closing, 5 random steps, 6 wandering."));
    let apart = b.konst(0.5);
    let apart = b.label(apart, "tongue behind the jaw");
    let two = b.instance("rhythm", &twin_lfo(hz("rate", 3.0, 0.05, 14.0, "Speed of the chewing while sync is off."), true, 5), &[shape, apart]);
    let depth = b.knob(percent("chew", 0.0, "Jaw and tongue move by themselves: from a slow wah to a talking wobble."));
    let (jaw, tongue) = (b.mul(two[0], depth), b.mul(two[1], depth));
    b.output("jaw", jaw);
    b.output("tongue", tongue);
    finish(b)
}

/// The tongue position whose resonance sits on the nearest overtone.
fn overtone() -> Arc<Patch> {
    let mut b = PatchBuilder::new("find an overtone");
    let (tongue, note, size) = (b.input("tongue"), b.input("note"), b.input("size"));
    // log2 Hz of the second resonance: 600 Hz at 0, two octaves up at 1,
    // higher in a smaller throat.
    let wide = b.scale(tongue, 2.0);
    let small = b.scale(size, 0.225);
    let at = b.add(wide, small);
    let base = 600f32.log2() + 0.5 * 0.225;
    let at = b.offset(at, base);
    let at = b.label(at, "resonance in octaves");
    let key = b.offset(note, -69.0);
    let key = b.scale(key, 1.0 / 12.0);
    let key = b.offset(key, 440f32.log2());
    let key = b.label(key, "note in octaves");
    let above = b.sub(at, key);
    let ratio = b.exp2(above);
    let near = b.offset(ratio, 0.5);
    let number = b.floor(near);
    let one = b.konst(1.0);
    let number = b.max(number, one);
    let number = b.label(number, "overtone number");
    let above = b.log2(number);
    let at = b.add(key, above);
    let at = b.sub(at, small);
    let at = b.offset(at, -base);
    let tongue = b.scale(at, 0.5);
    b.output("tongue", tongue);
    b.output("number", number);
    finish(b)
}

/// What buzzes: vocal cords, a second pair an octave below, or a synth.
fn voice_box() -> Arc<Patch> {
    let mut b = PatchBuilder::new("voice box");
    let [note, voice, press, breath, creak, airy, growl, drift] = ["note", "voice", "press", "breath", "creak", "airy", "growl", "drift"].map(|n| b.input(n));
    let k = b.knob(swing("breath", 0.0, "More or less air in the voice; all the way up is nearly a whisper."));
    let k = b.scale(k, 0.6);
    let airy = b.add(airy, k);
    let k = b.knob(percent("growl", 0.0, "Rasp and roughness on top of the singer's own."));
    let growl = b.add(growl, k);
    let cords = b.place("cords", "cords", Config::default(), wires! {
        "note": note, "voice": voice, "press": press, "breath": breath, "airy": airy, "growl": growl, "unrest": drift, "creak": creak,
    });

    let under = b.knob(percent("undertone", 0.0, "The false cords join in, an octave below: throat singing, monsters."));
    let low = b.offset(note, -12.0);
    let low = b.label(low, "an octave below");
    let low_voice = b.mul(voice, under);
    let low_press = b.offset(press, 0.15);
    let second = b.place("false cords", "cords", Config::default(), wires! {
        "note": low, "voice": low_voice, "press": low_press, "breath": 0.0, "airy": 0.05, "growl": 0.15, "unrest": 0.35,
    });
    let buzz = b.add(cords.out("out"), second.out("out"));

    // Something else in their place, as loud as they are.
    let octaves = b.offset(note, -69.0);
    let octaves = b.scale(octaves, 1.0 / 12.0);
    let ratio = b.exp2(octaves);
    let pitch = b.scale(ratio, 440.0);
    let pitch = b.label(pitch, "note to Hz");
    let wave = b.knob(plain("reed wave", 2.0, 0.0, 3.0, "Wave of the synth: 0 sine, 1 triangle, 2 saw, 3 pulse."));
    let saws = b.place("reed", "osc", Config::default(), wires! { "hz": pitch, "shape": wave, "width": 0.3, "drift": 0.1 });
    let half = b.scale(pitch, 1.004);
    let more = b.place("second reed", "osc", Config::default(), wires! { "hz": half, "shape": wave, "width": 0.4, "drift": 0.2 });
    let reeds = b.add(saws.first(), more.first());
    let reeds = b.mul(reeds, voice);
    let reeds = b.scale(reeds, 0.09);
    let reed = b.knob(percent("reed", 0.0, "Swaps the vocal cords for a synth: a machine with a human mouth."));
    let y = b.mix(buzz, reeds, reed);
    b.output("buzz", y);
    b.output("open", cords.out("open"));
    finish(b)
}

/// Once in the middle, and as much as wanted left and right of it.
fn double() -> Arc<Patch> {
    let mut b = PatchBuilder::new("double");
    let x = b.input("in");
    let sides = b.instance("both sides", &parts::both_sides(), &[x]);
    let amount = b.knob(percent("double", 0.0, "The voice a second time, left and right of itself."));
    let (l, r) = (b.mul(sides[0], amount), b.mul(sides[1], amount));
    let y = Stereo { l: b.add(x, l), r: b.add(x, r) };
    b.stereo_out(y);
    finish(b)
}

/// Position of a voice in the `voice` knob.
fn voice(name: &str) -> f32 {
    PRESETS.iter().position(|p| p.name == name).unwrap_or_else(|| panic!("no voice called {name}")) as f32
}

#[rustfmt::skip]
fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("taken apart, still singing", &["clear", "lead", "natural"], &[("voice", voice("Milo")), ("presence", 3.0), ("level", -3.5)]),
        p("grass between the teeth", &["overtone", "drone", "low"], &[("voice", voice("Bram")), ("vowel", 2.0), ("overtones", 1.0), ("effort", 0.5), ("undertone", 0.25), ("jaw", -0.5), ("vibrato", 0.0), ("looseness", -0.7), ("room", 0.3), ("room size", 0.8), ("level", -6.0)]),
        p("under the stairs", &["monster", "growl", "dark"], &[("voice", voice("Rook")), ("size", 0.8), ("undertone", 0.8), ("growl", 0.5), ("breath", 0.2), ("movement", 1.3), ("room", 0.2), ("room size", 0.55), ("level", -5.0)]),
        p("a word with the machine", &["robot", "saw", "talking"], &[("voice", voice("Milo")), ("reed", 1.0), ("vibrato", 0.0), ("phrasing", 0.0), ("breaths", 0.0), ("slide", -1.0), ("looseness", -1.0), ("movement", 1.3), ("double", 0.4), ("level", -3.0)]),
        p("yoi yoi yoi", &["wobble", "bass", "wordless"], &[("voice", voice("Bram")), ("breaths", 0.0), ("reed", 0.85), ("chew", 0.9), ("cycle", 5.0), ("undertone", 0.4), ("vibrato", 0.0), ("slide", -0.6), ("effort", 0.4), ("body", 1.0), ("room", 0.03), ("level", -4.5)]),
        p("toffee", &["exaggerated", "funny", "lead"], &[("voice", voice("Juno")), ("movement", 1.35), ("slide", 0.6), ("diction", 0.4), ("compress", 0.7), ("level", -4.5)]),
        p("not moving his lips", &["ventriloquist", "mumble", "small"], &[("voice", voice("Milo")), ("size", -0.35), ("movement", 0.68), ("jaw", -0.2), ("nose", 0.15), ("level", -2.0)]),
        p("head cold", &["nose", "funny", "talking"], &[("voice", voice("Ada")), ("nose", 0.85), ("movement", 0.8), ("breath", 0.2), ("level", -2.5)]),
        p("mouse in the choir", &["tiny", "high", "cute"], &[("voice", voice("Sprite")), ("size", -0.5), ("lips", 0.3), ("vibrato", 1.8), ("room", 0.2), ("level", -3.0)]),
        p("wind through a keyhole", &["whisper", "breath", "pad"], &[("voice", voice("Wren")), ("breath", 1.0), ("effort", -0.8), ("overtones", 0.7), ("chew", 0.25), ("cycle", 1.0), ("chew shape", 6.0), ("double", 0.7), ("room", 0.45), ("room size", 0.9), ("level", -1.0)]),
        p("elastic uncle", &["slide", "strange", "lead"], &[("voice", voice("Rook")), ("slide", 1.0), ("chew", 0.35), ("sync", 0.0), ("rate", 0.7), ("movement", 1.5), ("lips", -0.4), ("vibrato", 2.0), ("level", -3.5)]),
        p("sine with an opinion", &["hollow", "soft", "electronic"], &[("voice", voice("Ada")), ("breaths", 0.0), ("reed", 1.0), ("reed wave", 1.0), ("brightness", 0.5), ("vibrato", 1.5), ("double", 0.3), ("room", 0.25), ("room size", 0.6), ("level", 1.0)]),
        p("chattering pipes", &["rhythm", "steps", "organ"], &[("voice", voice("Juno")), ("breaths", 0.0), ("reed", 0.6), ("reed wave", 3.0), ("chew", 0.7), ("chew shape", 5.0), ("cycle", 6.0), ("vibrato", 0.0), ("double", 0.5), ("compress", 0.6), ("room", 0.15), ("level", -5.0)]),
    ]
}
