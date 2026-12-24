//! Umbrella on the Radiator: lo-fi hip hop in F, 76 bpm.
//!
//! The tune sits on a bass line that falls by semitones for two bars at a
//! time (D D♭ C B B♭ A A♭ G): every second chord is the tritone substitute
//! of the dominant one expects. The middle part is a record in F minor, cut
//! up on the keys. Outside all of it is the rain, which never goes through
//! the "Record player" bus and so goes on when the music stops.

use innards_devices::samplers::{Character, PLAIN, slices, with_character};
use innards_dsp::Zone;
use innards_song::file::FACTORY;
use innards_song::*;

use super::Song;
use crate::compose::*;
use crate::factory;

pub const SONG: Song = Song {
    id: "lofi",
    title: "Umbrella on the Radiator",
    style: "Lo-fi hip hop",
    blurb: "A tune on worn electric pianos while it rains. Open the chopped record and the crate of odds and ends, and play them yourself.",
    hue: 0.09,
    build,
};

const BPM: f64 = 76.0;

// Sections, in bars.
const TUNE: f64 = 4.0;
const AGAIN: f64 = 12.0;
const RECORD: f64 = 20.0;
const SOLO: f64 = 24.0;
const HOME: f64 = 32.0;
const LAST: f64 = 40.0;
const RAIN: f64 = 44.0;
const END: f64 = 50.0;

// ---- harmony -------------------------------------------------------------------

/// A bar holds two chords: one on the first beat, one pushed ahead of the
/// fourth. Four voices without the root; read down the columns to see how
/// little each of them moves.
type Bar = [[u8; 4]; 2];

const TUNE_CHORDS: [Bar; 8] = [
    [[53, 57, 60, 62], [53, 57, 60, 62]], // B♭maj9
    [[55, 58, 61, 65], [55, 57, 61, 65]], // A7♭9♯5     E♭9♯11
    [[53, 57, 60, 62], [53, 56, 59, 63]], // Dm7        D♭9
    [[51, 55, 58, 62], [51, 53, 57, 61]], // Cm9        B9♯11
    [[50, 53, 57, 60], [50, 53, 57, 60]], // B♭maj9
    [[52, 55, 60, 62], [54, 58, 60, 65]], // Am11       A♭13
    [[53, 57, 58, 62], [52, 57, 58, 62]], // Gm9        C13
    [[52, 55, 57, 60], [51, 54, 57, 62]], // Fmaj9      F13♭9
];

/// The solo: F minor and its neighbours, then through E♭ back to the tune.
const SOLO_CHORDS: [Bar; 8] = [
    [[51, 55, 56, 60], [51, 55, 56, 60]], // Fm9
    [[49, 53, 56, 60], [49, 53, 55, 60]], // B♭m9       E♭13
    [[48, 51, 55, 58], [48, 51, 55, 58]], // A♭maj9
    [[48, 51, 53, 56], [48, 53, 56, 63]], // D♭maj9
    [[49, 53, 58, 60], [52, 56, 58, 63]], // Gm11♭5     C7♯9♯5
    [[56, 60, 63, 67], [56, 58, 62, 66]], // Fm9        E9♯11
    [[55, 58, 62, 65], [55, 58, 62, 65]], // E♭maj9     Cm11
    [[53, 57, 61, 63], [53, 57, 61, 63]], // B9♯11, and the plug is pulled
];

/// G♭maj9 instead of the F one waits for.
const DETOUR: Bar = [[53, 56, 58, 61], [53, 56, 58, 61]];

/// How the left hand plays a bar: (beat, length, first voice, last voice,
/// which chord, velocity).
type Hand = &'static [(f64, f64, usize, usize, usize, f32)];

const LAZY: Hand = &[(0.0, 2.3, 0, 4, 0, 0.62), (2.5, 1.4, 0, 4, 1, 0.54)];
const ROCKING: Hand = &[(0.0, 2.35, 0, 2, 0, 0.6), (0.5, 0.9, 2, 4, 0, 0.5), (1.75, 0.55, 2, 4, 0, 0.36), (2.5, 1.4, 0, 3, 1, 0.55), (2.75, 0.9, 3, 4, 1, 0.42)];
const PUSHED: Hand = &[(0.0, 1.2, 0, 4, 0, 0.6), (1.5, 0.3, 1, 4, 0, 0.36), (2.5, 0.85, 0, 4, 1, 0.58), (3.5, 0.4, 1, 4, 1, 0.38)];
const HELD: Hand = &[(0.0, 3.9, 0, 4, 0, 0.5)];

/// Play bars of chords, each in its own manner.
fn comp(bars: &[Bar], hands: &[Hand]) -> Notes {
    let mut out = Vec::new();
    for (i, bar) in bars.iter().enumerate() {
        for &(at, len, from, to, which, vel) in hands[i % hands.len()] {
            out.extend(bar[which][from..to].iter().enumerate().map(|(v, k)| {
                // The top voice sings a little, the ones inside stay back.
                let vel = if from + v == 3 { vel * 1.08 } else { vel * 0.94 };
                Note::new(4.0 * i as f64 + at, len, *k, vel)
            }));
        }
    }
    out.strum(0.018).human(0.012, 0.08, 31)
}

