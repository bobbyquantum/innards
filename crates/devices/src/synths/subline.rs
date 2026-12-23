//! subline: a mono synth for the bottom of the mix, and for leads that need
//! to cut through the top of it.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, View, VoiceMode};

use super::parts::{self, P, bipolar, cents, choice, hz, mode, pct, pick, semis};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef {
    id: "subline",
    build,
    presets,
};

fn build() -> Arc<Patch> {
    let mut b = P::new("subline");
    b.meta(
        "bass",
        "Mono bass and lead: two oscillators, a clean sub, a driven ladder and a wobble.",
        0.03,
    );
    b.voice_mode(VoiceMode::mono(0.0, true));

    let note = b.voice_note();
    let bend = b.instance1("vibrato", &parts::vibrato(0.0), &[]);
    let pitch = b.add(note, bend);
    let pitch = b.label(pitch, "pitch");
    let fenv = b.instance1(
        "filter envelope",
        &parts::envelope(
            "filter envelope",
            "the filter",
            [
                "filter attack",
                "filter decay",
                "filter sustain",
                "filter release",
            ],
            [0.002, 0.35, 0.25, 0.2],
        ),
        &[],
    );
    let aenv = b.instance1(
        "amp envelope",
        &parts::envelope(
            "amp envelope",
            "the sound",
            ["attack", "decay", "sustain", "release"],
            [0.002, 0.8, 0.8, 0.12],
        ),
        &[],
    );
    let osc = b.instance1("oscillators", &oscillators(), &[pitch, fenv]);
    let sub = b.instance1("sub", &sub(), &[pitch]);
    let toned = b.instance1("filter", &filter(), &[osc, note, fenv]);
    let amp = b.instance("amp", &amp(), &[toned, sub, aenv]);
    let body = b.voice_sum(amp[0]);
    let body = b.label(body, "body");
    let floor = b.voice_sum(amp[1]);
    let floor = b.label(floor, "clean sub");
    let dirty = b.instance("grit", &grit(), &[body]);
    let wide = b.instance("width", &width(), &dirty);
    let (l, r) = (b.add(wide[0], floor), b.add(wide[1], floor));
    let out = b.instance("output", &parts::output(), &[l, r]);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section(
        "Oscillators",
        View::Scope,
        &[
            "wave",
            "pulse width",
            "interval",
            "detune",
            "second",
            "sync",
        ],
        Some("oscillators/first"),
    );
    b.section(
        "Sub",
        View::Scope,
        &["sub", "sub wave", "sub octave"],
        Some("sub/wave"),
    );
    b.section(
        "Filter",
        View::Filter,
        &["cutoff", "resonance", "drive", "env amount", "velocity"],
        Some("filter/ladder"),
    );
    b.section(
        "Filter envelope",
        View::Envelope,
        &[
            "filter attack",
            "filter decay",
            "filter sustain",
            "filter release",
        ],
        Some("filter envelope/shape"),
    );
    b.section(
        "Amp envelope",
        View::Envelope,
        &["attack", "decay", "sustain", "release"],
        Some("amp envelope/shape"),
    );
    b.section(
        "Wobble",
        View::Scope,
        &["wobble", "wobble every"],
        Some("filter/wobble/swing"),
    );
    b.section(
        "Output",
        View::Knobs,
        &["grit", "bite", "width", "vibrato", "level"],
        Some("grit/dirt"),
    );
    b.build()
}

