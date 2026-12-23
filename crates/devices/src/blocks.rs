//! Small open patches to build with: what nearly every synth needs and what
//! would otherwise be the same five maths parts each time. They are ordinary
//! patches, so whoever wonders how one works opens it.

use std::sync::{Arc, OnceLock};

use innards_dsp::Config;
use innards_engine::{Patch, PatchBuilder as P, Prim, VoiceMode};

/// From Hz to a dial that goes from 0 to 1, and back.
pub const TO_DIAL: &str = "frequency to dial";
pub const FROM_DIAL: &str = "dial to frequency";

/// Eight octaves up from 40 Hz: what the cutoff dial of a circuit covers.
const LOWEST: f32 = 40.0;
const OCTAVES: f32 = 8.0;

pub fn to_dial(hz: f32) -> f32 {
    ((hz.max(1.0) / LOWEST).log2() / OCTAVES).clamp(0.0, 1.0)
}
pub fn from_dial(x: f32) -> f32 {
    LOWEST * (x.clamp(0.0, 1.0) * OCTAVES).exp2()
}

pub struct Block {
    pub patch: Arc<Patch>,
    /// What to search for besides its name.
    pub also: &'static str,
    /// Values for inputs that aren't 0 when open.
    pub rest: &'static [(&'static str, f32)],
}

/// `meta.category` of the blocks.
pub const CATEGORY: &str = "block";

/// The block that turns keys into frequencies.
pub const PITCH: &str = "pitch";
/// The block that moves a frequency by octaves.
pub const SWEEP: &str = "sweep";
pub const MIXER: &str = "mixer";

pub fn all() -> &'static [Block] {
    static ALL: OnceLock<Vec<Block>> = OnceLock::new();
    ALL.get_or_init(|| {
        let b = |patch, also, rest| Block { patch, also, rest };
        vec![
            b(pitch(), "note to hz frequency tune tuning detune transpose keyboard key midi", &[]),
            b(sweep(), "modulate cutoff filter envelope amount octaves vibrato depth range", &[("hz", 800.0), ("octaves", 3.0)]),
            b(mixer(), "sum blend levels add", &[("level 1", 0.5), ("level 2", 0.5), ("level 3", 0.5), ("level 4", 0.5)]),
            b(amplifier(), "vca gain volume loudness velocity tremolo", &[("by", 1.0), ("level", 1.0)]),
            b(depth(), "modulation amount attenuator offset scale attenuverter", &[("depth", 1.0)]),
            b(panner(), "panning stereo position left right balance autopan", &[]),
            b(folder(), "wave folder wavefolder fold folding west coast shaper distortion", &[("drive", 2.0)]),
            b(ratchet(), "repeat retrigger roll stutter note repeat gate clock trigger", &[("per beat", 4.0), ("length", 0.5)]),
            b(beats(), "sync tempo synced time delay time dotted seconds", &[("beats", 0.75)]),
            b(frequency_to_dial(), "hz convert circuit cutoff", &[("hz", 800.0)]),
            b(dial_to_frequency(), "hz convert knob cutoff", &[("dial", 0.5)]),
            b(comb(), "resonator feedback delay karplus string flanger", &[("hz", 220.0), ("feedback", 0.9), ("damping", 6000.0)]),
        ]
    })
}

pub fn find(name: &str) -> Option<&'static Block> {
    all().iter().find(|b| b.patch.name == name)
}

fn done(mut b: P, blurb: &str) -> Arc<Patch> {
    b.meta(CATEGORY, blurb, 0.1);
    b.build()
}

fn pitch() -> Arc<Patch> {
    let mut b = P::new(PITCH);
    let (semis, cents) = (b.input("semitones"), b.input("cents"));
    let note = b.voice_note();
    let cents = b.scale(cents, 0.01);
    let note = b.sum(&[note, semis, cents]);
    let hz = b.instance1("to hz", &crate::synths::parts::to_hz(), &[note]);
    b.output("hz", hz);
    done(b, "The frequency of the key each voice plays, moved by semitones and cents.")
}

fn sweep() -> Arc<Patch> {
    let mut b = P::new(SWEEP);
    let (hz, by, octaves) = (b.input("hz"), b.input("by"), b.input("octaves"));
    let up = b.mul(by, octaves);
    let ratio = b.exp2(up);
    let out = b.mul(hz, ratio);
    let (lo, hi) = (b.konst(0.0), b.konst(20_000.0));
    let out = b.clamp(out, lo, hi);
    b.output("hz", out);
    done(b, "Moves a frequency by octaves: an envelope or LFO goes into “by”, how far it reaches is “octaves”.")
}

