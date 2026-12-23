//! A small song that needs no stock devices or samples: for tests, and for
//! pictures of views while content is being worked on.

use std::sync::Arc;

use innards_circuit::stock;
use innards_dsp::{Config, Sample, Zone};
use innards_engine::{Node, Patch, PatchBuilder, View, VoiceMode, layout};
use innards_content::songs::Song;
use innards_song::*;

fn tidy(p: Arc<Patch>) -> Arc<Patch> {
    let mut p = (*p).clone();
    let size = |n: &Node| Some([150.0, 44.0 + 18.0 * n.kind.num_inputs().max(1) as f32]);
    let places = layout(&p, &size, &|_, port, _| 40.0 + 18.0 * port as f32);
    for n in &mut p.nodes {
        n.pos = places.get(&n.id).copied();
    }
    Arc::new(p)
}

/// Two oscillators into a ladder filter, with an envelope for each.
pub fn synth() -> Arc<Patch> {
    let mut o = PatchBuilder::new("Oscillators");
    let (hz, shape, detune) = (o.input("hz"), o.input("shape"), o.input("detune"));
    let ratio = o.scale(detune, 1.0 / 12.0);
    let ratio = o.exp2(ratio);
    let other = o.mul(hz, ratio);
    let a = o.kernel("one", "osc", Config::default(), &[("hz", hz), ("shape", shape)]);
    let b = o.kernel("two", "osc", Config::default(), &[("hz", other), ("shape", shape)]);
    let both = o.add(a.first(), b.first());
    o.output("out", both);
    let oscillators = tidy(o.build());

    let mut b = PatchBuilder::new("Fixture");
    b.meta("synth", "A plain subtractive synthesizer.", 0.555);
    b.voice_mode(VoiceMode::poly(8));
    let shape = b.param("shape", 2.0, 0.0, 3.0);
    let detune = b.param("detune", 0.08, 0.0, 12.0);
    let cutoff = b.param("cutoff", 900.0, 40.0, 16_000.0);
    let resonance = b.param("resonance", 0.35, 0.0, 1.0);
    let depth = b.param("env depth", 2.5, 0.0, 6.0);
    let stage = |b: &mut PatchBuilder, n: &str, d: [f32; 4]| {
        let names = ["attack", "decay", "sustain", "release"];
        let sigs: Vec<_> = names
            .iter()
            .zip(d)
            .map(|(s, d)| b.param(&format!("{n} {s}"), d, 0.001, if *s == "sustain" { 1.0 } else { 4.0 }))
            .collect();
        let (gate, trig) = (b.voice_gate(), b.voice_trigger());
        let mut wires = vec![("gate", gate), ("trig", trig)];
        wires.extend(names.iter().copied().zip(sigs));
        b.kernel(&format!("{n} envelope"), "adsr", Config::default(), &wires).first()
    };
    let amp = stage(&mut b, "amp", [0.004, 0.4, 0.6, 0.3]);
    let env = stage(&mut b, "filter", [0.002, 0.35, 0.2, 0.3]);
    let note = b.voice_note();
    let hz = b.offset(note, -69.0);
    let hz = b.scale(hz, 1.0 / 12.0);
    let hz = b.exp2(hz);
    let hz = b.scale(hz, 440.0);
    let osc = b.instance1("oscillators", &oscillators, &[hz, shape, detune]);
    let lift = b.mul(env, depth);
    let lift = b.exp2(lift);
    let fc = b.mul(cutoff, lift);
    let f = b.kernel("ladder", "ladder", Config::default(), &[("in", osc), ("cutoff", fc), ("resonance", resonance)]);
    let velocity = b.voice_velocity();
    let level = b.mul(amp, velocity);
    let voice = b.mul(f.first(), level);
    let sum = b.voice_sum(voice);
    let level = b.param("level", 0.5, 0.0, 1.0);
    let out = b.mul(sum, level);
    b.output("left", out);
    b.output("right", out);
    b.section("Oscillators", View::Scope, &["shape", "detune"], Some("oscillators/one"));
    b.section("Filter", View::Filter, &["cutoff", "resonance", "env depth"], None);
    let four = |n: &str| ["attack", "decay", "sustain", "release"].map(|s| format!("{n} {s}"));
    for (title, n) in [("Filter envelope", "filter"), ("Loudness", "amp")] {
        let names = four(n);
        b.section(title, View::Envelope, &names.each_ref().map(String::as_str), None);
    }
    b.section("Out", View::Knobs, &["level"], None);
    tidy(b.build())
}

