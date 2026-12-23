//! Tests for parts that go into the voice and out of it again.

use std::sync::Arc;

use innards_devices::check::measure;
use innards_devices::Preset;
use innards_dsp::SamplePool;
use innards_engine::{Engine, Event, Host, NodeKind, Patch, Prim, Timed, VoiceMode};
use innards_song::{RenderOptions, Target, render};

use super::*;
use crate::fixture;

/// The fixture's first track with this synth and these effects.
fn desk_with(synth: &Arc<Patch>, effects: &[&str]) -> (Desk, u64, Vec<u64>) {
    let mut desk = Desk::offline();
    desk.open(fixture::song(), None);
    let t = desk.p.tracks[0].id;
    let ids = desk.edit("Set up", |p| {
        p.set_instrument(t, synth);
        p.track_mut(t).unwrap().inserts.clear();
        p.track_mut(t).unwrap().automation.clear();
        effects.iter().map(|e| p.add_insert(t, &innards_devices::patch(e).unwrap())).collect::<Vec<u64>>()
    });
    (desk, t, ids)
}

fn synth_of(desk: &Desk, t: u64) -> innards_song::Device {
    desk.p.track(t).unwrap().instrument.clone().unwrap()
}

/// Seconds until every voice has gone to sleep after a short chord.
fn ends_after(p: &Arc<Patch>, mode: VoiceMode) -> Option<f32> {
    let (h, mut e): (Host, Engine) = Host::new(p, innards_engine::CompileOptions::new(48_000.0, 1), mode).unwrap();
    let mut out = [vec![0.0; 4800], vec![0.0; 4800]];
    let clock = innards_engine::Clock { playing: true, bpm: 120.0, beat: 0.0 };
    let mut go = |e: &mut Engine, ev: &[Timed]| {
        let [l, r] = &mut out;
        e.process(&clock, &[], ev, &mut [l, r]);
    };
    let keys = [48, 55, 60];
    go(&mut e, &keys.map(|k| Timed { frame: 0, event: Event::on(k, 0.8) }));
    go(&mut e, &keys.map(|k| Timed { frame: 0, event: Event::off(k) }));
    (1..400).find(|_| {
        go(&mut e, &[]);
        h.sounding_voices() == 0
    }).map(|n| n as f32 * 0.1)
}

/// What happens to every stock effect: `cargo test -p innards crossing -- --ignored --nocapture`.
#[test]
#[ignore = "a table to look at"]
fn table_of_effects() {
    let preset = Preset::new("as it is", &[], &[]);
    let synth = fixture::synth();
    let plain = measure("synth", &synth, &preset, &SamplePool::default());
    println!("the synth alone: {:.1} dB, {:.2} %", plain.rms_db, plain.cpu);
    let only = std::env::var("ONLY").unwrap_or_default();
    for d in innards_devices::devices().filter(|d| d.is_effect() && (only.is_empty() || only.split(',').any(|o| o == d.id))) {
        let (mut desk, t, ids) = desk_with(&synth, &[d.id]);
        if let Some(why) = inside::obstacle(&desk.p, ids[0]) {
            println!("{:<18} {why}", d.id);
            continue;
        }
        let alone = measure(d.id, &innards_devices::patch(d.id).unwrap(), &preset, &SamplePool::default());
        let ok = inside::move_in(&mut desk, ids[0], None).is_some();
        let s = synth_of(&desk, t);
        let r = measure(d.id, &s.patch, &preset, &SamplePool::default());
        let end = ends_after(&s.patch, s.voice);
        println!("{:<18} {ok} alone {:.2} % four voices +{:.2} %  {:.1} dB peak {:.1}  ends {end:?}  {:?}", d.id, alone.cpu, r.cpu - plain.cpu, r.rms_db, r.peak_db, r.problems);
    }
}