fn oscillators() -> Arc<Patch> {
    let mut b = P::new("oscillators");
    let (note, env) = (b.input("note"), b.input("envelope"));
    let wave = b.knob(
        ParamSpec::new("wave", 2.0, 0.0, 3.0)
            .doc("Morphs both oscillators: 0 sine, 1 triangle, 2 saw, 3 pulse."),
    );
    let pw = b.knob(pct(
        "pulse width",
        0.5,
        "Width of the pulse: hollow in the middle, nasal at the ends.",
    ));
    let pw = b.scale(pw, 0.9);
    let pw = b.offset(pw, 0.05);
    let interval = b.knob(semis(
        "interval",
        0.0,
        -24.0,
        24.0,
        "Pitch of the second oscillator against the first.",
    ));
    let detune = b.knob(cents(
        "detune",
        9.0,
        -60.0,
        60.0,
        "Fine tuning of the second oscillator: the beating of a reese lives here.",
    ));
    let level = b.knob(pct("second", 0.6, "Loudness of the second oscillator."));
    let sync = b.knob(pct("sync", 0.0, "Above zero the second oscillator restarts with the first, and the envelope tears it upwards this far."));
    let to_hz = parts::to_hz();
    let hz1 = b.instance1("hz", &to_hz, &[note]);
    let calm = b.konst(0.15);
    let first = b.kernel(
        "first",
        "osc",
        Config::default(),
        &[("hz", hz1), ("shape", wave), ("width", pw), ("drift", calm)],
    );

    let sweep = b.scale(env, 0.75);
    let sweep = b.offset(sweep, 0.25);
    let tear = b.mul(sync, sweep);
    let tear = b.scale(tear, 38.0);
    let fine = b.scale(detune, 0.01);
    let note2 = b.sum(&[note, interval, fine, tear]);
    let hz2 = b.instance1("second hz", &to_hz, &[note2]);
    let off = b.konst(0.005);
    let locked = b.gt(sync, off);
    let master = b.mul(first.out("saw"), locked);
    let second = b.kernel(
        "second oscillator",
        "osc",
        Config::default(),
        &[
            ("hz", hz2),
            ("shape", wave),
            ("width", pw),
            ("drift", calm),
            ("sync", master),
        ],
    );
    let second = b.mul(second.first(), level);
    let out = b.add(first.first(), second);
    let out = b.scale(out, 0.8);
    b.output("out", out);
    b.build()
}

/// Skips the filter and the dirt, so the floor stays solid.
fn sub() -> Arc<Patch> {
    let mut b = P::new("sub");
    let note = b.input("note");
    let octave = b.knob(choice(
        "sub octave",
        0,
        &["one down", "two down", "same"],
        "How far below the note the sub plays.",
    ));
    let wave = b.knob(
        ParamSpec::new("sub wave", 0.0, 0.0, 3.0)
            .doc("Shape of the sub: 0 a pure sine, higher values add edge."),
    );
    let level = b.knob(pct(
        "sub",
        0.4,
        "A clean oscillator below everything, untouched by filter and grit.",
    ));
    let down = pick(&mut b, octave, &[-12.0, -24.0, 0.0]);
    let note = b.add(note, down);
    let hz = b.instance1("hz", &parts::to_hz(), &[note]);
    let still = b.konst(0.0);
    let osc = b.kernel(
        "wave",
        "osc",
        Config::default(),
        &[("hz", hz), ("shape", wave), ("drift", still)],
    );
    let out = b.mul(osc.first(), level);
    b.output("out", out);
    b.build()
}

fn filter() -> Arc<Patch> {
    let mut b = P::new("filter");
    let (x, note, env) = (b.input("in"), b.input("note"), b.input("envelope"));
    let base = b.knob(hz(
        "cutoff",
        420.0,
        25.0,
        16_000.0,
        "Brightness: where the ladder starts to close.",
    ));
    let res = b.knob(pct(
        "resonance",
        0.25,
        "Emphasis at the cutoff; near the top the filter sings a note of its own.",
    ));
    let drive = b.knob(pct("drive", 0.3, "Pushes the ladder until it growls."));
    let amount = b.knob(bipolar(
        "env amount",
        0.45,
        "How far the filter envelope opens the filter.",
    ));
    let vel = b.knob(pct(
        "velocity",
        0.5,
        "How much a harder touch is louder and brighter.",
    ));
    let hit = b.voice_velocity();
    let hit = b.offset(hit, -0.8);
    let hit = b.mul(hit, vel);
    let hit = b.scale(hit, 2.5);
    let wobble = b.instance1("wobble", &wobble(), &[]);
    let reach = b.scale(amount, 7.0);
    let swept = b.mul(env, reach);
    let key = b.offset(note, -36.0);
    let key = b.scale(key, 0.4 / 12.0);
    let (wheel, press) = (b.mod_wheel(), b.voice_pressure());
    let hand = b.add(wheel, press);
    let hand = b.scale(hand, 1.5);
    let octaves = b.sum(&[swept, key, hit, hand, wobble]);
    let ratio = b.exp2(octaves);
    let fc = b.mul(base, ratio);
    let (lo, hi) = (b.konst(20.0), b.konst(18_000.0));
    let fc = b.clamp(fc, lo, hi);
    let body = b.konst(0.7);
    let y = b.kernel(
        "ladder",
        "ladder",
        mode(0),
        &[
            ("in", x),
            ("cutoff", fc),
            ("resonance", res),
            ("drive", drive),
            ("bass", body),
        ],
    );
    b.output("out", y.first());
    b.build()
}