// ---- melody ---------------------------------------------------------------------

/// The tune: down through the pentatonic, back up, and a note that stays
/// while the harmony turns under it.
const HOOK: &str = "
    .:.5 d5 c5:.75! a4 f4:.5? g4 a4:2.25 .:2.25
    .:.5 f5 e5:.75! c5 g4:.5? g#4 a#4:2 g4:.5 .:.5? f4:1.5";
/// The same with a few more fingers in it.
const HOOK_AGAIN: &str = "
    .:.25 c5? d5:.5 c5:.75! a4:.5 g4:.25? f4:.5 g4 a4:1.5 c5:.5? a4:1 .:1.5
    .:.25 e5? f5:.5 e5:.75! c5 g4:.5? g#4 a#4:2 g4:.5 .:.5 f4:1 g4:.5?";
const ANSWER: &str = "
    .:.5 d5 c5:.75! a4 f4:.5? g4 c5:2 d5:.5? e5 f5:1! d5:1.5 c5:.5 a4 g4? a4 c5 g4:2.5 .:2";
/// Second time round it climbs over the top before it lands.
const ANSWER_UP: &str = "
    .:.5 d5 c5:.75! a4 f4:.5? g4 c5:2 d5:.5? e5 f5:1! d5 f5:.5 a5:.75! g5:.25? e5:.5 d5? c5 a4:2.5 .:2";
/// The last time it lands on the wrong chord, beautifully.
const ANSWER_LAST: &str = "
    .:.5 d5 c5:.75! a4 f4:.5? g4 c5:2 d5:.5? e5 f5:1! d5:1.5 c5:.5 a4 g4? a4 g4:1 f4:2 .:2";

/// The hook in minor, then a story of its own: it asks, climbs, cries out in
/// bar five and comes down by semitones.
const STORY: &str = "
    .:.5 c5 a#4:.75 g4 d#4:.5? f4 g4:2 .:.5 a#4:.25? c5 d#5:.5 f5:.25 d#5? c5:1.5 .:.5
    d#5:.25 g5 a#5:.75! g5:.25? g#5 g5? f5:1.25 d#5:.25? f5 g#5:1.25! c6:.5 a#5? c6
    c#6:1.5! c6:.25 a#5 g5 f5 e5:.5 .:.25 g#5 a#5 b5~? c6:1.5! g#5:.5 g5 f#5:.75 d5:.25? f5:2
    d5:.5 a#4? c5 d5 c#5:3 .:1.5";

const GUITAR_ANSWERS: &str = "
    .:4 | .:2.25 c5:.25 a4? g4 f4:.5 a4:.25? g4 | .:4 | .:2.75 a4:.25? c#5 d#5:.5 .:.25
    .:4 | .:4 | .:4 | .:1 e4:.25? g4 c5:.5 a4:.25? c5 d5:.5 c5:.25 a4 f#4? d#4";

