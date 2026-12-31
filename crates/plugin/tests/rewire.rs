//! Another wiring while it plays, and what a song keeps of it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Arc;

use innards_dsp::Sample;
use innards_engine::{Clock, NodeKind, ParamSpec, Patch, Port, Prim};
use innards_plugin::player::{Desk, Hands, Inside, Kind};

thread_local!(static ASKED: Cell<usize> = const { Cell::new(0) });

/// Counts how often a thread asks for memory.
struct Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let _ = ASKED.try_with(|a| a.set(a.get() + 1));
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let _ = ASKED.try_with(|a| a.set(a.get() + 1));
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static MEMORY: Counting = Counting;

const RATE: f32 = 48_000.0;

fn open() -> (Arc<Kind>, Desk) {
    let kind = Arc::new(Kind::new("prism", RATE).unwrap());
    (kind.clone(), Desk::new(kind))
}

fn play(h: &mut Hands, buffers: usize) -> Vec<f32> {
    let mut all = Vec::with_capacity(buffers * 256);
    for _ in 0..buffers {
        let (mut l, mut r) = ([0.0; 256], [0.0; 256]);
        let before = ASKED.get();
        h.play(&Clock::default(), &mut l, &mut r);
        assert_eq!(ASKED.get(), before, "the thread with the sound asked for memory");
        all.extend(l);
    }
    all
}

fn loud(x: &[f32]) -> f32 {
    (x.iter().map(|x| x * x).sum::<f32>() / x.len() as f32).sqrt()
}

