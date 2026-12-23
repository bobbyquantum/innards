use crate::library::{Library, Variant, demo_instrument};
use crate::*;
use crate::compile::compile_with_info;

const SR: f32 = 48_000.0;

fn opts(voices: usize) -> CompileOptions {
    CompileOptions {
        sample_rate: SR,
        voices,
    }
}

fn build(p: &Patch, voices: usize) -> Program {
    compile(p, &opts(voices), &mut ParamRegistry::default()).expect("compile")
}

#[test]
fn phasor_built_from_primitives_runs_at_the_right_frequency() {
    let lib = Library::new();
    let mut b = PatchBuilder::new("t");
    let hz = b.konst(1000.0);
    let ph = b.instance1("osc", &lib.phasor, &[hz]);
    b.output("out", ph);
    let mut p = build(&b.build(), 1);

    let mut wraps = 0;
    let mut last = 0.0;
    for _ in 0..SR as usize {
        p.tick();
        let x = p.output(0);
        assert!((0.0..1.0).contains(&x));
        if x < last {
            wraps += 1;
        }
        last = x;
    }
    assert!((999..=1000).contains(&wraps), "wraps = {wraps}");
}

#[test]
fn nested_passthrough_patches_flatten_to_wires() {
    // a patch whose output is just its input, nested three deep
    let mut inner = PatchBuilder::new("thru");
    let x = inner.input("x");
    inner.output("y", x);
    let mut thru = inner.build();
    for depth in 0..3 {
        let mut b = PatchBuilder::new(format!("wrap{depth}"));
        let x = b.input("x");
        let y = b.instance1("inner", &thru, &[x]);
        b.output("y", y);
        thru = b.build();
    }
    let mut b = PatchBuilder::new("top");
    let k = b.param("k", 0.25, 0.0, 1.0);
    let y = b.instance1("t", &thru, &[k]);
    let two = b.konst(2.0);
    let z = b.mul(y, two);
    b.output("out", z);
    let mut p = build(&b.build(), 1);
    assert_eq!(p.num_instructions(), 1, "only the mul should remain");
    p.tick();
    assert_eq!(p.output(0), 0.5);
}

#[test]
fn feedback_without_delay_is_rejected() {
    let mut b = PatchBuilder::new("bad");
    // a sub-patch that adds 1 to its input, with its output wired back in
    let mut inc = PatchBuilder::new("inc");
    let x = inc.input("x");
    let one = inc.konst(1.0);
    let y = inc.add(x, one);
    inc.output("y", y);
    let inc = inc.build();

    let k = b.konst(0.0);
    let outs = b.instance("a", &inc, &[k]);
    let outs2 = b.instance("b", &inc, &[outs[0]]);
    b.output("out", outs2[0]);
    let mut patch = (*b.build()).clone();
    // rewire: b's output into a's input (replace a's input edge)
    let a_id = patch.nodes.iter().find(|n| n.label == "a").unwrap().id;
    let b_id = patch.nodes.iter().find(|n| n.label == "b").unwrap().id;
    patch.edges.retain(|e| e.to.node != a_id);
    patch.edges.push(Edge {
        from: Port {
            node: b_id,
            port: 0,
        },
        to: Port {
            node: a_id,
            port: 0,
        },
    });
    let err = compile(&patch, &opts(1), &mut ParamRegistry::default()).unwrap_err();
    assert!(err.0.contains("without a z⁻¹"), "{err}");
}

#[test]
fn delay_breaks_feedback_loops() {
    // counter: y = z⁻¹(y) + 1
    let mut b = PatchBuilder::new("count");
    let (prev, fb) = b.feedback("acc");
    let one = b.konst(1.0);
    let y = b.add(prev, one);
    b.close(fb, y);
    b.output("out", y);
    let mut p = build(&b.build(), 1);
    for i in 1..=10 {
        p.tick();
        assert_eq!(p.output(0), i as f32);
    }
}

#[test]
fn poly_output_must_be_summed() {
    let mut b = PatchBuilder::new("t");
    let n = b.voice_note();
    b.output("out", n);
    let err = compile(&b.build(), &opts(4), &mut ParamRegistry::default()).unwrap_err();
    assert!(err.0.contains("polyphonic"), "{err}");
}

