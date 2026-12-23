//! clavi: strings hammered against an anvil, two pickups, a row of filter
//! switches turned into knobs, and a wah pedal.

use std::sync::Arc;

use innards_engine::{Patch, View, VoiceMode};

use super::amp;
use super::parts::{self, B, Craft, choice, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "clavi", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("clavi");
    b.meta("keys", "Funky electric clavichord: percussive strings, pickup switches and a wah that follows your touch.", 0.17);
    b.voice_mode(VoiceMode::poly(12));

    let key = b.instance1("key", &key(), &[]);
    let all = b.voice_sum(key);
    let all = b.label(all, "all notes");
    let wah = b.instance1("wah", &wah(), &[all]);
    let amp = b.instance1("preamp", &amp::preamp(0.15, 1.0, 1.5), &[wah]);
    let amp = b.instance1("speaker", &amp::speaker(0.3), &[amp]);
    let phase = b.instance("phaser", &phaser(), &[amp]);
    let room = b.instance("space", &parts::space(0.1, 0.3, 0.5), &phase);
    let out = b.instance("output", &parts::output(-3.0), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Strings", View::Scope, &["strike", "decay", "mute", "key click", "dynamics"], Some("key/string"));
    b.section("Pickups", View::Selector, &["pickups"], None);
    b.section("Wah", View::Filter, &["wah", "wah position", "wah touch", "wah peak"], Some("wah/pedal"));
    b.section("Amplifier", View::Eq, &["drive", "bass", "treble", "speaker"], Some("preamp/treble"));
    b.section("Space", View::Space, &["phaser", "room", "room size", "level"], Some("space/room"));
    b.build()
}

/// One key: a rubber tip slams the string onto an anvil, yarn damps it on
/// the way back.
fn key() -> Arc<Patch> {
    let mut b = B::new("key");
    let (note, trig, gate, dice) = (b.voice_note(), b.voice_trigger(), b.voice_gate(), b.voice_random());
    let vel = b.instance1("touch", &parts::touch(0.85), &[]);
    let strike = b.knob(pct("strike", 0.75, "The rubber tip: fresh and soft, or hardened and snappy."));
    let decay = b.knob(secs("decay", 5.0, 0.6, 14.0, "How long a held string rings."));
    let mute = b.knob(pct("mute", 0.0, "The mute slider: presses foam against the strings until only a pluck is left."));
    let click = b.knob(pct("key click", 0.4, "The clack when a key goes down and the string leaving the anvil."));

    // Leaning into the key stretches the string.
    let press = b.voice_pressure();
    let bend = b.scale(press, 0.5);
    let cents = b.scale(dice, 0.015);
    let note = b.sum(&[note, bend, cents]);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);
    let foam = b.ratio(mute, 1.0, 0.07);
    let decay = b.mul(decay, foam);
    // High strings are shorter and ring shorter.
    let from_middle = b.offset(note, -60.0);
    let shorter = b.ratio(from_middle, 1.0, 0.98);
    let decay = b.mul(decay, shorter);
    let damping = b.line(mute, 0.22, 0.85);
    let point = b.line(dice, 0.11, 0.115);
    let string = b.part(
        "string",
        "string",
        0,
        &[
            ("hz", hz),
            ("trig", trig),
            ("velocity", vel),
            ("gate", gate),
            ("position", point),
            ("hardness", strike),
            ("decay", decay),
            ("damping", damping),
        ],
        &[("noise", 0.12), ("stiffness", 0.06), ("release", 0.05), ("body", 0.0)],
    );
    let heard = b.instance1("pickups", &pickups(), &[string.first(), hz]);
    let loud = b.mul(click, vel);
    let down = b.scale(loud, 0.06);
    let down = b.part("key down", "click", 0, &[("trig", trig), ("level", down)], &[("tone", 1900.0), ("length", 0.006), ("noise", 0.6)]);
    let up = b.scale(loud, 0.04);
    let up = b.instance1("key up", &parts::let_go("key up", 1300.0, 0.012, 0.5), &[up]);
    let y = b.sum(&[heard, down.first(), up]);
    let y = b.instance1("key balance", &parts::key_balance(-0.5, 1.8), &[y]);
    b.output("out", y);
    b.build()
}

