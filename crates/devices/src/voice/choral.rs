//! choral: a section or a whole choir. Every key is a part, every part is
//! sung by several people who are not quite together.

use std::sync::Arc;

use innards_dsp::Config;
use innards_dsp::singer::{CHOIR, LOOK_AHEAD, Preset as Person};
use innards_engine::{Patch, PatchBuilder, Sig, View, VoiceMode};

use super::parts::{self, *};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "choral", build, presets };

/// Two singers per part, enough parts for chords to overlap.
/// From chord to chord every part stays with its singers (`legato`), who can
/// then sing the words through.
const PAIRS: VoiceMode = VoiceMode { voices: 10, unison: 2, detune: 9.0, glide: 0.0, legato: true };

fn build() -> Arc<Patch> {
    let mut b = device("Choir", "voice", "A choir that sings chords: words from the notes, or oohs and aahs from a knob.", 0.86);
    b.voice_mode(PAIRS);

    let who = b.instance1("which section", &which_section(), &[]);
    let people: Vec<&'static Person> = CHOIR.iter().collect();
    let person = b.instance("sections", &parts::cast("sections", &people), &[who]);
    let swell = b.instance("swell", &swell(), &[]);
    let ins: Vec<Sig> = person.into_iter().chain(swell).collect();
    let voice = b.instance1("singer", &chorister(), &ins);
    let position = b.instance1("stage plan", &stage_plan(), &[]);
    let y = Stereo::of(&b.instance("place on stage", &parts::placed(), &[voice, position]));
    let y = parts::collect(&mut b, y);
    let y = b.stage("body and presence", &parts::tone(Tone { low_cut: 80.0, body: -1.0, presence: 3.0, air: 1.0, gain: 6.0 }), y, &[]);
    let y = b.stage("de-esser", &parts::de_esser(0.4), y, &[]);
    let y = b.stage("crowd", &crowd(), y, &[]);
    let y = b.stage("hall", &hall(), y, &[]);
    let y = b.stage("output", &parts::output(-6.0), y, &[]);
    b.stereo_out(y);

    b.section("Choir", View::Voice, &["section", "vowel", "size", "breath", "effort", "diction"], Some("singer/throat"));
    b.section("Together", View::Knobs, &["strangers", "phrasing", "breaths", "word starts", "head voice", "vibrato", "looseness", "crowd", "spread"], None);
    b.section("Swell", View::Knobs, &["swell", "opening", "touch"], Some("swell"));
    b.section("Tone", View::Eq, &["body", "presence", "air", "de-ess"], Some("body and presence/eq"));
    b.section("Hall", View::Space, &["hall", "hall length"], Some("hall/hall reverb"));
    b.section("Output", View::Knobs, &["level"], None);
    finish(b)
}

/// Sopranos, altos, tenors or basses: chosen by hand or by how high the
/// note is.
fn which_section() -> Arc<Patch> {
    let mut b = PatchBuilder::new("which section");
    let names = ["by range", "sopranos", "altos", "tenors", "basses"];
    let chosen = b.knob(choice("section", 0, &names, "Who sings: by range gives every note to the section it suits."));
    let note = b.voice_note();
    let mut fits = b.konst(3.0);
    for (from, section) in [(50.5, 2.0), (57.5, 1.0), (64.5, 0.0)] {
        let from = b.konst(from);
        let higher = b.gt(note, from);
        let section = b.konst(section);
        fits = b.select(higher, section, fits);
    }
    let fits = b.label(fits, "by range");
    let half = b.konst(0.5);
    let by_hand = b.gt(chosen, half);
    let index = b.offset(chosen, -1.0);
    let who = b.select(by_hand, index, fits);
    b.output("who", who);
    finish(b)
}

