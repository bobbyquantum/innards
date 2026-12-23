//! lodger: the voice of the song, and the device to open.
//!
//! In front sings a tuned pop voice, taken over whole from the shelf. Behind
//! it runs a corridor (a delay of half a bar, say), and at its end lives
//! somebody else: a pair of saws on the note that was sung, whose mouth is a
//! vocoder that has only just heard the words. A lamp (an envelope follower)
//! lights up when the lodger speaks and opens the filter, and good manners
//! keep it quiet while the singer is singing. The knob `somebody home` says
//! how much of it reaches the street.

use std::sync::Arc;

use innards_dsp::Config;
use innards_dsp::singer::LOOK_AHEAD;
use innards_engine::{ParamSpec, Patch, PatchBuilder, Sig, Unit, View, VoiceMode};

type B = PatchBuilder;

fn pct(name: &str, default: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, 0.0, 1.0).unit(Unit::Percent).doc(doc)
}

pub fn patch() -> Arc<Patch> {
    let mut b = B::new("lodger");
    b.meta("voice", "A pop voice with somebody else living in it, who repeats every line from the far end of a corridor.", 0.9);
    b.voice_mode(VoiceMode::mono(0.0, false));

    let singer = innards_devices::patch("popvox").expect("a stock device");
    let voice = b.instance("the singer", &singer, &[]);
    let note = b.voice_note();
    let note = b.voice_sum(note);
    let note = b.label(note, "note sung");
    let far = b.instance("corridor", &corridor(), &[voice[0], voice[1], note]);
    let throat = b.instance("lodger's throat", &throat(), &[far[1]]);
    let words = b.instance("lodger's mouth", &mouth(), &[far[0], throat[0], throat[1]]);
    let lit = b.instance("lamp", &lamp(), &[words[0], words[1]]);
    let polite = b.instance("good manners", &manners(), &[voice[0], lit[0], lit[1]]);
    let door = b.knob(pct("somebody home", 0.3, "How much you hear of whoever lives in there: nobody, a mumble behind the wall, a duet."));
    let door = b.scale(door, 1.6);
    for (side, (v, l)) in ["left", "right"].into_iter().zip(voice.iter().zip(&polite)) {
        let l = b.mul(*l, door);
        let y = b.add(*v, l);
        b.output(side, y);
    }

    b.section("Singer", View::Voice, &["voice", "size", "breath", "effort", "human", "phrasing", "breaths", "word starts", "head voice", "diction", "touch"], Some("the singer/singer/throat"));
    b.section("Tuning", View::Pitch, &["key", "scale", "snap to", "retune", "throat"], Some("the singer/tuning/autotune"));
    b.section("Lodger", View::Bands, &["somebody home", "corridor", "octave up", "small talk"], Some("lodger's mouth/mouth"));
    b.section("Lamp", View::Filter, &["dusk", "lamp", "manners"], Some("lamp/left"));
    b.section("Backing", View::Knobs, &["harmonies", "voice 1", "voice 2", "octave", "double"], None);
    b.section("Tone", View::Eq, &["body", "presence", "air", "de-ess", "compress"], Some("the singer/body and presence/eq"));
    b.section("Echo", View::Space, &["echo", "throw", "echo time", "repeats", "plate", "level"], None);
    b.build()
}

/// The way to the lodger's room: words and tune arrive together, a few
/// beats late.
fn corridor() -> Arc<Patch> {
    let mut b = B::new("corridor");
    let (l, r, note) = (b.input("left"), b.input("right"), b.input("note"));
    let far = b.knob(ParamSpec::new("corridor", 2.0, 0.25, 4.0).unit(Unit::Beats).doc("How many beats it takes until the lodger has heard you and answers."));
    let (minute, tempo) = (b.konst(60.0), b.tempo());
    let beat = b.div(minute, tempo);
    let time = b.mul(far, beat);
    let most = b.konst(3.6);
    let time = b.min(time, most);
    let time = b.label(time, "seconds");
    let both = b.add(l, r);
    let mono = b.scale(both, 0.5);
    let words = b.kernel("words", "delay", Config::default(), &[("in", mono), ("time", time)]);
    // The singer sings a moment after the key is struck; so does this note.
    let later = b.offset(time, LOOK_AHEAD);
    let tune = b.kernel("tune", "delay", Config::default(), &[("in", note), ("time", later)]);
    b.output("words", words.first());
    b.output("tune", tune.first());
    b.build()
}

/// Two saws and a hollow pulse on the note that was sung.
fn throat() -> Arc<Patch> {
    let mut b = B::new("lodger's throat");
    let note = b.input("tune");
    let up = b.knob(ParamSpec::new("octave up", 1.0, -1.0, 2.0).steps().doc("How far above the singer the lodger answers, in octaves."));
    let from_a = b.offset(note, -69.0);
    let octaves = b.scale(from_a, 1.0 / 12.0);
    let octaves = b.add(octaves, up);
    let ratio = b.exp2(octaves);
    let hz = b.scale(ratio, 440.0);
    let hz = b.label(hz, "hz");
    let (saw, pulse, drift) = (b.konst(2.0), b.konst(3.0), b.konst(0.2));
    let narrow = b.konst(0.22);
    let half = b.scale(hz, 0.5);
    let core = b.kernel("hollow core", "osc", Config::default(), &[("hz", half), ("shape", pulse), ("width", narrow), ("drift", drift)]);
    let core = b.scale(core.first(), 0.35);
    for (side, off) in [("left", 0.996), ("right", 1.004)] {
        let f = b.scale(hz, off);
        let x = b.kernel(&format!("{side} saw"), "osc", Config::default(), &[("hz", f), ("shape", saw), ("drift", drift)]);
        let x = b.scale(x.first(), 0.5);
        let x = b.add(x, core);
        b.output(side, x);
    }
    b.build()
}

