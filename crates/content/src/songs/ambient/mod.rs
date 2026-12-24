//! "Nobody Winds the Tide Clock": a harbour at night that plays itself.
//!
//! Two devices were wired for this song and compose most of it: the
//! [`clock`] (melodies, from single held keys) and the [`harp`] (chords, from
//! single held keys). Five "waters" are the harmonic places both of them
//! know. The foghorn and the buoy never change their notes; the harmony
//! drifts underneath them and changes what they mean.
//!
//! D, open and cold → B♭ lydian → A, straining → almost nothing →
//! F♯ minor, warm, by way of the common tone C♯ → D lydian: the first key
//! again, with a light in it.

mod clock;
mod harp;
mod parts;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use innards_devices::samplers;
use innards_engine::Patch;
use innards_song::*;

use super::Song;
use crate::compose::*;

pub const SONG: Song = Song {
    id: "ambient",
    title: "Nobody Winds the Tide Clock",
    style: "Self-playing ambient",
    blurb: "A harbour at night. Open the Short Hand: one held key goes in, and chaos, dice and a memory write the melody.",
    hue: 0.53,
    build,
};

/// Where each part begins, in bars.
const CLOCK: f64 = 8.0;
const DROWNED: f64 = 18.0;
const UNDERTOW: f64 = 27.0;
const SLACK: f64 = 34.0;
const LAMPS: f64 = 37.0;
const EBB: f64 = 47.0;
const END: f64 = 57.0;

/// Points (bar, value) that jump instead of gliding.
fn jumps(s: &mut Composer, track: u64, device: u64, knob: &str, points: &[(f64, f32)]) {
    s.automate(track, device, knob, points);
    let name = knob.to_string();
    for p in &mut s.track(track).lane_mut(Target::Param { device, name }).points {
        p.hold = true;
    }
}

/// An instrument track with a patch of our own.
fn custom(s: &mut Composer, name: &str, patch: &Arc<Patch>, hue: f32) -> u64 {
    let t = s.p.add_track(name, TrackKind::Instrument, hue);
    s.p.set_instrument(t, patch);
    t
}

/// One key held through a whole section, let go a breath before the next.
fn hold(key: &str, bars: f64, vel: f32) -> Notes {
    vec![Note::new(0.0, bars * 4.0 - 0.05, self::key(key), vel)]
}

