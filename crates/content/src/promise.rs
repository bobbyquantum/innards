//! What songs of today rely on tomorrow: names of parts, sounds and scales,
//! the order of sockets, and what a song sounds like. `examples/keep.rs`
//! writes it down for a version, and `tests/old.rs` holds all later ones to it.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Arc;

use innards_circuit::model::{BjtKind, Circuit, DiodeKind, Part, PartKind, Taper, TriodeKind, Wire};
use innards_dsp::kernel::Zone;
use innards_dsp::{Config, Sample, SamplePool, registry};
use innards_engine::graph::{Edge, Meta, Origin, Port, Section};
use innards_engine::{Curve, NodeId, NodeKind, ParamSpec, Patch, Prim, Unit, View, VoiceMode};
use innards_song::model::{Lane, SCALES, Strip};
use innards_song::pack::{Card, Organ, Pack};
use innards_song::pins::Pin;
use innards_song::{
    AudioClip, Clip, Content, Control, Device, Group, Key, Marker, Note, Point, Project, RenderOptions, Send, Sends, Target, TempoPoint, TrackKind,
    render,
};

use crate::factory;
use crate::report::{bands, lufs};

/// One line for everything that files know by its name or number.
pub fn names() -> String {
    let mut out = String::new();
    let mut line = |words: &[String]| _ = writeln!(out, "{}", words.join("\t"));
    for k in registry() {
        // Cables go by the number of a socket, and what has no cable reads the
        // socket's own value.
        let ins = k.inputs.iter().map(|p| format!("{}={}", p.name, p.default));
        let words = ["kernel".to_string(), k.kind.into()].into_iter().chain(ins).chain(["->".into()]);
        line(&words.chain(k.outputs.iter().map(|o| o.to_string())).collect::<Vec<_>>());
    }
    for (name, steps) in SCALES {
        line(&["scale".into(), name.to_string(), format!("{steps:?}")]);
    }
    for r in factory::recipes() {
        let s = (r.make)();
        let power = s.channels.iter().flatten().map(|x| (x * x) as f64).sum::<f64>() / (s.len() * s.channels.len()).max(1) as f64;
        let db = 10.0 * power.max(1e-12).log10();
        line(&["sound".into(), r.name.into(), format!("{:.3}", s.seconds()), format!("{db:.1}"), format!("{}", s.root)]);
    }
    out
}

/// Loudness and balance of a song at three places, a bar each.
pub fn sound(p: &Project) -> Vec<[f32; 8]> {
    let bar = p.bar();
    let bars = p.end() / bar;
    let place = |quarter: i64| {
        let from = bars * quarter / 4 * bar;
        let o = RenderOptions { range: Some((from, from + bar)), tail: 0.0, ..Default::default() };
        let r = render(p, &o, |_| true);
        let mid: Vec<f32> = r.left.iter().zip(&r.right).map(|(a, b)| (a + b) * 0.5).collect();
        let b = bands(&mid, r.sample_rate);
        std::array::from_fn(|i| if i == 0 { lufs(&r.left, &r.right, r.sample_rate) } else { b[i - 1] })
    };
    (1..4).map(place).collect()
}

/// A device with one of every part there is, wired to nothing.
pub fn everything() -> Arc<Patch> {
    let mut p = Patch { name: "Everything".into(), inputs: vec!["left".into()], outputs: vec!["left".into()], ..Default::default() };
    let circuits = innards_circuit::stock::all().into_iter().map(|c| c.circuit).chain([every_component()]);
    let circuits = circuits.map(|c| Prim::Circuit { circuit: Arc::new(c), oversample: 2 });
    let more = [Prim::SampleRate, Prim::Tempo, Prim::Beat, Prim::Playing, Prim::ModWheel];
    for prim in Prim::palette().into_iter().chain(more).chain(registry().map(|k| Prim::kernel(k.kind))).chain(circuits) {
        p.add_node(prim.input_names().join(" "), NodeKind::Prim(prim), [0.0; 2]);
    }
    let views = [
        View::Knobs, View::Envelope, View::Filter, View::Scope, View::Spectrum, View::Eq, View::Reduction, View::Pitch, View::Sample,
        View::Pads, View::Grains, View::Steps, View::Bands, View::Circuit, View::Space, View::Voice, View::Selector,
    ];
    let section = |view| Section { title: format!("{view:?}"), view, params: vec!["knob".into()], source: Some("a/b".into()) };
    p.meta = Meta { sections: views.map(section).into(), voice: Some(VoiceMode::default()), ..Default::default() };
    Arc::new(p)
}

