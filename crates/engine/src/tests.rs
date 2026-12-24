use std::collections::HashSet;
use std::sync::Arc;

use innards_dsp::Config;
use innards_dsp::testkit::{pitch, rms};

use crate::library::{Library, Variant, demo_instrument};
use crate::program::Step;
use crate::*;

const SR: f32 = 48_000.0;

fn host(p: &Patch, voices: u8) -> (Host, Engine) {
    Host::new(p, CompileOptions::new(SR, 1), VoiceMode::poly(voices)).expect("compile")
}

fn run(e: &mut Engine, frames: usize, events: &[Timed]) -> Vec<f32> {
    let mut out = vec![0.0; frames];
    e.process(&Clock::default(), &[], events, &mut [&mut out]);
    out
}

fn info(p: &Patch, voices: usize) -> CompileInfo {
    let mut r = ParamRegistry::default();
    compile_with(p, &CompileOptions::new(SR, voices), &mut r, &Default::default()).unwrap().info
}

fn compile_err(p: &Patch) -> String {
    compile(p, &CompileOptions::new(SR, 4), &mut ParamRegistry::default()).unwrap_err().0
}

#[test]
fn phasor_built_from_primitives_runs_at_the_right_frequency() {
    let lib = Library::new();
    let mut b = PatchBuilder::new("t");
    let hz = b.konst(1000.0);
    let ph = b.instance1("osc", &lib.phasor, &[hz]);
    b.output("out", ph);
    let (_h, mut e) = host(&b.build(), 1);
    let x = run(&mut e, SR as usize, &[]);
    assert!(x.iter().all(|x| (0.0..1.0).contains(x)));
    let wraps = x.windows(2).filter(|w| w[1] < w[0]).count();
    assert!((999..=1000).contains(&wraps), "wraps = {wraps}");
}

#[test]
fn nested_passthrough_patches_flatten_to_wires() {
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
    let z = b.scale(y, 2.0);
    b.output("out", z);
    let p = b.build();
    assert_eq!(info(&p, 1).instructions, 1, "only the mul should remain");
    assert_eq!(run(&mut host(&p, 1).1, 1, &[])[0], 0.5);
}

#[test]
fn feedback_without_delay_is_rejected() {
    let mut inc = PatchBuilder::new("inc");
    let x = inc.input("x");
    let y = inc.offset(x, 1.0);
    inc.output("y", y);
    let inc = inc.build();
    let mut b = PatchBuilder::new("bad");
    let k = b.konst(0.0);
    let a = b.instance1("a", &inc, &[k]);
    let c = b.instance1("b", &inc, &[a]);
    b.output("out", c);
    let mut patch = (*b.build()).clone();
    let id = |l: &str| patch.nodes.iter().find(|n| n.label == l).unwrap().id;
    let (a, c) = (id("a"), id("b"));
    patch.connect(Port { node: c, port: 0 }, Port { node: a, port: 0 }).unwrap();
    assert!(compile_err(&patch).contains("without a z⁻¹"));
}

#[test]
fn delay_breaks_feedback_loops() {
    let mut b = PatchBuilder::new("count");
    let (prev, fb) = b.feedback("acc");
    let y = b.offset(prev, 1.0);
    b.close(fb, y);
    b.output("out", y);
    let out = run(&mut host(&b.build(), 1).1, 200, &[]);
    assert!(out.iter().enumerate().all(|(i, x)| *x == (i + 1) as f32));
}

#[test]
fn chained_delays_in_a_loop_keep_their_order() {
    // Fibonacci: y = z⁻¹(y) + z⁻²(y) + impulse
    let mut b = PatchBuilder::new("fib");
    let (p1, f1) = b.feedback("one");
    let (p2, f2) = b.feedback("two");
    let (seen, f3) = b.feedback("seen");
    let one = b.konst(1.0);
    b.close(f3, one);
    let imp = b.sub(one, seen);
    let s = b.add(p1, p2);
    let y = b.add(s, imp);
    b.close(f1, y);
    b.close(f2, p1);
    b.output("out", y);
    let out = run(&mut host(&b.build(), 1).1, 10, &[]);
    assert_eq!(out, [1.0, 1.0, 2.0, 3.0, 5.0, 8.0, 13.0, 21.0, 34.0, 55.0]);
}

#[test]
fn poly_output_must_be_summed() {
    let mut b = PatchBuilder::new("t");
    let n = b.voice_note();
    b.output("out", n);
    assert!(compile_err(&b.build()).contains("polyphonic"));
}

fn note_times_gate() -> std::sync::Arc<Patch> {
    let mut b = PatchBuilder::new("t");
    let (n, g) = (b.voice_note(), b.voice_gate());
    let x = b.mul(n, g);
    let s = b.voice_sum(x);
    b.output("out", s);
    b.build()
}

#[test]
fn mono_broadcasts_into_poly_and_voice_sum_collects() {
    let mut b = PatchBuilder::new("t");
    let (n, g) = (b.voice_note(), b.voice_gate());
    let off = b.param("offset", 100.0, 0.0, 200.0);
    let x = b.add(n, off);
    let x = b.mul(x, g);
    let s = b.voice_sum(x);
    b.output("out", s);
    let (h, mut e) = host(&b.build(), 4);
    h.send(Event::on(60, 1.0));
    h.send(Event::on(64, 1.0));
    assert_eq!(run(&mut e, 4, &[])[3], 324.0);
    assert!(h.set_param("offset", 0.0));
    h.send(Event::off(60));
    let out = run(&mut e, 4800, &[]); // the knob glides
    assert!((out[4799] - 64.0).abs() < 0.05, "{}", out[4799]);
}

#[test]
fn events_are_sample_accurate() {
    let (_h, mut e) = host(&note_times_gate(), 4);
    let ev = [
        Timed { frame: 100, event: Event::on(50, 1.0) },
        Timed { frame: 101, event: Event::on(60, 1.0) },
        Timed { frame: 150, event: Event::off(50) },
        Timed { frame: 300, event: Event::off(60) },
    ];
    let out = run(&mut e, 400, &ev);
    for (range, want) in [(0..100, 0.0), (100..101, 50.0), (101..150, 110.0), (150..300, 60.0), (300..400, 0.0)] {
        for i in range {
            assert_eq!(out[i], want, "frame {i}");
        }
    }
}

#[test]
fn voice_stealing_takes_the_oldest() {
    let (h, mut e) = host(&note_times_gate(), 2);
    for note in [10, 20, 30] {
        h.send(Event::on(note, 1.0));
    }
    assert_eq!(run(&mut e, 1, &[])[0], 50.0);
}