/// Every instrument takes a wah, or says why not.
#[test]
#[ignore = "a table to look at"]
fn table_of_instruments() {
    for d in innards_devices::devices().filter(|d| !d.is_effect()) {
        let (mut desk, t, ids) = desk_with(&innards_devices::patch(d.id).unwrap(), &["wah"]);
        match inside::obstacle(&desk.p, ids[0]) {
            Some(why) => println!("{:<14} NO  {why}", d.id),
            None => {
                let ok = inside::move_in(&mut desk, ids[0], None).is_some();
                println!("{:<14} {ok} {:?} {:?}", d.id, desk.notices.last().map(|n| n.text.clone()), desk.studio.error(synth_of(&desk, t).id));
            }
        }
    }
}

/// A knob of the synth's instrument by name: its resting value.
fn rest(p: &Patch, name: &str) -> f32 {
    let d = innards_song::Device::new(0, Arc::new(p.clone()));
    d.param_specs().into_iter().find(|s| s.name == name).unwrap_or_else(|| panic!("no knob {name}")).default
}

fn part<'a>(p: &'a Patch, label: &str) -> &'a innards_engine::Node {
    p.nodes.iter().find(|n| n.label == label).unwrap_or_else(|| panic!("no {label}"))
}

/// Which label feeds this input?
fn feeds(p: &Patch, label: &str, input: &str) -> Option<String> {
    let id = part(p, label).id;
    let e = p.edges.iter().find(|e| e.to.node == id && p.input_name(e.to) == input)?;
    p.node(e.from.node).map(|n| n.label.clone())
}

fn told(desk: &Desk) -> String {
    desk.notices.last().map(|n| n.text.clone()).unwrap_or_default()
}

#[test]
fn an_effect_goes_in_with_its_cables_knobs_settings_and_automation() {
    let (mut desk, t, ids) = desk_with(&fixture::synth(), &["wah", "echo"]);
    let wah = ids[0];
    desk.edit("Set", |p| {
        p.device_mut(wah).unwrap().params.insert("pedal".into(), 0.12);
        p.device_mut(wah).unwrap().params.insert("level".into(), -3.0);
        let target = Target::Param { device: wah, name: "level".into() };
        p.track_mut(t).unwrap().automation.push(innards_song::Lane { points: vec![innards_song::Point { tick: 0, value: 0.5, bend: 0.0, hold: false }], ..innards_song::Lane::new(target) });
    });
    let was = desk.p.clone();
    let synth = synth_of(&desk, t).id;
    assert_eq!(inside::move_in(&mut desk, wah, None), Some(synth));
    assert!(told(&desk).starts_with("Every key has its own “Wah” now, opened by “filter envelope”."));
    let track = desk.p.track(t).unwrap().clone();
    assert_eq!(track.inserts.iter().map(|d| d.id).collect::<Vec<_>>(), [ids[1]]);
    let s = synth_of(&desk, t);
    let p = &s.patch;
    assert_eq!(desk.studio.error(synth), None);
    // Between the voice and its sum, on both of its sides.
    let voice = feeds(p, "Wah", "left").unwrap();
    assert_eq!(feeds(p, "Wah", "right"), Some(voice));
    assert_eq!(p.nodes.iter().filter(|n| matches!(n.kind, NodeKind::Prim(Prim::VoiceSum))).count(), 1);
    let sum = p.nodes.iter().find(|n| matches!(n.kind, NodeKind::Prim(Prim::VoiceSum))).unwrap().label.clone();
    assert_eq!(feeds(p, &sum, "in").as_deref(), Some("Wah"), "one circuit for both sides: nothing to mix");
    assert_eq!(feeds(p, "Wah", "opened by").as_deref(), Some("filter envelope"));
    // Settings are where the knobs rest now; “level” was taken.
    assert_eq!(rest(p, "pedal"), 0.12);
    assert_eq!(rest(p, "wah level"), -3.0);
    assert_eq!(rest(p, "level"), 0.5);
    assert!(rest(p, "by envelope") > 0.0);
    let front: Vec<&str> = p.meta.sections.iter().flat_map(|s| s.params.iter().map(String::as_str)).collect();
    assert!(["pedal", "by envelope", "wah level", "touch"].iter().all(|k| front.contains(k)), "{front:?}");
    assert_eq!(track.automation[0].target, Target::Param { device: synth, name: "wah level".into() });
    assert_eq!(track.automation[0].points.len(), 1);
    // A preset of the synth leaves the effect alone.
    desk.edit("Preset", |p| p.device_mut(synth).unwrap().params = [("cutoff".to_string(), 500.0)].into());
    assert_eq!(rest(&synth_of(&desk, t).patch, "pedal"), 0.12);
    desk.undo();
    // One step.
    desk.undo();
    assert!(desk.p.all_tracks().zip(was.all_tracks()).all(|(a, b)| Arc::ptr_eq(a, b)));
}

