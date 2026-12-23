//! Playable instruments, several roots each: choir, strings, brass, flute,
//! upright bass, muted guitar, mellow keys, sung chops, big hits.

use innards_dsp::{Config, Sample, math};

use super::Recipe;
use super::drum::*;
use super::offline::*;
use super::section::*;

// ---- voices ------------------------------------------------------------------

/// Resonances of the vocal tract: (Hz, dB, bandwidth).
pub type Vowel = [(f32, f32, f32); 5];

pub const AH: Vowel = [(730.0, 0.0, 95.0), (1120.0, -5.0, 110.0), (2650.0, -14.0, 170.0), (3150.0, -14.0, 220.0), (4100.0, -24.0, 320.0)];
pub const OO: Vowel = [(330.0, 0.0, 70.0), (700.0, -13.0, 90.0), (2500.0, -28.0, 160.0), (3100.0, -30.0, 210.0), (4100.0, -42.0, 300.0)];
pub const OH: Vowel = [(500.0, 0.0, 80.0), (880.0, -7.0, 90.0), (2600.0, -21.0, 160.0), (3150.0, -21.0, 210.0), (4150.0, -33.0, 300.0)];
pub const EH: Vowel = [(570.0, 0.0, 80.0), (1840.0, -11.0, 110.0), (2550.0, -16.0, 150.0), (3500.0, -23.0, 220.0), (4400.0, -34.0, 300.0)];
pub const EE: Vowel = [(290.0, 0.0, 60.0), (2250.0, -17.0, 110.0), (3000.0, -19.0, 150.0), (3650.0, -24.0, 220.0), (4500.0, -36.0, 300.0)];

/// How loud the tract makes a frequency, linear.
fn tract(v: &Vowel, hz: f32, size: f32) -> f32 {
    v.iter()
        .map(|(f, db, bw)| {
            let d = (hz - f * size) / (0.5 * bw * size);
            // Skirts of a resonance fall 12 dB per octave far away.
            gain(*db) / (1.0 + d * d).sqrt()
        })
        .sum()
}

pub fn blend(a: &Vowel, b: &Vowel, t: f32) -> Vowel {
    std::array::from_fn(|i| {
        let mix = |x: f32, y: f32| x + (y - x) * t.clamp(0.0, 1.0);
        (mix(a[i].0, b[i].0), mix(a[i].1, b[i].1), mix(a[i].2, b[i].2))
    })
}

/// Glottis: about −11 dB per octave, brighter when loud.
fn glottis(p: Partial) -> f32 {
    p.h.powf(-(1.9 - 0.45 * p.level))
}

fn sing(v: &Vowel, p: Partial) -> f32 {
    // Women above about D4, with shorter tracts.
    let size = p.size * if p.hz / p.h > 280.0 { 1.12 } else { 0.96 };
    glottis(p) * tract(v, p.hz, size) * 2.2
}

const CHOIR: Section = Section {
    players: 7,
    detune: 13.0,
    vibrato: (5.1, 22.0),
    wander: 7.0,
    scoop: 25.0,
    tone: |p| sing(&AH, p),
    air: 0.045,
    air_tone: &[(300.0, -30.0), (900.0, -8.0), (1300.0, -7.0), (2700.0, -6.0), (4200.0, -8.0), (9000.0, -18.0), (16_000.0, -34.0)],
    width: 0.85,
    top: 14_000.0,
};

fn choir(name: &str, note: f32, vowel: fn(Partial) -> f32) -> Sample {
    // Low notes have few loud partials: more singers keep them steady.
    let c = Section { tone: vowel, players: if note < 58.0 { 11 } else { 7 }, ..CHOIR };
    c.held(name, note, 3.2, |t| rise(t, 0.09), 40 + note as u64, |_| {})
}

// ---- strings ------------------------------------------------------------------------

