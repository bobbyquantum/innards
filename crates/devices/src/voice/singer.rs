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
    let lead = b.instance1("singer", &take, &person);
    let lead = b.voice_sum(lead);
    let lead = b.label(lead, "lead");
    let sides = b.instance("double", &parts::double(&take), &person);
    let y = Stereo { l: b.add(lead, sides[0]), r: b.add(lead, sides[1]) };

    let y = b.stage("body and presence", &parts::tone(Tone { low_cut: 75.0, body: -1.0, presence: 2.5, air: 2.0, gain: 9.0 }), y, &[]);
    let y = b.stage("evenness", &parts::evenness(0.4), y, &[]);
    let y = b.stage("de-esser", &parts::de_esser(0.5), y, &[]);
    let y = b.stage("room", &parts::space(0.1, 0.35), y, &[]);
    let y = b.stage("output", &parts::output(3.5), y, &[]);
    b.stereo_out(y);

    b.section("Singer", View::Voice, &["voice", "size", "breath", "effort", "brightness", "growl"], Some("singer/throat"));
    b.section("Singing", View::Pitch, &["vibrato", "vibrato speed", "vibrato delay", "slide", "looseness", "diction", "touch"], Some("singer/throat"));
    b.section("Tone", View::Eq, &["body", "presence", "air", "de-ess"], Some("body and presence/eq"));
    b.section("Evenness", View::Reduction, &["compress"], Some("evenness/ride phrases"));
    b.section("Space", View::Space, &["double", "room", "room size"], None);
    b.section("Output", View::Knobs, &["level"], None);
    finish(b)
}

/// One performance: the person's habits, bent by the knobs and by the
/// player's hands, then the throat itself.
fn take(timing: Timing) -> Arc<Patch> {
    let mut b = PatchBuilder::new("singer");
    let mut t = Traits::inputs(&mut b);
    let cents = b.input("cents off");
    let looser = b.input("looser");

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

    let throat = parts::throat(&mut b, timing, &t, cents, vec![]);
    b.output("voice", throat.out("out"));
    finish(b)
}

fn presets() -> Vec<Preset> {
    vec![]
}