fn build() -> Project {
    let mut s = Composer::new(SONG.title, 56.0, "D", "dorian");
    s.p.notes = "Hold a key on Short Hand, Long Hand or Wind Harp and wait. Everything they play comes from their wiring: \
                 change `almanac` for another book of melodies, `water` for another harmony, `rust` for trouble."
        .into();
    for (bar, name) in [
        (0.0, "Low water"),
        (CLOCK, "The clock finds its voice"),
        (DROWNED, "The drowned street"),
        (UNDERTOW, "Undertow"),
        (SLACK, "Slack water"),
        (LAMPS, "Someone has lit the lamps"),
        (EBB, "Out with the tide"),
    ] {
        s.marker(bar, name);
    }

    // ---- spaces ------------------------------------------------------------
    let hall = s.bus("Night hall", 0.62);
    let h = s.fx(hall, "hall", "Pad halo");
    s.set(h, &[("mix", 1.0), ("decay", 9.0), ("low cut", 280.0), ("high cut", 6500.0), ("predelay", 0.06), ("width", 1.2)]);
    let halo = s.bus("Halo", 0.66);
    let sh = s.fx(halo, "shimmer", "Northern lights");
    s.set(sh, &[("mix", 1.0), ("decay", 7.0), ("low cut", 420.0), ("tone", 3800.0), ("shimmer", 0.55)]);
    let weather = s.bus("Weather", 0.58);
    let w = s.fx(weather, "cloud", "Memory of a minute ago");
    s.set(w, &[("mix", 1.0), ("low cut", 300.0), ("high cut", 6000.0), ("sparkle", 0.12)]);
    let ice = s.bus("Ice", 0.70);
    let fr = s.fx(ice, "freeze", "Pedal");
    s.set(fr, &[("live", -60.0), ("held", -2.0), ("low cut", 350.0), ("high cut", 5000.0), ("drift", 0.5)]);

    // ---- the harbour itself ---------------------------------------------------
    harbour(&mut s, hall);

    // ---- the self-playing instruments -------------------------------------------
    let tide_clock = clock::build();
    let wind_harp = harp::build();
    let waters = [(0.0, 0.0), (DROWNED, 1.0), (UNDERTOW, 2.0), (SLACK, 2.0), (LAMPS, 3.0), (EBB, 4.0)];

    let short = custom(&mut s, "Short hand", &tide_clock, 0.50);
    let d = s.instrument(short);
    s.set(d, &[("almanac", 29.0), ("glass", 0.4), ("material", 4.0), ("line", 11.0), ("memory", 3.0)]);
    for (bar, bars, key, name) in [
        (2.0, DROWNED - 2.0, "d5", "one held D"),
        (DROWNED, UNDERTOW - DROWNED, "a#4", "one held B♭"),
        (UNDERTOW, SLACK - UNDERTOW, "a4", "one held A"),
        (LAMPS + 2.0, EBB - LAMPS - 2.0, "f#5", "one held F♯"),
        (EBB, END - 2.0 - EBB, "d5", "one held D again"),
    ] {
        s.clip(short, bar, bars, name, bars, hold(key, bars, 0.8));
    }
    jumps(&mut s, short, d, "water", &waters);
    jumps(&mut s, short, d, "pace", &[(0.0, 1.0), (UNDERTOW, 2.0), (UNDERTOW + 4.0, 3.0), (LAMPS, 1.0)]);
    s.automate(short, d, "busy", &[
        (0.0, 0.16), (CLOCK, 0.32), (14.0, 0.55), (DROWNED, 0.38), (24.0, 0.5), (UNDERTOW, 0.4), (33.5, 0.95), (LAMPS, 0.12), (45.0, 0.2), (EBB, 0.6), (51.0, 0.5), (END - 2.0, 0.15),
    ]);
    s.automate(short, d, "brightness", &[(0.0, 3500.0), (14.0, 10_000.0), (DROWNED, 6000.0), (UNDERTOW, 4000.0), (33.5, 14_000.0), (LAMPS, 5000.0), (EBB, 12_000.0), (END - 2.0, 3000.0)]);
    s.automate(short, d, "rust", &[(0.0, 0.0), (UNDERTOW, 0.05), (33.5, 0.7), (LAMPS, 0.0)]);
    s.automate(short, d, "glass", &[(0.0, 0.15), (CLOCK, 0.3), (DROWNED, 0.8), (UNDERTOW, 0.35), (33.0, 0.05), (LAMPS, 0.7), (END - 2.0, 0.9)]);
    s.automate(short, d, "register", &[(0.0, 0.0), (UNDERTOW, -5.0), (33.5, 10.0), (SLACK, 0.0)]);
    s.automate(short, d, "turbulence", &[(0.0, 0.4), (UNDERTOW, 0.6), (33.0, 1.0), (LAMPS, 0.4)]);

    let long = custom(&mut s, "Long hand", &tide_clock, 0.46);
    let d = s.instrument(long);
    s.set(d, &[("almanac", 29.0), ("glass", 0.65), ("material", 5.0), ("line", 7.0), ("memory", 2.0), ("reach", 7.0), ("ring", 12.0), ("low cut", 70.0), ("edge", 0.35), ("tide", 0.5)]);
    for (bar, bars, key, name) in [
        (CLOCK + 2.0, DROWNED - CLOCK - 2.0, "d3", "one held D"),
        (DROWNED, UNDERTOW - DROWNED, "a#2", "one held B♭"),
        (UNDERTOW, SLACK - UNDERTOW, "a2", "one held A"),
        (EBB, 6.0, "d3", "one held D again"),
    ] {
        s.clip(long, bar, bars, name, bars, hold(key, bars, 0.8));
    }
    jumps(&mut s, long, d, "water", &waters);
    jumps(&mut s, long, d, "pace", &[(0.0, 0.0), (UNDERTOW + 3.0, 1.0), (LAMPS, 0.0)]);
    s.automate(long, d, "busy", &[(CLOCK, 0.3), (DROWNED, 0.45), (UNDERTOW, 0.45), (33.5, 0.8), (EBB, 0.6), (53.0, 0.4)]);
    s.automate(long, d, "register", &[(0.0, 0.0), (SLACK, 0.0), (EBB, 7.0)]);
    s.automate(long, d, "rust", &[(CLOCK, 0.0), (UNDERTOW, 0.2), (33.5, 0.8), (LAMPS, 0.0)]);

    let harp = custom(&mut s, "Wind harp", &wind_harp, 0.42);
    let d = s.instrument(harp);
    for (bar, bars, key, name) in [
        (3.0, DROWNED - 3.0, "d3", "wind on D"),
        (DROWNED, UNDERTOW - DROWNED, "a#2", "wind on B♭"),
        (UNDERTOW, SLACK - UNDERTOW, "a2", "wind on A"),
        (LAMPS, EBB - LAMPS, "f#3", "wind on F♯"),
        (EBB, END - 3.0 - EBB, "d3", "wind on D again"),
    ] {
        s.clip(harp, bar, bars, name, bars, hold(key, bars, 0.8));
    }
    jumps(&mut s, harp, d, "water", &waters);
    s.automate(harp, d, "wind", &[(0.0, 0.3), (CLOCK, 0.45), (DROWNED, 0.6), (UNDERTOW, 0.5), (33.5, 1.0), (LAMPS, 0.3), (EBB, 0.6), (END - 3.0, 0.25)]);
    s.automate(harp, d, "whistle", &[(0.0, 2.0), (DROWNED, 4.0), (UNDERTOW, 3.0), (33.5, 9.0), (LAMPS, 2.0), (EBB, 5.0)]);

    // ---- depth and grit ------------------------------------------------------------
    let deep = s.synth("The deep", "subline", "deep end", 0.68);
    s.tweak(deep, &[("attack", 2.2), ("release", 2.5), ("sustain", 1.0), ("grit", 0.0), ("velocity", 0.6)]);
    s.clip(deep, 4.0, DROWNED - 4.0, "breath in D", 7.0, mel("d1:10 .:2 d1:9 a1:3 .:4"));
    s.clip(deep, DROWNED, 9.0, "under the street", 9.0, mel("a#1:10 .:2 a#1:7 a1:5 a#1:10 .:2"));
    s.clip(deep, UNDERTOW, 7.0, "pull", 7.0, mel("a1:11 .:1 a1:7 g1:4 a1:4.8 .:.2"));
    s.clip(deep, LAMPS, 9.0, "under the lamps", 9.0, mel("f#1:7 .:1 d1:3.8 .:.2 c#2:3.8 .:.2 b1:3.8 .:.2 a1:3.8 .:.2 g1:3.8 .:.2 f#1:3.8 .:.2 b1:3.8 .:.2"));
    s.clip(deep, EBB - 1.0, 8.0, "last breath", 8.0, mel("d1:14 .:3 d1:12"));

    let hull = s.synth("Hull", "tangle", "harbour", 0.03);
    s.clip(hull, 1.0, DROWNED - 1.0, "steel, waiting", 17.0, mel("d2:27.9 .:2 d2:36"));
    s.clip(hull, DROWNED, 9.0, "steel, leaning", 9.0, mel("a#1:35.8"));
    s.clip(hull, UNDERTOW, 7.0, "steel, straining", 7.0, mel("a1:27.6"));
    s.clip(hull, EBB + 1.0, 7.0, "steel, at rest", 7.0, mel("d2:26"));

    let choir = s.synth("Rust choir", "tangle", "rust choir", 0.99);
    s.clip(choir, UNDERTOW, 7.0, "voices in the plates", 7.0, mel("a2:12 a#2:8 (a2 c#3):7.6"));

    // ---- frozen shore ------------------------------------------------------------
    let shore = custom(&mut s, "Frozen shore", &samplers::grains("Frozen shore", "factory/textures/glass garden"), 0.56);
    s.clip(shore, DROWNED, 9.0, "ice on B♭", 9.0, mel("(f4 a4):16 (e4 a4):8 (d4 a4):11"));
    s.clip(shore, EBB, 8.0, "ice on D", 8.0, mel("(f#4 a4):14 (e4 a4):14"));
    let wreck = custom(&mut s, "Wreckage", &samplers::grains("Wreckage", "factory/textures/bow travel"), 0.96);
    s.clip(wreck, UNDERTOW + 1.0, 6.0, "wood and wire", 6.0, mel("a3:12 (a3 a#3):11.6"));

    // Under the water a church still keeps the hour.
    let church = s.synth("Drowned church", "bells", "village tower", 0.60);
    let e = s.fx(church, "convolve", "Under the river");
    s.set(e, &[("mix", 0.55)]);
    let e = s.fx(church, "eq", "");
    s.set(e, &[("low cut", 150.0), ("high cut", 2600.0)]);
    s.clip(church, DROWNED + 1.0, 8.0, "seven, or eight", 8.0, mel("f3:4.2! f3:4? f3:4.1 f3:3.9? f3:4 a3:4.1? f3:4 .:3.7"));
    s.clip(church, 53.0, 3.0, "one", 3.0, mel("d3:8"));

    // ---- a tune, twice ------------------------------------------------------------
    let far = s.synth("Far window", "mallets", "bowed metal", 0.14);
    s.clip(far, CLOCK + 2.0, 8.0, "the tune, from far away", 8.0, mel("a4:3 d5:1 | e5:3.5 .:.5 | f5:2 e5:1 d5:1 | b4:3.6 .:.4 | a4:3 d5:1 | e5:2 a5:2 | f5:3 e5:1 | e5:3.8"));
    s.clip(far, 52.0, 3.0, "the tune, unfinished", 3.0, mel("a4:3 d5:1 | e5:4 | a4:3.5"));

    let lamps = s.synth("Lamps", "ensemble.strings", "velvet curtain", 0.10);
    // The seventh is A over G: the cello rests on C♯ there, and a D beside it
    // would rub.
    let chords = ["F#m9", "F#m9", "Dmaj9", "A/C#", "Bm9", "F#m7", "A/G", "D/F#", "Bm9", "E"];
    s.clip(lamps, LAMPS, 10.0, "ten windows", 10.0, voicing(&chords, 58, 4.0));
    s.clip(lamps, EBB, 3.0, "one still burning", 3.0, mel("(d3 a3 f#4 a4):11.5"));

    let cello = s.synth("Cello", "bowed", "lonely cello", 0.07);
    s.clip(cello, LAMPS + 2.0, 10.0, "the tune, sung", 10.0, mel(
        "c#4:3 f#4:1 | g#4:3.5 .:.5 | a4:2 g#4:1 f#4:1 | e4:3 c#4:.8 .:.2 | c#4:3 f#4:1 | a4:1 d5:3~ | c#5:3 b4:1 | g#4:4 | a4:6? .:2",
    ));

    s.p.artist = "innards".into();
    let m = s.fx(MASTER, "master", "Quiet and open");
    s.set(m, &[("ceiling", -1.5), ("air", 2.0)]);

    // ---- balance ---------------------------------------------------------------
    s.mix(short, -5.0, 0.0);
    s.mix(long, -6.0, 0.0);
    s.mix(harp, -17.0, 0.0);
    s.mix(deep, -11.0, 0.0);
    // B♭ is where small rooms boom.
    s.lane(deep, Target::Gain, &[(DROWNED - 0.2, -11.0), (DROWNED, -14.5), (UNDERTOW, -14.0), (UNDERTOW + 1.0, -11.0), (LAMPS, -12.0)]);
    s.mix(hull, -12.0, 0.0);
    s.mix(choir, -9.0, 0.0);
    s.mix(shore, -12.0, 0.0);
    s.mix(wreck, -8.0, 0.0);
    s.mix(church, 1.0, -0.2);
    s.mix(far, -11.5, 0.35);
    s.mix(lamps, -7.0, 0.0);
    s.mix(cello, -2.0, -0.1);
    for (t, to_hall, to_halo, to_weather) in [
        (short, -12.0, -18.0, -14.0),
        (long, -12.0, -60.0, -18.0),
        (harp, -10.0, -16.0, -60.0),
        (choir, -14.0, -60.0, -60.0),
        (church, -8.0, -60.0, -14.0),
        (far, -4.0, -10.0, -60.0),
        (lamps, -12.0, -20.0, -60.0),
        (cello, -10.0, -22.0, -60.0),
    ] {
        for (bus, db) in [(hall, to_hall), (halo, to_halo), (weather, to_weather)] {
            if db > -50.0 {
                s.send(t, bus, db);
            }
        }
    }
    for t in [short, long, harp, choir] {
        s.send(t, ice, 0.0);
    }
    jumps(&mut s, ice, fr, "freeze", &[(0.0, 0.0), (SLACK - 0.2, 1.0), (LAMPS + 2.0, 0.0)]);
    s.lane(ice, Target::Gain, &[(SLACK - 0.2, -60.0), (SLACK, -10.0), (SLACK + 1.0, -15.0), (SLACK + 2.2, -30.0), (LAMPS + 1.5, -60.0)]);

    // The undertow swells, tears off, and the lamps glow and go out again.
    let swell = |s: &mut Composer, t: u64, from: f32, to: f32, after: f32| {
        s.lane(t, Target::Gain, &[(UNDERTOW, from), (UNDERTOW + 4.0, from + (to - from) * 0.35), (SLACK - 0.05, to), (SLACK + 0.1, after)]);
    };
    swell(&mut s, short, -5.0, 0.0, -5.0);
    swell(&mut s, long, -6.0, 0.0, -6.0);
    swell(&mut s, harp, -17.0, -8.0, -17.0);
    swell(&mut s, hull, -12.0, -4.0, -12.0);
    swell(&mut s, choir, -20.0, -3.0, -30.0);
    swell(&mut s, wreck, -18.0, -2.0, -30.0);
    for (t, d) in [short, long, harp].map(|t| (t, s.instrument(t))) {
        let leave = if t == harp { 6.0 } else { 9.0 };
        jumps(&mut s, t, d, "leave", &[(0.0, leave), (SLACK - 0.5, 0.35), (LAMPS, leave)]);
    }
    // The ebb takes everything with it, the clocks last.
    s.lane(short, Target::Gain, &[(EBB, -7.0), (52.0, -9.0), (END - 2.0, -14.0)]);
    s.lane(long, Target::Gain, &[(EBB, -9.0), (EBB + 6.0, -14.0)]);
    s.lane(harp, Target::Gain, &[(EBB, -17.0), (END - 3.0, -24.0)]);
    s.automate(hall, h, "decay", &[(0.0, 9.0), (END - 3.0, 9.0), (END - 0.5, 4.0)]);
    for t in [hall, halo, weather] {
        s.lane(t, Target::Gain, &[(SLACK - 0.02, 0.0), (SLACK + 0.2, -15.0), (LAMPS - 0.5, -12.0), (LAMPS + 0.5, 0.0)]);
    }
    // The cello comes in under its breath and only sings out at the top of the tune.
    s.lane(cello, Target::Gain, &[(LAMPS + 2.0, -8.0), (41.0, -4.0), (44.0, -1.0), (45.0, -1.5), (EBB, -5.0), (EBB + 2.0, -9.0)]);
    s.lane(lamps, Target::Gain, &[(LAMPS, -12.0), (40.0, -9.5), (44.0, -4.5), (46.0, -7.0), (EBB, -9.0), (50.0, -16.0)]);
    s.finish()
}