/// The largest step from one sample to the next.
fn step(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

fn node(p: &Patch, label: &str) -> innards_engine::NodeId {
    p.nodes.iter().find(|n| n.label == label).unwrap_or_else(|| panic!("no {label}")).id
}

/// A knob in front of both outputs, which starts wide open.
fn with_knob(p: &Arc<Patch>, name: &str) -> Arc<Patch> {
    let mut p = (**p).clone();
    let k = p.add_node(name.into(), NodeKind::Prim(Prim::Param(ParamSpec::new(name, 1.0, 0.0, 1.0))), [0.0; 2]);
    let outs: Vec<_> = p.nodes.iter().filter(|n| matches!(n.kind, NodeKind::Output(_))).map(|n| n.id).collect();
    assert_eq!(outs.len(), 2);
    for (i, out) in outs.into_iter().enumerate() {
        let to = Port { node: out, port: 0 };
        let from = p.disconnect(to).unwrap().from;
        let m = p.add_node(format!("{name} times {i}"), NodeKind::Prim(Prim::Mul), [0.0; 2]);
        p.connect(from, Port { node: m, port: 0 }).unwrap();
        p.connect(Port { node: k, port: 0 }, Port { node: m, port: 1 }).unwrap();
        p.connect(Port { node: m, port: 0 }, to).unwrap();
    }
    Arc::new(p)
}

fn without(p: &Arc<Patch>, label: &str) -> Arc<Patch> {
    let mut p = (**p).clone();
    let id = node(&p, label);
    p.remove_healing(&[id]);
    Arc::new(p)
}

fn change(d: &Desk, patch: Arc<Patch>) -> Inside {
    Inside { patch, ..(**d.inside()).clone() }
}

#[test]
fn it_plays_on_through_a_change() {
    let (kind, mut d) = open();
    let mut h = d.start(RATE).unwrap();
    // Held long enough to be steady, and too dark to hide a click.
    d.panel.midi(&[0x90, 45, 100], 0);
    for (knob, v) in [("cutoff", 250.0), ("env amount", 0.0), ("resonance", 0.0)] {
        d.panel.turn(d.knob(knob).unwrap(), v, 0);
    }
    play(&mut h, 200);
    let stock = kind.patch.clone();
    for (what, new) in [("chorus", without(&stock, "chorus")), ("chorus", stock.clone()), ("knob", with_knob(&stock, "wobble")), ("filter", without(&stock, "filter")), ("filter", stock.clone())] {
        let before = play(&mut h, 40);
        assert!(d.rewire(Arc::new(change(&d, new)), None));
        let first = play(&mut h, 1);
        play(&mut h, 8);
        let after = play(&mut h, 40);
        // Without a filter it is brighter, and that is right.
        let edge = if what == "filter" { 1.5 } else { 1.3 };
        assert!(loud(&before) > 0.005 && loud(&after) > 0.005, "{what}: {} then {}", loud(&before), loud(&after));
        // No louder edge than the sound has anyway.
        let usual = step(&before).max(step(&after));
        // With the last ones from before. What an empty delay does once it is
        // full comes later, and is its own.
        let seam = [&before[before.len() - 2..], &first].concat();
        assert!(step(&seam) < usual * edge, "{what}: a step of {} where {usual} is usual", step(&seam));
    }
}

#[test]
fn a_spare_knob_turns_what_was_added() {
    let (kind, mut d) = open();
    let mut h = d.start(RATE).unwrap();
    d.panel.midi(&[0x90, 45, 100], 0);
    play(&mut h, 800);
    let spare = kind.knobs.len() + 2;
    let mut new = change(&d, with_knob(&kind.patch, "wobble"));
    new.spares[2] = Some("wobble".into());
    new.knobs.insert("wobble".into(), 0.5);
    let full = loud(&play(&mut h, 300));
    assert!(d.rewire(Arc::new(new), None));
    // It begins where the knob is.
    assert_eq!(d.panel.value(spare), 0.5);
    play(&mut h, 20);
    let half = loud(&play(&mut h, 300));
    assert!((half / full - 0.5).abs() < 0.12, "{full} became {half}");
    d.panel.turn(spare, 0.0, 0);
    play(&mut h, 20);
    assert!(loud(&play(&mut h, 300)) < full * 0.01);
    // It has nothing to turn any more: the knob inside counts again.
    let mut new = (**d.inside()).clone();
    new.spares[2] = None;
    assert!(d.rewire(Arc::new(new), None));
    play(&mut h, 20);
    assert!((loud(&play(&mut h, 300)) / half - 1.0).abs() < 0.2);
}

/// The engine keeps room for so many names, and then begins again.
#[test]
fn knobs_stay_turned_after_very_many_changes() {
    let (kind, mut d) = open();
    let mut h = d.start(RATE).unwrap();
    let level = d.knob("level").unwrap();
    d.panel.midi(&[0x90, 45, 100], 0);
    play(&mut h, 100);
    d.panel.turn(level, 0.0, 0);
    play(&mut h, 40);
    let quiet = loud(&play(&mut h, 20));
    for i in 0..300 {
        assert!(d.rewire(Arc::new(change(&d, with_knob(&kind.patch, &format!("knob {i}")))), None));
        play(&mut h, 1);
    }
    play(&mut h, 20);
    let after = loud(&play(&mut h, 20));
    assert!(after <= quiet * 1.5 + 1e-5, "{quiet} became {after}");
}

#[test]
fn a_song_keeps_the_wiring_and_its_sounds() {
    let (kind, mut d) = open();
    let stock = d.save();
    assert!(!stock.contains(&0), "the stock wiring needs no words");
    let mut p = (*with_knob(&kind.patch, "wobble")).clone();
    let config = innards_dsp::Config { sample: Some("mine".into()), ..Default::default() };
    p.add_node("mine".into(), NodeKind::Prim(Prim::Kernel(innards_dsp::KernelSpec { kind: "sampler".into(), config })), [0.0; 2]);
    let mut new = change(&d, Arc::new(p));
    let sound = Sample { channels: vec![vec![0.25; 500]], sample_rate: 44_100.0, ..Default::default() };
    new.samples.insert("mine", Arc::new(sound));
    new.samples.insert("nobody plays it", Arc::new(Sample::default()));
    new.spares[0] = Some("wobble".into());
    new.knobs = BTreeMap::from([("wobble".into(), 0.25)]);
    assert!(d.rewire(Arc::new(new), None));
    d.panel.turn(kind.knobs.len(), 0.75, 0);
    let kept = d.save();
    assert_eq!(d.save(), kept);

    let mut e = Desk::new(kind.clone());
    e.restore(&kept).unwrap();
    assert!(e.trouble.is_none());
    assert_eq!(e.save(), kept);
    assert_eq!(e.inside().spares[0].as_deref(), Some("wobble"));
    assert_eq!(e.spare(0).unwrap().name, "wobble");
    assert!((e.panel.value(kind.knobs.len()) - 0.75).abs() < 1e-6);
    assert_eq!(e.inside().samples.names(), ["mine"]);
    assert_eq!(e.inside().samples.get("mine").unwrap().channels[0].len(), 500);
    // Only knobs: whoever looks at the wiring needn't look again.
    let before = e.inside().patch.clone();
    e.restore(&kept).unwrap();
    assert!(Arc::ptr_eq(&before, &e.inside().patch));
    // Songs from before there was any of this.
    e.restore(&stock).unwrap();
    assert!(Arc::ptr_eq(&kind.patch, &e.inside().patch));
    assert_eq!(e.save(), stock);
}

#[test]
fn a_wiring_that_cannot_be_read_is_not_lost() {
    let (kind, mut d) = open();
    assert!(d.rewire(Arc::new(change(&d, without(&kind.patch, "chorus"))), None));
    let mut kept = d.save();
    let n = kept.len();
    kept[n - 200..n - 100].fill(7);
    let mut e = Desk::new(kind.clone());
    e.restore(&kept).unwrap();
    assert!(e.trouble.is_some());
    assert!(Arc::ptr_eq(&kind.patch, &e.inside().patch));
    let again = e.save();
    assert!(again.ends_with(&kept[n - 1000..]), "it was written over");
}

#[test]
fn one_part_alone_is_not_what_is_kept() {
    let (kind, mut d) = open();
    let mut h = d.start(RATE).unwrap();
    d.panel.midi(&[0x90, 45, 100], 0);
    play(&mut h, 800);
    let stock = d.save();
    let full = loud(&play(&mut h, 300));
    let at = Port { node: node(&kind.patch, "amp envelope"), port: 0 };
    let alone = innards_engine::listen_at(&kind.patch, &[], at, true).unwrap();
    assert!(d.rewire(d.inside().clone(), Some(alone)));
    assert!(d.listens());
    play(&mut h, 40);
    let part = play(&mut h, 100);
    assert!(step(&part) < 0.001, "that is no envelope");
    assert_eq!(d.save(), stock);
    assert!(d.rewire(d.inside().clone(), None));
    play(&mut h, 40);
    assert!((loud(&play(&mut h, 300)) / full - 1.0).abs() < 0.2);
}

#[test]
fn what_cannot_be_heard_leaves_the_sound_alone() {
    let (kind, mut d) = open();
    let mut h = d.start(RATE).unwrap();
    d.panel.midi(&[0x90, 45, 100], 0);
    play(&mut h, 100);
    let mut p = (*kind.patch).clone();
    p.add_node("?".into(), NodeKind::Prim(Prim::Kernel(innards_dsp::KernelSpec { kind: "from the future".into(), config: Default::default() })), [0.0; 2]);
    assert!(d.rewire(Arc::new(change(&d, Arc::new(p))), None));
    play(&mut h, 20);
    assert!(loud(&play(&mut h, 40)) > 0.005);
    // Also when it is opened with it.
    let mut e = Desk::new(kind);
    e.restore(&d.save()).unwrap();
    e.start(RATE).unwrap();
}