/// 0 … 1 over the first seconds of each note.
fn swell() -> Arc<Patch> {
    let mut b = PatchBuilder::new("swell");
    let trig = b.voice_trigger();
    let time = b.knob(from_zero(seconds("swell", 0.0, 0.001, 8.0, "Seconds a chord takes to grow from nothing.")));
    // A square wave so slow that only its fade-in matters.
    let rise = b.place("fade in", "lfo", Config::default(), wires! {
        "hz": 0.01, "shape": 3.0, "trig": trig, "fade": time, "smooth": 0.0,
    });
    let rise = b.abs(rise.first());
    b.output("opening", rise);

    // The voice comes a look-ahead after the key, its consonants a little
    // before that. Without a swell nothing may touch them.
    let late = b.konst(LOOK_AHEAD - 0.1);
    let late = b.label(late, "singer's look-ahead");
    let later = b.place("in step", "delay", Config::default(), wires! { "in": rise, "time": late }).first();
    // Singers who carry on into the next chord step back before they grow
    // again; dropped at once, the note they still hold would click.
    let later = b.place("step back gently", "slew", Config::default(), wires! { "in": later, "up": 0.0, "down": 0.07, "curve": 0.0 }).first();
    let least = b.konst(0.01);
    let any = b.gt(time, least);
    let one = b.konst(1.0);
    let level = b.select(any, later, one);
    b.output("level", level);
    finish(b)
}

/// One singer in the ranks.
fn chorister() -> Arc<Patch> {
    let mut b = PatchBuilder::new("singer");
    let mut t = Traits::inputs(&mut b);
    let (opened, swell) = (b.input("opening"), b.input("swell"));

    // Nobody is like the neighbour.
    let (dice, seat) = (b.voice_random(), b.voice_unison());
    t.lean(&mut b, "gender", dice, 0.06);
    t.lean(&mut b, "gender", seat, 0.07);
    t.lean(&mut b, "vibrato rate", dice, 0.3);
    t.lean(&mut b, "breath", seat, 0.04);

    let k = b.knob(swing("size", 0.0, "Build of the singers: up is bigger and older, down is a children's choir."));
    t.lean(&mut b, "gender", k, -0.45);
    let k = b.knob(swing("breath", 0.0, "More or less air in the voices."));
    t.lean(&mut b, "breath", k, 0.6);
    let k = b.knob(swing("effort", 0.0, "Down is a hushed choir, up is full voice; the mod wheel does the same."));
    t.lean(&mut b, "tension", k, 0.5);
    let wheel = b.mod_wheel();
    t.lean(&mut b, "tension", wheel, 0.4);
    let press = b.voice_pressure();
    t.lean(&mut b, "tension", press, 0.3);
    let k = b.knob(plain("vibrato", 1.0, 0.0, 3.0, "Depth of everybody's own vibrato; none is a medieval choir.").unit(innards_engine::Unit::Percent));
    t.times(&mut b, "vibrato", k);
    let k = b.knob(swing("looseness", 0.0, "Down is drilled like one voice, up is a crowd that never starts together."));
    t.lean(&mut b, "drift", k, 0.6);

    parts::habits(&mut b, &mut t, None);
    let other = b.knob(percent("strangers", 0.6, "How different the singers are from each other: other mouths, other vibrato, other breath. At 0% they are siblings."));

    let vowel = b.knob(plain("vowel", 3.0, 0.0, 5.0, "What notes without words sing: 0 mm, 1 ooh, 2 oh, 3 ah, 4 eh, 5 ee, and every shade in between."));
    let opening = b.knob(percent("opening", 0.0, "Mouths start on a soft ooh and open to the vowel while the chord swells."));
    let closed = b.konst(1.0);
    let closed = b.label(closed, "ooh");
    let one = b.konst(1.0);
    let still = b.sub(one, opened);
    let still = b.mul(still, opening);
    let still = b.label(still, "still closed");
    let mouth = b.mix(vowel, closed, still);
    let mouth = b.label(mouth, "mouth");

    let off = b.scale(dice, 5.0);
    let off = b.label(off, "cents off");
    let throat = parts::throat(&mut b, Timing::Ahead, &t, off, 0.0, wires! { "mouth": mouth, "other": other });
    let y = b.mul(throat.out("out"), swell);
    b.output("voice", y);
    finish(b)
}