/// Off the beat, muted, high: what a guitarist does behind a singer.
const GUITAR_TICKS: &str = "
    .:1.5 (c5 f5):.25? . (c5 f5) .:1.75 | .:1.5 (c#5 f5):.25? . (c#5 f5) .:1.75
    .:1.5 (c5 e5):.25? . (c5 e5) .:1.75 | .:1.5 (a#4 d5):.25? . (a#4 d5) .:1.75
    .:1.5 (a4 d5):.25? . (a4 d5) .:1.75 | .:1.5 (g4 c5):.25? . (g4 c5) .:1.75
    .:1.5 (a4 d5):.25? . (a4 d5) .:1.75 | .:1 e4:.25? g4 c5:.5 a4:.25? c5 d5:.5 c5:.25 a4 f#4? d#4";

/// Two inner lines of the tune, slowed down until they can be sung.
const LONG_LINE: &str = "
    c4:4 | c#4:4 | c4:2.5 b3:1.5 | a#3:2.5 a3:1.5 | a3:4 | g3:2.5 f#3:1.5 | f3:2.5 e3:1.5 | e3:2.5 d#3:1.5";
const LONG_LINE_ABOVE: &str = "
    f4:4 | f4:4 | d4:2.5 d#4:1.5 | d4:2.5 c#4:1.5 | d4:4 | c4:4 | d4:4 | c4:2.5 d4:1.5";

// ---- bass -----------------------------------------------------------------------

const BASS: &str = "
    a#1:1.25! .:.25 f2:.5? . a#1:.75 .:.25 d2? f2
    a1:1.25! .:.25 a1? . .:.5 d#2:1! .:.25 d#2?
    d2:1.25! .:.25 a1:.5? . c#2:1! .:.25 c#2?
    c2:1.25! .:.25 g1:.5? . b1:1! .:.25 b1?
    a#1:1.5! d2:.5? f2 a#1:.75 .:.25 f2? a#1?
    a1:1.25! .:.25 e2:.5? . g#1:1! .:.25 d#2?
    g1:1.25! .:.25 d2:.5? . c2:.75! .:.25 g1? e1
    f1:1.5! c2:.5? . f2:.75! .:.25 a1:.5";
/// Later he has had some coffee.
const BASS_WALKS: &str = "
    a#1:1.25! .:.25 f2:.5? a2:.25? .:.25 a#1:.75 .:.25 d2? f2
    a1:1.25! .:.25 g2:.5 a2:.25? .:.25 d#2:.75! .:.25 a2? e2
    d2:1.25! .:.25 a2:.5 c3:.25? .:.25 c#2:.75! .:.25 g#2:.25 c#2?
    c2:1.25! .:.25 d#2:.5? g2 b1:.75! .:.25 f2? b1
    a#1:1.5! d2:.5? f2 a2:.75 .:.25 f2? a#1?
    a1:1.25! .:.25 e2:.5? g2 g#1:.75! .:.25 c2? d#2
    g1:1.25! .:.25 a#1:.5? d2 c2:.75! .:.25 g1? e1
    f1:1.5! c2:.5? e2 f2:.75! .:.25 d#2? a1";
const BASS_RECORD: &str = "
    f1:1.5! .:.25 c2? .:.5 a#1:1! .:.25 f2?
    d#2:1.25! .:.25 a#1:.5? .:.25 g#1:.5 .:.25 c2:.5! c2:.25? e2";
const BASS_SOLO: &str = "
    f1:1.5! c2:.5? .:.5 f1:.75 .:.25 g#1? c2
    a#1:1.25! .:.25 f2:.5? . d#2:.75! .:.25 a#1? g1
    g#1:1.25! .:.25 d#2:.5? . g#1:.75 .:.25 c2? c2?
    c#2:1.25! .:.25 g#1:.5? . c#2:.75 .:.25 f2? c#2
    g1:1.25! .:.25 c#2:.5? . c2:.75! .:.25 g1? e1
    f1:1.25! .:.25 g#1:.5? c2 e2:.75! .:.25 b1? e2
    d#2:1.25! .:.25 a#1:.5? d#2 c2:.75! .:.25 g1? c2
    b1:4!";
const BASS_LAST: &str = "
    a#1:1.5! d2:.5? f2 a#1:.75 .:.25 f2? a#1?
    a1:1.25! .:.25 e2:.5? . g#1:1! .:.25 d#2?
    g1:1.25! .:.25 d2:.5? . c2:.75! .:.25 g1? g1
    f#1:3.5! .:.5";

// ---- drums ----------------------------------------------------------------------

/// Four bars per lane. The hands are late, the foot is not, and in the last
/// bar it forgets the first beat.
struct Beat {
    kick: &'static str,
    snare: &'static str,
    hats: &'static str,
    open: &'static str,
    rim: &'static str,
}

const PLAIN_BEAT: Beat = Beat {
    kick: "X......o..x.....|X.....-...x..o..|X......o..x.....|......x...x....-",
    snare: "....X..-....X...|....X..-.-..X..-|....X..-....X...|....X..-.-..X.-.",
    hats: "x.o.x.o-x.o.x.o.|x.o-x.o.x.ox..o.|x.o.x.o-x.o.x.o.|x.o-x.o.x-o.x...",
    open: "................|............x...|................|..............x.",
    rim: "................|................|.........-......|................",
};
const BUSY_BEAT: Beat = Beat {
    kick: "X..-...o..x...-.|X.....x...x..o..|X..-...o..x.....|......x.-.x..x..",
    snare: "....X..-.-..X..-|....X..-.-..X.--|-...X..-.-..X..-|....X..-.x..X-ox",
    hats: "x-o.x.o-x.o-x.o.|x.o-x-o.x.ox..o-|x-o.x.o-x.o-x.o.|x.o-x.o.x-o.x...",
    open: "................|............x...|................|..............x.",
    rim: "..........-.....|......-.........|..........-.....|................",
};
/// Behind the solo: sticks on the rim, hardly any foot.
const BRUSHED_BEAT: Beat = Beat {
    kick: "X.........x.....|X.........x..-..|X......-..x.....|X.........x.....",
    snare: ".......-.......-|.........-......|.......-.......-|.........-..-.--",
    hats: "o.x.o.x.o.x-o.x.|o.x.o-x.o.x.o.x-|o.x.o.x.o.x-o.x.|o.x.o-x.o.x.o.x.",
    open: "................",
    rim: "....X.......x..-|....X.......x...|....X.......x..-|....X.......x...",
};

/// (foot, hands) for `bars` bars starting at one of the pattern.
fn play(beat: &Beat, bars: usize, seed: u64) -> (Notes, Notes) {
    let lane = |pattern: &str, key: u8, late: f64, loose: f64, vel: f32, seed: u64| {
        let one = grid(pattern, key, 0.25);
        let period = pattern.bytes().filter(|c| *c != b'|').count() as f64 / 4.0;
        let whole = 4 * bars;
        one.times((whole as f64 / period).ceil() as usize, period).cut(0.0, whole as f64).swing(0.25, 0.27).vel(vel).at(late).human(loose, 0.1, seed)
    };
    let foot = lane(beat.kick, 36, 0.0, 0.008, 0.92, seed);
    let hands = lane(beat.snare, 38, 0.034, 0.01, 0.9, seed + 1)
        .with(lane(beat.hats, 42, 0.008, 0.012, 0.72, seed + 2))
        .with(lane(beat.open, 46, 0.012, 0.0, 0.6, seed + 3))
        .with(lane(beat.rim, 37, 0.03, 0.008, 0.8, seed + 4));
    (foot, hands)
}

// ---- samplers -------------------------------------------------------------------

/// Things found in a crate, one per white key. None of them fit together,
/// and that is the point.
fn crate_of_odds() -> Vec<Zone> {
    let odds: [(u8, &str, f32, f32, f32, f32); 10] = [
        // key, sample, from, to, semitones, dB; tuned to suit F major
        (48, "chops/oh", 0.0, 1.0, 0.0, 0.0),
        (50, "chops/hoo", 0.0, 1.0, -2.0, -2.0),
        (52, "chops/ooh together", 0.0, 1.0, -3.0, 0.0),
        (53, "chops/breath", 0.0, 1.0, 0.0, 2.0),
        (55, "fx/reverse pad", 0.0, 1.0, 0.0, 0.0),
        (57, "loops/melody/cane flute 96", 0.0, 0.245, 0.0, 0.0),
        (59, "loops/melody/felt letters 90", 0.5, 0.75, 0.0, 0.0),
        (60, "fx/tape stop", 0.0, 1.0, 0.0, 0.0),
        (62, "drums/perc/triangle", 0.0, 1.0, -3.0, -4.0),
        (64, "drums/perc/vibraslap", 0.0, 1.0, -5.0, -6.0),
    ];
    odds.map(|(key, sample, start, end, tune, gain_db)| Zone {
        sample: format!("{FACTORY}{sample}"),
        lo: key,
        hi: key,
        root: key as f32,
        start,
        end,
        tune,
        gain_db,
        one_shot: true,
        ..Default::default()
    })
    .to_vec()
}

/// The break played slice by slice, in sixteenths: `k` kicks, `s` snares,
/// `t` hats, `g` ghosts; capitals hit harder.
/// Three semitones down, the slices are just as long as our sixteenths.
fn chop(pattern: &str) -> Notes {
    let mut out = Vec::new();
    for (i, c) in pattern.chars().filter(|c| !c.is_whitespace() && *c != '|').enumerate() {
        // The same drum was hit several times in the break: take turns.
        let takes: [u8; 3] = match c.to_ascii_lowercase() {
            'k' => [36, 43, 47],
            's' => [38, 44, 50],
            't' => [37, 41, 48],
            'g' => [40, 46, 42],
            _ => continue,
        };
        let vel = if c.is_uppercase() { 0.95 } else { 0.7 };
        out.push(Note::new(i as f64 / 4.0, 0.24, takes[i / 4 % 3], vel));
    }
    out.at(0.01)
}

const BREAK: &str = "
    K.t.S.kgt.K.S.kg | K.kgS.kgS.K.Sss.";
const BREAK_FILL: &str = "K.kgS.tk.gK.S.ss";

/// Give a track an instrument that isn't in the catalogue.
fn own(s: &mut Composer, name: &str, hue: f32, patch: &std::sync::Arc<innards_engine::Patch>) -> u64 {
    let t = s.p.add_track(name, TrackKind::Instrument, hue);
    s.p.set_instrument(t, patch);
    t
}

/// A looped texture on an audio track, from bar to bar.
fn texture(s: &mut Composer, track: u64, from: f64, to: f64, sample: &str, name: &str, gain_db: f32) {
    let c = s.sample(track, from, to - from, sample, gain_db);
    let seconds = factory::get(sample).map_or(8.0, |x| x.seconds() as f64);
    let c = s.p.clip_mut(c).expect("just made it");
    c.loop_len = Some(beats(seconds * BPM / 60.0));
    c.name = name.into();
    // The sample is seamless by itself; longer fades would be heard as dips.
    if let Content::Audio(a) = &mut c.content {
        (a.fade_in, a.fade_out) = (0.001, 0.001);
    }
}

// ---- the song -------------------------------------------------------------------

fn build() -> Project {
    let mut s = Composer::new(SONG.title, BPM, "F", "major");
    s.p.notes = "Rain, a radiator, nowhere to be. The record in the middle is a loop cut on the keys: open “Chopped record” and play 36 to 42.".into();
    for (bar, name) in [
        (0.0, "Rain"),
        (TUNE, "Tune"),
        (AGAIN, "Again"),
        (RECORD, "The record"),
        (SOLO, "Tape flute"),
        (HOME, "Home"),
        (LAST, "Last time"),
        (RAIN, "Still raining"),
    ] {
        s.marker(bar, name);
    }

    // Buses first: everything but the weather goes through the record player.
    let player = s.bus("Record player", 0.09);
    let drums = s.bus("Drum bus", 0.02);
    let room = s.bus("Small room", 0.6);
    let echo = s.bus("Tape echo", 0.55);
    for b in [drums, room, echo] {
        s.route(b, player);
    }
    let plate = s.fx(room, "plate", "Dark steel");
    s.set(plate, &[("mix", 1.0), ("decay", 1.7), ("low cut", 260.0), ("high cut", 5200.0)]);
    let repeats = s.fx(echo, "echo", "Dotted ping-pong");
    s.set(repeats, &[("mix", 1.0), ("feedback", 0.38), ("low cut", 350.0), ("high cut", 2600.0), ("wobble", 0.35), ("duck", 0.45)]);

    // Keys: chords left, tune right.
    let chords = s.synth("Worn reeds", "reeds", "rainy window", 0.11);
    let tune = s.synth("Tines, the tune", "tines", "suitcase sunday", 0.14);
    let felt = s.synth("Felt piano", "grand", "felt at midnight", 0.17);
    let guitar = s.synth("Muted guitar", "sampler.guitar", "ticking", 0.3);
    let bass = s.synth("Upright", "upright", "walking home", 0.05);
    let choir = s.synth("One long line", "sampler.choir", "", 0.66);

    // Samplers.
    let record = own(&mut s, "Chopped record", 0.8, &slices("Rain keys, chopped", "factory/loops/melody/rain keys 80"));
    let flute = s.synth("Tape flute", "sampler.flute", "choppy tape", 0.38);
    let odds = Character { blurb: "Ten odd sounds on the white keys from 48: voices, a flute, a piano, a tape that stops.", hue: 0.9, hall: 0.25, cutoff: 9000.0, ..PLAIN };
    let odds = own(&mut s, "Crate of odds", 0.9, &with_character("Crate of odds and ends", crate_of_odds(), &odds));

    // Drums.
    let kick = s.synth("Kick", "kit.dusty", "", 0.98);
    let hands = s.synth("Snare and hats", "kit.dusty", "", 0.01);
    let cut = own(&mut s, "Chopped break", 0.03, &slices("Cellar break, chopped", "factory/loops/break/cellar 90"));

    // Outside.
    let rain = s.audio("Rain on the window", 0.52);
    let dust = s.audio("Dust in the groove", 0.5);

    // The crate stands beside the player: its sounds survive the pulled plug.
    for t in [chords, tune, felt, guitar, bass, choir, record, flute] {
        s.route(t, player);
    }
    for t in [kick, hands, cut] {
        s.route(t, drums);
    }

    // ---- notes ----
    s.clip(chords, 1.0, 3.0, "Through the wall", 3.0, comp(&[TUNE_CHORDS[0], TUNE_CHORDS[1], TUNE_CHORDS[7]], &[HELD, LAZY, LAZY]));
    s.clip(chords, TUNE, 8.0, "Falling chords", 8.0, comp(&TUNE_CHORDS, &[LAZY, LAZY, LAZY, PUSHED]));
    s.clip(chords, AGAIN, 8.0, "Falling chords, rocking", 8.0, comp(&TUNE_CHORDS, &[ROCKING, PUSHED, ROCKING, PUSHED]));
    s.clip(chords, SOLO, 8.0, "Behind the flute", 8.0, comp(&SOLO_CHORDS, &[HELD, LAZY, HELD, LAZY, ROCKING, PUSHED, LAZY, HELD]));
    s.clip(chords, HOME, 8.0, "Falling chords, rocking", 8.0, comp(&TUNE_CHORDS, &[ROCKING, PUSHED, ROCKING, ROCKING]));
    s.clip(chords, LAST, 4.0, "One wrong chord", 4.0, comp(&[TUNE_CHORDS[4], TUNE_CHORDS[5], TUNE_CHORDS[6], DETOUR], &[LAZY, LAZY, LAZY, HELD]));

    let sung = |t: &str, seed| mel(t).at(0.03).human(0.014, 0.07, seed);
    s.clip(tune, 1.0, 3.0, "From the next room", 3.0, sung(HOOK, 1).cut(0.0, 8.0));
    s.clip(tune, TUNE, 8.0, "Tune", 8.0, sung(HOOK, 2).then(16.0, sung(ANSWER, 3)));
    s.clip(tune, AGAIN, 8.0, "Tune, over the top", 8.0, sung(HOOK_AGAIN, 4).then(16.0, sung(ANSWER_UP, 5)));
    s.clip(tune, HOME, 8.0, "Tune", 8.0, sung(HOOK, 6).then(16.0, sung(ANSWER_UP, 7)));
    s.clip(tune, LAST, 4.0, "Tune, wrong ending", 4.0, sung(ANSWER_LAST, 8).vel(0.9));

    s.clip(felt, HOME, 8.0, "Tune, an octave up", 8.0, sung(HOOK, 9).then(16.0, sung(ANSWER_UP, 10)).up(12).vel(0.62));
    let goodbye = mel("(f2 c3 a3 e4):6? .:1").strum(0.09).then(1.5, mel("f4:1? g4 a4:4 b4:3? e5:5?"));
    s.clip(felt, RAIN, 4.0, "Goodbye", 4.0, goodbye.human(0.02, 0.05, 11));

    s.clip(guitar, AGAIN, 8.0, "Answers", 8.0, mel(GUITAR_ANSWERS).at(0.02).human(0.012, 0.1, 12));
    s.clip(guitar, HOME, 8.0, "Off the beat", 8.0, mel(GUITAR_TICKS).at(0.02).human(0.012, 0.1, 13));

    let walk = |t: &str, seed| mel(t).at(0.012).human(0.008, 0.06, seed);
    s.clip(bass, TUNE, 8.0, "Down the stairs", 8.0, walk(BASS, 14));
    s.clip(bass, AGAIN, 8.0, "Down the stairs, talking", 8.0, walk(BASS_WALKS, 15));
    // Two bars of the record on its own before anybody joins in.
    s.clip(bass, RECORD + 2.0, 2.0, "Under the record", 2.0, walk(BASS_RECORD, 16));
    s.clip(bass, SOLO, 8.0, "Under the flute", 8.0, walk(BASS_SOLO, 17));
    s.clip(bass, HOME, 8.0, "Down the stairs, talking", 8.0, walk(BASS_WALKS, 18));
    s.clip(bass, LAST, 4.0, "Last stair", 4.0, walk(BASS_LAST, 19));
    s.clip(bass, RAIN, 2.0, "Home", 2.0, mel("f1:7?"));

    s.clip(choir, HOME, 8.0, "Slow inner voices", 8.0, mel(LONG_LINE).with(mel(LONG_LINE_ABOVE)).vel(0.7));

    // The record: seven chords on seven keys, put in another order.
    let chops = [
        (0.0, 1.5, 36, 0.8), (1.5, 0.25, 36, 0.5), (1.75, 0.75, 37, 0.7), (2.5, 1.0, 41, 0.8), (3.5, 0.5, 42, 0.8),
        (4.0, 1.5, 38, 0.8), (5.5, 1.0, 39, 0.8), (6.5, 0.5, 40, 0.6), (7.0, 1.0, 41, 0.75),
        (8.0, 0.25, 36, 0.6), (8.25, 0.25, 36, 0.6), (8.5, 1.25, 36, 0.8), (9.75, 0.75, 37, 0.7), (10.5, 1.5, 38, 0.8),
        (12.0, 1.5, 39, 0.8), (13.5, 0.75, 40, 0.65), (14.25, 0.75, 41, 0.75), (15.0, 0.5, 42, 0.8), (15.5, 0.25, 42, 0.6), (15.75, 0.25, 42, 0.5),
    ];
    let chops: Notes = chops.iter().map(|&(at, len, key, vel)| Note::new(at, len, key, vel)).collect();
    s.clip(record, RECORD, 4.0, "Another order", 4.0, chops.at(0.01));

    s.clip(flute, SOLO, 8.0, "What the flute said", 8.0, mel(STORY).at(0.02).human(0.01, 0.05, 20));

    // One odd thing at a time, in the places where nobody plays.
    let backwards = 3.17; // beats until the reversed chord lands
    let odd = |key| if key == 55 { backwards } else if key == 59 { 2.2 } else { 1.35 };
    for (bar, beat, key, name) in [
        (TUNE - 1.0, 4.0 - backwards, 55, "Backwards"),
        (TUNE + 7.0, 0.1, 59, "Another piano"),
        (AGAIN - 1.0, 4.0 - backwards, 55, "Backwards"),
        (AGAIN + 2.0, 1.55, 50, "hoo"),
        (AGAIN + 6.0, 0.05, 48, "oh"),
        (AGAIN + 7.0, 2.6, 60, "Plug"),
        (RECORD, 0.0, 62, "Ting"),
        (SOLO - 1.0, 3.3, 53, "Breath"),
        (HOME - 1.0, 4.0 - backwards, 55, "Backwards"),
        (HOME, 0.0, 62, "Ting"),
        (HOME + 3.0, 2.0, 64, "Rattle"),
        (HOME + 5.0, 1.55, 50, "hoo"),
        (HOME + 7.0, 0.05, 52, "ooh"),
        (LAST + 2.0, 0.05, 48, "oh"),
    ] {
        let touch = if bar == RECORD && key == 62 { 0.63 } else { 0.8 };
        s.clip(odds, bar, 1.0, name, 1.0, vec![Note::new(beat, odd(key), key, touch)]);
    }

    // ---- drums ----
    for (bar, bars, name, beat, seed) in [
        (TUNE, 8, "Late hands", &PLAIN_BEAT, 40),
        (AGAIN, 7, "Late hands, busy", &BUSY_BEAT, 50),
        (SOLO, 8, "Sticks on the rim", &BRUSHED_BEAT, 60),
        (HOME, 8, "Late hands, busy", &BUSY_BEAT, 70),
        (LAST, 3, "Late hands", &PLAIN_BEAT, 80),
    ] {
        let (mut foot, mut rest) = play(beat, bars, seed);
        if bar == TUNE {
            // Everybody stops for the backwards chord.
            for n in [&mut foot, &mut rest] {
                n.retain(|n| n.start < beats(30.4));
            }
        }
        if bar == HOME {
            let shaker = grid("-o-x-o-x-o-x-o-x", 70, 0.25).times(bars, 4.0);
            rest.extend(shaker.swing(0.25, 0.27).human(0.01, 0.15, 90));
        }
        if bar == AGAIN {
            // A breath in the middle: the tune goes over the edge alone.
            for n in [&mut foot, &mut rest] {
                n.retain(|n| !(beats(14.4)..beats(15.9)).contains(&n.start));
            }
        }
        if bar == LAST || bar == SOLO {
            foot.retain(|n| n.start >= beats(8.0));
        }
        s.clip(kick, bar, bars as f64, name, bars as f64, foot);
        s.clip(hands, bar, bars as f64, name, bars as f64, rest);
    }

    s.clip(cut, RECORD - 1.0, 1.0, "Somebody else's drummer", 1.0, chop(BREAK_FILL));
    s.clip(cut, RECORD + 2.0, 2.0, "Break, reshuffled", 2.0, chop(BREAK));
    s.clip(cut, LAST + 3.0, 1.0, "Somebody else's drummer", 1.0, chop(BREAK_FILL).thin(0.7, 3).vel(0.8));

    // ---- weather ----
    texture(&mut s, rain, 0.0, END, "factory/fx/rain", "Rain", -3.0);
    texture(&mut s, dust, 0.0, RAIN + 2.0, "factory/fx/vinyl crackle", "Dust", -12.0);

    // ---- sound ----
    // Nothing on the chords fights the bass, and the kick makes them breathe.
    s.tweak(chords, &[("treble", 2.0), ("growl", 0.5), ("hammer", 0.35), ("clank", 0.15), ("tremolo", 0.45), ("tremolo pan", 1.0), ("tremolo rate", 2.6), ("chorus", 0.35)]);
    let eq = s.fx(chords, "eq", "Make room for bass");
    s.set(eq, &[("low cut", 130.0), ("high gain", -1.5)]);
    let pump = s.fx(chords, "duck", "");
    s.set(pump, &[("sidechain", 1.0), ("sensitivity", -26.0), ("depth", 0.22), ("release", 0.28)]);
    s.sidechain(pump, kick);

    s.tweak(tune, &[("bell", 0.55), ("treble", 3.0), ("tremolo", 0.3), ("tremolo pan", 1.0), ("chorus", 0.25), ("room", 0.1)]);
    let warm = s.fx(tune, "tape", "Memory of a piano");
    s.set(warm, &[("wow", 0.3), ("age", 0.25), ("hiss", 0.0), ("speed", 7.5)]);
    s.fx(felt, "eq", "Vocal clarity");
    s.fx(guitar, "lofi", "Twelve-bit sampler");
    s.tweak(bass, &[("wood", 0.45), ("definition", -4.0), ("bottom", 3.0)]);
    let steady = s.fx(bass, "channel", "Bass");
    s.set(steady, &[("drive", 5.0), ("low cut", 34.0), ("low", 2.5), ("mid", -3.0)]);
    let hush = s.fx(choir, "eq", "Warm and round");
    s.set(hush, &[("low cut", 160.0)]);

    s.tweak(cut, &[("tune", -3.0), ("crush", 0.25), ("cutoff", 6500.0), ("drive", 0.25), ("press", 0.4)]);

    // The record comes out of an older machine than the rest, and is one.
    s.fx(record, "lofi", "Twelve-bit sampler");
    let groove = s.fx(record, "vinyl", "Dusty crate");
    // Its own dust, but not a second shower.
    s.set(groove, &[("rumble", 0.05), ("crackle", 0.18), ("noise", 0.06), ("mix", 0.0)]);
    s.automate(record, groove, "mix", &[(0.0, 0.0), (RECORD - 0.01, 0.0), (RECORD, 1.0), (SOLO, 1.0), (SOLO + 0.5, 0.0)]);
    let thin = s.fx(record, "eq", "");
    s.set(thin, &[("low cut", 140.0), ("freq 1", 330.0), ("gain 1", -2.0)]);
    s.fx(record, "chorus", "Solid bass, moving top");
    let pump = s.fx(record, "duck", "");
    s.set(pump, &[("sidechain", 1.0), ("sensitivity", -26.0), ("depth", 0.35), ("release", 0.3)]);
    s.sidechain(pump, cut);

    s.tweak(kick, &[("kick tune", -1.0), ("drive", 0.2), ("room", 0.03)]);
    s.tweak(hands, &[("snare tune", -1.5), ("hats tune", -1.0), ("hats", 3.0), ("percussion", -3.0), ("crush", 0.12), ("glue", 0.3), ("room", 0.1)]);
    let glue = s.fx(drums, "glue", "Drum room");
    s.set(glue, &[("threshold", -18.0), ("mix", 0.5), ("ignore below", 120.0)]);

    // The record player: telephone, converter, tape, plug.
    let phone = s.fx(player, "eq", "");
    s.set(phone, &[("freq 3", 1500.0), ("q 3", 1.1)]);
    let shut = [("low cut", 380.0), ("high cut", 2900.0), ("gain 3", 6.0)];
    let open = [("low cut", 20.0), ("high cut", 17_000.0), ("gain 3", 0.0)];
    for ((knob, small), (_, wide)) in shut.into_iter().zip(open) {
        s.automate(player, phone, knob, &[
            (0.0, small), (TUNE - 0.5, small), (TUNE, wide),
            (RECORD - 1.0, wide), (RECORD - 0.4, small), (RECORD - 0.02, small), (RECORD, wide),
            (RAIN - 1.0, wide), (RAIN + 3.0, small),
        ]);
    }
    let grain = s.fx(player, "lofi", "Soft dust");
    s.set(grain, &[("rate", 22_000.0), ("bits", 11.0), ("jitter", 0.05)]);
    s.automate(player, grain, "mix", &[(0.0, 0.8), (TUNE - 0.5, 0.8), (TUNE, 0.2), (RAIN, 0.2), (RAIN + 3.0, 0.8)]);
    let reel = s.fx(player, "tape", "Studio machine");
    s.set(reel, &[("speed", 15.0), ("drive", 0.35), ("wow", 0.16), ("flutter", 0.1), ("bump", 0.4)]);
    let plug = s.fx(player, "stutter", "Hands only");
    s.set(plug, &[("stop time", 12.0)]);
    s.automate(player, plug, "stop", &[(0.0, 0.0), (HOME - 0.55, 0.0), (HOME - 0.549, 1.0), (HOME - 0.03, 1.0), (HOME - 0.029, 0.0)]);
    // What a stopping tape does below hearing would only push the limiter.
    let floor = s.fx(player, "eq", "");
    s.set(floor, &[("low cut", 38.0)]);
    s.lane(player, Target::Gain, &[(0.0, 1.0), (TUNE - 0.02, 1.0), (TUNE, -0.6), (HOME - 0.02, -0.6), (HOME, 0.4), (RAIN + 3.0, 0.4), (END - 1.0, -60.0)]);

    // ---- balance ----
    for (track, gain, pan) in [
        (chords, -5.0, -0.12), (tune, -7.5, 0.1), (felt, -10.0, 0.25), (guitar, -11.0, 0.42), (bass, -8.7, 0.0),
        (choir, -9.0, -0.15), (record, -8.0, 0.0), (flute, -9.0, 0.08), (odds, -11.0, -0.3),
        (kick, -7.5, 0.0), (hands, -7.0, 0.0), (cut, -11.0, 0.0),
        (room, 2.0, 0.0), (echo, 3.0, 0.0),
    ] {
        s.mix(track, gain, pan);
    }
    for (track, to_room, to_echo) in [(chords, -20.0, None), (tune, -14.0, Some(-16.0)), (felt, -10.0, None), (guitar, -14.0, Some(-14.0)), (choir, -8.0, None), (flute, -11.0, Some(-13.0)), (record, -12.0, None), (odds, -10.0, Some(-10.0)), (hands, -20.0, None)] {
        s.send(track, room, to_room);
        if let Some(db) = to_echo {
            s.send(track, echo, db);
        }
    }

    // The last words are for the piano.
    s.lane(felt, Target::Gain, &[(HOME, -10.0), (LAST, -10.0), (RAIN - 0.2, -1.0)]);
    // Single drops would stick out of a quiet ending like clicks.
    let drops = s.fx(rain, "limiter", "Safety net");
    s.set(drops, &[("ceiling", -12.0)]);
    let glass = s.fx(rain, "eq", "");
    s.automate(rain, glass, "high cut", &[(0.0, 11_000.0), (TUNE - 1.5, 9000.0), (TUNE, 4500.0), (HOME - 0.5, 4500.0), (HOME - 0.3, 9000.0), (HOME, 4500.0), (RAIN, 4500.0), (RAIN + 3.0, 11_000.0)]);
    // The window is open at both ends of the song and shut in between, where
    // the rain is a thing one knows about rather than hears. It gets one word
    // in when the plug is pulled.
    s.lane(rain, Target::Gain, &[(0.0, -60.0), (0.6, -9.0), (1.0, -10.0), (TUNE - 1.0, -15.0), (TUNE, -27.0), (HOME - 0.5, -27.0), (HOME - 0.3, -13.0), (HOME, -27.0), (LAST, -27.0), (RAIN, -24.0), (RAIN + 2.0, -14.0), (RAIN + 3.5, -10.0), (END - 2.0, -10.0), (END, -60.0)]);
    s.lane(dust, Target::Gain, &[(0.0, -60.0), (0.8, -8.0), (TUNE, -15.0), (RAIN + 1.0, -15.0), (RAIN + 2.0, -60.0)]);

    let last = s.fx(MASTER, "master", "Warm vinyl cut");
    s.set(last, &[("tilt", 0.7), ("air", 1.5), ("glue", 0.35), ("loudness", 5.2), ("ceiling", -1.2)]);
    s.finish()
}
