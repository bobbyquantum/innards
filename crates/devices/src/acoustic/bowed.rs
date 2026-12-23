//! bowed: one player with one bow. Low notes come from a cello, high ones
//! from a violin, unless told otherwise.

use std::sync::Arc;

use innards_engine::{Patch, View, VoiceMode};

use super::parts::{self, B, Craft, choice, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "bowed", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("bowed");
    b.meta("strings", "Solo violin, viola, cello and bass. Velocity is the bow, the mod wheel is vibrato and pressure.", 0.02);
    b.voice_mode(VoiceMode::mono(0.045, true));

    let player = b.instance("player", &player(), &[]);
    let all = b.collect(&player);
    let tone = b.instance("tone", &tone(), &all);
    let room = b.instance("space", &parts::space(0.32, 0.7, 0.45), &tone);
    let out = b.instance("output", &parts::output(-12.5), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Bow", View::Scope, &["pressure", "contact", "rosin", "dynamics"], Some("player/string"));
    b.section("Stroke", View::Envelope, &["attack", "bite", "swell", "release"], Some("player/arm/stroke"));
    b.section("Left hand", View::Knobs, &["vibrato", "vibrato rate", "vibrato delay", "unsteady"], None);
    b.section("Colour", View::Selector, &["instrument", "mute", "tremolo", "brightness"], None);
    b.section("Room", View::Space, &["room", "room size", "level"], Some("space/room"));
    b.build()
}

/// Two hands, a string and a body.
fn player() -> Arc<Patch> {
    let mut b = B::new("player");
    let note = b.voice_note();
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let arm = b.instance("arm", &arm(), &[vel]);
    let bend = b.instance1("vibrato", &parts::vibrato(0.32, 5.5, 0.35), &[]);
    let shaky = b.instance1("unsteady", &unsteady(), &[]);
    let note = b.sum(&[note, bend, shaky]);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);

    let press = b.knob(pct("pressure", 0.42, "Weight on the bow: airy flautando, full tone, scratchy and forced."));
    let place = b.knob(pct("contact", 0.38, "Where the bow meets the string: glassy at the bridge, soft over the fingerboard."));
    let rosin = b.knob(pct("rosin", 0.25, "The grain of hair on string."));
    let mute = b.knob(pct("mute", 0.0, "A wooden clip on the bridge: veiled and distant."));
    // Playing louder means leaning in, and the wheel leans in further.
    let lean = b.offset(vel, -0.6);
    let lean = b.scale(lean, 0.22);
    let wheel = b.mod_wheel();
    let dig = b.scale(wheel, 0.18);
    let press = b.sum(&[press, lean, dig]);
    let press = b.limit(press, 0.05, 1.0);
    let damping = b.line(mute, 0.3, 0.75);
    let string = b.part(
        "string",
        "bow",
        0,
        &[("hz", hz), ("bow", arm[0]), ("pressure", press), ("position", place), ("noise", rosin), ("damping", damping)],
        &[("body", 0.0)],
    );
    // Hair on string is heard by itself at the start of a stroke.
    let air = b.instance1("hair", &hair(), &[arm[1], rosin]);
    let y = b.add(string.first(), air);
    // The faster the bow, the sharper the corner it draws into the string.
    let edge = b.line(arm[0], -13.0, 4.0);
    let y = b.part("edge", "eqband", 2, &[("in", y), ("gain", edge)], &[("freq", 1800.0)]);
    let body = b.instance1("body", &body(), &[y.first(), mute]);
    let y = b.instance1("key balance", &parts::key_balance(1.6, 0.0), &[body]);
    let width = b.konst(0.3);
    let seat = b.instance("seat", &parts::seat(false), &[y, y, width]);
    b.stereo_out(seat[0], seat[1]);
    b.build()
}