#[test]
fn mono_mode_returns_to_the_held_key_and_glides() {
    let p = note_times_gate();
    let (h, mut e) = Host::new(&p, CompileOptions::new(SR, 1), VoiceMode::mono(0.1, true)).unwrap();
    h.send(Event::on(40, 1.0));
    assert_eq!(run(&mut e, 64, &[])[63], 40.0);
    h.send(Event::on(52, 1.0));
    let out = run(&mut e, 4800, &[]);
    assert!((out[2400] - 46.0).abs() < 0.1, "halfway: {}", out[2400]);
    assert!((out[4799] - 52.0).abs() < 0.02);
    h.send(Event::off(52));
    assert!((run(&mut e, 6000, &[])[5999] - 40.0).abs() < 1e-3);
    h.send(Event::off(40));
    assert_eq!(run(&mut e, 64, &[])[63], 0.0);
}

#[test]
fn unison_stacks_detuned_voices() {
    let p = note_times_gate();
    let mode = VoiceMode::poly(2).unison(3, 20.0);
    let (h, mut e) = Host::new(&p, CompileOptions::new(SR, 1), mode).unwrap();
    h.send(Event::on(60, 1.0));
    assert!((run(&mut e, 1, &[])[0] - 180.0).abs() < 1e-3);
    assert_eq!(e.active_voices(), 3);
}

#[test]
fn parts_of_a_chord_keep_their_voices() {
    let p = note_times_gate();
    let chord = |old: &[u8], new: &[u8], frame: u32| -> Vec<Timed> {
        let off = old.iter().map(|k| Timed { frame, event: Event::off(*k) });
        off.chain(new.iter().map(|k| Timed { frame, event: Event::on(*k, 1.0) })).collect()
    };
    for legato in [true, false] {
        let mode = VoiceMode { legato, ..VoiceMode::poly(8).unison(2, 0.0) };
        let (h, mut e) = Host::new(&p, CompileOptions::new(SR, 1), mode).unwrap();
        run(&mut e, 100, &chord(&[], &[40, 60], 0));
        let out = run(&mut e, 100, &chord(&[40, 60], &[62, 43], 50));
        assert_eq!((out[49], out[50], out[99]), (200.0, 210.0, 210.0));
        assert_eq!(h.sounding_voices(), if legato { 4 } else { 8 });
        // One part too many gets voices of its own; a later note is a new one.
        run(&mut e, 100, &chord(&[43, 62], &[45, 60, 64], 50));
        assert_eq!(h.sounding_voices(), if legato { 6 } else { 14 });
        run(&mut e, 100, &chord(&[45], &[], 50));
        assert_eq!(run(&mut e, 100, &chord(&[], &[45], 50))[99], 169.0 * 2.0);
        assert_eq!(h.sounding_voices(), if legato { 8 } else { 16 });
    }
}

/// What a voice will reach, and what it has reached.
fn goal_and_note() -> Arc<Patch> {
    let mut b = PatchBuilder::new("goal");
    let (note, slide) = (b.voice_note(), b.voice_slide());
    let goal = b.add(note, slide);
    let (goal, note) = (b.voice_sum(goal), b.voice_sum(note));
    b.output("left", goal);
    b.output("right", note);
    b.build()
}

#[test]
fn slides_follow_their_own_string() {
    let slide = |key| Event::NoteOn { key, velocity: 1.0, syllable: 0, slide: true };
    let at = |frame, event| Timed { frame, event };
    let mode = VoiceMode { legato: true, ..VoiceMode::poly(6) };
    let (_, mut e) = Host::new(&goal_and_note(), CompileOptions::new(SR, 2), mode).unwrap();
    let mut both = |n: usize, evs: &[Timed]| {
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        e.process(&Clock::default(), &[], evs, &mut [&mut l, &mut r]);
        (l, r)
    };
    // Bass and treble; then the bass slides although the treble came last.
    both(100, &[at(0, Event::on(40, 1.0)), at(10, Event::on(64, 1.0))]);
    let (goal, note) = both(2000, &[at(50, Event::off(40)), at(50, slide(45))]);
    assert_eq!((goal[49], note[49]), (104.0, 104.0));
    assert!((goal[50] - 109.0).abs() < 1e-3, "the goal is known at once: {}", goal[50]);
    let half = note[50 + (0.03 * SR) as usize];
    assert!((half - 106.5).abs() < 0.02, "{half}");
    assert!(goal[50..].iter().all(|x| (x - 109.0).abs() < 1e-2));
}

#[test]
fn released_voices_go_to_sleep_and_wake_up() {
    let lib = Library::new();
    let (h, mut e) = host(&demo_instrument(&lib, Variant::Classic), 8);
    h.send(Event::on(60, 1.0));
    run(&mut e, 4800, &[]);
    assert_eq!(h.sounding_voices(), 1);
    h.send(Event::off(60));
    run(&mut e, 9 * 48_000, &[]);
    assert_eq!(h.sounding_voices(), 0);
    run(&mut e, 6 * 48_000, &[]);
    assert!(e.asleep());
    h.send(Event::on(60, 1.0));
    assert!(rms(&run(&mut e, 4800, &[])) > 0.01);
}

#[test]
fn dead_nodes_are_removed() {
    let mut b = PatchBuilder::new("t");
    let a = b.param("a", 1.0, 0.0, 1.0);
    let c = b.konst(2.0);
    let _unused = b.add(a, c);
    let used = b.mul(a, c);
    b.output("out", used);
    assert_eq!(info(&b.build(), 1).instructions, 1);
}

#[test]
fn recompiling_keeps_state_and_running_chips() {
    let lib = Library::new();
    let classic = demo_instrument(&lib, Variant::Classic);
    let rewired = demo_instrument(&lib, Variant::Feedback);
    let (mut h, mut e) = host(&classic, 8);
    h.send(Event::on(57, 0.9));
    run(&mut e, 1000, &[]);
    let before = e.program().state().to_vec();
    let layout = e.program().state_layout().to_vec();
    assert!(h.load(&rewired).unwrap() > 0);
    run(&mut e, 0, &[]); // the swap happens at the start of a buffer
    let mut checked = 0;
    for ne in e.program().state_layout() {
        if let Some(oe) = layout.iter().find(|o| o.key == ne.key) {
            for l in 0..ne.lanes {
                assert_eq!(before[(oe.base + l) as usize], e.program().state()[(ne.base + l) as usize]);
            }
            checked += 1;
        }
    }
    assert_eq!(e.program().state_layout().len() - checked, 1);
    assert!(checked >= 8, "checked {checked}");
    assert_eq!(h.collect_garbage(), 1);
}