/// Wood and bridge: broad bumps, the same for every note.
fn fiddle(p: Partial) -> f32 {
    let bump = |f: f32, q: f32, db: f32| {
        let d = (p.hz / (f * p.size)).ln() * q;
        db * (-d * d).exp()
    };
    let db = bump(280.0, 2.5, 4.0) + bump(460.0, 3.0, 4.0) + bump(720.0, 3.0, -4.0) + bump(1100.0, 2.5, 2.0) + bump(2500.0, 1.8, 5.0);
    let edge = 3200.0 + 4200.0 * p.level;
    gain(db) / p.h * (1.0 / (1.0 + (p.hz / edge).powi(4))).sqrt()
}

pub const STRINGS: Section = Section {
    players: 9,
    detune: 11.0,
    vibrato: (5.6, 13.0),
    wander: 6.0,
    scoop: 12.0,
    tone: fiddle,
    air: 0.022,
    air_tone: &[(400.0, -24.0), (1200.0, -10.0), (3000.0, 0.0), (6000.0, -4.0), (12_000.0, -14.0), (18_000.0, -34.0)],
    width: 0.9,
    top: 14_000.0,
};

fn strings(name: &str, note: f32) -> Sample {
    STRINGS.held(name, note, 3.0, |t| 0.92 * rise(t, 0.075), 60 + note as u64, |_| {})
}

// ---- brass -----------------------------------------------------------------------------

/// Everything up to a corner that opens with loudness.
fn horn(p: Partial) -> f32 {
    let corner = (300.0 + 2700.0 * p.level.powf(1.6)) * p.size;
    let over = (p.hz / corner).max(1e-3);
    let bell = 0.35 + 0.65 * (p.hz / 420.0).min(1.0);
    bell * p.h.powf(-0.35) / (1.0 + over.powi(5)).sqrt()
}

pub const BRASS: Section = Section {
    players: 5,
    detune: 9.0,
    vibrato: (5.0, 5.0),
    wander: 5.0,
    scoop: 45.0,
    tone: horn,
    air: 0.008,
    air_tone: &[(500.0, -20.0), (2000.0, 0.0), (6000.0, -8.0), (15_000.0, -30.0)],
    width: 0.6,
    top: 14_000.0,
};

/// The attack overshoots, then settles.
fn blare(t: f32) -> f32 {
    rise(t, 0.016) * (0.72 + 0.28 * (-t / 0.11).exp())
}

fn brass(name: &str, note: f32) -> Sample {
    BRASS.held(name, note, 2.2, blare, 80 + note as u64, |x| x.each(|c| warm(c, 3.0)))
}

/// A short unison with a drop at the end.
fn stab(name: &str, note: f32) -> Sample {
    let hz = math::note_to_hz(note);
    let n = frames(0.75);
    let level = |t: f32| 1.05 * rise(t, 0.012) * (0.75 + 0.25 * (-t / 0.09).exp()) * (1.0 - rise((t - 0.3).max(0.0), 0.07));
    let mut x = BRASS.play_bent(hz, n, None, level, |t| -2.0 * ((t - 0.3).max(0.0) / 0.3).powi(2), 90 + note as u64);
    x.each(|c| warm(c, 5.0));
    x.room(8.0, 0.6, 0.5, 0.25);
    let mut s = matched(one_shot(name, x), -10.0);
    s.root = note;
    s
}

// ---- flute, after thirty years in a cupboard ---------------------------------------------------

pub const FLUTE: Section = Section {
    players: 2,
    detune: 2.5,
    vibrato: (4.9, 14.0),
    wander: 16.0,
    scoop: 60.0,
    tone: |p| {
        let own = [1.0, 0.42, 0.2, 0.07, 0.035, 0.015, 0.007];
        own.get(p.h as usize - 1).copied().unwrap_or(0.0) * (0.45 + 0.55 * p.level).powf(p.h * 0.6)
    },
    air: 0.05,
    air_tone: &[(300.0, -24.0), (700.0, -10.0), (1500.0, -4.0), (3000.0, 0.0), (5000.0, -6.0), (8000.0, -26.0)],
    width: 0.5,
    top: 14_000.0,
};