/// The bow arm: how fast the bow moves. First output is the bow's speed,
/// second how suddenly it starts.
fn arm() -> Arc<Patch> {
    let mut b = B::new("bow arm");
    let vel = b.input("velocity");
    let (trig, gate) = (b.voice_trigger(), b.voice_gate());
    let attack = b.knob(secs("attack", 0.07, 0.008, 2.0, "How quickly the bow gets going. Harder notes start faster."));
    let bite = b.knob(pct("bite", 0.3, "An accent at the start of the stroke, up to a martelé."));
    let swell = b.knob(pct("swell", 0.3, "Held notes grow, as players do without thinking."));
    let release = b.knob(secs("release", 0.18, 0.03, 2.0, "How the bow leaves the string."));
    let tremolo = b.knob(pct("tremolo", 0.0, "The bow goes back and forth as fast as it can."));

    let quick = b.ratio(vel, 1.7, 0.6);
    let rise = b.mul(attack, quick);
    let stroke = b.part("stroke", "adsr", 0, &[("gate", gate), ("trig", trig), ("attack", rise), ("release", release)], &[("decay", 0.4), ("sustain", 1.0), ("curve", 0.35)]);
    let accent = b.part("accent", "ahd", 0, &[("trig", trig), ("attack", rise)], &[("hold", 0.03), ("decay", 0.22)]);
    let grow = b.part("growth", "ahd", 0, &[("trig", trig)], &[("attack", 1.1), ("hold", 1.5), ("decay", 5.0), ("curve", 0.2)]);
    let more = b.mul(accent.first(), bite);
    let more = b.scale(more, 0.45);
    let later = b.mul(grow.first(), swell);
    let later = b.scale(later, 0.4);
    let less = b.scale(swell, -0.25);
    let shape = b.sum(&[more, later, less]);
    let shape = b.offset(shape, 1.0);
    let speed = b.line(vel, 0.12, 0.95);
    let speed = b.mul(speed, shape);
    let speed = b.mul(speed, stroke.first());

    // Each change of direction nearly stops the bow.
    let hand = b.part("wrist", "lfo", 0, &[("trig", trig)], &[("hz", 13.0), ("shape", 0.0), ("smooth", 0.004)]);
    let turn = b.abs(hand.first());
    let turn = b.offset(turn, -1.0);
    let depth = b.scale(tremolo, 0.85);
    let turn = b.mul(turn, depth);
    let turn = b.offset(turn, 1.0);
    let speed = b.mul(speed, turn);
    let speed = b.limit(speed, 0.0, 1.0);
    b.output("speed", speed);
    let start = b.mul(accent.first(), vel);
    b.output("start", start);
    b.build()
}

/// No finger stands perfectly still.
fn unsteady() -> Arc<Patch> {
    let mut b = B::new("unsteady");
    let (trig, dice) = (b.voice_trigger(), b.voice_random());
    let amount = b.knob(pct("unsteady", 0.3, "Tiny errors of a human hand: pitch wanders and notes start slightly beside the mark."));
    let wander = b.part("wander", "lfo", 0, &[], &[("hz", 1.7), ("shape", 6.0)]);
    let find = b.part("finding it", "ahd", 0, &[("trig", trig)], &[("attack", 0.0), ("decay", 0.12)]);
    let miss = b.mul(find.first(), dice);
    let miss = b.scale(miss, 0.45);
    let drift = b.scale(wander.first(), 0.05);
    let off = b.add(miss, drift);
    let off = b.mul(off, amount);
    b.output("semitones", off);
    b.build()
}

fn hair() -> Arc<Patch> {
    let mut b = B::new("hair");
    let (level, rosin) = (b.input("level"), b.input("rosin"));
    let noise = b.part("noise", "noise", 0, &[], &[]);
    let band = b.part("on the string", "svf", 0, &[("in", noise.out("white"))], &[("cutoff", 3200.0), ("resonance", 0.15)]);
    let y = b.mul(band.out("band"), level);
    let y = b.mul(y, rosin);
    let y = b.scale(y, 0.10);
    b.output("out", y);
    b.build()
}