/// A pickup hears the string at one point. The wave passes it twice, on the
/// way to the end and back upside down, which cancels some overtones: that is
/// the sound of a pickup position.
fn pickups() -> Arc<Patch> {
    let mut b = B::new("pickups");
    let (x, hz) = (b.input("string"), b.input("hz"));
    let which = b.knob(choice(
        "pickups",
        2,
        &["neck", "bridge", "both", "out of phase"],
        "Neck is round, bridge is thin and biting, both is full, out of phase is hollow and nasal.",
    ));
    let (neck, bridge) = (0.29, 0.085);
    let mut heard = Vec::new();
    for (name, place) in [("neck", neck), ("bridge", bridge)] {
        let part = b.konst(place);
        let time = b.div(part, hz);
        let back = b.part(&format!("{name}: way back"), "delay", 0, &[("in", x), ("time", time)], &[]);
        let y = b.sub(x, back.first());
        heard.push(b.label(y, name));
    }
    let neck = b.pick(which, &[0.38, 0.0, 0.25, 0.38]);
    let bridge = b.pick(which, &[0.0, 0.7, 0.42, -0.6]);
    let (n, br) = (b.mul(heard[0], neck), b.mul(heard[1], bridge));
    let y = b.add(n, br);
    b.output("out", y);
    b.build()
}

/// A band-pass on a pedal. An envelope follower moves the pedal along with
/// the playing, the mod wheel is your foot.
fn wah() -> Arc<Patch> {
    let mut b = B::new("wah");
    let x = b.input("in");
    let amount = b.knob(pct("wah", 0.0, "Blends the wah in; at 0 the pedal is switched off."));
    let place = b.knob(pct("wah position", 0.25, "Where the pedal rests, heel to toe. The mod wheel pushes it further."));
    let touch = b.knob(pct("wah touch", 0.6, "How far your playing opens the pedal by itself."));
    let peak = b.knob(pct("wah peak", 0.6, "A gentle hump or a sharp vowel."));
    let level = b.part("follower", "follow", 0, &[("in", x)], &[("attack", 0.004), ("release", 0.16)]);
    let push = b.scale(level.first(), 4.5);
    let push = b.limit(push, 0.0, 1.0);
    let push = b.mul(push, touch);
    let wheel = b.mod_wheel();
    let at = b.sum(&[place, push, wheel]);
    let at = b.limit(at, 0.0, 1.0);
    let hz = b.ratio(at, 330.0, 2400.0);
    let sharp = b.line(peak, 0.35, 0.88);
    let pedal = b.part("pedal", "svf", 0, &[("in", x), ("cutoff", hz), ("resonance", sharp)], &[]);
    // Sharper is narrower, which needs making up for.
    let gain = b.line(peak, 1.3, 2.6);
    let wet = b.mul(pedal.out("band"), gain);
    let y = b.mix(x, wet, amount);
    b.output("out", y);
    b.build()
}

fn phaser() -> Arc<Patch> {
    let mut b = B::new("phaser");
    let x = b.input("in");
    let amount = b.knob(pct("phaser", 0.0, "A slow swirl of notches."));
    let mix = b.scale(amount, 0.5);
    let p = b.part("swirl", "phaser", 0, &[("left", x), ("right", x), ("mix", mix)], &[("rate", 0.4), ("stages", 4.0), ("feedback", 0.35), ("spread", 0.3)]);
    b.stereo_out(p.out("left"), p.out("right"));
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("sidewalk strut", &["funk", "classic"], &[("pickups", 2.0), ("strike", 0.85), ("drive", 0.2), ("speaker", 0.4), ("level", 1.0)]),
        p("talking pedal", &["funk", "wah"], &[("wah", 0.85), ("wah touch", 0.8), ("wah position", 0.12), ("strike", 0.85), ("drive", 0.25), ("dynamics", 1.2), ("level", -1.5)]),
        p("thin wire", &["bright", "nasal"], &[("pickups", 3.0), ("treble", 5.0), ("bass", -4.0), ("speaker", 0.1), ("drive", 0.05)]),
        p("round neck", &["warm", "soft"], &[("pickups", 0.0), ("strike", 0.35), ("treble", -4.0), ("bass", 2.0), ("key click", 0.15), ("room", 0.2), ("level", 2.0)]),
        p("foam rubber", &["muted", "percussive"], &[("mute", 0.75), ("strike", 0.9), ("key click", 0.7), ("treble", 3.0), ("drive", 0.25), ("level", 7.0)]),
        p("spinning strings", &["phaser", "seventies"], &[("phaser", 0.95), ("pickups", 1.0), ("drive", 0.3), ("bass", 2.0), ("room", 0.2), ("level", 1.0)]),
        p("overcooked", &["distorted", "lead"], &[("drive", 0.9), ("speaker", 1.0), ("pickups", 1.0), ("treble", 1.0), ("wah", 0.35), ("wah touch", 0.4), ("wah position", 0.5), ("level", -3.0)]),
        p("parlour clavichord", &["soft", "old", "intimate"], &[("pickups", 1.0), ("speaker", 0.0), ("drive", 0.0), ("strike", 0.45), ("bass", -3.0), ("treble", 2.0), ("room", 0.4), ("room size", 0.45), ("key click", 0.6), ("level", -2.5)]),
    ]
}