#[test]
fn a_delay_line_survives_an_edit() {
    let build = |gain: f32| {
        let mut b = PatchBuilder::new("fx");
        let x = b.input("left");
        let t = b.konst(0.05);
        let d = b.kernel("echo", "delay", Default::default(), &[("in", x), ("time", t)]);
        let y = b.scale(d.out("out"), gain);
        b.output("left", y);
        b.build()
    };
    let (mut h, mut e) = host(&build(1.0), 1);
    let mut imp = vec![0.0; 1000];
    imp[0] = 1.0;
    let mut out = vec![0.0; 1000];
    e.process(&Clock::default(), &[&imp], &[], &mut [&mut out]);
    h.load(&build(0.5)).unwrap();
    let zeros = vec![0.0; 2000];
    let mut out = vec![0.0; 2000];
    e.process(&Clock::default(), &[&zeros], &[], &mut [&mut out]);
    let at = out.iter().position(|x| *x > 0.4).unwrap();
    assert_eq!(at + 1000, 2400);
}

#[test]
fn demo_instrument_is_in_tune_with_sensible_level() {
    let lib = Library::new();
    let (h, mut e) = host(&demo_instrument(&lib, Variant::Classic), 8);
    h.send(Event::on(57, 0.8));
    let out = run(&mut e, 24_000, &[]);
    let f = pitch(&out[4000..], SR, 80.0, 1000.0);
    assert!((f - 220.0).abs() < 2.0, "{f}");
    assert!(rms(&out) > 0.01 && out.iter().all(|x| x.abs() <= 1.0));
}

#[test]
fn constants_fold_away() {
    let lib = Library::new();
    let mut b = PatchBuilder::new("t");
    let t = b.konst(0.01);
    let c = b.instance1("c", &lib.time_to_coef, &[t]);
    b.output("out", c);
    let p = b.build();
    assert_eq!(info(&p, 1).instructions, 0);
    let expect = 1.0 - (-1.0f32 / (0.01 * SR)).exp();
    assert!((run(&mut host(&p, 1).1, 1, &[])[0] - expect).abs() < 1e-6);
}

#[test]
fn file_round_trip_preserves_sound_and_sharing() {
    let lib = Library::new();
    let patch = demo_instrument(&lib, Variant::Feedback);
    let text = file::save(&patch);
    let loaded = file::load(&text).unwrap();
    assert_eq!(file::save(&loaded), text);
    assert_eq!(text.matches("name: \"sine\"").count(), 1);
    let render = |p: &Patch| run(&mut host(p, 8).1, 4096, &[Timed { frame: 0, event: Event::on(60, 1.0) }]);
    assert_eq!(render(&patch), render(&loaded));
}

#[test]
fn editing_one_instance_leaves_the_others_alone() {
    let lib = Library::new();
    let mut root = demo_instrument(&lib, Variant::Classic);
    let (path, carrier) = find_by_labels(&root, "voice/carrier").unwrap();
    let (_, modulator) = find_by_labels(&root, "voice/modulator").unwrap();
    let inside = |id| vec![path[0], id];
    let is_sin = |n: &Node| matches!(n.kind, NodeKind::Prim(Prim::Sin2Pi));
    let cp = patch_at_mut(&mut root, &inside(carrier)).unwrap();
    let sin = cp.nodes.iter().find(|n| is_sin(n)).unwrap().id;
    assert!(cp.remove_node(sin));
    assert!(patch_at(&root, &inside(modulator)).unwrap().nodes.iter().any(is_sin));
    assert_eq!(file::save(&root).matches("name: \"sine\"").count(), 2);
}

#[test]
fn signals_are_reported_and_probes_follow_them() {
    let lib = Library::new();
    let patch = demo_instrument(&lib, Variant::Classic);
    let key_of = |label: &str| {
        node_key(level_key(&[]), patch.nodes.iter().find(|n| n.label == label).unwrap().id)
    };
    let (mut h, mut e) = host(&patch, 8);
    assert_eq!(h.info().signals[&(key_of("voice"), 0)].signal, Signal::Poly);
    assert_eq!(h.info().signals[&(key_of("tone"), 0)].signal, Signal::Mono);
    h.probe(&[(key_of("voice"), 0), (key_of("tone"), 0)]);
    h.send(Event::on(69, 1.0));
    run(&mut e, 4096, &[]);
    let mut buf = vec![0.0; 2048];
    assert!(h.read_probe(0, &mut buf));
    assert!((pitch(&buf, SR, 200.0, 1000.0) - 440.0).abs() < 4.0);
    assert!(h.read_probe(1, &mut buf) && rms(&buf) > 0.01);
}

#[test]
fn block_size_does_not_change_the_sound() {
    let lib = Library::new();
    let patch = demo_instrument(&lib, Variant::Feedback);
    let on = [Timed { frame: 0, event: Event::on(60, 1.0) }];
    let whole = run(&mut host(&patch, 8).1, 6400, &on);
    let (_h, mut e) = host(&patch, 8);
    let mut parts = run(&mut e, 64, &on);
    while parts.len() < 6400 {
        parts.extend(run(&mut e, 64, &[]));
    }
    assert_eq!(whole, parts);
}

/// Kernels that can run side by side, knobs at rest and in motion, and a
/// voice that comes and goes.
fn busy_patch() -> Arc<Patch> {
    let mut b = PatchBuilder::new("busy");
    let (note, gate, trig) = (b.voice_note(), b.voice_gate(), b.voice_trigger());
    let octaves = b.scale(note, 1.0 / 12.0);
    let hz = b.exp2(octaves);
    let hz = b.scale(hz, 8.1758);
    let env = b.kernel("env", "adsr", Config::default(), &[("gate", gate), ("trig", trig)]);
    let level = env.first();
    let mut all = Vec::new();
    for k in 0..5 {
        let osc = b.kernel(&format!("osc {k}"), "osc", Config::default(), &[("hz", hz)]);
        let open = b.scale(level, 1500.0 * k as f32);
        let cutoff = b.offset(open, 500.0);
        let f = b.kernel(&format!("svf {k}"), "svf", Config::default(), &[("in", osc.out("saw")), ("cutoff", cutoff)]);
        all.push(f.out("low"));
    }
    let sum = b.sum(&all);
    let gain = b.param("gain", 0.2, 0.0, 1.0);
    let y = b.mul(sum, level);
    let y = b.mul(y, gain);
    let y = b.voice_sum(y);
    b.output("out", y);
    b.build()
}