/// High parts to the left, low ones to the right, neighbours side by side.
fn stage_plan() -> Arc<Patch> {
    let mut b = PatchBuilder::new("stage plan");
    let spread = b.knob(percent("spread", 0.7, "How wide the choir stands."));
    let note = b.voice_note();
    let low = b.offset(note, -60.0);
    let part = b.scale(low, -1.0 / 26.0);
    let part = b.label(part, "place of the part");
    let (seat, dice) = (b.voice_unison(), b.voice_random());
    let (seat, dice) = (b.scale(seat, 0.5), b.scale(dice, 0.25));
    let at = b.sum(&[part, seat, dice]);
    let at = b.mul(at, spread);
    b.output("position", at);
    finish(b)
}

/// A few singers become many.
fn crowd() -> Arc<Patch> {
    let mut b = PatchBuilder::new("crowd");
    let x = b.stereo_in();
    let amount = b.knob(percent("crowd", 0.35, "More rows of singers behind the first."));
    let mix = b.scale(amount, 0.6);
    let y = b.effect("back rows", "chorus", x, wires! {
        "rate": 0.37, "depth": 0.42, "delay": 19.0, "voices": 7.0, "spread": 1.0, "warmth": 0.0, "tone": 12_000.0,
        "low cut": 150.0, "mix": mix,
    });
    b.stereo_out(y);
    finish(b)
}

fn hall() -> Arc<Patch> {
    let mut b = PatchBuilder::new("hall");
    let x = b.stereo_in();
    let y = b.effect("hall reverb", "hall", x, wires! {
        "decay": seconds("hall length", 2.4, 0.4, 12.0, "How long the hall rings after the last note."),
        "size": 0.55, "predelay": 0.02, "low cut": 140.0, "high cut": 9000.0, "damping": 0.5,
        "mix": percent("hall", 0.18, "From the front row to the last."),
    });
    b.stereo_out(y);
    finish(b)
}

#[rustfmt::skip]
fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("evensong", &["choir", "church", "ah"], &[("vowel", 3.0), ("hall", 0.38), ("hall length", 3.8)]),
        p("ooh behind the band", &["ooh", "soft", "backing"], &[("vowel", 1.0), ("effort", -0.3), ("swell", 0.25), ("hall", 0.25)]),
        p("humming bridge", &["hum", "mm", "quiet"], &[("vowel", 0.0), ("swell", 0.4), ("presence", 5.0), ("hall", 0.3), ("level", -1.0)]),
        p("dawn opens", &["swell", "film", "ooh-ah"], &[("vowel", 3.2), ("opening", 1.0), ("swell", 2.0), ("hall", 0.45), ("hall length", 5.0), ("crowd", 0.6)]),
        p("winter boys", &["children", "pure", "high"], &[("section", 1.0), ("size", -0.6), ("vibrato", 0.2), ("vowel", 2.6), ("looseness", -0.2), ("hall", 0.45), ("hall length", 4.5)]),
        p("monks at five", &["men", "low", "chant"], &[("section", 4.0), ("vibrato", 0.15), ("vowel", 2.0), ("looseness", -0.2), ("hall", 0.5), ("hall length", 6.0), ("spread", 0.4), ("level", -2.0)]),
        p("clap along", &["gospel", "full", "words"], &[("effort", 0.55), ("vibrato", 1.4), ("touch", 0.8), ("presence", 5.0), ("hall", 0.14), ("hall length", 1.4), ("crowd", 0.45)]),
        p("four round a microphone", &["quartet", "small", "dry"], &[("crowd", 0.0), ("looseness", -0.5), ("vibrato", 0.7), ("spread", 0.45), ("presence", 4.5), ("hall", 0.08), ("hall length", 0.9)]),
        p("whole stadium", &["crowd", "loud", "loose"], &[("crowd", 1.0), ("looseness", 0.7), ("effort", 0.6), ("vibrato", 0.3), ("spread", 1.0), ("hall", 0.3), ("hall length", 3.0), ("presence", 4.0)]),
        p("breath of glass", &["airy", "pad", "eh"], &[("vowel", 4.2), ("breath", 0.7), ("effort", -0.5), ("swell", 1.2), ("air", 5.0), ("hall", 0.45), ("hall length", 6.0)]),
        p("no vibrato please", &["early", "pure", "words"], &[("vibrato", 0.0), ("looseness", -0.3), ("effort", -0.1), ("vowel", 2.8), ("hall", 0.35), ("hall length", 3.2)]),
    ]
}