/// The resonances of the box. A cello's lie an octave and a half below a
/// violin's; played notes choose the box unless a player is picked.
fn body() -> Arc<Patch> {
    let mut b = B::new("body");
    let (x, mute) = (b.input("in"), b.input("mute"));
    let note = b.voice_note();
    let which = b.knob(choice(
        "instrument",
        0,
        &["by range", "violin", "viola", "cello", "double bass"],
        "Who is playing. By range lets every note pick the instrument it belongs to.",
    ));
    // Octaves below the violin.
    let low = b.scale(note, -1.0 / 26.0);
    let by_range = b.offset(low, 72.0 / 26.0);
    let by_range = b.limit(by_range, 0.0, 1.9);
    let fixed = b.pick(which, &[0.0, 0.0, 0.42, 1.35, 1.9]);
    let half = b.konst(0.5);
    let chosen = b.gt(which, half);
    let down = b.select(chosen, fixed, by_range);
    let size = b.ratio(down, 1.0, 0.5);

    let mut y = x;
    for (name, hz, gain, q) in [
        ("air", 275.0, 5.0, 2.6),
        ("wood", 480.0, 5.0, 2.2),
        ("hollow", 1250.0, -6.0, 0.9),
        ("bridge", 2700.0, 7.0, 1.1),
    ] {
        let at = b.scale(size, hz);
        let mut set = vec![("q", q)];
        let mut wires = vec![("in", y), ("freq", at)];
        if name == "bridge" {
            // The mute sits on the bridge and takes its ring away.
            let g = b.line(mute, gain, -9.0);
            wires.push(("gain", g));
        } else {
            set.push(("gain", gain));
        }
        y = b.part(name, "eqband", 0, &wires, &set).first();
    }
    b.output("out", y);
    b.build()
}

fn tone() -> Arc<Patch> {
    let mut b = B::new("tone");
    let (l, r) = (b.input("left"), b.input("right"));
    let bright = b.knob(parts::db("brightness", 0.0, -15.0, 9.0, "Dark and warm to silvery."));
    let eq = b.part(
        "microphone",
        "eq8",
        0,
        &[("left", l), ("right", r), ("high gain", bright)],
        &[("low cut", 32.0), ("high freq", 2800.0), ("high cut", 14_000.0)],
    );
    b.stereo_out(eq.out("left"), eq.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    let chamber = VoiceMode::poly(6);
    vec![
        p("lonely cello", &["cello", "lead", "warm"], &[("instrument", 3.0), ("vibrato", 0.42), ("vibrato rate", 5.0), ("attack", 0.12), ("room", 0.4)]),
        p("violin in the window", &["violin", "lead"], &[("instrument", 1.0), ("vibrato", 0.4), ("vibrato rate", 6.0), ("contact", 0.3), ("room", 0.35)]),
        p("four friends", &["quartet", "chords"], &[("level", -4.0), ("vibrato", 0.25), ("attack", 0.1), ("unsteady", 0.5), ("room", 0.35)]).voice(chamber),
        p("under the breath", &["soft", "airy"], &[("pressure", 0.1), ("contact", 0.85), ("rosin", 0.7), ("mute", 0.6), ("attack", 0.35), ("vibrato", 0.1), ("room", 0.5), ("room size", 0.9), ("level", 7.0)]),
        p("film noir trill", &["tremolo", "tense"], &[("level", -2.5), ("tremolo", 0.9), ("contact", 0.12), ("vibrato", 0.0), ("attack", 0.2), ("room", 0.45)]).voice(chamber),
        p("village fiddle", &["folk", "raw"], &[("instrument", 1.0), ("bite", 0.8), ("attack", 0.02), ("pressure", 0.62), ("vibrato", 0.08), ("unsteady", 0.7), ("release", 0.08), ("room", 0.12), ("room size", 0.3), ("level", 2.0)]),
        p("short bows", &["staccato", "rhythmic"], &[("level", -5.5), ("bite", 1.0), ("attack", 0.012), ("release", 0.06), ("vibrato", 0.0), ("swell", 0.0), ("room", 0.35)]).voice(chamber),
        p("bass player leaning in", &["double bass", "dark"], &[("instrument", 4.0), ("pressure", 0.6), ("vibrato", 0.2), ("vibrato rate", 4.4), ("attack", 0.14), ("brightness", -3.0), ("level", -1.0)]),
        p("slow rising mist", &["ambient", "cinematic", "pad"], &[("level", -3.5), ("attack", 1.6), ("release", 1.6), ("swell", 1.0), ("contact", 0.7), ("mute", 0.35), ("vibrato", 0.2), ("vibrato delay", 1.2), ("room", 0.8), ("room size", 1.0)]).voice(VoiceMode::poly(8)),
    ]
}