#[test]
fn shortcuts_do_not_change_the_sound() {
    let lib = Library::new();
    let events = [Timed { frame: 0, event: Event::on(60, 1.0) }, Timed { frame: 1000, event: Event::on(67, 0.6) }, Timed { frame: 7000, event: Event::off(60) }];
    for patch in [busy_patch(), demo_instrument(&lib, Variant::Feedback)] {
        let long = |plain: bool| {
            let (h, mut e) = host(&patch, 4);
            if plain {
                e.take_no_shortcuts();
            }
            let grouped = e.program().steps.iter().any(|s| matches!(s, Step::Kernels(c) if c.len() > 1));
            let mut y = run(&mut e, 12_800, &events);
            h.set_param(&h.param_names()[0], 0.7);
            y.extend(run(&mut e, 6400, &[]));
            (y, grouped)
        };
        let ((plain, grouped), (quick, _)) = (long(true), long(false));
        assert!(grouped || patch.name != "busy", "nothing ran side by side");
        assert!(rms(&plain) > 1e-3);
        let worst = plain.iter().zip(&quick).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(worst < 1e-5, "{}: {worst}", patch.name);
    }
}

#[test]
fn feedback_around_the_whole_synth_runs() {
    // voices are modulated by last sample's mix: a mixed-domain loop
    let mut b = PatchBuilder::new("t");
    let (n, g) = (b.voice_note(), b.voice_gate());
    let (prev, fb) = b.feedback("mix_fb");
    let m = b.scale(prev, 0.5);
    let x = b.mul(n, g);
    let x = b.add(x, m);
    let s = b.voice_sum(x);
    b.close(fb, s);
    b.output("out", s);
    let (h, mut e) = host(&b.build(), 4);
    h.send(Event::on(10, 1.0));
    // y = 10 + y/2 → 20
    assert!((run(&mut e, 200, &[])[199] - 20.0).abs() < 1e-3);
}

#[test]
fn params_format_and_map() {
    let p = ParamSpec::new("cutoff", 1000.0, 20.0, 20_000.0).log().unit(Unit::Hz);
    assert_eq!(p.format(1234.0), "1.23 kHz");
    for v in [20.0, 440.0, 20_000.0] {
        assert!((p.from_unit(p.to_unit(v)) / v - 1.0).abs() < 1e-4);
    }
    let c = ParamSpec::choice("shape", 1, &["sine", "saw", "square"]);
    assert_eq!(c.format(1.0), "saw");
    assert_eq!(ParamSpec::new("t", 0.5, 0.0, 4.0).unit(Unit::Beats).format(0.75), "1/8 dotted");
    let ids: HashSet<_> = Prim::palette().iter().map(|p| p.name()).collect();
    assert_eq!(ids.len(), Prim::palette().len());
}

// ---- editing -----------------------------------------------------------

/// Render a patch with one held note, for comparing before and after.
fn sound(p: &Patch) -> Vec<f32> {
    let (_h, mut e) = host(p, 2);
    let mut l = vec![0.0; 4096];
    let mut r = vec![0.0; 4096];
    let ev = [Timed { frame: 0, event: Event::on(57, 0.9) }];
    e.process(&Clock::default(), &[], &ev, &mut [&mut l, &mut r]);
    l
}

#[test]
fn grouping_and_dissolving_do_not_change_the_sound() {
    let lib = Library::new();
    let p = demo_instrument(&lib, Variant::Feedback);
    let before = sound(&p);
    assert!(rms(&before) > 0.01);
    let ids: Vec<NodeId> = p.nodes.iter().map(|n| n.id).collect();
    for take in [1, 2, 3, ids.len()] {
        for start in 0..ids.len() {
            let some: Vec<NodeId> = ids.iter().cycle().skip(start).take(take).copied().collect();
            let mut q = (*p).clone();
            let Some(g) = q.group(&some, "bundle") else { continue };
            // Oscillator noise seeds and state are keyed by path, but this
            // patch has neither, so output must be identical.
            assert!(sound(&q) == before, "grouping {some:?}");
            q.dissolve(g);
            assert!(sound(&q) == before, "dissolving {some:?}");
            assert_eq!(q.edges.len(), p.edges.len());
        }
    }
}

#[test]
fn dissolving_keeps_the_names_of_those_whose_work_it_is() {
    use crate::graph::{Meta, Origin};
    let by = |who: &str| Origin { work: who.into(), alike: true, words: String::new() };
    let mut inner = PatchBuilder::new("inner");
    let x = inner.param("x", 0.5, 0.0, 1.0);
    inner.output("out", x);
    let mut inner = (*inner.build()).clone();
    inner.meta = Meta { from: vec![by("Ann"), by("Bob")], ..Default::default() };
    let mut p = Patch { meta: Meta { from: vec![by("Bob")], ..Default::default() }, ..Default::default() };
    let id = p.add_node("inner".into(), NodeKind::Sub(Arc::new(inner)), [0.0; 2]);
    assert_eq!(p.dissolve(id).len(), 1);
    assert_eq!(p.meta.from, [by("Bob"), by("Ann")]);
    // And what is folded up again can leave as a part with its names on.
    let all: Vec<_> = p.nodes.iter().map(|n| n.id).collect();
    let g = p.group(&all, "part").expect("grouped");
    let NodeKind::Sub(part) = &p.node(g).expect("there").kind else { panic!("not a part") };
    assert_eq!(part.meta.from, p.meta.from);
}

#[test]
fn removing_from_a_chain_heals_it_and_splicing_restores_it() {
    let mut b = PatchBuilder::new("t");
    let x = b.param("x", 0.5, 0.0, 1.0);
    let y = b.tanh(x);
    let z = b.abs(y);
    b.output("out", z);
    let mut p = (*b.build()).clone();
    p.remove_healing(&[y.node]);
    assert_eq!(sound(&p)[9], 0.5);
    let edge = p.edges[0];
    let t = p.add_node("t".into(), NodeKind::Prim(Prim::Tanh), [0.0; 2]);
    p.splice(t, edge).unwrap();
    assert!((sound(&p)[9] - 0.5f32.tanh()).abs() < 1e-3);
    let copy = p.copy(&[t, z.node]);
    assert_eq!((copy.nodes.len(), p.paste(&copy, [10.0, 0.0]).len()), (2, 2));
    assert_eq!(p.nodes.last().unwrap().label.split(' ').next_back(), Some("2"));
}

