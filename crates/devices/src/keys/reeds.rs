//! reeds: steel reeds next to a charged plate, through a small amplifier.

use std::sync::Arc;

use innards_engine::{Patch, View, VoiceMode};

use super::amp;
use super::parts::{self, B, Craft, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "reeds", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("reeds");
    b.meta("keys", "Reed electric piano: nasal and sweet when played softly, growling when dug into.", 0.05);
    b.voice_mode(VoiceMode::poly(16));

    let key = b.instance1("key", &key(), &[]);
    let all = b.voice_sum(key);
    let all = b.label(all, "all notes");
    let amp = b.instance1("preamp", &amp::preamp(0.4, -1.5, 2.5), &[all]);
    let amp = b.instance1("speaker", &amp::speaker(0.7), &[amp]);
    let trem = b.instance("tremolo", &amp::tremolo(0.3, 5.6, 0.0), &[amp]);
    let wide = b.instance("chorus", &amp::chorus(0.0), &trem);
    let room = b.instance("space", &parts::space(0.2, 0.35, 0.5), &wide);
    let out = b.instance("output", &parts::output(-1.5), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Reeds", View::Scope, &["growl", "clank", "hammer", "dynamics"], Some("key/reed"));
    b.section("Length", View::Knobs, &["decay", "release", "wear"], None);
    b.section("Amplifier", View::Eq, &["drive", "bass", "treble", "speaker"], Some("preamp/treble"));
    b.section("Movement", View::Knobs, &["tremolo", "tremolo rate", "tremolo pan", "chorus"], None);
    b.section("Room", View::Space, &["room", "room size", "level"], Some("space/room"));
    b.build()
}

/// Hammer, reed and plate of one key.
fn key() -> Arc<Patch> {
    let mut b = B::new("key");
    let (note, trig, gate, dice) = (b.voice_note(), b.voice_trigger(), b.voice_gate(), b.voice_random());
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let growl = b.knob(pct("growl", 0.82, "How close the plate sits to the reed: the harder you play, the more it snarls."));
    let clank = b.knob(pct("clank", 0.3, "Metallic overtones in the attack."));
    let hammer = b.knob(pct("hammer", 0.5, "Soft felt to compressed, hard felt."));
    let decay = b.knob(secs("decay", 7.0, 0.5, 16.0, "How long a held note rings."));
    let release = b.knob(secs("release", 0.12, 0.03, 1.5, "How quickly the damper stops it."));
    let wear = b.knob(pct("wear", 0.35, "Solder filed off the reeds by hand: every key gets its own tuning and bite."));

    let own = b.instance1("key lottery", &parts::key_lottery(), &[]);
    let odd = b.mul(own, wear);
    let cents = b.scale(odd, 0.09);
    let note = b.add(note, cents);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);
    let bite = b.scale(odd, 0.25);
    let uneven = b.scale(dice, 0.03);
    let growl = b.sum(&[growl, bite, uneven]);
    let growl = b.limit(growl, 0.0, 1.0);

    let reed = b.part(
        "reed",
        "epiano",
        1,
        &[
            ("hz", hz),
            ("trig", trig),
            ("velocity", vel),
            ("gate", gate),
            ("bark", growl),
            ("bell", clank),
            ("hardness", hammer),
            ("decay", decay),
            ("release", release),
        ],
        &[("align", 0.3)],
    );
    let even = b.instance1("key balance", &parts::key_balance(0.0, 2.6), &[reed.first()]);
    b.output("out", even);
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("back of the bus", &["classic", "soul"], &[("growl", 0.5), ("tremolo", 0.5), ("speaker", 0.8), ("drive", 0.25), ("level", -1.5)]),
        p("preacher", &["gritty", "gospel"], &[("growl", 0.85), ("drive", 0.6), ("dynamics", 1.3), ("tremolo", 0.0), ("bass", 2.0), ("room", 0.3), ("room size", 0.6), ("level", -2.0)]),
        p("clean contact", &["clean", "bright"], &[("drive", 0.0), ("speaker", 0.1), ("growl", 0.35), ("clank", 0.5), ("treble", 3.0), ("chorus", 0.45), ("tremolo", 0.0), ("room", 0.15), ("level", -4.5)]),
        p("rainy window", &["soft", "dark", "intimate"], &[("growl", 0.15), ("hammer", 0.1), ("clank", 0.05), ("treble", -6.0), ("bass", 2.0), ("drive", 0.15), ("tremolo", 0.35), ("tremolo rate", 4.2), ("room", 0.35), ("room size", 0.55), ("level", -5.5)]),
        p("torn cone", &["distorted", "lead"], &[("drive", 0.95), ("speaker", 1.0), ("growl", 0.75), ("bass", -4.0), ("treble", 3.0), ("tremolo", 0.0), ("room", 0.12), ("level", -3.5)]),
        p("school corridor", &["lofi", "detuned"], &[("wear", 1.0), ("clank", 0.6), ("decay", 2.2), ("speaker", 1.0), ("treble", -2.0), ("bass", -4.0), ("room", 0.6), ("room size", 0.75), ("tremolo", 0.0), ("level", 2.5)]),
        p("choppy water", &["rhythmic", "tremolo"], &[("tremolo", 0.95), ("tremolo rate", 7.0), ("drive", 0.4), ("growl", 0.6), ("tremolo pan", 0.35), ("level", 1.5)]),
        p("two amps", &["wide", "warm"], &[("tremolo", 0.6), ("tremolo pan", 1.0), ("tremolo rate", 2.8), ("chorus", 0.5), ("drive", 0.35), ("release", 0.35), ("room", 0.3)]),
    ]
}