/// Both channels through a diode clipper.
pub fn clipper() -> Arc<Patch> {
    let c = Arc::new(stock::by_key("diode-clipper").map_or_else(Default::default, |c| c.circuit));
    let mut b = PatchBuilder::new("Clipper");
    b.meta("circuit", "Two diodes and a capacitor.", 0.18);
    let inputs = c.inputs();
    let audio = inputs.first().map_or(String::new(), |i| i.name.clone());
    let knobs: Vec<_> =
        inputs.iter().skip(1).map(|i| (i.name.clone(), b.param(&i.name.to_lowercase(), i.default, 0.0, 1.0))).collect();
    for side in ["left", "right"] {
        let x = b.input(side);
        let mut wires = vec![(audio.as_str(), x)];
        wires.extend(knobs.iter().map(|(n, s)| (n.as_str(), *s)));
        let out = b.circuit(&format!("board {side}"), &c, 2, &wires).first();
        b.output(side, out);
    }
    let names: Vec<_> = inputs.iter().skip(1).map(|i| i.name.to_lowercase()).collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    b.section("Circuit", View::Circuit, &names, Some("board left"));
    tidy(b.build())
}

/// Noise bursts, one bar long.
fn hats(bpm: f64) -> Sample {
    let sr = 48_000.0;
    let step = (60.0 / bpm / 4.0 * sr as f64) as usize;
    let mut seed = 1u32;
    let x = (0..step * 16).map(|i| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
        let accent = if (i / step) % 4 == 2 { 0.5 } else { 0.2 };
        noise * accent * (-((i % step) as f32) / 900.0).exp()
    });
    let mut s = Sample::mono("hats", sr, x.collect());
    s.bpm = Some(bpm as f32);
    s.slices = (0..16).map(|i| i * step).collect();
    s
}

/// Eight drums made of a sine and noise, on the usual keys.
const DRUMS: [(&str, u8, f32, f32, f32); 8] = [
    // name, key, Hz, share of noise, decay in seconds
    ("kick", 36, 55.0, 0.02, 0.16),
    ("rim", 37, 820.0, 0.3, 0.02),
    ("snare", 38, 190.0, 0.7, 0.09),
    ("clap", 39, 900.0, 0.95, 0.07),
    ("hat closed", 42, 6000.0, 0.9, 0.02),
    ("tom low", 45, 110.0, 0.05, 0.2),
    ("hat open", 46, 6000.0, 0.9, 0.15),
    ("ride", 51, 4200.0, 0.6, 0.35),
];

/// A sampler with one drum per key.
pub fn kit() -> Arc<Patch> {
    let zone = |d: &(&str, u8, f32, f32, f32)| Zone {
        sample: format!("kit/{}", d.0),
        lo: d.1,
        hi: d.1,
        root: d.1 as f32,
        one_shot: true,
        ..Default::default()
    };
    let config = Config { zones: DRUMS.iter().map(zone).collect(), ..Default::default() };
    let mut b = PatchBuilder::new("Kit");
    b.meta("drums", "Eight plain drums.", 0.18);
    b.voice_mode(VoiceMode::poly(12));
    let (note, velocity, trig) = (b.voice_note(), b.voice_velocity(), b.voice_trigger());
    let pads = b.kernel("pads", "sampler", config, &[("trig", trig), ("note", note), ("velocity", velocity)]);
    let out = b.voice_sum(pads.first());
    b.output("left", out);
    b.output("right", out);
    b.section("Pads", View::Pads, &[], Some("pads"));
    tidy(b.build())
}