/// Worn oxide: compresses, dulls, hisses.
fn worn(x: &mut Stereo) {
    x.each(|c| warm(c, 8.0));
    x.filter(Filter::LowShelf(2.0), 260.0, 0.7);
    x.filter(Filter::Low, 5200.0, 0.6);
}

fn flute(name: &str, note: f32) -> Sample {
    // The breath hits the edge first: a chiff before the tone.
    FLUTE.held(name, note, 3.0, |t| rise(t, 0.045) * (0.85 + 0.15 * (-t / 0.1).exp()), 100 + note as u64, worn)
}

// ---- strings under fingers ------------------------------------------------------------------------

fn pluck(note: f32, seconds: f32, body: u32, knobs: &[(&str, f32)], seed: u64) -> Stereo {
    let n = frames(seconds);
    let hz = [math::note_to_hz(note)];
    let held: Vec<(&str, [f32; 1])> = knobs.iter().map(|(k, v)| (*k, [*v])).collect();
    let trig = strike(n);
    let mut ports: Vec<(&str, &[f32])> = vec![("hz", &hz), ("trig", &trig)];
    ports.extend(held.iter().map(|(k, v)| (*k, &v[..])));
    let config = Config { mode: body, ..Default::default() };
    Stereo::mono(play("string", &config, n, seed, &ports).swap_remove(0))
}

fn rooted(name: &str, note: f32, x: Stereo) -> Sample {
    let mut s = matched(one_shot(name, x), -11.0);
    s.root = note;
    s
}

pub fn upright_note(note: f32, seconds: f32, vel: f32, seed: u64) -> Stereo {
    let knobs = [("velocity", vel), ("position", 0.24), ("hardness", 0.3), ("noise", 0.35), ("decay", 5.5), ("damping", 0.62), ("stiffness", 0.06), ("body", 0.7)];
    let mut x = pluck(note, seconds, 1, &knobs, seed).level();
    // Flesh leaving the string, and the box answering.
    let mut thump = white(frames(0.06), seed + 5);
    filter(&mut thump, Filter::Band, 210.0, 0.8);
    shape(&mut thump, |t| ring(t, 0.05));
    x.place(&thump, 0, 0.7, 0.0);
    let mut finger = white(frames(0.03), seed + 6);
    filter(&mut finger, Filter::Band, 2400.0, 0.7);
    shape(&mut finger, |t| ring(t, 0.014));
    x.place(&finger, 0, 0.7, 0.0);
    x.filter(Filter::Bell(3.0), 105.0, 0.9);
    x.filter(Filter::Bell(2.5), 800.0, 0.8);
    x.each(|c| warm(c, 4.0));
    x
}

fn upright(name: &str, note: f32) -> Sample {
    let mut x = upright_note(note, 3.2, 0.85, note as u64);
    x.shape(|t| 1.0 - (t - 2.2).clamp(0.0, 1.0).powi(2));
    x.room(4.0, 0.3, 0.3, 0.08);
    rooted(name, note, x)
}

fn guitar(name: &str, note: f32) -> Sample {
    let knobs = [("velocity", 0.85), ("position", 0.13), ("hardness", 0.75), ("noise", 0.3), ("decay", 0.55), ("damping", 0.72), ("stiffness", 0.08), ("body", 0.25)];
    let mut x = pluck(note, 0.9, 0, &knobs, note as u64).level();
    x.through("sat", None, &[("drive", 10.0), ("curve", 1.0), ("auto", 1.0)]);
    x.filter(Filter::Bell(4.0), 1500.0, 0.8);
    x.filter(Filter::Low, 5500.0, 0.8);
    x.filter(Filter::High, 75.0, 0.7);
    // Amplifiers round off the pick, more so on the thick strings.
    x.through("clipper", None, &[("drive", 9.0 - 0.15 * (note - 40.0)), ("ceiling", 0.0), ("soft", 0.8)]);
    x.room(4.5, 0.3, 0.45, 0.16);
    rooted(name, note, x)
}