/// Surf, a buoy and a foghorn.
fn harbour(s: &mut Composer, hall: u64) {
    let surf = s.audio("Surf", 0.60);
    // (bar, bars, loudness, how slowly the recording runs)
    let waves = [
        (0.0, 3.2, 0.0, 0.42), (2.4, 3.0, -4.0, 0.5), (4.6, 3.6, -1.0, 0.38), (7.4, 3.0, -7.0, 0.45), (10.5, 3.4, -9.0, 0.4),
        (14.0, 3.0, -8.0, 0.5), (17.0, 3.6, -3.0, 0.36), (20.5, 3.2, -9.0, 0.44), (24.5, 3.4, -7.0, 0.4), (28.0, 3.0, -5.0, 0.5),
        (30.4, 3.55, 4.0, 0.36), (36.0, 3.2, -11.0, 0.4), (39.0, 3.0, -13.0, 0.45), (43.5, 3.2, -11.0, 0.4), (46.5, 3.6, -4.0, 0.38),
        (49.5, 3.2, -5.0, 0.44), (52.0, 3.4, -2.0, 0.38), (54.3, 2.7, -1.0, 0.42),
    ];
    for (k, (bar, bars, db, rate)) in waves.into_iter().enumerate() {
        let c = s.sample(surf, bar, bars, "factory/fx/rain", db);
        if let Some(c) = s.p.clip_mut(c)
            && let Content::Audio(a) = &mut c.content
        {
            c.name = "Wave".into();
            a.rate = rate;
            a.start = (k % 3) as f64 * 0.7;
            a.fade_in = 4.5 + (k % 4) as f32 * 0.7;
            a.fade_out = 6.0 + (k % 3) as f32;
        }
    }
    // Rain slowed to a third is a patter of single drops; smeared, it is water.
    let e = s.fx(surf, "blur", "Fog bank");
    s.set(e, &[("time", 0.35), ("mix", 0.75)]);
    let q = s.fx(surf, "eq", "");
    s.set(q, &[("low cut", 160.0), ("high freq", 3000.0), ("high gain", 3.0), ("high cut", 14_000.0)]);
    s.mix(surf, -5.0, 0.0);
    s.lane(surf, Target::Pan, &[(0.0, -0.4), (6.0, 0.3), (14.0, -0.3), (24.0, 0.4), (34.0, -0.2), (46.0, 0.3), (57.0, -0.4)]);

    let air = s.audio("Night air", 0.64);
    for k in 0..8 {
        let bar = k as f64 * 7.2;
        let c = s.sample(air, bar, (END - bar).min(7.8), "factory/fx/night air", 0.0);
        if let Some(c) = s.p.clip_mut(c)
            && let Content::Audio(a) = &mut c.content
        {
            a.rate = 0.21;
            a.fade_in = 2.6;
            a.fade_out = if k == 7 { 9.0 } else { 2.6 };
        }
    }
    s.mix(air, -17.0, 0.0);

    let far = s.audio("Below", 0.72);
    s.sample(far, SLACK - 0.746, 0.76, "factory/fx/reverse crash long", -14.0);
    s.sample(far, SLACK, 1.0, "factory/fx/impact deep", -4.0);
    s.sample(far, CLOCK - 0.746, 0.76, "factory/fx/reverse crash long", -22.0);
    s.sample(far, EBB, 1.0, "factory/fx/impact deep", -10.0);
    let q = s.fx(far, "eq", "");
    s.set(q, &[("high cut", 5000.0)]);
    s.mix(far, -14.0, 0.0);
    s.send(far, hall, -8.0);

    // The buoy knows two notes, and no bar lines.
    let buoy = s.synth("Buoy", "bells", "hand bell", 0.18);
    let rock = |hits: &[(f64, &str, f32)]| -> Notes { hits.iter().map(|(at, k, v)| Note::new(*at, 2.0, key(k), *v)).collect() };
    let one = rock(&[(0.0, "a4", 0.5), (1.35, "e5", 0.32), (2.1, "a4", 0.2), (6.4, "e5", 0.4), (7.3, "a4", 0.25)]);
    let two = rock(&[(0.0, "e5", 0.45), (0.8, "a4", 0.3), (4.9, "a4", 0.42), (6.55, "e5", 0.22), (7.0, "a4", 0.15)]);
    for (bar, which) in [(1.0, &one), (6.0, &two), (12.5, &one), (20.0, &two), (25.5, &one), (30.0, &two), (31.5, &one), (34.9, &one), (44.0, &one), (50.0, &two), (54.0, &one)] {
        s.clip(buoy, bar, 2.2, "swell", 2.2, which.clone());
    }
    s.mix(buoy, -3.0, -0.65);
    s.send(buoy, hall, -6.0);

    let horn = s.synth("Foghorn", "horns", "sunday bandstand", 0.05);
    s.tweak(horn, &[("attack", 0.35), ("release", 0.6), ("punch", 0.0), ("brass", 0.45), ("room", 0.6), ("room size", 1.0), ("scoop", 0.6)]);
    for bar in [5.0, 13.0, 23.0, 29.0, 34.6, 48.0, 54.4] {
        s.clip(horn, bar, 2.0, "horn", 2.0, mel("d2:3 a1:2.5~"));
    }
    s.mix(horn, -14.0, 0.55);
    // In the slack it comes from the other side of the bay.
    s.lane(horn, Target::Gain, &[(34.0, -14.0), (34.3, -19.0), (36.5, -19.0), (40.0, -14.0)]);
    s.lane(horn, Target::Pan, &[(SLACK - 0.5, 0.55), (SLACK, -0.2), (SLACK + 3.0, -0.2), (SLACK + 4.0, 0.55)]);
    s.send(horn, hall, -3.0);
}