/// The saws speak the words that came down the corridor.
fn mouth() -> Arc<Patch> {
    let mut b = B::new("lodger's mouth");
    let (words, l, r) = (b.input("words"), b.input("left"), b.input("right"));
    let small = b.knob(ParamSpec::new("small talk", 3.0, -7.0, 9.0).unit(Unit::Semitones).doc("Size of the lodger: down is a giant in the cellar, up a mouse behind the wall."));
    let set = [("attack", 1.5), ("release", 28.0), ("tilt", 1.5), ("flatten", 0.6), ("noise", 0.5), ("sibilance", 0.25)].map(|(n, v)| (n, b.konst(v)));
    let mut ports: Vec<(&str, Sig)> = vec![("voice", words), ("carrier l", l), ("carrier r", r), ("formant", small)];
    ports.extend(set);
    // 40 bands: as clear as it gets.
    let k = b.kernel("mouth", "vocoder", Config { mode: 40, ..Default::default() }, &ports);
    b.output("left", k.out("left"));
    b.output("right", k.out("right"));
    b.build()
}

/// The louder the lodger speaks, the further the filter opens.
fn lamp() -> Arc<Patch> {
    let mut b = B::new("lamp");
    let x = [b.input("left"), b.input("right")];
    let dusk = b.knob(ParamSpec::new("dusk", 1400.0, 200.0, 12_000.0).log().unit(Unit::Hz).doc("How dark it is in there while nobody speaks."));
    let bright = b.knob(pct("lamp", 0.6, "How far the lodger's own voice turns up the light."));
    let both = b.add(x[0], x[1]);
    let (up, down) = (b.konst(0.01), b.konst(0.12));
    let seen = b.kernel("eye", "follow", Config::default(), &[("in", both), ("attack", up), ("release", down)]);
    let glow = b.scale(seen.out("env"), 14.0);
    let glow = b.mul(glow, bright);
    let most = b.konst(3.0);
    let glow = b.min(glow, most);
    let ratio = b.exp2(glow);
    let hz = b.mul(dusk, ratio);
    let (lo, hi) = (b.konst(100.0), b.konst(15_000.0));
    let hz = b.clamp(hz, lo, hi);
    let hz = b.label(hz, "light");
    let ring = b.konst(0.3);
    for (side, x) in ["left", "right"].into_iter().zip(x) {
        let y = b.kernel(side, "svf", Config::default(), &[("in", x), ("cutoff", hz), ("resonance", ring)]);
        b.output(side, y.out("low"));
    }
    b.build()
}

/// One does not talk while others sing.
fn manners() -> Arc<Patch> {
    let mut b = B::new("good manners");
    let singer = b.input("singer");
    let x = [b.input("left"), b.input("right")];
    let polite = b.knob(pct("manners", 0.6, "How far the lodger goes quiet while the singer sings."));
    let (up, down) = (b.konst(0.02), b.konst(0.25));
    let heard = b.kernel("ear", "follow", Config::default(), &[("in", singer), ("attack", up), ("release", down)]);
    let much = b.scale(heard.out("env"), 6.0);
    let one = b.konst(1.0);
    let much = b.min(much, one);
    let much = b.mul(much, polite);
    let less = b.scale(much, 0.9);
    let gain = b.sub(one, less);
    let gain = b.label(gain, "how loud");
    for (side, x) in ["left", "right"].into_iter().zip(x) {
        let y = b.mul(x, gain);
        b.output(side, y);
    }
    b.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::*;
    use innards_song::{RenderOptions, TrackKind, render};

    #[test]
    fn faceplate_is_complete() {
        let faults = innards_devices::check::structure(&patch(), &[]);
        assert!(faults.is_empty(), "{faults:?}");
    }

    /// Loudness of the lodger alone, 0.1 s steps: the voice with it minus
    /// the voice without.
    fn answer(home: f32) -> Vec<f32> {
        let sing = |home: f32| {
            let mut s = Composer::new("x", 120.0, "E", "major");
            let t = s.p.add_track("voice", TrackKind::Instrument, 0.9);
            let d = s.p.set_instrument(t, &patch());
            s.set(d, &[("voice", 1.0), ("somebody home", home), ("corridor", 3.0), ("echo", 0.0), ("plate", 0.0), ("human", 0.0)]);
            s.clip(t, 0.0, 2.0, "x", 2.0, crate::compose::lyrics("hello", "g#3:.5 b3:1").at(1.0));
            render(&s.finish(), &RenderOptions { helpers: 0, ..Default::default() }, |_| true).left
        };
        let (with, without) = (sing(home), sing(0.0));
        let diff: Vec<f32> = with.iter().zip(&without).map(|(a, b)| a - b).collect();
        diff.chunks(4800).map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt()).collect()
    }

    #[test]
    fn the_lodger_answers_from_down_the_corridor() {
        let heard = answer(1.0);
        // Sung from beat 1 to 2.5 at 120 bpm: 0.5 to 1.25 s. Three beats on: 2.0 to 2.75 s.
        let mean = |a: usize, b: usize| heard[a..b].iter().sum::<f32>() / (b - a) as f32;
        let (while_singing, reply) = (mean(4, 13), mean(20, 27));
        println!("while singing {while_singing:.4}, reply {reply:.4}");
        assert!(reply > 0.01 && reply > while_singing * 8.0, "{heard:?}");
    }
}