pub fn keys_note(note: f32, seconds: f32, vel: f32, seed: u64) -> Stereo {
    let n = frames(seconds);
    let (hz, trig) = ([math::note_to_hz(note)], strike(n));
    let ports: [(&str, &[f32]); 8] = [
        ("hz", &hz),
        ("trig", &trig),
        ("velocity", &[vel]),
        ("bark", &[0.6]),
        ("align", &[0.5]),
        ("bell", &[0.5]),
        ("hardness", &[0.5]),
        ("decay", &[5.5]),
    ];
    Stereo::mono(play("epiano", &Config::default(), n, seed, &ports).swap_remove(0))
}

fn keys(name: &str, note: f32) -> Sample {
    let mut x = keys_note(note, 3.4, 0.82, note as u64).level();
    x.each(|c| warm(c, 3.0));
    x.filter(Filter::Low, 4800.0, 0.6);
    x.through("chorus", None, &[("rate", 0.5), ("depth", 0.3), ("voices", 2.0), ("mix", 0.35), ("tone", 5000.0)]);
    x.shape(|t| 1.0 - (t - 2.4).clamp(0.0, 1.0).powi(2));
    rooted(name, note, x)
}

// ---- chops: one voice, a few syllables ------------------------------------------------------------------

/// A sung scrap: pitch and vowel over time.
struct Chop {
    note: f32,
    seconds: f32,
    tone: fn(Partial) -> f32,
    bend: fn(f32) -> f32,
    /// Voices above the first, in semitones.
    harmony: &'static [f32],
    /// Consonant: seconds of noise before the voice, and where it sits.
    breath: (f32, f32),
}

const SOLO: Section = Section {
    players: 2,
    detune: 5.0,
    vibrato: (5.6, 26.0),
    wander: 10.0,
    scoop: 90.0,
    tone: |p| sing(&AH, p),
    air: 0.03,
    air_tone: CHOIR.air_tone,
    width: 0.4,
    top: 14_000.0,
};

fn chop(name: &str, c: Chop, seed: u64) -> Sample {
    let n = frames(c.seconds + 0.12);
    let s = Section { tone: c.tone, ..SOLO };
    let end = c.seconds;
    let level = move |t: f32| (0.15 + 0.85 * rise(t, 0.018)) * (1.0 - rise((t - end * 0.75).max(0.0), end * 0.09));
    let mut x = Stereo::new(n);
    for (i, h) in [0.0].iter().chain(c.harmony).enumerate() {
        let one = s.play_bent(math::note_to_hz(c.note + h), n, None, level, c.bend, seed + 17 * i as u64);
        x.add(&one, 0, if i == 0 { 1.0 } else { 0.7 });
    }
    let mut x = x.level();
    let (len, hz) = c.breath;
    if len > 0.0 {
        let mut b = white(frames(len * 2.0), seed);
        filter(&mut b, Filter::Band, hz, 0.8);
        shape(&mut b, |t| rise(t, 0.002) * (1.0 - rise((t - len).max(0.0), len * 0.3)));
        x.place(&b, 0, 0.8, 0.0);
    }
    x.resize(n + frames(0.6));
    x.through("plate", None, &[("decay", 0.8), ("mix", 0.15), ("motion", 0.0)]);
    // Sampled the old way.
    x.through("tape", None, &[("speed", 7.5), ("drive", 0.5), ("wow", 0.0), ("flutter", 0.0), ("hiss", 0.0), ("age", 0.15)]);
    x.through("lofi", None, &[("rate", 26_000.0), ("bits", 12.0), ("compand", 0.0), ("jitter", 0.0), ("anti-alias", 0.8), ("smooth", 0.6)]);
    rooted(name, c.note, x)
}

fn flat(_: f32) -> f32 {
    0.0
}

// ---- textures: eight seconds in which one note keeps changing, for grains -------------------

fn texture(name: &str, note: f32, s: Section, level: f32, wet: f32) -> Sample {
    let seconds = 8.0;
    let mut x = s.play(math::note_to_hz(note), frames(seconds), None, |t| level * rise(t, 0.02), 200 + note as u64);
    x.through("plate", None, &[("decay", 2.0), ("mix", wet), ("motion", 0.0)]);
    x.shape(|t| 1.0 - ((t - 7.8).max(0.0) / 0.2).powi(2));
    let mut out = matched(one_shot(name, x), HELD);
    out.root = note;
    out
}