/// Two keys at different times: from the second on, only an effect of its
/// own can open again without the first key hearing it.
#[test]
fn every_key_opens_its_own() {
    let bright = |x: &[f32]| {
        let d: Vec<f32> = x.windows(2).map(|w| w[1] - w[0]).collect();
        innards_dsp::testkit::rms(&d) / innards_dsp::testkit::rms(x).max(1e-9)
    };
    // The synth's own filter stands wide open; what moves is the effect.
    let hear = |id: &str, by: f32| {
        let (mut desk, t, ids) = desk_with(&fixture::synth(), &[id]);
        inside::move_in(&mut desk, ids[0], None).unwrap();
        let mut d = synth_of(&desk, t);
        for (k, v) in [("cutoff", 16_000.0), ("env depth", 0.0), ("resonance", 0.0), ("amp sustain", 1.0), ("movement", 0.0), ("touch", 0.0), ("detune", 0.0), ("by envelope", by)] {
            d.params.insert(k.into(), v);
        }
        let (h, mut e) = Host::new(&d.patch, innards_engine::CompileOptions::new(48_000.0, 1), d.voice).unwrap();
        for (k, v) in &d.params {
            h.set_param(k, *v);
        }
        let (mut l, mut r) = (vec![0.0; 48_000], vec![0.0; 48_000]);
        e.process(&innards_engine::Clock::default(), &[], &[Timed { frame: 100, event: Event::on(40, 0.8) }], &mut [&mut l, &mut r]);
        l
    };
    for (id, by) in [("wah", 0.5), ("filter", 2.5)] {
        let change = |by: f32| {
            let x = hear(id, by);
            bright(&x[1500..6000]) / bright(&x[40_000..])
        };
        let (with, without) = (change(by), change(0.0));
        println!("{id}: {with:.2} times as bright at first, {without:.2} without its envelope");
        assert!(with > 1.15 && with > without * 1.1, "{id}: {with} {without}");
    }
}

#[test]
fn both_sides_stay_two() {
    // The fixture goes on in mono behind its voices: that way is doubled.
    let (mut desk, t, ids) = desk_with(&fixture::synth(), &["chorus"]);
    inside::move_in(&mut desk, ids[0], None).unwrap();
    let s = synth_of(&desk, t);
    assert_eq!(desk.studio.error(s.id), None);
    let sums = |p: &Patch| p.nodes.iter().filter(|n| matches!(n.kind, NodeKind::Prim(Prim::VoiceSum))).count();
    assert_eq!(sums(&s.patch), 2);
    let out = render(&desk.p, &RenderOptions { helpers: 0, ..Default::default() }, |_| true);
    let side: Vec<f32> = out.left.iter().zip(&out.right).map(|(a, b)| a - b).collect();
    assert!(innards_dsp::testkit::rms(&side) > 1e-3, "it is still wide");
    // Only one knob for the level of both.
    assert_eq!(s.param_specs().iter().filter(|k| k.name == "level").count(), 1);
    // A synth that was wide before: its two sums stay two.
    let (mut desk, t, ids) = desk_with(&innards_devices::patch("prism").unwrap(), &["phaser"]);
    let before = synth_of(&desk, t);
    inside::move_in(&mut desk, ids[0], None).unwrap();
    assert_eq!(sums(&synth_of(&desk, t).patch), sums(&before.patch));
}

