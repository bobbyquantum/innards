//! squelch: one oscillator, one rubbery filter, one short envelope. Accents
//! come from hard notes, slides from slide notes.

use std::sync::Arc;

use innards_dsp::Config;
use innards_engine::{ParamSpec, Patch, View, VoiceMode};

use super::parts::{self, More, P, hz, mode, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef {
    id: "squelch",
    build,
    presets,
};

fn build() -> Arc<Patch> {
    let mut b = P::new("squelch");
    b.meta(
        "bass",
        "Acid lines: hard notes accent, slide notes glide, the filter does the talking.",
        0.33,
    );
    b.voice_mode(VoiceMode::mono(0.0, false));

    let note = b.voice_note();
    let accent = b.instance1("accent", &accent(), &[]);
    let osc = b.instance1("oscillator", &oscillator(), &[note]);
    let cutoff = b.instance("sweep", &sweep(), &[note, accent]);
    let toned = b.instance1("filter", &filter(), &[osc, cutoff[0], cutoff[1]]);
    let amp = b.instance1("amp", &amp(), &[toned, accent]);
    let line = b.voice_sum(amp);
    let line = b.label(line, "the line");
    let dirty = b.instance("dirt", &dirt(), &[line]);
    let out = b.instance("output", &parts::output(), &dirty);
    b.output("left", out[0]);
    b.output("right", out[1]);

    b.section(
        "Oscillator",
        View::Scope,
        &["wave", "below"],
        Some("oscillator/wave"),
    );
    b.section(
        "Filter",
        View::Filter,
        &["cutoff", "resonance", "push"],
        Some("filter/diodes"),
    );
    b.section(
        "Sweep",
        View::Scope,
        &["env mod", "decay", "accent"],
        Some("sweep/decay"),
    );
    b.section(
        "Amp",
        View::Knobs,
        &["length", "release"],
        Some("amp/envelope"),
    );
    b.section(
        "Dirt",
        View::Knobs,
        &["dirt", "bite", "tone", "level"],
        Some("dirt/pedal"),
    );
    b.build()
}

/// 0 for ordinary notes, rising to 1 for hard ones.
fn accent() -> Arc<Patch> {
    let mut b = P::new("accent");
    let v = parts::eased_velocity(&mut b);
    let above = b.offset(v, -0.72);
    let above = b.scale(above, 1.0 / 0.28);
    let (lo, hi) = (b.konst(0.0), b.konst(1.0));
    let how = b.clamp(above, lo, hi);
    let amount = b.knob(pct("accent", 0.6, "What hard notes (velocity above 72%) do: louder, sharper, and a filter that jumps higher each time they follow closely."));
    let out = b.mul(how, amount);
    b.output("accent", out);
    b.build()
}

fn oscillator() -> Arc<Patch> {
    let mut b = P::new("oscillator");
    let note = b.input("note");
    let wave = b.knob(pct("wave", 0.0, "From saw to square."));
    let below = b.knob(pct("below", 0.0, "Adds a square one octave down."));
    let hz = b.instance1("hz", &parts::to_hz(), &[note]);
    let shape = b.offset(wave, 2.0);
    // Not quite 50 %: the real thing never is.
    let (w, still) = (b.konst(0.46), b.konst(0.06));
    let osc = b.kernel(
        "wave",
        "osc",
        Config::default(),
        &[("hz", hz), ("shape", shape), ("width", w), ("drift", still)],
    );
    let half = b.scale(hz, 0.5);
    let square = b.konst(3.0);
    let sub = b.kernel(
        "square below",
        "osc",
        Config::default(),
        &[("hz", half), ("shape", square), ("drift", still)],
    );
    let sub = b.mul(sub.first(), below);
    let out = b.add(osc.first(), sub);
    b.output("out", out);
    b.build()
}

/// The decaying cutoff, and the resonance that accents add.
fn sweep() -> Arc<Patch> {
    let mut b = P::new("sweep");
    let (note, accent) = (b.input("note"), b.input("accent"));
    let base = b.knob(hz(
        "cutoff",
        320.0,
        60.0,
        5000.0,
        "Where the filter rests between the sweeps.",
    ));
    let depth = b.knob(pct(
        "env mod",
        0.55,
        "How far every note throws the filter open.",
    ));
    let decay = b.knob(secs(
        "decay",
        0.35,
        0.05,
        3.0,
        "How long the filter takes to fall back.",
    ));
    let trig = b.voice_trigger();
    // Accented notes snap shut faster.
    let short = b.konst(0.2);
    let snap = b.mul(accent, accent);
    let time = b.mix(decay, short, snap);
    let time = b.min(time, decay);
    let up = b.konst(0.003);
    let env = b.kernel(
        "decay",
        "ahd",
        Config::default(),
        &[("trig", trig), ("attack", up), ("decay", time)],
    );
    let reach = b.scale(depth, 4.2);
    let swept = b.mul(env.first(), reach);
    // Accents charge a slow follower, so a row of them climbs.
    let (up, down) = (b.konst(0.06), b.konst(0.5));
    let pushed = b.mul(env.first(), accent);
    let charge = b.kernel(
        "charge",
        "slew",
        Config::default(),
        &[("in", pushed), ("up", up), ("down", down)],
    );
    let charge = b.scale(charge.first(), 1.8);
    let (wheel, press) = (b.mod_wheel(), b.voice_pressure());
    let hand = b.add(wheel, press);
    let hand = b.scale(hand, 2.5);
    let key = b.offset(note, -40.0);
    let key = b.scale(key, 0.3 / 12.0);
    let octaves = b.sum(&[swept, charge, hand, key]);
    let ratio = b.exp2(octaves);
    let hz = b.mul(base, ratio);
    let (lo, hi) = (b.konst(40.0), b.konst(14_000.0));
    let hz = b.clamp(hz, lo, hi);
    b.output("hz", hz);
    let extra = b.scale(accent, 0.12);
    b.output("resonance", extra);
    b.build()
}

fn filter() -> Arc<Patch> {
    let mut b = P::new("filter");
    let (x, fc, extra) = (b.input("in"), b.input("cutoff"), b.input("more resonance"));
    let res = b.knob(pct(
        "resonance",
        0.72,
        "The squelch: from round to rubbery to a whistle.",
    ));
    let push = b.knob(pct(
        "push",
        0.3,
        "Level into the filter: more push, more rubber.",
    ));
    let res = b.add(res, extra);
    let res = b.scale(res, 0.96);
    let top = b.konst(0.97);
    let res = b.min(res, top);
    let y = b.kernel(
        "diodes",
        "acid",
        mode(0),
        &[
            ("in", x),
            ("cutoff", fc),
            ("resonance", res),
            ("drive", push),
        ],
    );
    b.output("out", y.first());
    b.build()
}

/// A gate with a long decay, punched up by accents.
fn amp() -> Arc<Patch> {
    let mut b = P::new("amp");
    let (x, accent) = (b.input("in"), b.input("accent"));
    let length = b.knob(secs(
        "length",
        2.5,
        0.05,
        8.0,
        "How long a held note rings; short values pluck.",
    ));
    let release = b.knob(secs(
        "release",
        0.02,
        0.005,
        1.5,
        "How long the note rings after the key is released.",
    ));
    let (gate, trig) = (b.voice_gate(), b.voice_trigger());
    let (up, zero) = (b.konst(0.0025), b.konst(0.0));
    let env = b.kernel(
        "envelope",
        "adsr",
        Config::default(),
        &[
            ("gate", gate),
            ("trig", trig),
            ("attack", up),
            ("decay", length),
            ("sustain", zero),
            ("release", release),
        ],
    );
    let punch = b.scale(accent, 0.9);
    let punch = b.offset(punch, 0.75);
    // Soft notes are quieter, but accents own the loud end.
    let v = parts::eased_velocity(&mut b);
    let v = b.scale(v, 0.4);
    let v = b.offset(v, 0.6);
    let gain = b.mul(env.first(), punch);
    let gain = b.mul(gain, v);
    let y = b.mul(x, gain);
    b.output("out", y);
    b.build()
}

fn dirt() -> Arc<Patch> {
    let mut b = P::new("dirt");
    let x = b.input("in");
    let amount = b.knob(pct(
        "dirt",
        0.25,
        "Distortion pedal behind the synth, from warm to screaming.",
    ));
    let kind = b.knob(
        ParamSpec::new("bite", 0.8, 0.0, 4.0)
            .doc("Kind of distortion: 0 soft, 1 tube, 2 hard, 3 folded, 4 octave up."),
    );
    let tone = b.knob(parts::bipolar(
        "tone",
        0.0,
        "Dark to bright, after the distortion.",
    ));
    let db = b.scale(amount, 38.0);
    let mix = b.scale(amount, 6.0);
    let (lo, hi) = (b.konst(0.0), b.konst(1.0));
    let mix = b.clamp(mix, lo, hi);
    let calm = b.sub_from_one(amount);
    let bias = b.scale(calm, 0.15);
    let makeup = b.konst(5.0);
    let d = b.kernel(
        "pedal",
        "sat",
        Config::default(),
        &[
            ("output", makeup),
            ("left", x),
            ("right", x),
            ("drive", db),
            ("curve", kind),
            ("bias", bias),
            ("tone", tone),
            ("mix", mix),
        ],
    );
    b.output("left", d.out("left"));
    b.output("right", d.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    vec![
        Preset::new(
            "silver box",
            &["acid", "classic", "saw"],
            &[
                ("wave", 0.0),
                ("cutoff", 300.0),
                ("resonance", 0.78),
                ("env mod", 0.6),
                ("decay", 0.4),
                ("accent", 0.65),
                ("dirt", 0.18),
                ("bite", 0.6),
                ("level", 0.5),
            ],
        ),
        Preset::new(
            "rubber square",
            &["acid", "square", "bouncy"],
            &[
                ("wave", 1.0),
                ("cutoff", 260.0),
                ("resonance", 0.7),
                ("env mod", 0.55),
                ("decay", 0.3),
                ("accent", 0.5),
                ("push", 0.35),
                ("dirt", 0.12),
                ("level", 1.5),
            ],
        ),
        Preset::new(
            "basement",
            &["acid", "dark", "deep"],
            &[
                ("wave", 0.0),
                ("below", 0.6),
                ("cutoff", 140.0),
                ("resonance", 0.5),
                ("env mod", 0.4),
                ("decay", 0.22),
                ("accent", 0.5),
                ("length", 1.2),
                ("dirt", 0.2),
                ("bite", 0.3),
                ("tone", -0.25),
                ("level", 0.0),
            ],
        ),
        Preset::new(
            "scream test",
            &["acid", "distorted", "peak"],
            &[
                ("wave", 0.0),
                ("cutoff", 520.0),
                ("resonance", 0.9),
                ("env mod", 0.72),
                ("decay", 0.6),
                ("accent", 0.85),
                ("push", 0.55),
                ("dirt", 0.75),
                ("bite", 1.8),
                ("tone", 0.1),
                ("level", -8.0),
            ],
        ),
        Preset::new(
            "slow melt",
            &["acid", "long", "sweep"],
            &[
                ("wave", 0.2),
                ("cutoff", 170.0),
                ("resonance", 0.85),
                ("env mod", 0.95),
                ("decay", 2.4),
                ("accent", 0.4),
                ("length", 6.0),
                ("release", 0.2),
                ("dirt", 0.25),
                ("level", -1.0),
            ],
        ),
        Preset::new(
            "ticks",
            &["acid", "short", "percussive"],
            &[
                ("wave", 1.0),
                ("cutoff", 420.0),
                ("resonance", 0.82),
                ("env mod", 0.7),
                ("decay", 0.09),
                ("accent", 0.7),
                ("length", 0.18),
                ("release", 0.03),
                ("dirt", 0.15),
                ("level", 3.5),
            ],
        ),
        Preset::new(
            "warm worm",
            &["bass", "round", "friendly"],
            &[
                ("wave", 0.5),
                ("below", 0.35),
                ("cutoff", 230.0),
                ("resonance", 0.35),
                ("env mod", 0.42),
                ("decay", 0.28),
                ("accent", 0.4),
                ("push", 0.45),
                ("length", 1.5),
                ("dirt", 0.1),
                ("bite", 0.2),
                ("tone", -0.1),
                ("level", 3.5),
            ],
        ),
        Preset::new(
            "fold line",
            &["acid", "folded", "wild"],
            &[
                ("wave", 0.0),
                ("cutoff", 360.0),
                ("resonance", 0.8),
                ("env mod", 0.6),
                ("decay", 0.35),
                ("accent", 0.7),
                ("push", 0.4),
                ("dirt", 0.5),
                ("bite", 3.0),
                ("tone", -0.1),
                ("level", -8.0),
            ],
        ),
        Preset::new(
            "octave rig",
            &["bass", "thick", "octave"],
            &[
                ("wave", 0.8),
                ("below", 0.9),
                ("cutoff", 280.0),
                ("resonance", 0.6),
                ("env mod", 0.5),
                ("decay", 0.3),
                ("accent", 0.55),
                ("push", 0.5),
                ("dirt", 0.3),
                ("bite", 1.1),
                ("level", -1.0),
            ],
        ),
        Preset::new(
            "whistle stop",
            &["acid", "resonant", "lead"],
            &[
                ("wave", 0.0),
                ("cutoff", 900.0),
                ("resonance", 0.97),
                ("env mod", 0.45),
                ("decay", 0.8),
                ("accent", 0.45),
                ("push", 0.15),
                ("length", 4.0),
                ("release", 0.1),
                ("dirt", 0.08),
                ("bite", 0.0),
                ("level", -0.5),
            ],
        ),
        Preset::new(
            "velvet acid",
            &["acid", "soft", "mellow"],
            &[
                ("wave", 0.35),
                ("cutoff", 210.0),
                ("resonance", 0.6),
                ("env mod", 0.38),
                ("decay", 0.5),
                ("accent", 0.35),
                ("push", 0.2),
                ("length", 3.0),
                ("release", 0.06),
                ("dirt", 0.05),
                ("bite", 0.0),
                ("tone", -0.3),
                ("level", -0.5),
            ],
        ),
        Preset::new(
            "concrete",
            &["techno", "hard", "pounding"],
            &[
                ("wave", 1.0),
                ("below", 0.7),
                ("cutoff", 190.0),
                ("resonance", 0.66),
                ("env mod", 0.62),
                ("decay", 0.16),
                ("accent", 0.8),
                ("push", 0.7),
                ("length", 0.5),
                ("dirt", 0.6),
                ("bite", 2.1),
                ("tone", -0.05),
                ("level", -2.0),
            ],
        ),
    ]
}