/// Sung slowly from one vowel into the next.
fn vowels(name: &str) -> Sample {
    let tone = |p: Partial| {
        let path = [&OO, &OH, &AH, &EH, &EE];
        let x = (p.t / 8.0 * 4.0).clamp(0.0, 3.999);
        let i = x as usize;
        sing(&blend(path[i], path[i + 1], x.fract()), p)
    };
    texture(name, 60.0, Section { players: 4, tone, ..CHOIR }, 0.8, 0.15)
}

/// From the fingerboard to the bridge: velvet, then glass.
fn bow_travel(name: &str) -> Sample {
    let tone = |p: Partial| {
        let x = (p.t / 8.0).clamp(0.0, 1.0);
        let place = 0.5 - 0.44 * x;
        fiddle(p) * (0.12 + (std::f32::consts::PI * p.h * place).sin().abs()) * p.h.powf(0.9 * x)
    };
    texture(name, 48.0, Section { players: 4, tone, air: 0.05, ..STRINGS }, 0.75, 0.15)
}

/// Glass rims, each partial swelling at a time of its own.
fn glass_garden(name: &str) -> Sample {
    let tone = |p: Partial| {
        let k = p.h as usize;
        if ![1, 2, 3, 5, 8, 11, 14, 19].contains(&k) {
            return 0.0;
        }
        let swell = 0.5 + 0.5 * math::sin2pi((p.t * (0.13 + 0.05 * (p.h * 1.7).fract()) + p.h * 0.37).fract());
        swell * swell * p.h.powf(-0.55)
    };
    let s = Section { players: 3, detune: 4.0, vibrato: (3.1, 3.0), wander: 5.0, scoop: 0.0, tone, air: 0.01, air_tone: CHOIR.air_tone, width: 1.0, top: 14_000.0 };
    texture(name, 60.0, s, 0.9, 0.35)
}

// ---- hits: a whole orchestra on one key ------------------------------------------------------------------------

const MINOR: [f32; 5] = [0.0, 7.0, 12.0, 15.0, 19.0];

fn chord(s: &Section, root: f32, notes: &[f32], n: usize, level: impl Fn(f32) -> f32 + Copy, seed: u64) -> Stereo {
    let mut x = Stereo::new(n);
    for (i, k) in notes.iter().enumerate() {
        x.add(&s.play(math::note_to_hz(root + k), n, None, level, seed + i as u64), 0, 0.5);
    }
    x
}

fn short(attack: f32, hold: f32, fall: f32) -> impl Fn(f32) -> f32 + Copy {
    move |t| rise(t, attack) * (1.0 - rise((t - hold).max(0.0), fall))
}

/// The hall, and the converter it went through once upon a time.
fn staged(name: &str, root: f32, mut x: Stereo, decay: f32, wet: f32) -> Sample {
    x = x.level();
    x.resize(x.len() + frames(decay * 0.7));
    x.through("hall", None, &[("decay", decay), ("mix", wet), ("predelay", 0.008), ("size", 0.45), ("motion", 0.0)]);
    x.through("clipper", None, &[("drive", 4.0), ("ceiling", 0.0), ("soft", 0.7)]);
    let mut s = balanced(name, x, -9.0);
    s.root = root;
    s
}

fn orchestra(name: &str) -> Sample {
    let n = frames(0.8);
    let few = |s: Section, players| Section { players, ..s };
    let mut x = chord(&few(STRINGS, 4), 48.0, &MINOR, n, short(0.008, 0.24, 0.06), 1);
    x.add(&chord(&few(BRASS, 3), 36.0, &[0.0, 12.0, 19.0, 24.0, 27.0], n, short(0.01, 0.2, 0.05), 20), 0, 0.9);
    let boom = skin(&Skin { hz: 65.4, decay: 1.0, bend: 1.0, bend_time: 0.05, open: 0.7, hit: 0.3, hit_hz: 1200.0, drive: 3.0 }, 1.0, 3);
    x.add(&boom, 0, 0.9);
    staged(name, 48.0, x, 1.5, 0.3)
}