fn every_component() -> Circuit {
    use PartKind::*;
    let diodes = [DiodeKind::Silicon, DiodeKind::Germanium, DiodeKind::Schottky, DiodeKind::RedLed, DiodeKind::Zener5V1].map(Diode);
    let transistors = [BjtKind::Silicon, BjtKind::HighGain, BjtKind::Germanium].into_iter().flat_map(|k| [Npn(k), Pnp(k)]);
    let pots = [Taper::Linear, Taper::Log, Taper::ReverseLog]
        .into_iter()
        .flat_map(|taper| [Pot { ohms: 1e4, taper, set: 0.5 }, Rheostat { ohms: 1e4, taper, set: 0.5 }]);
    let others = [
        Resistor(1e3), Capacitor(1e-6), Inductor(0.1), Njf, Nmos, Pmos, Triode(TriodeKind::HighMu), Triode(TriodeKind::MediumMu),
        OpAmp { rail: 9.0 }, Transformer { ratio: 2.0 }, Battery(9.0), Rail(9.0), Ground, Input { volts: 1.0, ohms: 1e3 },
        Output { gain: 1.0, ac: true }, Ota { gm: 1e-3, imax: 1e-3 },
        Opto { dark: 1e7, lit: 1e3, fall: 0.2 },
    ];
    let all = others.into_iter().chain(diodes).chain(transistors).chain(pots);
    let part = |(i, kind)| Part { id: i as u32, label: format!("X{i}"), kind, at: [i as i32 * 10, 0], rot: (i % 4) as u8, flip: i % 2 == 1 };
    Circuit { name: "every component".into(), blurb: "one of each".into(), parts: all.enumerate().map(part).collect(), wires: vec![Wire { points: vec![[0, 5], [9, 5]] }] }
}

// What follows is in `tests/old/0.9.0` as that version wrote it, and is compared
// with it value by value: a field that is read by another name would silently be
// what it is by default, so everything here is something else. Don't change it.
// For what is new later, make another song or pack beside it.

/// A song with every field that a file can have.
pub fn song() -> Project {
    let mut p = Project::new("Näh und fern", 97.5);
    (p.artist, p.notes) = ("Somebody".into(), "First line\nsecond “line”".into());
    p.tempo = vec![TempoPoint::new(0, 97.5), TempoPoint { tick: 3840, bpm: 140.0, glide: true }, TempoPoint::new(7680, 60.25)];
    (p.signature, p.key) = ((7, 8), Key { root: 6, scale: 5 });
    (p.loop_on, p.loop_range) = (true, (960, 6720));
    p.markers = vec![Marker { tick: 1920, name: "Bridge".into() }];
    for (name, s) in kept_sounds().iter() {
        p.samples.insert(name, s.clone());
    }
    let whose = Origin { work: "“Bell” by Bob".into(), alike: true, words: "Ask Bob\nfirst".into() };
    p.whose.insert("take".into(), vec![whose]);

    let lead = p.add_track("Lead", TrackKind::Instrument, 0.25);
    let room = p.add_track("Room", TrackKind::Bus, 0.5);
    let voice = p.add_track("Voice", TrackKind::Audio, 0.75);
    let strip = |gain_db| Strip { gain_db, pan: -0.5, width: 1.5, mute: true, solo: true };
    let control = |number, sends| Control { from: "Knob box".into(), channel: 3, number, sends };

    let mut synth = p.make_device(&kept_player());
    (synth.name, synth.preset) = ("My player".into(), Some("soft one".into()));
    synth.voice = VoiceMode { voices: 5, unison: 3, detune: 7.5, glide: 0.125, legato: true };
    for (i, sends) in [Sends::Place, Sends::Fine, Sends::Steps, Sends::StepsAround64, Sends::Presses].into_iter().enumerate() {
        let knob = format!("knob {i}");
        synth.params.insert(knob.clone(), 0.125 * (i + 1) as f32);
        synth.links.insert(knob, control(10 + i as u8, sends));
    }
    let of_synth = synth.id;
    let mut effect = p.make_device(&kept_effect());
    (effect.bypass, effect.sidechain) = (true, Some(voice));

    let mut words = vec![Note::new(0.0, 1.0, 60, 0.5).lyric("la"), Note::new(1.0, 0.5, 67, 0.75).slide(), Note::new(1.5, 0.5, 72, 1.0)];
    words[2].muted = true;
    let notes = p.add_notes(lead, 480, 7680, "Verse", words);
    let c = p.clip_mut(notes).expect("a clip");
    (c.offset, c.loop_len, c.muted, c.transpose) = (240, Some(1920), true, -5);

    let t = p.track_mut(lead).expect("a track");
    (t.instrument, t.strip, t.output) = (Some(synth), strip(-3.5), Some(room));
    t.inserts.push(effect);
    t.sends = vec![Send { to: room, gain_db: -9.5, pre: true }];
    (t.height, t.show_automation, t.resting) = (111.0, true, true);
    t.links = vec![(Target::Gain, control(7, Sends::Place)), (Target::Pan, control(8, Sends::Fine)), (Target::Send(0), control(9, Sends::Steps))];
    let targets = [
        Target::Gain, Target::Pan, Target::Send(0), Target::Wheel, Target::Bend, Target::Pressure,
        Target::Param { device: of_synth, name: "knob 1".into() },
    ];
    for (i, target) in targets.into_iter().enumerate() {
        let mut l = Lane::new(target);
        l.points = vec![Point { tick: 240, value: 0.25, bend: 0.5, hold: false }, Point { tick: 2400, value: 0.75, bend: -0.25, hold: true }];
        (l.off, l.folded, l.cuts) = (i % 2 == 0, i % 3 == 0, vec![960, 1920]);
        t.automation.push(l);
    }

    let id = p.fresh_id();
    let mut take = AudioClip { sample: "take".into(), start: 0.25, gain_db: -2.5, fade_in: 0.125, fade_out: 0.375, rate: 1.5, ..Default::default() };
    (take.reverse, take.round) = (true, (true, false));
    let t = p.track_mut(voice).expect("a track");
    t.clips.push(Arc::new(Clip { id, start: 1920, len: 960, name: "Take".into(), content: Content::Audio(take), ..Default::default() }));
    Arc::make_mut(&mut p.master).strip = strip(-1.5);
    let inside = p.device(of_synth).and_then(|d| d.1.patch.nodes.first()).map_or(NodeId(0), |n| n.id);
    p.pins = vec![
        Pin::Mixer, Pin::Track(lead), Pin::Clip(notes), Pin::Sample("take".into()),
        Pin::Wiring { device: of_synth, path: vec![] },
        Pin::Circuit { device: of_synth, path: vec![], node: inside },
        Pin::Keys { device: of_synth, path: vec![], node: inside },
    ];
    p
}

