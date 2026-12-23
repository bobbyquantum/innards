//! singer: one voice, from the lyric to a finished vocal.

use std::sync::Arc;

use innards_dsp::singer::{PRESETS, Preset as Person};
use innards_engine::{Patch, PatchBuilder, Unit, View, VoiceMode};

use super::parts::{self, *};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "singer", build: || build(Timing::Ahead), presets };

/// The same singer without look-ahead: consonants start with the key and the
/// vowel comes a moment later, but there is nothing to wait for.
pub const LIVE: DeviceDef = DeviceDef { id: "singer.live", build: || build(Timing::Live), presets };

/// Position of a voice in the `voice` knob.
fn voice(name: &str) -> f32 {
    PRESETS.iter().position(|p| p.name == name).unwrap_or_else(|| panic!("no voice called {name}")) as f32
}

fn build(timing: Timing) -> Arc<Patch> {
    let mut b = match timing {
        Timing::Ahead => device("Singer", "voice", "Sings the words written on its notes: one voice, finished like a record.", 0.94),
        Timing::Live => device("Singer live", "voice", "The singer for playing by hand: answers at once, with quicker consonants.", 0.90),
    };
    // Overlapping and touching notes reach the singer as one breath.
    b.voice_mode(VoiceMode::mono(0.0, false));

    let names: Vec<&str> = PRESETS.iter().map(|p| p.name).collect();
    let who = b.knob(choice("voice", 1, &names, "Who sings: Ada and Juno are altos, Wren a soprano, Milo a tenor, Rook a rough one, Bram a bass, Sprite a child."));
    let people: Vec<&'static Person> = PRESETS.iter().collect();
    let person = b.instance("who is singing", &parts::cast("who is singing", &people), &[who]);

    let take = take(timing);
    // Levels and presets were settled with a lead this loose. (These two were
    // left open at first, and read 1 by accident; 0 would be a steadier lead.)
    let (cents, looser) = (b.konst(1.0), b.konst(1.0));
    let (cents, looser) = (b.label(cents, "cents off"), b.label(looser, "looser"));
    let other = b.konst(0.0);
    let other = b.label(other, "somebody else");
    let ins: Vec<_> = person.iter().copied().chain([cents, looser, other]).collect();
    let lead = b.instance1("singer", &take, &ins);
    let lead = b.voice_sum(lead);
    let lead = b.label(lead, "lead");
    let sides = b.instance("double", &parts::double(&take), &person);
    let y = Stereo { l: b.add(lead, sides[0]), r: b.add(lead, sides[1]) };

    let y = b.stage("body and presence", &parts::tone(Tone { low_cut: 75.0, body: -1.0, presence: 2.5, air: 2.0, gain: 9.0 }), y, &[]);
    let y = b.stage("evenness", &parts::evenness(0.4), y, &[]);
    let y = b.stage("dynamics", &dynamics(), y, &[]);
    let y = b.stage("de-esser", &parts::de_esser(0.5), y, &[]);
    let y = b.stage("room", &parts::space(0.1, 0.35), y, &[]);
    let y = b.stage("output", &parts::output(3.5), y, &[]);
    b.stereo_out(y);

    b.section("Singer", View::Voice, &["voice", "size", "breath", "effort", "brightness", "growl"], Some("singer/throat"));
    b.section("Singing", View::Pitch, &["phrasing", "breaths", "word starts", "head voice", "vibrato", "vibrato speed", "vibrato delay", "slide", "looseness", "own expression", "diction", "touch"], Some("singer/throat"));
    b.section("Tone", View::Eq, &["body", "presence", "air", "de-ess"], Some("body and presence/eq"));
    b.section("Evenness", View::Reduction, &["compress", "dynamics"], Some("evenness/ride phrases"));
    b.section("Space", View::Space, &["double", "room", "room size"], None);
    b.section("Output", View::Knobs, &["level"], None);
    finish(b)
}

/// Louder and softer along the line, after the compressors, which would
/// undo it.
fn dynamics() -> Arc<Patch> {
    let mut b = PatchBuilder::new("dynamics");
    let x = b.stereo_in();
    let k = b.knob(db("dynamics", 0.0, -24.0, 12.0, "Louder and softer along the line: made for automation. Compression doesn't undo it."));
    let y = b.level("volume", x, k);
    b.stereo_out(y);
    finish(b)
}