macro_rules! tones {
    ($table:ident, $group:literal, $tags:expr, $($name:literal $make:expr;)*) => {
        pub const $table: &[Recipe] = &[$(Recipe { name: concat!($group, "/", $name), tags: &$tags, make: || $make }),*];
    };
}

tones! { CHOIRS, "tones/choir", ["tone", "choir", "pad", "looped"],
    "ah c3" choir("ah c3", 48.0, |p| sing(&AH, p));
    "ah g3" choir("ah g3", 55.0, |p| sing(&AH, p));
    "ah d4" choir("ah d4", 62.0, |p| sing(&AH, p));
    "ah a4" choir("ah a4", 69.0, |p| sing(&AH, p));
    "ah e5" choir("ah e5", 76.0, |p| sing(&AH, p));
    "oo c3" choir("oo c3", 48.0, |p| sing(&OO, p));
    "oo g3" choir("oo g3", 55.0, |p| sing(&OO, p));
    "oo d4" choir("oo d4", 62.0, |p| sing(&OO, p));
    "oo a4" choir("oo a4", 69.0, |p| sing(&OO, p));
    "oo e5" choir("oo e5", 76.0, |p| sing(&OO, p));
}

tones! { STRING_SECTION, "tones/strings", ["tone", "strings", "orchestral", "looped"],
    "g1" strings("g1", 31.0);
    "d2" strings("d2", 38.0);
    "a2" strings("a2", 45.0);
    "e3" strings("e3", 52.0);
    "b3" strings("b3", 59.0);
    "f#4" strings("f#4", 66.0);
    "c#5" strings("c#5", 73.0);
    "g#5" strings("g#5", 80.0);
}

tones! { BRASSES, "tones/brass", ["tone", "brass", "bright"],
    "sustain c2" brass("sustain c2", 36.0);
    "sustain g2" brass("sustain g2", 43.0);
    "sustain d3" brass("sustain d3", 50.0);
    "sustain a3" brass("sustain a3", 57.0);
    "sustain e4" brass("sustain e4", 64.0);
    "sustain b4" brass("sustain b4", 71.0);
    "stab c3" stab("stab c3", 48.0);
    "stab g3" stab("stab g3", 55.0);
    "stab d4" stab("stab d4", 62.0);
    "stab a4" stab("stab a4", 69.0);
}

tones! { FLUTES, "tones/flute", ["tone", "flute", "lo-fi", "looped"],
    "e4" flute("e4", 64.0);
    "a4" flute("a4", 69.0);
    "d5" flute("d5", 74.0);
    "g5" flute("g5", 79.0);
    "c6" flute("c6", 84.0);
}

tones! { UPRIGHTS, "tones/upright", ["tone", "bass", "acoustic"],
    "e1" upright("e1", 28.0);
    "a1" upright("a1", 33.0);
    "d2" upright("d2", 38.0);
    "g2" upright("g2", 43.0);
    "c3" upright("c3", 48.0);
    "f3" upright("f3", 53.0);
}

tones! { GUITARS, "tones/muted guitar", ["tone", "guitar", "pluck"],
    "e2" guitar("e2", 40.0);
    "a2" guitar("a2", 45.0);
    "d3" guitar("d3", 50.0);
    "g3" guitar("g3", 55.0);
    "c4" guitar("c4", 60.0);
    "f4" guitar("f4", 65.0);
    "b4" guitar("b4", 71.0);
}

tones! { KEYS, "tones/mellow keys", ["tone", "keys", "warm"],
    "e2" keys("e2", 40.0);
    "b2" keys("b2", 47.0);
    "f#3" keys("f#3", 54.0);
    "c#4" keys("c#4", 61.0);
    "g#4" keys("g#4", 68.0);
    "d#5" keys("d#5", 75.0);
    "a#5" keys("a#5", 82.0);
}