fn mixer() -> Arc<Patch> {
    let mut b = P::new(MIXER);
    let ins: Vec<_> = (1..=4).map(|i| b.input(&format!("in {i}"))).collect();
    let levels: Vec<_> = (1..=4).map(|i| b.input(&format!("level {i}"))).collect();
    let parts: Vec<_> = ins.into_iter().zip(levels).map(|(x, l)| b.mul(x, l)).collect();
    let out = b.sum(&parts);
    b.output("out", out);
    done(b, "Adds up to four sounds, each with its own level.")
}

fn amplifier() -> Arc<Patch> {
    let mut b = P::new("amplifier");
    let (x, by, level, touch) = (b.input("in"), b.input("by"), b.input("level"), b.input("touch"));
    let gain = b.mul(by, level);
    let hard = crate::synths::parts::touch(&mut b, touch);
    let gain = b.mul(gain, hard);
    let out = b.mul(x, gain);
    b.output("out", out);
    done(b, "Sets the loudness of a sound by an envelope. “touch” is how much harder keys are louder.")
}

/// The amplifier for a place without keys, such as an effect.
pub fn plain_amplifier() -> Arc<Patch> {
    let mut b = P::new("amplifier");
    let (x, by, level) = (b.input("in"), b.input("by"), b.input("level"));
    let gain = b.mul(by, level);
    let out = b.mul(x, gain);
    b.output("out", out);
    done(b, "Sets the loudness of a sound by an envelope, an LFO or another sound.")
}

fn depth() -> Arc<Patch> {
    let mut b = P::new("depth");
    let (value, by, depth) = (b.input("value"), b.input("by"), b.input("depth"));
    let move_ = b.mul(by, depth);
    let out = b.add(value, move_);
    b.output("out", out);
    done(b, "A value that something moves: value + by × depth.")
}

fn panner() -> Arc<Patch> {
    let mut b = P::new("pan");
    let (x, pan) = (b.input("in"), b.input("pan"));
    // A quarter turn from left to right, equally loud everywhere.
    let turn = b.scale(pan, 0.125);
    let turn = b.offset(turn, 0.125);
    let right = b.sin2pi(turn);
    let rest = b.offset(turn, 0.25);
    let left = b.sin2pi(rest);
    let (l, r) = (b.mul(x, left), b.mul(x, right));
    b.output("left", l);
    b.output("right", r);
    done(b, "Places a sound between left (−1) and right (1), equally loud everywhere.")
}

fn folder() -> Arc<Patch> {
    let mut b = P::new("wavefolder");
    let (x, drive, shift) = (b.input("in"), b.input("drive"), b.input("shift"));
    let up = b.mul(x, drive);
    let up = b.add(up, shift);
    let turn = b.scale(up, 0.25);
    let y = b.sin2pi(turn);
    let y = b.kernel("no offset", "dcblock", Config::default(), &[("in", y)]).first();
    b.output("out", y);
    done(b, "Folds a wave back whenever it gets too high: the more drive, the more overtones. Best with a sine or triangle.")
}

fn ratchet() -> Arc<Patch> {
    let mut b = P::new("ratchet");
    let (gate, rate, length) = (b.input("gate"), b.input("per beat"), b.input("length"));
    let beat = b.beat();
    let turn = b.mul(beat, rate);
    let phase = b.wrap(turn);
    let on = b.gt(length, phase);
    let held = b.mul(gate, on);
    let last = b.prim(Prim::Delay1, &[held]);
    let trig = b.gt(held, last);
    b.output("gate", held);
    b.output("trig", trig);
    done(b, "Repeats a held key in time with the song. Its gate and trigger go where the key's own would.")
}

fn beats() -> Arc<Patch> {
    let mut b = P::new("beats to seconds");
    let beats = b.input("beats");
    let tempo = b.tempo();
    let sixty = b.konst(60.0);
    let one = b.div(sixty, tempo);
    let out = b.mul(beats, one);
    b.output("seconds", out);
    done(b, "How long some beats last at the song's tempo: for the time of a delay. ¾ is a dotted eighth.")
}

