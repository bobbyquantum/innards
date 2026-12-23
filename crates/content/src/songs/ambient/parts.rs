//! Small sub-patches that the tide clock and the wind harp share.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, PatchBuilder, Sig, Unit};

pub type P = PatchBuilder;

pub fn pct(name: &str, default: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, 0.0, 1.0).unit(Unit::Percent).doc(doc)
}
pub fn secs(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max).log().unit(Unit::Seconds).doc(doc)
}
pub fn hz(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max).log().unit(Unit::Hz).doc(doc)
}
pub fn semis(name: &str, default: f32, min: f32, max: f32, doc: &str) -> ParamSpec {
    ParamSpec::new(name, default, min, max).unit(Unit::Semitones).doc(doc)
}
pub fn text(t: &str) -> Config {
    Config { text: Some(t.into()), ..Default::default() }
}
pub fn mode(m: u32) -> Config {
    Config { mode: m, ..Default::default() }
}

/// Dice that give the same numbers whenever the song is at the same place:
/// `read` counts steps, each whole number is one throw. `shape` 5 throws
/// afresh, 6 draws a curve through the throws.
pub fn dice(b: &mut P, name: &str, read: Sig, shape: f32) -> innards_engine::Chip {
    let (one, shape, sharp) = (b.konst(1.0), b.konst(shape), b.konst(0.0));
    b.kernel(name, "lfo", Config::default(), &[("beats", read), ("cycle", one), ("shape", shape), ("smooth", sharp)])
}

/// The five harmonic places of the song: name, chord tones, whole scale.
/// Semitones above the held key.
pub const WATERS: [(&str, &str, &str); 5] = [
    ("low water", "0 2 7", "0 2 3 7 9"),
    ("drowned street", "2 4 7 11", "0 2 4 6 7 11"),
    ("undertow", "1 4 7 10", "0 1 4 5 7 10"),
    ("lamps lit", "0 3 7 10", "0 2 3 5 7 10"),
    ("open sea", "0 2 7 9", "0 2 4 6 7 9 11"),
];

/// Any wish for a pitch → a note that belongs. The held key is the root, the
/// knob `water` picks one of five pairs of nets. Heavy steps land on rocks
/// (chord tones), light ones may also land on the sand between them.
pub fn shore() -> Arc<Patch> {
    let mut b = P::new("shore: which note");
    let (wish, heavy) = (b.input("wish"), b.input("heavy"));
    let key = b.voice_note();
    let octave = b.scale(key, 1.0 / 12.0);
    let within = b.wrap(octave);
    let root = b.scale(within, 12.0);
    let root = b.label(root, "root");
    let names: Vec<&str> = WATERS.iter().map(|w| w.0).collect();
    let water = b.knob(
        ParamSpec::choice("water", 0, &names)
            .doc("The harmony around the held key: cold and open, drowned and lydian, straining, lit from inside, or wide open."),
    );
    // A released note keeps the water it was played in.
    let gate = b.voice_gate();
    let water = b.kernel("while held", "s&h", Config::default(), &[("in", water), ("trig", gate)]).out("track");
    let mut note = None;
    for (k, (name, rocks, sand)) in WATERS.iter().enumerate() {
        let here = b.instance1(name, &net(name, rocks, sand), &[root, wish, heavy]);
        note = Some(match note {
            None => here,
            Some(before) => {
                let from = b.konst(k as f32 - 0.5);
                let reached = b.gt(water, from);
                b.select(reached, here, before)
            }
        });
    }
    b.output("note", note.unwrap_or(wish));
    b.build()
}

fn net(name: &str, rocks: &str, sand: &str) -> Arc<Patch> {
    let mut b = P::new(name);
    let (root, wish, heavy) = (b.input("root"), b.input("wish"), b.input("heavy"));
    let ins = [("note", wish), ("root", root)];
    let rocks = b.kernel("rocks", "quantize", text(rocks), &ins).out("note");
    let sand = b.kernel("sand", "quantize", text(sand), &ins).out("note");
    let half = b.konst(0.5);
    let on_rock = b.gt(heavy, half);
    let note = b.select(on_rock, rocks, sand);
    b.output("note", note);
    b.build()
}

/// Note number → Hz.
pub fn to_hz() -> Arc<Patch> {
    let mut b = P::new("note to hz");
    let note = b.input("note");
    let from_a = b.offset(note, -69.0);
    let octaves = b.scale(from_a, 1.0 / 12.0);
    let ratio = b.exp2(octaves);
    let hz = b.scale(ratio, 440.0);
    b.output("hz", hz);
    b.build()
}

/// Equal-power place for a mono sound, −1 left … 1 right. `spread` scales it.
pub fn seat(at: f32) -> Arc<Patch> {
    let mut b = P::new("seat");
    let x = b.input("in");
    let spread = b.knob(pct("spread", 0.8, "How far apart the strings sit."));
    let at = b.scale(spread, at);
    let one = b.konst(1.0);
    let (l, r) = (b.sub(one, at), b.add(one, at));
    let (l, r) = (b.sqrt(l), b.sqrt(r));
    let (l, r) = (b.mul(x, l), b.mul(x, r));
    b.output("left", l);
    b.output("right", r);
    b.build()
}

/// Rises when a key goes down and lets the strings ring on after it.
pub fn held(attack: f32, release: f32) -> Arc<Patch> {
    let mut b = P::new("held key");
    let (gate, trig, vel) = (b.voice_gate(), b.voice_trigger(), b.voice_velocity());
    let a = b.knob(secs("arrive", attack, 0.005, 12.0, "How long it takes to be there after a key goes down."));
    let r = b.knob(secs("leave", release, 0.05, 20.0, "How long the strings ring on after the key is let go."));
    let full = b.konst(1.0);
    let env = b.kernel("shape", "adsr", Config::default(), &[("gate", gate), ("trig", trig), ("attack", a), ("sustain", full), ("release", r)]);
    let out = b.mul(env.first(), vel);
    b.output("level", out);
    b.build()
}

/// Low cut, high cut and overall level, after the voices are summed.
pub fn finish(bright: f32) -> Arc<Patch> {
    let mut b = P::new("tone and level");
    let x = [b.input("left"), b.input("right")];
    let low = b.knob(hz("low cut", 90.0, 20.0, 1000.0, "Takes weight away below this, to leave room for the deep."));
    let high = b.knob(hz("brightness", bright, 200.0, 18_000.0, "Fog to frost: how much treble gets through."));
    let db = b.knob(ParamSpec::new("level", 0.0, -24.0, 12.0).unit(Unit::Db).doc("Overall loudness."));
    let db = b.scale(db, 1.0 / 6.0206);
    let gain = b.exp2(db);
    let flat = b.konst(0.15);
    for (side, x) in ["left", "right"].into_iter().zip(x) {
        let lean = b.kernel(&format!("lean {side}"), "svf", Config::default(), &[("in", x), ("cutoff", low), ("resonance", flat)]);
        let soft = b.kernel(&format!("soft {side}"), "svf", Config::default(), &[("in", lean.out("high")), ("cutoff", high), ("resonance", flat)]);
        let y = b.mul(soft.out("low"), gain);
        b.output(side, y);
    }
    b.build()
}