tones! { CHOPS, "chops", ["chop", "vocal", "soul"],
    "ah" chop("ah", Chop { note: 60.0, seconds: 0.5, tone: |p| sing(&AH, p), bend: flat, harmony: &[], breath: (0.0, 0.0) }, 1);
    "oh" chop("oh", Chop { note: 58.0, seconds: 0.6, tone: |p| sing(&OH, p), bend: |t| -0.8 * (t / 0.5).powi(3), harmony: &[], breath: (0.0, 0.0) }, 2);
    "hey" chop("hey", Chop { note: 63.0, seconds: 0.42, tone: |p| sing(&blend(&EH, &EE, (p.t - 0.14) / 0.18), p), bend: |t| 1.5 * (-t / 0.05).exp() - 2.0 * (t / 0.4).powi(2), harmony: &[], breath: (0.035, 1900.0) }, 3);
    "yeah" chop("yeah", Chop { note: 60.0, seconds: 0.7, tone: |p| sing(&blend(&EE, &blend(&EH, &AH, (p.t - 0.2) / 0.2), p.t / 0.13), p), bend: |t| if t < 0.25 { 0.0 } else { -3.0 * rise(t - 0.25, 0.05) }, harmony: &[], breath: (0.0, 0.0) }, 4);
    "wo" chop("wo", Chop { note: 55.0, seconds: 0.55, tone: |p| sing(&blend(&OO, &OH, p.t / 0.14), p), bend: |t| -2.0 * (-t / 0.06).exp(), harmony: &[], breath: (0.0, 0.0) }, 5);
    "wow" chop("wow", Chop { note: 62.0, seconds: 0.8, tone: |p| sing(&if p.t < 0.3 { blend(&OO, &AH, p.t / 0.16) } else { blend(&AH, &OO, (p.t - 0.34) / 0.25) }, p), bend: |t| 3.0 * math::sin2pi((t / 1.5).min(0.5)) - 1.0, harmony: &[], breath: (0.0, 0.0) }, 6);
    "da" chop("da", Chop { note: 60.0, seconds: 0.26, tone: |p| sing(&blend(&EH, &AH, p.t / 0.05), p), bend: flat, harmony: &[], breath: (0.008, 3800.0) }, 7);
    "hoo" chop("hoo", Chop { note: 67.0, seconds: 0.5, tone: |p| sing(&OO, p), bend: |t| -5.0 * (-t / 0.045).exp(), harmony: &[], breath: (0.04, 900.0) }, 8);
    "ooh together" chop("ooh together", Chop { note: 56.0, seconds: 1.1, tone: |p| sing(&OO, p), bend: flat, harmony: &[4.0, 7.0, 11.0], breath: (0.0, 0.0) }, 9);
    "ah together" chop("ah together", Chop { note: 53.0, seconds: 1.0, tone: |p| sing(&AH, p), bend: flat, harmony: &[3.0, 7.0, 10.0], breath: (0.0, 0.0) }, 10);
    "run down" chop("run down", Chop { note: 60.0, seconds: 0.95, tone: |p| sing(&blend(&AH, &OH, p.t / 0.8), p), bend: |t| [3.0, 0.0, -2.0, -5.0, -2.0][((t / 0.13) as usize).min(4)], harmony: &[], breath: (0.0, 0.0) }, 11);
    "breath" { let mut x = Stereo::new(frames(0.6)); for (side, s) in [(&mut x.l, 3u64), (&mut x.r, 4)] { *side = hiss(frames(0.6), CHOIR.air_tone, s); side.truncate(frames(0.6)); } x.width(0.5); x.shape(|t| (0.12 + 0.88 * (t / 0.4).min(1.0).powi(2)) * (1.0 - ((t - 0.42).max(0.0) / 0.15).min(1.0))); one_shot("breath", x) };
}

tones! { TEXTURES, "textures", ["texture", "evolving", "for grains"],
    "vowels" vowels("vowels");
    "bow travel" bow_travel("bow travel");
    "glass garden" glass_garden("glass garden");
}