#[test]
fn layout_flows_left_to_right_without_overlaps() {
    let lib = Library::new();
    fn check(p: &Patch) {
        let size = |n: &Node| Some([120.0, 30.0 + 18.0 * n.kind.num_inputs().max(n.kind.num_outputs()) as f32]);
        let at = layout(p, &size, &|_, port, _| 30.0 + 18.0 * port as f32);
        assert_eq!(at.len(), p.nodes.len());
        for e in &p.edges {
            let back = matches!(p.node(e.to.node).unwrap().kind, NodeKind::Prim(Prim::Delay1));
            assert!(back || at[&e.from.node][0] < at[&e.to.node][0], "{} {e:?}", p.name);
        }
        for a in &p.nodes {
            for b in p.nodes.iter().filter(|b| b.id > a.id) {
                let (pa, pb) = (at[&a.id], at[&b.id]);
                let (sa, sb) = (size(a).unwrap(), size(b).unwrap());
                let apart = pa[0] + sa[0] <= pb[0] || pb[0] + sb[0] <= pa[0] || pa[1] + sa[1] <= pb[1] || pb[1] + sb[1] <= pa[1];
                assert!(apart, "{} and {} overlap in {}", a.label, b.label, p.name);
            }
            if let NodeKind::Sub(s) = &a.kind {
                check(s);
            }
        }
    }
    check(&demo_instrument(&lib, Variant::Feedback));
}

#[test]
fn circuits_run_as_nodes_and_survive_component_changes() {
    use innards_circuit::{PartKind, stock};
    // Find a passive stock circuit with one audio input and drive DC-free
    // audio through it, changing a resistor while it plays.
    let c = stock::all().into_iter().find(|c| c.category == "Passive").expect("a passive circuit").circuit;
    let build = |c: innards_circuit::Circuit| {
        let c = Arc::new(c);
        let mut b = PatchBuilder::new("t");
        let x = b.input("left");
        let first = c.inputs()[0].name.clone();
        let k = b.circuit("board", &c, 2, &[(&first, x)]);
        b.output("left", k.first());
        b.build()
    };
    let (mut h, mut e) = Host::new(&build(c.clone()), CompileOptions::new(SR, 1), VoiceMode::poly(1)).unwrap();
    assert!(h.latency() > 0);
    let input = innards_dsp::testkit::sine(110.0, 0.2, SR, 9600);
    let run = |e: &mut Engine| {
        let mut out = vec![0.0; 9600];
        e.process(&Clock::default(), &[&input], &[], &mut [&mut out]);
        out
    };
    let a = run(&mut e);
    assert!(rms(&a[4800..]) > 1e-3, "{}", rms(&a));
    let mut edited = c.clone();
    for p in &mut edited.parts {
        if let PartKind::Resistor(r) = &mut p.kind {
            *r *= 1.02;
        }
    }
    h.load(&build(edited)).unwrap();
    let b = run(&mut e);
    let step = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!((b[0] - a[9599]).abs() < step(&a[4800..]) * 3.0, "{} → {}", a[9599], b[0]);
    // The simulator's insides are visible.
    let key = node_key(0, find_by_labels(&build(c), "board").unwrap().1);
    h.watch(&[key]);
    run(&mut e);
    let mut v = [0.0; WATCH_LEN];
    assert!(h.read_watch(0, &mut v) > 4);
}

#[test]
fn switched_off_nodes_pass_their_signal_on_or_fall_silent() {
    let mut b = PatchBuilder::new("t");
    let x = b.konst(3.0);
    let k = b.konst(5.0);
    let y = b.mul(x, k);
    b.output("left", y);
    let p = b.build();
    assert_eq!(sound(&p)[0], 15.0);
    let mut off = (*p).clone();
    off.node_mut(y.node).unwrap().off = true;
    assert_eq!(sound(&off)[0], 3.0);
    // The switch is saved.
    let back = file::load(&file::save(&std::sync::Arc::new(off.clone()))).unwrap();
    assert!(back.node(y.node).unwrap().off);
    // A sound source has nothing to pass on.
    let mut b = PatchBuilder::new("t");
    let o = b.kernel("osc", "osc", innards_dsp::Config::default(), &[]);
    b.output("left", o.first());
    let mut p = (*b.build()).clone();
    p.node_mut(o.first().node).unwrap().off = true;
    assert!(sound(&p).iter().all(|x| *x == 0.0));
}

#[test]
fn listening_inside_a_sub_patch_brings_its_signal_out() {
    let mut inner = PatchBuilder::new("inner");
    let a = inner.konst(0.5);
    let n = inner.voice_gate();
    let y = inner.mul(a, n);
    inner.output("out", y);
    let inner = inner.build();
    let mut b = PatchBuilder::new("t");
    let s = b.instance1("inner", &inner, &[]);
    let s = b.voice_sum(s);
    b.output("left", s);
    let p = b.build();
    let sub = p.nodes.iter().find(|n| n.label == "inner").unwrap().id;
    let heard = listen_at(&p, &[sub], Port { node: a.node, port: 0 }, false).unwrap();
    assert_eq!(sound(&heard)[0], 0.25);
    let heard = listen_at(&p, &[sub], Port { node: n.node, port: 0 }, true).unwrap();
    compile(&heard, &CompileOptions::new(SR, 4), &mut ParamRegistry::default()).unwrap();
}

/// More notes than voices: the taken-over voice must not click, and every
/// new note must sound.
#[test]
fn stealing_a_voice_does_not_click() {
    let mut b = PatchBuilder::new("t");
    let n = b.voice_note();
    let hz = b.offset(n, -69.0);
    let hz = b.scale(hz, 1.0 / 12.0);
    let hz = b.exp2(hz);
    let hz = b.scale(hz, 440.0);
    let s = b.kernel("osc", "osc", Default::default(), &[("hz", hz)]).out("sine");
    let sum = b.voice_sum(s);
    b.output("out", sum);
    let (_h, mut e) = Host::new(&b.build(), CompileOptions::new(SR, 2), VoiceMode::poly(2)).unwrap();
    let on = |frame, key| Timed { frame, event: Event::on(key, 1.0) };
    let mut play = |ev: &[Timed]| {
        let mut out = vec![0.0; 4800];
        e.process(&Clock::default(), &[], ev, &mut [&mut out]);
        out
    };
    play(&[on(0, 57), on(0, 45)]);
    let x = play(&[on(1000, 52), on(2003, 50), on(3001, 62)]);
    // Steepest a pair of sines at these pitches gets, fades included.
    let steep = x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(steep < 0.14, "{steep}");
    assert!(rms(&x[4000..]) > 0.5);
}

/// Hiss that is there without any input, as loud as its knob says, and only
/// while the song plays if `run` is up.
fn hiss() -> Arc<Patch> {
    let mut b = PatchBuilder::new("hiss");
    let (level, run) = (b.param("level", 0.0, 0.0, 1.0), b.param("run", 0.0, 0.0, 1.0));
    let playing = b.prim(Prim::Playing, &[]);
    let one = b.konst(1.0);
    let open = b.mix(one, playing, run);
    let noise = b.kernel("noise", "noise", Config::default(), &[]);
    let y = b.mul(noise.first(), level);
    let y = b.mul(y, open);
    b.output("out", y);
    b.build()
}