#[test]
fn mono_broadcasts_into_poly_and_voice_sum_collects() {
    // out = Σ_voices (note + offset)
    let mut b = PatchBuilder::new("t");
    let n = b.voice_note();
    let g = b.voice_gate();
    let off = b.param("offset", 100.0, 0.0, 200.0); // mono
    let x = b.add(n, off);
    let x = b.mul(x, g);
    let s = b.voice_sum(x);
    b.output("out", s);
    let (host, mut engine) = Host::new(&b.build(), opts(4)).unwrap();

    host.send(Event::NoteOn {
        note: 60,
        velocity: 1.0,
    });
    host.send(Event::NoteOn {
        note: 64,
        velocity: 1.0,
    });
    let mut buf = [0.0f32; 4];
    engine.process(&mut buf, 1);
    assert_eq!(buf[3], 60.0 + 100.0 + 64.0 + 100.0);

    assert!(host.set_param("offset", 0.0));
    host.send(Event::NoteOff { note: 60 });
    engine.process(&mut buf, 1);
    assert_eq!(buf[3], 64.0);
}

#[test]
fn voice_stealing_takes_the_oldest() {
    let mut b = PatchBuilder::new("t");
    let n = b.voice_note();
    let g = b.voice_gate();
    let x = b.mul(n, g);
    let s = b.voice_sum(x);
    b.output("out", s);
    let (host, mut engine) = Host::new(&b.build(), opts(2)).unwrap();
    for note in [10, 20, 30] {
        host.send(Event::NoteOn { note, velocity: 1.0 });
    }
    let mut buf = [0.0f32; 1];
    engine.process(&mut buf, 1);
    assert_eq!(buf[0], 50.0); // 10 was stolen
}

#[test]
fn dead_nodes_are_removed() {
    let mut b = PatchBuilder::new("t");
    let a = b.param("a", 1.0, 0.0, 1.0);
    let c = b.konst(2.0);
    let _unused = b.add(a, c);
    let used = b.mul(a, c);
    b.output("out", used);
    assert_eq!(build(&b.build(), 1).num_instructions(), 1);
}

#[test]
fn recompiling_keeps_state_of_surviving_nodes() {
    let lib = Library::new();
    let classic = demo_instrument(&lib, Variant::Classic);
    let rewired = demo_instrument(&lib, Variant::Feedback);
    let (mut host, mut engine) = Host::new(&classic, opts(8)).unwrap();

    host.send(Event::NoteOn {
        note: 57,
        velocity: 0.9,
    });
    let mut buf = vec![0.0f32; 2 * 1000];
    engine.process(&mut buf, 2);
    let before = engine.program().state().to_vec();
    let before_layout = engine.program().state_layout().to_vec();

    let carried = host.load(&rewired).unwrap();
    assert!(carried > 0);
    engine.process(&mut buf[..0], 2); // swap happens at the start of a block

    let after = engine.program().state();
    let after_layout = engine.program().state_layout();
    // every key present in both programs must hold the same value
    let mut checked = 0;
    for ne in after_layout {
        if let Some(oe) = before_layout.iter().find(|e| e.key == ne.key) {
            assert_eq!(oe.lanes, ne.lanes);
            for l in 0..ne.lanes {
                assert_eq!(
                    before[(oe.base + l) as usize],
                    after[(ne.base + l) as usize]
                );
            }
            checked += 1;
        }
    }
    // the new self-feedback delay is the only stateful node that's new
    assert_eq!(after_layout.len() - checked, 1);
    assert!(checked >= 8, "checked {checked}");
    assert_eq!(host.collect_garbage(), 1);
}

#[test]
fn demo_instrument_makes_sound() {
    let lib = Library::new();
    let (host, mut engine) = Host::new(&demo_instrument(&lib, Variant::Classic), opts(8)).unwrap();
    for note in [57, 60, 64] {
        host.send(Event::NoteOn { note, velocity: 0.8 });
    }
    let mut buf = vec![0.0f32; 2 * 24_000];
    engine.process(&mut buf, 2);
    let peak = buf.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let rms = (buf.iter().map(|x| x * x).sum::<f32>() / buf.len() as f32).sqrt();
    assert!(buf.iter().all(|x| x.is_finite()));
    assert!(peak <= 1.0);
    assert!(rms > 0.01, "rms {rms}");
    assert_eq!(engine.active_voices(), 3);
}