#[test]
fn what_cannot_go_in_says_why() {
    let no = |effect: &str| {
        let (mut desk, _, ids) = desk_with(&fixture::synth(), &[effect]);
        let was = desk.p.clone();
        assert_eq!(inside::move_in(&mut desk, ids[0], None), None);
        assert!(Arc::ptr_eq(&desk.p.tracks[0], &was.tracks[0]));
        told(&desk)
    };
    assert_eq!(no("freeze"), "“Freeze” can't go into the voice. It holds sounds for ever, so no key would ever end.");
    assert!(no("vinyl").contains("It hisses by itself"));
    // Another track in its ear.
    let (mut desk, t, ids) = desk_with(&fixture::synth(), &["comp"]);
    let other = desk.p.tracks[1].id;
    desk.edit("Side chain", |p| {
        let d = p.device_mut(ids[0]).unwrap();
        d.sidechain = Some(other);
        d.params.insert("sidechain".into(), 1.0);
    });
    let name = desk.p.track(other).unwrap().name.clone();
    assert!(inside::obstacle(&desk.p, ids[0]).unwrap().contains(&format!("It listens to “{name}”")));
    // Without it, it can go, and has no switch for it any more.
    desk.edit("Side chain", |p| p.device_mut(ids[0]).unwrap().sidechain = None);
    inside::move_in(&mut desk, ids[0], None).unwrap();
    let s = synth_of(&desk, t);
    assert!(s.param_specs().iter().all(|k| k.name != "sidechain"));
    assert_eq!(desk.studio.error(s.id), None);
    // No voices at all.
    let (mut desk, t, ids) = desk_with(&fixture::synth(), &["wah"]);
    desk.edit("Remove", |p| p.track_mut(t).unwrap().instrument = None);
    assert_eq!(inside::obstacle(&desk.p, ids[0]).unwrap(), "There are no voices on this track: only an instrument has them.");
    // Many sounds: which one?
    let (desk, _, ids) = desk_with(&innards_devices::patch("thump").unwrap(), &["wah"]);
    assert!(inside::obstacle(&desk.p, ids[0]).unwrap().contains("insert the effect into the cable you mean"));
}

#[test]
fn one_that_is_switched_off_stays_off_and_two_can_go_in() {
    let (mut desk, t, ids) = desk_with(&fixture::synth(), &["wah", "wah"]);
    desk.edit("Off", |p| p.device_mut(ids[0]).unwrap().bypass = true);
    inside::move_in(&mut desk, ids[0], None).unwrap();
    assert!(part(&synth_of(&desk, t).patch, "Wah").off);
    inside::move_in(&mut desk, ids[1], None).unwrap();
    let s = synth_of(&desk, t);
    assert_eq!(desk.studio.error(s.id), None);
    let names: Vec<String> = s.param_specs().into_iter().map(|k| k.name).collect();
    let once: std::collections::HashSet<&String> = names.iter().collect();
    assert_eq!(once.len(), names.len(), "every knob has a name of its own: {names:?}");
    assert_eq!(names.iter().filter(|n| n.ends_with("pedal")).count(), 2);
    assert_eq!(names.iter().filter(|n| n.ends_with("by envelope")).count(), 2);
    assert!(s.patch.nodes.iter().any(|n| n.label == "Wah 2" && !n.off));
}

/// The fixture's synth, with this part shared by all keys.
fn shared(label: &str) -> (Arc<Patch>, Result<String, String>) {
    let mut p = fixture::synth();
    let id = part(&p, label).id;
    assert_eq!(inside::inside(&p, &[], id), Some(true), "{label}");
    let told = inside::leave(&mut p, id);
    (p, told)
}