#[test]
fn a_sleeping_device_wakes_up_for_its_knobs_and_for_the_song() {
    let (h, mut e) = host(&hiss(), 1);
    let doze = |e: &mut Engine| {
        run(e, SR as usize, &[]);
        run(e, SR as usize * 6, &[]);
        assert!(e.asleep());
    };
    doze(&mut e);
    h.set_param("level", 0.5);
    assert!(rms(&run(&mut e, 4800, &[])) > 0.01, "slept through its knob");
    h.set_param("level", 0.0);
    doze(&mut e);
    // The same by automation.
    let slot = h.slot("level").unwrap();
    e.automate(slot, 0.5);
    assert!(rms(&run(&mut e, 4800, &[])) > 0.01, "slept through automation");
    h.set_param("run", 1.0);
    doze(&mut e);
    let mut out = vec![0.0; 4800];
    e.process(&Clock { playing: true, ..Clock::default() }, &[], &[], &mut [&mut out]);
    assert!(rms(&out) > 0.01, "slept through the start of the song");
}

#[test]
fn a_sleeping_device_shows_no_old_pictures() {
    let mut b = PatchBuilder::new("t");
    let (beat, playing) = (b.prim(Prim::Beat, &[]), b.prim(Prim::Playing, &[]));
    let zero = b.param("zero", 0.0, 0.0, 1.0);
    let y = b.mul(beat, playing);
    let y = b.mul(y, zero);
    b.output("out", y);
    let (mut h, mut e) = host(&b.build(), 1);
    let key = |s: Sig| (node_key(level_key(&[]), s.node), 0);
    // First something that moves is shown, then something that doesn't.
    h.probe(&[key(beat)]);
    run(&mut e, SR as usize * 6, &[]);
    assert!(e.asleep());
    h.probe(&[key(playing)]);
    run(&mut e, 4096, &[]);
    let mut seen = [9.0; 512];
    assert!(h.read_probe(0, &mut seen));
    assert!(seen.iter().all(|x| *x == 0.0), "still {}", seen[0]);
}

#[test]
fn a_knob_turned_to_zero_comes_to_rest() {
    let mut b = PatchBuilder::new("t");
    let k = b.param("k", 1.0, 0.0, 1.0);
    let y = b.scale(k, 1.0);
    b.output("out", y);
    let (h, mut e) = host(&b.build(), 1);
    run(&mut e, 640, &[]);
    h.set_param("k", 0.0);
    let x = run(&mut e, SR as usize, &[]);
    assert_eq!(x[x.len() - 1], 0.0);
    let p = e.program();
    assert!(p.params.iter().all(|k| p.flat[k.reg as usize]), "still moving");
}

/// A sine through a gain, all by hand.
fn tone(gain: f32, plugged: bool) -> Arc<Patch> {
    let mut b = PatchBuilder::new("tone");
    let hz = b.konst(220.0);
    let s = b.kernel("osc", "osc", Default::default(), &[("hz", hz)]).out("sine");
    let none = b.konst(0.0);
    let k = b.konst(gain);
    let out = b.mul(if plugged { s } else { none }, k);
    b.output("out", out);
    b.build()
}

/// The sharpest corner in a wave: a click is one.
fn corner(x: &[f32]) -> f32 {
    x.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f32::max)
}

#[test]
fn edits_while_it_sounds_leave_no_corner_in_the_wave() {
    let (mut h, mut e) = host(&tone(0.8, true), 1);
    let mut last = run(&mut e, 9651, &[]).split_off(4800);
    let plain = corner(&last);
    let edits = [("cut", tone(0.8, false)), ("plug", tone(0.8, true)), ("quieter", tone(0.2, true)), ("louder", tone(0.8, true))];
    for (what, p) in edits {
        h.load(&p).unwrap();
        // From the last moments before the edit to well after it.
        let new = run(&mut e, 4831, &[]);
        h.collect_garbage();
        let c = corner(&[last, new.clone()].concat());
        last = new[4000..].to_vec();
        println!("{what}: {c:.5}, at rest {plain:.5}");
        // A sine that sets in from nothing starts with its own slope.
        let most = if what == "plug" { 0.024 } else { plain * 1.5 + 0.0005 };
        assert!(c < most, "{what}: {c} against {plain}");
    }
}

#[test]
fn an_edit_that_changes_nothing_changes_nothing() {
    let p = tone(0.8, true);
    let (_h, mut still) = host(&p, 1);
    let (mut h, mut e) = host(&p, 1);
    for _ in 0..20 {
        h.load(&p).unwrap();
        assert!(run(&mut e, 700, &[]) == run(&mut still, 700, &[]));
        h.collect_garbage();
    }
}

#[test]
fn what_gets_far_too_loud_is_held_down_and_comes_back() {
    // Doubles every sample, from a tiny start.
    let runaway = |k: f32| {
        let mut b = PatchBuilder::new("t");
        let (back, fb) = b.feedback("loop");
        let push = b.konst(0.001);
        let more = b.scale(back, k);
        let sum = b.add(more, push);
        b.close(fb, sum);
        b.output("out", sum);
        b.build()
    };
    let (mut h, mut e) = host(&runaway(1.001), 1);
    e.protect();
    let x = run(&mut e, 48_000, &[]);
    assert!(x.iter().all(|x| x.abs() <= TOO_LOUD_BUT_SAFE), "{:?}", x.iter().copied().fold(0.0, f32::max));
    assert!(h.trouble().hot > 8.0);
    let (hard, mut e2) = host(&runaway(2.0), 1);
    e2.protect();
    let x = run(&mut e2, 48_000, &[]);
    assert!(x.iter().all(|x| x.is_finite() && x.abs() <= TOO_LOUD_BUT_SAFE));
    assert!(hard.trouble().hot > 8.0);
    // What isn't a number at all is silent, and said.
    let mut b = PatchBuilder::new("t");
    let big = b.param("big", 1e30, 0.0, 1e30);
    let huge = b.mul(big, big);
    let nothing = b.sub(huge, huge);
    b.output("out", nothing);
    let (none, mut e3) = host(&b.build(), 1);
    e3.protect();
    assert!(run(&mut e3, 4800, &[]).iter().all(|x| *x == 0.0));
    assert!(none.trouble().lost);
    // Mended: full level again within two seconds, and no more complaints.
    h.load(&tone(0.8, true)).unwrap();
    run(&mut e, 96_000, &[]);
    assert_eq!(h.trouble(), Trouble::default());
    assert!((rms(&run(&mut e, 4800, &[])) - 0.8 / 2f32.sqrt()).abs() < 0.01);
}