tones! { HITS, "hits", ["hit", "one-shot", "big"],
    "orchestra" orchestra("orchestra");
    "brass chord" staged("brass chord", 48.0, chord(&Section { players: 3, ..BRASS }, 48.0, &[-12.0, 0.0, 7.0, 10.0, 15.0, 19.0], frames(0.6), short(0.01, 0.17, 0.05), 5), 1.0, 0.18);
    "strings short" staged("strings short", 48.0, chord(&Section { players: 4, ..STRINGS }, 48.0, &[-12.0, 0.0, 12.0, 15.0, 19.0, 24.0], frames(0.7), short(0.005, 0.12, 0.07), 9), 1.3, 0.25);
    "choir shout" staged("choir shout", 48.0, chord(&Section { players: 4, scoop: 80.0, tone: |p| sing(&AH, p), ..CHOIR }, 48.0, &[0.0, 7.0, 12.0, 15.0, 19.0], frames(0.8), short(0.012, 0.28, 0.07), 13), 1.8, 0.3);
    "organ stab" {
        // Drawbars through a hot preamp: the chord of a thousand warehouses.
        let organ = Section { players: 2, detune: 6.0, vibrato: (6.4, 6.0), wander: 0.0, scoop: 0.0, tone: |p| [1.0, 0.8, 0.7, 0.45, 0.0, 0.35, 0.0, 0.3].get(p.h as usize - 1).copied().unwrap_or(0.0), air: 0.0, air_tone: &[], width: 0.5, top: 14_000.0 };
        let mut x = chord(&organ, 48.0, &[0.0, 3.0, 7.0, 10.0, 14.0], frames(0.45), short(0.001, 0.13, 0.045), 21).level();
        x.each(|c| warm(c, 10.0));
        staged("organ stab", 48.0, x, 0.9, 0.16)
    };
    "piano octave" {
        let mut x = Stereo::new(frames(1.6));
        for (i, k) in [24.0f32, 36.0, 48.0, 55.0, 60.0].iter().enumerate() {
            let (hz, trig) = ([math::note_to_hz(*k)], strike(x.len()));
            let ports: [(&str, &[f32]); 5] = [("hz", &hz), ("trig", &trig), ("velocity", &[1.0]), ("hardness", &[0.65]), ("pedal", &[1.0])];
            let mut o = play("piano", &Config::default(), x.len(), i as u64, &ports);
            x.add(&Stereo { r: o.swap_remove(1), l: o.swap_remove(0) }, 0, 0.5);
        }
        staged("piano octave", 48.0, x, 1.4, 0.15)
    };
    "rave chord" {
        let saws = Section { players: 5, detune: 16.0, vibrato: (0.0, 0.0), wander: 0.0, scoop: 0.0, tone: |p| 1.0 / p.h / (1.0 + (p.hz / (900.0 + 9000.0 * (-p.t / 0.07).exp())).powi(4)).sqrt(), air: 0.0, air_tone: &[], width: 1.0, top: 14_000.0 };
        staged("rave chord", 48.0, chord(&saws, 48.0, &[-12.0, 0.0, 3.0, 7.0, 10.0], frames(0.6), short(0.0008, 0.2, 0.06), 31), 1.0, 0.2)
    };
    "bell choir" {
        let mut x = chord(&Section { players: 3, tone: |p| sing(&OO, p), ..CHOIR }, 60.0, &[0.0, 7.0, 12.0], frames(1.4), short(0.03, 0.4, 0.2), 41);
        let bells: Vec<Mode> = [0.0f32, 7.0, 12.0, 19.0].iter().flat_map(|k| { let hz = math::note_to_hz(60.0 + k); [(1.0, 0.5, 1.6), (2.0, 0.35, 1.2), (2.76, 0.3, 0.8), (5.4, 0.2, 0.35)].map(|(r, a, t)| Mode { width: 0.1, ..Mode::new(hz * r, a * 0.4, t) }) }).collect();
        modes(&bells, &mut x);
        staged("bell choir", 60.0, x, 2.2, 0.3)
    };
}