#[test]
fn a_filter_is_shared_by_all_keys() {
    let (p, told) = shared("ladder");
    assert_eq!(told.unwrap(), "All keys share one “ladder” now. What opens it starts with every key.");
    let sum = p.nodes.iter().find(|n| matches!(n.kind, NodeKind::Prim(Prim::VoiceSum)) && n.label.starts_with("voice.sum")).unwrap().label.clone();
    assert_eq!(feeds(&p, "ladder", "in"), Some(sum));
    let mode = p.meta.voice.unwrap_or_default();
    let (h, mut e) = Host::new(&p, innards_engine::CompileOptions::new(48_000.0, 1), mode).unwrap();
    let (mut l, mut r) = (vec![0.0; 24_000], vec![0.0; 24_000]);
    e.process(&innards_engine::Clock::default(), &[], &[Timed { frame: 0, event: Event::on(48, 0.8) }], &mut [&mut l, &mut r]);
    assert!(innards_dsp::testkit::rms(&l) > 0.005);
    assert!(l.iter().all(|x| x.is_finite() && x.abs() < 2.0));
    drop((h, e));
    assert!(ends_after(&p, mode).is_some_and(|s| s < 3.0), "its voices still go to sleep");
    // The amplifier keeps its own envelope, which the filter no longer has.
    let gates = |p: &Patch| p.nodes.iter().filter(|n| matches!(n.kind, NodeKind::Prim(Prim::VoiceGate))).count();
    assert_eq!(gates(&p), gates(&fixture::synth()));
}

#[test]
fn what_cannot_be_shared_says_why() {
    let why = |label: &str| shared(label).1.unwrap_err();
    let amp = fixture::synth().nodes.iter().find(|n| n.label == "mul#17").map(|n| n.label.clone()).unwrap();
    assert!(why(&amp).ends_with("It ends the notes: without it in the voice, every key would sound for ever."), "{}", why(&amp));
    let p = fixture::synth();
    for (label, now) in [("oscillators", None), ("amp envelope", None), ("mul#19", Some(false))] {
        assert_eq!(inside::inside(&p, &[], part(&p, label).id), now, "{label}");
    }
}

/// In and out again leaves the voice as it was.
#[test]
fn a_round_trip_through_the_voice() {
    for (synth, effect) in [("prism", "phaser"), ("haze", "echo"), ("tines", "wah"), ("prism", "distortion")] {
        let (mut desk, t, ids) = desk_with(&innards_devices::patch(synth).unwrap(), &[effect]);
        inside::move_in(&mut desk, ids[0], None).unwrap_or_else(|| panic!("{synth} {effect}: {}", told(&desk)));
        let d = synth_of(&desk, t);
        assert_eq!(desk.studio.error(d.id), None, "{synth} {effect}");
        // Only parts on the top floor can be reached by this test.
        let label = innards_devices::patch(effect).unwrap().name.clone();
        let Some(n) = d.patch.nodes.iter().find(|n| n.label.eq_ignore_ascii_case(&label)).map(|n| n.id) else { continue };
        let mut p = d.patch.clone();
        println!("{synth} {effect}: {:?}", inside::leave(&mut p, n));
        assert_eq!(inside::inside(&p, &[], n), Some(false));
        println!("{synth} {effect}: {:?}", inside::enter(&mut p, n));
        assert_eq!(inside::inside(&p, &[], n), Some(true));
        // Nothing is left over from the time outside.
        let knobs = |p: &Arc<Patch>| innards_song::Device::new(0, p.clone()).param_specs().len();
        assert!(p.nodes.len() <= d.patch.nodes.len(), "{synth} {effect}");
        assert_eq!(knobs(&p), knobs(&d.patch), "{synth} {effect}");
        let mode = d.voice;
        Host::new(&p, innards_engine::CompileOptions::new(48_000.0, 1), mode).unwrap_or_else(|e| panic!("{synth} {effect}: {e:?}"));
    }
}