const TOO_LOUD_BUT_SAFE: f32 = 8.0;

#[test]
fn edits_while_switched_off_are_not_joined_to_what_was_heard_before() {
    let (mut h, mut e) = host(&tone(0.8, true), 1);
    // Up to a moment when the sine is far from zero.
    let mut frames = 4800;
    let x = run(&mut e, frames, &[]);
    while x[frames - 1].abs() < 0.7 {
        frames -= 1;
    }
    let (mut h2, mut e2) = host(&tone(0.8, true), 1);
    run(&mut e2, frames, &[]);
    for (h, e) in [(&mut h, &mut e), (&mut h2, &mut e2)] {
        h.load(&tone(0.8, false)).unwrap();
        assert!(e.idle());
        h.collect_garbage();
        assert!(run(e, 960, &[]).iter().all(|x| *x == 0.0), "an echo of what was heard before");
    }
}

#[test]
fn an_open_input_of_a_sub_patch_is_silent() {
    let mut inner = PatchBuilder::new("inner");
    let (x, y) = (inner.input("x"), inner.input("y"));
    let z = inner.mul(x, y);
    let two = inner.konst(2.0);
    let z = inner.add(z, two);
    inner.output("out", z);
    let inner = inner.build();
    let mut b = PatchBuilder::new("t");
    let five = b.konst(5.0);
    let s = b.instance1("inner", &inner, &[five]);
    b.output("left", s);
    assert_eq!(sound(&b.build())[0], 2.0, "not 5 × the 1 of an open multiplier");
    // A sound that is switched off doesn't open the amplifier behind it.
    let mut b = PatchBuilder::new("t");
    let o = b.kernel("osc", "osc", innards_dsp::Config::default(), &[]).first();
    let half = b.konst(0.5);
    let y = b.mul(o, half);
    b.output("left", y);
    let mut p = (*b.build()).clone();
    p.node_mut(o.node).unwrap().off = true;
    assert!(sound(&p).iter().all(|x| *x == 0.0));
}

/// A voice with an echo inside waits for the repeats before it goes to sleep.
#[test]
fn a_voice_waits_for_its_echo() {
    let mut b = PatchBuilder::new("t");
    let trig = b.voice_trigger();
    let late = b.konst(0.9);
    let echo = b.kernel("echo", "delay", innards_dsp::Config::default(), &[("in", trig), ("time", late)]).first();
    let y = b.add(trig, echo);
    let y = b.voice_sum(y);
    b.output("left", y);
    let (h, mut e) = host(&b.build(), 4);
    h.send(Event::on(60, 1.0));
    run(&mut e, 480, &[]);
    h.send(Event::off(60));
    let x = run(&mut e, 48_000, &[]);
    assert!(x.iter().any(|x| x.abs() > 0.1), "the echo was cut off");
    run(&mut e, 72_000, &[]);
    assert_eq!(h.sounding_voices(), 0);
}

#[test]
fn a_loop_comes_round_again_after_a_long_rest() {
    let mut b = PatchBuilder::new("t");
    let (l, r) = (b.input("left"), b.input("right"));
    let record = b.param("record", 0.0, 0.0, 1.0);
    let k = b.kernel("loop", "looper", Config::default(), &[("left", l), ("right", r), ("record", record)]);
    b.output("left", k.out("left"));
    let (h, mut e) = host(&b.build(), 1);
    let mut play = |seconds: f32, hit: f32| {
        let n = (seconds * SR) as usize;
        let mut x = vec![0.0; n];
        x[..480].fill(hit);
        let mut out = vec![0.0; n];
        e.process(&Clock::default(), &[&x, &x], &[], &mut [&mut out]);
        out
    };
    play(0.1, 0.0);
    h.set_param("record", 1.0);
    play(8.0, 0.5);
    h.set_param("record", 0.0);
    // The first time round, then the rest, and then the hit again.
    play(7.9, 0.0);
    assert!(rms(&play(0.2, 0.0)) > 0.01);
}

#[test]
fn late_taps_are_waited_for() {
    let mut b = PatchBuilder::new("t");
    let l = b.input("left");
    let k = b.kernel("taps", "multitap", Config::default(), &[("left", l)]);
    b.output("left", k.out("left"));
    let (_h, mut e) = host(&b.build(), 1);
    run(&mut e, 8 * 48_000, &[]);
    assert!(!e.asleep());
    run(&mut e, 2 * 48_000, &[]);
    assert!(e.asleep());
}

/// A sine per voice, summed inside a loop if `around`, where a cable leads
/// back into the voices without adding anything.
fn sines(around: bool) -> Arc<Patch> {
    let mut b = PatchBuilder::new("t");
    let n = b.voice_note();
    let hz = b.offset(n, -69.0);
    let hz = b.scale(hz, 1.0 / 12.0);
    let hz = b.exp2(hz);
    let hz = b.scale(hz, 440.0);
    let s = b.kernel("osc", "osc", Default::default(), &[("hz", hz)]).out("sine");
    let (back, close) = b.feedback("back");
    let none = b.param("none", 0.0, 0.0, 1.0);
    let back = b.mul(back, none);
    let s = if around { b.add(s, back) } else { s };
    let sum = b.voice_sum(s);
    b.close(close, sum);
    b.output("out", sum);
    b.build()
}

#[test]
fn voices_fade_out_of_a_sum_in_a_loop_as_out_of_any_other() {
    let on = |frame, key| Timed { frame, event: Event::on(key, 1.0) };
    let [plain, around] = [false, true].map(|around| {
        let (_h, mut e) = Host::new(&sines(around), CompileOptions::new(SR, 2), VoiceMode::poly(2)).unwrap();
        run(&mut e, 4800, &[on(0, 57), on(0, 45)]);
        run(&mut e, 4800, &[on(1000, 52), on(2003, 50), on(3001, 62)])
    });
    let far = plain.iter().zip(&around).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(far < 1e-5, "{far}");
}

#[test]
fn summing_the_sum_again_in_a_loop_adds_nothing() {
    let mut b = PatchBuilder::new("t");
    let (n, g) = (b.voice_note(), b.voice_gate());
    let (prev, fb) = b.feedback("fb");
    let back = b.scale(prev, 0.5);
    let x = b.mul(n, g);
    let x = b.add(x, back);
    let s = b.voice_sum(x);
    // Half of the mix goes back into every voice, once.
    let once = b.scale(s, 0.5);
    let again = b.voice_sum(once);
    b.close(fb, again);
    b.output("out", s);
    let (_h, mut e) = host(&b.build(), 4);
    // y = 30 + 2 · y/4
    let out = run(&mut e, 400, &[Timed { frame: 0, event: Event::on(10, 1.0) }, Timed { frame: 0, event: Event::on(20, 1.0) }]);
    assert!((out[399] - 60.0).abs() < 1e-3, "{}", out[399]);
}