/// One performance: the person's habits, bent by the knobs and by the
/// player's hands, then the throat itself.
fn take(timing: Timing) -> Arc<Patch> {
    let mut b = PatchBuilder::new("singer");
    let mut t = Traits::inputs(&mut b);
    let cents = b.input("cents off");
    let looser = b.input("looser");
    let other = b.input("somebody else");

    let k = b.knob(swing("size", 0.0, "Build of the singer: up is bigger and older, down smaller and younger."));
    t.lean(&mut b, "gender", k, -0.4);
    let k = b.knob(swing("breath", 0.0, "More or less air in the voice than this singer likes; all the way up is nearly a whisper."));
    t.lean(&mut b, "breath", k, 0.6);
    let k = b.knob(swing("effort", 0.0, "Down is soft and round, up is pushed to a shout."));
    t.lean(&mut b, "tension", k, 0.5);
    let press = b.voice_pressure();
    t.lean(&mut b, "tension", press, 0.4);
    let k = b.knob(swing("brightness", 0.0, "Dark to bright, in the voice itself."));
    t.lean(&mut b, "brightness", k, 0.7);
    let k = b.knob(percent("growl", 0.0, "Rasp and roughness on top of the singer's own."));
    t.lean(&mut b, "growl", k, 1.0);

    let k = b.knob(plain("vibrato", 1.0, 0.0, 3.0, "Depth of the vibrato: 100% is what this singer does; the mod wheel adds more.").unit(Unit::Percent));
    t.times(&mut b, "vibrato", k);
    let wheel = b.mod_wheel();
    t.lean(&mut b, "vibrato", wheel, 0.7);
    let k = b.knob(swing("vibrato speed", 0.0, "Slower or faster than natural."));
    t.lean(&mut b, "vibrato rate", k, 1.8);
    let k = b.knob(plain("vibrato delay", 1.0, 0.0, 3.0, "How long a note stays straight before the vibrato grows; 100% is this singer's habit.").unit(Unit::Percent));
    t.times(&mut b, "vibrato delay", k);
    let k = b.knob(swing("slide", 0.0, "Down hits every note dead on, up slides into notes from below."));
    t.lean(&mut b, "scoop", k, 0.65);
    let k = b.knob(swing("looseness", 0.0, "Down is a machine, up wanders in pitch and timing."));
    t.lean(&mut b, "drift", k, 0.6);
    t.lean(&mut b, "drift", looser, 1.0);
    let k = b.knob(percent("own expression", 1.0, "What the singer adds to the written notes: vibrato, slides and small errors. At 0% it follows the notes and the pitch bend exactly, for melodies taken from a recording."));
    t.times(&mut b, "vibrato", k);
    t.times(&mut b, "scoop", k);
    // A rest of it keeps the voice alive.
    let some = b.scale(k, 0.75);
    let some = b.offset(some, 0.25);
    t.times(&mut b, "drift", some);
    parts::habits(&mut b, &mut t, Some(k));

    let throat = parts::throat(&mut b, timing, &t, cents, 0.0, wires! { "other": other });
    b.output("voice", throat.out("out"));
    finish(b)
}