fn frequency_to_dial() -> Arc<Patch> {
    let mut b = P::new(TO_DIAL);
    let hz = b.input("hz");
    let one = b.konst(1.0);
    let hz = b.max(hz, one);
    let up = b.log2(hz);
    let x = b.offset(up, -LOWEST.log2());
    let x = b.scale(x, 1.0 / OCTAVES);
    let zero = b.konst(0.0);
    let x = b.clamp(x, zero, one);
    b.output("dial", x);
    done(b, "Turns a frequency into the position of a dial from 0 to 1, for parts such as circuits that are set by hand.")
}

fn dial_to_frequency() -> Arc<Patch> {
    let mut b = P::new(FROM_DIAL);
    let x = b.input("dial");
    let (zero, one) = (b.konst(0.0), b.konst(1.0));
    let x = b.clamp(x, zero, one);
    let x = b.scale(x, OCTAVES);
    let ratio = b.exp2(x);
    let hz = b.scale(ratio, LOWEST);
    b.output("hz", hz);
    done(b, "Turns the position of a dial from 0 to 1 into a frequency from 40 Hz to 10 kHz.")
}

fn comb() -> Arc<Patch> {
    let mut b = P::new("tuned loop");
    let (x, hz, feedback, damping) = (b.input("in"), b.input("hz"), b.input("feedback"), b.input("damping"));
    let one = b.konst(1.0);
    let floor = b.konst(10.0);
    let hz = b.max(hz, floor);
    let time = b.div(one, hz);
    let (back, fb) = b.feedback("again");
    let lost = b.mul(back, feedback);
    let into = b.add(x, lost);
    let into = b.tanh(into);
    let late = b.kernel("line", "delay", Config::default(), &[("in", into), ("time", time)]).first();
    let zero = b.konst(0.0);
    let soft = b.kernel("damp", "svf", Config::default(), &[("in", late), ("cutoff", damping), ("resonance", zero)]).out("low");
    b.close(fb, soft);
    b.output("out", late);
    done(b, "A delay so short that its echoes sing a note. Feed it noise or a click; it can't run away.")
}

/// Where something of one's own begins: nothing but the outputs.
pub fn empty_instrument() -> Arc<Patch> {
    static ONE: OnceLock<Arc<Patch>> = OnceLock::new();
    ONE.get_or_init(|| bare("my instrument", false)).clone()
}

/// The same for an effect: what comes in goes out.
pub fn empty_effect() -> Arc<Patch> {
    static ONE: OnceLock<Arc<Patch>> = OnceLock::new();
    ONE.get_or_init(|| bare("my effect", true)).clone()
}

fn bare(name: &str, effect: bool) -> Arc<Patch> {
    let mut b = P::new(name);
    b.meta(if effect { "own" } else { "synth" }, "Wired from scratch.", 0.6);
    if effect {
        let (l, r) = (b.input("left"), b.input("right"));
        b.output("left", l);
        b.output("right", r);
    } else {
        b.voice_mode(VoiceMode::poly(8));
    }
    let mut p = Arc::unwrap_or_clone(b.build());
    if effect {
        for n in &mut p.nodes {
            let right = p.inputs.len() == 2 && n.label.ends_with("right");
            let out = n.label.starts_with("out");
            n.pos = Some([if out { 700.0 } else { 0.0 }, if right { 90.0 } else { 0.0 }]);
        }
    } else {
        p.add_output("left", [900.0, 0.0]);
        p.add_output("right", [900.0, 60.0]);
    }
    Arc::new(p)
}

#[cfg(test)]
mod tests {
    use innards_dsp::testkit::{pitch as heard, rms};
    use innards_engine::{Clock, CompileOptions, Engine, Event, Host, NodeKind, Port, Timed};

    use super::*;

    const SR: f32 = 48_000.0;

    /// A patch with the block in the middle, its open inputs as they rest.
    fn play(name: &str, out: &str, sum: bool, feed: impl Fn(&mut P, &str) -> Option<innards_engine::Sig>) -> Vec<f32> {
        let block = find(name).unwrap();
        let mut b = P::new("t");
        let ins: Vec<_> = block
            .patch
            .inputs
            .iter()
            .map(|i| feed(&mut b, i).unwrap_or_else(|| b.konst(block.rest.iter().find(|r| r.0 == i).map_or(0.0, |r| r.1))))
            .collect();
        let outs = b.instance("it", &block.patch, &ins);
        let k = block.patch.outputs.iter().position(|o| o == out).unwrap();
        let y = if sum { b.voice_sum(outs[k]) } else { outs[k] };
        b.output("out", y);
        let (_h, mut e): (Host, Engine) = Host::new(&b.build(), CompileOptions::new(SR, 1), VoiceMode::poly(1)).unwrap();
        let mut x = vec![0.0; 48_000];
        let on = [Timed { frame: 0, event: Event::on(69, 0.8) }];
        let clock = Clock { playing: true, ..Clock::default() };
        e.process(&clock, &[], &on, &mut [&mut x]);
        x
    }