#[test]
fn fewer_voices_come_with_their_program_and_without_a_click() {
    let p = sines(false);
    let (mut h, mut e) = Host::new(&p, CompileOptions::new(SR, 8), VoiceMode::poly(8)).unwrap();
    let on = |key| Timed { frame: 0, event: Event::on(key, 1.0) };
    let mut all = run(&mut e, 4800, &[on(45), on(49), on(52), on(57)]);
    h.set_voice_mode(&p, VoiceMode::mono(0.0, false)).unwrap();
    all.extend(run(&mut e, 4800, &[]));
    let steep = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(steep(&all[4700..5200]) < 1.5 * steep(&all[..4700]), "{} {}", steep(&all[4700..5200]), steep(&all[..4700]));
    assert_eq!(e.active_voices(), 1);
    // A change of the glide needs no program, but not before this one is in.
    h.set_voice_mode(&p, VoiceMode::poly(4)).unwrap();
    h.set_voice_mode(&p, VoiceMode { glide: 0.5, ..VoiceMode::poly(4) }).unwrap();
    run(&mut e, 64, &[on(60)]);
    assert_eq!((h.voice_mode().glide, e.active_voices()), (0.5, 2));
}

#[test]
fn voices_stay_as_they_are_when_their_program_cannot_be_made() {
    let p = sines(false);
    let (mut h, mut e) = Host::new(&p, CompileOptions::new(SR, 2), VoiceMode::poly(2)).unwrap();
    let broken = PatchBuilder::new("no outputs").build();
    assert!(h.set_voice_mode(&broken, VoiceMode::poly(6)).is_err());
    assert_eq!(h.voice_mode(), VoiceMode::poly(2));
    let on = |key| Timed { frame: 0, event: Event::on(key, 1.0) };
    run(&mut e, 4800, &[on(45), on(49), on(52), on(57)]);
    assert_eq!(e.active_voices(), 2);
}

/// Something with sockets that take 1 and ½ for granted, in a sub-patch.
fn amplifier(wired: usize) -> (Patch, NodeId) {
    let mut b = PatchBuilder::new("amp");
    let (x, gain, t, through) = (b.input("in"), b.input("gain"), b.input("t"), b.input("through"));
    let one = b.konst(1.0);
    let y = b.mul(x, gain);
    let z = b.mix(x, one, t);
    let y = b.add(y, z);
    b.output("out", y);
    b.output("through", through);
    let inner = b.build();
    let mut b = PatchBuilder::new("t");
    let x = b.konst(0.25);
    let sub = b.instance("amp", &inner, &[x; 4][..wired]);
    let (y, z) = (sub[0], sub[1]);
    let z = b.mul(x, z);
    let y = b.add(y, z);
    b.output("out", y);
    let p = (*b.build()).clone();
    let id = p.nodes.iter().find(|n| matches!(n.kind, NodeKind::Sub(_))).unwrap().id;
    (p, id)
}

#[test]
fn open_inputs_stay_silent_when_a_sub_patch_is_dissolved() {
    for wired in 1..=4 {
        let (mut p, id) = amplifier(wired);
        let before = sound(&p);
        assert!(!p.dissolve(id).is_empty());
        assert!(sound(&p) == before, "{wired} wired: {} {}", before[9], sound(&p)[9]);
        let zeros = p.nodes.iter().filter(|n| matches!(n.kind, NodeKind::Prim(Prim::Const(x)) if x == 0.0)).count();
        assert_eq!(zeros, (wired < 4) as usize);
    }
}

#[test]
fn a_switched_off_sub_patch_is_not_dissolved() {
    let (mut p, id) = amplifier(4);
    p.node_mut(id).unwrap().off = true;
    let before = (p.nodes.len(), sound(&p));
    assert!(p.dissolve(id).is_empty());
    assert!((p.nodes.len(), sound(&p)) == before);
}

#[test]
fn only_a_signal_takes_the_place_of_a_part_that_is_removed() {
    // What listens to outputs 0 and 1 after `kind` was removed, that had
    // cables in its first two inputs.
    let left = |kind: &str| {
        let mut p = Patch::default();
        let from: Vec<NodeId> = (0..2).map(|i| p.add_input(&format!("i{i}"), [0.0; 2])).collect();
        let part = p.add_node(kind.into(), NodeKind::Prim(Prim::kernel(kind)), [0.0; 2]);
        let to: Vec<NodeId> = (0..2).map(|i| p.add_output(&format!("o{i}"), [0.0; 2])).collect();
        for i in 0..2 {
            p.connect(Port { node: from[i], port: 0 }, Port { node: part, port: i }).unwrap();
            let _ = p.connect(Port { node: part, port: i }, Port { node: to[i], port: 0 });
        }
        p.remove_healing(&[part]);
        [0, 1].map(|i| p.edge_into(Port { node: to[i], port: 0 }).map(|e| from.iter().position(|n| *n == e.from.node).unwrap()))
    };
    for kind in ["osc", "lfo", "adsr", "string", "piano", "sampler", "follow", "singer"] {
        assert_eq!(left(kind), [None, None], "{kind}");
    }
    assert_eq!(left("comp"), [Some(0), Some(1)]);
    for kind in ["svf", "slew", "s&h", "quantize"] {
        assert_eq!(left(kind), [Some(0), None], "{kind}");
    }
}

#[test]
fn a_circuit_that_cannot_be_simulated_says_nothing_about_the_others() {
    use innards_circuit::{PartKind, stock};
    let good = stock::all().into_iter().find(|c| c.category == "Passive").unwrap().circuit;
    let mut bad = good.clone();
    let resistor = bad.parts.iter().find(|p| matches!(p.kind, PartKind::Resistor(_))).unwrap().clone();
    for i in 0..400 {
        let mut p = resistor.clone();
        p.id = 10_000 + i;
        p.at[0] += 100_000 + 40 * i as i32;
        bad.parts.push(p);
    }
    let latency = |c: &innards_circuit::Circuit| {
        let mut b = PatchBuilder::new("t");
        let x = b.input("left");
        let k = b.circuit("board", &Arc::new(c.clone()), 4, &[(&c.inputs()[0].name, x)]);
        b.output("left", k.first());
        // A rate nobody else uses: what was measured is remembered.
        compile_with(&b.build(), &CompileOptions::new(45_678.0, 1), &mut ParamRegistry::default(), &Default::default()).unwrap().info.latency
    };
    let first = latency(&bad);
    assert!(first > 0);
    assert_eq!(latency(&good), first);
}