fn drum((name, _, hz, noisy, decay): (&str, u8, f32, f32, f32)) -> Sample {
    let sr = 48_000.0;
    let mut seed = 7u32;
    let x = (0..(sr * decay * 7.0) as usize).map(|i| {
        let t = i as f32 / sr;
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
        let tone = (std::f32::consts::TAU * hz * (t + 0.02 * (1.0 - (-t * 40.0).exp()))).sin();
        (tone * (1.0 - noisy) + noise * noisy) * 0.7 * (-t / decay).exp()
    });
    Sample::mono(name, sr, x.collect())
}

/// [`song`] with a drum track: four bars that repeat.
pub fn groove() -> Project {
    let mut p = song();
    for d in DRUMS {
        p.samples.insert(format!("kit/{}", d.0), Arc::new(drum(d)));
    }
    let (kit, bar) = (kit(), p.bar());
    let t = p.add_track("Drums", TrackKind::Instrument, 0.975);
    p.set_instrument(t, &kit);
    let mut notes = Vec::new();
    for b in 0..2 {
        let at = b as f64 * 4.0;
        let mut hit = |beat: f64, key: u8, vel: f32| notes.push(Note::new(at + beat, 0.2, key, vel));
        for k in [0.0, 1.75, 2.5].iter().chain(&[3.75][..b]) {
            hit(*k, 36, if *k == 0.0 { 1.0 } else { 0.8 });
        }
        hit(1.0, 38, 0.95);
        hit(3.0, 38, 0.95);
        hit(2.25, 38, 0.25);
        hit(3.0, 39, 0.5);
        for i in (0..16).filter(|i| *i != 14) {
            hit(i as f64 * 0.25, 42, [0.8, 0.3, 0.55, 0.35][i % 4]);
        }
        hit(3.5, 46, 0.7);
        if b == 1 {
            hit(3.25, 45, 0.6);
            hit(3.5, 45, 0.75);
        }
    }
    let id = p.add_notes(t, 0, bar * 8, "Beat", notes);
    if let Some(c) = p.clip_mut(id) {
        c.loop_len = Some(bar * 2);
    }
    p
}

/// Four tracks, eight bars.
pub fn song() -> Project {
    let mut p = Project::new("Fixture", 112.0);
    p.key = Key { root: 9, scale: 2 };
    let bar = p.bar();
    let (synth, clipper) = (synth(), clipper());
    let note = Note::new;

    let bass = p.add_track("Bass", TrackKind::Instrument, 0.555);
    p.set_instrument(bass, &synth);
    p.add_insert(bass, &clipper);
    let line = [33, 33, 45, 33, 36, 33, 43, 40];
    let notes = (0..32).map(|i| note(i as f64 * 0.5, 0.4, line[i % 8] + [0, 0, 5, 3][i / 8], 0.6 + 0.3 * (i % 2) as f32));
    let id = p.add_notes(bass, 0, bar * 8, "Line", notes.collect());
    if let Some(c) = p.clip_mut(id) {
        c.loop_len = Some(bar * 4);
    }

    let chords = p.add_track("Chords", TrackKind::Instrument, 0.235);
    let d = p.set_instrument(chords, &synth);
    if let Some(d) = p.device_mut(d) {
        d.params.extend([("amp attack".into(), 0.2), ("amp release".into(), 1.2), ("cutoff".into(), 500.0)]);
    }
    let each = [[57, 60, 64, 67], [57, 60, 65, 69], [55, 59, 62, 67], [53, 57, 60, 64]];
    let notes = each.iter().enumerate().flat_map(|(i, c)| c.iter().map(move |k| note(i as f64 * 4.0, 3.8, *k, 0.5)));
    p.add_notes(chords, 0, bar * 4, "Pads", notes.collect());
    p.add_notes(chords, bar * 4, bar * 4, "Pads high", each[0].iter().map(|k| note(0.0, 16.0, k + 12, 0.4)).collect());

    let tune = p.add_track("Lead", TrackKind::Instrument, 0.855);
    p.set_instrument(tune, &synth);
    let words = ["o-", "pen", "me", "up", "and", "look", "in-", "side"];
    let keys = [69, 72, 76, 74, 72, 69, 67, 69];
    let sung = keys.iter().zip(words).enumerate().map(|(i, (k, w))| note(i as f64 * 1.5, 1.3, *k, 0.8).lyric(w));
    p.add_notes(tune, bar * 4, bar * 4, "Tune", sung.collect());

    let hat = p.add_track("Hats", TrackKind::Audio, 0.425);
    p.samples.insert("hats", Arc::new(hats(112.0)));
    let id = p.fresh_id();
    let content = Content::Audio(AudioClip { sample: "hats".into(), ..Default::default() });
    let c = Clip { id, len: bar * 8, loop_len: Some(bar), name: "Hats".into(), content, ..Default::default() };
    if let Some(t) = p.track_mut(hat) {
        t.clips.push(Arc::new(c));
    }
    p.markers = vec![Marker { tick: 0, name: "Verse".into() }, Marker { tick: bar * 4, name: "Chorus".into() }];
    p.loop_range = (0, bar * 8);
    p.loop_on = true;
    p
}