#[test]
fn constants_fold_away() {
    // time→coef on a constant is pure arithmetic: should leave no instructions
    let lib = Library::new();
    let mut b = PatchBuilder::new("t");
    let t = b.konst(0.01);
    let c = b.instance1("c", &lib.time_to_coef, &[t]);
    b.output("out", c);
    let mut p = build(&b.build(), 1);
    assert_eq!(p.num_instructions(), 0);
    p.tick();
    let expect = 1.0 - (-1.0f32 / (0.01 * SR)).exp();
    assert!((p.output(0) - expect).abs() < 1e-6);
}

#[test]
fn folding_shrinks_the_demo_and_keeps_its_sound() {
    let lib = Library::new();
    let patch = demo_instrument(&lib, Variant::Classic);
    let (p, info) = compile_with_info(&patch, &opts(8), &mut ParamRegistry::default()).unwrap();
    assert!(info.folded > 20, "folded {}", info.folded);
    assert_eq!(p.num_instructions(), info.instructions);
    assert_eq!(info.params.len(), 5);
}

#[test]
fn file_round_trip_preserves_sound_and_sharing() {
    let lib = Library::new();
    let patch = demo_instrument(&lib, Variant::Feedback);
    let text = file::save(&patch);
    let loaded = file::load(&text).unwrap();
    assert_eq!(file::save(&loaded), text);
    // `sine` is shared by the LFO, modulator and carrier: stored once
    assert_eq!(text.matches("name: \"sine\"").count(), 1);

    let render = |p: &Patch| {
        let (host, mut engine) = Host::new(p, opts(8)).unwrap();
        host.send(Event::NoteOn {
            note: 60,
            velocity: 1.0,
        });
        let mut buf = vec![0.0f32; 4096];
        engine.process(&mut buf, 1);
        buf
    };
    assert_eq!(render(&patch), render(&loaded));
}

#[test]
fn editing_one_instance_leaves_the_others_alone() {
    let lib = Library::new();
    let mut root = demo_instrument(&lib, Variant::Classic);
    let voice = root.nodes.iter().find(|n| n.label == "voice").unwrap().id;
    let NodeKind::Sub(vp) = &root.node(voice).unwrap().kind else {
        panic!()
    };
    let carrier = vp.nodes.iter().find(|n| n.label == "carrier").unwrap().id;
    let before = file::save(&root);

    // delete the sin2pi inside the carrier only
    let cp = patch_at_mut(&mut root, &[voice, carrier]).unwrap();
    let sin = cp
        .nodes
        .iter()
        .find(|n| matches!(n.kind, NodeKind::Prim(Prim::Sin2Pi)))
        .unwrap()
        .id;
    assert!(cp.remove_node(sin));

    let modulator = patch_at(&root, &[voice])
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.label == "modulator")
        .unwrap()
        .id;
    let mp = patch_at(&root, &[voice, modulator]).unwrap();
    assert!(mp.nodes.iter().any(|n| matches!(n.kind, NodeKind::Prim(Prim::Sin2Pi))));
    // the carrier's copy now has its own definition in the file
    let after = file::save(&root);
    assert_eq!(after.matches("name: \"sine\"").count(), 2);
    assert_ne!(before, after);
}

#[test]
fn signals_are_reported_per_port() {
    let lib = Library::new();
    let patch = demo_instrument(&lib, Variant::Classic);
    let (_, info) = compile_with_info(&patch, &opts(8), &mut ParamRegistry::default()).unwrap();
    let key_of = |label: &str| {
        let id = patch.nodes.iter().find(|n| n.label == label).unwrap().id;
        node_key(level_key(&[]), id)
    };
    assert_eq!(info.signals[&(key_of("voice"), 0)], Signal::Poly);
    assert_eq!(info.signals[&(key_of("tone"), 0)], Signal::Mono);
    assert_eq!(info.signals[&(key_of("vibrato_lfo"), 0)], Signal::Mono);
}