/// What songs can have since 0.9.3, beside [`song`].
pub fn newer() -> Project {
    let mut p = Project::new("Grouped", 100.0);
    let ids = ["Kick", "Snare", "Bass"].map(|n| p.add_track(n, TrackKind::Instrument, 0.5));
    let id = p.fresh_id();
    p.groups.push(Group { id, name: "Kit".into(), hue: 0.75, folded: true });
    for t in &ids[..2] {
        p.track_mut(*t).expect("a track").group = Some(id);
    }
    p.ends_at = Some(12_345);
    p
}

/// Two packs with every field, by the names of their files: one that is given
/// away, and one that is shared alike.
pub fn packs() -> [(&'static str, Pack); 2] {
    let origin = |work: &str, alike| Origin { work: work.into(), alike, words: format!("{work}, and others") };
    let card = Card {
        name: "Näh’s box".into(),
        maker: "Näh".into(),
        words: "Two lines\nof words".into(),
        credits: vec![origin("“Old box” by Ann", true), origin("“Bell” by Bob", false)],
        hue: 0.375,
        ..Default::default()
    };
    let device = |id, patch: &Arc<Patch>| {
        let mut d = Device::new(id, patch.clone());
        (d.name, d.preset) = (format!("Device {id}"), Some("loud".into()));
        d.params = BTreeMap::from([("knob 0".to_string(), 0.625)]);
        d
    };
    let organ = Organ { name: "Player".into(), words: "Play it\nlow".into(), chain: vec![device(4, &kept_player()), device(5, &kept_effect())] };
    let given = Pack { card: Card { donor: true, ..card.clone() }, organs: vec![organ.clone()], sounds: vec!["take".into()], samples: kept_sounds() };
    let alike = Card { alike: true, terms: "After “Old box” by Ann".into(), ..card };
    [("given.transplant", given), ("alike.organ", Pack { card: alike, organs: vec![organ], sounds: vec![], samples: kept_sounds() })]
}

/// Short ones, with everything that is written beside a sound.
fn kept_sounds() -> SamplePool {
    let mut all = SamplePool::default();
    for (i, name) in ["take", "zone"].into_iter().enumerate() {
        let wave = |k: usize| (0..64).map(|n| ((n * (k + 1) + i) % 16) as f32 / 16.0 - 0.5).collect();
        let s = Sample { channels: vec![wave(0), wave(1)], ..Sample::mono(name, 44_100.0, Vec::new()) };
        all.insert(name, Arc::new(Sample { root: 47.5, loop_points: Some((8, 56)), slices: vec![0, 16, 40], bpm: Some(93.5), ..s }));
    }
    all
}

/// Its parts: a sampler in a device of its own, with a map of sounds.
fn kept_player() -> Arc<Patch> {
    let mut zone = Zone { sample: "zone".into(), lo: 24, hi: 96, root: 50.0, vel_lo: 0.125, vel_hi: 0.875, gain_db: -3.0, pan: 0.25, ..Default::default() };
    (zone.tune, zone.start, zone.end) = (0.5, 0.125, 0.875);
    (zone.looped, zone.reverse, zone.choke, zone.round_robin, zone.one_shot) = (true, true, 2, 3, true);
    let mut sampler = Prim::kernel("sampler");
    if let Prim::Kernel(k) = &mut sampler {
        k.config = Config { zones: vec![zone], text: Some("a b".into()), points: vec![[0.25, 0.75]], mode: 1, ..Default::default() };
        k.config.sample = Some("take".into());
    }
    let from = vec![Origin { work: "“Old box” by Ann".into(), alike: true, words: "After a drawing by Eve".into() }];
    let mut inner = Patch { name: "Inside".into(), outputs: vec!["left".into()], ..Default::default() };
    inner.meta = Meta { from, ..Default::default() };
    let player = inner.add_node("player".into(), NodeKind::Prim(sampler), [10.0, 20.0]);
    let sum = inner.add_node("sum".into(), NodeKind::Prim(Prim::VoiceSum), [110.0, 20.0]);
    let out = inner.add_node("left".into(), NodeKind::Output(0), [210.0, 20.0]);
    wire(&mut inner, &[(player, sum), (sum, out)]);
    let mut p = Patch { name: "Player".into(), outputs: vec!["left".into()], ..Default::default() };
    p.meta = kept_meta(View::Pads, "inside/player");
    let inside = p.add_node("inside".into(), NodeKind::Sub(Arc::new(inner)), [10.0, 20.0]);
    let out = p.add_node("left".into(), NodeKind::Output(0), [210.0, 20.0]);
    wire(&mut p, &[(inside, out)]);
    for i in 0..5 {
        let mut knob = ParamSpec::new(&format!("knob {i}"), 0.5, 0.0, 1.0);
        (knob.curve, knob.unit, knob.choices) = (Curve::Steps, Unit::Percent, vec!["low".into(), "high".into()]);
        p.add_node(format!("knob {i}"), NodeKind::Prim(Prim::Param(knob)), [10.0, 100.0]);
    }
    Arc::new(p)
}

/// It lets everything pass, by way of a part that is switched off.
fn kept_effect() -> Arc<Patch> {
    let names = |n: &[&str]| n.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let mut p = Patch { name: "Softener".into(), inputs: names(&["left", "right", "side l"]), outputs: names(&["left"]), ..Default::default() };
    p.meta = kept_meta(View::Scope, "soft");
    let left = p.add_node("left".into(), NodeKind::Input(0), [0.0, 0.0]);
    let soft = p.add_node("soft".into(), NodeKind::Prim(Prim::Tanh), [100.0, 0.0]);
    let out = p.add_node("left out".into(), NodeKind::Output(0), [200.0, 0.0]);
    p.node_mut(soft).expect("a part").off = true;
    wire(&mut p, &[(left, soft), (soft, out)]);
    Arc::new(p)
}

fn kept_meta(view: View, source: &str) -> Meta {
    let sections = vec![Section { title: "Front".into(), view, params: vec!["knob 0".into()], source: Some(source.into()) }];
    let from = vec![Origin { work: "“Bell” by Bob".into(), alike: false, words: "Ask Bob first".into() }];
    let voice = Some(VoiceMode { voices: 4, unison: 2, detune: 5.0, glide: 0.25, legato: true });
    let mut m = Meta { category: "sampler".into(), blurb: "Good for tests".into(), sections, voice, from, ..Default::default() };
    m.hue = 0.625;
    m
}

fn wire(p: &mut Patch, cables: &[(NodeId, NodeId)]) {
    let port = |node| Port { node, port: 0 };
    p.edges.extend(cables.iter().map(|(a, b)| Edge { from: port(*a), to: port(*b) }));
}