    #[test]
    fn blocks_do_what_they_say() {
        let sine = |b: &mut P, hz: f32| {
            let hz = b.konst(hz);
            b.kernel("sine", "osc", Config::default(), &[("hz", hz)]).out("sine")
        };
        let hz = play("pitch", "hz", true, |b, i| (i == "semitones").then(|| b.konst(12.0)));
        assert!((hz[40_000] - 880.0).abs() < 0.5, "{}", hz[40_000]);
        let hz = play("sweep", "hz", false, |b, i| match i {
            "hz" => Some(b.konst(100.0)),
            "by" => Some(b.konst(1.0)),
            _ => None,
        });
        assert!((hz[100] - 800.0).abs() < 1.0);
        let x = play("frequency to dial", "dial", false, |b, i| (i == "hz").then(|| b.konst(640.0)));
        assert!((x[100] - 0.5).abs() < 1e-3 && (to_dial(640.0) - 0.5).abs() < 1e-5);
        let x = play("dial to frequency", "hz", false, |b, i| (i == "dial").then(|| b.konst(0.5)));
        assert!((x[100] - 640.0).abs() < 1.0 && (from_dial(0.5) - 640.0).abs() < 0.1);
        let x = play("mixer", "out", false, |b, i| i.starts_with("in").then(|| b.konst(0.25)));
        assert!((x[100] - 0.5).abs() < 1e-4);
        let x = play("amplifier", "out", true, |b, i| (i == "in").then(|| sine(b, 440.0)));
        assert!((rms(&x[4800..]) - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.02);
        for side in ["left", "right"] {
            let x = play("pan", side, false, |b, i| (i == "in").then(|| b.konst(1.0)));
            assert!((x[100] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3, "{side} {}", x[100]);
        }
        let soft = play("wavefolder", "out", false, |b, i| match i {
            "in" => Some(sine(b, 110.0)),
            "drive" => Some(b.konst(8.0)),
            _ => None,
        });
        assert!(soft.iter().all(|x| x.abs() < 2.1) && rms(&soft[9600..]) > 0.4);
        let bars = play("beats to seconds", "seconds", false, |b, i| (i == "beats").then(|| b.konst(1.0)));
        assert!((bars[100] - 0.5).abs() < 0.01, "{}", bars[100]);
        let hits = play("ratchet", "trig", true, |b, i| (i == "gate").then(|| b.voice_gate()));
        let hits = hits.windows(2).filter(|w| w[0] < 0.5 && w[1] > 0.5).count();
        assert!((7..=9).contains(&hits), "{hits} hits in two beats");
        let ring = play("tuned loop", "out", false, |b, i| {
            (i == "in").then(|| {
                let hz = b.konst(1.0);
                b.kernel("tick", "pulse.train", Config::default(), &[("hz", hz)]).out("click")
            })
        });
        let hz = heard(&ring[2000..20_000], SR, 100.0, 500.0);
        assert!((hz - 220.0).abs() < 6.0, "{hz}");
    }

    #[test]
    fn every_block_is_explained_and_bare_devices_are_ready_to_be_wired() {
        for b in all() {
            assert!(!b.patch.meta.blurb.is_empty() && b.patch.meta.category == CATEGORY);
            assert!(b.rest.iter().all(|r| b.patch.inputs.iter().any(|i| i == r.0)), "{}", b.patch.name);
        }
        assert_eq!(plain_amplifier().inputs, find("amplifier").unwrap().patch.inputs[..3]);
        let i = empty_instrument();
        assert!(i.inputs.is_empty() && i.outputs == ["left", "right"]);
        assert!(i.nodes.iter().all(|n| matches!(n.kind, NodeKind::Output(_))));
        let e = empty_effect();
        assert_eq!((e.inputs.len(), e.outputs.len(), e.edges.len()), (2, 2, 2));
        assert!(e.nodes.iter().all(|n| n.pos.is_some()));
        assert!(e.edge_into(Port { node: e.nodes.last().unwrap().id, port: 0 }).is_some());
        for p in [i, e] {
            Host::new(&p, CompileOptions::new(SR, 1), VoiceMode::poly(8)).expect("silent, but running");
        }
    }
}