/// A library in `dir` that remembers `n` saved songs.
pub fn library(dir: &std::path::Path, n: usize) -> crate::library::Library {
    let lib = crate::library::Library::at(dir);
    let names = ["Kitchen at 2 am", "First try", "Untitled 7", "Rain on tin, long version", "Loop for Ada", "Bells"];
    for (i, name) in names.iter().take(n).enumerate().rev() {
        let mut p = (DEMOS[i % DEMOS.len()].build)();
        p.name = name.to_string();
        let at = dir.join("songs").join(name);
        if file::save(&p, &at).is_ok() {
            lib.remember(&at);
        }
    }
    lib
}

/// `n` stand-ins, repeated if need be.
pub fn demos(n: usize) -> &'static [Song] {
    DEMOS.into_iter().cycle().take(n).collect::<Vec<_>>().leak()
}

/// Stand-ins for demo songs, for pictures of the start screen.
const DEMOS: [Song; 5] = [
    Song { id: "one", title: "Night Bus", style: "slow house", blurb: "A bass that breathes with the kick. Open the filter and follow it down to the capacitor.", hue: 0.555, build: demo::<0> },
    Song { id: "two", title: "Paper Boats", style: "chamber pop", blurb: "Strings, a small choir and one patient piano.", hue: 0.235, build: demo::<1> },
    Song { id: "three", title: "Copper", style: "techno", blurb: "Everything here is one oscillator, bent eleven ways; the wiring of the bell is worth a look, and so is the delay behind it.", hue: 0.08, build: demo::<2> },
    Song { id: "four", title: "Undergrowth", style: "ambient", blurb: "Seven minutes of weather.", hue: 0.425, build: demo::<3> },
    Song { id: "five", title: "Say It Backwards", style: "synth pop", blurb: "The singer is made of tubes. Dive in and move her tongue.", hue: 0.855, build: demo::<4> },
];