/// Opens and closes the filter in time with the song.
fn wobble() -> Arc<Patch> {
    let mut b = P::new("wobble");
    let depth = b.knob(pct(
        "wobble",
        0.0,
        "Opens and closes the filter in time with the song.",
    ));
    let every = b.knob(choice(
        "wobble every",
        3,
        &[
            "2 bars",
            "1 bar",
            "1/2",
            "1/4",
            "1/4 triplet",
            "1/8 dotted",
            "1/8",
            "1/8 triplet",
            "1/16",
        ],
        "Length of one wobble.",
    ));
    let beats = pick(
        &mut b,
        every,
        &[8.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.75, 0.5, 1.0 / 3.0, 0.25],
    );
    let song = b.beat();
    // Starts closed on the beat and swings open.
    let quarter = b.konst(0.75);
    let lfo = b.kernel(
        "swing",
        "lfo",
        Config::default(),
        &[("beats", song), ("cycle", beats), ("phase", quarter)],
    );
    let reach = b.scale(depth, 5.0);
    let octaves = b.mul(lfo.out("unipolar"), reach);
    b.output("octaves", octaves);
    b.build()
}

fn amp() -> Arc<Patch> {
    let mut b = P::new("amp");
    let (body, sub, env) = (b.input("body"), b.input("sub"), b.input("envelope"));
    let vel = b.knob(pct(
        "velocity",
        0.5,
        "How much a harder touch is louder and brighter.",
    ));
    let v = parts::eased_velocity(&mut b);
    let hit = parts::touch_of(&mut b, v, vel);
    let gain = b.mul(env, hit);
    let gain = b.scale(gain, 0.85);
    let body = b.mul(body, gain);
    let sub = b.mul(sub, gain);
    b.output("body", body);
    b.output("sub", sub);
    b.build()
}

fn grit() -> Arc<Patch> {
    let mut b = P::new("grit");
    let x = b.input("in");
    let amount = b.knob(pct(
        "grit",
        0.15,
        "Distortion after the filter: warmth, then fuzz, then a wall.",
    ));
    let kind = b.knob(
        ParamSpec::new("bite", 0.6, 0.0, 4.0)
            .doc("Kind of distortion: 0 soft, 1 tube, 2 hard, 3 folded, 4 octave up."),
    );
    let db = b.scale(amount, 36.0);
    // Crossfades out completely at zero.
    let mix = b.scale(amount, 6.0);
    let (lo, hi) = (b.konst(0.0), b.konst(1.0));
    let mix = b.clamp(mix, lo, hi);
    let d = b.kernel(
        "dirt",
        "sat",
        Config::default(),
        &[
            ("left", x),
            ("right", x),
            ("drive", db),
            ("curve", kind),
            ("mix", mix),
        ],
    );
    b.output("left", d.out("left"));
    b.output("right", d.out("right"));
    b.build()
}

