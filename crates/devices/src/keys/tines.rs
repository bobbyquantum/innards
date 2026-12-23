//! tines: hammers on steel rods in front of pickups, then the amplifier.

use std::sync::Arc;

use innards_engine::{Patch, View, VoiceMode};

use super::amp;
use super::parts::{self, B, Craft, pct, secs};
use crate::{DeviceDef, Preset};

pub const DEF: DeviceDef = DeviceDef { id: "tines", build, presets };

fn build() -> Arc<Patch> {
    let mut b = B::new("tines");
    b.meta("keys", "Electric piano: bell-like when touched, barking when hit, with preamp, tremolo and chorus.", 0.13);
    b.voice_mode(VoiceMode::poly(16));

    let key = b.instance1("key", &key(), &[]);
    let all = b.voice_sum(key);
    let all = b.label(all, "all notes");
    let amp = b.instance1("preamp", &amp::preamp(0.12, 0.0, 1.0), &[all]);
    let amp = b.instance1("speaker", &amp::speaker(0.25), &[amp]);
    let trem = b.instance("tremolo", &amp::tremolo(0.25, 4.2, 1.0), &[amp]);
    let wide = b.instance("chorus", &amp::chorus(0.2), &trem);
    let room = b.instance("space", &parts::space(0.12, 0.4, 0.5), &wide);
    let out = b.instance("output", &parts::output(-5.0), &room);
    b.stereo_out(out[0], out[1]);

    b.section("Tines", View::Scope, &["bell", "hammer", "decay", "release", "dynamics"], Some("key/tine"));
    b.section("Pickup", View::Knobs, &["bark", "alignment", "wear"], None);
    b.section("Preamp", View::Eq, &["drive", "bass", "treble", "speaker"], Some("preamp/treble"));
    b.section("Movement", View::Knobs, &["tremolo", "tremolo rate", "tremolo pan", "chorus"], None);
    b.section("Room", View::Space, &["room", "room size", "level"], Some("space/room"));
    b.build()
}

/// Hammer, tine and pickup of one key.
fn key() -> Arc<Patch> {
    let mut b = B::new("key");
    let (note, trig, gate, dice) = (b.voice_note(), b.voice_trigger(), b.voice_gate(), b.voice_random());
    let vel = b.instance1("touch", &parts::touch(1.0), &[]);
    let bark = b.knob(pct("bark", 0.45, "How close the pickup sits: mellow from afar, snarling on hard notes up close."));
    let align = b.knob(pct("alignment", 0.42, "Tine right in front of the pickup is hollow and an octave up, off to the side it is round."));
    let bell = b.knob(pct("bell", 0.42, "The glassy ping at the start of each note."));
    let hammer = b.knob(pct("hammer", 0.45, "Soft rubber tips to worn hard ones."));
    let decay = b.knob(secs("decay", 7.0, 0.8, 18.0, "How long a held note rings."));
    let release = b.knob(secs("release", 0.2, 0.04, 2.0, "How quickly the damper stops it."));
    let wear = b.knob(pct("wear", 0.25, "Years on the road: every key gets its own tuning, tone and level."));

    let own = b.instance1("key lottery", &parts::key_lottery(), &[]);
    let odd = b.mul(own, wear);
    let cents = b.scale(odd, 0.07);
    let note = b.add(note, cents);
    let hz = b.instance1("pitch", &parts::pitch(), &[note]);
    let shift = b.scale(odd, 0.22);
    let align = b.sub(align, shift);
    let align = b.limit(align, 0.0, 1.0);
    let near = b.scale(odd, 0.15);
    let bark = b.add(bark, near);
    let bark = b.limit(bark, 0.0, 1.0);
    let uneven = b.line(dice, 1.0, 1.12);
    let bell = b.mul(bell, uneven);

    let tine = b.part(
        "tine",
        "epiano",
        0,
        &[
            ("hz", hz),
            ("trig", trig),
            ("velocity", vel),
            ("gate", gate),
            ("bark", bark),
            ("align", align),
            ("bell", bell),
            ("hardness", hammer),
            ("decay", decay),
            ("release", release),
        ],
        &[],
    );
    let even = b.instance1("key balance", &parts::key_balance(-1.0, 1.0), &[tine.first()]);
    b.output("out", even);
    b.build()
}

fn presets() -> Vec<Preset> {
    let p = Preset::new;
    vec![
        p("suitcase sunday", &["warm", "classic", "stereo"], &[("tremolo", 0.55), ("tremolo rate", 3.6), ("bark", 0.38), ("speaker", 0.45), ("bass", 2.0), ("chorus", 0.0), ("room", 0.18)]),
        p("glass petals", &["bright", "bell", "ballad"], &[("bell", 0.85), ("hammer", 0.75), ("bark", 0.2), ("alignment", 0.6), ("drive", 0.0), ("speaker", 0.0), ("treble", 5.0), ("bass", -2.0), ("chorus", 0.6), ("tremolo", 0.0), ("room", 0.3), ("room size", 0.7), ("level", -4.0)]),
        p("barking dog", &["funk", "gritty"], &[("bark", 0.92), ("alignment", 0.3), ("drive", 0.45), ("speaker", 0.7), ("dynamics", 1.3), ("tremolo", 0.0), ("chorus", 0.0), ("bass", -2.0), ("room", 0.08)]),
        p("smoke and velvet", &["dark", "soft", "soul"], &[("hammer", 0.12), ("bell", 0.12), ("bark", 0.3), ("alignment", 0.62), ("treble", -7.0), ("bass", 3.0), ("speaker", 0.6), ("tremolo", 0.2), ("tremolo pan", 0.0), ("room", 0.2), ("level", -3.0)]),
        p("hollow octave", &["hollow", "strange"], &[("alignment", 0.03), ("bark", 0.55), ("bell", 0.3), ("tremolo", 0.15), ("chorus", 0.35), ("room", 0.2), ("level", -1.5)]),
        p("burnt preamp", &["distorted", "lead"], &[("drive", 0.85), ("speaker", 1.0), ("bark", 0.6), ("bell", 0.2), ("treble", 2.0), ("bass", -3.0), ("tremolo", 0.0), ("chorus", 0.0), ("room", 0.15)]),
        p("slow lighthouse", &["ambient", "wide"], &[("decay", 16.0), ("release", 1.6), ("tremolo", 0.8), ("tremolo rate", 0.45), ("chorus", 0.7), ("hammer", 0.25), ("bark", 0.25), ("room", 0.7), ("room size", 1.0), ("level", -3.0)]),
        p("short keys", &["tight", "lofi"], &[("decay", 1.6), ("release", 0.06), ("wear", 0.8), ("drive", 0.3), ("speaker", 0.9), ("treble", -3.0), ("tremolo", 0.0), ("chorus", 0.15), ("room", 0.05), ("level", 2.0)]),
    ]
}