/// Made-up notes over a made-up form.
fn demo<const N: u64>() -> Project {
    let mut p = Project::new(DEMOS[N as usize].title, 84.0 + 11.0 * N as f64);
    p.key = Key { root: (N * 5 % 12) as u8, scale: (N % 3) as u8 };
    let bar = p.bar();
    let mut dice = N.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut roll = |n: u64| {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        dice % n
    };
    for i in 0..6 + N as usize {
        let t = p.add_track(&format!("Part {i}"), TrackKind::Instrument, ((i as u64 * 5 + N * 3) % 12) as f32 / 12.0);
        let (base, step) = (30 + 6 * i as u8, [4.0, 1.0, 0.5, 0.25][roll(4) as usize]);
        let mut at = [0, 4, 8, 16][roll(4) as usize];
        while at < 48 + 8 * N as i64 {
            let len = [4, 8, 8, 16][roll(4) as usize];
            let n = (len as f64 * 4.0 / step) as u64;
            let note = |k: u64, up: u64| Note::new(k as f64 * step, step * 0.9, base + up as u8, 0.4 + 0.05 * up as f32);
            let notes = (0..n).filter_map(|k| if roll(4) > 0 { Some(note(k, roll(12))) } else { None }).collect();
            p.add_notes(t, at * bar, len * bar, "Bit", notes);
            at += len + [0, 0, 8][roll(3) as usize];
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Desk, Place, Shell};
    use innards_ui::Headless;

    #[test]
    fn the_drums_play() {
        let mut p = groove();
        p.tracks.retain(|t| t.name == "Drums");
        let r = render(&p, &RenderOptions { range: Some((0, 960 * 8)), ..Default::default() }, |_| true);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        let peak = r.left.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
        assert!((0.1..1.5).contains(&peak), "{peak}");
    }

    #[test]
    fn the_fixture_plays() {
        let r = render(&song(), &RenderOptions { range: Some((0, 960 * 16)), ..Default::default() }, |_| true);
        let rms = (r.left.iter().map(|x| x * x).sum::<f32>() / r.left.len() as f32).sqrt();
        assert!((0.01..0.5).contains(&rms), "{rms}");
    }

    /// Every place can be drawn while playing, and dives come back up.
    #[test]
    fn every_place_draws() {
        let mut desk = Desk::offline();
        desk.open(song(), None);
        let (track, d) = (desk.p.tracks[0].id, desk.p.tracks[0].instrument.as_ref().map_or(0, |d| d.id));
        let (notes, audio) = (desk.p.tracks[0].clips[0].id, desk.p.tracks[3].clips[0].id);
        let fx = desk.p.tracks[0].inserts[0].clone();
        let board = fx.patch.nodes.iter().find(|n| n.label == "board left").map(|n| n.id).expect("board");
        let osc = desk.p.tracks[0].instrument.as_ref().and_then(|d| d.patch.nodes.iter().find(|n| n.label == "oscillators"));
        let osc = osc.map(|n| n.id).expect("oscillators");
        let mut shell = Shell::new(desk);
        let mut h = Headless::new(1200, 760, 1.0).expect("headless");
        shell.desk.toggle_play();
        let visit = |shell: &mut Shell, h: &mut Headless, places: Vec<Place>| {
            shell.desk.go([]);
            for p in places {
                shell.desk.dive(p.clone());
                assert_eq!(*shell.desk.place(), p);
                for _ in 0..30 {
                    shell.desk.run(1.0 / 60.0);
                    h.frame(shell);
                }
            }
            while shell.desk.depth().len() > 2 {
                h.key("cmd+up").wait(500).frame(shell);
            }
        };
        visit(&mut shell, &mut h, vec![Place::Mixer]);
        visit(&mut shell, &mut h, vec![Place::Clip(notes)]);
        visit(&mut shell, &mut h, vec![Place::Clip(audio), Place::Sample("hats".into())]);
        let inside = |path| Place::Patch { device: d, path };
        visit(&mut shell, &mut h, vec![Place::Track(track), inside(vec![]), inside(vec![osc])]);
        let bench = Place::Circuit { device: fx.id, path: vec![], node: board };
        visit(&mut shell, &mut h, vec![Place::Patch { device: fx.id, path: vec![] }, bench]);
        assert_eq!(*shell.desk.place(), Place::Song);
        h.key("cmd+up").wait(500).frame(&mut shell);
        assert_eq!(*shell.desk.place(), Place::Home);
    }
}