#[rustfmt::skip]
fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("milo, clear lead", &["tenor", "lead", "clear"], &[("voice", voice("Milo")), ("presence", 3.0), ("double", 0.12), ("level", -3.5)]),
        p("ada, by the lamp", &["alto", "soft", "close"], &[("voice", voice("Ada")), ("presence", 4.5), ("body", -1.5), ("air", 3.5), ("room", 0.08), ("level", -3.0)]),
        p("wren, first light", &["soprano", "airy", "pop"], &[("voice", voice("Wren")), ("presence", 4.0), ("air", 4.0), ("double", 0.2), ("room", 0.12), ("room size", 0.5), ("level", -3.0)]),
        p("bram, cellar door", &["bass", "deep", "warm"], &[("voice", voice("Bram")), ("body", -1.0), ("presence", 4.0), ("room", 0.12), ("level", -3.0)]),
        p("sprite, paper boat", &["child", "small", "bright"], &[("voice", voice("Sprite")), ("presence", 2.5), ("vibrato", 0.5), ("room", 0.12), ("level", -2.5)]),
        p("rook, gravel road", &["rough", "rock", "lead"], &[("voice", voice("Rook")), ("compress", 0.7), ("presence", 1.0), ("double", 0.15), ("level", -4.0)]),
        p("juno, top of the bill", &["alto", "belt", "lead"], &[("voice", voice("Juno")), ("compress", 0.65), ("presence", 0.5), ("double", 0.12), ("room", 0.14), ("room size", 0.5), ("level", -3.5)]),
        p("cradle song", &["soft", "lullaby", "close"], &[("voice", voice("Ada")), ("effort", -0.5), ("breath", 0.25), ("vibrato", 0.6), ("slide", 0.2), ("touch", 0.3), ("compress", 0.7), ("presence", 4.0), ("air", 4.5), ("body", 1.0), ("room", 0.05), ("level", -3.5)]),
        p("radio pop lead", &["pop", "lead", "dense"], &[("voice", voice("Juno")), ("looseness", -0.4), ("slide", -0.3), ("vibrato", 0.6), ("compress", 0.8), ("body", -3.0), ("presence", 2.0), ("air", 5.0), ("double", 0.4), ("de-ess", 0.7), ("level", -2.0)]),
        p("stadium shout", &["rock", "shout", "rough"], &[("voice", voice("Rook")), ("effort", 0.6), ("growl", 0.35), ("slide", 0.35), ("vibrato", 0.7), ("compress", 0.8), ("double", 0.35), ("room", 0.2), ("room size", 0.6), ("level", -3.5)]),
        p("almost a whisper", &["whisper", "breath", "close"], &[("voice", voice("Wren")), ("breath", 0.75), ("effort", -0.5), ("vibrato", 0.3), ("compress", 0.85), ("presence", 3.0), ("air", 3.0), ("room", 0.04), ("de-ess", 0.6), ("level", 1.0)]),
        p("chapel boy", &["choirboy", "pure", "church"], &[("voice", voice("Sprite")), ("size", 0.2), ("vibrato", 0.2), ("looseness", -0.5), ("slide", -0.6), ("breath", 0.05), ("room", 0.3), ("room size", 0.9), ("presence", 4.0), ("compress", 0.3), ("level", -2.0)]),
        p("ruler straight", &["robot", "tuned", "machine"], &[("voice", voice("Milo")), ("vibrato", 0.0), ("slide", -1.0), ("looseness", -1.0), ("phrasing", 0.0), ("breaths", 0.0), ("word starts", 0.0), ("compress", 0.85), ("body", -3.0), ("presence", 4.0), ("air", 4.0), ("double", 0.3), ("touch", 0.1), ("level", -4.0)]),
        p("old torch singer", &["jazz", "smoky", "slow"], &[("voice", voice("Ada")), ("size", 0.15), ("growl", 0.1), ("slide", 0.5), ("vibrato", 1.6), ("vibrato delay", 1.4), ("vibrato speed", -0.3), ("brightness", -0.2), ("body", 0.0), ("presence", 4.0), ("room", 0.18), ("room size", 0.45), ("level", -2.5)]),
        p("opera house", &["opera", "vibrato", "big"], &[("voice", voice("Bram")), ("size", -0.25), ("effort", 0.35), ("brightness", 0.2), ("vibrato", 2.0), ("vibrato delay", 0.3), ("slide", 0.2), ("compress", 0.25), ("room", 0.35), ("room size", 0.8), ("level", -1.0)]),
        p("one take, no edits", &["intimate", "expressive", "breath"], &[("voice", voice("Ada")), ("phrasing", 1.35), ("breaths", 1.5), ("head voice", 0.4), ("effort", -0.15), ("slide", 0.2), ("vibrato", 1.15), ("compress", 0.35), ("presence", 4.5), ("body", -0.5), ("air", 4.0), ("room", 0.1), ("room size", 0.35), ("level", -2.0)]),
        p("over the rooftops", &["soaring", "ballad", "lead"], &[("voice", voice("Milo")), ("phrasing", 1.25), ("breaths", 1.0), ("head voice", 0.35), ("effort", 0.15), ("vibrato", 1.3), ("vibrato delay", 0.8), ("compress", 0.45), ("presence", 3.0), ("air", 3.0), ("double", 0.15), ("room", 0.2), ("room size", 0.6), ("level", -3.0)]),
        p("many of me", &["double", "wide", "dreamy"], &[("voice", voice("Wren")), ("double", 0.85), ("looseness", 0.25), ("breath", 0.2), ("presence", 3.5), ("room", 0.25), ("room size", 0.65), ("level", -1.0)]),
    ]
}