/// Spreads the upper part only: below 180 Hz everything stays mono.
fn width() -> Arc<Patch> {
    let mut b = P::new("width");
    let (l, r) = (b.input("left"), b.input("right"));
    let amount = b.knob(pct(
        "width",
        0.2,
        "Spreads the overtones to the sides; the bass stays in the middle.",
    ));
    let mix = b.scale(amount, 0.55);
    let (rate, low, voices) = (b.konst(0.35), b.konst(180.0), b.konst(3.0));
    let c = b.kernel(
        "copies",
        "chorus",
        Config::default(),
        &[
            ("left", l),
            ("right", r),
            ("rate", rate),
            ("voices", voices),
            ("low cut", low),
            ("mix", mix),
        ],
    );
    b.output("left", c.out("left"));
    b.output("right", c.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    vec![
        Preset::new(
            "deep end",
            &["bass", "sub", "clean"],
            &[
                ("wave", 0.4),
                ("second", 0.0),
                ("sub", 0.8),
                ("sub octave", 2.0),
                ("cutoff", 300.0),
                ("resonance", 0.05),
                ("drive", 0.1),
                ("env amount", 0.15),
                ("attack", 0.004),
                ("decay", 1.0),
                ("sustain", 0.95),
                ("release", 0.12),
                ("grit", 0.05),
                ("width", 0.0),
                ("level", -4.5),
            ],
        )
        .voice(VoiceMode::mono(0.0, true)),
        Preset::new(
            "slow river",
            &["bass", "reese", "dark"],
            &[
                ("wave", 2.0),
                ("interval", 0.0),
                ("detune", 19.0),
                ("second", 1.0),
                ("sub", 0.55),
                ("sub octave", 0.0),
                ("cutoff", 520.0),
                ("resonance", 0.12),
                ("drive", 0.35),
                ("env amount", 0.06),
                ("filter attack", 0.1),
                ("filter decay", 1.5),
                ("filter sustain", 0.6),
                ("attack", 0.008),
                ("decay", 1.0),
                ("sustain", 1.0),
                ("release", 0.18),
                ("grit", 0.28),
                ("bite", 0.8),
                ("width", 0.55),
                ("level", -1.5),
            ],
        )
        .voice(VoiceMode::mono(0.06, true)),
        Preset::new(
            "thumb",
            &["bass", "pluck", "punchy"],
            &[
                ("wave", 2.6),
                ("pulse width", 0.35),
                ("second", 0.4),
                ("detune", 5.0),
                ("sub", 0.45),
                ("cutoff", 190.0),
                ("resonance", 0.28),
                ("drive", 0.35),
                ("env amount", 0.58),
                ("filter decay", 0.2),
                ("filter sustain", 0.05),
                ("attack", 0.002),
                ("decay", 0.45),
                ("sustain", 0.25),
                ("release", 0.08),
                ("grit", 0.12),
                ("width", 0.1),
                ("velocity", 0.8),
                ("level", 6.0),
            ],
        )
        .voice(VoiceMode::mono(0.0, false)),
        Preset::new(
            "fault line",
            &["bass", "wobble", "heavy"],
            &[
                ("wave", 2.7),
                ("detune", 13.0),
                ("second", 0.9),
                ("sub", 0.6),
                ("cutoff", 140.0),
                ("resonance", 0.5),
                ("drive", 0.6),
                ("env amount", 0.0),
                ("filter sustain", 1.0),
                ("attack", 0.004),
                ("decay", 1.0),
                ("sustain", 1.0),
                ("release", 0.1),
                ("wobble", 0.85),
                ("wobble every", 5.0),
                ("grit", 0.45),
                ("bite", 1.6),
                ("width", 0.4),
                ("level", -3.5),
            ],
        )
        .voice(VoiceMode::mono(0.04, true)),
        Preset::new(
            "half time",
            &["bass", "wobble", "slow"],
            &[
                ("wave", 2.0),
                ("interval", -12.0),
                ("detune", 8.0),
                ("second", 0.8),
                ("sub", 0.5),
                ("cutoff", 180.0),
                ("resonance", 0.62),
                ("drive", 0.45),
                ("env amount", 0.0),
                ("attack", 0.004),
                ("decay", 1.0),
                ("sustain", 1.0),
                ("release", 0.12),
                ("wobble", 0.75),
                ("wobble every", 2.0),
                ("grit", 0.35),
                ("bite", 0.7),
                ("width", 0.35),
                ("level", -1.5),
            ],
        )
        .voice(VoiceMode::mono(0.05, true)),
        Preset::new(
            "torn edge",
            &["lead", "sync", "aggressive"],
            &[
                ("wave", 2.0),
                ("second", 1.0),
                ("interval", 0.0),
                ("detune", 0.0),
                ("sync", 0.7),
                ("sub", 0.15),
                ("cutoff", 5200.0),
                ("resonance", 0.15),
                ("drive", 0.3),
                ("env amount", 0.15),
                ("filter attack", 0.005),
                ("filter decay", 1.2),
                ("filter sustain", 0.3),
                ("attack", 0.003),
                ("decay", 1.0),
                ("sustain", 0.9),
                ("release", 0.2),
                ("grit", 0.3),
                ("bite", 0.9),
                ("width", 0.5),
                ("vibrato", 0.22),
                ("level", 0.0),
            ],
        )
        .voice(VoiceMode::mono(0.05, true)),
        Preset::new(
            "whistler",
            &["lead", "soft", "portamento"],
            &[
                ("wave", 0.8),
                ("second", 0.0),
                ("sub", 0.0),
                ("cutoff", 1500.0),
                ("resonance", 0.35),
                ("drive", 0.1),
                ("env amount", 0.12),
                ("filter attack", 0.05),
                ("filter decay", 0.8),
                ("filter sustain", 0.6),
                ("attack", 0.03),
                ("decay", 1.0),
                ("sustain", 0.95),
                ("release", 0.25),
                ("grit", 0.05),
                ("width", 0.45),
                ("vibrato", 0.35),
                ("level", 3.0),
            ],
        )
        .voice(VoiceMode::mono(0.09, true)),
        Preset::new(
            "square dance",
            &["lead", "hollow", "retro"],
            &[
                ("wave", 3.0),
                ("pulse width", 0.5),
                ("interval", 12.0),
                ("detune", 6.0),
                ("second", 0.45),
                ("sub", 0.1),
                ("cutoff", 2600.0),
                ("resonance", 0.2),
                ("drive", 0.2),
                ("env amount", 0.2),
                ("filter decay", 0.5),
                ("filter sustain", 0.4),
                ("attack", 0.003),
                ("decay", 1.0),
                ("sustain", 0.85),
                ("release", 0.12),
                ("grit", 0.12),
                ("width", 0.4),
                ("vibrato", 0.2),
                ("level", 2.0),
            ],
        )
        .voice(VoiceMode::mono(0.03, true)),
        Preset::new(
            "warm coil",
            &["bass", "analog", "round"],
            &[
                ("wave", 2.0),
                ("detune", 7.0),
                ("second", 0.7),
                ("interval", -12.0),
                ("sub", 0.2),
                ("cutoff", 330.0),
                ("resonance", 0.22),
                ("drive", 0.5),
                ("env amount", 0.36),
                ("filter decay", 0.55),
                ("filter sustain", 0.2),
                ("attack", 0.003),
                ("decay", 1.0),
                ("sustain", 0.8),
                ("release", 0.14),
                ("grit", 0.12),
                ("bite", 0.2),
                ("width", 0.12),
                ("level", 0.5),
            ],
        )
        .voice(VoiceMode::mono(0.0, true)),
        Preset::new(
            "eight below",
            &["bass", "long", "sub", "boom"],
            &[
                ("wave", 0.0),
                ("second", 0.0),
                ("sub", 1.0),
                ("sub wave", 0.25),
                ("sub octave", 2.0),
                ("cutoff", 700.0),
                ("resonance", 0.0),
                ("drive", 0.6),
                ("env amount", 0.2),
                ("filter decay", 0.12),
                ("filter sustain", 0.0),
                ("attack", 0.002),
                ("decay", 3.2),
                ("sustain", 0.0),
                ("release", 0.6),
                ("grit", 0.32),
                ("bite", 0.4),
                ("width", 0.0),
                ("level", -4.0),
            ],
        )
        .voice(VoiceMode::mono(0.07, true)),
        Preset::new(
            "gnaw",
            &["bass", "distorted", "fold"],
            &[
                ("wave", 2.0),
                ("interval", 7.0),
                ("detune", -6.0),
                ("second", 0.6),
                ("sub", 0.6),
                ("cutoff", 600.0),
                ("resonance", 0.4),
                ("drive", 0.7),
                ("env amount", 0.3),
                ("filter decay", 0.4),
                ("filter sustain", 0.35),
                ("attack", 0.003),
                ("decay", 1.0),
                ("sustain", 0.95),
                ("release", 0.1),
                ("grit", 0.55),
                ("bite", 2.9),
                ("width", 0.3),
                ("level", -3.5),
            ],
        )
        .voice(VoiceMode::mono(0.0, true)),
        Preset::new(
            "rolling dark",
            &["bass", "techno", "short"],
            &[
                ("wave", 2.4),
                ("second", 0.5),
                ("detune", -8.0),
                ("sub", 0.55),
                ("cutoff", 130.0),
                ("resonance", 0.35),
                ("drive", 0.4),
                ("env amount", 0.4),
                ("filter decay", 0.13),
                ("filter sustain", 0.0),
                ("attack", 0.002),
                ("decay", 0.22),
                ("sustain", 0.1),
                ("release", 0.06),
                ("grit", 0.2),
                ("bite", 1.2),
                ("width", 0.08),
                ("level", 5.5),
            ],
        )
        .voice(VoiceMode::mono(0.0, false)),
        Preset::new(
            "stadium",
            &["lead", "huge", "wide"],
            &[
                ("wave", 2.0),
                ("interval", 0.0),
                ("detune", 11.0),
                ("second", 0.9),
                ("sub", 0.2),
                ("cutoff", 6000.0),
                ("resonance", 0.1),
                ("drive", 0.25),
                ("env amount", 0.1),
                ("attack", 0.004),
                ("decay", 1.0),
                ("sustain", 0.95),
                ("release", 0.3),
                ("grit", 0.22),
                ("width", 0.85),
                ("vibrato", 0.25),
                ("level", -2.0),
            ],
        )
        .voice(VoiceMode::mono(0.06, true).unison(3, 18.0)),
    ]
}
